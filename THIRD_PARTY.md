# Third-party code and credits

## Dependencies (linked, not copied)

| Project | Licence | Used by |
|---------|---------|---------|
| [VIper](https://github.com/viper-community/viper) (`viper-rt`; `viper` as a modified copy in `third_party/viper/`, changes in its `CHANGES.md`) | GPL-3.0-or-later | `vivr` |
| VIper's menu movie (`vivr/assets/menu.gfx`, unchanged copy of VIper's `crates/viper/menu/menu.gfx`, with the DejaVu Sans font embedded) | GPL-3.0-or-later; font: DejaVu licence (`vivr/assets/DejaVu-LICENSE`) | `vivr` (VR menu) |
| [libm](https://crates.io/crates/libm) | MIT OR Apache-2.0 | `vivr` |
| [VIper](https://github.com/viper-community/viper) (`viper-rt`; `viper` from `third_party/viper/`) | GPL-3.0-or-later | `vivr_hud` |
| [VIper](https://github.com/viper-community/viper) (`viper-layout`, the mod link-block layout used by the loader) | GPL-3.0-or-later | `vivr_host` |
| [windows](https://crates.io/crates/windows) | MIT OR Apache-2.0 | `vivr_host` |
| [openxr-sys](https://crates.io/crates/openxr-sys) | MIT OR Apache-2.0 | `vivr_host` |
| [blake3](https://crates.io/crates/blake3) | CC0-1.0 OR Apache-2.0 | `vivr_host` (HUD shader hashes) |
| [Slint](https://slint.dev) | GPL-3.0-only OR its royalty-free or commercial licences (used here under the GPL) | `launcher` |
| [rfd](https://crates.io/crates/rfd) | MIT | `launcher` |
| [serde](https://crates.io/crates/serde), [serde_json](https://crates.io/crates/serde_json) | MIT OR Apache-2.0 | `launcher` |
| [sha2](https://crates.io/crates/sha2) | MIT OR Apache-2.0 | `launcher` |
| [cc](https://crates.io/crates/cc) (build only) | MIT OR Apache-2.0 | `vivr_host` |

## Code copied from other projects

| Code | From | Licence |
|------|------|---------|
| `vivr_host/cpp/pd.cpp`, `pd_list.inl`, `pd_prepare.inl` (bridge to PureDark's AFW plugin, changes listed at the top of `pd.cpp`) | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.8, `crates/larp-gpu/src/vr/` | GPL-3.0 |
| Punch detection in `vivr_host/src/fist.rs` (follows `SwingMelee`: speeds, times and rumble) | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.14 to v0.9.16, `crates/larp-gpu/src/vr/mod.rs` | GPL-3.0 |
| Newer `vivr_host/cpp/pd_prepare.inl` (gaps filled from the eye's own last picture, checked with its depth; changes listed at its top) and the idea of `puredark_near` ("Disable AFW up close") | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.31, `crates/larp-gpu/src/vr/` | GPL-3.0 |
| The gun's kick (`vivr/src/kick.rs`), the magazine in the hand, its sounds and holding back the game's own reload (`vivr/src/magazine.rs`), when a gun asks for its slide or pump and which bones move (`vivr/src/action.rs`, `magazine.rs`), how a finger is laid at its angles (`lay_finger` in `vivr/src/fingers.rs`), the table of guns and how it is read (`vivr/src/arsenal.rs`); changes listed at the top of each file | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.34, `crates/larp-hle/src/gunplay.rs` and `arm_ik.rs`, with work of Rivas1985's LarpCity VR | GPL-3.0-or-later |
| Hitting with a melee weapon by swinging it (`vivr/src/blade.rs`, `vivr_host/src/fist.rs`), the idea of moving and turning each weapon in the hand from the headset (`vivr/src/adjust.rs`, written anew), and how a shotgun's barrels tip open: how far, about what and which bones (`vivr/src/barrels.rs`, `magazine.rs`); changes listed at the top of each file | [LarpCity VR](https://github.com/Rivas1985/larp-vr) v0.9.340 by Rivas1985, `crates/larp-hle/src/gunplay.rs`, `crates/larp-gpu/src/vr/mod.rs` and `weapon_calib.rs`, and the same in [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.43 | GPL-3.0-or-later |
| How a cutscene is seen from inside: its camera's place with the head's look, the horizon level, the heading let go of the scene's camera until it goes far, no depth of field (`vivr/src/scene.rs`, rewritten; changes listed at its top) | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.42, `crates/larp-hle/src/vrcam.rs` | GPL-3.0-or-later |
| How the game's cinema bars are found in its interface and left out in a cutscene (`without_bar` in `vivr_host/src/render.rs`, rewritten; changes listed there) | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.42, `is_letterbox_bar` in `crates/larp-gpu/src/vr/vrstereo.hlsl` | GPL-3.0 |
| Whether the weapon wheel shows, read from the game's HUD, with its addresses (`vivr/src/wheel.rs`), and the virtual stock (`vivr/src/stock.rs`); changes listed at the top of each file | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.35, `crates/larp-hle/src/mouselook.rs` and `arm_ik.rs`, with work of Rivas1985's LarpCity VR | GPL-3.0-or-later |
| How the motion of two frames is joined for a DLSS per eye (depth-checked, the camera's motion where that fails; `vivr_host/src/eyedlss.rs`, rewritten for our cameras and formats) | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.36, `stereo_mvec` in `crates/larp-gpu/src/dlss.rs` | GPL-3.0 |
| The idea of DLSS on a box in the middle of the view with a cheaper pass round it, a faded seam and a box that stays put until it is well off ("CheekyFoveated DLSS"; `vivr_host/src/center.rs`: no code taken) | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.45, `crates/larp-gpu/src/dlss.rs` | GPL-3.0 |
| What the game has tied to the right stick and the triggers, to know a minigame by it: where its tables are, how they are read and which actions count (`vivr/src/inputs.rs`, rewritten; changes listed at its top) | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.53, `crates/larp-hle/src/native_actions.rs` | GPL-3.0-or-later |
| How a depth and a motion are picked for a pixel of the made eye's picture (the surface its colour is of), and how a point is placed with the camera of an older picture (first step of `vivr_host/src/othereye.hlsl`, rewritten) | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.31, `crates/larp-gpu/src/vr/pd_prepare.inl` | GPL-3.0 |
| Which of the game's code forgets a view's shift and what is done at each place, with its addresses (`vivr/src/lens.rs`, partly rewritten; changes listed at its top) | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.43, `crates/larp-gpu/src/vr/dual/stereo_hooks.rs`, with work of dariulone's [VI-vr-port](https://github.com/dariulone/VI-vr-port) | GPL-3.0-or-later |
| Hand poses for 53 guns, `vivr/src/weapon_poses.txt` (unchanged from larp-vr v0.9.34), and the addresses and bone names used by `vivr/src/magazine.rs` | [VI-vr-port](https://github.com/dariulone/VI-vr-port) by dariulone, `crates/vr-runtime/src/baked_weapon_poses.json` and `vrik_hooks.rs`, through larp-vr | GPL-3.0-or-later |
| That a light is not asked whether something hides it while VR has the view, with the function's address and first instructions (`vivr/src/lamps.rs`, rewritten; changes listed at its top) | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.50, `hk_light_softocc_test` in `crates/larp-gpu/src/vr/dual/stereo_hooks.rs` | GPL-3.0-or-later |
| That the game does not draw a character at its skeleton's size, where that number is and that the hands' goals are divided by it (`vivr/src/bodysize.rs`, rewritten; changes listed at its top) | [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.53, `body_size` in `crates/larp-hle/src/arm_ik.rs`, by ARVRgold | GPL-3.0-or-later |
| Blows with the hands: speeds, what they do and where, knocking out, pushes and the guard; who is near and how a body is pushed (`vivr/src/strike.rs`, `vivr/src/people.rs`, rewritten; changes listed at their tops) | [larp-vr, ARVRgold's fork](https://github.com/ARVRgold/larp-vr), branch `gold` at 269f0a6, `crates/larp-hle/src/strike.rs`, `people.rs` and `limp.rs` (with work of dariulone's VI-vr-port and of VIper) | GPL-3.0-or-later |
| Who is knocked out held by hand: the push each frame that takes the part held to the palm, its numbers and what it learns of the weight (`vivr/src/limp.rs`, rewritten; changes listed at its top) | [larp-vr, ARVRgold's fork](https://github.com/ARVRgold/larp-vr), branch `gold` at 269f0a6, `crates/larp-hle/src/limp.rs` and `people.rs` | GPL-3.0-or-later |
| Passers-by pushed away when run into: when, how hard and where (`vivr/src/bump.rs`, rewritten; changes listed at its top) | [larp-vr, ARVRgold's fork](https://github.com/ARVRgold/larp-vr), branch `gold` at 269f0a6, `crates/larp-hle/src/bump.rs` | GPL-3.0-or-later |
| Goods taken off a shop's shelves: the command that frees them, how small they are and what comes down with them (in `vivr/src/grab.rs`, rewritten) | [larp-vr, ARVRgold's fork](https://github.com/ARVRgold/larp-vr), branch `gold` at 269f0a6, `crates/larp-hle/src/grab.rs` | GPL-3.0-or-later |
| Swimming with arm strokes (`vivr/src/swim.rs`, rewritten; changes listed at its top) | [larp-vr, ARVRgold's fork](https://github.com/ARVRgold/larp-vr), branch `gold` at 269f0a6, `crates/larp-hle/src/swim.rs` | GPL-3.0-or-later |
| The horn by pushing the middle of the steering wheel, and where the wheel is (`vivr/src/horn.rs`, rewritten; changes listed at its top) | [larp-vr, ARVRgold's fork](https://github.com/ARVRgold/larp-vr), branch `gold` at 269f0a6, `crates/larp-hle/src/atwheel.rs` and `helm.rs` | GPL-3.0-or-later |
| When the hands may touch people and things (not in a menu, not while a game is loaded; `vivr/src/settled.rs`, rewritten; changes listed at its top), and how the game says that a thing is part of the building (`held_by` in `vivr/src/grab.rs`) | [larp-vr, ARVRgold's fork](https://github.com/ARVRgold/larp-vr), branch `gold` at 93f728d, `crates/larp-hle/src/grab.rs` and `vehicle.rs` | GPL-3.0-or-later |
| The laser on the game's own menus: how the game keeps the pages of its menus and chooses a row, with every address (`vivr/src/menulaser.rs`), and when a trigger counts (`vivr_host/src/laser.rs`), both rewritten; changes listed at their tops | [larp-vr, ARVRgold's fork](https://github.com/ARVRgold/larp-vr), branch `gold` at 93f728d, `crates/larp-hle/src/mouselook.rs` and `modules/gameinput/menumouse.rs` (the idea of a mouse on the menus is VODKA's and Darner's) | GPL-3.0-or-later |
| Firing in a jump or a fall: which of the game's questions put the gun away in the air, what to answer, and the states of the gun's graph (`vivr/src/airfire.rs`, rewritten; changes and the licence's text at its top) | [gta6-vr-mod](https://github.com/jokinclown1/gta6-vr-mod) by jokinclown1, commit 6b57617, `src/vrprobe.c` (notes v127 to v144). Copyright (c) 2026 jokinclown1 | MIT |
| Weapon fire rate at any frame rate, `vivr/src/cadence.rs` (changes listed at its top) | [Fire Rate Fix](https://github.com/kGierek/fire-rate-fix) 0.1.5 by lagman; it names Kerosene (MIT), VISE (MIT) and VIper as its sources | GPL-3.0-or-later |
| Closing the game from the VR menu (`vivr_host/src/exit.rs`, `ask_host_exit` and "Exit game" in `vivr/src/vrmenu.rs`; changes listed at the top of `exit.rs`) | [Synergistic's fork of this mod](https://github.com/Synergistic/gta6-vr), commit 5e5ad10 | GPL-3.0 |
| Keeping the command allocator alive until its list is closed (`host_device` in `vivr_host/src/titleui.rs` and `larpvr/host-bridge/src/titleui.rs`) | [L3xPhantom's fork of this mod](https://github.com/L3xPhantom/gta6-vr), commit d5a0507 | GPL-3.0 |
| Drawing other button icons into the game's icon movie and handing it over, with the addresses, and the Scaleform movie and bytecode code it needs (`vivr_host/src/icons/`; changes listed at the top of each file; the Quest's looks are ours) | [vodka-continued](https://git.gtahub.st/ClemEsBot1/vodka-continued) 1.1.5, `crates/larp-game/src/prompts.rs`, `prompts/` and `crates/larp-formats/src/gfx.rs`, `abc.rs`: a modified version of VODKA by skuza, with work of larp and Darner (tyr0nsur) | GPL-3.0-or-later |

The licence of gta6-vr-mod, by jokinclown1:

> MIT License. Copyright (c) 2026 jokinclown1
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software
> and associated documentation files (the "Software"), to deal in the Software without
> restriction, including without limitation the rights to use, copy, modify, merge, publish,
> distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the
> Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or
> substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING
> BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
> NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
> DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

PureDark's `PDAFWPlugin.dll` (optional, off by default) is not part of this repository or its
releases: the launcher downloads it from
[its author's release](https://github.com/PureDark/UEVR/releases/tag/UEVR_AFW_v1.0-beta.6) when the
player presses the button, or players download it themselves; the host only loads the build with the
SHA-256 pinned in `pd.cpp`.

The host DLL runs inside the Xbox Series emulator [larp](https://github.com/larpcity/larp) (GPL-3.0),
but does not link to it. Code that began in larp or its forks is listed in the table above.

## Projects we learned from

| Project | Licence | Notes |
|---------|---------|-------|
| [Cyberpunk 2077 VR port](https://github.com/dariulone/cyberpunk-vr-port) | MIT | Frame/pose labelling, depth-based stereo (OSR). Code may be reused with its MIT notice. |
| [FRIK, Fallout 4 VR Body](https://github.com/rollingrock/Fallout-4-VR-Body) | GPL-3.0 | Body placement, head hiding, smoothing. Compatible with this repo's licence; keep its notices if code is reused. |
| [larp-vr](https://github.com/egaliTechnology/larp-vr) v0.9.53 | GPL-3.0-or-later | Fists only with nothing at all in the hands, and the right stick whole for the fishing (`vivr/src/tool.rs`: no code taken). |
| [larp-vr](https://github.com/egaliTechnology/larp-vr) | GPL-3.0 | Moving the game's global camera with the eye (hair drawn from the right place), motion vectors for AFW. |
| OFXR-Bridge, HIGGS, PLANCK | GPL-3.0 | Ideas only so far. |
| VRIK (Skyrim VR), AFW | Closed source | Inspiration only. Never copy or decompile. |

If you add code from another project, add a row here and keep the original copyright notice in the
file.
