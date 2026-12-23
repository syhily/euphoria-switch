# Rust public API contracts

This document is the single home for public API contracts of the workspace crates. Source files do not
carry `///` or `//!` doc comments; all commentary rules in `AGENTS.md` ("No comments") apply uniformly to
Rust, JavaScript, Python, and shell code. Update this file whenever a documented signature, error type,
precondition, or behavior contract changes.

## Error model

- Domain and format failures are reported as `yu_diag::Diag` (`Result<T, Diag>`). `Diag` implements
  `Display` and `std::error::Error`, carries a registered error code from the owning crate's `code`
  module (`code::ALL_CODES`, `code::is_registered`), a `Boundary` (`Data`, `Format`, `Table`, `Script`,
  `Domain`, `Platform`), a `Severity`, and structured location/cause information.
- `Diag` values passed across crate boundaries must use codes registered in that domain's `code` module
  so diagnostic consumers can classify them without parsing the human-readable `detail` string.
- Typed error enums or structs implement `Display` and `std::error::Error`; wrapper errors that wrap a
  `Diag` or another error implement `source()` to expose the underlying error:
  - `yu_diag::Diag` (`impl std::error::Error for Diag`, message via `Display`).
  - `yu_format::json::JsonError` (`message: String`; `Display` writes `message`, which retains the
    `json: ...` prefix). `json::parse` returns `Result<Value, JsonError>`.
  - `yu_engine::Failure` (`exit: i32`, `message: String`, `diag: Option<Box<Diag>>`; `source()` returns
    the boxed `Diag` when present). `CliResult<T> = Result<T, Failure>`.
  - `yu_vm::vm::VmError` (`Fatal(Diag)` / `Diag(Diag)` variants; `source()` returns the inner `Diag`).
  - `yu_vm::dialog::DialogError` and `yu_format` `script::literal::RewriteError` /
    `script::scenario::RewriteError` implement `Display` and `std::error::Error`.
- `anyhow::Result` is restricted to CLI/devtool binaries and `yu-translate` offline tooling. Library
  crates in `yu-vfs`, `yu-format`, `yu-model`, `yu-render`, `yu-gfx`, `yu-vm`, `yu-save`, `yu-sound`,
  and `yu-engine` do not return bare `String` from data, container, codec, or configuration-format
  parsers. Startup CLI option validators (`parse(&str)`) may return `Result<_, String>` because their
  text is printed verbatim to the launching user.

## Unwrap and panic policy

- `clippy::unwrap_used = "deny"` is set in `[workspace.lints.clippy]` for every Cargo workspace (root
  workspace plus `macos/`, `windows/`, and `switch/`).
- Production library code under `src/` does not call `.unwrap()`. When a value is guaranteed by a
  surrounding condition or invariant that cannot be expressed in types, use `.expect("specific
  invariant")` or `.unwrap_or(...)` with an explicit fallback, or restructure with `let ... else` /
  `if let ... && let Some(...) = ...` chains:
  - Static `Regex::new(...)` patterns use `.expect("static regex pattern is valid")`.
  - Integer slices with fixed length already bounded by an enclosing length check use fixed-size byte
    arrays (`[b[0], b[1], b[2], b[3]]`) or `copy_from_slice` rather than `try_into().unwrap()`.
  - `match` arms that already bind the matched value (`Some(cmd @ ("COPY" | ...))`) bind the value in
    the pattern instead of calling `selected.unwrap()`.
- `.expect(...)` is only used for provable invariants, never to handle untrusted input, I/O, or file
  decoding that can fail on malformed data.
- The following contexts explicitly allow `.unwrap()` via `#[allow(clippy::unwrap_used)]` because
  failure there is a test assertion or build/CLI abort: integration test crate roots (`tests/<name>.rs`
  and `tests/<name>/main.rs`, which apply to their child modules), `src/bin/` entry points, `build.rs`
  scripts, and `yu-test-support`.

## Core crate contracts

### `yu-diag`

- `Diag::new` / `Diag::fatal` / `Diag::recoverable` / `Diag::unimplemented` construct a `Diag` with the
  given code, `Severity`, and `Boundary`. `Diag` is cheaply cloneable (heap-allocated `DiagFields` via
  `Box`, `Clone` deep-clones). `with_detail`, `at_data`, `at_script`, and `with_cause` builder methods
  return a modified `Diag` by value. `Display` is human-readable and never panics.

### `yu-vfs`

- `LookupKey::new(raw: &[u8]) -> Result<LookupKey, Diag>`: validates and normalizes a
  path into canonical backslash-separated components without `.` or `..`. Returns `Err(Diag)` with
  `code::vfs::PATH` on invalid bytes or illegal path segments. `LookupKey::root()` is the root key
  (`is_root() == true`); `parent()` returns `None` for the root key.
- `DataSource` (`Send + Sync`) trait methods (`open`, `open_prefix`, `open_range`, `exists`, `list`,
  `file_len`) are infallible-panic-free on missing paths: missing entries return `Err(Diag)` with
  `code::vfs::MISSING` from `open`/`list` and `false` from `exists`. `open_prefix` and `open_range`
  clamp offsets/lengths past EOF to the available bytes instead of failing or panicking.
- `YpfSource` (YPF container mount): malformed headers, unsupported versions/dialects, bad entry
  compression codes, checksum/hash mismatches (strict verification always on), and truncated payloads return
  `Err(Diag)` with `vfs.ypf.*` codes and never panic on untrusted bytes.

### `yu-format`

- `codec` module (`yu_format::codec`): CP932 is the only text encoding for the game runtime. Free
  functions (`as_str`, `is_lead`, `is_trail`, `char_len_at`, `next_char`, `decode`, `decode_lossy`,
  `encode`, `encode_lossy`, `encode_char`) implement Shift-JIS (CP932) directly. The `Codec` unit
  struct, `CODEC` constants, and `codec` parameters/fields across VFS, VM, model, text, render, and
  dialog APIs are removed; `TextCodec` now carries only `tunnel: Option<&TunnelTable>`. The
  `DisplayConfig` wrapper is also removed: `Yusub`, `BootConfig`, and `Vm` carry
  `tunnel: Option<TunnelTable>` directly (`Yusub.tunnel`, `BootConfig.tunnel`).
- `json::parse(text: &str) -> Result<Value, JsonError>`: parses a complete JSON document. Rejects
  trailing non-whitespace bytes, unterminated strings/escapes, malformed `\u` escapes, control bytes
  inside strings, and malformed numbers. Never panics on arbitrary input. Lone UTF-16 surrogates in
  `\u` escapes are replaced with `U+FFFD` per lossy UTF-8 semantics.
- `text::CharMap::from_pairs(source, target) -> Result<CharMap, Diag>`: returns `Err(Diag)` with
  `code::LIMIT` if the character counts of `source` and `target` differ. Never panics on Unicode input.

### `yu-engine`

- `Engine::new(project, options)` and `Engine::restart()`: initialization or project loading errors
  return `CliResult` (`Failure`). `restart` tears down the current VM and recreates engine state while
  preserving project and engine options. `tick()` advances the VM and returns `CliResult<RenderedFrame>`;
  script fatal errors and I/O failures return `Err(Failure)` rather than panicking.
- `Engine` text and render state getters that borrow active VM or graphics state return `Option` and
  are `None` before boot or after shutdown.
- `Engine::ui_screen_state() -> Option<&ScreenState>` returns the host-side screen state tracker from
  `yu_vm::screen_state`. `ScreenState` observes script label positions (`ES.TITLE.LOOP`,
  `ES.GAMEMAIN.LOOP`, modal `*.LOOP` labels, and `es.S.RETURN*`) on AOT block entry, `native_chain`,
  non-AOT `step_one_fast`, and `call_task_at_label` landings; it never mutates script variables or frames.
- `Vm::call_task_at_label(task, label)` returns `Ok(false)` without pushing a frame or modifying the task
  when `st.frames.len() >= GOSUB_MAX_CALLS - 4`, so external host label calls cannot drive a task into the
  `rt.nesting` fatal error. Missing labels still return `Err(VmError)`.

### `euphoria-switch` (`switch/`)

- `dk_present`:
  - `dk_present::geometry::QuadRect { x, y, w, h }` is a float rectangle with `is_degenerate()` (`w <= 0` or
    `h <= 0`). `letterbox_rect(out_w, out_h, game_w, game_h) -> QuadRect` delegates to
    `yu_host::viewport::fit_viewport` (returning `(0, 0, 0, 0)` when any input dimension is zero), matching
    the touch-mapping letterbox rectangle.
  - `premultiply_rgba(rgba, width, height, src_row_bytes) -> Vec<u8>` converts straight-alpha RGBA rows
    (including padded rows `src_row_bytes >= width * 4`) into tightly packed premultiplied RGBA, stopping
    cleanly if `rgba` is shorter than `src_row_bytes * height`.
  - `dk_present::dksh::parse_dksh_header(bytes) -> Result<DkshHeader, DkshError>` parses the 24-byte
    `DkshHeader` (`magic = 0x48534b44`, `control_sz`/`code_sz` multiples of 256, `num_programs >= 1`), verifying
    that the program header table fits inside `control_sz` and `control_sz + code_sz <= bytes.len()`.
    `DkshError` implements `Display` + `std::error::Error`.
  - On Horizon (`cfg(target_os = "horizon")`), `DkPresenter::new((scene_w, scene_h))` creates the deko3d
    device, graphics queue, embedded DKSH shaders, linear sampler, swapchain on the default `nwindow`, and
    `FRAME_SLOTS` (3) per-slot command buffers, scene textures, staging buffers, and fences.
    `DkPresenter::present(surface, cursor: Option<CursorArgs>, scene_changed: bool) -> Result<bool, String>`
    returns `Ok(true)` when it drew and presented a backbuffer, and `Ok(false)` when the window size, scene
    viewport, upload epoch, and cursor overlay are all unchanged from the last presented frame. It rebuilds
    the swapchain when `window_size()` changes and the per-slot scene textures when `surface` dimensions change.
- `cursor_baked` and `cursor_overlay::cursor_upload_rows_in_bounds`:
  - `cursor_baked` re-exports the `OUT_DIR/pointer_meta.rs` constants (`ARROW_SRC_W`,
    `ARROW_SRC_H`, `ARROW_ROW_BYTES`, `ARROW_HOTSPOT_X`, `ARROW_HOTSPOT_Y` and `HAND_*` counterparts).
  - `cursor_upload_rows_in_bounds(pixel_len, row_bytes, width, height) -> bool` returns `false` if
    `width == 0` or `height == 0`, and otherwise iff `row_bytes >= width * 4` and
    `row_bytes * height <= pixel_len` (computed without 32-bit overflow).
  - `SWITCH_ARROW_BASE_HEIGHT` (44.0) and `SWITCH_HAND_BASE_HEIGHT` (48.0) are the Switch pointer base
    heights at 720p; `pointer_height(output_height, base_height)` scales them by `output_height / 720`
    and clamps to `[20.0, 56.0]`. `overlay_viewport` delegates to `yu_host::viewport::pointer_rect`, which
    positions the sprite so its hotspot lands exactly on `pointer_origin` (`origin - hotspot * scale`)
    without clamping the sprite rectangle itself; `DkPresenter` clips overhanging edges with
    `DkScissor`, so the hotspot reaches the bottom and side rows of game buttons even when part of the
    arrow or hand sprite extends off-screen.
- `display_flow::DisplayFlow`:
  - Platform-independent input distribution shared by the Horizon `Display` shell and host tests:
    `new(width, height)` initializes pointer/focus state at screen center; `apply_snapshot(snapshot,
    screen, engine)` applies `InputSnapshot` (`buttons` as `(slot, pressed)` physical slots, `axes`,
    `touch`, `quit`, `suspended`) against `engine.viewport()` logical size and the given output
    `(width, height)` letterbox viewport. `snapshot.quit` sets `quit_requested()`. When
    `snapshot.suspended` is true, it marks `suspended()`, releases active pointer/button controls,
    and returns without dispatching new hotkeys.
- Horizon modules testable on hosts (`switch/src/horizon.rs`):
  - `focus`, `pad`, `touch`, `swkbd`, and `swkbd_abi` compile on non-Horizon targets; libnx FFI
    implementations (`FocusMonitor`, `LibnxPadIo`, `LibnxTouchIo`, `LibnxSwkbdApi`,
    `show_text_keyboard`, and `InputDevices::new()`) are gated behind `cfg(target_os = "horizon")`.
  - `focus::FocusStateMachine` is thread-safe: `apply_hook(HOOK_ON_RESUME, _)` forces focused;
    `apply_hook(HOOK_ON_FOCUS_STATE, state)` sets focused iff `state == FOCUS_STATE_IN_FOCUS` (`1`);
    any other hook leaves the state unchanged; all three return the resulting focus flag.
  - `pad::InputDevices::with_parts(touch, pad, initial_focused, applet_main_loop)` injects IO on any
    target. `poll_with(quit)` returns `suspended = true` with empty `buttons`/`axes` and `None` touch
    when unfocused, syncing `pad.state.buttons_old = buttons_cur` so held buttons do not retrigger on
    resume. `poll()` uses the focus monitor on Horizon and `applet_main_loop()` to set `quit`.
  - `touch::extract_first_touch(&HidTouchScreenState)` returns `Some((x, y))` only when `count >= 1`;
    `TouchScreen::with_io` and `poll()` work on any target (`TouchScreen::default()` has no IO and
    returns `None`).
  - `swkbd::run_keyboard(api, header, guide, initial, max_chars) -> Result<Option<String>, String>`:
    on `create` error returns `Err` without calling `close` or `show`; after a successful `create`,
    always calls `close` exactly once. Applies `preset_default`, `set_header`, `set_guide`,
    `set_initial`, sets `string_len_max` (`0 -> 64`, else `max_chars`) and
    `return_button_flag = 0`, then calls `show`. Returns `Ok(Some(text))` when `show` returns `0`
    (`SwkbdResult` success), reading `out` up to its first NUL byte (or the full slice if no NUL is
    present), and `Ok(None)` otherwise. Embedded NULs in `header`/`guide`/`initial` are replaced by
    spaces.
- `dialogs` (`src/dialogs.rs`, `decide_dialog_answer`, `build_answer`):
  - Non-input dialogs never call `KeyboardProvider::prompt_text` and always answer with
    `non_input_answer(buttons_count, default_button)` and `text = None`.
  - Input dialogs call `prompt_text` with decoded `header`/`guide`/`initial` and `swkbd_max_chars(input_limit)`
    (`0 -> 64`, otherwise `min(input_limit, 500)`). Confirmation re-encodes text with `request.codec`
    (falling back to `encode_lossy`) truncated to `input_limit` characters (`0` = unlimited) and answers
    button `1`. Cancellation answers `cancel_button` (`buttons_count` when >= 2, else clamped
    `default_button`) and `text = Some(request.default_input.to_vec())` so
    `DialogRequest::requires_text()` is satisfied and cancelling preserves the initial string rather
    than clearing the bound `LETSTR` target.
- `app_flow::AppLoop` (shared by the Horizon `app::run` main loop and host tests):
  - `pre_tick(engine, display_suspended, quit_requested, now)` returns `LoopAction::Break` when
    `quit_requested` or `engine.lifecycle().is_terminal()`; otherwise on `display_suspended` sets
    `engine.set_host_suspended(true)` (idempotently) and returns `Sleep(50ms)` without ticking; on
    resume clears `engine.set_host_suspended(false)`, resets the frame pacing deadline to `now`, and
    returns `Tick`.
  - `pace_after_present(requires_frame_pacing, now)` returns `Yield` when frame pacing is disabled;
    when enabled advances `next_frame` by `FRAME_INTERVAL_60HZ` (~16.667 ms) and returns
    `Sleep(next_frame - now)` if in the future, or resets `next_frame = now` and returns `Yield` when
    behind schedule (never accumulates negative sleep debt, and `pre_tick`'s resume path resets the deadline
    to the resume timestamp).
- `yu-host::button::trigger_game_button(engine, button_name) -> bool` queues the game's own button slot
  trigger/callback flags (`@0x512`/`@0x50b` of the enabled slot whose name matches `button_name`) so the
  game's `SYSTEM` loop dispatches `.ON` on its own GOSUB frame; returns `false` if no matching selectable
  button exists or the write fails. `SoftRenderer::set_prefix_cache_enabled(bool)` toggles screen-prefix
  checkpoint reuse (enabled by default; output pixels are identical to full repaint).
- `yu-devtools::unpack` (`yu-unpack`), `yu-export` removal, and `yu-translate` offline workflow:
  - `yu-export` and the entire CSV/`translate.json` offline text export module (`yu_devtools::export`)
    are removed; `yu-unpack` (`yu_devtools::unpack`) and its `output` helper live directly under
    `yu_devtools`. `Project::data_root` (getter and field) is removed.
  - Removed upstream profiling and counter APIs: `GlyphRun` and `TextStroke` types, `TextStyle.stroke`/`line_spacing`,
    `Engine::font_summary`/`glyph_cache_stats`, the `CacheStats` hit/miss/insertion/memory-bytes counters,
    `TranslationStats` and `Vm` unimplemented-command counters, `YpfSource::payload_bytes_read`,
    `Engine::render_phases`, `SoundState::take_decode_stats` with `DecodeStats` and `StreamCounters`,
    `TextureStore` `decode_us`/`decode_bytes` with `RenderTransfer::decode_us`/`decode_bytes`,
    `DisplayConfig` (callers hold `Option<TunnelTable>` directly), and write-only
    `FrameReport`/`RenderTiming`/`GpuStats` timing fields are removed.
  - `yu-aot` takes only `<game-dir> <output.rs>` and selects blocks from the built-in profile
    in `src/bin/aot/hot.tsv` embedded via `include_str!` (the external `PROFILE.tsv` argument is removed).
  - `yu-translate pack` and the `pack-translation` binary are removed; `yu_translate::pack_value` returns the merged
    root `json::Value` in memory. Offline translation compilation (`yu_translate::compile` with `compile_dir`,
    `compile`, `open_game_source`) and the `yu-yusub` binary live in `yu-translate` (moved out of `yu-devtools`;
    `yu-devtools` no longer depends on `yu-translate` or `yu-vm`, and the unused `yu_engine` `scenario_walk` module is removed).

- `yusub` precompiled translation (`yu_format::translation::yusub::Yusub`, magic `"YSUB"`, version 1):
  - `Yusub { table, tunnel }` carries a pre-encoded `TranslationTable` and `tunnel: Option<TunnelTable>`.
    `TranslationTable` (and `lookup_word` / `lookup_call_arg` / `literals_for` read-only queries) and
    `Yusub` live in `yu_format::translation` (the `yu_vm::translation` module is removed;
    callers match `Option<Value::Str>` at `GOSUB` via `lookup_call_arg`).
  - `to_bytes()` writes a fixed `0` codec id header word plus sorted word, call, literal, and scenario
    sections, an optional trailing speaker-name prefix section (`u32` count + `(match_off, match_len,
    display_off, display_len)` records into the shared pool, skipped on read when absent), and a shared
    byte pool with a tunnel digest; `from_bytes(bytes)` validates magic, version, the zero codec id,
    ranges, UTF-8 file names, unit kinds, codepoints, and tunnel digest, returning `Err(Diag)`
    (`fmt.magic`) on malformed input rather than panicking.
  - `TranslationTable::speaker_name_prefixes()` holds `(match_prefix, display_prefix)` byte pairs built
    by `yu_translate::compile` from two-part character registrations (`match_translation` containing
    `／` with a non-spoiler `name_translation`, plus each `mark_map` mark) when `true_names` is `false`
    (`display_prefix` uses `name_translation`; when `true_names` is `true`, `display_prefix` uses the
    right segment). Pairs are sorted longest `match_prefix` first. When `self.text.bytes` is empty (start
    of a text page), `op_word` replaces a translated `WORD` payload's leading `match_prefix` with
    `display_prefix`, turning a spoiler-masked line such as `？？？／惠辅：“……”` into `？？？：“……”` while
    keeping the `：“…”` flow; revealed single-part lines (`惠辅：“……”`) pass through unchanged.
  - While `BootConfig::translation` holds a `TranslationTable` with non-zero `word_count()`,
    `scenario_count()`, or non-empty `speaker_name_prefixes()`, `GOSUB` to the label `es.TX.CHARNAME.CHK`
    (interpreter `op_gosub`, compiled
    `Plan::Gosub`, and AOT `call` alike) returns immediately without pushing a call frame, keeping the
    full translated line (`speaker：“…”`) in the message text flow instead of splitting the speaker onto
    the separate `NAMEW` layer. Untranslated runs and literal-only tables skip nothing.
- `EngineOptions::yusub: Option<Vec<u8>>` is the only runtime translation input: boot decodes it
    via `Yusub::from_bytes` and applies its `TunnelTable` (defaulting to CP932 with no tunnel
    when absent), without reading `translate.json` or scanning game scripts. The runtime third-
    party patch layer (`yu_engine::patch`, `PatchSelection`/`PatchKind`, `hook.ini` patch-font
    forcing, `codecs.json`, `sjis_ext.bin` tunnel file loading, DLL/EXE heuristics, and the
    UniversalInjectorFramework `uif` / `uif_config.json` / `uif_config.dat` emulator and
    `TextTransform` rules) has been removed from `yu-engine`, `yu-format`, and `yu-render`. PE
    `.exe` icon extraction (`Identity::icon`/`with_icon`) and PE `math3d` auto-detection
    (`math3d_scale`) are also removed: boot fixes `math3d_position_scale` at `1.28` and
    embedded icons directly. Script decryption uses the fixed euphoria `yu_engine::SCRIPT_KEY`
    (`[0x78, 0x1b, 0x73, 0x30]`): the general-purpose key-cracking layer (`yu_engine::keys`,
    `resolve_script_key`, header/editor voting, and `.exe` binary key scans, plus
    `EngineOptions::script_key`) is removed. Video playback uses only the built-in
    `plm::PlmMovieHost` (`crate::movie::build_movie_host()`): the pluggable external movie
    backend (`MovieBackend`, `MovieHostFactory`, `MovieHostSelector`, `UnavailableMovieHost`,
    and `EngineOptions::movie_backend`/`movie_external_factory`) is removed.
    `Project::patch_root` and the `patch_root` arguments on `yu_host::create_engine_*` are gone;
    `SourceOrder` (mounts always pack, then loose, then resources, then `overlay`), `update*.ypf`
    patch-pack layering, `ProjectOverlaySource`/`extra_overlay` (bundled assets go through
    `Project::overlay()` `SharedMem` inserts on every host), and `ChecksumPolicy` (`Loose` index/payload
    hash bypass removed) are removed. `EngineOptions` and `BootConfig` no longer carry `record_events`,
    `unfused`, `debug_mode`, `screen_color`, `dx_mode`, `os_sound`, or `media_readonly`; VM profiling
    counters (`command_hits`, `aot_stats`, `logical_commands`), the `events` event-log Vec (hosts
    receive `VmEvent` directly via `emit`, limited to `FrameStart`, `FrameEnd`, `Text`, and
    `DomainCall` variants), and the `VariableStore` fingerprint cache are removed.

  - Offline `yusub` compilation lives in `yu_translate::compile` (`compile_dir`, `compile`, `encode_text`,
    `allocate_tunnel`, etc., returning `Result<_, yu_diag::Diag>` and encoding in fixed CP932 + tunnel),
    used by tests and `yu-translate --bin yu-yusub <GAME_DATA_ROOT> <TRANSLATE_DIR> <OUTPUT.yusub>`. `yu-yusub` reads
    `localization/translate` directly in memory via `yu_translate::pack_value` (returns the root `Value`
    root JSON without writing `translate.json`; the `yu-translate pack` subcommand and
    `pack-translation` binary were removed) and encodes under CP932 +
    tunnel. Switch `build.rs` embeds `YU_YUSUB` (`yusub_bytes()`) via `EngineFactoryConfig::yusub`; macOS
    and Windows `build.rs` embed compressed `YUSUB_Z` (built via `yu-yusub` when `game/pac/bn.ypf` exists).
- Left-stick pointer motion (`switch/src/display_flow.rs`, `switch/src/gamepad.rs`, `yu_host::input`):
  - `gamepad::axis_events` applies the same raw deadzone to all four stick axes: `|raw| < 8000` maps to `0.0`,
    otherwise `raw / 32768.0` (negative) or `raw / 32767.0` (non-negative).
  - `DisplayFlow` drives the shared `yu_host::input::PointerMotion` with the measured frame `elapsed`
    (which internally caps `dt` at `0.05` s, so high-frequency idle ticks neither stall nor inflate `dt`):
    releasing or reversing direction resets the ramp timer, `t = ((held + dt*0.5 - 0.10) / 0.35)` smoothstep
    ramps from a precise low-speed segment (`900*c^3` capped at `96 px/s`) to the `1200 px/s` cruise speed
    over ~0.45 s, and `advance_pointer_axis` accumulates subpixel remainders while clamping to
    `0..=width-1` / `0..=height-1`.
- Switch main loop (`switch/src/app.rs` on Horizon) and `yu-render` `RenderTuning`:
  - `app::run` calls `DkPresenter::present` every loop tick (not gated on any frame report field), so
    pointer movement still redraws and presents when the engine skips scene recomposition.
  - `EngineFactoryConfig::prefer_cpu` (default `false`) selects `Backend::Soft` in
    `create_engine_configured` and passes `gpu_context: None` so `WgpuRenderer` is not constructed.
    Switch `app::run` sets `prefer_cpu: true` and presents `engine.last_surface` through `dk_present::DkPresenter`
    (deko3d swapchain, linear texture filter, premultiplied alpha-blended GPU pointer quad).
- `logger`: `debug_logging_enabled() -> bool` is `cfg!(debug_assertions)` (`true` in debug builds, `false`
  in release builds). `FileLogger` (`log::Log` implementation, thread-safe via `Mutex<File>`) appends
  flushed lines `[LEVEL][target] message` to its file, creates parent directories on `create`, and
  respects its level filter. In release builds `init_default()` and `init_at(path, level)` do not create
  any file and leave `log` at `LevelFilter::Off`; `switch/Cargo.toml` also enables `log`'s
  `release_max_level_off` feature so `log::*` macros expand to no-ops in release builds. In debug builds
  `init_default()` registers `FileLogger` once and sets `LevelFilter::Off` if creation or registration fails.
- `exception_kind_label(u32) -> &'static str`: maps libnx `ThreadExceptionDesc` values (`0x100`,
  `0x101`, `0x102`, `0x103`, `0x104`, `0x106`, `0x301`) to `"instruction_abort"`, `"other"`,
  `"misaligned_pc"`, `"misaligned_sp"`, `"trap"`, `"serror"`, `"bad_svc"`, and `"unknown"` for all others.

## API contract checklist when editing code

- Changing a return type, error variant, `Diag` code, or panic/fallback behavior requires updating the
  matching section of this file in the same change.
- Do not reintroduce `///` or `//!` comments to document contracts; put contracts in this document and
  encode invariants in types, `Result` types, and tests. Never widen a private item to `pub` solely to
  test it; put all tests in `tests/` (never in `#[cfg(test)]` modules under `src/`) and extend
  integration tests against the public API.
- Do not add `.unwrap()` to production `src/` code; if a case genuinely cannot return `Result`, use
  `.expect("specific invariant")` and ensure tests cover the reachable failure paths.
