# vivr inside larp-vr (experimental)

[larp-vr](https://github.com/egaliTechnology/larp-vr) is a larp fork with its own VR picture. These
files let vivr's body and arms run inside it, with larp-vr showing the game. Nothing here is
tested much yet.

- `host-bridge/`: a variant of `vivr_host` (0.5.18-puente.3) for larp-vr. Built and copied as
  `vivr_host.dll` into larp-vr's `mods\` with `vivr.dll`, and started with `VIVR_PUENTE_LARPVR=1`
  in the environment: it draws nothing and opens no OpenXR session of its own; it reads the head
  and controllers from larp-vr's OpenXR calls and gives them to vivr (VRP1/VRH1), loads the game
  mods, and feeds the controllers to the game as our pad layout. Build it like `vivr_host`
  (`cargo build --release` in its folder).
- `larp-vr-vivr-arms.diff`: a patch for larp-vr v0.9.13 (6fdb0a6) that adds a third choice,
  "vivr (body mod arms)", to F10 > 6DoF Motion Controls (saved as `skeletal_ik = 2`). With it
  larp-vr's own arm IK stays off and vivr moves the arms; vivr turns VR on or off when that choice
  changes. larp-vr is GPL-3.0.
  Not needed with larp-vr v0.9.17 or newer: it has this choice built in as "External mod". Pick
  first person yourself there.
- In `vivr.toml` for larp-vr: `larpvr_view = true`, `own_menu = false` (larp-vr's F10 menu is
  used), `synced_eyes = false`, `global_cam = false`. Keep larp's F7 first person off: vivr gives
  first person.
