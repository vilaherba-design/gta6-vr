//! What the player carries, for VRIK-style grabbing (holsters thread): the right hand takes
//! weapons from the body, the left hand items (Zombix, food, tools). This first part only looks:
//! Ctrl+Alt+O logs every item the player carries (hash, count, kind, weapon or not, name) and
//! the bones hanging near the hands (pose::near_hands_note), to find the second long gun the game
//! holds in the left hand and which items there are.

use alloc::format;
use alloc::string::String;

use viper::Game;

/// The log line of every item the player carries.
pub fn items_line(g: &Game<'_>) -> String {
    let me = match g.player() {
        Ok(p) => p,
        Err(e) => return format!("vr carry: no player ({e:?})"),
    };
    let held = me.weapon_in_hand().ok().flatten().map_or(0, |w| w.hash());
    let list = match me.items() {
        Ok(l) => l,
        Err(e) => return format!("vr carry: no items ({e:?}); in hand {held:#x}"),
    };
    let mut out = format!("vr carry: in hand {held:#x}; {} items:", list.len());
    for (item, count) in list {
        match g.item_info(item) {
            Some(i) => {
                out += &format!(
                    " | {:#010x} x{count} kind {:#010x}{} {}",
                    item.hash(),
                    i.kind,
                    if i.is_weapon { " weapon" } else { "" },
                    i.name.as_deref().unwrap_or("?")
                );
            }
            None => out += &format!(" | {:#010x} x{count} (no definition)", item.hash()),
        }
    }
    out
}
