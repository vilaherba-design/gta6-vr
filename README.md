# GTA VI VR

A virtual reality mod for GTA VI running on the [larp](https://github.com/larpcity/larp) Xbox Series
emulator, made for the **Meta Quest 3** with **Virtual Desktop** (VDXR OpenXR runtime). Other
OpenXR headsets may work but are untested. No other mod loader is needed: you copy the files into
larp's `bin\mods` folder (or the `mods` folder of [VODKA](https://github.com/skuza-oss/vodka), a larp
fork) and play.

> **Status: alpha (mod 0.9.210, host 0.5.117, HUD 0.2.4, launcher 0.3.2).**
> In the mod now (some parts still being tuned): head-tracked camera that leads the body (VRIK-style),
> stereo 3D from the game's depth (larp + DLSS), Quest Touch controllers as the game's Xbox pad,
> both arms and the fingers following the controllers, the body following your real crouch, lean
> and steps in the room, shots from the gun in your hand with an aim dot, two-handed weapons,
> holsters on the body, reloading by hand, knives and bats by swinging your arm, picking up and throwing things, climbing ladders with your
> hands, a seated mode, punching with your fists, snap turn, first person in cars with both hands on the
> steering wheel, the weapon wheel over the 3D view, an in-game VR settings menu (Ctrl+Alt+M or both
> thumbsticks held), and the HUD on its own sharp panel in front of you.
> Not yet: long sleeves that always follow the moved arm. It is an alpha: expect faults and the odd crash, and please report them.

The long-term goal is something like VRIK for Skyrim: full body, arms that follow your hands (IK),
aiming with your hands, holsters and gestures. See the [roadmap](#roadmap).

*Issues and PRs are welcome in English or Spanish. Some developer docs in `docs/` are in Spanish.*

## Install (players)

Download the zip from [Releases](../../releases) and follow `INSTALL.txt` inside it. In short:

**With VODKA, the easy way:** unzip the whole folder anywhere, open **`GTA6-VR.exe`**, check that it
finds VODKA (or vodka-continued) and the game, choose the 3D (normal or alternate eyes) and press Play. Nothing is
copied into VODKA.

<img src="docs/launcher.png" alt="The launcher: checks, picture quality, 3D mode and Play" width="480">

**By hand** (larp, or VODKA without the launcher):

1. You need GTA VI **build 1.0.2.1**, legally dumped by you, already working on larp.
2. Copy everything in the zip's `mods\` folder into `<larp folder>\bin\mods\` (create it if it
   doesn't exist). With VODKA: into the `mods\` folder beside `vodka.exe` (or `vodka-continued.exe`).
3. In larp (F10): **frame generation off**, HDR off. Connect the headset with Virtual Desktop
   **before** starting the game, then start the game with larp as usual.
4. In game, with NumLock on: **Numpad0** turns VR on/off, **Numpad5** recenters, **Ctrl+Alt+M** (or
   both thumbsticks held in) opens the VR settings menu.

To uninstall, delete those files from `bin\mods\`.

**Upgrading from 0.9.128 or older** (the files were renamed to `vivr*`): delete the old
`viper_vr.dll`, `viper_vr_hud.dll` and `viper_vr_host.dll` from `bin\mods\` (otherwise the mod
runs twice), rename your `viper_vr*.toml` files to `vivr*.toml` to keep your settings, and rename
the folder `<game>\mods\viper_vr\` to `vivr\` to keep the settings saved from the VR menu
(calibration).

**How to play**, with drawings (turning VR on, controls, weapons, car, VR menu):
[play guide](docs/GUIDE.md) · [guía en español](docs/GUIA.md). They are for 0.9.255, not released yet; for 0.9.210:
[play guide](https://github.com/vilaherba-design/gta6-vr/blob/v0.9.210/docs/GUIDE.md) ·
[guía en español](https://github.com/vilaherba-design/gta6-vr/blob/v0.9.210/docs/GUIA.md).

[<img src="docs/guide/controllers.svg" alt="What each button of the two Quest controllers does on foot" width="640">](docs/GUIDE.md#controls)

**Linux** (VODKA under Proton, WiVRn instead of Virtual Desktop): [Linux setup](docs/LINUX.md).

**larp-vr**: vivr's body and arms can also run inside [larp-vr](https://github.com/egaliTechnology/larp-vr),
with larp-vr showing the picture. Experimental; see [`larpvr/`](larpvr/README.md).

## How it works

The launcher (`launcher/`, Rust + Slint, VODKA only) sets the 3D mode, has a page for each group of settings, and starts the game. The mod is three parts that talk through shared memory:

| Part | What it is | What it does |
|------|------------|--------------|
| `vivr_host/` | `vivr_host.dll`, loaded by larp from its mods folder (Rust + `windows` + `openxr-sys`) | Hooks DXGI `Present`, copies each finished frame, runs an OpenXR session on the emulator's D3D12 device, sends the picture to the headset with the head pose it was drawn with, publishes head and hand poses for the mod, feeds the Quest controllers to the game as an Xbox pad (XInput hook), and loads the two game mods below into the game (`loader.rs`). |
| `vivr/` | `vivr.dll`, game mod (`no_std` Rust) | Inside the game: camera on your head, body and arms that follow you, walking sideways and backwards, shots from the gun in the hand, aim dot, holsters, reloading, car view, VR menu. |
| `vivr_hud/` | `vivr_hud.dll`, game mod, optional | Shrinks the game's HUD towards the centre of the view so it is readable in the headset, and hides the centre reticle. |

The shared-memory protocol (`Local\ViperVrPose` VRP1 and `Local\ViperVrGame` VRG1) is described in
[`docs/PROTOCOLO_POSE.md`](docs/PROTOCOLO_POSE.md). The plan and the lessons learned from other VR
mods are in [`docs/PLAN_VR.md`](docs/PLAN_VR.md) (both in Spanish for now).

larp itself is **not** modified: it loads every DLL in its `bin\mods` folder. Game memory addresses
in the code are for game build **1.0.2.1** only.

## Requirements

- A legally obtained copy of GTA VI (build 1.0.2.1) playable with larp. **This repository does
  not and will not contain any game files, game dumps, keys, or emulator binaries.**
- Windows 10/11, a D3D12 GPU, Meta Quest 3 + Virtual Desktop (with VDXR set as the active OpenXR
  runtime). Linux (experimental): VODKA's Linux build and WiVRn, see [docs/LINUX.md](docs/LINUX.md).
- To build: [Rust](https://rustup.rs) (stable, 1.85 or newer) with the MSVC toolchain
  (Visual Studio Build Tools, "Desktop development with C++").

## Building

```bat
rem Point the scripts at your larp folder (the one with bin\larp.exe):
set LARP_DIR=D:\Emulators\larp

scripts\build_all.cmd            rem builds the three DLLs and copies them to %LARP_DIR%\bin\mods\
scripts\play_vr_larp.cmd         rem starts the game with larp (set GTA6_DIR to your game folder too)
scripts\play_vr_vodka.cmd        rem or with VODKA (set VODKA_DIR and GTA6_DIR)
```

Set `ONLY_BUILD=1` to build without copying anything. Or build by hand:

```bat
cd vivr       && cargo build --release   & rem -> target\x86_64-pc-windows-msvc\release\vivr.dll
cd vivr_hud   && cargo build --release   & rem -> target\x86_64-pc-windows-msvc\release\vivr_hud.dll
cd vivr_host  && cargo build --release   & rem -> target\release\vivr_host.dll
```

Tests: `cd vivr && cargo test --target x86_64-unknown-linux-gnu` on Linux; on Windows see
[CLAUDE.md](CLAUDE.md#build-and-test) (the DLL link flags need `RUSTFLAGS=" "` for the test run).

## Using it

1. Turn **frame generation (DLSS MFG / FSR 3 FG) and HDR off**: generated frames have no head pose
   and make the picture shake.
2. Connect the headset with Virtual Desktop **before** starting the game. The host shows the game
   on a flat screen in the headset until you turn VR on.
3. With NumLock on, press **Numpad0** to turn VR on or off. **Numpad5** recenters.
4. A long sleeve can still stretch for a moment when your arm is far from the game's own pose.
   A short-sleeved top looks best for now.

Mod keys (numpad, NumLock on):

| Key | What it does |
|-----|--------------|
| Numpad0 | VR camera on / off |
| Numpad5 | Recenter |
| Ctrl+Alt+M | VR settings menu (or hold both thumbsticks in) |
| Ctrl+Numpad0 | Aim dot on / off |
| Ctrl+Numpad5 | Simulated head (test without a headset; Numpad 4/6, 8/2, 7/9 move it) |

The other Ctrl/Shift+numpad keys are developer tests (see the table at the top of
`vivr/src/lib.rs`).

Controllers (with `controllers = true` in `vivr_host.toml`): sticks, triggers (LT/RT), grips
(LB/RB), A B X Y, menu = Start; since 0.9.255 (not released yet), right stick up = phone, pressed = radar, pressed and
tilted = d-pad; B held = take cover (`easy_controls`). The full map is in
the example `vivr_host.toml`.

The optional HUD mod (`vivr_hud.dll` + `vivr_hud.toml`): Ctrl+Alt+Num1 on/off, Num2/Num3
smaller/bigger, Num8/Num5 up/down, Num4 reticle.

Settings: the launcher's own pages, the in-game VR menu, or the files by hand: `vivr.toml`, `vivr_hud.toml` and `vivr_host.toml` beside the DLLs in
`bin\mods\` (the host re-reads its file on save). Logs: `vivr_host.log` in `bin\mods\` and
`vivr.log` (in `bin\mods\` or `<game>\mods\`). Please attach both to bug reports.

Host hotkeys (game focused): Ctrl+Alt+PageUp/PageDown frame delay, Ctrl+Alt+Left/Right image
scale, Ctrl+Alt+Home re-center the flat screen, Ctrl+Alt+End cycle mode.

Known limits: Quest button icons in the game's prompts need a patched larp that is not published
yet (the game shows Xbox icons). Some research features (camera search, bone
dumps) write to a `vivr_pruebas\` folder in the game folder.

## Roadmap

1. **VR base**: smooth head-tracked camera ✅, picture in the headset ✅, depth-based stereo ✅
   (larp + DLSS), HUD for the headset ✅, runs from larp's mods folder alone ✅.
2. **Quest controllers** as the game's pad ✅.
3. **Body and arm IK**: both arms and fingers ✅, crouch/lean/room steps ✅ (being tuned).
4. **Hand aiming** ✅ (shots from the gun, aim dot, two-handed weapons), holsters ✅, reload by
   hand ✅ (each gun its own way), rifle scopes ✅, doors by hand ✅, gestures.
5. Driving in VR (first-person car camera ✅), steering wheel by hand ✅, calibration ✅.

Good first contributions: testing on other headsets/runtimes, the sleeve/clothes that don't follow
the moved arm, driving in first person. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

GPL-3.0-or-later (see [LICENSE](LICENSE)). Third-party code and where ideas came from:
[THIRD_PARTY.md](THIRD_PARTY.md).

This is an unofficial fan project, not affiliated with or endorsed by Rockstar Games or Take-Two
Interactive. GTA and Grand Theft Auto are their trademarks.

ViceMods author verification: `VM-RGKL9N`
