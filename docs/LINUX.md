# Linux: VODKA under Proton, with WiVRn

**Experimental.** The mod runs on Linux with VODKA's Linux build (its `linux/run.sh`, which starts
it under Proton through umu-launcher) and [WiVRn](https://github.com/WiVRn/WiVRn) as the OpenXR
runtime. It was tested with a Quest 3 over Wi-Fi: picture around the head, head tracking, Touch
controllers as the game's pad, arms and car cockpit view (versions at the end). So far the game
crashes after 10 to 20 minutes in VR, so save often. Known problems:
[#5](https://github.com/vilaherba-design/gta6-vr/issues/5).

## How it fits together

Nothing in the mod changes. vivr_host finds the OpenXR runtime through the registry as on
Windows: Proton sets `ActiveRuntime` to its own bridge, `C:\openxr\wineopenxr64.json`.
wineopenxr passes the calls to WiVRn and serves `XR_KHR_D3D12_enable` on vkd3d-proton's Vulkan
device, so no `runtime_json` is needed.

Proton turns that bridge on only after it finds an **OpenVR runtime**. Install
[xrizer](https://github.com/Supreeeme/xrizer) too: WiVRn finds it and lists it in
`~/.config/openvr/openvrpaths.vrpath`.

## What you need

- GTA VI build 1.0.2.1, legally dumped by you, already working with VODKA's Linux build.
- WiVRn on the PC, and the WiVRn app on the headset (Quest: Meta Store).
- xrizer. The WiVRn Flatpak includes it. With distribution packages, install it as well, e.g. on
  Arch from the AUR: `wivrn-server wivrn-dashboard xrizer`.
- With an AMD or Intel GPU there is no DLSS, so no 3D depth (`stereo`). Both eyes see the same
  picture, around the head.

## Setup

1. **Firewall**, if you have one. Open 5353/UDP (Avahi, how the headset finds the PC) and 9757
   UDP+TCP (WiVRn), ideally to your home network only. With UFW:

   ```sh
   sudo ufw allow from 192.168.1.0/24 to any port 9757
   sudo ufw allow from 192.168.1.0/24 to any port 5353 proto udp
   ```

   Replace `192.168.1.0/24` with your own network.

2. **Start WiVRn** (`wivrn-dashboard`) and connect the headset from its WiVRn app. The first time,
   pair it with the PIN the dashboard shows. WiVRn makes itself the active OpenXR runtime while it
   runs.

3. **Install the mod**: copy everything in the zip's `mods/` folder into the `mods/` folder beside
   `vodka.exe`, as on Windows. To keep the files elsewhere (so normal launches stay without the
   mod), set `VIVR_MODS_DIR` to that folder when you start.

4. **Start the game** with `play_vr_vodka.sh` from the zip (`scripts/` in the repository):

   ```sh
   VODKA_DIR=~/Games/vodka GTA6_DIR=~/Games/gta6 bash play_vr_vodka.sh
   ```

   Its first line is the OpenXR runtime it found, e.g.
   `OpenXR runtime: /usr/share/openxr/1/openxr_wivrn.json`. `--print-env` as the first argument
   shows what `run.sh` would use and starts nothing.

5. **Turn VR on** once you are playing (not in a menu or a cutscene): hold **both thumbsticks in**
   and choose **VR on** in the VR menu. Numpad0 works too, with NumLock on, but only while the game's
   window on the PC has the keyboard focus.

Until VR is on, the headset shows the game on a flat screen in front of you. That is the mod's
view in menus, in cutscenes and with VR off, not a problem.

## What play_vr_vodka.sh sets

The VODKA settings of `play_vr_vodka.cmd`, with three groups left out:

- Kept: frame generation and the aim vignette off, a 60 fps cap, Xbox prompts, the DualSense
  triggers and the trainer.
- Left out: `LARP_DEPTH_OF_FIELD=0`, `LARP_DARK_EDGES=0`, `LARP_HEAT_HAZE=0` and
  `LARP_UPSCALER_SCALE=0.58`. With them, the game crashed about 2 s after VR came on, in two
  tries out of two. Without them, VR ran for 17 minutes. Which of the four causes it is not known
  yet. The upscaler follows your own F10 settings.
- Left out: `LARP_MFG_UNLOCKER=0`, because `run.sh` takes that variable as a path.

These settings are part of what VODKA keys its shaders and pipelines to, so the first VR launch
translates and builds them again. That takes a few minutes.

For Linux it also sets:

| Variable | Why |
|----------|-----|
| `PRESSURE_VESSEL_IMPORT_OPENXR_1_RUNTIMES=1` | Lets the Steam Runtime container Proton runs in see WiVRn's runtime, its library and its socket. |
| `VIVR_UI_CAPTURE=0` | Turns off the HUD panel, which makes the game quit about 1 s after start under Proton ([#5](https://github.com/vilaherba-design/gta6-vr/issues/5)). The HUD stays in the picture. `VIVR_UI_CAPTURE=1` tries the panel again. |
| `VR_OVERRIDE` | Only if xrizer is under `/usr`: the container sees the host's `/usr` as `/run/host/usr` (WiVRn's Steam launch options do the same). |
| `LARP_MODS_DIR` | Only with `VIVR_MODS_DIR`. |

HDR: keep it off in F10.

## Logs

- `vivr_host.log`, in the `mods/` folder beside `vodka.exe` if there is one, otherwise beside
  `vivr_host.dll`. When the chain works it has
  `headset: OpenXR runtime: WiVRn 'v26.11' ... (C:\openxr\wineopenxr64.json)` and
  `headset: session made`, and its `stats:` lines count pictures `around the head` once VR is on.
- `vivr.log`, in `<game>/mods/`, as on Windows. That is also where the VR menu keeps its saved
  settings. If the folder doesn't exist there is no file, so create it. The same lines are also in
  VODKA's own log, as `title: viper: ...`.
- VODKA's log: `~/.cache/vodka/last-run.log`. Crashes: `crashes.log` in VODKA's data folder (and
  the game's own crash reports in its `temp/` folder).
- The terminal shows WiVRn's client messages. When vivr_host has opened its session, it shows
  `LOG in xrCreateInstance` with `applicationName: vivr_host`.

## Problems

- **The game quits about a second after it starts**, with no crash record: the HUD panel. Check
  that `VIVR_UI_CAPTURE` isn't set to 1.
- **"No active OpenXR runtime"**: WiVRn isn't running.
- **vivr_host.log has no `headset:` lines, or the runtime is missing**: check that
  `~/.config/openvr/openvrpaths.vrpath` lists xrizer (restart WiVRn after installing it).
- **The picture freezes and the controllers stop**: the headset's own system menu is open, so the
  game's session loses focus. Close it.
- **No 3D**: no DLSS (AMD, Intel), see above.
- **The game crashes after a while in VR.** It happened twice, after 9 and 17 minutes: once 1 s
  after getting out of a car, once during a gunfight. Both crashes were in the same part of the
  game's code
  ([#5](https://github.com/vilaherba-design/gta6-vr/issues/5)). VODKA writes them to `crashes.log`.
- **The game crashes about 2 s after VR comes on**: one of the picture settings that
  `play_vr_vodka.sh` leaves out (see above) is set, in the environment or in F10.
- **The game's crash reporter tries to upload its report** (to `submit.backtrace.io`, with a
  memory dump). To stop it, add `0.0.0.0 submit.backtrace.io` to `/etc/hosts`.

## Tested with

| | |
|-|-|
| Mod | v0.9.149 (vivr 0.9.149, vivr_host 0.5.22-hud, vivr_hud 0.2.2) |
| VODKA | 0.7.7 (Linux tarball, `linux/run.sh`, umu-launcher 1.4.3) |
| Proton | Experimental `experimental-11.0-20261203b` (steamrt4) |
| Game | 1.0.2.1 |
| PC | AMD Radeon RX 9070 XT (RADV, Mesa 26.3.2), CachyOS, kernel 7.3.9, KDE Plasma 6.8 (Wayland) |
| VR | Quest 3 over Wi-Fi, WiVRn 26.11, xrizer 0.6 |
| Result | With `play_vr_vodka.sh`: 17 minutes with VR on, then a crash in the game's code. Median frame rates: the headset at 89 fps (69–90), the game at 47 fps (16–60) at 3840x2160 (FSR from 2560x1440, F10 set to Quality). |
