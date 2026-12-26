//! A virtual stock (`virtual_stock`, 0.9.188): the tremble of the hands taken off a long gun held
//! with both.
//!
//! The way the gun points goes through a low pass that opens with the speed of the turn (the One
//! Euro filter of Casiez et al.): a tremble is damped, a turn meant passes nearly as it is. In the
//! world's axes, so the character turning under the gun adds nothing. Only the gun and the hands
//! drawn on it: never the view.
//!
//! From **larp-vr** 0.9.35 by egaliTechnology (https://github.com/egaliTechnology/larp-vr,
//! `crates/larp-hle/src/arm_ik.rs`, `Stock`, GPL-3.0-or-later; LarpCity VR's work there), changed
//! for this mod (26-12-2026): it filters the line from the right palm to the left one, in `no_std`
//! and with this mod's clock.

use core::sync::atomic::{AtomicU32, Ordering};

use viper_rt::math::Vec3;

/// How strong: what passes with the gun still (Hz), for light, medium and strong.
const LEAST_HZ: [f32; 3] = [2.0, 1.0, 0.45];
/// The more it turns (rad/s) the more passes.
const HZ_PER_RATE: f32 = 5.0;
/// The turn's speed is itself smoothed so much (Hz).
const RATE_HZ: f32 = 1.0;
/// Comes in over this long (s) once the gun is held.
const EASE_S: f32 = 0.2;
/// A pause longer than this starts again.
const GAP_US: u64 = 250_000;

/// The setting: 0 off, 1 light, 2 medium, 3 strong.
static LEVEL: AtomicU32 = AtomicU32::new(DEFAULT);
pub const DEFAULT: u32 = 2;

pub fn set_level(level: f32) {
    let v = if level.is_finite() {
        level.clamp(0.0, 3.0) as u32
    } else {
        DEFAULT
    };
    LEVEL.store(v, Ordering::Relaxed);
}

pub fn level() -> u32 {
    LEVEL.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stock {
    /// 0 to 1: taking hold never jumps.
    amount: f32,
    /// The direction given out and the one that came in (world), 0 long: none yet.
    out: Vec3,
    raw: Vec3,
    /// How fast it turns, smoothed (rad/s).
    rate: f32,
    time_us: u64,
}

const NONE: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: 0.0,
};

fn unit(v: Vec3) -> Option<Vec3> {
    let n = v.length();
    (n.is_finite() && n > 1.0e-4).then(|| v * (1.0 / n))
}

impl Stock {
    pub const NEW: Stock = Stock {
        amount: 0.0,
        out: NONE,
        raw: NONE,
        rate: 0.0,
        time_us: 0,
    };

    /// `dir` (unit), in the axes `axes` (the ped's, in the world), steadied at `level`.
    pub fn steady(&mut self, level: u32, dir: Vec3, axes: Option<[Vec3; 3]>, now_us: u64) -> Vec3 {
        let least = (level as usize)
            .checked_sub(1)
            .and_then(|k| LEAST_HZ.get(k));
        let (Some(least), Some([r, f, u])) = (least, axes) else {
            *self = Self::NEW;
            return dir;
        };
        let Some(raw) = unit(r * dir.x + f * dir.y + u * dir.z) else {
            *self = Self::NEW;
            return dir;
        };
        if self.time_us == 0
            || now_us < self.time_us
            || now_us - self.time_us > GAP_US
            || !self.out.is_finite()
        {
            *self = Stock {
                out: raw,
                raw,
                time_us: now_us.max(1),
                ..Self::NEW
            };
            return dir;
        }
        let dt = (now_us - self.time_us) as f32 / 1_000_000.0;
        if dt > 0.0 {
            let pass = |hz: f32| 1.0 - libm::expf(-core::f32::consts::TAU * hz * dt);
            self.amount = (self.amount + dt / EASE_S).min(1.0);
            let turned = libm::acosf(self.raw.dot(raw).clamp(-1.0, 1.0)) / dt;
            self.rate += (turned - self.rate) * pass(RATE_HZ);
            let part = pass(least + HZ_PER_RATE * self.rate);
            self.out = unit(self.out + (raw - self.out) * part).unwrap_or(raw);
            self.raw = raw;
            self.time_us = now_us;
        }
        let out = Vec3::new(self.out.dot(r), self.out.dot(f), self.out.dot(u));
        unit(dir * (1.0 - self.amount) + out * self.amount).unwrap_or(dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AXES: [Vec3; 3] = [
        Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    ];
    const STEP: u64 = 25_000;

    fn at(deg: f32) -> Vec3 {
        let (s, c) = libm::sincosf(deg.to_radians());
        Vec3::new(s, c, 0.0)
    }

    fn deg(v: Vec3) -> f32 {
        libm::atan2f(v.x, v.y).to_degrees()
    }

    /// The most the gun trembles, held with hands that tremble half a degree at 8 Hz.
    fn tremble(level: u32) -> f32 {
        let (mut s, mut most) = (Stock::NEW, 0.0f32);
        for k in 0..160u64 {
            let t = k as f32 * 0.025;
            let v = at(0.5 * libm::sinf(t * 8.0 * core::f32::consts::TAU));
            let out = deg(s.steady(level, v, Some(AXES), 1 + k * STEP));
            if k > 80 {
                most = most.max(out.abs());
            }
        }
        most
    }

    #[test]
    fn a_tremble_is_damped_more_at_every_level() {
        let t = [0, 1, 2, 3].map(tremble);
        assert!(t[0] > 0.45, "{t:?}");
        assert!(t[1] < t[0] && t[2] < t[1] && t[3] < t[2], "{t:?}");
        assert!(t[2] < 0.25, "{t:?}");
    }

    #[test]
    fn a_turn_meant_gets_there() {
        let mut s = Stock::NEW;
        let mut out = 0.0;
        for k in 0..60u64 {
            // Still, 60 degrees in half a second, still.
            let v = at(((k as f32 - 20.0) * 3.0).clamp(0.0, 60.0));
            out = deg(s.steady(2, v, Some(AXES), 1 + k * STEP));
            if k == 40 {
                assert!(out > 48.0, "{out}");
            }
        }
        assert!((out - 60.0).abs() < 1.0, "{out}");
    }

    #[test]
    fn the_body_turning_under_the_gun_adds_nothing() {
        // The gun points one way in the world; the ped turns 2 degrees a call.
        let mut s = Stock::NEW;
        for k in 0..60u64 {
            let (sn, c) = libm::sincosf((k as f32 * 2.0).to_radians());
            let axes = [Vec3::new(c, sn, 0.0), Vec3::new(-sn, c, 0.0), AXES[2]];
            let v = Vec3::new(axes[0].y, axes[1].y, 0.0);
            let out = s.steady(3, v, Some(axes), 1 + k * STEP);
            assert!((out - v).length() < 1e-3, "{k}");
        }
    }

    #[test]
    fn it_starts_where_the_gun_is() {
        let mut s = Stock::NEW;
        assert_eq!(s.steady(3, at(10.0), Some(AXES), 1), at(10.0));
        s.steady(3, at(10.0), Some(AXES), 1 + STEP);
        // After a pause, at once where the gun is now; off or with no axes, as given.
        assert_eq!(s.steady(3, at(50.0), Some(AXES), 900_000), at(50.0));
        assert_eq!(s.steady(0, at(20.0), Some(AXES), 920_000), at(20.0));
        assert_eq!(s.steady(3, at(30.0), None, 940_000), at(30.0));
        assert_eq!(s, Stock::NEW);
    }
}
