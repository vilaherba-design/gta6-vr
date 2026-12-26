**Experimental VR mod for GTA VI on the larp emulator (or its fork VODKA), for Meta Quest 3 with Virtual Desktop.**
Mod 0.9.187 · host 0.5.48 · HUD 0.2.4 · launcher 0.2.2 · game build 1.0.2.1 only.

### Install

**VODKA or vodka-continued, the easy way:** unzip the whole folder anywhere, connect the headset, open `GTA6-VR.exe`, choose the 3D and press Play. Delete any older `vivr` files from VODKA's own `mods` folder first. The program is not signed, so Windows may warn you the first time.

**By hand** (larp, or VODKA without the launcher):

1. Download `gta6-vr-v0.9.187.zip` below.
2. Copy everything in its `mods` folder into `<larp folder>\bin\mods\` (create it if needed). With VODKA: into the `mods` folder beside `vodka.exe` or `vodka-continued.exe`.
3. Frame generation **off**, HDR **off**.
4. Connect the headset with Virtual Desktop **before** starting the game, then start the game as usual.
5. In game, NumLock on: **Numpad0** VR on/off, **Numpad5** recenter, **Ctrl+Alt+M** (or both thumbsticks held in) VR menu. The first time: VR menu > Body > Calibrate.

**Upgrading from 0.9.128 or older:** the files are now called `vivr*`. Delete the old `viper_vr.dll`, `viper_vr_hud.dll` and `viper_vr_host.dll` from `bin\mods\` (otherwise the mod runs twice). To keep your settings, rename your `viper_vr*.toml` files to `vivr*.toml` and the folder `<game>\mods\viper_vr\` to `vivr\`.

Uninstall: delete those files. Full steps in `INSTALL.txt` inside the zip. Controls and settings: [play guide](https://github.com/vilaherba-design/gta6-vr/blob/main/docs/GUIDE.md).

> **How this was tested:** everything new here has only been tried in the game (vodka-continued, and VODKA 0.9.2 for the older changes) with a **simulated headset**, not yet with a real Quest. If something looks wrong in yours, please [tell us](https://github.com/vilaherba-design/gta6-vr/issues/new/choose).

### New since 0.9.186

**Controls that changed**

- **Weapon wheel: hold the left grip**, then point with the right stick and open the hand to take the weapon. Two places are kept for something else: at your belt the grip takes a magazine, and at the left of your chest, food. The old way (right stick in + left grip) still works, and `grip_wheel = false` in `vivr_host.toml` leaves only that one.
- **X drops the magazine** that is in the gun, so that you can load another. This is not new, but the guide did not say it.

**Fixed**

- **Magazines** stay in place in the hand, also after reloading several times in a row.
- **Long guns**: the hands hold them from outside, without the fingers going into the gun.
- **Big map**: the pause menu shows the whole map, not only its icons.
- **Fingers stretched towards the body**: when the game takes the fingers off the hand, the mod now puts them back. We don't know yet what makes the game do it. If you still see it, please send us `vivr.log` and the time it happened.
- After turning VR off and on with Numpad0, you can pick things up again.
- **Launcher**: with VODKA's own mods turned off, VISE no longer starts either.

**Upgrading:** replace the `.dll` files and the launcher. Your settings are kept.

### New in 0.9.186

**Weapons**

- **Rifle scopes**: bring a sniper rifle up to your eye and you see through its scope; the bullet goes where the cross is. "Scope zoom" goes from 2 to 10 times (4 at first).
- **Each gun reloads its own way**: the empty magazine drops, you draw the slide of a pistol or the bolt of a rifle, pump a shotgun after every shot, and load shells one by one. Each part can be turned off in VR menu > Weapons > Reloading.
- **The game no longer reloads for you on foot.** To have that back, turn off "Reload only by hand". In vehicles nothing changes.
- **Guide rings** show where to take the magazine and where it goes in, and doors and things in reach: amber means "over there", green means "you are there".
- Guns sit in the hand by their own grip, and the GLR40's grenade is held between the fingers.

**Moving around**

- **Doors by hand**: close the grip on a door and move it, or push it open.
- **Steer by hand**: the right grip takes hold of the wheel. On a motorbike, lean your body to move the rider's weight.
- **Planes, helicopters and the parachute** have their own controls, and armed aircraft can shoot.
- **Food from the chest** to your mouth gives health back, and the **radar and ammo on your left wrist** show when you look at it.

**Controls that changed**

- The d-pad (and the phone, up) is now the right stick pressed in and tilted, so the left stick goes on walking.
- New: weapon wheel (right stick in + left grip; since 0.9.187, just hold the left grip), take cover (right stick in + right grip), grab someone (empty hands, left trigger + right grip). The wheel is shown on the flat screen.
- No button crouches any more: crouch yourself.
- "Recenter" is in the VR menu too.

All of it with drawings: [play guide](https://github.com/vilaherba-design/gta6-vr/blob/main/docs/GUIDE.md) · [guía en español](https://github.com/vilaherba-design/gta6-vr/blob/main/docs/GUIA.md).

**Fixed**

- **Hands no longer move in jerks**: some of the mod's work ran 5 to 10 times a second and now runs with every picture.
- Hands and guns moved fast with PureDark's add-on no longer come out torn or with parts missing.
- After dying the picture no longer stays flat until you press Numpad0 twice.
- Pulling your arm back fast no longer counts as a punch.
- Probable fix for a black or frozen headset picture ([#11](https://github.com/vilaherba-design/gta6-vr/issues/11)): the host no longer follows other programs' tiny windows. We could not reproduce it, so please tell us if it helps.

**vodka-continued** works with the launcher and with `play_vr_vodka.cmd`.

**Upgrading:** replace the `.dll` files and the launcher. Your settings are kept, and the new ones start turned on.

### Known problems

- Tall ladders, revolvers, flash grenades and shooting with the parachute open are untested.
- Reloading the Boomer launcher works, but its round can't be seen in the hand.
- Small specks can be left beside the gun with alternate eyes and PureDark.
- Looking straight down while crouched, a corner of the sleeve can still be cut.
- The game sometimes closes a few seconds after starting. In our tests it also did so without any mod: start it again.

### New in 0.9.175

- **Pick things up and throw them**: bring an empty hand to something small and loose, feel the buzz, close the grip to take it, swing and let go to throw it. Either hand. What is fixed to the world stays put.
- **Throw grenades and bottles with your arm**: hold the trigger, swing and let go. With the hand still, the game throws as usual.
- **Climb ladders with your hands**: take hold with the grip and pull down.
- **Play seated**: VR menu > Body > "Play seated". The character stands while you sit.
- **Reloading by hand**: you see the magazine in your hand and hear the game's reload sounds. "Reload only by hand" (off at first) stops the game from reloading for you. Fixed: with two copies of the same gun, the rounds went into the other one.
- **Every gun held its own way** (53 guns), with a kick in the hands and its own vibration.
- **Weapons page** in the VR menu, where most of this can be turned off.
- **More frames per second**: NVIDIA Reflex counted the mod's own work as the game's and held the graphics card back. With an RTX 4090, `fps_lock` on and the simulated headset we went from 31 to 39 and from 34 to 38, with the same delay.
- **Fixed: stretched fingers on the left hand.** With a pistol or the phone out, the game hung the long gun from that hand. It now goes on your back.
- **Fixed: crouching with the headset a little low** could leave the view stuck, with the shirt in front of it. The view also goes down together with the body now.

The gun poses, the kick and the magazine in the hand come from [larp-vr](https://github.com/egaliTechnology/larp-vr) and [VI-vr-port](https://github.com/dariulone/VI-vr-port); see `THIRD_PARTY.md`.

### New in 0.9.173

- **Fixed: the game closed** when leaving the map (about one time in five) and when being arrested.
- **Moving in the room**: the character now stays under you as you move, without the delay (`room_follow`), and stops at walls.
- **A gun while driving**: hold the left grip to draw your pistol, point with your left hand and shoot with the left trigger. The right trigger is now the handbrake.
- **The phone works in VR**: it faces you, the right stick moves through it and B goes back. Putting it away no longer leaves you crouched.
- **Diving, eating and drinking** work with the right grip, and B leaves a cash machine.
- **Vibration no longer gets stuck**, in a car or on foot (`vibration_limit`).
- **Steadier view**: scripts of the game no longer flash their own camera (`keep_screen`), the body turns smoothly (`turn_smooth`), and sudden camera turns after shooting are kept off the view.
- **Your body**: it no longer stays half crouched after taking the headset off and on. **Numpad5** also takes your height again.
- **Crouching**: the arms reach where your hands are, and the sleeves are hardly cut any more.
- **Swimming and falling**: you no longer see your own back when you start to swim, and after a high fall the view no longer goes under the ground.
- **Menu and map** are full size on the flat screen, without a black circle in the middle.
- With PureDark's add-on, a hand that moves fast is in the same place for both eyes (`puredark_fast_hand`).

### New in 0.9.157

- **Launcher** (`GTA6-VR.exe`, for VODKA): finds VODKA, the game and the headset, sets what VR needs and starts the game without changing anything in VODKA. In English or Spanish.
- **Choose the 3D in the launcher**: normal (one picture and its depth) or alternate eyes (the game draws each eye in turn, for truer depth; experimental). By hand it is `alternate_eyes` in `vivr.toml`.
- **Download PureDark** button: alternate eyes move more smoothly with PureDark's add-on. It is not ours and not in the zip; the launcher downloads it from [its author's GitHub page](https://github.com/PureDark/UEVR/releases/tag/UEVR_AFW_v1.0-beta.6) if you ask, and checks it before installing it.

### New in 0.9.156

- **Fixed: sideways shaking in the headset.** While `fps_lock` held the game to the headset, a picture could be labelled as the next one: it was shown with the wrong head position and, with the experimental alternate-eye 3D, in the wrong eye. Each picture now takes its label when it is drawn (`label_by_draw` in `vivr_host.toml`).
- **Eye distance**: alternate-eye 3D draws the eyes as far apart as your headset says, not at a fixed 64 mm.
- **Fists**: on foot with empty hands, hold a trigger to close that hand and swing it fast to punch (`fists`).
- **Weapons fire at their real speed at any frame rate** (`fire_rate`), taken from [Fire Rate Fix](https://github.com/kGierek/fire-rate-fix) by lagman.
- **The view stays where you look**: it no longer turns by itself while you walk looking to one side (`steady_view`), and a large camera jump when you pull a trigger is kept off it too.
- **VR comes back by itself after you die** (`back_on_respawn`), and a game camera drawn over yours (after an arrest, for example) is shown on the flat screen.
- **Much faster with a weapon in the street**: 13 to 35 frames a second in our test.
- Holding the grip through a fall no longer changes your weapon.
- 3D edges line up on VODKA 0.9.2 (`stereo_bars` is now 0; see the note in `vivr_host.toml` for older larp versions).
- `play_vr_vodka.cmd` makes VODKA read pads through XInput (`LARP_SDL=0`), so the Quest controllers work with VODKA 0.7.7 or newer.
- Linux setup for VODKA under Proton with WiVRn, by [CPBPILOT](https://github.com/CPBPILOT): `LINUX.md` and `play_vr_vodka.sh`.

**Upgrading:** replace the three `.dll` files. If you keep your own `vivr_host.toml` and play on VODKA 0.9.2, set `stereo_bars = 0.0` in it.

**What was tested:** on VODKA 0.9.2, mostly with a simulated headset, plus a short session with a Quest 3 that found the shaking. The fix was measured with the simulated headset (48 of 48 picture pairs right, 16 of 16 wrong without it) and is still to be confirmed on a real one. With 0.9.157, both 3D modes were started from the launcher on VODKA 0.9.2 and checked with the simulated headset (alternate eyes: 16 of 16 pairs right).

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
- Earlier versions were tested by the author with the headset on VODKA 0.7.1 (earlier builds also on larp v1.3.1-rc.4), Meta Quest 3 + Virtual Desktop (VDXR), NVIDIA GPU. The HUD panel has only been tested on VODKA. The DLLs in the zip are built by GitHub from this source.
- Sometimes the headset stops getting new pictures about a minute after VR starts (the picture freezes); restarting VR or the game fixes it. Being looked into.
- On very fast head turns the edge where new picture comes in can look stretched for a moment (alternate-eye 3D).
- A long sleeve can stretch for a moment when your arm is far from the game's pose. A short-sleeved top looks best.
- The game's prompts show Xbox button icons, not Quest ones.

Unofficial fan project, not affiliated with Rockstar Games or Take-Two Interactive. GPL-3.0-or-later.
