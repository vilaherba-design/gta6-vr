//! A sharp picture for the headset (`sharp`, on by default): while VR is on, a timecycle
//! modifier of this mod turns off the game's screen effects that blur or smear in a headset and
//! make players sick: motion blur, depth of field, vignette, chromatic aberration, film grain and
//! lens distortion. The tags are the ones VIper's documentation lists as verified in GTA VI
//! (docs/writing-a-mod.md, "Timecycle modifier XML format"), as in VIper's `filters` example.
//!
//! The game has one slot for a script's modifier. Ours goes there only while the slot is empty:
//! a mission's or a scene's own filter (a flashback, being drunk) is the game's and stays; ours
//! comes back once the game clears it. Off again (VR off, a cutscene, another script's camera,
//! the mod unloading), ours is cleared, and only ours.
//!
//! Runs on VIper's home thread only (actions, timers, unload).

use core::cell::RefCell;

use viper::{DataFile, DataFileKind, Game};

/// The modifier's name: of this mod's own, so unloading the file takes out nothing of the game's.
pub const NAME: &str = "viper_vr_headset_sharp";

static XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<timecycle_modifier_data version="1.000000">
  <modifier name="viper_vr_headset_sharp" description="" groupApplyTag="final" localApplyIndex="0" userFlags="0">
    <postfx_motionblurlength>0.000000 0.000000</postfx_motionblurlength>
    <postfx_motionblur_strength_scale>0.000000 0.000000</postfx_motionblur_strength_scale>
    <postfx_dof_override_fnumber_blend>1.000000 0.000000</postfx_dof_override_fnumber_blend>
    <postfx_dof_fnumber>64.000000 0.000000</postfx_dof_fnumber>
    <postfx_dof_max_plane_coc>0.000000 0.000000</postfx_dof_max_plane_coc>
    <postfx_dof_max_plane_start_dist>0.000000 0.000000</postfx_dof_max_plane_start_dist>
    <postfx_dof_max_plane_end_dist>10000.000000 0.000000</postfx_dof_max_plane_end_dist>
    <postfx_ptfx_dof>0.000000 0.000000</postfx_ptfx_dof>
    <postfx_vignette_intensity>0.000000 0.000000</postfx_vignette_intensity>
    <chrom_aberration_coeff>0.000000 0.000000</chrom_aberration_coeff>
    <chrom_aberration_coeff2>0.000000 0.000000</chrom_aberration_coeff2>
    <postfx_noise>0.000000 0.000000</postfx_noise>
    <lens_dist_coeff>0.000000 0.000000</lens_dist_coeff>
    <lens_dist_cube_coeff>0.000000 0.000000</lens_dist_cube_coeff>
  </modifier>
</timecycle_modifier_data>
"#;

struct State {
    /// The file loaded for this copy of the mod (unloaded with it).
    file: Option<DataFile>,
    /// Loading failed: not tried again (logged once).
    failed: bool,
    /// Ours is applied now (as far as this mod knows).
    applied: bool,
    /// For the log: a game's own modifier was seen in the slot while VR was on.
    yielded: bool,
}

struct Cell(RefCell<State>);
// SAFETY: reached only from VIper's home thread (timers, actions, unload).
unsafe impl Sync for Cell {}

static S: Cell = Cell(RefCell::new(State {
    file: None,
    failed: false,
    applied: false,
    yielded: false,
}));

/// The modifier's index in the game's table, loading the file the first time.
fn ours(g: &Game<'_>) -> Option<u32> {
    let mut s = S.0.borrow_mut();
    if s.file.is_none() && !g.timecycle_modifier_defined(NAME) {
        if s.failed {
            return None;
        }
        // A copy on the heap, never freed: the game writes into the file's bytes when it takes it
        // out again (a hot reload did that into this DLL's read-only XML and closed the game), and
        // the bytes must outlive this copy of the mod.
        let bytes: &'static [u8] = XML.to_vec().leak();
        match g.load_data_bytes(
            DataFileKind::TimecycleModifiers,
            "viper_vr_sharp.xml",
            bytes,
        ) {
            Ok(f) => {
                s.file = Some(f);
                viper::log!("vr sharp: loaded the modifier {NAME} (no motion blur, depth of field, vignette, chromatic aberration, grain, lens distortion)");
            }
            Err(e) => {
                s.failed = true;
                viper::log!("vr sharp: the game did not load the modifier: {e:?}");
                return None;
            }
        }
    }
    g.timecycle_modifier_index_of(NAME)
}

/// Each timer run while VR is on and our camera has the screen: ours in the slot if it is free.
pub fn keep(g: &Game<'_>, on: bool) {
    if !on {
        release(g);
        return;
    }
    let Some(index) = ours(g) else { return };
    match g.timecycle_modifier_index() {
        Some(i) if i == index => {}
        None => {
            if g.set_timecycle_modifier(NAME).is_ok() {
                let mut s = S.0.borrow_mut();
                if !s.applied {
                    viper::log!("vr sharp: on");
                }
                s.applied = true;
                s.yielded = false;
            }
        }
        Some(other) => {
            // The game's own filter (or one it put over ours): it stays.
            let mut s = S.0.borrow_mut();
            s.applied = false;
            if !s.yielded {
                s.yielded = true;
                viper::log!("vr sharp: the game has its own modifier on ({other}): left alone until it ends");
            }
        }
    }
}

/// Clears ours, if it is the one in the slot.
pub fn release(g: &Game<'_>) {
    let was = core::mem::replace(&mut S.0.borrow_mut().applied, false);
    if !was {
        return;
    }
    let index = g.timecycle_modifier_index_of(NAME);
    if index.is_some() && g.timecycle_modifier_index() == index {
        g.clear_timecycle_modifier();
        viper::log!("vr sharp: off");
    }
}

/// The mod is unloading: ours cleared, and its file out of the game.
pub fn unload(g: &Game<'_>) {
    release(g);
    let file = S.0.borrow_mut().file.take();
    if let Some(f) = file {
        g.unload_data_file(f);
    }
}
