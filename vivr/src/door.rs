//! Doors moved with the hands (`hand_doors`): a grip closed on a door takes hold of it and the
//! door follows the hand around its hinges; an open hand that pushes one opens it too, and it
//! swings on a little. The game only opens them as the body walks into them.
//!
//! A door is told by its shape (as tall as a person, thin, its model's origin at the edge with the
//! hinges) and by the number the game's door system gives it. Its entity stays as if closed: how
//! far it stands open (-1 to 1, a quarter turn each way) is the door system's, read from its record
//! and set with the game's own command, which keeps to what the door can do. A locked one is let be.
//!
//! All of it runs from `grab::tick`, on the home thread.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use viper::{EntityKind, Game, Result};
use viper_rt::command::Args;
use viper_rt::engine;
use viper_rt::math::Vec3;

use crate::grab::{self, Store, Thing};
use crate::head::rotate;

static ON: AtomicBool = AtomicBool::new(true);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// How far the palm may be from a door to take it (m), and to push it.
const REACH: f32 = 0.17;
const TOUCH: f32 = 0.09;
/// The hand has left the place it took by this much: let go (m).
const LOST: f32 = 0.55;
/// A held door gets to the hand in about this long (s), turning at most this fast (rad/s).
const SOON: f32 = 0.05;
const FAST: f32 = 6.0;
/// A hand slower than this into the door only touches it (m/s).
const PUSH: f32 = 0.30;
/// Nearer to the hinges than this a hand has no hold (m).
const ARM: f32 = 0.15;
/// How much of its swing a door let go of loses in a second, and when it stands still (rad/s).
const DRAG: f32 = 2.2;
const STILL: f32 = 0.15;
/// A quarter turn: the door wide open.
const WIDE: f32 = core::f32::consts::FRAC_PI_2;

/// A door's leaf: along which of its axes it is wide, and to which side of the hinges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leaf {
    pub wide_y: bool,
    pub side: f32,
}

/// Whether a model of this box is a hinged door.
pub fn leaf(lo: Vec3, hi: Vec3) -> Option<Leaf> {
    let d = hi - lo;
    if !d.is_finite() || !(1.7..=3.4).contains(&d.z) {
        return None;
    }
    let wide_y = d.y > d.x;
    let (w, t, a, b) = if wide_y {
        (d.y, d.x, lo.y, hi.y)
    } else {
        (d.x, d.y, lo.x, hi.x)
    };
    if !(0.5..=1.8).contains(&w) || t > 0.45 {
        return None;
    }
    let edge = w * 0.15;
    if a.abs() <= edge {
        Some(Leaf { wide_y, side: 1.0 })
    } else if b.abs() <= edge {
        Some(Leaf { wide_y, side: -1.0 })
    } else {
        None
    }
}

/// How far a hand at `to` turns a door from where it holds it, `from` (both from the hinges, rad).
pub fn turn_to(from: Vec3, to: Vec3) -> f32 {
    let (a, b) = (libm::hypotf(from.x, from.y), libm::hypotf(to.x, to.y));
    if !(a >= ARM && b >= ARM) {
        return 0.0;
    }
    let e = libm::atan2f(from.x * to.y - from.y * to.x, from.x * to.x + from.y * to.y);
    if e.is_finite() {
        e
    } else {
        0.0
    }
}

/// Turned about the hinges (rad, counterclockwise from above).
fn about(v: Vec3, a: f32) -> Vec3 {
    let (s, c) = (libm::sinf(a), libm::cosf(a));
    Vec3::new(v.x * c - v.y * s, v.x * s + v.y * c, v.z)
}

/// A half float.
fn half(h: u16) -> f32 {
    let (e, m) = ((h >> 10) & 31, f32::from(h & 1023));
    let v = match e {
        0 => m * 5.960_464_5e-8,
        31 => return 0.0,
        _ => (1.0 + m / 1024.0) * libm::powf(2.0, f32::from(e) - 15.0),
    };
    if h & 0x8000 != 0 {
        -v
    } else {
        v
    }
}

/// The spin a hand going at `v` gives a door at `at` (from its hinges), or none if it is too slow.
pub fn shove(at: Vec3, v: Vec3) -> Option<f32> {
    let r = libm::hypotf(at.x, at.y);
    if !(r >= ARM) {
        return None;
    }
    // Across the leaf only.
    let across = (at.x * v.y - at.y * v.x) / r;
    (across.is_finite() && across.abs() >= PUSH).then(|| (across / r).clamp(-FAST, FAST))
}

#[derive(Clone, Copy)]
struct Taken {
    t: Thing,
    id: u64,
    /// The place of it in the hand, in its axes as if closed.
    place: Vec3,
    /// Where it was last put (rad): the game's record comes to it a little later.
    a: f32,
}

/// A door that swings on by itself.
#[derive(Clone, Copy)]
struct Swing {
    t: Thing,
    id: u64,
    w: f32,
    a: f32,
}

#[derive(Clone, Copy)]
pub struct Door {
    near: Option<(Thing, u64)>,
    held: Option<Taken>,
    swing: Option<Swing>,
    /// The palm before, and when; its velocity since.
    was: Option<(Vec3, u64)>,
    v: Vec3,
    /// The last call.
    at_us: u64,
}

impl Door {
    pub const NEW: Door = Door {
        near: None,
        held: None,
        swing: None,
        was: None,
        v: Vec3::new(0.0, 0.0, 0.0),
        at_us: 0,
    };
}

static TAKEN: AtomicU32 = AtomicU32::new(0);
static PUSHED: AtomicU32 = AtomicU32::new(0);

/// `IS_DOOR_CLOSED` at work: it calls the look-up of a door's record by its number, then reads how
/// far it stands open at +0xEA.
const CLOSED: usize = 0x03CE_1310;
static LOOKUP: AtomicUsize = AtomicUsize::new(0);

/// The game's look-up of a door's record, found once (0 not looked for, 1 not there).
fn lookup() -> Option<usize> {
    match LOOKUP.load(Ordering::Relaxed) {
        0 => {}
        1 => return None,
        f => return Some(f),
    }
    let at = viper_rt::link::game_base() + CLOSED;
    let mut found = 1;
    if crate::memok::readable(at, 0x30) {
        // SAFETY: readable.
        let b = unsafe { core::slice::from_raw_parts(at as *const u8, 0x30) };
        if b[..5] == [0x48, 0x83, 0xEC, 0x28, 0xE8]
            && b[9..14] == [0x48, 0x85, 0xC0, 0x74, 0x38]
            && b[14..21] == [0x0F, 0xB7, 0x80, 0xEA, 0x00, 0x00, 0x00]
        {
            let rel = i32::from_le_bytes([b[5], b[6], b[7], b[8]]);
            found = (at + 9).wrapping_add_signed(rel as isize);
        }
    }
    LOOKUP.store(found, Ordering::Relaxed);
    if found == 1 {
        viper::log!("vr door: the game's doors are not where they were: none can be taken");
        return None;
    }
    Some(found)
}

/// How far a door stands open now (rad), if the game knows it.
fn open(id: u64) -> Option<f32> {
    let f = lookup()?;
    let r = engine::script_locked(|| {
        // SAFETY: the look-up (checked above) takes a number and gives a record or 0.
        unsafe {
            let find: extern "system" fn(u64) -> usize = core::mem::transmute(f);
            let d = find(id);
            (d != 0 && crate::memok::readable(d + 0xEA, 2))
                .then(|| half(core::ptr::read_unaligned((d + 0xEA) as *const u16)))
        }
    })?;
    (r.abs() <= 1.5).then_some(r * WIDE)
}

/// Turns a door to there (rad).
fn set(id: u64, a: f32) {
    let r = (a / WIDE).clamp(-1.0, 1.0);
    // SAFETY: the command takes a door's number, how far, and two flags.
    unsafe {
        grab::run(
            grab::DOOR_SET,
            Args::new().u64(id).f32(r).bool(true).i32(0),
            0,
        )
    };
}

/// (0.9.207) The game's own function that tells where in the map an object comes from (16 bytes), and its
/// start. A door's number is made out of that. Found by following a crash (a scene's door, 30-12-2026):
/// the command that gives a door's number calls it on the object (the call is at RVA 0x03CE2A25) and
/// looks the record up with what it gives.
const ORIGIN: usize = 0x052C_AC70;
const ORIGIN_STARTS: [u8; 20] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0xC5, 0xF8, 0x57, 0xC0, 0xC5, 0xF8, 0x11, 0x02, 0x8B, 0x81,
    0x9C, 0x00, 0x00, 0x00,
];
/// It is where it was: 0 not looked at, 1 yes, 2 no.
static ORIGIN_KNOWN: AtomicU32 = AtomicU32::new(0);

/// Whether an object comes from the map. One a script made (a mission's, a scene's) has no place
/// there: asked for that one's door number, the game's command makes the number 0, looks up no
/// record and reads it all the same, which closes the game.
fn from_the_map(t: Thing) -> bool {
    let at = viper_rt::link::game_base() + ORIGIN;
    let known = match ORIGIN_KNOWN.load(Ordering::Relaxed) {
        0 => {
            let ok = crate::memok::readable(at, ORIGIN_STARTS.len())
                // SAFETY: readable.
                && unsafe { core::slice::from_raw_parts(at as *const u8, ORIGIN_STARTS.len()) }
                    == ORIGIN_STARTS;
            ORIGIN_KNOWN.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
            if !ok {
                viper::log!(
                    "vr door: the game does not tell where a door comes from: none can be taken"
                );
            }
            ok
        }
        k => k == 1,
    };
    if !known {
        return false;
    }
    #[repr(C, align(16))]
    struct Origin([u64; 2]);
    let mut o = Origin([0; 2]);
    engine::script_locked(|| {
        // SAFETY: the function (checked above) reads a live object and writes 16 bytes.
        unsafe {
            let of: extern "system" fn(usize, *mut Origin) -> usize = core::mem::transmute(at);
            of(t.ptr, &mut o);
        }
    });
    o.0 != [0; 2]
}

/// The number the game's door system gives an object, if it can give one.
fn door_id(t: Thing) -> Option<u64> {
    if !from_the_map(t) {
        return None;
    }
    // SAFETY: a live object that comes from the map; the command gives its number.
    let id = unsafe { grab::run(grab::DOOR_ID, Args::new().handle(grab::handle(t.ptr)), 1) }.u64();
    (id != 0).then_some(id)
}

/// The number of a door, if it has one and is not locked.
fn number(t: Thing) -> Option<u64> {
    // SAFETY: the command takes a door's number and gives its state.
    door_id(t)
        .filter(|id| unsafe { grab::run(grab::DOOR_STATE, Args::new().u64(*id), 1).i32() == 0 })
}

/// One hand, some hundred times a second: `palm` if it is free and drawn. Gives whether a door is
/// in reach and whether it is held.
pub fn step(
    g: &Game<'_>,
    s: &mut Store,
    k: usize,
    now: u64,
    palm: Option<Vec3>,
    closed: bool,
    pressed: bool,
) -> Result<(bool, bool)> {
    let mut d = s.door[k];
    let dt = if d.at_us == 0 {
        0.0
    } else {
        (now.saturating_sub(d.at_us) as f32 * 1.0e-6).min(0.05)
    };
    d.at_us = now;
    if let Some(w) = &mut d.swing {
        let here = Some(w.id)
            .filter(|_| on() && grab::alive(w.t))
            .and_then(open);
        match here {
            Some(_) if w.w.abs() > STILL => {
                w.a += w.w * dt;
                set(w.id, w.a);
                w.w *= libm::expf(-DRAG * dt);
                if w.a.abs() >= WIDE {
                    d.swing = None;
                }
            }
            _ => d.swing = None,
        }
    }
    let Some(palm) = palm.filter(|p| on() && p.is_finite()) else {
        s.door[k] = Door {
            swing: d.swing,
            at_us: now,
            ..Door::NEW
        };
        return Ok((false, false));
    };
    // Over some 25 ms at least: the hand is drawn once a frame.
    match d.was {
        Some((p, at)) if now.saturating_sub(at) < 200_000 => {
            if now - at >= 25_000 {
                d.v = (palm - p) * (1.0e6 / (now - at) as f32);
                d.was = Some((palm, now));
            }
        }
        _ => {
            d.v = Vec3::new(0.0, 0.0, 0.0);
            d.was = Some((palm, now));
        }
    }
    if let Some(mut h) = d.held {
        let pose = grab::alive(h.t).then(|| grab::pose_of(h.t.ptr));
        match (pose, open(h.id)) {
            (Some((q, at)), Some(_)) => {
                let from = about(rotate(q, h.place), h.a);
                let to = palm - at;
                if closed && (from - to).length() < LOST {
                    let e = turn_to(from, to);
                    let most = FAST * dt;
                    h.a = (h.a + (e * (dt / SOON).min(1.0)).clamp(-most, most)).clamp(-WIDE, WIDE);
                    set(h.id, h.a);
                    d.held = Some(h);
                } else {
                    d.held = None;
                    if TAKEN.load(Ordering::Relaxed) <= 8 {
                        viper::log!("vr door: hand {k} lets go of it, {:.2} rad open", h.a);
                    }
                    d.swing = shove(to, d.v).map(|w| Swing {
                        t: h.t,
                        id: h.id,
                        w,
                        a: h.a,
                    });
                }
            }
            _ => d.held = None,
        }
    }
    let mut spot = None;
    if d.held.is_none() {
        if (s.n as usize + 2 * k + 1) % 4 == 0 || pressed {
            d.near = find(g, s, palm)?;
        }
        if pressed && d.near.is_none() && LOOKED.fetch_add(1, Ordering::Relaxed) < 6 {
            around(g, s, palm)?;
        }
        if let Some((t, id)) = d.near.filter(|n| grab::alive(n.0)) {
            // SAFETY: a live object.
            let model = unsafe { engine::model_of(t.ptr) };
            if let (Some((lo, hi)), Some(a)) = (grab::box_of(s, model), open(id)) {
                let (q, at) = grab::pose_of(t.ptr);
                let p = rotate(grab::conj(q), about(palm - at, -a));
                let place = grab::nearest(lo, hi, p);
                let far = (p - place).length();
                if !closed && far <= REACH {
                    spot = Some(at + about(rotate(q, place), a));
                }
                if pressed && far <= REACH + 0.03 {
                    d.held = Some(Taken { t, id, place, a });
                    d.swing = None;
                    // The other hand's hold or push of this door ends: two would fight over it.
                    let o = &mut s.door[1 - k];
                    o.held = o.held.filter(|h| h.id != id);
                    o.swing = o.swing.filter(|w| w.id != id);
                    if TAKEN.fetch_add(1, Ordering::Relaxed) < 8 {
                        viper::log!("vr door: hand {k} takes the door {id:#018x}, model {model:#018x}, {a:.2} rad open");
                    }
                } else if !closed && far <= TOUCH {
                    // Only into the door: away from it the hand leaves.
                    let mid = (lo + hi) * 0.5 - p;
                    let v = rotate(grab::conj(q), about(d.v, -a));
                    let y = leaf(lo, hi).is_some_and(|l| l.wide_y);
                    let into = if y { mid.x * v.x } else { mid.y * v.y };
                    if let Some(w) = shove(palm - at, d.v)
                        .filter(|_| into > 0.0 && s.door[1 - k].held.is_none_or(|h| h.id != id))
                    {
                        d.swing = Some(Swing {
                            t,
                            id,
                            w,
                            a: d.swing.filter(|s| s.id == id).map_or(a, |s| s.a),
                        });
                        let o = &mut s.door[1 - k];
                        o.swing = o.swing.filter(|w| w.id != id);
                        if PUSHED.fetch_add(1, Ordering::Relaxed) < 4 {
                            viper::log!("vr door: hand {k} pushes the door {id:#018x} at {w:.1} rad/s, {a:.2} rad open");
                        }
                    }
                }
            }
        }
    }
    if d.held.is_some() {
        spot = None;
    }
    if spot.is_some() {
        crate::guide::set_near(k, spot, now);
    }
    let out = (d.near.is_some(), d.held.is_some());
    s.door[k] = d;
    Ok(out)
}

static LOOKED: AtomicU32 = AtomicU32::new(0);

/// To the log: what tall thing stands by a hand that closed on no door.
fn around(g: &Game<'_>, s: &mut Store, palm: Vec3) -> Result<()> {
    for e in g.entities_near(EntityKind::Object, palm, 4.0)? {
        let t = grab::thing(&e);
        // SAFETY: a live object.
        let model = unsafe { engine::model_of(t.ptr) };
        let Some((lo, hi)) = grab::box_of(s, model).filter(|b| b.1.z - b.0.z > 1.5) else {
            continue;
        };
        let (q, at) = grab::pose_of(t.ptr);
        let p = rotate(grab::conj(q), palm - at);
        let far = (p - grab::nearest(lo, hi, p)).length();
        let wide = rotate(q, Vec3::new(1.0, 0.0, 0.0));
        // SAFETY: a live object, and each command takes it and gives a bool.
        let (moves, frozen) = unsafe {
            (
                engine::velocity(t.ptr).is_some(),
                grab::run(grab::FROZEN, Args::new().handle(grab::handle(t.ptr)), 1).bool(),
            )
        };
        viper::log!(
            "vr door: no door in hand; {far:.2} m away {model:#018x} ({:.2} {:.2} {:.2} to {:.2} {:.2} {:.2}) at {:.2} {:.2} {:.2}, its x to {:.2} {:.2}, moves {moves}, frozen {frozen}; the palm {:.2} {:.2} {:.2}",
            lo.x, lo.y, lo.z, hi.x, hi.y, hi.z, at.x, at.y, at.z, wide.x, wide.y, palm.x, palm.y, palm.z
        );
        if leaf(lo, hi).is_some() {
            match door_id(t) {
                Some(id) => viper::log!("vr door: that one is the door {id:#018x}"),
                None => viper::log!("vr door: that one is not the map's: no door to the game"),
            }
        }
    }
    Ok(())
}

/// The nearest door the palm can take, and its number.
fn find(g: &Game<'_>, s: &mut Store, palm: Vec3) -> Result<Option<(Thing, u64)>> {
    let mut best: Option<(f32, (Thing, u64))> = None;
    for e in g.entities_near(EntityKind::Object, palm, 3.0)? {
        let t = grab::thing(&e);
        // SAFETY: a live object.
        let model = unsafe { engine::model_of(t.ptr) };
        let Some((lo, hi)) = grab::box_of(s, model).filter(|b| leaf(b.0, b.1).is_some()) else {
            continue;
        };
        let Some(id) = number(t) else { continue };
        let Some(a) = open(id) else { continue };
        let (q, at) = grab::pose_of(t.ptr);
        let p = rotate(grab::conj(q), about(palm - at, -a));
        let far = (p - grab::nearest(lo, hi, p)).length();
        if far <= REACH && best.is_none_or(|b| far < b.0) {
            best = Some((far, (t, id)));
        }
    }
    Ok(best.map(|b| b.1))
}

pub fn note() -> alloc::string::String {
    alloc::format!(
        " doors {}/{}",
        TAKEN.load(Ordering::Relaxed),
        PUSHED.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3::new(x, y, z)
    }

    #[test]
    fn a_door_is_told_from_a_wardrobe_and_a_window() {
        assert_eq!(
            leaf(v(-0.02, -0.05, -1.1), v(1.0, 0.05, 1.1)),
            Some(Leaf {
                wide_y: false,
                side: 1.0
            })
        );
        assert_eq!(
            leaf(v(-0.05, -1.2, 0.0), v(0.05, 0.03, 2.2)),
            Some(Leaf {
                wide_y: true,
                side: -1.0
            })
        );
        // Its origin in the middle: slides, or no door at all.
        assert_eq!(leaf(v(-0.5, -0.05, 0.0), v(0.5, 0.05, 2.2)), None);
        assert_eq!(leaf(v(0.0, 0.0, 0.0), v(1.0, 0.6, 2.0)), None);
        assert_eq!(leaf(v(0.0, 0.0, 0.0), v(1.0, 0.05, 1.0)), None);
    }

    #[test]
    fn the_door_turns_to_the_hand_the_short_way() {
        assert!((turn_to(v(1.0, 0.0, 0.0), v(0.0, 1.0, 0.0)) - WIDE).abs() < 1e-5);
        assert!(turn_to(v(1.0, 0.0, 0.0), v(1.0, -0.1, 0.0)) < 0.0);
        assert_eq!(turn_to(v(1.0, 0.0, 0.0), v(0.01, 0.0, 0.0)), 0.0);
        assert_eq!(turn_to(v(1.0, 0.0, 0.0), v(f32::NAN, 0.0, 0.0)), 0.0);
        let a = about(v(1.0, 0.0, 2.0), WIDE);
        assert!(a.x.abs() < 1e-5 && (a.y - 1.0).abs() < 1e-5 && a.z == 2.0);
    }

    #[test]
    fn half_floats_read_right() {
        assert_eq!(
            [
                half(0),
                half(0x3C00),
                half(0xBC00),
                half(0x3800),
                half(0x7C00)
            ],
            [0.0, 1.0, -1.0, 0.5, 0.0]
        );
    }

    #[test]
    fn only_a_real_push_opens_it() {
        assert_eq!(shove(v(0.8, 0.0, 0.0), v(0.0, 0.1, 0.0)), None);
        assert_eq!(shove(v(0.8, 0.0, 0.0), v(3.0, 0.0, 0.0)), None);
        assert!(shove(v(0.8, 0.0, 0.0), v(0.0, 0.8, 0.0)).unwrap() > 0.9);
        assert!(shove(v(0.8, 0.0, 0.0), v(0.0, -0.8, 0.0)).unwrap() < -0.9);
    }
}
