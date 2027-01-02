//! Things in the hand that are no weapon (`hand_tools`, 0.9.269): the binoculars, the fishing rod, the
//! flashlight. The game answers that the player is not armed with them, and this mod took the hands
//! for empty: the triggers made fists and the game never saw them, so nothing could be raised, cast
//! or lit. Here: which one is in the hand, the line in the water, and what is seen in the binoculars.
//!
//! That fists are for hands with nothing in them, be it a weapon or not, is as larp-vr does it
//! (GPL-3.0-or-later, github.com/egaliTechnology/larp-vr, `unarmed_fist_mode` in
//! `crates/larp-gpu/src/vr/mod.rs`), and that the fishing has the right stick whole
//! (`native_actions.rs`). No code of it is here.
//!
//! Controls of the game, as its guides have them: binoculars, LT raises them; flashlight, LT raises
//! it; rod, LT holds it out, RT held and let go casts, then the right stick goes round for the lure
//! and the reel, the left one fights the fish and B cuts the line.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use viper::Ped;
use viper_rt::command::{self as raw, Args};
use viper_rt::layout::game as cmd;
use viper_rt::math::Vec3;

use crate::scope::View;

static ON: AtomicBool = AtomicBool::new(true);
/// What is in the hand (hash; 0: nothing, or a weapon), and when it was last asked.
static HASH: AtomicU32 = AtomicU32::new(0);
static ASKED_US: AtomicU64 = AtomicU64::new(0);
/// What the game last answered, for the log.
static TOLD: AtomicU32 = AtomicU32::new(0);
/// When the line was last in the water, the eyes at the binoculars, the right hand busy with its tool.
static LINE_US: AtomicU64 = AtomicU64::new(0);
static LOOKS_US: AtomicU64 = AtomicU64::new(0);
static BUSY_US: AtomicU64 = AtomicU64::new(0);
/// When the left trigger was last pulled.
static PULL_US: AtomicU64 = AtomicU64::new(0);

/// An answer older than this (us) does not count.
const FRESH_US: u64 = 1_000_000;
/// Nor what the hook said, not said again for this long (us): a menu, no controllers.
const SAID_US: u64 = 300_000;

fn said(at: &AtomicU64, now_us: u64) -> bool {
    let at = at.load(Ordering::Relaxed);
    at != 0 && now_us.saturating_sub(at) < SAID_US
}

fn say(at: &AtomicU64, yes: bool, now_us: u64) {
    at.store(if yes { now_us.max(1) } else { 0 }, Ordering::Relaxed);
}

/// The items' hashes, from the inventory (log of 2027-01-02, build 1.0.2.1).
const FLASHLIGHT: u32 = 0xEBA4_BBDE;
const ROD: u32 = 0xCCCA_787D;
const BINOCULARS: u32 = 0xA120_AF7B;
/// `GROUP_HELD`, the group of the three: whatever else is in it is no weapon either.
const GROUP_HELD: u32 = 0xC715_F939;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Flashlight,
    Rod,
    Binoculars,
    Other,
}

fn known(hash: u32) -> Option<Tool> {
    match hash {
        FLASHLIGHT => Some(Tool::Flashlight),
        ROD => Some(Tool::Rod),
        BINOCULARS => Some(Tool::Binoculars),
        _ => None,
    }
}

fn of(hash: u32) -> Option<Tool> {
    known(hash).or((hash != 0).then_some(Tool::Other))
}

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Ten times a second on the home thread: what the player has in the hand, `weapon` (0: none) being
/// what counts as one.
pub fn look(me: &Ped<'_>, weapon: u32, now_us: u64) {
    let mut hash = 0u32;
    if weapon == 0 {
        if let Ok(h) = me.handle() {
            let mut a = Args::new();
            a.handle(h)
                .ptr(core::ptr::from_mut(&mut hash))
                .i32(0)
                .bool(false);
            // SAFETY: GET_CURRENT_PED_WEAPON is (Handle, u32*, i32 slot, bool) -> bool, as VIper's
            // `weapon_in_hand` calls it; `hash` outlives the call.
            if !unsafe { raw::call(&cmd::GET_CURRENT_PED_WEAPON, &a, 1) }.bool()
                || hash == viper::weapons::UNARMED.hash()
                || hash == viper::weapons::HANDS.hash()
            {
                hash = 0;
            }
        }
    }
    let told = TOLD.swap(hash, Ordering::Relaxed);
    let tool = if hash == told {
        HASH.load(Ordering::Relaxed)
    } else {
        // SAFETY: a lookup the game itself does; only read.
        let group = unsafe { crate::holster::group(hash) };
        let is = known(hash).is_some() || group == Some(GROUP_HELD);
        if hash != 0 {
            viper::log!(
                "vr tool: {hash:#010x} in the hand, no weapon (group {:#010x}): {}",
                group.unwrap_or(0),
                match of(hash).filter(|_| is) {
                    Some(t) => alloc::format!("{t:?}, the triggers are the game's"),
                    None => "not one of these, the hands count as empty".into(),
                }
            );
        } else {
            viper::log!("vr tool: put away");
        }
        if is {
            hash
        } else {
            0
        }
    };
    tell_turn(now_us);
    HASH.store(tool, Ordering::Relaxed);
    ASKED_US.store(now_us.max(1), Ordering::Relaxed);
}

/// Its hash; 0 for none.
pub fn hash(now_us: u64) -> u32 {
    let fresh = now_us.saturating_sub(ASKED_US.load(Ordering::Relaxed)) < FRESH_US;
    if on() && fresh {
        HASH.load(Ordering::Relaxed)
    } else {
        0
    }
}

pub fn in_hand(now_us: u64) -> Option<Tool> {
    of(hash(now_us))
}

/// Whether there is one in the right hand.
pub fn out(now_us: u64) -> bool {
    hash(now_us) != 0
}

/// The game's own hold stays in the right hand (the prop's bone, the fingers, the solvers that put it
/// there): the phone's, and these'.
pub fn game_holds(now_us: u64) -> bool {
    crate::phone::out(now_us) || out(now_us)
}

/// The line is in the water: both sticks are the fishing's.
pub fn fishing(now_us: u64) -> bool {
    said(&LINE_US, now_us) && in_hand(now_us) == Some(Tool::Rod)
}

/// The eyes are at the binoculars.
pub fn looking(now_us: u64) -> bool {
    said(&LOOKS_US, now_us) && in_hand(now_us) == Some(Tool::Binoculars)
}

/// The right hand works with what it holds (raised, or the line out): its grip at a holster, as in a
/// cast over the shoulder, puts nothing away.
pub fn busy(now_us: u64) -> bool {
    said(&BUSY_US, now_us) && out(now_us)
}

/// For the game's own aim (reload.rs `Menu`): the binoculars raised are a scope.
pub fn is_optic(now_us: u64) -> bool {
    in_hand(now_us) == Some(Tool::Binoculars)
}

pub fn is_torch(now_us: u64) -> bool {
    in_hand(now_us) == Some(Tool::Flashlight)
}

/// What the controllers say: the triggers, B, and whether the player walks (the left stick pushed and
/// the right one, the reel, let be).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pulls {
    pub left: f32,
    pub right: f32,
    pub b: bool,
    pub walks: bool,
}

const PULLED: f32 = 0.5;
const LET_GO: f32 = 0.25;
/// The grip under this is open.
pub const GRIP_OPEN: f32 = 0.3;
/// Who walks this far (m) no longer fishes. Only what is walked counts: a boat goes by itself.
const WALKED_M: f32 = 1.5;
/// B cuts the line, and the sticks and buttons stay the game's until this long (us) after it is let go:
/// sooner, the host would take it for its own B on foot and the game might not see it.
const CUT_US: u64 = 250_000;

/// The rod's line: out from a cast (the right trigger let go with the left one held) until B, a walk
/// or the rod put away.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    drawn: bool,
    out: bool,
    /// Where the player was last, and how far they have walked since the cast.
    at: Option<Vec3>,
    walked: f32,
    /// B was last down then.
    b_us: u64,
}

impl Line {
    pub const NEW: Line = Line {
        drawn: false,
        out: false,
        at: None,
        walked: 0.0,
        b_us: 0,
    };

    /// Each call; `at`: the player's place (world). `rod`: it is in the hand, and nothing else is
    /// going on.
    pub fn step(&mut self, now_us: u64, rod: bool, p: Pulls, at: Vec3) -> bool {
        if !rod {
            *self = Line::NEW;
            return false;
        }
        if p.left < LET_GO {
            self.drawn = false;
        } else if p.left > PULLED && p.right > PULLED {
            self.drawn = true;
        } else if self.drawn && p.right < LET_GO {
            self.drawn = false;
            self.out = true;
            self.walked = 0.0;
            self.b_us = 0;
        }
        let last = self.at.replace(at);
        if !self.out {
            return false;
        }
        let gone = last.map_or(0.0, |l| (at - l).length());
        if p.walks && gone.is_finite() {
            self.walked += gone;
        }
        if p.b {
            self.b_us = now_us.max(1);
        }
        let cut = !p.b && self.b_us != 0 && now_us.saturating_sub(self.b_us) > CUT_US;
        if cut || self.walked > WALKED_M {
            self.out = false;
        }
        self.out
    }

    /// [`Line::step`] with the rod that is in the hand, for the rest of the mod.
    pub fn tick(&mut self, now_us: u64, free: bool, p: Pulls, at: Vec3) {
        let rod = free && in_hand(now_us) == Some(Tool::Rod);
        let out = self.step(now_us, rod, p, at);
        say(&LINE_US, out, now_us);
        say(&BUSY_US, out || p.left > LET_GO, now_us);
        if p.left > TOUCHED && is_torch(now_us) {
            PULL_US.store(now_us, Ordering::Relaxed);
        }
    }
}

/// How a thing lies in the hand: its turn and place in the hand's axes.
pub type Lies = ([f32; 4], Vec3);

/// (0.9.277) The flashlight as it lies in the hand before it is raised. The game raises it turned
/// round, in a fist at the shoulder; the hand here is the controller's, and the light fell on the
/// player's own arm (seen in the game with 0.9.274). So it stays as it was. Learnt each time it is
/// drawn, with the trigger open and the thing still; until then, as it was the last time.
#[derive(Clone, Copy, Debug)]
pub struct Torch {
    kept: Option<Lies>,
    /// Learnt since it was drawn.
    learnt: bool,
    /// What was seen last, and since when it has been so.
    seen: Option<Lies>,
    since_us: u64,
    drawn_us: u64,
    last_us: u64,
}

/// The left trigger pulled more than this may raise it.
const TOUCHED: f32 = 0.05;
/// It lies still in the hand only this long (us) after it was drawn.
const DRAWN_US: u64 = 1_200_000;
/// The trigger is open for this long (us) before it is learnt: it comes down again meanwhile.
const LOWERED_US: u64 = 1_000_000;
/// And still for this long (us): this near to it in turn (the cosine of half of 3 degrees) and place (m).
const STILL_US: u64 = 300_000;
const STILL_COS: f32 = 0.99966;
const STILL_M: f32 = 0.005;
/// Not asked for this long (us), it was out of the hand.
const GONE_US: u64 = 1_000_000;

impl Torch {
    pub const NEW: Torch = Torch {
        kept: None,
        learnt: false,
        seen: None,
        since_us: 0,
        drawn_us: 0,
        last_us: 0,
    };

    /// Each pose with it in the hand: `lies`, as the game has it; `pull_us`, when the left trigger was
    /// last pulled. How it is to lie; `None`: as it does.
    pub fn step(&mut self, now_us: u64, pull_us: u64, lies: Lies) -> Option<Lies> {
        if now_us.saturating_sub(self.last_us) > GONE_US {
            *self = Torch {
                kept: self.kept,
                since_us: now_us,
                drawn_us: now_us,
                ..Torch::NEW
            };
        }
        self.last_us = now_us;
        let finite = lies.0.iter().all(|v| v.is_finite()) && lies.1.is_finite();
        // (Just as it is kept, it may be this mod's own, which the game did not pose anew.)
        if !finite || self.kept.is_some_and(|k| own(k, lies)) {
            return self.kept;
        }
        if !self.seen.is_some_and(|s| same(s, lies)) {
            self.seen = Some(lies);
            self.since_us = now_us;
        }
        // (The pull may be of a clock read a moment later than this one.)
        let lowered = now_us.saturating_sub(pull_us) > LOWERED_US && pull_us <= now_us;
        let drawn = now_us.saturating_sub(self.drawn_us) > DRAWN_US;
        if !self.learnt && drawn && lowered && now_us.saturating_sub(self.since_us) > STILL_US {
            self.kept = Some(lies);
            self.learnt = true;
        }
        self.kept
    }
}

/// The cosine of half the turn between two.
fn alike(a: [f32; 4], b: [f32; 4]) -> f32 {
    a.iter().zip(&b).map(|(x, y)| x * y).sum::<f32>().abs()
}

/// Within half a degree and 2 mm.
fn own(a: Lies, b: Lies) -> bool {
    alike(a.0, b.0) > 0.999_990 && (a.1 - b.1).length() < 0.002
}

fn same(a: Lies, b: Lies) -> bool {
    alike(a.0, b.0) > STILL_COS && (a.1 - b.1).length() < STILL_M
}

/// How far (degrees, and one more; 0: not kept) the game has it turned from how it is kept, the most
/// since the log last said so.
static TURNED_DEG: AtomicU32 = AtomicU32::new(0);

/// [`Torch::step`] for the pose.
pub fn torch(torch: &mut Torch, now_us: u64, lies: Lies) -> Option<Lies> {
    let pull = PULL_US.load(Ordering::Relaxed);
    let kept = torch.step(now_us, pull, lies)?;
    if now_us.saturating_sub(pull) > SAID_US {
        return Some(kept);
    }
    let deg = 2.0 * libm::acosf(alike(kept.0, lies.0).min(1.0)).to_degrees();
    if deg.is_finite() {
        TURNED_DEG.fetch_max(deg as u32 + 1, Ordering::Relaxed);
    }
    Some(kept)
}

/// Said this many times at the most.
const TURN_LINES: u32 = 12;

/// On the home thread: the log of it, once for each time it is raised.
fn tell_turn(now_us: u64) {
    static LINES: AtomicU32 = AtomicU32::new(0);
    static SAID: AtomicU64 = AtomicU64::new(0);
    let pull = PULL_US.load(Ordering::Relaxed);
    if now_us.saturating_sub(pull) < LOWERED_US || SAID.swap(pull, Ordering::Relaxed) == pull {
        return;
    }
    let deg = TURNED_DEG.swap(0, Ordering::Relaxed);
    if deg > 0 && LINES.fetch_add(1, Ordering::Relaxed) < TURN_LINES {
        viper::log!("vr tool: raised, the game turned the flashlight {} degrees in the hand: kept as it was", deg - 1);
    }
}

/// The hand with the binoculars is at the eyes this near to them (m), and no longer further than the
/// second.
const NEAR_M: [f32; 2] = [0.20, 0.27];
/// And for this long (us) where it is not known.
const LOST_US: u64 = 400_000;
/// What is looked at is taken from this far ahead of the eyes (m), past the hands and the binoculars.
const AHEAD_M: f32 = 0.35;
/// The head's tremble is taken out of the small round picture over this long (s), less the faster it
/// turns. (Never out of the view around the head.)
const STEADY_S: f32 = 0.10;
const ZOOM_FIRST: f32 = 4.0;
/// The stick pushed up or down all the way makes the zoom this many times more or less in a second.
const ZOOM_RATE: f32 = 2.5;
const STICK_REST: f32 = 0.35;

/// What is seen in the binoculars.
#[derive(Clone, Copy, Debug)]
pub struct Optic {
    on: bool,
    last_us: u64,
    /// The hand was last seen at the eyes then.
    near_us: u64,
    dir: Vec3,
    zoom: f32,
}

impl Optic {
    pub const NEW: Optic = Optic {
        on: false,
        last_us: 0,
        near_us: 0,
        dir: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        zoom: ZOOM_FIRST,
    };

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn off(&mut self) {
        self.on = false;
        LOOKS_US.store(0, Ordering::Relaxed);
    }

    /// Each call with the binoculars in the hand: where the head looks (world), the left trigger, how
    /// far the right hand is from the eyes' middle, and the right stick's push ahead.
    pub fn step(
        &mut self,
        now_us: u64,
        look: Vec3,
        trigger: f32,
        hand_m: Option<f32>,
        stick_y: f32,
    ) -> Option<View> {
        let gap = now_us.saturating_sub(self.last_us);
        self.last_us = now_us;
        if gap > 300_000 {
            self.on = false;
        }
        let was = self.on;
        let k = usize::from(was);
        let near = match hand_m {
            Some(d) => d < NEAR_M[k],
            // Right at the headset its cameras may lose the controller for a moment.
            None => was && now_us.saturating_sub(self.near_us) < LOST_US,
        };
        if near && hand_m.is_some() {
            self.near_us = now_us;
        }
        let raised = trigger > [PULLED, LET_GO][k] || near;
        let l = look.length();
        self.on = raised && l.is_finite() && l > 0.5;
        say(&LOOKS_US, self.on, now_us);
        if !self.on {
            return None;
        }
        let look = look * (1.0 / l);
        let dt = (gap as f32 / 1e6).min(0.1);
        if was {
            let away = (look - self.dir).length() / 0.0175;
            let part = (dt / STEADY_S * (1.0 + 6.0 * away)).clamp(0.0, 1.0);
            let d = self.dir + (look - self.dir) * part;
            self.dir = d * (1.0 / d.length().max(0.01));
            if stick_y.is_finite() && stick_y.abs() > STICK_REST {
                let times = libm::powf(ZOOM_RATE, stick_y.clamp(-1.0, 1.0) * dt);
                self.zoom =
                    (self.zoom * times).clamp(crate::scope::ZOOM_MIN, crate::scope::ZOOM_MAX);
            }
        } else {
            self.dir = look;
        }
        Some(View {
            by: self.dir * AHEAD_M,
            dir: self.dir,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Vec3 = Vec3 {
        x: 10.0,
        y: 20.0,
        z: 3.0,
    };
    const AHEAD: Vec3 = Vec3 {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };

    fn pulls(left: f32, right: f32) -> Pulls {
        Pulls {
            left,
            right,
            ..Pulls::default()
        }
    }

    #[test]
    fn the_three_are_told_apart() {
        assert_eq!(of(0), None);
        assert_eq!(of(0xEBA4_BBDE), Some(Tool::Flashlight));
        assert_eq!(of(0xCCCA_787D), Some(Tool::Rod));
        assert_eq!(of(0xA120_AF7B), Some(Tool::Binoculars));
        assert_eq!(of(1), Some(Tool::Other));
    }

    /// Casts at 1 s, seen after it.
    fn cast() -> Line {
        let mut l = Line::NEW;
        l.step(900_000, true, pulls(1.0, 1.0), HERE);
        assert!(l.step(1_000_000, true, pulls(1.0, 0.0), HERE));
        l
    }

    #[test]
    fn a_cast_puts_the_line_out_until_b_is_let_go() {
        let mut l = Line::NEW;
        // The right trigger alone casts nothing.
        for p in [pulls(0.0, 1.0), pulls(0.0, 0.0), pulls(1.0, 0.0)] {
            assert!(!l.step(1, true, p, HERE));
        }
        let mut l = cast();
        // It stays out with the triggers let go, and with a pull to hook the fish.
        for p in [pulls(0.0, 0.0), pulls(0.0, 1.0), pulls(0.0, 0.0)] {
            assert!(l.step(2_000_000, true, p, HERE));
        }
        // B is the game's while it is down and a moment after.
        let b = Pulls {
            b: true,
            ..Pulls::default()
        };
        assert!(l.step(3_000_000, true, b, HERE) && l.step(4_000_000, true, b, HERE));
        assert!(l.step(4_100_000, true, Pulls::default(), HERE));
        assert!(!l.step(4_300_000, true, Pulls::default(), HERE));
        assert!(!l.step(4_400_000, true, Pulls::default(), HERE));
    }

    #[test]
    fn a_walk_or_the_rod_put_away_end_the_fishing_and_a_boat_does_not() {
        let walks = Pulls {
            walks: true,
            ..Pulls::default()
        };
        let mut l = cast();
        for k in 1..100u8 {
            let at = HERE + AHEAD * f32::from(k);
            assert!(l.step(2_000_000, true, Pulls::default(), at));
        }
        let there = HERE + AHEAD * 99.0;
        assert!(l.step(3_000_000, true, walks, there + AHEAD));
        assert!(!l.step(3_100_000, true, walks, there + AHEAD * 2.0));
        let mut l = cast();
        assert!(!l.step(2_000_000, false, Pulls::default(), HERE));
        assert!(!l.step(2_100_000, true, Pulls::default(), HERE));
    }

    #[test]
    fn a_controller_lost_for_a_moment_at_the_headset_keeps_the_view() {
        let mut o = Optic::NEW;
        let mut see = |us, d| o.step(us, AHEAD, 0.0, d, 0.0).is_some();
        assert!(!see(900_000, None) && see(1_000_000, Some(0.15)));
        assert!(see(1_200_000, None) && !see(1_450_000, None));
    }

    #[test]
    fn the_left_trigger_or_the_hand_at_the_eyes_raises_the_binoculars() {
        let mut o = Optic::NEW;
        let mut now = 1_000_000;
        let mut step = |o: &mut Optic, t, d| {
            now += 20_000;
            o.step(now, AHEAD, t, d, 0.0).is_some()
        };
        assert!(!step(&mut o, 0.0, None) && !step(&mut o, 0.0, Some(0.45)));
        assert!(step(&mut o, 1.0, Some(0.45)) && step(&mut o, 0.3, None));
        assert!(!step(&mut o, 0.1, None));
        // By the hand, with room to move once there.
        assert!(!step(&mut o, 0.0, Some(0.25)) && step(&mut o, 0.0, Some(0.15)));
        assert!(step(&mut o, 0.0, Some(0.25)) && !step(&mut o, 0.0, Some(0.30)));
    }

    #[test]
    fn the_flashlight_raised_lies_as_it_did_before() {
        let low = ([0.0, 0.0, 0.0, 1.0], Vec3::new(0.05, 0.02, 0.0));
        let high = ([1.0, 0.0, 0.0, 0.0], Vec3::new(0.05, -0.02, 0.0));
        let mut t = Torch::NEW;
        let mut now = 5_000_000;
        let mut hold = |t: &mut Torch, lies: Lies, pulled: bool, ms: u64| {
            let pull = now;
            let mut out = None;
            for _ in 0..ms / 20 {
                now += 20_000;
                out = t.step(now, if pulled { now } else { pull.min(1) }, lies);
            }
            out
        };
        // Drawn already raised: not known yet.
        assert_eq!(hold(&mut t, high, true, 2000), None);
        // Lowered and still, it is learnt; raised, it stays so.
        assert_eq!(hold(&mut t, low, false, 2000), Some(low));
        assert_eq!(hold(&mut t, high, true, 1500), Some(low));
        assert_eq!(hold(&mut t, high, false, 1500), Some(low));
        // Out of the hand and back, raised: as the last time.
        let back = 60_000_000;
        assert_eq!(t.step(back, back, high), Some(low));
        // A value that is no number is not kept.
        let bad = ([f32::NAN; 4], low.1);
        assert_eq!(Torch::NEW.step(back, 1, bad), None);
    }

    #[test]
    fn the_zoom_goes_with_the_stick_and_stays() {
        let mut o = Optic::NEW;
        let mut now = 1_000_000;
        let mut hold = |o: &mut Optic, y: f32, t: f32| {
            for _ in 0..200 {
                now += 20_000;
                o.step(now, AHEAD, t, None, y);
            }
            o.zoom()
        };
        assert_eq!(hold(&mut o, 0.2, 1.0), ZOOM_FIRST);
        assert_eq!(hold(&mut o, 1.0, 1.0), crate::scope::ZOOM_MAX);
        // Not raised, the stick is not the zoom's.
        assert_eq!(hold(&mut o, -1.0, 0.0), crate::scope::ZOOM_MAX);
        assert_eq!(hold(&mut o, -1.0, 1.0), crate::scope::ZOOM_MIN);
    }

    #[test]
    fn a_tremble_is_steadied_and_a_turn_followed() {
        let turned = |deg: f32| {
            let r = deg.to_radians();
            Vec3::new(libm::sinf(r), libm::cosf(r), 0.0)
        };
        let mut o = Optic::NEW;
        let mut most = 0.0f32;
        for k in 0..100u64 {
            let deg = if k % 2 == 0 { 0.1 } else { -0.1 };
            let v = o.step(1_000_000 + k * 11_000, turned(deg), 1.0, None, 0.0);
            if k > 20 {
                most = most.max(libm::asinf(v.unwrap().dir.x).to_degrees().abs());
            }
        }
        assert!(most < 0.04, "{most}");
        let mut v = None;
        for k in 100..115u64 {
            v = o.step(1_000_000 + k * 11_000, turned(5.0), 1.0, None, 0.0);
        }
        assert!((libm::asinf(v.unwrap().dir.x).to_degrees() - 5.0).abs() < 0.3);
    }
}
