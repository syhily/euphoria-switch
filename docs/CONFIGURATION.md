# Configuration and runtime files

## Paths

| Path | Purpose |
| --- | --- |
| `sdmc:/switch/euphoria/error.txt` | Panic, hardware exception, and fatal/uncaptured error diagnostics. Written by the panic hook, `report_error` on startup/run failure, wgpu uncaptured or `checked`/`checked_oom` creation errors, and the libnx CPU exception handler (`crates/yu-horizon/src/exception.rs`, which writes register/PC/FAR dump on data/instruction aborts that never reach Rust panics). Each write replaces the file (not appended), so only the latest error is kept. Fatal startup/run failures exit cleanly to the HOME menu after writing this file instead of triggering the system error dialog. Ordinary `log::warn!`/`log::error!` messages are not written here. |
| `romfs:/game/` | Bundled game data in the NSP (`EUPHORIA_BUNDLE_GAME=1`). At startup (`crates/yu-host/src/run.rs`), if `romfs:/game/pac` is a directory it becomes the data root. |
| `sdmc:/switch/euphoria/game/` | Fallback game data root when `romfs:/game/pac` is absent (program-only `EUPHORIA_BUNDLE_GAME=0`, or missing bundled `pac`). In that fallback case `romfs:/game` is passed as `patch_root`; when `romfs:/game/pac` is the data root, `patch_root` is `None`. |
| `romfs:/fonts/`, `sdmc:/switch/euphoria/fonts/`, `switch/fonts/` | Font search roots, checked in this order for `MiSans.ttf`, `OPPOSans.ttf`, and `OPPOSerif.ttf` (`host_fonts` in `crates/yu-host/src/lib.rs`). |
| `save:/` (Horizon system SaveData) | Save files (account save data, `0x3e00000`-byte data + `0x180000`-byte journal matching `control.nacp`, title ID `05E0F0A100000000`, device name `save` in `crates/yu-horizon/src/save.rs`). Created on first launch if absent. On startup, if `save:/` contains no `*.sd` files, top-level `*.sd` files in `sdmc:/switch/euphoria/save` are copied over and the save device is committed (`crates/yu-host/src/run.rs`). |

## Optional tuning files

Plain-text files in `sdmc:/switch/euphoria/`. Missing or invalid files keep the default behavior.

| File | Effect |
| --- | --- |
| `pump_cap.txt` | Positive decimal VM-command cap per task per tick (for example `200000`). Zero or non-numeric values are ignored. |
| `true_names.txt` | `1`, `true`, `on`, or `yes` (case-insensitive) shows true (right-segment) names on name plates and in the backlog. Default off. |

## Localization

Source editing, review, and packaging are described in the [translation guide](translate/README.md).
