# Configuration and runtime files

## Paths

| Path | Purpose |
| --- | --- |
| `sdmc:/switch/euphoria/error.txt` | Panic, CPU exception, `diagAbortWithResult`, `svcBreak`, `abort()`, and fatal/uncaptured wgpu or pipeline-prewarm error diagnostics. Written by the panic hook, `report_error` on startup/run failure, pipeline prewarm failure reporting (`crates/yu-render/src/wgpu/pipelines/build.rs`), wgpu uncaptured or `checked`/`checked_oom` errors (`crates/yu-render/src/wgpu/device.rs` `record_device_error`), and the libnx fault/abort wrappers (`switch/src/horizon/exception.rs`, via `-Wl,--wrap=svcBreak` in `switch/aarch64-nintendo-switch-newlib.json` and `#[no_mangle]` overrides for `diagAbortWithResult`/`abort`/`__libnx_exception_handler`). Each write replaces the file except `abort()` which appends. Panic and exception wrappers exit immediately via Horizon `svcExitProcess` (`immediate_exit`) instead of triggering the system error dialog or blocking in libnx's teardown sleep loop. Ordinary `log::warn!`/`log::error!` messages are not written here. |
| `sdmc:/switch/euphoria/boot.txt` | Startup progress marker overwritten (single line, replaced each step via `boot_stage`) at each `run()` milestone (`01 enter run` through `10 audio ready, entering main loop`, or failure stages such as `05 display failed: ...`). If the process dies without writing `error.txt`, the line in `boot.txt` is the last reached startup stage. |
| `romfs:/game/` | Bundled game data in the NSP (`EUPHORIA_BUNDLE_GAME=1`). At startup (`switch/src/app.rs`), if `romfs:/game/pac` is a directory it becomes the data root. |
| `sdmc:/switch/euphoria/game/` | Fallback game data root when `romfs:/game/pac` is absent (program-only `EUPHORIA_BUNDLE_GAME=0`, or missing bundled `pac`), in which case `romfs:/game` is passed as `patch_root`. When bundled `romfs:/game/pac` is the data root and `sdmc:/switch/euphoria/game/` exists, that SD card directory is passed as `patch_root` so SD-card `translate.json`, `resources/`, and `ysbin/` override bundled files (`patch_root/translate.json` also takes precedence over bundled `translate.json`). |
| Focus / HOME backgrounding | `switch/src/horizon/focus.rs` registers a libnx `appletHook` for `OnFocusState`/`OnResume`. When the console loses focus (HOME menu, library applet overlay, sleep) without hard-suspending the process, `InputDevices::poll()` reports `suspended`, `Display` clears held stick/touch state, and `app::run` calls `Engine::set_host_suspended(true)`: releases all held inputs, pauses the SDL audio queue, and skips `tick_realtime`/`present`. Regaining focus calls `set_host_suspended(false)`, which resets the realtime clock and resumes audio. |
| Embedded fonts | On Horizon, `OPPOSans.ttf`, `MiSans.ttf`, and `OPPOSerif.ttf` from `localization/fonts/` (in that order, so `OPPOSans.ttf` is `font_bytes[0]`) are embedded in the binary via `include_bytes!` (`host_fonts` in `switch/src/lib.rs`) and passed to the engine. The default host font is OPPOSans (`OPPO Sans 4.0`, selected by family name in `preferred_host_font_choice`), and script literals naming the engine default font (`ＭＳ ゴシック` and the other `ENGINE_DEFAULT_FAMILIES` names) are rewritten to the active host default family so the in-game font menu displays and selects it instead of the script's Japanese default name. Subtitle rasterization also prefers the `OPPO Sans 4.0` family from the embedded font list and enables per-glyph fallback to `MiSans.ttf` for glyphs OPPOSans lacks (such as Japanese kana). |
| `save:/` (Horizon system SaveData) | Save files (account save data, `0x3e00000`-byte data + `0x180000`-byte journal matching `control.nacp`, title ID `05E0F0A100000000`, device name `save` in `crates/yu-save/src/horizon.rs`). Created on first launch if absent. On startup, top-level `*.sd` files from `sdmc:/switch/euphoria/save` that do **not** already exist in `save:/` (existing files are never overwritten, so `config.sd` in `save:/` does not block migration) are copied in via `yu_save::migrate_missing_save_files` and the save device is committed if any file was copied. If system SaveData mounting or creation fails, startup falls back to `sdmc:/switch/euphoria/save` on the SD card and logs a warning. |

## Optional tuning files

Plain-text files in `sdmc:/switch/euphoria/`. Missing or invalid files keep the default behavior.

| File | Effect |
| --- | --- |
| `pump_cap.txt` | Positive decimal VM-command cap per task per tick (for example `200000`). Zero or non-numeric values are ignored. |
| `true_names.txt` | `1`, `true`, `on`, or `yes` (case-insensitive, whitespace trimmed) enables `EngineOptions::true_names` (`create_engine_configured` `true_names` argument) so script character-name replacement from `translate.json` uses the right-hand (true-name) segment of `display_translation` when non-empty instead of `name_translation`/the left segment (`crates/yu-engine/src/translation/read.rs`). Default off. |

## Localization

Source editing, review, and packaging are described in the [translation guide](translate/README.md).
