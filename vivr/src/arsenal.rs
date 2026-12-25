//! What is known of each of the game's guns beforehand: how hard it kicks and how the left
//! hand's fingers lie on it (holding it up, on its magazine).
//!
//! The table (`weapon_poses.txt`, 53 guns) and how it is read are from **larp-vr** 0.9.34 by
//! egaliTechnology (https://github.com/egaliTechnology/larp-vr, `gunplay.rs`, GPL-3.0-or-later),
//! with the work of Rivas1985's LarpCity VR; the poses themselves are from **VI-vr-port** by
//! dariulone (`baked_weapon_poses.json`, GPL-3.0-or-later). Changed for this mod (25-12-2026).

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

/// Five fingers (thumb first, then from the index outwards), four angles each in degrees: to the
/// side, then the three joints (the thumb: out of the palm, to the side, its two joints).
pub type Fingers = [[f32; 4]; 5];

pub struct Gun {
    pub hash: u32,
    pub name: &'static str,
    /// A pistol or a revolver.
    pub short: bool,
    /// Its rounds are in a magazine that comes out.
    pub magazine: bool,
    /// How far a shot throws it up (degrees) and back (m), in one hand.
    pub kick: [f32; 2],
    /// How it feels in the controllers when fired (the host's rumble.rs has each one's pulse).
    pub feel: u32,
    pub support: Fingers,
    pub on_magazine: Fingers,
}

static TEXT: &str = include_str!("weapon_poses.txt");
static LIST: AtomicPtr<Gun> = AtomicPtr::new(core::ptr::null_mut());
static LEN: AtomicUsize = AtomicUsize::new(0);

fn pose(s: &str) -> Option<Fingers> {
    let mut out = [[0.0f32; 4]; 5];
    let mut n = 0;
    for v in s.split_whitespace() {
        *out.get_mut(n / 4)?.get_mut(n % 4)? = v.parse::<f32>().ok().filter(|v| v.is_finite())?;
        n += 1;
    }
    (n == 20).then_some(out)
}

fn line(l: &'static str) -> Option<Gun> {
    let mut f = l.split('|');
    let hash = u32::from_str_radix(f.next()?.trim(), 16).ok()?;
    let name = f.next()?;
    let category = f.next()?;
    let magazine = f.next()?;
    let _support_ahead = f.next()?;
    let _grip = f.next()?;
    let support = pose(f.next()?)?;
    let on_magazine = pose(f.next()?)?;
    Some(Gun {
        hash,
        name,
        short: matches!(category, "Handgun" | "Revolver"),
        magazine: matches!(magazine, "Linear" | "Hinge"),
        kick: match category {
            "Revolver" => [20.0, 0.030],
            "Smg" => [3.5, 0.010],
            "AssaultRifle" => [5.5, 0.018],
            "TacticalRifle" => [10.0, 0.030],
            "Shotgun" => [20.0, 0.050],
            "Sniper" => [17.0, 0.055],
            "Lmg" => [4.5, 0.015],
            "Launcher" => [14.0, 0.040],
            _ => [13.0, 0.022],
        },
        feel: match category {
            "Handgun" => 1,
            "Revolver" => 2,
            "Smg" => 3,
            "AssaultRifle" => 4,
            "TacticalRifle" => 5,
            "Shotgun" => 6,
            "Sniper" => 7,
            "Lmg" => 8,
            "Launcher" => 9,
            _ => 0,
        },
        support,
        on_magazine,
    })
}

fn parse() -> Vec<Gun> {
    TEXT.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(line)
        .collect()
}

/// Reads the table (home thread, once; it stays for good).
pub fn start() {
    if LEN.load(Ordering::Acquire) != 0 {
        return;
    }
    let list = Box::leak(parse().into_boxed_slice());
    LIST.store(list.as_mut_ptr(), Ordering::Release);
    LEN.store(list.len(), Ordering::Release);
    viper::log!("vr arsenal: {} guns known", list.len());
}

/// The gun called `hash` (any thread, no waiting); `None`: not in the table, or not read yet.
pub fn of(hash: u32) -> Option<&'static Gun> {
    let n = LEN.load(Ordering::Acquire);
    let p = LIST.load(Ordering::Acquire);
    if n == 0 || p.is_null() || hash == 0 {
        return None;
    }
    // SAFETY: leaked by `start` with that length, and never changed again.
    unsafe { core::slice::from_raw_parts(p, n) }
        .iter()
        .find(|g| g.hash == hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_gun_is_read() {
        let all = parse();
        assert_eq!(
            all.len(),
            TEXT.lines()
                .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
                .count()
        );
        assert_eq!(all.len(), 53);
        assert!(all
            .iter()
            .flat_map(|g| g.support.iter().chain(&g.on_magazine))
            .flatten()
            .all(|v| v.abs() < 120.0));
        let pistol = all.iter().find(|g| g.hash == 0x362C_337E).unwrap();
        assert!(pistol.short && pistol.magazine && pistol.kick == [13.0, 0.022]);
    }
}
