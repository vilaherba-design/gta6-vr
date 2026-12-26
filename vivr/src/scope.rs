//! Telescopic sights (`scope`, 0.9.186). The lens of a sniper rifle is painted glass: nothing is
//! seen through it. With the rifle brought to the eye, the game draws its picture from the
//! muzzle, along the barrel and with a narrow field of view (viewport.rs, lib.rs), and the host
//! (0.5.47) shows it as what is seen in the scope: a round picture with a cross, black around it.
//! Here: whether the eye is at the scope, and where the barrel points, a little steadied.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use viper_rt::math::Vec3;

static ON: AtomicBool = AtomicBool::new(true);
static ZOOM: AtomicU32 = AtomicU32::new(4.0f32.to_bits());

/// Times the eye came to a scope, for the log.
pub static TIMES: AtomicU32 = AtomicU32::new(0);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}
pub fn set_zoom(z: f32) {
    if z.is_finite() {
        ZOOM.store(z.clamp(ZOOM_MIN, ZOOM_MAX).to_bits(), Ordering::Relaxed);
    }
}
pub fn zoom() -> f32 {
    f32::from_bits(ZOOM.load(Ordering::Relaxed))
}
pub const ZOOM_MIN: f32 = 2.0;
pub const ZOOM_MAX: f32 = 10.0;

/// The round picture as the eye sees it: its radius (m) at `AT_M` from the head.
pub const RADIUS_M: f32 = 0.34;
pub const AT_M: f32 = 1.0;
/// The mark's kind for the host (guide.rs has 0 and 1): its low byte, with a hundredth of the
/// zoom above it.
pub const KIND: u32 = 2;
pub fn kind(zoom: f32) -> u32 {
    KIND | ((zoom * 100.0) as u32) << 8
}
/// The game draws no camera narrower than this (degrees; seen in the game). For more zoom the host
/// shows the middle of the picture.
const FOV_LEAST: f32 = 11.5;

/// The scope's line is this far over the barrel's.
const OVER_M: f32 = 0.07;
/// The eye this near that line is at the scope; further than the second, no longer.
const NEAR_M: [f32; 2] = [0.09, 0.14];
/// The eye is this far behind the muzzle.
const BEHIND_M: [f32; 2] = [0.35, 1.7];
/// The head looks along the barrel within this (cosines: 20 and 30 degrees).
const ALONG: [f32; 2] = [0.940, 0.866];
/// For this long before it starts (us).
const HELD_US: u64 = 120_000;
/// The hand's tremble is taken out over this long (s), less the faster the barrel turns.
const STEADY_S: f32 = 0.12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// From the eye to where the picture is taken, and along what (world).
    pub by: Vec3,
    pub dir: Vec3,
}

#[derive(Clone, Copy)]
pub struct Scope {
    since_us: u64,
    last_us: u64,
    on: bool,
    dir: Vec3,
    /// The rifle in the hand (muzzle and barrel, in the hand's axes) as last seen well, and when.
    held: Option<([f32; 3], [f32; 3])>,
    well_us: u64,
}

/// The hand that holds the rifle: from the eye, along its fingers and to its thumb (world).
pub type Hand = (Vec3, Vec3, Vec3);

/// As the game's own aim starts it says for some tenths of a second that the rifle is where its
/// animation has it: a jump of more than this (m; a sine) that the hand did not make is not
/// believed for this long (us).
const JUMP_M: f32 = 0.06;
const JUMP_TURN: f32 = 0.10;
const JUMP_US: u64 = 1_200_000;

fn axes((_, a, t): Hand) -> Option<[Vec3; 3]> {
    let a = a * (1.0 / a.length().max(1e-3));
    let t = t - a * t.dot(a);
    if t.length() < 0.1 || !t.is_finite() || !a.is_finite() {
        return None;
    }
    let t = t * (1.0 / t.length());
    Some([
        a,
        t,
        Vec3::new(
            a.y * t.z - a.z * t.y,
            a.z * t.x - a.x * t.z,
            a.x * t.y - a.y * t.x,
        ),
    ])
}

impl Scope {
    pub const NEW: Scope = Scope {
        since_us: 0,
        last_us: 0,
        on: false,
        dir: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        held: None,
        well_us: 0,
    };

    fn off(&mut self) {
        self.on = false;
        self.since_us = 0;
        self.held = None;
    }

    /// The rifle's muzzle and barrel (world) as the game says, or, while it says the rifle jumped
    /// and the hand did not, as the hand holds it.
    pub fn line(
        &mut self,
        now_us: u64,
        eye: Vec3,
        hand: Option<Hand>,
        muzzle: Vec3,
        dir: Vec3,
    ) -> (Vec3, Vec3) {
        let Some((at, ax)) = hand
            .filter(|_| self.on)
            .and_then(|h| Some((eye + h.0, axes(h)?)))
        else {
            self.held = None;
            return (muzzle, dir);
        };
        let world = |v: [f32; 3]| ax[0] * v[0] + ax[1] * v[1] + ax[2] * v[2];
        if let Some((m, d)) = self.held {
            let (m, d) = (at + world(m), world(d));
            let jumped = (m - muzzle).length() > JUMP_M || (d - dir).length() > JUMP_TURN;
            if jumped && now_us.saturating_sub(self.well_us) < JUMP_US {
                return (m, d);
            }
        }
        let own = |v: Vec3| ax.map(|a| v.dot(a));
        self.held = Some((own(muzzle - at), own(dir)));
        self.well_us = now_us;
        (muzzle, dir)
    }

    /// Each call: the eyes' middle and where the head looks, and the scoped rifle's muzzle and
    /// barrel (world). What is seen in the scope, while the eye is at it.
    pub fn step(
        &mut self,
        now_us: u64,
        eye: Vec3,
        look: Vec3,
        muzzle: Vec3,
        dir: Vec3,
    ) -> Option<View> {
        // Not asked for a while (the rifle put away, a menu): it starts again.
        if now_us.saturating_sub(self.last_us) > 200_000 {
            self.off();
        }
        let dt = (now_us.saturating_sub(self.last_us) as f32 / 1e6).min(0.1);
        self.last_us = now_us;
        if !(eye.is_finite() && look.is_finite() && muzzle.is_finite() && dir.is_finite())
            || dir.length() < 0.5
        {
            self.off();
            return None;
        }
        let k = usize::from(self.on);
        let to = eye - (muzzle + Vec3::new(0.0, 0.0, OVER_M));
        let behind = -to.dot(dir);
        let aside = (to + dir * behind).length();
        let there = aside < NEAR_M[k]
            && behind > BEHIND_M[0]
            && behind < BEHIND_M[1]
            && look.dot(dir) > ALONG[k];
        if !there {
            self.off();
            return None;
        }
        if self.since_us == 0 {
            self.since_us = now_us.max(1);
        }
        if !self.on {
            if now_us.saturating_sub(self.since_us) < HELD_US {
                return None;
            }
            self.on = true;
            TIMES.fetch_add(1, Ordering::Relaxed);
            self.dir = dir;
        } else {
            // A degree away it follows at once; the tremble of a hand is tenths of one.
            let away = (dir - self.dir).length() / 0.0175;
            let part = (dt / STEADY_S * (1.0 + 6.0 * away)).clamp(0.0, 1.0);
            let d = self.dir + (dir - self.dir) * part;
            self.dir = d * (1.0 / d.length().max(0.01));
        }
        Some(View {
            by: muzzle + dir * 0.06 - eye,
            dir: self.dir,
        })
    }
}

/// The picture's vertical field of view (degrees) for `zoom` times.
pub fn fov(zoom: f32) -> f32 {
    (2.0 * libm::atanf(RADIUS_M / AT_M / zoom.clamp(ZOOM_MIN, ZOOM_MAX)).to_degrees())
        .max(FOV_LEAST)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AHEAD: Vec3 = Vec3 {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };

    #[test]
    fn the_eye_at_the_scope_sees_through_it() {
        let mut s = Scope::NEW;
        let muzzle = Vec3::new(0.0, 0.9, 1.6);
        let at = Vec3::new(0.03, 0.0, 1.68);
        assert!(s.step(1_000_000, at, AHEAD, muzzle, AHEAD).is_none());
        assert!(s.step(1_060_000, at, AHEAD, muzzle, AHEAD).is_none());
        let v = s.step(1_130_000, at, AHEAD, muzzle, AHEAD).unwrap();
        assert!(v.by.y > 0.9 && v.dir == AHEAD);
        // A little away it stays, further it goes, and it does not start again from there.
        assert!(s
            .step(
                1_140_000,
                at + Vec3::new(0.08, 0.0, 0.0),
                AHEAD,
                muzzle,
                AHEAD
            )
            .is_some());
        assert!(s
            .step(
                1_150_000,
                at + Vec3::new(0.20, 0.0, 0.0),
                AHEAD,
                muzzle,
                AHEAD
            )
            .is_none());
        for k in 0..40 {
            assert!(s
                .step(
                    1_200_000 + k * 10_000,
                    at + Vec3::new(0.08, 0.0, 0.0),
                    AHEAD,
                    muzzle,
                    AHEAD
                )
                .is_none());
        }
    }

    #[test]
    fn a_rifle_at_the_hip_or_to_a_side_is_no_scope() {
        let mut s = Scope::NEW;
        let side = Vec3::new(0.6, 0.8, 0.0);
        for k in 0..100 {
            let now = 1_000_000 + k * 10_000;
            assert!(s
                .step(
                    now,
                    Vec3::new(0.0, 0.0, 1.68),
                    AHEAD,
                    Vec3::new(0.2, 0.9, 1.2),
                    AHEAD
                )
                .is_none());
        }
        for k in 0..100 {
            let now = 3_000_000 + k * 10_000;
            assert!(s
                .step(
                    now,
                    side * -0.9 + Vec3::new(0.0, 0.0, 1.68),
                    AHEAD,
                    Vec3::new(0.0, 0.0, 1.61),
                    side
                )
                .is_none());
        }
    }

    #[test]
    fn a_tremble_is_steadied_and_a_turn_followed() {
        let mut s = Scope::NEW;
        let at = Vec3::new(0.0, 0.0, 1.68);
        let muzzle = Vec3::new(0.0, 0.9, 1.6);
        let turned = |deg: f32| {
            Vec3::new(
                libm::sinf(deg.to_radians()),
                libm::cosf(deg.to_radians()),
                0.0,
            )
        };
        s.step(1_000_000, at, AHEAD, muzzle, AHEAD);
        s.step(1_100_000, at, AHEAD, muzzle, AHEAD);
        s.step(1_200_000, at, AHEAD, muzzle, AHEAD);
        let mut most = 0.0f32;
        for k in 0..100u64 {
            let v = s
                .step(
                    1_210_000 + k * 11_000,
                    at,
                    AHEAD,
                    muzzle,
                    turned(if k % 2 == 0 { 0.1 } else { -0.1 }),
                )
                .unwrap();
            most = most.max(libm::asinf(v.dir.x).to_degrees().abs());
        }
        assert!(most < 0.03, "{most}");
        let mut v = None;
        for k in 0..12u64 {
            v = s.step(2_310_000 + k * 11_000, at, AHEAD, muzzle, turned(4.0));
        }
        assert!((libm::asinf(v.unwrap().dir.x).to_degrees() - 4.0).abs() < 0.3);
    }

    #[test]
    fn a_jump_the_hand_did_not_make_is_not_believed() {
        let mut s = Scope::NEW;
        let (eye, muzzle) = (Vec3::new(0.0, 0.0, 1.68), Vec3::new(0.0, 0.9, 1.6));
        let hand = |z: f32| Some((Vec3::new(0.0, 0.3, z), AHEAD, Vec3::new(0.0, 0.0, 1.0)));
        for k in 0..20u64 {
            let (m, d) = s.line(1_000_000 + k * 20_000, eye, hand(-0.14), muzzle, AHEAD);
            s.step(1_000_000 + k * 20_000, eye, AHEAD, m, d);
        }
        assert!(s.on);
        // The game's animation: 20 cm lower for three tenths of a second.
        let low = muzzle - Vec3::new(0.0, 0.2, 0.2);
        for k in 0..15u64 {
            let now = 1_400_000 + k * 20_000;
            let (m, d) = s.line(now, eye, hand(-0.14), low, AHEAD);
            assert!((m - muzzle).length() < 1e-3 && s.step(now, eye, AHEAD, m, d).is_some());
        }
        // The hand lowers the rifle meanwhile: that is seen at once.
        let (m, d) = s.line(1_720_000, eye, hand(-0.40), low, AHEAD);
        assert!(s.step(1_720_000, eye, AHEAD, m, d).is_none());
        // And what goes on for long is believed.
        let mut s = Scope {
            on: true,
            ..Scope::NEW
        };
        s.line(1_000_000, eye, hand(-0.14), muzzle, AHEAD);
        assert_eq!(s.line(2_300_000, eye, hand(-0.14), low, AHEAD).0, low);
    }

    #[test]
    fn the_zoom_is_what_it_says() {
        assert!((fov(3.0) - 12.93).abs() < 0.05);
        assert!(fov(10.0) == FOV_LEAST && fov(2.0) < 20.0);
        assert!(kind(4.0) == 0x19002 && kind(2.5) & 0xff == KIND);
    }
}
