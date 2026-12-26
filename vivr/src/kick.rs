//! The gun kicks in the hands when it is fired (`gun_kick`: 0 none, 1 as meant, up to 2).
//!
//! The hands are the player's own, so the game's recoil never reached them. A shot strikes
//! springs that throw the gun up and back and bring it back to the controllers; held with both
//! hands it kicks less. Only the drawn hands and gun move, never the view. The next shot of a
//! burst leaves from where the gun is.
//!
//! The springs and how hard each kind of gun kicks are from **larp-vr** 0.9.34 by egaliTechnology
//! (https://github.com/egaliTechnology/larp-vr, `gunplay.rs`, GPL-3.0-or-later), changed for this
//! mod (25-12-2026): no locks nor memory on the pose call, worked on the two-hand twists.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use viper_rt::math::Vec3;

use crate::head::qmul;
use crate::head::rotate;
use crate::twohand::{part, Twist};

/// Of the springs: how fast they swing (rad/s) and how much of it is damped.
const SWING: f32 = 13.0;
const DAMP: f32 = 0.80;
/// At most this far: up and to the left (degrees), back (m).
const MOST: [f32; 3] = [38.0, 12.0, 0.10];
/// The pellets of one shot come together.
const ONE_SHOT_US: u64 = 30_000;

static HOW: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0

pub fn set(how: f32) {
    if how.is_finite() {
        HOW.store(how.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
    }
}

pub fn how() -> f32 {
    f32::from_bits(HOW.load(Ordering::Relaxed))
}

/// Each gun's own pulse in the controllers (`gun_rumble`), for the host (0.5.37 or later).
static RUMBLE: AtomicBool = AtomicBool::new(true);
/// Bits 16 to 23 of the host's flags: the shots (3 bits), how the gun feels (4) and whether the
/// left hand holds it too.
static FEEL: AtomicU32 = AtomicU32::new(0);

pub fn set_rumble(on: bool) {
    RUMBLE.store(on, Ordering::Relaxed);
}

pub fn rumble() -> bool {
    RUMBLE.load(Ordering::Relaxed)
}

/// What the host is told of the last shot.
pub fn flags() -> u32 {
    if rumble() {
        FEEL.load(Ordering::Relaxed)
    } else {
        0
    }
}

/// A shot by a gun that feels like this (`arsenal::Gun::feel`).
pub fn felt(feel: u32, both: bool) {
    let shots = (FEEL.load(Ordering::Relaxed) >> 16).wrapping_add(1) & 7;
    let f = if feel == 0 { 0 } else { (feel & 15) << 19 };
    FEEL.store(shots << 16 | f | u32::from(both) << 23, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug)]
pub struct Kick {
    /// Up and to the left (degrees), back (m): place and speed.
    at: [f32; 3],
    speed: [f32; 3],
    time_us: u64,
    last_us: u64,
    /// The shots counted so far (`pose::shots_mine`), once known.
    seen: Option<u32>,
    pub shots: u32,
}

impl Kick {
    pub const NEW: Kick = Kick {
        at: [0.0; 3],
        speed: [0.0; 3],
        time_us: 0,
        last_us: 0,
        seen: None,
        shots: 0,
    };

    /// `both`: the left hand holds the gun too; `long`: not a pistol.
    fn shot(&mut self, [up, back]: [f32; 2], long: bool, both: bool) {
        self.shots = self.shots.wrapping_add(1);
        let (k, b) = match (both, long) {
            (true, _) => (0.60, 0.90),
            (false, true) => (1.35, 1.2),
            _ => (1.0, 1.0),
        };
        // A spring struck once goes this far for each unit of speed.
        let root = libm::sqrtf(1.0 - DAMP * DAMP);
        let reach = libm::expf(-DAMP / root * libm::acosf(DAMP)) / SWING;
        let aside = (self.shots.wrapping_mul(2_654_435_769) >> 16) as f32 / 65_535.0 - 0.5;
        self.speed[0] += up * k / reach;
        self.speed[1] += up * k * 0.4 * aside / reach;
        self.speed[2] += back * b / reach;
    }

    /// One pose call. `shots`: the player's shots so far; `gun`: how hard the gun in the hand
    /// kicks and whether it is a long one, and how
    /// it feels. Gives up, left (degrees) and back (m).
    pub fn step(
        &mut self,
        now_us: u64,
        shots: u32,
        gun: Option<([f32; 2], bool, u32)>,
        both: bool,
    ) -> [f32; 3] {
        let dt = if self.time_us == 0 {
            0.0
        } else {
            now_us.saturating_sub(self.time_us) as f32 * 1.0e-6
        };
        self.time_us = now_us;
        if dt > 0.3 {
            // Not posed for a while: nothing left of it.
            self.at = [0.0; 3];
            self.speed = [0.0; 3];
        }
        let fired = self.seen.is_some_and(|s| s != shots);
        self.seen = Some(shots);
        if let (true, Some((kick, long, feel))) = (fired, gun) {
            if now_us.saturating_sub(self.last_us) >= ONE_SHOT_US {
                self.last_us = now_us;
                self.shot(kick, long, both);
                felt(feel, both);
            }
        }
        let n = libm::ceilf(dt.min(0.1) / 0.002).max(1.0);
        let h = dt.min(0.1) / n;
        for _ in 0..n as u32 {
            for i in 0..3 {
                self.speed[i] +=
                    (-SWING * SWING * self.at[i] - 2.0 * DAMP * SWING * self.speed[i]) * h;
                self.at[i] += self.speed[i] * h;
            }
        }
        for (v, most) in self.at.iter_mut().zip(MOST) {
            *v = if v.is_finite() {
                v.clamp(-most, most)
            } else {
                0.0
            };
        }
        if self.speed.iter().any(|v| !v.is_finite()) {
            self.speed = [0.0; 3];
        }
        self.at
    }
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}

fn about(axis: Vec3, deg: f32) -> [f32; 4] {
    let h = deg.to_radians() * 0.5;
    let s = libm::sinf(h);
    [axis.x * s, axis.y * s, axis.z * s, libm::cosf(h)]
}

/// Adds the kick `[up, left, back]` to what is done to both hands: the right one turns about its
/// own wrist and goes back along the barrel; the left one goes with it as far as it holds the gun
/// (`hold`, 0 to 1). `dir`, `down`: the gun before the twist; `wrist`: the right one, before it.
pub fn add(
    tw: &mut [Twist; 2],
    [up, left, back]: [f32; 3],
    dir: Vec3,
    down: Vec3,
    wrist: Vec3,
    hold: f32,
) {
    if up.abs() < 0.02 && left.abs() < 0.02 && back.abs() < 0.0001 {
        return;
    }
    let (dir, over) = (rotate(tw[1].q, dir), rotate(tw[1].q, down) * -1.0);
    let q = qmul(about(over, left), about(cross(dir, over), up));
    let at = tw[1].wrist(wrist);
    let shift = dir * -back;
    if !(q.iter().all(|v| v.is_finite()) && at.is_finite() && shift.is_finite()) {
        return;
    }
    for (t, w) in tw.iter_mut().zip([hold.clamp(0.0, 1.0), 1.0]) {
        if w <= 0.0 {
            continue;
        }
        let k = part(q, w);
        // x goes to at + k (t(x) - at) + shift.
        let moved = at + rotate(k, t.pivot + t.shift - at) + shift * w;
        *t = Twist {
            q: qmul(k, t.q),
            pivot: t.pivot,
            shift: moved - t.pivot,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fire(both: bool) -> (f32, f32) {
        let mut k = Kick::NEW;
        let gun = Some(([13.0, 0.022], false, 1));
        k.step(1_000_000, 5, gun, both);
        let (mut most, mut last) = (0.0f32, 0.0);
        for i in 1..120u64 {
            let a = k.step(1_000_000 + i * 11_111, 6, gun, both);
            most = most.max(a[0]);
            last = a[0];
        }
        assert_eq!(k.shots, 1);
        (most, last)
    }

    #[test]
    fn a_shot_kicks_as_far_as_meant_and_comes_back() {
        let (most, last) = fire(false);
        assert!((11.0..14.5).contains(&most), "{most}");
        assert!(last.abs() < 0.1);
        assert!(fire(true).0 < most * 0.7);
    }

    #[test]
    fn nothing_moves_without_a_shot() {
        let mut k = Kick::NEW;
        for i in 1..50u64 {
            assert_eq!(
                k.step(i * 11_111, 9, Some(([20.0, 0.05], true, 6)), false),
                [0.0; 3]
            );
        }
    }

    #[test]
    fn the_muzzle_goes_up_and_the_gun_back() {
        let mut tw = [Twist::NONE; 2];
        let (dir, down) = (Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, -1.0));
        let wrist = Vec3::new(0.1, 0.3, 1.2);
        add(&mut tw, [10.0, 0.0, 0.03], dir, down, wrist, 0.0);
        assert_eq!(tw[0], Twist::NONE);
        let d = rotate(tw[1].q, dir);
        assert!(d.z > 0.15 && d.y > 0.9, "{d:?}");
        assert!((tw[1].wrist(wrist) - Vec3::new(0.1, 0.27, 1.2)).length() < 1.0e-4);
        // A left hand that holds the gun stays where it was on it.
        let mut tw = [Twist::NONE; 2];
        add(&mut tw, [10.0, 3.0, 0.03], dir, down, wrist, 1.0);
        let left = Vec3::new(0.1, 0.6, 1.2);
        let was = left - wrist;
        let is = tw[0].wrist(left) - tw[1].wrist(wrist);
        assert!((is - rotate(tw[1].q, was)).length() < 1.0e-4);
    }
}
