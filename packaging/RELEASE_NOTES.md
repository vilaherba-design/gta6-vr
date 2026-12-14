**Experimental VR mod for GTA VI on the larp emulator (or its fork VODKA), for Meta Quest 3 with Virtual Desktop.**
Mod 0.9.138 · host 0.5.15 · HUD 0.2.2 · game build 1.0.2.1 only.

### Install

1. Download `gta6-vr-v0.9.138.zip` below.
2. Copy everything in its `mods` folder into `<larp folder>\bin\mods\` (create it if needed). With VODKA: into the `mods` folder beside `vodka.exe`.
3. Frame generation **off**, HDR **off**.
4. Connect the headset with Virtual Desktop **before** starting the game, then start the game as usual.
5. In game, NumLock on: **Numpad0** VR on/off, **Numpad5** recenter, **Ctrl+Alt+M** (or both thumbsticks held in) VR menu. The first time: VR menu > Body > Calibrate.

**Upgrading from 0.9.128:** the files are now called `vivr*`. Delete the old `viper_vr.dll`, `viper_vr_hud.dll` and `viper_vr_host.dll` from `bin\mods\` (otherwise the mod runs twice). To keep your settings, rename your `viper_vr*.toml` files to `vivr*.toml` and the folder `<game>\mods\viper_vr\` to `vivr\`.

Uninstall: delete those files. Full steps in `INSTALL.txt` inside the zip. Controls and settings: [play guide](https://github.com/vilaherba-design/gta6-vr/blob/main/docs/GUIDE.md).

### New since 0.9.128

- **HUD on its own sharp panel** in front of you, now without a patched emulator (the host takes the HUD out of the picture itself). Setting `ui_capture` in `vivr_host.toml`.
- **VODKA** support: the same files work in VODKA's `mods` folder; `play_vr_vodka.cmd` starts it with the VR-friendly settings.
- **Arms reach where your hands are**: the chest and shoulders help when you stretch, so the arms no longer look short.
- **Calibration fixed** (arm length was measured about 4 cm short per arm). You can also set Body > Arm length by hand with a tape measure.
- **With a weapon, the body faces where you look** and turns smoothly towards the gun hand held out (setting `aim_body_head`).
- Drawing a weapon you already carry from a holster gives it ammo.
- In-game VR menu and messages in English; files renamed to `vivr`.

### Known issues

- Experimental: expect crashes. Please report them with `vivr_host.log` and `vivr.log`.
- Tested by the author with the headset on VODKA 0.7.1 (earlier builds also on larp v1.3.1-rc.4), Meta Quest 3 + Virtual Desktop (VDXR), NVIDIA GPU. The HUD panel has only been tested on VODKA. The DLLs in the zip are built by GitHub from this source.
- A long sleeve can stretch for a moment when your arm is far from the game's pose. A short-sleeved top looks best.
- The game's prompts show Xbox button icons, not Quest ones.

Unofficial fan project, not affiliated with Rockstar Games or Take-Two Interactive. GPL-3.0-or-later.
