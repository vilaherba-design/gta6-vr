# Play guide

*[Español](GUIA.md)*

How to turn VR on, set it up and play. To install the mod, see the
[README](https://github.com/vilaherba-design/gta6-vr#install-players) or `INSTALL.txt` in the release zip.

<img src="guide/start.svg" alt="Four steps: connect the headset with Virtual Desktop, start the game with GTA6-VR.exe, turn VR on with Numpad0, look ahead and recenter with Numpad5" width="900">

**In this guide:** [Turning VR on](#turning-vr-on) · [Controls](#controls) · [Weapons](#weapons) ·
[Throwing and picking up](#throwing-and-picking-up) · [Car](#in-a-car) · [Aircraft and parachute](#in-the-air) · [Ladders](#ladders) ·
[Phone and food](#phone-food-and-water) · [Your body](#your-body-in-the-room) ·
[Keyboard](#keyboard-numlock-on) · [VR menu](#the-vr-menu) · [Closing the game](#closing-the-game) ·
[If something goes wrong](#if-something-goes-wrong)

## Before you start

- **larp settings (F10):** frame generation **off** and HDR **off**. Generated frames have no head
  pose and make the picture shake. Don't use larp's own first-person view (F7) in VR. With VODKA and
  vodka-continued the mod starts the game without HDR by itself, and your own setting is not changed.
- **Headset:** start Virtual Desktop on the PC and connect the Quest 3 **before** starting the
  game. VDXR must be the active OpenXR runtime (Virtual Desktop sets it).
- **Keyboard:** NumLock **on** (the mod's keys are on the numpad).
- Clothes: a short-sleeved top looks best for now (a long sleeve can stretch for a moment).

## The launcher (VODKA)

`GTA6-VR.exe` starts the game with what VR needs, without changing VODKA (except DLSS 5, below). It works with `vodka.exe` and
`vodka-continued.exe`. It comes in English and
Spanish, following Windows.

<img src="launcher.png" alt="The launcher: checks, picture quality, 3D mode and the Play in VR button" width="640">

- **Green, yellow, red:** ready, playable with something missing, or something to fix first.
- **Picture:** how large the game draws before DLSS enlarges it. Balanced is the
  recommended one.
- **Profile:** Most detail leaves the picture as you have it. Smooth (more fps) draws that VR session at
  2880x1920 instead of 3840x2160: a few more frames per second for slightly softer leaves and distance.
  Your game without the headset does not change.
- **3D > Normal:** one picture for both eyes, with depth worked out from it.
- **3D > Alternate eyes (experimental):** the game draws one eye at a time, for truer depth. It moves
  more smoothly with PureDark's add-on: press **Download PureDark** (9 MB, from its author's GitHub
  page). The choice is applied each time you press Play.
- **Quest icons** (off at first): the game's own prompts show the buttons of your controllers, and change with
  what you do: on foot, driving, flying or swimming. Nothing in the game or in VODKA is changed; it applies the next time you press Play.
- **Other mods:** also load the mods in VODKA's own `mods` folder. Take any older `vivr` files out of
  it first.
- **DLSS 5:** if it is on in VODKA, the launcher turns it off for that VR session only. It puts the setting
  back as soon as the game has read it; if something closes badly before that, it does so the next time you
  open the launcher. To keep it on in VR too, set `"dlss5": true` in `gta6-vr.json` with the launcher closed.

### Settings in the launcher

The list on the left has a page for each part of the mod: Picture, HUD and radar, Controllers, Body and view,
Weapons, World and vehicles, and Advanced. You can also type a word in **Find a setting**.

<img src="launcher-settings.png" alt="The Weapons page of the launcher, with switches, bars and choices" width="640">

- **Saved automatically**, in the same files the in-game VR menu uses, so both show the same values.
- **The arrow beside a setting** puts back the value the mod comes with. **Reset this page** does it for the
  whole page, except your height and arm length. **Undo**, at the bottom, takes back the last change.
- **With the game open**, picture and HUD settings change at once. Those the game only reads when it starts are locked until you close it.
- The first time it changes a file, it keeps a copy of it as `<file>.antes-launcher`.

## Turning VR on

1. Start the game with larp. In the headset you first see the game on a big flat screen.
2. Once you are playing (not in a menu or a cutscene), press **Numpad0** on the keyboard, or open
   the VR menu and choose **VR on**. The view is now your head.
3. Stand (or sit) the way you will play and look straight ahead, then press **Numpad5** to
   recenter.
4. The first time: open the VR menu > **Body** > **Calibrate**. Stand straight with your arms
   out to the sides (a T), press **A** and hold still until the message says it is calibrated. This sets your height and arm
   length so the body and hands fit you. If the arms still look short or long, measure from the
   tip of your shoulder to your wrist and set it in **Body** > **Arm length** (it applies at once).

<img src="guide/calibrate.svg" alt="Calibrating: stand straight with your arms out like a T, press A and hold still for 4 seconds" width="900">

In cutscenes you are inside the scene, in 3D: you see it from where it is filmed, look around with
your head, and every new shot starts in front of you. To see them on the flat screen instead, turn
off **Picture** > **Scenes in 3D**. Shops, phone calls and the game's other cameras are seen the same way
(`shots_3d = false` in `vivr.toml`, or the launcher's "Shops and calls in 3D", puts them back on the flat
screen). Its zooms and the phone's own camera stay flat, and VR goes on afterwards by itself.
In a shop's list (guns, for one) what you choose hangs in front of you: the left stick goes through the
list, the right stick turns the thing round, and B, held, closes the list.

## Controls

### Quest controllers (on foot)

<img src="guide/controllers.svg" alt="What each button of the two Quest controllers does on foot" width="900">

<img src="guide/combos.svg" alt="Button combinations: both sticks pressed for the VR menu; right stick pressed and tilted for the d-pad; right stick pushed up for the phone; right stick pressed for the radar and the markers; left grip held for the weapon wheel; B held for cover; left trigger plus right grip to grab someone; the grips for the tabs of the pause menu" width="900">

| Controller | In the game |
|------------|-------------|
| Left stick | Walk (towards where you look; side and back step without turning) |
| Right stick | Turn (smooth, or snap turn if you set it in the menu). Pulled back: turn round (menu > Controllers > "Look back") |
| Right stick pushed up, not pressed | Phone, as you let go. Held for half a second: the app the game keeps there, or what you can do from the vehicle |
| Right trigger | Shoot (RT) |
| Left trigger | Aim (LT) |
| A, X, Y | The pad's A, X, Y |
| B | A touch: bullet time (the game's L3+R3), as you let go; `b_bullet_time = false` in `vivr_host.toml` turns it off. Held: take cover, leave cover (RB). No button crouches: crouch yourself |
| Left stick click | L3 |
| Right stick click (press and let go) | The radar and the bars. While aiming, R3 (zoom) |
| Right stick held pressed in | The game's markers in the world. Each is over its place. Look at one to read about it; the right trigger sets it as the destination, and the grips go from one to the next |
| Menu button (left hand) | Pause menu. The map is in there: press A on it. No other button opens it |
| Both sticks pressed in for a moment and let go | Bullet time, as the game's own prompt shows it (L3+R3) |
| **Both sticks held in for half a second** | **VR menu** |
| Right stick pressed in and tilted | D-pad: left, radio; right, partner menu. The left stick goes on walking |
| Left grip tapped, next to a weapon on the ground | Pick it up (LB). Keep that hand away from the belt, where it takes a magazine |
| Left grip held, on foot | Weapon wheel (LB), except at the belt (magazine) and when it pulls food from the chest |
| Left trigger + right grip, empty hands | Grab the person in front of you; let go of both to release |
| Grips, in the pause menu | Previous / next tab |
| Grips | Take and put away weapons from the body (holsters), pick things up, climb ladders |

The ways of earlier versions go on working too: the right stick pressed in and tilted up (phone) or down (radar, markers), and pressed in with the right grip (cover). If you
would rather have only those, turn off **Easy controls** in the launcher's Controllers page
(`easy_controls` in `vivr_host.toml`).

Your hands are the character's hands: the arms and fingers follow the controllers, and the
gun shoots where it points in your hand.

**What the game does with each button**, on foot:

| To | Do this |
|----|---------|
| Run | Left stick click |
| Jump, climb | **A** |
| Get in a vehicle, use something | **Y** |
| Hit | Swing your arm (see [Weapons](#weapons)), or **X** with empty hands |
| Block or dodge in a fight | **A**, or both fists in front of your face |
| Zoom while aiming | Right stick click |
| Change the radio | In a vehicle, right stick pressed in and tilted left until the radio menu opens, then let go: it stays open. Tilt the stick or press the grips to change station (with a hand on the steering wheel, only the stick); **A** and **B** do what the menu says. It closes by itself after 5 seconds without touching anything, or at once if you press the stick again. A short press and tilt is the turn signal |
| Set off an explosive you have placed | Right stick pressed in and tilted right |
| Call up the partner menu | The same, held |

**The weapon wheel:** hold the left grip closed and point with the right stick at what you want; the
right grip changes between weapons and items. Open the grip to take it. At your belt
the grip takes a magazine, and at the left of your chest it takes out food if the hand goes up at once. The wheel
opens over the 3D view, on the game's panel; if you would rather have it on a flat screen, turn off
menu > Controllers > "Weapon wheel in 3D".

### Weapons

<img src="guide/holsters.svg" alt="Where the weapons are: long guns over the shoulders, pistols at the hips, melee weapons and throwables at the chest" width="900">

- **Draw a weapon:** take your hand to where the weapon is carried and press the grip:
  pistols at the hips (first one right, second one left), long guns over the shoulders, the rest
  (melee, throwables) at the chest. The controller buzzes when your hand is in a holster. The right hip is
  for the right hand only.
- **Put it away:** take the weapon back to its place (or an empty one) and press the grip.

<img src="guide/two-hands.svg" alt="A long gun with the left hand under the barrel, and a pistol held with both hands" width="900">

- **Two hands:** bring your left hand to the gun (under the barrel on a rifle, next to the right
  hand on a pistol). It takes hold by itself and lets go when you move it away.

<img src="guide/two-hands-photo.jpg" alt="A pistol held with both hands in the game" width="640">

<img src="guide/reload.svg" alt="Reloading: left hand down to the belt, magazine up, into the gun" width="900">

- **Reload by hand:** with the left hand, reach down to the belt and close the grip to take a magazine.
  Keep it closed and bring the magazine to the gun; open your hand on the way and you drop it. A ring shows where to go: amber means "over there", green means "you are there"
  (menu > Game > "Guide lights"). On foot the game no longer reloads for you; to have that back, turn
  off Weapons > Reloading > "Reload only by hand". In a vehicle the game reloads as always.
- **Each gun its own way** (menu > Weapons > Reloading, each can be turned off):
  - The empty magazine drops by itself. To drop one that is not empty, press **X** (left controller)
    and take another from the belt.
  - A **pistol** loaded from empty: draw the slide back with your left hand.
  - A **rifle or submachine gun** loaded from empty: draw its handle back with your left hand.
  - A **pump shotgun**: after every shot, draw the pump back and push it ahead with your left hand.
  - **Shotguns and revolvers** take one round at a time.
  - A **double-barrel shotgun** opens: with your left hand on the barrels, close its grip and pull down
    fast. Put the shells in while it hangs open, and lift the barrels from below to shut it. It does not
    fire while open. **X** opens and shuts it too.
- **Virtual stock:** a long gun held with both hands trembles less, as with its stock at your
  shoulder. Weapons > "Virtual stock" says how much (Medium by default) or turns it off.
- **Straight bullets:** your bullets go exactly where the gun points, with no random spread.
  Weapons > "Straight bullets": "Not shotguns" lets their pellets spread, "Off" leaves the game's own.
- **Rifle scopes:** with a sniper rifle, bring it up to your eye and look along it: you see
  through the scope, and the bullet goes where the cross is. Lower the rifle to leave it.
  Weapons > "Scope zoom" goes from 2 to 10 times; "Rifle scope" turns it off.
- **Binoculars:** bring them to your eyes, or hold the left trigger, and you look through them where your
  head points. The right stick up or down zooms, from 2 to 10 times.
- **Flashlight:** the left trigger raises it, and the right one is the game's.
- **Fishing rod:** hold the left trigger to hold it out; hold the right one and let go to cast. Then turn the
  right stick round slowly to move the lure, pull the right trigger to hook the fish, fight it with the left
  stick and turn the right one fast to reel in. **B** cuts the line. While the line is out the right stick does
  not turn your view: press **B** or walk away to have it back.
  Weapons > Holding them > "Tools in the hand" turns the three off.
- **Lock-pick gun and other minigames:** with empty hands the right trigger makes a fist. Tap it again and
  again with your hand still and it is the game's (the first tap is lost, two with somebody beside you); B and
  the right grip are too, until a few seconds after you stop, and the right stick for a moment. With "Real punches"
  on and nobody near, holding it does the same.
  The slim jim, safes and drills are known by themselves: the triggers, B and the right grip are theirs from the
  start, and so is the right stick where it is used, which then does not turn your view.
  Weapons > Holding them > "Minigame trigger" turns all of it off.
- **Fists:** on foot with empty hands, hold a trigger to close that hand and swing it fast to punch
  (`fists = false` in `vivr.toml` turns it off). The left trigger alone still talks, loots and
  locks on.
- **Real punches** (being tested): a fist hurts whoever it touches, where it touches them, and an open hand pushes.
  Both fists held in front of your face stop most of a blow. Menu > Being tested > "Real punches" turns it off,
  and then a fast swing is the game's own punch.
- **Jumping and falling:** the gun stays in your hand in the air, and it fires. Weapons > "Shoot while
  jumping" turns it off.
- **Knives and bats:** hold the right trigger and swing your arm fast to hit. Weapons > "Knives and bats"
  turns it off, and then the trigger attacks.
- **A weapon sits badly in your hand?** Take it, open the menu and go to Weapons > "Weapon in hand": move it
  (ahead, up, right), turn it (muzzle up, to a side) or roll it, and you see it move. Each weapon keeps its
  own, also after you close the game. "Back to normal" undoes it.
- **Aim dot:** Ctrl+Numpad0 shows or hides a dot where the bullet will hit (also in the menu:
  Weapons > "Aim dot").

### Throwing and picking up

<img src="guide/throw.svg" alt="Throwing: hold the trigger, swing your arm, let go of the trigger" width="900">

- **Grenades and bottles:** hold the trigger, swing your arm and let go: they fly the way you throw
  them. With the hand still, the game throws as usual.
- **With the grip:** you can also hold them with the grip closed, swing and open your hand. Sticky bombs too.

<img src="guide/pick-up.svg" alt="Picking things up: bring an empty hand, close the grip when it buzzes, swing and let go to throw" width="900">

- **Loose things:** bring an empty hand to something small. If the controller buzzes, close the grip to
  take it; swing and let go to throw it.
- **Things in shops** (being tested): hands also take the small things on the shelves, and what stands on them
  comes down too. Menu > Being tested > "Goods off shelves".
- **Somebody knocked out** (being tested): close an empty hand's grip on them to drag them; let go in a swing to
  throw them. Menu > Being tested > "Drag people by hand".

### Doors

- **By hand:** put an empty hand on a door, close the grip when the controller buzzes, and pull or push. The
  door follows your hand. You can also push it with an open hand (menu > Game > "Doors by hand").
- Locked doors stay locked. Walking into a door still opens it, as always.

### In a car

<img src="guide/car.svg" alt="What the Quest controllers do in a car" width="900">

<img src="guide/car-photo.jpg" alt="The view from the driver's seat, hands on the wheel" width="640">

- The view is the car's cabin; lean to look out of the window.
- Left stick drives (forward = accelerate, back = brake/reverse), right trigger = handbrake.
- **Press the left grip** to draw your pistol. It stays in the left hand when you let go: point with it
  and shoot with the **left trigger**. It goes away when that hand takes the wheel, when you let go of the
  grip with the hand down in your lap, or after some 15 to 20 seconds without using it (`veh_gun_stays = false` in
  `vivr.toml`: as soon as you let go). While you hold the grip the right stick drives too.
- Getting in and out works as usual (the game's button for it).
- **Steer by hand:** put your hands where the wheel is and close the grips. Turn them as you would turn
  the wheel. One hand is enough, and you can go hand over hand: while one holds on, the wheel stays turned.
  Let go with both and the left stick steers again (menu > Controllers > "Steer by hand").
- **The left grip** takes the wheel when that hand is at the wheel, and the pistol anywhere else, for example
  by the window or raised to aim. While that hand is on the wheel its trigger does not shoot. To have the left grip only for
  the pistol: menu > Controllers > "Both hands on wheel". On motorbikes and boats only the right hand steers.
- **Your own hands:** inside a car your hands are where your controllers are. One that holds the wheel stays
  on its rim and goes round with it. Driving with the stick, with nothing held, the character's hands are on the
  wheel. Launcher > "Your own hands in cars", or `car_hands = false` in `vivr.toml`, to always have those.
- **Horn on the wheel** (being tested): push the middle of the wheel with an open hand. In a car that has nitrous, it
  sets that off instead. Menu > Being tested > "Horn on the wheel".
- With a hand on the wheel the stick is for the pedals; it steers only if you push it well to a side.
- **Look back:** hold the right stick back to see what is behind you; let go to look ahead again. Not while
  the left grip is closed on the pistol: that stick drives then.
- **Motorbikes:** lean your body back to lift the front wheel.

The other buttons, in any vehicle on land or water:

| Button | What it does |
|--------|--------------|
| Y | Get out |
| A | Handbrake, as the right trigger |
| B | Headlights; held, duck |
| X | Hit; in a car, throws the door open |
| Left stick click | Horn, or nitrous if it has it |
| Right stick pressed in and tilted left or right | Indicators |
| The same, held left | Vehicle menu |
| The same, held right | Partner menu |
| Right stick click | The radar. Held: the markers |
| Right stick pushed up | Phone, as you let go. Held for half a second: what you can do from the vehicle. Not while the left hand holds the pistol |

### In the air

<img src="guide/aircraft.svg" alt="What the Quest controllers do in a plane or a helicopter" width="900">

- **Planes and helicopters:** the right trigger gives power, the left one takes it away. The left stick
  flies, X and B turn. Click the left stick for the landing gear, and hold the right one back to look behind.
- **Shooting:** only from armed ones. They start with no weapon chosen: press the right stick in, close the
  left grip, point at a weapon with the right stick and let go. The right grip shoots.

<img src="guide/parachute.svg" alt="What the Quest controllers do with the parachute" width="900">

- **Parachute:** A opens it while you fall. Each trigger is the brake of its side, and the view turns
  with you (menu > Game > "Turn with the chute"). To shoot, hold the left trigger and close the right grip:
  one bullet each time.

### Ladders

<img src="guide/ladder.svg" alt="Climbing: walk at the ladder, close a grip up high, pull down" width="900">

- Walk straight at the ladder to take hold. Then close a grip and pull down to climb, hand over hand,
  or use the left stick.

### Phone, food and water

- **Phone:** push the right stick up, without pressing it, to take it out. Let it go back, and then the right stick
  moves through it, **A** chooses and **B** goes back.
- **Eating, drinking and diving** are the game's RB: the right grip, only while they are possible.
- **Food from the chest** (menu > Game > "Food from chest"): close the left grip at the left of your chest
  and go straight up to your mouth: the food comes out, the controller buzzes, and at your mouth you get
  health back. Let go before that and it goes back. With the hand kept still, the grip opens the weapon wheel.
- **Radar on the wrist** (menu > HUD > "Radar on wrist"): look at the back of your left wrist, like a watch,
  to see the radar and your ammunition.
- **Watch on the wrist**, beside that radar: the game's hour, your health in the outer ring, your armour in the
  blue inner one and, when you are wanted, your stars. With each new star it flashes red and blue and the left
  controller buzzes twice.
- **Only on the wrist:** what your wrist shows (radar, stars, ammunition and health) is not on the panel too.
  Energy, focus, money, the compass and messages stay there. With the weapon wheel open, or when the headset
  does not see your left controller, all of it is back on the panel.
- **Heartbeat:** with a quarter of your health or less both controllers beat like a heart, faster the worse you are.
- **Rounds on the gun:** hold your gun up and look at it from the side, not aiming: beside it you see the rounds
  in it and, smaller, those you carry for it. Amber: few; red: none.
- **Subtitles by speaker:** what people say is written under whoever says it. Your own lines and phone calls stay
  on the panel.
- All of these are turned on and off in menu > HUD.

### Your body in the room

<img src="guide/body.svg" alt="Crouch, walk in your room, or play seated" width="900">

- Crouch and lean for real: the character crouches and leans with you.
- **Sitting down:** menu > Body > "Play seated", once you are sitting straight. The character stands.
- Take real steps: the character walks with you until it is under your head again.

### Keyboard (NumLock on)

<img src="guide/keyboard.svg" alt="The keys on the number pad: 0 turns VR on and off, 5 recenters" width="900">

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
The menu is in Spanish when Windows is, and in English otherwise (the launcher's "VR menu language"
chooses by hand).

| Page | What you set there |
|------|--------------------|
| VR on | VR on / off |
| Recenter | Where you look becomes "ahead" (as Numpad5) |
| Picture | Field of view, image size, delay, prediction, 3D depth (stereo) and its strength, flat screen distance and width, scenes in 3D |
| Picture > Look | Contrast, colour, shadows and sharpening |
| HUD | The size of this menu; the HUD panel: distance, size, height, follow your gaze, radar and watch on the wrist, only on the wrist, police alert, heartbeat, rounds on the gun, subtitles by speaker, hide the crosshair, brightness |
| Controllers | Vibration (and each gun its own), stick dead zone, turning (smooth or snap turn and its angle), look back, steer by hand, both hands on the wheel, weapon wheel in 3D, pick things up, throw by hand |
| Game | Sharp picture (no blur, grain, vignette), hide the body, body turn, side steps, food from the chest, lean on the bike, turn with the parachute, doors by hand, guide lights |
| Body | **Calibrate** (height and arms), height, arm length, camera leads the body, crouch and lean, body follows you, hide the head, play seated, climb by hand |
| Weapons | Virtual stock, rifle scope and its zoom, aim dot, kick, straight bullets, knives and bats |
| Weapons > Reloading | Magazine in the hand, empty one drops, reload sounds, reload only by hand, slide, bolt, pump, rounds one by one, open the barrels |
| Weapons > Holding them | Two-handed weapons, fingers on each gun, tools in the hand, long gun on the back |
| Weapons > Weapon in hand | The weapon you hold: where it sits in your hand and how it is turned |
| Being tested | New things, not sure yet. On at first: real punches, drag people by hand, goods off shelves and the horn on the wheel. Off: steady lamps, hands at real size, people stagger and swim with your arms |
| Exit game | Closes the game without taking the headset off: save first, then press **A** twice |

## Closing the game

1. Save your game. The menu button on the left controller opens the game's pause menu.
2. Open the VR menu (both sticks held in), go to **Exit game** and press **A**, then **A** again. The game closes as
   it is, without saving.

Or close the game's window on the PC: Virtual Desktop shows you the desktop without taking the headset off.

## Settings files

Everything is in `<larp>\bin\mods\`, beside the DLLs. The menu and the launcher write them for you;
edit them by hand only for things they don't have (each line is explained in the file):

- `vivr_host.toml`: picture in the headset, stereo, HUD panel, controllers.
  Saved changes apply at once, even with the game running.
- `vivr.toml`: the mod (camera, body, arms, weapons, keys).
- `vivr_hud.toml`: the HUD mod.

## Known problems

- Flash grenades are untested.
- Most of what is new since 0.9.175 has only been tried with a simulated headset.
- With the experimental second eye (`own_other_eye`) on, a small black spot can show for a moment when you move a
  sniper rifle very fast next to your face.
- In a lorry, your hands lie on the wheel's rim instead of closing round it.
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
| The colours are grey or the HUD flickers | HDR is on. Update to 0.9.209 or later, which keeps it off, or turn it off in VODKA or larp (F10). |
| The game closes as VR goes on (0.9.255 or older) | Write `postfx = false` right below the `[mod]` line of `vivr.toml`, or turn motion blur off in the emulator (F10) before turning VR on. Newer versions do not need it. |
| The game closed | Send `vivr_host.log` and `vivr.log` in a [bug report](https://github.com/vilaherba-design/gta6-vr/issues/new/choose). |
