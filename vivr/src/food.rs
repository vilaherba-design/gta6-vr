//! Food and kits from the body (`body_food`): the left hand goes to the pocket on the left of the
//! chest (the controller buzzes if the player carries something for it), the grip takes out what
//! suits, and held to the mouth it is eaten: one less in the bag and some health back. Let go of
//! before, it goes back to the bag. No known command makes the game use an item by itself, so the
//! health each gives is this mod's.
//!
//! [`observe`] (the hook) says where the hand is; [`tick`] (the home thread) does the rest, and
//! grab.rs holds the thing in the hand.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use viper::items::Item;
use viper::{Game, Result};
use viper_rt::math::Vec3;

static ON: AtomicBool = AtomicBool::new(true);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

struct Bite {
    item: u32,
    /// What is seen in the hand.
    model: u64,
    /// Per cent of the full health.
    heals: i32,
}

const BITES: [Bite; 27] = [
    Bite {
        item: 0xf7680b7a,
        model: 0x57f1c5c58a376cc9,
        heals: 12,
    }, // Apple: prop_am_snack_protein_bar_throb_01a
    Bite {
        item: 0x590ff684,
        model: 0x0bcc206fdfa612a3,
        heals: 12,
    }, // Bocadillos Chips: prop_am_snack_chips_parabocadillos_01a
    Bite {
        item: 0x016f1802,
        model: 0x5ecb93b6e2f7f5bb,
        heals: 12,
    }, // Candybox Milk Chocolate: prop_am_snack_candy_bar_candybox_01a
    Bite {
        item: 0xc2af49a0,
        model: 0x5607e22c32cebcf4,
        heals: 12,
    }, // Flaming O's Chili Chips: prop_am_snacks_chips_quads_bag_01a
    Bite {
        item: 0x2beda44a,
        model: 0x57f1c5c58a376cc9,
        heals: 18,
    }, // Fuel Tank Protein Bar: prop_am_snack_protein_bar_throb_01a
    Bite {
        item: 0x306775f6,
        model: 0x684b658dcfe68cd5,
        heals: 12,
    }, // Meteorite Bar: prop_am_snack_candy_bar_meteorite_01a
    Bite {
        item: 0xe4679774,
        model: 0x5607e22c32cebcf4,
        heals: 12,
    }, // Quads Chips: prop_am_snacks_chips_quads_bag_01a
    Bite {
        item: 0x1bfbee46,
        model: 0xba7e31401e723657,
        heals: 12,
    }, // Phat Chips: prop_am_snack_chips_phat_bag_01a
    Bite {
        item: 0xf3b3957b,
        model: 0xb1acbcd54c19a265,
        heals: 12,
    }, // Maize Balls: prop_am_snacks_chips_maizeballs_bag_01a
    Bite {
        item: 0xfb46c2fd,
        model: 0x57f1c5c58a376cc9,
        heals: 18,
    }, // Throb Protein Bar: prop_am_snack_protein_bar_throb_01a
    Bite {
        item: 0x9acf60dc,
        model: 0x57f1c5c58a376cc9,
        heals: 15,
    }, // Granola Bar: prop_am_snack_protein_bar_throb_01a
    Bite {
        item: 0x71368dcf,
        model: 0x57f1c5c58a376cc9,
        heals: 20,
    }, // Energy Bar: prop_am_snack_protein_bar_throb_01a
    Bite {
        item: 0x342c6fb4,
        model: 0x89b0f0fc1bee0a3a,
        heals: 25,
    }, // Hot Dog: prop_am_food_hotdog_01b
    Bite {
        item: 0xb34b51f9,
        model: 0xada6cc3a105671ab,
        heals: 25,
    }, // Sandwich: prop_am_sandwich_01a
    Bite {
        item: 0x74d97430,
        model: 0x84a9f8e70e6a9462,
        heals: 10,
    }, // eCola Soda: prop_am_soda_ecola_can_01a
    Bite {
        item: 0x3f9c09b6,
        model: 0x4e07b2b051c6450b,
        heals: 10,
    }, // Sprunk Soda: prop_am_soda_sprunk_can_01a
    Bite {
        item: 0xf1141769,
        model: 0x66f1952addf795c5,
        heals: 12,
    }, // Sprunk Fuel Soda: prop_am_soda_sprunk_can_01b
    Bite {
        item: 0xaa685f49,
        model: 0x66aae8dfc7a8d7a8,
        heals: 10,
    }, // Fizzazz Soda: prop_am_soda_fizzazz_can_01e
    Bite {
        item: 0x140fb29a,
        model: 0x0aad1276add06e86,
        heals: 10,
    }, // Mr Enigma Soda: prop_am_soda_mrenigma_can_01b
    Bite {
        item: 0x69bc5388,
        model: 0x5a3e5a241134df19,
        heals: 8,
    }, // Raine Water: prop_am_water_raine_bottle_01a
    Bite {
        item: 0xb6332257,
        model: 0x0051d56338443191,
        heals: 18,
    }, // Blitz Green Smoothie: prop_am_drink_smoothie_01a
    Bite {
        item: 0x24e8ffc5,
        model: 0x0051d56338443191,
        heals: 18,
    }, // Blitz Berry Smoothie: prop_am_drink_smoothie_01a
    Bite {
        item: 0x258b0101,
        model: 0x0051d56338443191,
        heals: 18,
    }, // Smoothie: prop_am_drink_smoothie_01a
    Bite {
        item: 0x08c43c79,
        model: 0x47b99392bac2290f,
        heals: 8,
    }, // Coffee: prop_am_cup_coffee_01a
    Bite {
        item: 0x2d06662e,
        model: 0xf24f4169dae3d15c,
        heals: 50,
    }, // Zombix: prop_am_medicine_bottle_01a
    Bite {
        item: 0xd2801c3f,
        model: 0xdd14e556aeeea79f,
        heals: 70,
    }, // First Aid Kit: prop_am_con_firstaid_01a
    Bite {
        item: 0x5d2bdb2e,
        model: 0x0298ae816e747562,
        heals: 100,
    }, // Trauma Kit: prop_am_con_firstaid_03a
];
/// From this on it is medicine: only for someone hurt.
const MEDICINE: i32 = 50;

/// The pocket and the mouth, from the eyes (right, forward, up; m), and how near is there. The
/// pocket lies between the holsters of the chest, the left shoulder and the left hip.
const POCKET: Vec3 = Vec3 {
    x: -0.15,
    y: 0.05,
    z: -0.28,
};
const POCKET_R: f32 = 0.08;
const POCKET_LEAVE: f32 = 0.10;
const MOUTH: Vec3 = Vec3 {
    x: 0.0,
    y: 0.10,
    z: -0.09,
};
const MOUTH_R: f32 = 0.15;
/// How long at the mouth (us).
const EAT_US: u64 = 350_000;
/// What does not load in this long after it is wanted is not shown (us).
const LOAD_US: u64 = 6_000_000;
const LOOK_US: u64 = 2_000_000;
const STALE_US: u64 = 400_000;
const CLOSED: f32 = 0.6;
const OPEN: f32 = 0.35;

/// Something to take is carried.
static HAVE: AtomicBool = AtomicBool::new(false);
static IN_POCKET: AtomicBool = AtomicBool::new(false);
static WAS: AtomicBool = AtomicBool::new(false);
/// The grip closed in the pocket and has not opened since.
static ASKED: AtomicBool = AtomicBool::new(false);
/// Since when the hand is at the mouth (0: it is not).
static MOUTH_AT: AtomicU64 = AtomicU64::new(0);
static SEEN: AtomicU64 = AtomicU64::new(0);
static EATEN: AtomicU32 = AtomicU32::new(0);
/// For the log: where the grip closed near the pocket (the first times).
static CLOSED_AT: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static CLOSED_NEW: AtomicBool = AtomicBool::new(false);
static CLOSED_LINES: AtomicU32 = AtomicU32::new(0);

/// The hook: the left wrist and palm from the eyes (the ped's axes) and the grip, when the hand is
/// free for this.
pub fn observe(now_us: u64, hand: Option<(Vec3, Vec3, f32)>) {
    let Some((wrist, palm, grip)) = hand.filter(|h| on() && h.0.is_finite() && h.1.is_finite())
    else {
        IN_POCKET.store(false, Ordering::Relaxed);
        ASKED.store(false, Ordering::Relaxed);
        MOUTH_AT.store(0, Ordering::Relaxed);
        // (A grip already closed when the hand comes free takes nothing.)
        WAS.store(true, Ordering::Relaxed);
        return;
    };
    let was = WAS.load(Ordering::Relaxed);
    let closed = grip >= if was { OPEN } else { CLOSED };
    let r = if IN_POCKET.load(Ordering::Relaxed) {
        POCKET_LEAVE
    } else {
        POCKET_R
    };
    let inside = HAVE.load(Ordering::Relaxed) && (wrist - POCKET).length() <= r;
    IN_POCKET.store(inside, Ordering::Relaxed);
    if !closed {
        ASKED.store(false, Ordering::Relaxed);
    } else if !was && inside {
        ASKED.store(true, Ordering::Relaxed);
    }
    if closed && !was && (wrist - POCKET).length() < 0.3 {
        for (to, v) in CLOSED_AT.iter().zip([wrist.x, wrist.y, wrist.z]) {
            to.store(v.to_bits(), Ordering::Relaxed);
        }
        CLOSED_NEW.store(true, Ordering::Release);
    }
    WAS.store(closed, Ordering::Relaxed);
    if (palm - MOUTH).length() > MOUTH_R {
        MOUTH_AT.store(0, Ordering::Relaxed);
    } else if MOUTH_AT.load(Ordering::Relaxed) == 0 {
        MOUTH_AT.store(now_us, Ordering::Relaxed);
    }
    SEEN.store(now_us, Ordering::Release);
}

/// The left hand is at the pocket or takes something out: the grip is not the game's, nor for
/// what lies about.
pub fn busy(now_us: u64) -> bool {
    on() && now_us.saturating_sub(SEEN.load(Ordering::Acquire)) < STALE_US
        && (IN_POCKET.load(Ordering::Relaxed) || ASKED.load(Ordering::Relaxed))
}

/// The VRG1 flags now (as in a holster).
pub fn flags(now_us: u64) -> u32 {
    if busy(now_us) {
        crate::holster::GAME_HOLSTER_L
    } else {
        0
    }
}

/// What to take out: with this part of the health missing (%), of what is carried (indices of
/// [`BITES`]), after the one taken last.
fn pick(missing: i32, carried: &[usize], last: usize) -> Option<usize> {
    let medicine = |i: &usize| BITES[*i].heals >= MEDICINE;
    if missing >= 35 {
        // The weakest that is enough, else the strongest.
        let kits = carried.iter().copied().filter(|i| medicine(i));
        let enough = kits
            .clone()
            .filter(|i| BITES[*i].heals >= missing)
            .min_by_key(|i| BITES[*i].heals);
        if let Some(k) = enough.or_else(|| kits.max_by_key(|i| BITES[*i].heals)) {
            return Some(k);
        }
    }
    let food = || carried.iter().copied().filter(|i| !medicine(i));
    food()
        .find(|i| *i > last)
        .or_else(|| food().next())
        .or_else(|| {
            // Only medicine left.
            carried
                .iter()
                .copied()
                .filter(|_| missing >= 5)
                .min_by_key(|i| BITES[*i].heals)
        })
}

enum State {
    Idle,
    /// Its model is asked for.
    Coming(usize, u64),
    /// In the hand.
    Out(usize),
}

struct Home {
    state: State,
    looked: u64,
    last: usize,
}

static HOME: crate::grab::Cell<Home> = crate::grab::Cell::new(Home {
    state: State::Idle,
    looked: 0,
    last: usize::MAX,
});

fn carried(g: &Game<'_>) -> Result<alloc::vec::Vec<usize>> {
    let me = g.player()?;
    let mut v = alloc::vec::Vec::new();
    for (i, b) in BITES.iter().enumerate() {
        if me.item_count(Item::from_hash(b.item))? > 0 {
            v.push(i);
        }
    }
    Ok(v)
}

/// Per cent of the health missing.
fn missing(g: &Game<'_>) -> Result<i32> {
    let me = g.player()?;
    let (h, max) = (me.health()?, me.max_health()?);
    Ok(if max > 0 {
        (100 - h * 100 / max).clamp(0, 100)
    } else {
        0
    })
}

/// Has the model of what would come out next asked for (`None`: nothing).
fn prepare(next: Option<usize>) {
    // SAFETY: only the home thread is here, one call at a time (`HOME`'s).
    unsafe { &mut *ASK.0.get() }.set(next.map_or(0, |i| BITES[i].model));
}

struct Asks(core::cell::UnsafeCell<crate::props::Ask>);
// SAFETY: as `prepare`.
unsafe impl Sync for Asks {}
/// What would come out next is asked for beforehand: the game may take seconds to load it.
static ASK: Asks = Asks(core::cell::UnsafeCell::new(crate::props::Ask::new()));

/// Home thread, every few ms (after grab.rs's).
pub fn tick(g: &Game<'_>) -> Result<()> {
    HOME.with(|s| step(g, s)).unwrap_or(Ok(()))
}

fn step(g: &Game<'_>, s: &mut Home) -> Result<()> {
    if matches!(s.state, State::Idle) && !on() {
        HAVE.store(false, Ordering::Relaxed);
        prepare(None);
        return Ok(());
    }
    if !crate::props::known() {
        return Ok(());
    }
    let now = viper_rt::sys::now_us();
    if CLOSED_NEW.swap(false, Ordering::Acquire)
        && CLOSED_LINES.fetch_add(1, Ordering::Relaxed) < 12
    {
        let [x, y, z] = [0, 1, 2].map(|k| f32::from_bits(CLOSED_AT[k].load(Ordering::Relaxed)));
        viper::log!(
            "vr food: the left hand closed near the pocket at ({x:.2}, {y:.2}, {z:.2}) from the eyes; something to take: {}, health missing {} %",
            HAVE.load(Ordering::Relaxed),
            missing(g)?
        );
    }
    let asked = on() && busy(now) && ASKED.load(Ordering::Relaxed);
    match s.state {
        State::Idle => {
            if asked {
                // One press, one thing.
                ASKED.store(false, Ordering::Relaxed);
                if let Some(i) = pick(missing(g)?, &carried(g)?, s.last) {
                    prepare(Some(i));
                    s.state = State::Coming(i, now);
                }
            } else if now.saturating_sub(s.looked) > LOOK_US {
                s.looked = now;
                let c = carried(g)?;
                let next = pick(missing(g)?, &c, s.last);
                HAVE.store(next.is_some(), Ordering::Relaxed);
                prepare(next);
            }
        }
        State::Coming(i, since) => {
            let gone = !WAS.load(Ordering::Relaxed)
                || now.saturating_sub(SEEN.load(Ordering::Acquire)) > STALE_US;
            if gone || now.saturating_sub(since) > LOAD_US {
                if !gone {
                    viper::log!(
                        "vr food: {:#010x} has no model to show ({:#018x})",
                        BITES[i].item,
                        BITES[i].model
                    );
                    s.last = i;
                    s.looked = 0;
                }
                // (It stays asked for: for the next time.)
                s.state = State::Idle;
            } else if crate::props::loaded(BITES[i].model) {
                s.last = i;
                s.state = if crate::grab::put(g, 0, BITES[i].model) {
                    State::Out(i)
                } else {
                    State::Idle
                };
                s.looked = 0;
            }
        }
        State::Out(i) => {
            let at = MOUTH_AT.load(Ordering::Relaxed);
            if !crate::grab::holds(0) {
                s.state = State::Idle;
            } else if at != 0
                && now.saturating_sub(at) > EAT_US
                && now.saturating_sub(SEEN.load(Ordering::Acquire)) < STALE_US
            {
                crate::grab::vanish(0);
                s.state = State::Idle;
                s.looked = 0;
                eat(g, i)?;
            }
        }
    }
    Ok(())
}

/// One less in the bag, some health back.
fn eat(g: &Game<'_>, i: usize) -> Result<()> {
    let me = g.player()?;
    let b = &BITES[i];
    if me.remove_item(Item::from_hash(b.item), 1)? == 0 {
        return Ok(());
    }
    let (h, max) = (me.health()?, me.max_health()?);
    let to = after(h, max, b.heals);
    if h > 0 && to > h {
        me.set_health(to)?;
    }
    if EATEN.fetch_add(1, Ordering::Relaxed) < 20 {
        viper::log!(
            "vr food: took {:#010x}, health {h} -> {to} of {max}",
            b.item
        );
    }
    Ok(())
}

fn after(h: i32, max: i32, heals: i32) -> i32 {
    (h + (max * heals + 99) / 100).min(max).max(h)
}

/// For the log.
pub fn note() -> String {
    alloc::format!(
        " | food from the body {}: {} eaten",
        if on() { "on" } else { "off" },
        EATEN.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(item: u32) -> usize {
        BITES.iter().position(|b| b.item == item).unwrap()
    }

    #[test]
    fn food_goes_round_and_medicine_waits_for_a_wound() {
        let (choc, cola, kit) = (of(0x016F_1802), of(0x74D9_7430), of(0xD280_1C3F));
        let have = [choc, cola, kit];
        assert_eq!(pick(0, &have, usize::MAX), Some(choc));
        assert_eq!(pick(10, &have, choc), Some(cola));
        assert_eq!(pick(10, &have, cola), Some(choc));
        assert_eq!(pick(60, &have, choc), Some(kit));
        assert_eq!(pick(0, &[kit], choc), None);
        assert_eq!(pick(20, &[kit], choc), Some(kit));
        assert_eq!(pick(90, &[], 0), None);
        assert_eq!(pick(90, &[choc], 0), Some(choc));
    }

    #[test]
    fn health_goes_up_to_the_full_and_never_down() {
        assert_eq!(after(100, 200, 10), 120);
        assert_eq!(after(195, 200, 50), 200);
        assert_eq!(after(210, 200, 50), 210);
    }

    #[test]
    fn the_pocket_is_in_no_holster() {
        assert_eq!(crate::holster::place_of(POCKET, 0, None, 1.0), None);
        assert!((POCKET - MOUTH).length() > 0.15);
    }
}
