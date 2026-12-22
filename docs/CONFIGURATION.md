# Configuration and runtime files

## Paths

| Path | Purpose |
| --- | --- |
| `sdmc:/switch/euphoria/error.txt` | Panic, CPU exception, `diagAbortWithResult`, `svcBreak`, `abort()`, fatal signal, and fatal/uncaptured wgpu error diagnostics. Written by the panic hook, `report_error` on startup/run failure, wgpu uncaptured or `checked`/`checked_oom` errors (`crates/yu-render/src/wgpu/device.rs` `record_device_error`), and the libnx fault/abort wrappers (`switch/src/horizon/exception.rs`, via `-Wl,--wrap=svcBreak` in `switch/aarch64-nintendo-switch-newlib.json`, `#[no_mangle]` overrides for `diagAbortWithResult`/`abort`/`__libnx_exception_handler`, and `signal()` handlers for `SIGILL`/`SIGBUS`/`SIGFPE`/`SIGSEGV`). Each write replaces the file except `abort()` which appends. Exception wrappers and fatal startup/run failures exit cleanly via `_exit(0)` instead of triggering the system error dialog. Ordinary `log::warn!`/`log::error!` messages are not written here. |
| `sdmc:/switch/euphoria/boot.txt` | Startup progress marker overwritten (single line, replaced each step via `boot_stage`) at each `run()` milestone (`01 enter run` through `10 audio ready, entering main loop`, or failure stages such as `05 display failed: ...`). If the process dies without writing `error.txt`, the line in `boot.txt` is the last reached startup stage. |
| `romfs:/game/` | Bundled game data in the NSP (`EUPHORIA_BUNDLE_GAME=1`). At startup (`switch/src/app.rs`), if `romfs:/game/pac` is a directory it becomes the data root. |
| `sdmc:/switch/euphoria/game/` | Fallback game data root when `romfs:/game/pac` is absent (program-only `EUPHORIA_BUNDLE_GAME=0`, or missing bundled `pac`). In that fallback case `romfs:/game` is passed as `patch_root`; when `romfs:/game/pac` is the data root, `patch_root` is `None`. |
| Embedded fonts | On Horizon, `MiSans.ttf`, `OPPOSans.ttf`, and `OPPOSerif.ttf` from `localization/fonts/` are embedded in the binary via `include_bytes!` (`host_fonts` in `switch/src/lib.rs`) and passed to the engine. The default host font is OPPOSans (`OPPO Sans 4.0`, selected by family name in `preferred_host_font_choice`), and script literals naming the engine default font (`ＭＳ ゴシック` and the other `ENGINE_DEFAULT_FAMILIES` names) are rewritten to the active host default family so the in-game font menu displays and selects it instead of the script's Japanese default name. |
| `save:/` (Horizon system SaveData) | Save files (account save data, `0x3e00000`-byte data + `0x180000`-byte journal matching `control.nacp`, title ID `05E0F0A100000000`, device name `save` in `crates/yu-save/src/horizon.rs`). Created on first launch if absent. On startup, if `save:/` contains no `*.sd` files, top-level `*.sd` files in `sdmc:/switch/euphoria/save` are copied over and the save device is committed. If system SaveData mounting or creation fails, startup falls back to `sdmc:/switch/euphoria/save` on the SD card and records the error in `boot.txt` (`switch/src/app.rs`). |

## Optional tuning files

Plain-text files in `sdmc:/switch/euphoria/`. Missing or invalid files keep the default behavior.

| File | Effect |
| --- | --- |
| `pump_cap.txt` | Positive decimal VM-command cap per task per tick (for example `200000`). Zero or non-numeric values are ignored. |
| `true_names.txt` | `1`, `true`, `on`, or `yes` (case-insensitive, whitespace trimmed) enables `EngineOptions::true_names` (`create_engine_configured` `true_names` argument) so script character-name replacement from `translate.json` uses the right-hand (true-name) segment of `display_translation` when non-empty instead of `name_translation`/the left segment (`crates/yu-engine/src/translation/read.rs`). Default off. |

## Localization

Source editing, review, and packaging are described in the [translation guide](translate/README.md).
