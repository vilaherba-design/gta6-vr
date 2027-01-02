//! Fists that hit whoever they meet (`real_punches`, being tested). With empty hands on foot a
//! closed hand (its trigger) hurts who it touches, where it touches them, as much as it is fast;
//! an open one pushes them. Both fists held up before the face let little of a blow through. The
//! game takes a blow as damage done by the player: what they do about it, and who saw it, is its
//! own. Without the setting, or while this cannot hit ([`hits`]), a fast swing is what it was: the
//! game's own punch (the host presses X, `vivr_host/src/fist.rs`). (A host older than 0.5.130
//! presses X all the same: both hit then.)
//!
//! Before somebody a mission has (an opponent, the partner) the game's own punch does it too, as
//! ever: it knows who may fall.
//!
//! From ARVRgold's larp-vr (GPL-3.0-or-later, github.com/ARVRgold/larp-vr, 269f0a6),
//! `crates/larp-hle/src/strike.rs`: the speeds, what they do and where, the share of the health a
//! fist leaves, the times between blows, the way of a fist looked at in steps, and the guard.
//! Changes: rewritten for this mod; a hand's speed is the lesser of its speed in the world and in
//! the character's axes (turning with the stick, or the body coming round to the head, is no
//! blow); who a mission put there is left to the game's own punch; no blades or clubs here
//! (blade.rs), and the game's own block is not pressed.
//!
//! The hook ([`hands`]) says whether the hands may hit and which are closed; [`tick`] (the home
//! thread) does the rest with the hands as drawn (grab.rs).

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use viper::{Game, Result};
use viper_rt::command::{self as raw, Args};
use viper_rt::engine;
use viper_rt::layout::game::{self as g, damage};
use viper_rt::math::Vec3;

use crate::grab::{handle, Cell};
use crate::people::{self, Body, Names, Who, HEAD, PARTS, TORSO};

static ON: AtomicBool = AtomicBool::new(false);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// What a blow is done with, for the game: bare hands.
const UNARMED: u32 = 0xA271_9263;
/// A fist knocks out once no more than this share of their health is left, and takes no more: the
/// damage alone would kill from about a quarter on.
const LEFT: f32 = 0.4;
/// A fist this fast hurts a little, one this fast as much as fists do (m/s), and how much both are.
const LEAST: f32 = 1.9;
const FULL: f32 = 6.0;
const HURTS: [f32; 2] = [5.0, 30.0];
/// Of that a head takes more, a limb less.
const ON_HEAD: f32 = 1.5;
const ON_LIMB: f32 = 0.5;
/// The trigger this far down makes a fist.
const CLOSED: f32 = 0.35;
/// How big a fist is (m).
const FIST: f32 = 0.05;
/// The same fist hits again once it was off them this long or drawn back this far (m) from the
/// deepest it went (one that only touched them may still hit), and no sooner than this; a push.
const OFF_US: u64 = 60_000;
const DRAWN_BACK: f32 = 0.10;
const AGAIN_US: u64 = 220_000;
const SHOVES_US: u64 = 700_000;
/// For this long after a blow the opposite way is the fist coming back.
const THROUGH_US: u64 = 600_000;
/// A blow also pushes: with this much, and with that more for each m/s (N s). An open hand at least
/// this fast (m/s) only does that.
const PUSHES: [f32; 2] = [20.0, 14.0];
const SHOVE: f32 = 1.6;
/// For this long after a blow the hands need not be closed for the next one.
const FIGHT_US: u64 = 8_000_000;
/// The way of a fist is looked at in steps of this (m), at most so many.
const STEP: f32 = 0.03;
const STEPS: usize = 12;
/// Its speed is measured over at least this long; after a gap this long, or a jump this far (m), it
/// starts anew.
const OVER_US: u64 = 28_000;
const GAP_US: u64 = 200_000;
const JUMP: f32 = 0.5;
/// How often who is near is looked for, unless a hand moves at least this fast (m/s).
const LOOK_US: u64 = 50_000;
const FAST: f32 = 1.2;
/// The hook's word and the hands drawn count for this long.
const FRESH_US: u64 = 250_000;
/// How long a hand's buzz is asked of the host (a holster's word: it buzzes as that comes).
const FELT_US: u64 = 60_000;

/// Fists before the face, seen from the eyes (m): how far to the side, ahead and up they may be.
const SIDE: f32 = 0.36;
const AHEAD: [f32; 2] = [0.04, 0.55];
const UP: [f32; 2] = [-0.40, 0.20];
/// They are up after this long and down after this, and what goes through them of a blow.
const RAISED_US: u64 = 80_000;
const LOWERED_US: u64 = 200_000;
const THROUGH: f32 = 0.2;
/// The game's kind of damage of fists, kicks and clubs (VIper's `DamageType::MELEE`).
const MELEE: usize = 2;

// --- The hook's side -------------------------------------------------------------------------------

/// Bits 0 and 1: that hand (left, right) may hit; 2 and 3: it is closed; 4: both are before the face.
static HANDS: AtomicU32 = AtomicU32::new(0);
static HANDS_US: AtomicU64 = AtomicU64::new(0);
/// When each hand last felt something, and the last blow.
static FELT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static LAST: AtomicU64 = AtomicU64::new(0);
/// The triggers as last seen (f32 bits), for the log.
static TRIGGER: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// The hook, each call with the hands: which may hit, their triggers, and where they are from the
/// eyes (world) with the way the eyes look.
pub fn hands(
    now_us: u64,
    may: [bool; 2],
    trigger: [f32; 2],
    from_eyes: [Option<Vec3>; 2],
    look: Vec3,
) {
    let mut w = 0;
    for k in 0..2 {
        TRIGGER[k].store(trigger[k].to_bits(), Ordering::Relaxed);
        w |= u32::from(may[k]) << k | u32::from(trigger[k] > CLOSED) << (k + 2);
    }
    if may == [true; 2] && covered(look, from_eyes) {
        w |= 16;
    }
    HANDS.store(w, Ordering::Release);
    HANDS_US.store(now_us, Ordering::Release);
}

/// When the home thread last could hit with the hands (they are drawn and free, and nobody of a
/// mission's is the nearest).
static READY: AtomicU64 = AtomicU64::new(0);

/// A controller where it really is: when, where (the headset's space, the game's axes), and where
/// that space's axes point in the world. The arm drawn is no longer than the character's: with it
/// out straight the fist drawn stays where it is, and a real one goes on, comes back and hits again.
#[derive(Clone, Copy)]
pub struct Real {
    pub us: u64,
    pub at: Vec3,
    pub axes: [Vec3; 3],
}

static REAL: Cell<[Option<Real>; 2]> = Cell::new([None; 2]);

/// The hook, before [`hands`]: the controllers themselves.
pub fn real(h: [Option<Real>; 2]) {
    REAL.with(|r| *r = h);
}

/// This hits for the fists now: the host is to press nothing.
pub fn hits(now_us: u64) -> bool {
    let at = READY.load(Ordering::Acquire);
    on() && at != 0 && now_us.saturating_sub(at) < FRESH_US
}

/// Blows were given a moment ago.
pub fn fights(now_us: u64) -> bool {
    let at = LAST.load(Ordering::Relaxed);
    at != 0 && now_us.saturating_sub(at) < FIGHT_US
}

/// Nobody was this near to the player (m, the hips from the feet's place, flat) when last looked at.
const REACH_M: f32 = 2.5;
static ALONE_US: AtomicU64 = AtomicU64::new(0);

/// Whether nobody on their feet is in reach (`false` too when it is not known: these fists are off).
pub fn alone(now_us: u64) -> bool {
    let at = ALONE_US.load(Ordering::Relaxed);
    at != 0 && now_us.saturating_sub(at) < FRESH_US
}

/// Both hands feel something else now (bump.rs).
pub fn felt(now_us: u64) {
    FELT.iter().for_each(|f| f.store(now_us, Ordering::Relaxed));
}

/// The VRG1 flags: each hand's buzz.
pub fn flags(now_us: u64) -> u32 {
    let felt = |k: usize| {
        let at = FELT[k].load(Ordering::Relaxed);
        at != 0 && now_us.saturating_sub(at) < FELT_US
    };
    (if felt(0) {
        crate::holster::GAME_HOLSTER_L
    } else {
        0
    }) | if felt(1) {
        crate::holster::GAME_HOLSTER_R
    } else {
        0
    }
}

/// Both hands before the face.
fn covered(look: Vec3, from_eyes: [Option<Vec3>; 2]) -> bool {
    let flat = libm::sqrtf(look.x * look.x + look.y * look.y);
    if !flat.is_finite() || flat < 0.1 {
        return false;
    }
    let right = Vec3::new(look.y / flat, -look.x / flat, 0.0);
    let up = Vec3::new(
        right.y * look.z,
        -right.x * look.z,
        right.x * look.y - right.y * look.x,
    );
    from_eyes.iter().all(|p| {
        p.is_some_and(|p| {
            p.dot(right).abs() <= SIDE
                && (AHEAD[0]..=AHEAD[1]).contains(&p.dot(look))
                && (UP[0]..=UP[1]).contains(&p.dot(up))
        })
    })
}

// --- A fist ----------------------------------------------------------------------------------------

/// Where a fist met somebody, how fast, and what it does.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Blow {
    who: Who,
    part: usize,
    at: Vec3,
    way: Vec3,
    hurts: i32,
    lies: bool,
}

/// What a fist this fast does to that part.
fn strength(speed: f32, part: usize) -> Option<i32> {
    let t = ((speed - LEAST) / (FULL - LEAST)).min(1.0);
    let place = match part {
        HEAD => ON_HEAD,
        TORSO => 1.0,
        _ => ON_LIMB,
    };
    (t >= 0.0).then(|| libm::roundf((HURTS[0] + (HURTS[1] - HURTS[0]) * t) * place) as i32)
}

const KEEPS: usize = 12;

/// A hand's way: when, where from the player's own point (world axes), and where in the
/// character's axes.
#[derive(Clone, Copy)]
struct Fist {
    path: [(u64, Vec3, Vec3); KEEPS],
    /// The controller's own way, by its own times.
    real: [(u64, Vec3); KEEPS],
    reals: usize,
    /// Since the last blow: its way for the controller, and the farthest along it.
    went: Option<(Vec3, f32)>,
    n: usize,
    /// When it was last on somebody, and when it last hit (us, 0: never).
    on: u64,
    hit: u64,
    /// It has hit since it came on them: the deepest it went since (from the player's point), the way
    /// of that blow, and whether it was drawn back.
    spent: Option<(Vec3, Vec3, bool)>,
}

/// Why a hand that met somebody did nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Missed {
    /// It met nobody.
    Nobody,
    /// It has hit them and is still on them.
    Rests,
    Soon,
    Slow,
    /// An open hand on a limb or a head.
    NotBody,
    Away,
}

impl Fist {
    const NEW: Self = Self {
        path: [(0, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0)); KEEPS],
        real: [(0, Vec3::new(0.0, 0.0, 0.0)); KEEPS],
        reals: 0,
        went: None,
        n: 0,
        on: 0,
        hit: 0,
        spent: None,
    };

    /// The controller's velocity over the last moments (its own space).
    fn really(&mut self, real: Option<Real>) -> Option<Vec3> {
        let Some(r) = real.filter(|r| r.at.is_finite()) else {
            self.reals = 0;
            return None;
        };
        if let Some(l) = self.reals.checked_sub(1).map(|i| self.real[i]) {
            if r.us.saturating_sub(l.0) > GAP_US || (r.at - l.1).length() > JUMP {
                self.reals = 0;
                self.went = None;
            }
        }
        if self.reals == 0 || self.real[self.reals - 1].0 < r.us {
            if self.reals == KEEPS {
                self.real.copy_within(1.., 0);
                self.reals -= 1;
            }
            self.real[self.reals] = (r.us, r.at);
            self.reals += 1;
        }
        let before = self.real[..self.reals]
            .iter()
            .rev()
            .find(|p| r.us.saturating_sub(p.0) >= OVER_US)?;
        let way = (r.at - before.1) * (1.0e6 / r.us.saturating_sub(before.0) as f32);
        way.is_finite().then_some(way)
    }

    /// Whether the controller was drawn back since the last blow, whatever the arm drawn did.
    fn really_back(&mut self) -> bool {
        let (Some((way, far)), Some(i)) = (self.went, self.reals.checked_sub(1)) else {
            return false;
        };
        let along = self.real[i].1.dot(way);
        self.went = Some((way, far.max(along)));
        far - along >= DRAWN_BACK
    }

    /// Where it is now (world, and the character's axes), or that it may not hit. How fast and
    /// where to it goes, and where it came from in this step (from the player's point).
    fn moved(
        &mut self,
        now: u64,
        palm: Option<(Vec3, Vec3)>,
        feet: Vec3,
        real: Option<Real>,
    ) -> Option<(Vec3, Vec3)> {
        let really = self.really(real.filter(|_| palm.is_some()));
        let Some((world, own)) = palm else {
            self.n = 0;
            return None;
        };
        let here = world - feet;
        let last = self.n.checked_sub(1).map(|i| self.path[i]);
        if last.is_some_and(|l| {
            now.saturating_sub(l.0) > GAP_US
                || (here - l.1).length() > JUMP
                || (own - l.2).length() > JUMP
        }) {
            self.n = 0;
        }
        if self.n == KEEPS {
            self.path.copy_within(1.., 0);
            self.n -= 1;
        }
        self.path[self.n] = (now, here, own);
        self.n += 1;
        let from = if self.n > 1 {
            self.path[self.n - 2].1
        } else {
            here
        };
        let before = self.path[..self.n]
            .iter()
            .rev()
            .find(|p| now.saturating_sub(p.0) >= OVER_US)?;
        let secs = now.saturating_sub(before.0) as f32 / 1.0e6;
        let (way, by_body) = (
            (here - before.1) * (1.0 / secs),
            (own - before.2).length() / secs,
        );
        // Turned with the stick the hand goes round in the world alone; with the body coming round
        // under a hand held still, in the character's axes alone. A blow goes in both.
        let speed = way.length();
        let way = if by_body < speed {
            way * (by_body / speed)
        } else {
            way
        };
        // The controller knows of no stick and no walk: what is faster there is the fist all the same.
        let way = match (really, real) {
            (Some(v), Some(r)) if v.length() > way.length() => {
                r.axes[0] * v.x + r.axes[1] * v.y + r.axes[2] * v.z
            }
            _ => way,
        };
        way.is_finite().then_some((way, from))
    }

    /// Whom it met in this step, if that is a blow (a fist) or a push (an open hand).
    fn step(
        &mut self,
        now: u64,
        (way, from): (Vec3, Vec3),
        feet: Vec3,
        around: &[Body],
        closed: bool,
    ) -> core::result::Result<Blow, Missed> {
        let here = self.path[self.n.checked_sub(1).ok_or(Missed::Nobody)?].1;
        let gone = here - from;
        let steps = (libm::ceilf(gone.length() / STEP) as usize).clamp(1, STEPS);
        let (body, part, at) = (1..=steps)
            .find_map(|i| {
                let p = feet + from + gone * (i as f32 / steps as f32);
                around
                    .iter()
                    .filter(|b| !b.story)
                    .find_map(|b| Some((b, b.touched(p, FIST)?, p)))
            })
            .ok_or(Missed::Nobody)?;
        // (Until 0.9.231 a fist whose first touch was no blow, slow or not yet on its way in, rested
        // from then on and never hit.)
        let still_on = self.on != 0 && now.saturating_sub(self.on) < OFF_US;
        self.spent = self.spent.filter(|_| still_on).map(|(at, way, back)| {
            // (Deeper along that way the mark goes with it. Drawn back is to any side: a hook after a
            // straight one goes another way.)
            let at = at + way * (here - at).dot(way).max(0.0);
            (at, way, back || (here - at).length() >= DRAWN_BACK)
        });
        self.on = now;
        if self.really_back() {
            self.spent.iter_mut().for_each(|s| s.2 = true);
        }
        // An open hand may lie on them first and push then.
        let (rests, soon) = if closed {
            (self.spent.is_some_and(|s| !s.2), AGAIN_US)
        } else {
            (false, SHOVES_US)
        };
        if rests {
            return Err(Missed::Rests);
        }
        if self.hit != 0 && now.saturating_sub(self.hit) < soon {
            return Err(Missed::Soon);
        }
        let speed = way.length();
        let hurts = if closed {
            strength(speed, part).ok_or(Missed::Slow)?
        } else if speed < SHOVE {
            return Err(Missed::Slow);
        } else if part != TORSO {
            return Err(Missed::NotBody);
        } else {
            0
        };
        // Away from them is no blow.
        let ends = (body.joints[PARTS[part].0], body.joints[PARTS[part].1]);
        let (Some(a), Some(b)) = ends else {
            return Err(Missed::Nobody);
        };
        let middle = if part == TORSO { (a + b) * 0.5 } else { a };
        // (Nor is one that went through them, on its way back.)
        let back = now.saturating_sub(self.hit) < THROUGH_US
            && self.spent.is_some_and(|s| s.1.dot(way) < -0.5 * speed);
        if back || way.dot(middle - (at - way * 0.03)) <= 0.0 {
            return Err(Missed::Away);
        }
        self.hit = now;
        // (A push by the open hand leaves the fist it closes to free: in the game no jab after one hit.)
        if closed {
            self.spent = Some((here, way * (1.0 / speed.max(0.01)), false));
            self.went = self.reals.checked_sub(2).and_then(|i| {
                let (was, is) = (self.real[i].1, self.real[i + 1].1);
                let far = (is - was).length();
                (far > 0.005).then(|| {
                    let way = (is - was) * (1.0 / far);
                    (way, is.dot(way))
                })
            });
        }
        Ok(Blow {
            who: body.who,
            part,
            at,
            way,
            hurts,
            lies: body.lies,
        })
    }
}

/// How much of a blow the game gets, and whether it knocks them out. `most`: their full health.
fn share(health: i32, most: i32, hurts: i32) -> (i32, bool) {
    let left = (most.clamp(1, 2000) as f32 * LEFT) as i32;
    let out = hurts > 0 && health > 0 && health - hurts <= left;
    (if out { (health - left).max(0) } else { hurts }, out)
}

// --- The guard -------------------------------------------------------------------------------------

struct Guard {
    /// Since when the fists are before the face, and when they last were (us, 0: not).
    since: u64,
    seen: u64,
    /// Up: for whom, and what they took of a blow before.
    up: Option<(Who, f32)>,
}

impl Guard {
    const NEW: Self = Self {
        since: 0,
        seen: 0,
        up: None,
    };

    fn wants(&mut self, there: bool, now: u64) -> bool {
        if there {
            self.seen = now;
        } else if self.seen == 0 || now.saturating_sub(self.seen) > LOWERED_US {
            self.since = 0;
            return false;
        }
        if self.since == 0 {
            self.since = now;
        }
        now.saturating_sub(self.since) >= RAISED_US
    }

    /// Whether they have just come up.
    fn step(&mut self, me: Who, there: bool, now: u64) -> bool {
        let up = self.wants(there, now);
        match self.up {
            None if up => {
                let was = takes(me);
                self.up = Some((me, was));
                take(me, was * THROUGH);
                true
            }
            Some((who, _)) if !up || who != me => {
                self.down();
                false
            }
            _ => false,
        }
    }

    /// What they took of a blow before, they take again (also the one who was played until now).
    fn down(&mut self) {
        if let Some((who, was)) = self.up.take() {
            take(who, was);
        }
    }
}

/// The share of a blow somebody takes.
fn takes(who: Who) -> f32 {
    // SAFETY: asked only of a live ped.
    who.alive()
        .then(|| unsafe { engine::damage_multipliers(who.ptr) })
        .flatten()
        .map_or(1.0, |m: [f32; damage::TYPES]| m[MELEE])
}

fn take(who: Who, share: f32) {
    if who.alive() && share.is_finite() {
        let mut a = Args::new();
        a.handle(handle(who.ptr)).u32(MELEE as u32).f32(share);
        // SAFETY: (ped, kind, share), on the home thread, a live ped.
        unsafe { raw::call(&g::SET_PED_DAMAGE_TYPE_MULTIPLIER, &a, 0) };
    }
}

// --- The home thread -------------------------------------------------------------------------------

struct Store {
    fists: [Fist; 2],
    guard: Guard,
    names: Names,
    around: Vec<Body>,
    looked_us: u64,
    drawn_us: u64,
    who: Option<Who>,
}

static STORE: Cell<Store> = Cell::new(Store {
    fists: [Fist::NEW; 2],
    guard: Guard::NEW,
    names: Names::NEW,
    around: Vec::new(),
    looked_us: 0,
    drawn_us: 0,
    who: None,
});
static BLOWS: AtomicU32 = AtomicU32::new(0);
static OUT: AtomicU32 = AtomicU32::new(0);
static PUSHED: AtomicU32 = AtomicU32::new(0);
static GUARDS: AtomicU32 = AtomicU32::new(0);
static MISSED: AtomicU32 = AtomicU32::new(0);
/// A guard is up (to take down once the setting is off).
static GUARDED: AtomicBool = AtomicBool::new(false);

/// Home thread, about once a frame.
pub fn tick(game: &Game<'_>) -> Result<()> {
    if !on() && !GUARDED.load(Ordering::Relaxed) {
        return Ok(());
    }
    if !crate::settled::yes() {
        READY.store(0, Ordering::Release);
        return Ok(());
    }
    STORE.with(|s| step(game, s)).unwrap_or(Ok(()))
}

fn step(game: &Game<'_>, s: &mut Store) -> Result<()> {
    let now = viper_rt::sys::now_us();
    let me = game.player()?;
    let me = Who {
        ptr: me.entity().address(),
        slot: me.entity().slot(),
    };
    let fresh = now.saturating_sub(HANDS_US.load(Ordering::Acquire)) < FRESH_US;
    let w = if on() && fresh {
        HANDS.load(Ordering::Acquire)
    } else {
        0
    };
    if s.guard.step(me, w & 16 != 0, now) {
        let n = GUARDS.fetch_add(1, Ordering::Relaxed);
        FELT.iter().for_each(|f| f.store(now, Ordering::Relaxed));
        if n < 6 {
            viper::log!("vr strike: guard up");
        }
    }
    GUARDED.store(s.guard.up.is_some(), Ordering::Relaxed);
    if w & 3 == 0 {
        s.fists.iter_mut().for_each(|f| f.n = 0);
        return Ok(());
    }
    let (drawn_us, palms) = crate::grab::palms(me.ptr);
    if drawn_us == s.drawn_us || now.saturating_sub(drawn_us) > FRESH_US {
        return Ok(());
    }
    s.drawn_us = drawn_us;
    if s.who.replace(me) != Some(me) {
        s.fists = [Fist::NEW; 2];
    }
    // SAFETY: the live player's ped.
    let feet = unsafe { engine::position(me.ptr) };
    let real = REAL.with(|r| *r).unwrap_or([None; 2]);
    let moved = [0, 1].map(|k| {
        let palm = palms[k].filter(|_| w & (1 << k) != 0);
        let real = real[k].filter(|r| now.saturating_sub(r.us) < FRESH_US);
        s.fists[k].moved(drawn_us, palm, feet, real)
    });
    let fast = moved.iter().flatten().any(|m| m.0.length() >= FAST);
    if fast || now.saturating_sub(s.looked_us) >= LOOK_US {
        s.looked_us = now;
        ALONE_US.store(0, Ordering::Relaxed);
        if let Err(e) = s.names.around(game, me.ptr, &[], &mut s.around) {
            s.looked_us = 0;
            return Err(e);
        }
    }
    let near = s.around.iter().filter(|b| !b.lies).any(|b| {
        let hips = b.joints.iter().flatten().next();
        hips.is_some_and(|&p| libm::hypotf(p.x - feet.x, p.y - feet.y) < REACH_M)
    });
    ALONE_US.store(if near { 0 } else { now }, Ordering::Relaxed);
    if s.around.iter().find(|b| !b.lies).is_some_and(|b| b.story) {
        READY.store(0, Ordering::Release);
        return Ok(());
    }
    READY.store(now, Ordering::Release);
    for k in 0..2 {
        let Some(m) = moved[k] else { continue };
        let closed = w & (4 << k) != 0 || fights(now);
        let blow = match s.fists[k].step(drawn_us, m, feet, &s.around, closed) {
            Ok(blow) => blow,
            Err(why) => {
                // A fast hand on somebody that did nothing: for the tests.
                if why != Missed::Nobody
                    && m.0.length() >= FAST
                    && MISSED.fetch_add(1, Ordering::Relaxed) < 20
                {
                    viper::log!(
                        "vr strike: hand {k} (closed {closed}, trigger {:.2}) on somebody at {:.1} m/s, no blow: {why:?}",
                        f32::from_bits(TRIGGER[k].load(Ordering::Relaxed)),
                        m.0.length()
                    );
                }
                continue;
            }
        };
        if hurt(me, k, &blow) {
            FELT[k].store(now, Ordering::Relaxed);
            if closed {
                LAST.store(now, Ordering::Relaxed);
            }
        }
    }
    Ok(())
}

/// The game is told of a blow. Whether there was one.
fn hurt(me: Who, k: usize, blow: &Blow) -> bool {
    let who = blow.who;
    if !who.alive() || !me.alive() {
        return false;
    }
    // SAFETY: on the home thread, live peds, and each command with its own arguments.
    unsafe {
        let ask = |c| raw::call(c, Args::new().handle(handle(who.ptr)), 1).i32();
        let before = ask(&g::GET_ENTITY_HEALTH);
        let most = ask(&g::GET_PED_MAX_HEALTH);
        let (hurts, out) = share(before, most, blow.hurts);
        if hurts > 0 {
            let mut a = Args::new();
            // (whom, how much, the bone (any), who did it, a switch, with what)
            a.handle(handle(who.ptr))
                .i32(hurts)
                .i32(-1)
                .handle(handle(me.ptr))
                .bool(false)
                .u32(UNARMED);
            raw::call(&g::APPLY_DAMAGE_TO_PED, &a, 0);
        }
        let out = out && !blow.lies && who.alive();
        if out && engine::death_state(who.ptr) == g::death_state::ALIVE {
            // `Ped_SetDowned(ped, 1)`, as VIper's table has it.
            let lay_out: extern "C" fn(usize, u32) =
                core::mem::transmute(viper_rt::link::game_addr(g::PED_SET_DOWNED.rva));
            lay_out(who.ptr, 1);
            OUT.fetch_add(1, Ordering::Relaxed);
        }
        let speed = blow.way.length().min(FULL * 1.2);
        let give = blow.way * ((PUSHES[0] + PUSHES[1] * speed) / blow.way.length().max(0.01));
        let pushed = who.alive() && people::shove(who.ptr, blow.at, give);
        let n = if blow.hurts > 0 {
            BLOWS.fetch_add(1, Ordering::Relaxed)
        } else {
            PUSHED.fetch_add(1, Ordering::Relaxed)
        };
        if n < 20 {
            viper::log!(
                "vr strike: {} (hand {k}, trigger {:.2}) at {:.1} m/s on part {}: {hurts} of {}, health {before} of {most} now {}, knocked out {out}, pushed {pushed}",
                if blow.hurts > 0 { "a fist" } else { "an open hand" },
                f32::from_bits(TRIGGER[k].load(Ordering::Relaxed)),
                blow.way.length(),
                blow.part,
                blow.hurts,
                ask(&g::GET_ENTITY_HEALTH)
            );
        }
    }
    true
}

/// The mod goes, or VR is switched off: the player takes blows as before.
pub fn unload() {
    STORE.with(|s| s.guard.down());
    GUARDED.store(false, Ordering::Relaxed);
}

/// For the log.
pub fn note() -> String {
    alloc::format!(
        " | real_punches {}: {} blows, {} knocked out, {} pushes, {} guards",
        if on() { "on" } else { "off" },
        BLOWS.load(Ordering::Relaxed),
        OUT.load(Ordering::Relaxed),
        PUSHED.load(Ordering::Relaxed),
        GUARDS.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::tests::somebody;

    const FEET: Vec3 = Vec3::new(0.0, 0.0, 1.0);
    const T: u64 = 1_000_000;

    fn new() -> Fist {
        Fist::NEW
    }

    /// One step of a hand at `p` (world) with the character at `feet`, turned as the world is.
    fn one(f: &mut Fist, now: u64, p: Vec3, own: Vec3, feet: Vec3, closed: bool) -> Option<Blow> {
        let m = f.moved(now, Some((p, own)), feet, None)?;
        f.step(now, m, feet, &[somebody()], closed).ok()
    }

    /// A hand that goes ahead at this speed (m/s) and height, a step each `ms`, there and back.
    fn swing(f: &mut Fist, t: u64, ms: u64, speed: f32, height: f32, closed: bool) -> Vec<Blow> {
        let ticks = (0.6 / speed / (ms as f32 / 1000.0)) as i32;
        (0..=2 * ticks)
            .filter_map(|i| {
                let y = 0.35 + 0.6 * (1.0 - (i - ticks).abs() as f32 / ticks as f32);
                let p = Vec3::new(0.0, y, height);
                one(f, t + ms * 1000 * i as u64, p, p - FEET, FEET, closed)
            })
            .collect()
    }

    #[test]
    fn a_fast_fist_hurts_more_and_a_slow_one_does_not() {
        for ms in [11, 33] {
            assert!(swing(&mut new(), T, ms, 1.0, 1.3, true).is_empty());
            let jab = swing(&mut new(), T, ms, 2.5, 1.3, true);
            let punch = swing(&mut new(), T, ms, 6.5, 1.3, true);
            assert!(
                jab.len() == 1 && punch.len() == 1,
                "{ms}: {jab:?} {punch:?}"
            );
            assert!(
                jab[0].hurts < 15 && punch[0].hurts >= 28,
                "{jab:?} {punch:?}"
            );
            assert_eq!(punch[0].part, TORSO);
        }
        let head = swing(&mut new(), T, 11, 6.5, 1.68, true);
        assert!(head.len() == 1 && head[0].part == HEAD && head[0].hurts == 45);
    }

    #[test]
    fn one_swing_is_one_blow_and_the_next_one_counts() {
        let mut f = Fist::NEW;
        assert_eq!(swing(&mut f, T, 11, 4.0, 1.3, true).len(), 1);
        assert_eq!(swing(&mut f, T + 500_000, 11, 4.0, 1.3, true).len(), 1);
    }

    #[test]
    fn a_fist_that_lay_on_them_first_still_hits_once() {
        let mut f = Fist::NEW;
        // It comes up slowly, touches them, and then goes in at 3 m/s, a picture each 40 ms.
        let mut y = 0.60;
        let mut hits = Vec::new();
        for i in 0..14u64 {
            y += if i < 10 { 0.02 } else { 0.12 };
            let p = Vec3::new(0.0, f32::min(y, 1.0), 1.3);
            hits.extend(one(&mut f, T + 40_000 * i, p, p - FEET, FEET, true));
        }
        assert_eq!(hits.len(), 1, "{hits:?}");
        // Still on them, pushed on: nothing more.
        for i in 14..30u64 {
            let p = Vec3::new(0.02 * (i % 2) as f32, 1.0, 1.3);
            assert!(one(&mut f, T + 40_000 * i, p, p - FEET, FEET, true).is_none());
        }
    }

    #[test]
    fn short_jabs_that_never_leave_them_all_hit() {
        for ms in [11u64, 33, 45] {
            let mut f = Fist::NEW;
            // In at 3 m/s, there for a moment, and back by 17 cm: still on them. Three in 1.2 s.
            let hits = (0..1200 / ms)
                .filter_map(|i| {
                    let t = ((i * ms) % 400) as f32 / 1000.0;
                    let y = 0.80 + (3.0 * t).min(0.17) - (1.7 * (t - 0.2)).clamp(0.0, 0.17);
                    let p = Vec3::new(0.0, y, 1.3);
                    one(&mut f, T + ms * 1000 * i, p, p - FEET, FEET, true)
                })
                .count();
            assert!((2..=3).contains(&hits), "{ms}: {hits}");
        }
    }

    /// Three jabs in 1.2 s from `t` on that never leave them (the same as above), along `way` from `p`.
    fn jabs(f: &mut Fist, t: u64, p: Vec3, way: Vec3) -> usize {
        (0..36u64)
            .filter_map(|i| {
                let s = ((i * 33) % 400) as f32 / 1000.0;
                let p = p + way * ((3.0 * s).min(0.17) - (1.7 * (s - 0.2)).clamp(0.0, 0.17));
                one(f, t + 33_000 * i, p, p - FEET, FEET, true)
            })
            .filter(|b| b.hurts > 0)
            .count()
    }

    /// The controller at `y` ahead while the arm drawn ends at 0.95: three jabs of 30 cm in 1.2 s.
    fn past_the_arm(ms: u64, turned: f32, real: bool) -> usize {
        let mut f = Fist::NEW;
        let (s, c) = (libm::sinf(turned), libm::cosf(turned));
        // The headset's space turned from the world's: its axes as the world sees them.
        let axes = [
            Vec3::new(c, s, 0.0),
            Vec3::new(-s, c, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        (0..1200 / ms)
            .filter_map(|i| {
                let t = ((i * ms) % 400) as f32 / 1000.0;
                let y = 0.88 + (3.3 * t).min(0.3) - (2.5 * (t - 0.18)).clamp(0.0, 0.3);
                let p = Vec3::new(0.0, y.min(0.95), 1.3);
                let now = T + ms * 1000 * i;
                let r = Real {
                    us: now,
                    at: Vec3::new(y * s, y * c, 0.3),
                    axes,
                };
                let m = f.moved(now, Some((p, p - FEET)), FEET, real.then_some(r))?;
                f.step(now, m, FEET, &[somebody()], true).ok()
            })
            .count()
    }

    #[test]
    fn jabs_past_the_end_of_the_arm_drawn_all_hit() {
        for ms in [11, 22, 33] {
            // As the arm is drawn alone: what was seen in the game.
            assert!(past_the_arm(ms, 0.0, false) <= 1);
            for turned in [0.0, 1.0, 2.8] {
                let n = past_the_arm(ms, turned, true);
                assert_eq!(n, 3, "{ms} {turned}");
            }
        }
    }

    #[test]
    fn a_controller_that_goes_on_or_shakes_past_the_arm_hits_once() {
        let mut f = Fist::NEW;
        let axes = [
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        let hits = (0..60u64).filter_map(|i| {
            // In at 3.5 m/s past the arm's end, and there it shakes by 7 cm.
            let y = (0.3 + 0.077 * i as f32).min(1.3) - 0.07 * (i % 2) as f32 * f32::from(i > 15);
            let p = Vec3::new(0.0, y.min(0.95), 1.3);
            let now = T + 22_000 * i;
            let r = Real {
                us: now,
                at: Vec3::new(0.0, y, 0.3),
                axes,
            };
            let m = f.moved(now, Some((p, p - FEET)), FEET, Some(r))?;
            f.step(now, m, FEET, &[somebody()], true).ok()
        });
        assert_eq!(hits.count(), 1);
    }

    #[test]
    fn a_hand_that_pushed_and_closes_on_them_still_punches() {
        let mut f = Fist::NEW;
        // The open hand pushes up and ahead into them and stays there.
        let pushed = (0..9u64).filter_map(|i| {
            let s = (0.08 * i as f32).min(0.4);
            let p = Vec3::new(0.0, 0.5 + 0.75 * s, 0.9 + s);
            one(&mut f, T + 33_000 * i, p, p - FEET, FEET, false)
        });
        assert_eq!(pushed.filter(|b| b.hurts == 0).count(), 1);
        let ahead = Vec3::new(0.0, 1.0, 0.0);
        let n = jabs(&mut f, T + 300_000, Vec3::new(0.0, 0.8, 1.3), ahead);
        assert!((2..=3).contains(&n), "{n}");
    }

    #[test]
    fn a_straight_one_then_hooks_all_hit_but_not_the_way_out_behind_them() {
        let mut f = Fist::NEW;
        assert_eq!(swing_to(&mut f, 0.95), 1);
        let side = Vec3::new(1.0, 0.0, 0.0);
        // Slowly round to their side, never off them.
        for i in 0..9u64 {
            let p = Vec3::new(-0.021 * i as f32, 0.95, 1.3);
            assert!(one(&mut f, T + 1_020_000 + 33_000 * i, p, p - FEET, FEET, true).is_none());
        }
        let n = jabs(&mut f, T + 1_320_000, Vec3::new(-0.19, 0.95, 1.3), side);
        assert!((2..=3).contains(&n), "{n}");
        // Through them in one go, and back the same way.
        let mut f = Fist::NEW;
        let n = (0..40u64)
            .filter_map(|i| {
                let y = if i < 10 {
                    0.3 + 0.09 * i as f32
                } else {
                    (1.2 - 0.09 * (i as f32 - 16.0).max(0.0)).max(0.3)
                };
                let p = Vec3::new(0.0, y, 1.3);
                one(&mut f, T + 33_000 * i, p, p - FEET, FEET, true)
            })
            .count();
        assert_eq!(n, 1);
    }

    #[test]
    fn a_fist_that_shakes_on_them_hits_no_more() {
        let mut f = Fist::NEW;
        assert_eq!(swing_to(&mut f, 0.9), 1);
        let hits = (0..40u64).filter_map(|i| {
            let p = Vec3::new(0.0, 0.9 - 0.08 * (i % 2) as f32, 1.3);
            one(&mut f, T + 1_000_000 + 33_000 * i, p, p - FEET, FEET, true)
        });
        assert!(hits.count() <= 1);
    }

    /// A fist that goes in at 4 m/s and stays there until a second is over: how often it hit.
    fn swing_to(f: &mut Fist, end: f32) -> usize {
        (0..31u64)
            .filter_map(|i| {
                let p = Vec3::new(0.0, (0.3 + 0.132 * i as f32).min(end), 1.3);
                one(f, T + 33_000 * i, p, p - FEET, FEET, true)
            })
            .count()
    }

    #[test]
    fn an_open_hand_pushes_and_does_not_hurt() {
        let push = swing(&mut new(), T, 11, 2.6, 1.3, false);
        assert!(push.len() == 1 && push[0].hurts == 0);
        // Reaching out for somebody, or for their face.
        assert!(swing(&mut new(), T, 11, 1.3, 1.3, false).is_empty());
        assert!(swing(&mut new(), T, 11, 2.6, 1.68, false).is_empty());
    }

    #[test]
    fn walking_or_turning_into_somebody_is_no_blow() {
        let mut f = Fist::NEW;
        let own = Vec3::new(0.0, 0.3, 0.3);
        let hits = (0..80).filter_map(|i| {
            let feet = Vec3::new(0.0, i as f32 * 0.03, 1.0);
            one(&mut f, T + 11_000 * i, feet + own, own, feet, true)
        });
        assert_eq!(hits.count(), 0);
        // The stick turns the character: the hand goes round at 6 m/s, still in its axes.
        let mut f = Fist::NEW;
        let own = Vec3::new(0.0, 0.9, 0.3);
        let hits = (0..40).filter_map(|i| {
            let a = -1.0 + i as f32 * 0.073;
            let p = FEET + Vec3::new(0.9 * libm::sinf(a), 0.9 * libm::cosf(a), 0.3);
            one(&mut f, T + 11_000 * i, p, own, FEET, true)
        });
        assert_eq!(hits.count(), 0);
    }

    #[test]
    fn a_hand_found_again_is_no_blow() {
        let mut f = Fist::NEW;
        let at = |y: f32| Vec3::new(0.0, y, 1.3);
        assert!(one(&mut f, T, at(0.2), at(0.2) - FEET, FEET, true).is_none());
        // After half a second, and from far away.
        assert!(one(&mut f, T + 500_000, at(0.85), at(0.85) - FEET, FEET, true).is_none());
        let far = Vec3::new(1.0, 0.0, 1.3);
        assert!(one(&mut f, T + 530_000, far, far - FEET, FEET, true).is_none());
    }

    #[test]
    fn fists_knock_out_and_do_not_kill() {
        assert_eq!(share(150, 150, 45), (45, false));
        assert_eq!(share(80, 150, 45), (20, true));
        assert_eq!(share(50, 150, 45), (0, true));
        // Who is dead is not knocked out, and a push is no blow.
        assert_eq!(share(0, 150, 45), (45, false));
        assert_eq!(share(20, 150, 0), (0, false));
    }

    #[test]
    fn two_fists_before_the_face_cover_and_one_does_not() {
        let look = Vec3::new(1.0, 0.0, 0.0);
        let (l, r) = (Vec3::new(0.25, 0.12, -0.1), Vec3::new(0.25, -0.12, -0.1));
        assert!(covered(look, [Some(l), Some(r)]));
        assert!(!covered(look, [Some(l), None]));
        assert!(!covered(look, [Some(l), Some(Vec3::new(0.2, -0.3, -0.6))]));
        // Looked down at, the same hands are over the eyes.
        let down = Vec3::new(0.6, 0.0, -0.8);
        assert!(!covered(
            down,
            [Some(l + Vec3::new(0.0, 0.0, 0.3)), Some(r)]
        ));
        let mut g = Guard::NEW;
        assert!(!g.wants(true, T) && !g.wants(true, T + 50_000) && g.wants(true, T + 90_000));
        assert!(g.wants(false, T + 200_000) && !g.wants(false, T + 400_000));
        assert!(!g.wants(true, T + 410_000));
    }
}
