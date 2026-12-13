# Contributing

Thanks for helping! Issues and pull requests are welcome in **English or Spanish**.

## Before you start

- Open an issue (or comment on one) before big changes, so we don't work on the same thing twice.
- Read [`docs/PLAN_VR.md`](docs/PLAN_VR.md) and [`docs/PROTOCOLO_POSE.md`](docs/PROTOCOLO_POSE.md).
  If you change the shared-memory layout, bump its version and update both sides and the doc.

## Ground rules

- **Never commit game files**: no executables, dumps, `.rpf`/archives, keys, extracted assets,
  screenshots of copyrighted menus beyond what a bug report needs, or emulator binaries.
  No built DLLs either: releases are built from source.
- **No personal data**: no absolute paths from your machine (`C:\Users\<you>\...`), usernames,
  tokens or logs with them. Trim logs before attaching them.
- **Licences**: everything here is GPL-3.0-or-later. Code from other projects is allowed only if
  its licence is compatible, with its copyright notice kept in the file and an entry in
  [THIRD_PARTY.md](THIRD_PARTY.md). Code from closed-source mods (VRIK, AFW, ...) is never allowed,
  not even decompiled. Ideas and maths written from scratch are fine; say where they came from.
- Game memory addresses (RVAs) are for a specific game build: always note the build
  (e.g. `1.0.2.1`) next to them.

## Building and testing

See the README. Before opening a PR:

```bat
cd viper_vr      && cargo build --release && cargo clippy --release
cd viper_vr_hud  && cargo build --release && cargo clippy --release
cd viper_vr_host && cargo build --release && cargo test && cargo clippy --release
```

Then test in game if you can, with frame generation off, and say in the PR what you tested:
game build, larp version, GPU, headset and runtime.

## Code style

- `cargo fmt` before committing.
- Every hook must fail safe: if something isn't found, log it and do nothing instead of crashing
  the game.
- Keep per-frame work small; the game often runs at 20-40 fps in VR.
- Comments and log lines in English are preferred for new code.

## Pull requests

- One topic per PR, with a clear description and how you tested it.
- By opening a PR you agree your contribution is licensed under GPL-3.0-or-later.

## Using Claude Code or other AI agents

You're welcome to help with an AI coding agent. The repo has [CLAUDE.md](CLAUDE.md) (project
context and hard rules, also read by other agents through AGENTS.md), a `vr-reviewer` agent and a
`/review-vr` command in `.claude/`. Open Claude Code in the repo folder and it picks them up. You
are responsible for what you submit: review the diff yourself, and say in the PR what was tested
in game and what was only built.
