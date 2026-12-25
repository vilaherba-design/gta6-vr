# Play guide

How to turn VR on, set it up and play. To install the mod, see the [README](../README.md#install-players)
or `INSTALL.txt` in the release zip.

## Before you start

- **larp settings (F10):** frame generation **off** and HDR **off**. Generated frames have no head
  pose and make the picture shake. Don't use larp's own first-person view (F7) in VR.
- **Headset:** start Virtual Desktop on the PC and connect the Quest 3 **before** starting the
  game. VDXR must be the active OpenXR runtime (Virtual Desktop sets it).
- **Keyboard:** NumLock **on** (the mod's keys are on the numpad).
- Clothes: a short-sleeved top looks best for now (a long sleeve can stretch for a moment).

## The launcher (VODKA)

`GTA6-VR.exe` starts the game with what VR needs, without changing VODKA. It comes in English and
Spanish, following Windows.

- **Green, yellow, red:** ready, playable with something missing, or something to fix first.
- **Picture:** how large the game draws before DLSS enlarges it. Performance is the
  recommended one.
- **3D > Normal:** one picture for both eyes, with depth worked out from it.
- **3D > Alternate eyes (experimental):** the game draws one eye at a time, for truer depth. It moves
  more smoothly with PureDark's add-on: press **Download PureDark** (9 MB, from its author's GitHub
  page). The choice is applied each time you press Play.
- **Other mods:** also load the mods in VODKA's own `mods` folder. Take any older `vivr` files out of
  it first.

## Turning VR on

1. Start the game with larp. In the headset you first see the game on a big flat screen.
2. Once you are playing (not in a menu or a cutscene), press **Numpad0** on the keyboard, or open
   the VR menu and choose **VR on**. The view is now your head.
3. Stand (or sit) the way you will play and look straight ahead, then press **Numpad5** to
   recenter.
4. The first time: open the VR menu > **Body** > **Calibrate**. Stand straight with your arms
   out to the sides (a T) until the message says it is calibrated. This sets your height and arm
   length so the body and hands fit you. If the arms still look short or long, measure from the
   tip of your shoulder to your wrist and set it in **Body** > **Arm length** (it applies at once).

During cutscenes, phone calls, shops and other scripted cameras the headset goes back to the flat
screen by itself, and returns to VR afterwards.

## Controls

### Quest controllers (on foot)

| Controller | In the game |
|------------|-------------|
| Left stick | Walk (towards where you look; side and back step without turning) |
| Right stick | Turn (smooth, or snap turn if you set it in the menu) |
| Right trigger | Shoot / accelerate (RT) |
| Left trigger | Aim (LT) |
| A, X, Y | The pad's A, X, Y |
| B | Bullet time (the game's L3+R3); set `b_bullet_time = false` in `vivr_host.toml` to make it crouch (B) |
| Left stick click | L3 |
| Right stick click (press and let go) | R3 |
| Menu button (left hand) | Start (pause menu) |
| Right stick held + left stick | D-pad |
| Right stick held + menu button | View / Back (map) |
| **Both sticks held in for half a second** | **VR menu** |
| Grips | Take and put away weapons from the body (holsters), hold a gun with two hands |

Your hands are the character's hands: the arms and fingers follow the controllers, and the
gun shoots where it points in your hand.

### Weapons

- **Draw a weapon:** take your hand to where the weapon is carried and press the grip:
  pistols at the hips (first one right, second one left), long guns over the shoulders, the rest
  (melee, throwables) at the chest. The controller buzzes when your hand is in a holster.
- **Put it away:** take the weapon back to its place (or an empty one) and press the grip.
- **Two hands:** bring your left hand to the gun (under the barrel on a rifle, next to the right
  hand on a pistol). It takes hold by itself and lets go when you move it away.
- **Reload by hand:** with the left hand, reach down to the belt for a magazine, then bring it
  back under the gun. Weapons > "Reload only by hand" stops the game from reloading for you.
- **Grenades and bottles:** hold the trigger, swing your arm and let go: they fly the way you throw
  them. With the hand still, the game throws as usual.
- **Loose things:** bring an empty hand to something small. If the controller buzzes, close the grip to
  take it; swing and let go to throw it.
- **Fists:** on foot with empty hands, hold a trigger to close that hand and swing it fast to punch
  (`fists = false` in `vivr.toml` turns it off). The left trigger alone still talks, loots and
  locks on.
- **Aim dot:** Ctrl+Numpad0 shows or hides a dot where the bullet will hit (also in the menu:
  Weapons > "Aim dot").

### In a car

- The view is the car's cabin; lean to look out of the window.
- Left stick drives (forward = accelerate, back = brake/reverse), right trigger = handbrake.
- **Hold the left grip** to draw your pistol, let go to put it away. It is in the left hand: point
  with it and shoot with the **left trigger**. With the gun out the right stick drives too.
- Getting in and out works as usual (the game's button for it).

### Ladders

- Walk straight at the ladder to take hold. Then close a grip and pull down to climb, hand over hand,
  or use the left stick.

### Phone, food and water

- **Phone:** right stick held in + left stick up takes it out (the d-pad's up). Then the right stick
  moves through it, **A** chooses and **B** goes back.
- **Eating, drinking and diving** are the game's RB: the right grip, only while they are possible.

### Your body in the room

- Crouch and lean for real: the character crouches and leans with you.
- **Sitting down:** menu > Body > "Play seated", once you are sitting straight. The character stands.
- Take real steps: the character walks with you until it is under your head again.

### Keyboard (NumLock on)

| Key | What it does |
|-----|--------------|
| Numpad0 | VR on / off |
| Numpad5 | Recenter (where you look becomes "ahead") |
| Ctrl+Alt+M | VR menu |
| Ctrl+Numpad0 | Aim dot on / off |
| Ctrl+Alt+Num1 | HUD for the headset on / off (HUD mod) |
| Ctrl+Alt+Num2 / Num3 | HUD smaller / bigger |
| Ctrl+Alt+Num8 / Num5 | HUD up / down |
| Ctrl+Alt+Num0 | Centre reticle on / off |
| Ctrl+Alt+Num4 / Num6 | HUD left / right |

The other Ctrl/Shift + numpad keys are developer tests: avoid them while playing.

## The VR menu

Open it with **both thumbsticks held in**, or **Ctrl+Alt+M**. Move with the left stick (up/down
picks a row, left/right changes it), **A** chooses, **B** goes back. With the keyboard: arrows,
Enter, Backspace. You don't walk while the menu is open. Changes apply at once and are saved.

| Page | What you set there |
|------|--------------------|
| VR on | VR on / off |
| Picture | Field of view, image size, delay, prediction, 3D depth (stereo) and its strength, flat screen distance and width, menu size |
| HUD | The HUD panel: distance, size, height, follow your gaze, brightness |
| Controllers | Vibration, stick dead zone, turning (smooth or snap turn and its angle) |
| Game | Sharp picture (no blur, grain, vignette), hide the body, body turn, side steps |
| Body | **Calibrate** (height and arms), height, arm length, camera leads the body, crouch and lean, body follows you, hide the head, play seated |
| Weapons | Two-handed weapons, aim dot, kick, magazine in the hand, reload sounds, reload only by hand, throw by hand, pick things up, long gun on the back |

## Settings files

Everything is in `<larp>\bin\mods\`, beside the DLLs. The menu writes them for you; edit them by
hand only for things the menu doesn't have (each line is explained in the file):

- `vivr_host.toml`: picture in the headset, stereo, HUD panel, controllers.
  Saved changes apply at once, even with the game running.
- `vivr.toml`: the mod (camera, body, arms, weapons, keys).
- `vivr_hud.toml`: the HUD mod.

## Known problems

- Tall ladders, revolvers and flash grenades are untested.
- Everything new in 0.9.175 has only been tried with a simulated headset.
- Looking straight down while crouched, a corner of the sleeve can still be cut.
- The game sometimes closes about 5 seconds after starting. It also happens without any mod: start it
  again.

## If something goes wrong

| Problem | Try this |
|---------|----------|
| Nothing in the headset | Connect Virtual Desktop before starting the game; check `vivr_host.dll` is in `bin\mods`. |
| The Quest controllers do nothing (VODKA) | VODKA is reading pads through `SDL3.dll`. Start it with `play_vr_vodka.cmd`, or set the environment variable `LARP_SDL=0` (VODKA 0.7.7 or newer), or move `SDL3.dll` out of the VODKA folder. |
| The picture shakes or doubles | Frame generation off in larp (F10). With 0.9.150 or older and `fps_lock` on, update: pictures could be shown with the pose of the next one (fixed in host 0.5.27). |
| The world feels too big or zoomed | Menu > Picture: turn on 3D depth (needs DLSS as upscaler), or adjust field of view and image size. |
| Hands or body don't fit you | Menu > Body > Calibrate, then fine-tune Body > Arm length with a tape measure. |
| The view points the wrong way | Numpad5 (recenter). |
| Motion sickness | Menu > Controllers > Turn: snap turn. Keep the game's frame rate as high as you can. |
| The game closed | Send `vivr_host.log` and `vivr.log` in a [bug report](https://github.com/vilaherba-design/gta6-vr/issues/new/choose). |
