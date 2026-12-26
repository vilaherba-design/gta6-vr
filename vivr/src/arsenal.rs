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

/// Where a gun's rounds go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Load {
    Magazine,
    Tube,
    Cylinder,
    Barrels,
}

pub struct Gun {
    pub hash: u32,
    pub name: &'static str,
    /// A pistol or a revolver.
    pub short: bool,
    /// Its rounds are in a magazine that comes out.
    pub magazine: bool,
    /// It has no magazine: shells in a tube, a cylinder, or barrels that tip open.
    pub load: Load,
    /// How far a shot throws it up (degrees) and back (m), in one hand.
    pub kick: [f32; 2],
    /// How it feels in the controllers when fired (the host's rumble.rs has each one's pulse).
    pub feel: u32,
    /// From the palm to where its magazine locks, in the hand (m), where the usual is wrong.
    pub in_hand: Option<f32>,
    /// Where its loose round's bone is in the hand that pinches it (m). (Each gun's round is drawn
    /// its own way off that bone; measured in the game, 25-12-2026.)
    pub round: [f32; 3],
    pub support: Fingers,
    pub on_magazine: Fingers,
    /// On what is drawn back to load it: a slide, a handle.
    pub on_slide: Fingers,
}

/// Fingers round a pistol's magazine.
const ON_THIN: Fingers = [
    [22.0, 8.0, 12.0, 8.0],
    [-1.0, 54.0, 66.0, 44.0],
    [0.0, 56.0, 68.0, 44.0],
    [0.0, 56.0, 68.0, 44.0],
    [0.0, 54.0, 66.0, 42.0],
];

/// Fingers round a long gun held up from below, the palm turned to it (twohand.rs, `support_turn`):
/// the table's are for a hand that lies along it and leave the last two open.
const ON_LONG: Fingers = [
    [26.0, 4.0, 14.0, 10.0],
    [-2.0, 40.0, 42.0, 26.0],
    [0.0, 44.0, 44.0, 26.0],
    [1.0, 46.0, 46.0, 28.0],
    [3.0, 48.0, 48.0, 28.0],
];

/// Fingers round a loose shell (the Moreland 850's).
const ON_ROUND: Fingers = [
    [32.8, 18.0, 12.9, 7.3],
    [-0.9, 31.3, 57.9, 36.1],
    [-0.1, 40.0, 55.4, 38.8],
    [0.3, 28.9, 61.6, 37.9],
    [-10.0, 40.0, 49.6, 30.2],
];

/// Two submachine guns whose magazine the table's fingers leave loose.
const OPEN: [u32; 2] = [0x3b20_9582, 0x241c_85a2];

/// Guns held up by an upright handle (twohand.rs, `HANDLES`): the fingers close round it.
const HANDLED: [u32; 2] = [0x7115_d13a, 0x3b20_9582];

/// Magazines that do not reach the fist when held as the others (seen in the game, 25-12-2026).
const IN_HAND: [(u32, f32); 9] = [
    (0xd188_2243, 0.000),
    (0xf2fb_85f4, 0.015),
    (0xcf33_9c0d, 0.040),
    (0x7708_0f3e, 0.035),
    (0xe685_e32f, 0.045),
    (0x2f82_4957, 0.020),
    (0xf6f0_83a9, 0.055),
    (0xc4e9_d4ed, -0.025),
    (0x5694_b416, 0.020),
];

/// Bolt rifles with no magazine to take out: round by round, through the open bolt.
const ROUNDS: [u32; 2] = [0x3db0_3763, 0x13a8_dc79];

const ROUND: [f32; 3] = [0.085, -0.002, 0.080];
const ROUND_AT: [(u32, [f32; 3]); 4] = [
    (0x6390_0e61, [0.093, -0.004, 0.084]),
    (0xb094_2fb7, [0.093, -0.004, 0.084]),
    (0xa96d_4140, [0.093, -0.004, 0.084]),
    (0x40c2_bfb8, [0.093, -0.004, 0.084]),
];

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
    let support = if matches!(category, "Handgun" | "Revolver") {
        support
    } else if HANDLED.contains(&hash) {
        ON_THIN
    } else {
        ON_LONG
    };
    let on_magazine = pose(f.next()?)?;
    // A pistol's thin one is closed on (the table's hand is as good as open round it here).
    let on_magazine = if category == "Handgun" || OPEN.contains(&hash) {
        ON_THIN
    } else if ROUNDS.contains(&hash) {
        ON_ROUND
    } else {
        on_magazine
    };
    let on_slide = pose(f.next()?)?;
    Some(Gun {
        hash,
        name,
        short: matches!(category, "Handgun" | "Revolver"),
        magazine: matches!(magazine, "Linear" | "Hinge") && !ROUNDS.contains(&hash),
        load: match magazine {
            _ if ROUNDS.contains(&hash) => Load::Tube,
            "Tube" => Load::Tube,
            "Cylinder" => Load::Cylinder,
            "BreakAction" => Load::Barrels,
            _ => Load::Magazine,
        },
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
        in_hand: IN_HAND.iter().find(|v| v.0 == hash).map(|v| v.1),
        round: ROUND_AT.iter().find(|v| v.0 == hash).map_or(ROUND, |v| v.1),
        support,
        on_magazine,
        on_slide,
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

/// Whether it has a telescopic sight (all the sniper rifles do; seen in the game).
pub fn has_scope(hash: u32) -> bool {
    of(hash).is_some_and(|g| g.feel == 7)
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
        assert_eq!(
            all.iter().filter(|g| g.load == Load::Tube).count(),
            6 + ROUNDS.len()
        );
        assert!(all.iter().all(|g| g.magazine == (g.load == Load::Magazine)));
    }
}
