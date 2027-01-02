**Alpha version of a VR mod for GTA VI on the larp emulator (or its fork VODKA), for Meta Quest 3 with Virtual Desktop.**
Mod 0.9.278 · host 0.5.182 · HUD 0.2.4 · launcher 0.3.20 · game build 1.0.2.1 only.

### Install

**VODKA or vodka-continued, the easy way:** unzip the whole folder anywhere, connect the headset, open `GTA6-VR.exe`, choose the 3D and press Play. Delete any older `vivr` files from VODKA's own `mods` folder first. The program is not signed, so Windows may warn you the first time.

**By hand** (larp, or VODKA without the launcher):

1. Download `gta6-vr-v0.9.278.zip` below.
2. Copy everything in its `mods` folder into `<larp folder>\bin\mods\` (create it if needed). With VODKA: into the `mods` folder beside `vodka.exe` or `vodka-continued.exe`.
3. Frame generation **off**, HDR **off** (on VODKA and vodka-continued the mod now does this by itself, see below).
4. Connect the headset with Virtual Desktop **before** starting the game, then start the game as usual.
5. In game, NumLock on: **Numpad0** VR on/off, **Numpad5** recenter, **Ctrl+Alt+M** (or both thumbsticks held in) VR menu. The first time: VR menu > Body > Calibrate.

**Upgrading from 0.9.128 or older:** the files are now called `vivr*`. Delete the old `viper_vr.dll`, `viper_vr_hud.dll` and `viper_vr_host.dll` from `bin\mods\` (otherwise the mod runs twice). To keep your settings, rename your `viper_vr*.toml` files to `vivr*.toml` and the folder `<game>\mods\viper_vr\` to `vivr\`.

Uninstall: delete those files. Full steps in `INSTALL.txt` inside the zip. Controls and settings: [play guide](https://github.com/vilaherba-design/gta6-vr/blob/main/docs/GUIDE.md).

> **How this was tested:** in the game with a **simulated headset**, not on a real Quest 3 yet. See "What was tested" below. If something looks wrong in yours, please [tell us](https://github.com/vilaherba-design/gta6-vr/issues/new/choose).

### New since 0.9.273

**Fixed**

- **Your gun is no longer put away when a weapon on the ground is out of reach.** In 0.9.273 a short press of the left grip was offered from too far. Now it only works from about 1.3 m, where the game lets you take the weapon.
- **Slim jim, safes and drills**: the right stick and the triggers should now work the lock or the drill, without turning your view or making fists. The same "Minigame trigger" switch turns it off. The way to tell these minigames apart comes from [larp-vr](https://github.com/egaliTechnology/larp-vr).
- **The flashlight shines forward** when you turn it on. Since 0.9.270 it turned round in your hand. The first time you take it out, hold it still for a second before you raise it.
- **Fishing**: B with the line out cuts it, and no longer starts bullet time as well.

**Upgrading from 0.9.273:** replace the `.dll` files and `GTA6-VR.exe`. Your settings are kept.

**What was tested:** in the game with the simulated headset: cutting the line with B, picking up weapons from near and from far, and the flashlight at night. The minigames were only tried by imitating one, not with a real slim jim, safe or drill. The game did not close by itself, with the author's settings or with those in the zip, and it runs as fast as 0.9.273. Not tested: a real Quest 3.

**Still there** with the experimental second eye turned on (`own_other_eye`, off by default): the edges of cars, leaves and lamp posts can still flicker or look jagged. There is a change for cars in this version, but in the game they looked the same.

**It may happen that:**

- Next to something that can be picked up but is not a weapon, a short press of the left grip puts your gun away.
- In a mission with empty hands, the right stick stops turning your view because the mod takes the moment for a minigame. If so, turn off "Minigame trigger" and please send us `vivr.log`.

### New in 0.9.273

A quick update for faults found while playing 0.9.270 on a real Quest 3. None of these fixes had been tried in the game when it was published; see above for what 0.9.273 got wrong.

**Fixed**

- **Edges of lamp posts, walls and cars should no longer flicker** with the experimental second eye turned on (`own_other_eye`, off by default). It came from our own fix in 0.9.270 for the dark specks around leaves.
- **Messages with buttons should no longer jump from side to side** with alternate eyes. In exchange, what is on the panel, except the radar, is renewed in every second picture. "Steady button prompts" in the launcher turns it off (`ui_steady` in `vivr_host.toml`).
- **Picking up a weapon from the ground** should now work with a short press of the left grip, with that hand empty. Held, the grip still opens the weapon wheel.
- **The lock-pick gun should now answer to the right trigger**: pull it again and again with your hand still. The first pull does nothing (the first two with somebody beside you). VR menu > Weapons > Holding them > "Minigame trigger" turns it off (`minigame_trigger` in `vivr.toml`).

**Upgrading from 0.9.270:** replace the `.dll` files and `GTA6-VR.exe`. Your settings are kept, and the new ones start turned on.

**What was tested:** each fix by itself, outside the game. The edges were checked on saved pictures of the game where nothing moves, so please look at cars driving past.

**Seen later:** next to something out of reach, a short press of the left grip put your gun away (fixed in 0.9.278). The edges of cars, leaves and lamp posts still flicker at times with `own_other_eye`.

### New in 0.9.270

**Fixed**

- **The game no longer closes as VR goes on** when its own motion blur is turned on. Some players had it every time. If you added `postfx = false` to `vivr.toml` because of this, you can leave it there.
- **After a hard landing** the view should no longer stay low and ahead of your body. Not tried in the game yet.

**New on your wrist and on your gun** (each one can be turned off in VR menu > HUD or in the launcher)

- **A watch on your left wrist**, beside the radar: the game's hour, your health and armour as two rings, and your wanted stars.
- **Police alert**: with each new star the watch flashes red and blue, and the left controller buzzes twice.
- **Only on the wrist**: the radar, stars, ammo and health are no longer on the floating panel too. They come back there with the weapon wheel open, in the game's menus, and when the headset does not see your left controller. If you play with an Xbox pad, or want them on the panel, turn off "Only on the wrist" (`ui_wrist_only = false` in `vivr_host.toml`).
- **Rounds on the gun**: hold it up and look at it from the side to see the rounds in it and those you carry for it.
- **Heartbeat**: with a quarter of your health or less, both controllers beat like a heart.
- **Subtitles under whoever speaks.** Your own lines and phone calls stay on the panel, and so do cutscenes.

**New in play**

- **Shoot while you jump or fall**: the gun stays in your hand in the air. The idea and part of the method come from [gta6-vr-mod](https://github.com/jokinclown1/gta6-vr-mod) by jokinclown1.
- **Binoculars, fishing rod and flashlight** are meant to work with the triggers now. Bring the binoculars to your eyes, or hold the left trigger, to look through them. **Not tried in the game yet**: if one gives you trouble, turn off VR menu > Weapons > Holding them > "Tools in the hand".
- **The radio menu stays open** when you let go of the stick, so you can choose a station with the stick or the grips.
- **Quest button icons** in the game's prompts, instead of Xbox ones. Off at first: the switch is on the launcher's first page, and it applies the next time you press Play. Drawn with code from [vodka-continued](https://git.gtahub.st/ClemEsBot1/vodka-continued). The launcher now always asks for Xbox icons, so if your copy of vodka-continued already showed Quest ones, turn this switch on.

**Picture**

- **Contrast, colour, shadows and sharpening** can be changed while you play: VR menu > Picture > Look.
- **Less delay in the headset**: the frame pacing of VODKA and vodka-continued, made for monitors, is now off. `engine_pacing = true` in `vivr_host.toml` brings it back.
- With the experimental second eye turned on (`own_other_eye`, off by default): reflections in puddles and wet streets should no longer flicker when you stand or walk (not tried in the game yet; in a fast car they still can), there are fewer dark specks around leaves, and the ground beside your forearm is less blurred. It takes about 200 MB more of the graphics card's memory at 4K.

**Upgrading from 0.9.255:** replace the `.dll` files and `GTA6-VR.exe`. Your settings are kept. The new ones start turned on, except the Quest icons.

**What was tested:** the author played the build just before this one (0.9.267) for about 13 minutes on a **real Quest 3** with Virtual Desktop, without it closing by itself, and the wrist display worked. The motion blur fix, the watch, the alerts, the subtitles, shooting in the air, the radio menu and the Quest icons were also tried in the game with the simulated headset, in the builds where each was made. 0.9.270 itself had passed the automatic code tests, but had not been run in the game when it was published. What it adds to 0.9.267 is the tools, "Only on the wrist", the spare rounds beside the gun and the reflections fix.

**Seen in our tests:**

- With `own_other_eye` turned on, bits of old picture can stay beside your arm when a car passes behind it.
- With very long subtitles, part of the radar's N icon moves together with the words.
- After casting the fishing line, the right stick does not turn your view until you press B or walk away.

### New in 0.9.255

**Controls that changed**

- **Easier controls** (on from the start):
  - **Phone:** push the right stick up, without pressing it in, and let go.
  - **Radar:** click the right stick. Hold it in for the game's markers; the grips now go from one marker to the next.
  - **Cover:** hold B to take or leave it. A touch of B is still bullet time, now when you let go of it.
  - **Bullet time** also by pressing both sticks in for a moment and letting go, as the game's own prompt shows. Held for half a second they still open the VR menu.
  - The old ways go on working. To have only those, turn off "Easy controls" in the launcher, or set `easy_controls = false` in `vivr_host.toml`.
- **The map opens only from the pause menu.** The right stick + menu button shortcut is gone.

**New**

- **Exit game** is in the VR menu: press A, then A again. It closes without saving, so save first. Written by [Synergistic](https://github.com/Synergistic).
- **Shops, phone calls and the game's other cameras in 3D** around you, like the cutscenes. In a shop's list, what you choose hangs in front of you.
- **Your own hands in cars**: a hand that holds the wheel goes round with it, and a free one is where your controller is.
- **The VR menu in Spanish** when Windows is in Spanish. The launcher can choose the language.
- **Throw with the grip** too: swing and open your hand, also with sticky bombs.
- **Being tested, on** (VR menu > Being tested turns each one off):
  - **Real punches**: a fist hurts whoever it touches, where it touches them; an open hand pushes, and both fists in front of your face stop most of a blow.
  - **Drag people by hand**: take hold of somebody knocked out with the grip.
  - **Goods off shelves**: take the small things in shops.
  - **Horn on the wheel**: push the middle of the steering wheel with an open hand.
- **Being tested, off**: swimming with your arms, passers-by who stagger when you run into them, steadier lamps, and hands at their real size (all in the same menu page); a laser for the pause menu (`menu_laser` in `vivr_host.toml`, or the launcher).

**Fixed**

- **Turning round on foot**: your body comes round with the view.
- **Fades to black** cover the whole view, in both eyes at once.
- **After a fall** the gun no longer hangs in the air without a hand.
- **Your hands reach the floor** when you crouch, and the view stays down while you do.
- **Drawing from the right hip** no longer misses when you are turned, bent over or crouched.
- **In a car the view stays in its place** after the driver has bent down for a while.
- **Probable fix for the crash when the HUD starts on Linux**, by [L3xPhantom](https://github.com/L3xPhantom). Not tried on Linux yet: please tell us if it helps.
- With the experimental second eye turned on (`own_other_eye`, off by default), the white spikes on a rifle's stock are gone on two of the three rifles we tried. On the sniper rifle a small black spot can still show when you move it very fast.

**Upgrading from 0.9.210:** replace the `.dll` files and `GTA6-VR.exe`. Your settings are kept. If you keep your own `vivr.toml`, real punches, dragging people, goods off shelves and the horn stay off until you turn them on in VR menu > Being tested.

**What was tested:** in the game with the simulated headset: our whole list of tests, with Lucía and with Jason (weapons, holsters, menus, shops, cars, falls, punches, the new controls and "Exit game"), without the game closing by itself. Most of it was with alternate eyes, PureDark's add-on and the experimental second eye turned on. With the settings in the zip we ran a shorter list (weapons, holsters, menus, cars, falls and the new controls), also without it closing. Not tested: a real Quest 3, and the Linux fix.

**Seen in our tests:**

- Landing from a fall with the pistol out, your hand can cross the view for about a quarter of a second. It did this before too.
- Holding B took cover 15 times out of 16.

### New in 0.9.210

A small update. It only changes the picture if you have the experimental second eye turned on (`own_other_eye`, off by default).

- **Fixed: holes in the forearm** with `own_other_eye` turned on and a rifle close to your face. One eye saw the ground through the arm. The forearm now stays whole, with the hand still or moving.
- A little less work for the mod in every picture.

**Upgrading from 0.9.209:** replace the `.dll` files. Your settings are kept.

**What was tested:** in the game with the simulated headset and `own_other_eye` turned on: two rifles moved slowly and fast, and three guns held still. Not tested: a real Quest 3, and this version with the settings in the zip (0.9.209 ran for almost 7 minutes with them, without closing).

**Seen in our tests:** with `own_other_eye` turned on, a rifle's stock can show white spikes in one eye, near the edge of the picture, when you move it fast. It did this before too.

### New in 0.9.209

**Fixed**

- **The HUD no longer flickers, and the colours are no longer grey, with HDR on.** On VODKA and vodka-continued the game now starts without HDR whenever the mod is loaded, also if you play without the headset. Your own HDR setting is not changed. `hdr_off = false` in `vivr_host.toml` turns this off (also in the launcher).
- **Cutscenes no longer shake** with alternate eyes: at times each eye was given the other one's picture. This fix needs DLSS Ray Reconstruction turned on; without it they can still shake.
- **The game no longer closes when your hand comes near a door placed by a mission.**
- **Guns sit right in the hand with both characters.** Jason and Lucía now each have their own hold; before, they shared one, and some pistols ended up tilted. Jason's fingers close round long guns. The mod learns each long gun again the first times you aim it, so its hold can settle a little then.
- **Jason's watch stays on his wrist** when he holds a rifle. It used to float in the air.

**New**

- **Knives and bats**: hold the right trigger and swing your arm to hit. The trigger alone no longer attacks. VR menu > Weapons > "Knives and bats" brings back the old way.
- **Double-barrel shotguns open by hand**: close your left grip on the barrels and pull down, put the shells in, and lift the barrels to shut it. X opens and shuts it too. VR menu > Weapons > Reloading > "Open the barrels" turns it off.
- **Move any weapon in your hand** until it sits right: VR menu > Weapons > "Weapon in hand". Each weapon keeps its own place, and "Back to normal" undoes it.
- **Menu**: "Two-handed weapons", "Fingers on each gun" and "Long gun on back" are now in VR menu > Weapons > "Holding them".
- **Being tested, off**: `dlss_center` (full DLSS only in the middle of the view; it gained little or nothing in our tests) and `lens_view` (each eye draws only what it sees; things at the edge of the view can come and go).

**Upgrading from 0.9.202:** replace the `.dll` files and `GTA6-VR.exe`. Your settings are kept, and the new ones start turned on, except the two being tested.

**Not tested yet:** all of this on a real Quest 3. Most of our tests were with alternate eyes and the experimental second eye turned on, not with the settings in the zip.

### New in 0.9.202

- **Cutscenes in 3D**: you are inside the scene, as in [larp-vr](https://github.com/egaliTechnology/larp-vr). You see it from where it is filmed, look around with your head, and every new shot starts in front of you. The black cinema bars are left out and the subtitles stay. VR menu > Picture > "Scenes in 3D" (also in the launcher) puts them back on the flat screen. Phone calls and shops still use the flat screen.
- **New launcher**: "VR picture settings" used to open a text file. Now there is a page for each part of the mod, with some 85 settings as switches, bars and choices, each explained in a line, in English and Spanish. You can search, undo, and go back to the original values.
- **Your eyes stay on your side of a door** too, not only of walls (`eye_doors` in `vivr.toml`).
- **Boomer launcher**: its grenade can now be seen in your hand while you reload.
- **The experimental second eye** (`own_other_eye`, still off by default): hands, the gun and the inside of the car come out a little sharper (`fine_filter`).
- **Fixed**: with the launcher, and a `mods` folder in VODKA as well, the VR menu could save the picture, HUD and controller settings in a file that the mod was not reading.

The launcher keeps a copy of each settings file (`<file>.antes-launcher`) before it changes it for the first time.

The cutscenes were tried with the simulated headset, in one long scene with 14 shots, at about 42 frames a second (45 on the flat screen). That was with alternate eyes and the experimental second eye turned on, not with the settings in the zip.

**Seen in our tests, in cutscenes:**

- The top and the bottom 5 % of the view are black.
- When the picture fades to black, a black rectangle can show in the middle for up to a quarter of a second.
- When a shot is filmed from straight above, you have to look down to see what it shows. `scenes_tilt = true` in `vivr.toml` turns those shots towards you instead, but the ground leans and that can make you sick.

### New in 0.9.198

- **Look back**: pull the right stick back. On foot you turn round at once; in a vehicle you see what is behind you while you hold it. VR menu > Controllers > "Look back" turns it off.
- **The game's markers over their places**: with the right stick pressed in and held down, each marker is now drawn over the place it marks, and stays there as you turn your head. `markers_in_world = false` in `vivr_host.toml` puts them back on the panel.
- **Your eyes stay on your side of a wall** or of a parked vehicle when you lean into it (`eye_walls` in `vivr.toml`).
- **Holsters**: they no longer hold weapons you don't carry, and the second pistol always comes out.
- **Ducking in a car** (B held): the view goes down with you in about a second, or almost three with the pistol out. It used to stay up and then jump.
- **The experimental second eye** (`own_other_eye`, still off by default): no fingers repeated when a fast hand stops, and cleaner edges round the gun and the hand. While the markers or the weapon wheel blur the picture, PureDark's add-on makes that eye if you have it turned on, so the gun keeps no outline while you hold still.

**Seen in our tests:**

- Turning round on foot, your shirt or neck can show for about a tenth of a second.
- In a car, looking back far to the right with the pistol out, the pistol can seem to float.
- Only with `own_other_eye`: with the markers open, an outline of the gun when you move your hand; for a tenth of a second after a fast stop, specks beside the torch and a thin gap by the hammer. With `puredark` on as well, the picture stops for up to a second when VR starts, and it takes 0.4 to 0.9 GB more memory of the graphics card.

### New in 0.9.196

- **The weapon wheel opens with your left hand in front of your chest too.** The grip used to bring out food there. Now food only comes out when the closed hand goes straight up to your mouth, and an empty holster no longer takes the grip.
- **The game's markers** (right stick pressed in and held down): a ring shows what you aim at. Look at a marker to read about it and pull the right trigger to set it as your destination, without firing. The menu button shows it on the map.
- **The experimental second eye** (`own_other_eye`, still off by default): the back edge of the slide is clean while you aim still.

### New in 0.9.194

**Picture**

- **Sharper**: the game now draws only the part of the picture your eyes see, with the same number of pixels (`square_view`), and the eye pictures keep their full size. The launcher now recommends DLSS Balanced.
- **Two profiles in the launcher**: "Most detail", or "Smooth (more fps)", which draws VR at 2880x1920.
- **DLSS 5 is turned off for the VR session** if you have it on in VODKA, and put back afterwards.
- **Experimental, off by default**, only with alternate eyes: `own_other_eye = true` in `vivr_host.toml` makes the second eye's picture with our own code instead of PureDark's add-on. Moving hands and passing cars come out more whole. The back edge of the slide often looked frayed while you aimed still; see above.

**Driving**

- **Steer with both hands**: each grip takes the wheel when that hand is at it, and you can go hand over hand.
- **The pistol stays in your left hand** after you let go of the grip, sits in it properly, and shoots where its barrel points. It goes away when that hand takes the wheel, or after some 15 to 20 seconds without using it.
- Fixed: the pistol could not be seen in a car, and the view moved after the pause menu.

**Weapons**

- **The weapon wheel opens over the 3D view**, no longer on a flat screen.
- **Straight bullets**: shots go exactly where the gun points. VR menu > Weapons > "Straight bullets" turns it off, or only for shotguns.
- **Virtual stock**: a long gun held with both hands trembles less. VR menu > Weapons > "Virtual stock".
- **Magazines**: close the left grip at your belt to take one and keep it closed up to the gun. If you open your hand on the way, you drop it. An arm that just hangs down no longer brings one.
- The left hand holds a long gun properly again right after a reload.

**Fixed**

- **VR stays on when you jump or fall**: the view no longer goes to third person.
- **The game closed by itself while starting**: two causes found and fixed. `start_fixes = false` in `vivr_host.toml` turns this off.
- **Stretched fingers**: we found the cause, a hand held at the face while the mod read the body.
- **Rifle scopes**: the view no longer jumps to another side when you start to aim.
- The game's camera shake is kept off the view when you shoot.
- B closes the big map every time.
- The black or stuck picture in the headset ([#11](https://github.com/vilaherba-design/gta6-vr/issues/11)) is fixed for the player who reported it, since 0.9.187.

**Upgrading:** replace the `.dll` files and the launcher. Your settings are kept, and the new ones start turned on, except the experimental one. If you keep your own `vivr_host.toml`, set `stereo_width = 0` in it for the sharper picture.

### Known problems

- With both hands on the wheel, a hand is sometimes drawn in the lap or off the rim. The car still turns properly.
- In a lorry, the shirt can cross the view for a moment a few seconds after you sit down.
- Flash grenades and setting a destination from inside a car are untested.
- Torn or repeated bits can show beside the gun, the hands and cars with alternate eyes and PureDark.
- Looking straight down while crouched, a corner of the sleeve can still be cut.

### New in 0.9.187

**Controls that changed**

- **Weapon wheel: hold the left grip**, then point with the right stick and open the hand to take the weapon. Two places are kept for something else: at your belt the grip takes a magazine, and at the left of your chest, food. The old way (right stick in + left grip) still works, and `grip_wheel = false` in `vivr_host.toml` leaves only that one.
- **X drops the magazine** that is in the gun, so that you can load another. This is not new, but the guide did not say it.

**Fixed**

- **Magazines** stay in place in the hand, also after reloading several times in a row.
- **Long guns**: the hands hold them from outside, without the fingers going into the gun.
- **Big map**: the pause menu shows the whole map, not only its icons.
- **Fingers stretched towards the body**: when the fingers come off the hand, the mod now puts them back.
- After turning VR off and on with Numpad0, you can pick things up again.
- **Launcher**: with VODKA's own mods turned off, VISE no longer starts either.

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

- This is an alpha: expect faults and the odd crash. Please report them with `vivr_host.log` and `vivr.log`.
- Earlier versions were tested by the author with the headset on VODKA 0.7.1 (earlier builds also on larp v1.3.1-rc.4), Meta Quest 3 + Virtual Desktop (VDXR), NVIDIA GPU. The HUD panel has only been tested on VODKA. The DLLs in the zip are built by GitHub from this source.
- In earlier tests the picture in the headset sometimes froze about a minute after VR started. The author has not had it while playing. If it happens to you, turn VR off and on (Numpad0) or restart the game, and please tell us.
- On very fast head turns the edge where new picture comes in can look stretched for a moment (alternate-eye 3D).
- A long sleeve can stretch for a moment when your arm is far from the game's pose. A short-sleeved top looks best.
- The game's prompts show Xbox button icons unless you turn on "Quest button icons" in the launcher.

Unofficial fan project, not affiliated with Rockstar Games or Take-Two Interactive. GPL-3.0-or-later.
