**Experimental VR mod for GTA VI on the larp emulator, for Meta Quest 3 with Virtual Desktop.**
Mod 0.9.128 · host 0.5.11 · HUD 0.2.0 · game build 1.0.2.1 only.

### Install

1. Download `gta6-vr-v0.9.128.zip` below.
2. Copy everything in its `mods` folder into `<larp folder>\bin\mods\` (create it if needed). Nothing else to install.
3. In larp (F10): frame generation **off**, HDR **off**.
4. Connect the headset with Virtual Desktop **before** starting the game, then start the game with larp as usual.
5. In game, NumLock on: **Numpad0** VR on/off, **Numpad5** recenter, **Ctrl+Alt+M** (or both thumbsticks held in) VR menu.

Uninstall: delete those files from `bin\mods\`. Full steps in `INSTALL.txt` inside the zip. Controls and settings: [play guide](https://github.com/vilaherba-design/gta6-vr/blob/main/docs/GUIDE.md) · [guía en español](https://github.com/vilaherba-design/gta6-vr/blob/main/docs/GUIA.md).

### What's in it

- Head-tracked camera that leads the body (VRIK style), stereo 3D from the game's depth (larp + DLSS)
- Quest Touch controllers as the game's pad; both arms and fingers follow the controllers
- Body follows your real crouch, lean and steps in the room
- Shots from the gun in your hand, aim dot, two-handed weapons, holsters on the body, reload by hand, snap turn
- First person in cars, in-game VR settings menu, HUD shrunk to the centre of the view

### Known issues

- Experimental: expect crashes. Please report them with `viper_vr_host.log` and `viper_vr.log`.
- New in this version and tested with the headset: the body only follows the game's animated pose (fixes the body breaking while walking). Tested only with keyboard so far: hips carried under the camera, hair hidden inside the chest, the standing-height fix after leaving a car.
- A long sleeve can stretch for a moment when your arm is far from the game's pose. A short-sleeved top looks best.
- Quest button icons in the game's prompts and the interface on its own VR panel need a patched larp that isn't published yet.
- Tested on larp v1.3.1-rc.4 with Meta Quest 3 + Virtual Desktop (VDXR) and an NVIDIA GPU only.

*Hablamos español e inglés: puedes abrir issues en cualquiera de los dos.*

Unofficial fan project, not affiliated with Rockstar Games or Take-Two Interactive. GPL-3.0-or-later.
