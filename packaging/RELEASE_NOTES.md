**Experimental VR mod for GTA VI on the larp emulator (or its fork VODKA), for Meta Quest 3 with Virtual Desktop.**
Mod 0.9.150 · host 0.5.23 · HUD 0.2.2 · game build 1.0.2.1 only.

### Install

1. Download `gta6-vr-v0.9.150.zip` below.
2. Copy everything in its `mods` folder into `<larp folder>\bin\mods\` (create it if needed). With VODKA: into the `mods` folder beside `vodka.exe`.
3. Frame generation **off**, HDR **off**.
4. Connect the headset with Virtual Desktop **before** starting the game, then start the game as usual.
5. In game, NumLock on: **Numpad0** VR on/off, **Numpad5** recenter, **Ctrl+Alt+M** (or both thumbsticks held in) VR menu. The first time: VR menu > Body > Calibrate.

**Upgrading from 0.9.128 or older:** the files are now called `vivr*`. Delete the old `viper_vr.dll`, `viper_vr_hud.dll` and `viper_vr_host.dll` from `bin\mods\` (otherwise the mod runs twice). To keep your settings, rename your `viper_vr*.toml` files to `vivr*.toml` and the folder `<game>\mods\viper_vr\` to `vivr\`.

Uninstall: delete those files. Full steps in `INSTALL.txt` inside the zip. Controls and settings: [play guide](https://github.com/vilaherba-design/gta6-vr/blob/main/docs/GUIDE.md).

### New since 0.9.149

- **Fists**: on foot with empty hands, a trigger closes that hand and a fast swing is a punch (`fists` in `vivr.toml`, on by default). Not tested in the headset yet.
- `play_vr_vodka.cmd` makes VODKA read pads through XInput (`LARP_SDL=0`), so the Quest controllers work with VODKA 0.7.7 or newer. Not tested on VODKA 0.9.0 yet.
- Play guide: the HUD reticle key is Ctrl+Alt+Num0.

### New in 0.9.149

- **No more camera jerk when you pull a trigger on foot**: the game's own aim turn (about 15 degrees) is kept off the view (`aim_hold` in `vivr.toml`).
- **Steadier frame pacing**: with `fps_lock`, the game is held to the headset's own frames instead of a clock (`fps_lock_sync`, on by default).
- **Sharper roads and walls at an angle**: 16x anisotropic filtering (`aniso16`, on by default).
- Experimental: vivr's body and arms inside larp-vr, with larp-vr showing the picture (`larpvr/` in the source: a bridge build of the host and a larp-vr patch). Not in the zip.

### New in 0.9.145

- **Sharper, steadier picture**: better scaling filter and light sharpening (`sharpen`, 0 to 1), steadier 3D edges, and the head position given to the game is smoothed when your head is still (`head_filter`), while the picture still turns with your real head.
- **Hair and clothes drawn in the right place** with the headset's movement (`global_cam` in `vivr.toml`).
- **Crouching no longer drags the camera down**: the view height is no longer taken from a body you are bending or crouching.
- **HUD panel**: the game's centre reticle is left out of the panel (Ctrl+Alt+Num0 toggles it).
- Controller rumble is shared between both hands (`vibration_mix`).
- New optional settings in `vivr_host.toml`, all off by default: `fps_lock` (hold the game to half the headset's refresh), `edge_fade` (soft black edges), `aim_eye` (one eye sees the game's picture unmoved while aiming).

### New in 0.9.138

- HUD on its own sharp panel without a patched emulator; VODKA support (`play_vr_vodka.cmd`).
- Arms reach where your hands are; calibration fixed (Body > Arm length can be set by hand).
- With a weapon, the body faces where you look. Drawing a weapon you already carry gives it ammo.

### Known issues

- Experimental: expect crashes. Please report them with `vivr_host.log` and `vivr.log`.
- Tested by the author with the headset on VODKA 0.7.1 (earlier builds also on larp v1.3.1-rc.4), Meta Quest 3 + Virtual Desktop (VDXR), NVIDIA GPU. The HUD panel has only been tested on VODKA. The DLLs in the zip are built by GitHub from this source.
- Sometimes the headset stops getting new pictures about a minute after VR starts (the picture freezes); restarting VR or the game fixes it. Being looked into.
- A long sleeve can stretch for a moment when your arm is far from the game's pose. A short-sleeved top looks best.
- The game's prompts show Xbox button icons, not Quest ones.

Unofficial fan project, not affiliated with Rockstar Games or Take-Two Interactive. GPL-3.0-or-later.
