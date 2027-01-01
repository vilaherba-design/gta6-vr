# CLAUDE.md

Instructions for Claude Code (and other AI coding agents) working on this repository. Humans:
see README.md and CONTRIBUTING.md.

## What this is

A VR mod for GTA VI (game build **1.0.2.1**) running on the Xbox Series emulator larp.
Players copy the three DLLs into `<larp>\bin\mods\`: larp loads the host, and the host's
`loader.rs` links the two game mods into game 1.0.2.1 (they use the VIper mod format and API). Target: Meta Quest 3 through Virtual Desktop (VDXR OpenXR runtime).
Long-term goal: something like VRIK for Skyrim (full body, arm IK, hand aiming, holsters).

The launcher in `launcher/` (`GTA6-VR.exe`, Slint; Spanish or English by Windows language; it only sets
environment variables, writes settings (`opciones.rs` is the list: add a line there for each new player setting; the host's go to `vivr_host.toml`, the mod's to `<game>\mods\vivr\settings.toml`, the 3D keys to the two `.toml` files), and turns DLSS 5 off in VODKA's `settings.ini` while the game starts, `dlss5.rs`) and three Rust crates, each its own workspace (build them separately, from their own folder):

| Crate | Output | Notes |
|-------|--------|-------|
| `vivr/` | `vivr.dll`, a VIper mod | `no_std`, freestanding DLL (`/NOENTRY /NODEFAULTLIB`, see `.cargo/config.toml`), links `viper-rt` from the VIper git tag `v0.2.22` and `viper` from `third_party/viper/` (a copy of that tag's crate with the log lines changed, see its `CHANGES.md`; keep changes there minimal and listed). Runs inside the game: camera, body, arms, shots, aim dot, locomotion. |
| `vivr_hud/` | `vivr_hud.dll`, an optional VIper mod | `no_std` like `vivr`; shrinks the game's HUD movies to the centre for the headset. |
| `vivr_host/` | `vivr_host.dll`, loaded by the emulator from its mods folder | `std` Rust with `windows` 0.62 and `openxr-sys` 0.14 (no OpenXR loader). Hooks DXGI and XInput, runs the OpenXR session on the emulator's D3D12 device, controllers as Xbox pad. |

They talk through two shared-memory blocks, `Local\ViperVrPose` (VRP1, host -> mod: head and hand
poses) and `Local\ViperVrGame` (VRG1, mod -> host). Layout: `docs/PROTOCOLO_POSE.md` (Spanish).
Plan and lessons from other VR mods: `docs/PLAN_VR.md` (Spanish).

Key modules: `vivr/src/lib.rs` (entry, settings, keys table at the top), `head.rs` (camera on
the head bone), `pose.rs` (arms after the animation, shots from the gun, aim dot), `strafe.rs` and
`sidestep.rs` (walking sideways/backwards), `relay.rs` (detours that survive hot reload),
`lead.rs` + `eyes.rs` (camera leads the body), `body.rs` + `roomstep.rs` (crouch, lean, room
steps), `fingers.rs`, `twohand.rs`, `holster.rs`, `reload.rs`, `barrels.rs` (break-action shotguns), `blade.rs` (melee), `adjust.rs` (each weapon in the hand), `recoil.rs`, `snap.rs`, `car.rs`,
`postfx.rs` + `sharp.rs` (picture settings), `vrmenu.rs` (in-game VR menu, VIper's menu movie in
`assets/`), `spanish.rs` (the menu's Spanish: every new menu text needs its line there); `force.rs`, `probe.rs`, `watch.rs`, `scan.rs`, `camfind.rs`, `viewport.rs` are research
experiments behind developer keys.
Host: `hooks.rs`, `capture.rs`, `xr.rs`, `render.rs`, `xr_input.rs` + `padmap.rs` + `pad.rs`, `shm.rs`, `depth.rs` + `dump.rs` (stereo), `eyedlss.rs` (a DLSS per eye), `center.rs` (DLSS on a box in the middle), `holster.rs`, `larpui.rs` (UI panel, needs a patched larp), `icons/` (the Quest controllers' buttons in the game's prompts, `quest_icons`).

## Build and test

```sh
# Any OS (the mod's unit tests are plain maths/parsing):
cd vivr && cargo test --target <your host triple, e.g. x86_64-unknown-linux-gnu>
# On Windows the DLL link flags (/NOENTRY...) break the test executable; a RUSTFLAGS of one space
# replaces them for the test run (this is what CI does):
#   cmd:        cd vivr && set "RUSTFLAGS= " && cargo test
#   PowerShell: cd vivr; $env:RUSTFLAGS = " "; cargo test
# Type-check both DLLs from any OS (needs: rustup target add x86_64-pc-windows-msvc):
cd vivr && cargo check --release
cd vivr_host && cargo check --release --target x86_64-pc-windows-msvc
# Real builds (Windows + MSVC build tools): cargo build --release in each folder,
# or scripts\build_all.cmd (set LARP_DIR to copy them to <larp>\bin\mods, or ONLY_BUILD=1).
```

CI (`.github/workflows/build.yml`) builds the three crates on windows-latest and runs their tests. Keep it
green; don't skip or delete tests to make it pass.

## Hard rules

1. **Never add game files or binaries**: no game executables, dumps, archives, keys, extracted
   assets, built DLLs/EXEs, or files from Darner/larp/VIper. `.gitignore` blocks most of them;
   don't work around it.
2. **No personal data**: no absolute paths from anyone's machine (`C:\Users\<name>\...`), user
   names, tokens. Use env vars (`GTA6_DIR`, `LARP_DIR`) or `<game>` placeholders.
3. **Licences**: the repo is GPL-3.0-or-later. Only copy code from compatible licences (MIT,
   Apache-2.0, GPL-3.0...) and keep the original notice plus a row in `THIRD_PARTY.md`. Never copy
   or decompile closed-source mods (VRIK, AFW...). Never paste code from the game.
4. **Game addresses** (RVAs, offsets, struct layouts) are for build 1.0.2.1: comment each one with
   what it is and how it was found, and keep them in one place per module.
5. **Fail safe**: any hook or memory read must check what it finds and log + do nothing instead of
   crashing the game. VIper hooks can return `Ok(AlreadyPatched)`/`Ok(None)`: treat as not
   installed. There is no unpatch: anything that must survive a hot reload goes through `relay.rs`.
6. **Per-frame cost**: the game runs at ~20-40 fps in VR. No allocation, no logging, no blocking
   locks on the per-frame paths (`on_hook_call`, Present hook, XInput hook). Log lines are
   synchronous writes on a game thread.
7. **Never low-pass the head rotation** (it causes sickness); smoothing is only for vertical body
   motion. Every picture sent to the headset must carry the pose it was drawn with.
8. **Shared memory**: if you change a block's layout, bump its version, update both crates and
   `docs/PROTOCOLO_POSE.md` in the same PR.
9. `vivr` is `no_std`: no `std`, no heap unless VIper provides it; use `libm` for maths.

## Working style

- Version numbers: run `python scripts/versions.py take mod host` (only the crates you change) on
  your branch **before** building a new version; it takes the next free number and pushes it, so that
  two branches never have the same one. A build made by joining branches gets its own number and its
  branch is pushed too. `versions.py release` and `versions.py zip FILE` check a release.
- Small, focused PRs, following `.github/pull_request_template.md`. Say what was tested in game
  (game build, larp version, GPU, headset/runtime) or "builds only".
- You can't run the game. Don't claim something works in game unless a human tested it; say what
  a tester should check and which log lines (`<game>\mods\vivr.log`,
  `vivr_host.log`) prove it.
- New behaviour goes behind a setting (in `vivr.toml` / `vivr_host.toml`, documented in
  the example file) when it could break existing setups.
- Code comments and log lines in English. Issues and PRs in English or Spanish.
- Run `cargo fmt` and `cargo clippy` in each crate before committing.
- Before a PR, use the `vr-reviewer` agent (`.claude/agents/vr-reviewer.md`) or `/review-vr`.
