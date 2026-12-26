# Changes to this copy

This folder is a copy of the `viper` crate (`crates/viper`) of VIper v0.2.22,
https://github.com/viper-community/viper, licensed GPL-3.0-or-later (see the repository's
LICENSE). The game mods build against it through a path dependency. Changed:

- `src/runtime.rs`: the first log line no longer names the SDK and its version
  (`running <mod> <version> ...`), the config line no longer names the SDK's shared settings file,
  and the menu-build notice no longer starts with the SDK name.

- `src/runtime.rs`: `set_home_stale_ms`, how long the home thread may stay away before another
  takes its place (as before, 500 ms, unless the mod sets it).

Only `menu/menu.gfx` and its font licence (`menu/DejaVu-LICENSE`) are copied from `menu/`.
