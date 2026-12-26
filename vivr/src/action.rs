//! Each gun's own reload (0.9.181). A pistol loaded from empty has its slide drawn back by the
//! left hand (`rack_slide`), a pump shotgun is pumped after every shot (`pump_shots`), and what
//! has no magazine takes its rounds one by one (`loose_rounds`, reload.rs). Until the round is in
//! the chamber the host (0.5.44) keeps the controllers' right trigger from the game: the gun's
//! own rounds are never touched, so nothing is lost if this stops.
//!
//! No button: a pistol's slide comes with a hand that draws back beside it; the pump comes with
//! the hand that already holds the gun (twohand.rs) when it moves towards the grip. That a gun
//! asks for it after an empty clip or a shot, and which bones move, is as in **larp-vr** 0.9.34
//! by egaliTechnology (`gunplay.rs`, GPL-3.0-or-later); the gestures are this mod's own.
//!
//! In a gun's axes: x along the barrel, y to its left, z up, from its bone.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use viper_rt::math::Vec3;

/// VRG1 flag (host 0.5.44): the controllers' right trigger does not reach the game.
const GAME_NO_FIRE: u32 = 1 << 26;

static SLIDE_ON: AtomicBool = AtomicBool::new(true);
static PUMP_ON: AtomicBool = AtomicBool::new(true);
static BOLT_ON: AtomicBool = AtomicBool::new(true);
static LOOSE_ON: AtomicBool = AtomicBool::new(true);

pub fn set_slide(on: bool) {
    SLIDE_ON.store(on, Ordering::Relaxed);
}
pub fn slide_on() -> bool {
    SLIDE_ON.load(Ordering::Relaxed)
}
pub fn set_pump(on: bool) {
    PUMP_ON.store(on, Ordering::Relaxed);
}
pub fn pump_on() -> bool {
    PUMP_ON.load(Ordering::Relaxed)
}
pub fn set_bolt(on: bool) {
    BOLT_ON.store(on, Ordering::Relaxed);
}
pub fn bolt_on() -> bool {
    BOLT_ON.load(Ordering::Relaxed)
}
pub fn set_loose(on: bool) {
    LOOSE_ON.store(on, Ordering::Relaxed);
}
pub fn loose_on() -> bool {
    LOOSE_ON.load(Ordering::Relaxed)
}

/// What the hand moves on a gun.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Slide,
    Pump,
    /// The handle that draws a rifle's bolt back (0.9.183).
    Handle,
}

impl Kind {
    fn on(self) -> bool {
        match self {
            Kind::Slide => slide_on(),
            Kind::Pump => pump_on(),
            Kind::Handle => bolt_on(),
        }
    }
}

/// What the game's own model says of one gun (magazine.rs reads it), in the gun's axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    /// What the hand draws back on it, and where that is.
    pub part: Option<(Kind, Vec3)>,
    /// How far that goes back (m).
    pub travel: f32,
    /// How high its left hand's place is (a long gun).
    pub hold: Option<f32>,
    /// Where the left palm is with the magazine at the gun.
    pub load: Option<Vec3>,
    /// Where the magazine goes in, for the ring.
    pub mouth: Option<Vec3>,
}

/// An empty pistol's slide waits this much of its way back; the hand draws the rest.
const LOCKED: f32 = 0.75;

/// The slide is taken with the palm this near its line, and followed up to this far from it (m).
const NEAR_M: f32 = 0.11;
const FAR_M: f32 = 0.17;
/// How far the hand draws it (m).
const DRAW_M: f32 = 0.035;

/// The hand on the part: the farthest ahead it was, how far it was drawn (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Act {
    on: bool,
    from: f32,
    far: f32,
    pub now: f32,
    /// Where along the gun the hand took the part.
    grip: f32,
}

impl Act {
    pub const NEW: Act = Act {
        on: false,
        from: 0.0,
        far: 0.0,
        now: 0.0,
        grip: 0.0,
    };

    /// The palm on the gun, the part's place on it: `true` when it was drawn all the way.
    fn slide(&mut self, palm: Vec3, at: Vec3, kind: Kind, travel: f32) -> bool {
        // The hand is over the slide or behind it; a handle is one place.
        let d = palm - at;
        let (behind, ahead) = if kind == Kind::Slide {
            (-0.11, 0.06)
        } else {
            (-0.03, 0.03)
        };
        let draw = if kind == Kind::Slide {
            DRAW_M
        } else {
            (travel * 0.8).clamp(DRAW_M, 0.07)
        };
        let along = d.x.clamp(behind, ahead);
        // (A handle goes back with the hand, and the hand is measured from where it was.)
        let along = if self.on {
            d.x.clamp(behind - draw, ahead)
        } else {
            along
        };
        let off = (d - Vec3::new(along, 0.0, 0.015)).length();
        if off > if self.on { FAR_M } else { NEAR_M } {
            *self = Act::NEW;
            return false;
        }
        if !self.on {
            let grip = if kind == Kind::Slide {
                palm.x.clamp(at.x - 0.03, at.x + 0.04)
            } else {
                at.x
            };
            *self = Act {
                on: true,
                from: palm.x,
                grip,
                ..Act::NEW
            };
        }
        self.from = self.from.max(palm.x);
        self.now = ((self.from - palm.x) / draw).clamp(0.0, 1.0);
        self.now >= 1.0
    }

    /// How far the left palm is from the right one while it holds the gun (none: it does not):
    /// `true` when it came back and went ahead again.
    fn pump(&mut self, reach: Option<f32>, travel: f32) -> bool {
        let Some(reach) = reach.filter(|r| r.is_finite()) else {
            // Let go at the back: the pump goes home by itself.
            let done = self.on && self.far > 0.7;
            *self = Act::NEW;
            return done;
        };
        if !self.on {
            *self = Act {
                on: true,
                from: reach,
                ..Act::NEW
            };
        }
        if self.far < 0.3 {
            self.from = self.from.max(reach);
        }
        self.now = ((self.from - reach) / travel).clamp(0.0, 1.0);
        self.far = self.far.max(self.now);
        self.far > 0.7 && self.now < 0.35
    }
}

// --- The gun in the hand -------------------------------------------------------------------------

/// The gun whose model was read (magazine.rs tells it): its hash, kind (1 slide, 2 pump, 3 handle),
/// place, travel, the left hand's height, the palm with the magazine (NaN: not known).
static GUN: AtomicU32 = AtomicU32::new(0);
static KIND: AtomicU32 = AtomicU32::new(0);
static AT: [AtomicU32; 11] = [const { AtomicU32::new(0) }; 11];
/// The gun that has no round in its chamber (hash; 0 none).
static WANTS: AtomicU32 = AtomicU32::new(0);
/// Told on every pose call with both hands and a gun, and whether the player is on foot.
static READY_US: AtomicU64 = AtomicU64::new(0);
static ON_FOOT: AtomicBool = AtomicBool::new(false);
/// When the hand last had the slide or the handle (us).
static GRASP_US: AtomicU64 = AtomicU64::new(0);
static NOW: AtomicU32 = AtomicU32::new(0);
static SHOTS: AtomicU32 = AtomicU32::new(u32::MAX);
static RACKED: AtomicBool = AtomicBool::new(false);
/// For the log: asked for, done.
static ASKED: AtomicU32 = AtomicU32::new(0);
static DONE: AtomicU32 = AtomicU32::new(0);

const FRESH_US: u64 = 200_000;

pub fn set_on_foot(on: bool) {
    ON_FOOT.store(on, Ordering::Relaxed);
}

pub fn on_foot() -> bool {
    ON_FOOT.load(Ordering::Relaxed)
}

/// The part of the gun in the hand (home thread; none: nothing to move on it).
pub fn set_gun(hash: u32, info: Option<Info>) {
    let kind = match info.map(|i| i.part) {
        Some(Some((Kind::Slide, _))) => 1,
        Some(Some((Kind::Pump, _))) => 2,
        Some(Some((Kind::Handle, _))) => 3,
        Some(None) => 0,
        None => 9,
    };
    if GUN.load(Ordering::Acquire) == hash && KIND.load(Ordering::Relaxed) == kind {
        return;
    }
    GUN.store(0, Ordering::Release);
    WANTS.store(0, Ordering::Relaxed);
    SHOTS.store(u32::MAX, Ordering::Relaxed);
    if let Some(i) = info {
        let nan = Vec3::new(f32::NAN, f32::NAN, f32::NAN);
        let (at, load, mouth) = (
            i.part.map_or(nan, |p| p.1),
            i.load.unwrap_or(nan),
            i.mouth.unwrap_or(nan),
        );
        let all = [
            at.x,
            at.y,
            at.z,
            i.travel,
            i.hold.unwrap_or(f32::NAN),
            load.x,
            load.y,
            load.z,
            mouth.x,
            mouth.y,
            mouth.z,
        ];
        for (to, v) in AT.iter().zip(all) {
            to.store(v.to_bits(), Ordering::Relaxed);
        }
    }
    KIND.store(kind, Ordering::Relaxed);
    GUN.store(hash, Ordering::Release);
}

fn told(i: usize) -> f32 {
    f32::from_bits(AT[i].load(Ordering::Relaxed))
}

fn known(hash: u32) -> bool {
    hash != 0 && GUN.load(Ordering::Acquire) == hash && KIND.load(Ordering::Relaxed) != 9
}

/// How high above the line of the gun's bone the left hand holds `hash` up (m).
pub fn hold(hash: u32) -> Option<f32> {
    known(hash).then(|| told(4)).filter(|v| v.is_finite())
}

/// Where the left palm is on `hash` with a magazine at its place.
pub fn load(hash: u32) -> Option<Vec3> {
    known(hash)
        .then(|| Vec3::new(told(5), told(6), told(7)))
        .filter(|v| v.is_finite())
}

/// Where a magazine goes into `hash`.
pub fn mouth(hash: u32) -> Option<Vec3> {
    known(hash)
        .then(|| Vec3::new(told(8), told(9), told(10)))
        .filter(|v| v.is_finite())
}

/// The left hand has the slide or the handle now.
pub fn grasping(now_us: u64) -> bool {
    now_us.saturating_sub(GRASP_US.load(Ordering::Relaxed)) < 60_000
}

/// The part of `hash` and its place, if the hand works it.
pub fn part(hash: u32) -> Option<(Kind, Vec3)> {
    if hash == 0 || GUN.load(Ordering::Acquire) != hash {
        return None;
    }
    let kind = match KIND.load(Ordering::Relaxed) {
        1 => Kind::Slide,
        2 => Kind::Pump,
        3 => Kind::Handle,
        _ => return None,
    };
    let [x, y, z] = [0, 1, 2].map(told);
    kind.on().then_some((kind, Vec3::new(x, y, z)))
}

fn ask(hash: u32) {
    if WANTS.swap(hash, Ordering::Relaxed) != hash {
        ASKED.fetch_add(1, Ordering::Relaxed);
    }
}

/// The hand put rounds into an empty gun.
pub fn loaded_empty(hash: u32) {
    if part(hash).is_some() {
        ask(hash);
    }
}

/// The game itself loaded the gun: it did all of it.
pub fn loaded_by_game() {
    WANTS.store(0, Ordering::Relaxed);
}

/// The part that waits for the hand on the gun `hash`.
pub fn wants(hash: u32) -> Option<(Kind, Vec3)> {
    part(hash).filter(|_| WANTS.load(Ordering::Relaxed) == hash)
}

/// A pose call with both hands and the gun `hash`: `palm` on the gun, `reach` between the palms
/// while the left hand holds it. Gives how far the pump was drawn (m), for the hand on it, and
/// where on the gun the hand has the slide or the handle.
pub fn step(
    act: &mut Act,
    hash: u32,
    palm: Vec3,
    reach: Option<f32>,
    shots: u32,
    now_us: u64,
) -> (f32, Option<Vec3>) {
    READY_US.store(now_us, Ordering::Relaxed);
    let Some((kind, _)) = part(hash) else {
        *act = Act::NEW;
        return (0.0, None);
    };
    let seen = SHOTS.swap(shots, Ordering::Relaxed);
    if kind == Kind::Pump && seen != u32::MAX && seen != shots && ON_FOOT.load(Ordering::Relaxed) {
        ask(hash);
        *act = Act::NEW;
    }
    let Some((kind, at)) = wants(hash) else {
        *act = Act::NEW;
        NOW.store(0, Ordering::Relaxed);
        return (0.0, None);
    };
    let travel = told(3);
    let done = match kind {
        Kind::Slide | Kind::Handle => act.slide(palm, at, kind, travel),
        Kind::Pump => act.pump(reach, travel),
    };
    NOW.store(act.now.to_bits(), Ordering::Relaxed);
    if done {
        *act = Act::NEW;
        NOW.store(0, Ordering::Relaxed);
        WANTS.store(0, Ordering::Relaxed);
        DONE.fetch_add(1, Ordering::Relaxed);
        RACKED.store(true, Ordering::Relaxed);
        crate::kick::felt(3, true);
        return (0.0, None);
    }
    match kind {
        Kind::Pump => (act.now * travel, None),
        _ if !act.on => (0.0, None),
        _ => {
            GRASP_US.store(now_us, Ordering::Relaxed);
            let back = act.now
                * travel
                * if kind == Kind::Slide {
                    1.0 - LOCKED
                } else {
                    1.0
                };
            (0.0, Some(Vec3::new(act.grip - back, at.y, at.z)))
        }
    }
}

/// Once, after the hand did it (for the sound).
pub fn take_racked() -> bool {
    RACKED.swap(false, Ordering::Relaxed)
}

fn live(now_us: u64) -> bool {
    ON_FOOT.load(Ordering::Relaxed)
        && now_us.saturating_sub(READY_US.load(Ordering::Relaxed)) < FRESH_US
}

/// Where the moving part is to be seen (m back from its rest) on the gun `hash`; `None`: as the
/// game has it. A slide waits near the back, a pump and a handle at the front.
pub fn shown(hash: u32, now_us: u64) -> Option<f32> {
    let (kind, _) = wants(hash).filter(|_| live(now_us))?;
    let drawn = f32::from_bits(NOW.load(Ordering::Relaxed));
    Some(
        told(3)
            * if kind == Kind::Slide {
                LOCKED + (1.0 - LOCKED) * drawn
            } else {
                drawn
            },
    )
}

/// VRG1 flags.
pub fn flags(now_us: u64) -> u32 {
    let gun = GUN.load(Ordering::Acquire);
    if live(now_us) && wants(gun).is_some() && crate::reload::weapon() == gun {
        GAME_NO_FIRE
    } else {
        0
    }
}

/// For the log.
pub fn note() -> alloc::string::String {
    let on = |b: bool| if b { "on" } else { "off" };
    alloc::format!(
        " | each gun's own reload (slide {}, pump {}, bolt {}, loose rounds {}): asked for {} times, done by hand {}",
        on(slide_on()),
        on(pump_on()),
        on(bolt_on()),
        on(loose_on()),
        ASKED.load(Ordering::Relaxed),
        DONE.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Vec3 = Vec3 {
        x: 0.02,
        y: 0.0,
        z: 0.06,
    };

    #[test]
    fn a_slide_is_drawn_back() {
        let mut a = Act::NEW;
        // The hand comes up from the grip, over the slide, and draws back.
        assert!(!a.slide(AT + Vec3::new(0.0, 0.05, -0.20), AT, Kind::Slide, 0.04));
        assert_eq!(a, Act::NEW);
        assert!(!a.slide(AT + Vec3::new(0.0, 0.02, 0.03), AT, Kind::Slide, 0.04));
        assert!(!a.slide(AT + Vec3::new(-0.02, 0.02, 0.03), AT, Kind::Slide, 0.04));
        assert!(a.now > 0.5 && a.now < 0.6);
        assert!(a.slide(AT + Vec3::new(-0.04, 0.02, 0.03), AT, Kind::Slide, 0.04));
    }

    #[test]
    fn a_still_hand_on_the_slide_does_nothing() {
        let mut a = Act::NEW;
        for i in 0..100 {
            let sway = 0.01 * libm::sinf(i as f32);
            assert!(!a.slide(AT + Vec3::new(sway, 0.02, 0.03), AT, Kind::Slide, 0.04));
        }
        // Nor one that leaves to a side.
        assert!(!a.slide(AT + Vec3::new(0.0, 0.30, 0.0), AT, Kind::Slide, 0.04));
        assert_eq!(a, Act::NEW);
    }

    #[test]
    fn a_pump_goes_back_and_ahead() {
        let mut a = Act::NEW;
        for r in [0.33, 0.34, 0.30, 0.28] {
            assert!(!a.pump(Some(r), 0.07), "{r}");
        }
        assert!(a.now > 0.8);
        assert!(a.pump(Some(0.325), 0.07));
        // Half a stroke does nothing.
        let mut a = Act::NEW;
        for r in [0.34, 0.31, 0.34, 0.31, 0.34] {
            assert!(!a.pump(Some(r), 0.07));
        }
        // Let go at the back: it goes home.
        let mut a = Act::NEW;
        assert!(!a.pump(Some(0.34), 0.07) && !a.pump(Some(0.27), 0.07) && a.pump(None, 0.07));
        assert!(!a.pump(None, 0.07));
    }

    #[test]
    fn a_handle_is_followed_by_the_hand() {
        let mut a = Act::NEW;
        // Not from 11 cm behind it, as a slide's rear would be.
        assert!(!a.slide(AT + Vec3::new(-0.15, 0.0, 0.0), AT, Kind::Handle, 0.08));
        assert_eq!(a, Act::NEW);
        assert!(!a.slide(AT + Vec3::new(0.01, 0.02, 0.0), AT, Kind::Handle, 0.08));
        assert_eq!(a.grip, AT.x);
        assert!(!a.slide(AT + Vec3::new(-0.03, 0.02, 0.0), AT, Kind::Handle, 0.08));
        assert!(a.now > 0.5 && a.now < 0.7);
        assert!(a.slide(AT + Vec3::new(-0.06, 0.02, 0.0), AT, Kind::Handle, 0.08));
    }
}
