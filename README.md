# GTA VI VR (viper_vr)

A virtual reality mod for GTA VI running on [Darner](https://git.gtahub.st/TrustNo1/Darner) or
[larp](https://github.com/larpcity/larp) (Xbox Series emulators) through
[VIper](https://github.com/viper-community/viper), made for the **Meta Quest 3** with
**Virtual Desktop** (VDXR OpenXR runtime). Other OpenXR headsets may work but are untested.

> **Status: early and experimental (viper_vr 0.9.22, viper_vr_host 0.4.2).** Working: head-tracked
> camera, Quest Touch controllers as the game's Xbox pad, walking sideways and backwards without
> turning (VRIK-style), the right arm following the controller, shots from the gun in your hand
> and a red aim dot, first person in cars (hands on the wheel). New and still a test: stereo 3D
> built from the game's depth (larp + DLSS only; `stereo` in `viper_vr_host.toml`). Not yet: the
> left arm, long sleeves that follow the arm, holsters. Expect crashes.

The long-term goal is something like VRIK for Skyrim: full body, arms that follow your hands (IK),
aiming with your hands, holsters and gestures. See the [roadmap](#roadmap).

*Hablamos español e inglés: puedes abrir issues y PRs en cualquiera de los dos. Parte de la
documentación (`docs/`) está en español.*

## How it works

The mod has two parts that talk through shared memory:

| Part | What it is | What it does |
|------|------------|--------------|
| `viper_vr/` | VIper mod (`viper_vr.dll`, `no_std` Rust) | Inside the game: turns a first-person script camera with your head on every frame, hides the player's body while VR is on, sidestep/strafe on foot, poses the right arm from the controller (hooking the game's pose function), shoots from the gun in the hand, draws the aim dot. |
| `viper_vr_host/` | DLL loaded by the emulator from its mods folder (`viper_vr_host.dll`, Rust + `windows` + `openxr-sys`) | Hooks DXGI `Present`, copies each finished frame, runs an OpenXR session on the emulator's D3D12 device, sends the picture to the headset with the head pose it was drawn with, publishes head and hand poses for the mod, and feeds the Quest controllers to the game as an Xbox pad (XInput hook). |

The shared-memory protocol (`Local\ViperVrPose` VRP1 and `Local\ViperVrGame` VRG1) is described in
[`docs/PROTOCOLO_POSE.md`](docs/PROTOCOLO_POSE.md). The plan and the lessons learned from other VR
mods are in [`docs/PLAN_VR.md`](docs/PLAN_VR.md) (both in Spanish for now).

The emulator itself is **not** modified: the host DLL is picked up from its own mods folder
(Darner: `%LOCALAPPDATA%\darner\mods\`; larp: `<larp>\bin\mods\`).

Game memory addresses in the code are for game build **1.0.2.1** only.

## Requirements

- A legally obtained copy of GTA VI (build 1.0.2.1) playable with Darner or larp and VIper. **This repository does not and
  will not contain any game files, game dumps, keys, or binaries from Darner, VIper or the game.**
- VIper v0.2.22 (the mod builds against the `v0.2.22` tag).
- Windows 10/11, a D3D12 GPU, Meta Quest 3 + Virtual Desktop (with VDXR set as the active OpenXR
  runtime).
- To build: [Rust](https://rustup.rs) (stable, 1.85 or newer) with the MSVC toolchain
  (Visual Studio Build Tools, "Desktop development with C++").

## Building

```bat
rem Point the scripts at your game folder (the one with viper.exe and viper.toml):
set GTA6_DIR=D:\Games\GTA6

scripts\build_viper_vr.cmd       rem builds viper_vr.dll and copies it to %GTA6_DIR%\hotreload\
scripts\build_host.cmd           rem builds viper_vr_host.dll and copies it to %LOCALAPPDATA%\darner\mods\
```

For larp, copy `viper_vr_host.dll` and `viper_vr_host.toml` to `<larp>\bin\mods\` instead, and start
the game with `scripts\play_vr_larp.cmd` (set `LARP_DIR` and `GTA6_DIR` first). See the notes in that
script: larp needs its frame generation off, and an NVIDIA shader-cache profile for VIper's copy of
`larp.exe`.

Set `ONLY_BUILD=1` to build without installing anything. Or build by hand:

```bat
cd viper_vr       && cargo build --release   & rem -> target\x86_64-pc-windows-msvc\release\viper_vr.dll
cd viper_vr_host  && cargo build --release   & rem -> target\release\viper_vr_host.dll
```

To hack on VIper itself at the same time, point `viper_vr/Cargo.toml` at a local checkout
(`viper = { path = "../../viper/crates/viper" }`, same for `viper-rt`), but don't commit that change.

## Using it

1. Turn **frame generation (DLSS MFG / FSR 3 FG) and HDR off**: generated frames have no head pose
   and make the picture shake.
2. Connect the headset with Virtual Desktop **before** starting the game.
3. Start the game through VIper/Darner. The host shows the game on a flat screen in the headset.
4. With NumLock on, press **Numpad0** to turn VR on or off. **Numpad5** recenters.
5. Dress the player in a **short-sleeved top** (a T-shirt). A long sleeve doesn't follow the arm
   that the controller moves: its cuff goes with the hand, but the rest of the sleeve stays where
   the game's animation put the arm. The arm then looks cut off at the wrist, with stretched strips
   of cloth. This is not solved yet (see the notes at the top of `viper_vr/src/pose.rs`). With a
   short sleeve the arms and hands look whole, though the sleeve can still stretch for a moment
   when the arm is far from the game's pose, for example holding the pistol with both hands.

Mod keys (numpad, NumLock on):

| Key | What it does |
|-----|--------------|
| Numpad0 | VR camera on / off |
| Numpad5 | Recenter |
| Ctrl+Numpad0 | Aim dot on / off |
| Shift+Numpad- | Aim dot size |
| Shift+Numpad+ | Shots from the gun in the hand / from the camera |
| Ctrl+Numpad5 | Simulated head (test without a headset; Numpad 4/6, 8/2, 7/9 move it) |

The other Ctrl/Shift+numpad keys are developer tests (see the table at the top of
`viper_vr/src/lib.rs`).

Controllers (with `controllers = true` in `viper_vr_host.toml`): sticks, triggers (LT/RT), grips
(LB/RB), A B X Y, menu = Start; hold the right stick down + left stick = d-pad. The full map is in
the example `viper_vr_host.toml`.

Settings: `viper_vr_host.toml` (example in `viper_vr_host/`, goes in the game's `mods\` folder,
re-read on save) and `viper_vr.toml` next to `viper_vr.dll`. Logs: `<game>\mods\viper_vr.log` and
`<game>\mods\viper_vr_host.log`. Please attach both to bug reports.

Host hotkeys (game focused): Ctrl+Alt+PageUp/PageDown frame delay, Ctrl+Alt+Left/Right image
scale, Ctrl+Alt+Home re-center the flat screen, Ctrl+Alt+End cycle mode.

## Roadmap

1. **VR base**: smooth head-tracked camera ✅, picture in the headset ✅, larp support ✅,
   depth-based stereo (testing).
2. **Quest controllers** as the game's pad ✅.
3. **Body and arm IK**: right arm from the controller ✅ (the long sleeve still stays behind), left
   arm, a body you can see.
4. **Hand aiming** ✅ (shots from the gun, aim dot), punches with the controllers (experimental,
   untested in game: `fists = true` in `viper_vr.toml`), holsters, gestures.
5. Driving in VR (first-person car camera ✅), steering wheel, calibration.

Good first contributions: testing on other headsets/runtimes, depth buffer access for stereo, the
sleeve/clothes that don't follow the moved arm, the left arm, driving in first person. See
[CONTRIBUTING.md](CONTRIBUTING.md).

## License

GPL-3.0-or-later (see [LICENSE](LICENSE)), because the mod links against VIper, which is
GPL-3.0-or-later. Third-party code and where ideas came from: [THIRD_PARTY.md](THIRD_PARTY.md).

This is an unofficial fan project, not affiliated with or endorsed by Rockstar Games or Take-Two
Interactive. GTA and Grand Theft Auto are their trademarks.
