# Controls

On Horizon the port reads the controller and touchscreen directly through libnx, without SDL joystick or
controller windows. `switch/src/display.rs` calls `sdl2::init()` (`SDL_Init(0)`) and passes the `Sdl` handle
to `Audio::new` (`switch/src/audio.rs`, `audio/output.rs` `AudioQueue`) so SDL's audio subsystem is available;
it never creates an SDL window or `GameControllerSubsystem` (an SDL window on Switch binds an EGL surface to
`nwindowGetDefault()`, which conflicts with the deko3d swapchain, and opening SDL joysticks can invoke
Nintendo's controller-pairing applet). Hardware polling is encapsulated in
`switch::horizon::InputDevices` (`switch/src/horizon/pad.rs`, `touch.rs`), returning an `InputSnapshot`
(`buttons`, `axes`, `touch`, `quit`):

- `switch/src/horizon/pad/platform.rs` (exported via `pad.rs`): `padConfigureInput(1, 0x1f)`
  (`HidNpadStyleSet_NpadStandard`: Pro Controller,
  Handheld, dual Joy-Con, and single left/right Joy-Con styles) and `padInitializeWithMask` for
  `HidNpadIdType_No1 | HidNpadIdType_Handheld` (bits `0` and `32`, equivalent to libnx `padInitializeDefault`).
- `switch/src/horizon/touch.rs`: `hidInitializeTouchScreen` and `hidGetTouchScreenStates` (first active
  touch point).
- `InputDevices::poll()` calls `appletMainLoop()` first each frame; when it returns `false` (e.g. HOME-menu
  quit), `snapshot.quit` is `true`, `Display` sets `quit`, and the main loop exits cleanly.
- Dock / TV resolution changes are handled even while the game screen is idle: `app::run` presents when
  either `frame.report.rendered` or `presenter.needs_resize()` (swapchain size differs from `NxWindow`)
  is true, and `GpuPresenter::present` resizes and reconfigures the surface before drawing.
- A libnx `appletHook` (`switch/src/horizon/focus/platform.rs`) tracks focus state (`OnFocusState` / `OnResume`).
  While unfocused (`snapshot.suspended == true`), `Display` releases held pointer/scroll/touch state and
  `app::run` suspends the engine (`set_host_suspended(true)`: releases held inputs, pauses SDL audio, stops
  ticking and presenting) until focus returns, where the clock is reset and audio resumes.

## Input mapping chain

Each frame `Display::poll_events` calls `self.input.poll()` (`InputDevices::poll()` runs `appletMainLoop`,
`PadInput::update` — `padUpdate` plus button and stick sampling — then `TouchScreen::poll`), converts the
`InputSnapshot` into `YuEvent`s (touch into cursor + button events in `Display`), and dispatches them to
the engine before moving the pointer and updating scroll:

1. **Buttons** (`switch/src/gamepad.rs` `PHYSICAL_BUTTONS`, 17 slots: legacy slots `0`–`14` plus slots `15`–`16` for ZL/ZR):
   libnx button bits map to fixed slot indices `0`–`16`. Only transitions (`buttons_cur ^ buttons_old`)
   emit `(slot, pressed)` entries in `InputSnapshot.buttons` (emitted as kind `3` pad-button `YuEvent`s by
   `Display`); holding a button does not repeat menu actions. Slot `5` has mask `0` and produces no events.
2. **Slot → internal code** (`switch/src/input.rs` `pad_button_code`, dispatched for event kind `3`):
   slots without an internal code return `0` and are ignored.
3. **Internal code → engine input or host action** (`Display::handle_button`, also used directly by touch
   via kind `1` with code `13`):
   - On button press (`value != 0`) while a visible layer ID contains `ES.CONFIG.` (`config_visible` in
     `crates/yu-host/src/lib.rs`):
     - code `2` (B): calls `HostAction::CloseConfig` (`ES.CONFIG.BTN.BACK.ON`) once until settings close
       (`cancel_pending` prevents repeat while B is held or until `config_visible` becomes false), then
       returns without setting `MOUSE_R`.
     - code `18` (Plus): ignored while settings are visible.
   - Otherwise, on button press, codes with a `host_action` (`16`, `17`, `18`, `19`) call
     `Engine::call_task_at_label` (`Display::activate`) and do not set engine button inputs. Task name and
     label selection: if `engine.script_running("scenario_start.txt")` is true (title screen script), task is
     `es.IDSubTask` and `Config` uses `title_label()`; otherwise task is `es.IDBtnTask` and `label()` is used.
   - All other codes call `engine.set_input(name, pressed)` for every name in `button_names(code)` on both
     press and release. `set_input` keeps `held` membership in `InputState` and updates the input timeline:
     on the press frame the counter becomes `1` and increments each held frame (`InputCounter::step` in
     `crates/yu-model/src/input.rs`); on release it goes to `-1` and decrements negative.

## Controller buttons

Physical labels below are the printed Nintendo labels on Switch hardware (`HidNpadButton_*` bit values).

| Switch button | libnx bit | Slot (`PHYSICAL_BUTTONS`) | `pad_button_code` | Action | `button_names` / label |
| --- | --- | --- | --- | --- | --- |
| A (right face button) | `1<<0` | `0` | `1` | Confirm / left-click at the pointer | `MOUSE_L` |
| B (bottom face button) | `1<<1` | `1` | `2` | Cancel / right-click (`MOUSE_R`); closes settings via `ES.CONFIG.BTN.BACK.ON` when settings are visible | `MOUSE_R` |
| X (top face button) | `1<<2` | `2` | `16` | Save menu via `HostAction::SaveMenu` (`es.IDBtnTask` label `ES.GAMEMAIN.BTN.SAVE.ON`) | — (host action) |
| Y (left face button) | `1<<3` | `3` | `17` | Load menu via `HostAction::LoadMenu` (`es.IDBtnTask` label `ES.GAMEMAIN.BTN.LOAD.ON`) | — (host action) |
| Minus (`-`) | `1<<11` | `4` | `6` | Emergency screen toggle: sends `KEY_ESC` (see [Emergency screen](#emergency-screen)) | `KEY_ESC` |
| Plus (`+`) | `1<<10` | `6` | `18` | Settings on title, MENU in-game via `HostAction::Config` | — (host action) |
| L (left shoulder) | `1<<6` | `9` | `15` | Fast-forward while held (see [L fast-forward](#l-fast-forward)) | `KEY_CTRL` |
| R (right shoulder) | `1<<7` | `10` | `19` | Quick-save via `HostAction::QuickSave` (`es.IDBtnTask` label `ES.GAMEMAIN.BTN.QSAVE.ON`); if the quick-save confirmation dialog (`ES.QSAVE.BTN.YES`) is already open, pressing R again calls `ES.QSAVE.BTN.YES.ON` directly to save immediately | — (host action) |
| D-pad Up | `1<<13` | `11` | `7` | Directional input | `KEY_UP` |
| D-pad Down | `1<<15` | `12` | `8` | Directional input | `KEY_DOWN` |
| D-pad Left | `1<<12` | `13` | `9` | Directional input | `KEY_LEFT` |
| D-pad Right | `1<<14` | `14` | `10` | Directional input | `KEY_RIGHT` |
| ZL (left trigger) | `1<<8` | `15` | `20` | Quick-load: calls `HostAction::QuickLoad` (`es.IDBtnTask` label `ES.GAMEMAIN.BTN.QLOAD.ON`) to open the confirmation dialog; if `ES.QLOADCONF.BTN.YES` is already visible, pressing ZL again calls `ES.QLOADCONF.BTN.YES.ON` directly to load immediately (B cancels) | — (host action) |
| ZR (right trigger) | `1<<9` | `16` | `24` | Skip-mode toggle: pulses `KEY_N` (native `BTN.SKIP.ON` hotkey, single-frame `pulse_input`) | `KEY_N` (pulse) |
| L3 (left stick click) | `1<<4` | `7` | `22` | Backlog toggle: pulses `KEY_BS` (opens the backlog; pressing L3 again or B closes it) | `KEY_BS` (pulse) |
| R3 (right stick click) | `1<<5` | `8` | `21` | Auto-play toggle: pulses `KEY_A` (native `BTN.AUTO` hotkey) | `KEY_A` (pulse) |

Notes on specific buttons:

- **Plus (`HostAction::Config`)**:
  - Title screen (`scenario_start.txt` running): calls `es.IDSubTask` label `ES.TITLE.BTN.CONFIG.ON`, which
    runs `es.S.GOSUB.OVER "ES.CONFIG"`. Verified on local game data: settings open (`config_visible` true).
    While `scenario_start.txt` is running and settings are not open, the gameplay-only host actions X
    (`SaveMenu`), Y (`LoadMenu`), R (`QuickSave`), and ZL (`QuickLoad`) are suppressed so they do not jump
    `es.IDSubTask` into `es_gamemain.yst` labels from the title screen.
  - In-game (`scenario_start.txt` not running): calls `es.IDBtnTask` label `ES.GAMEMAIN.BTN.MENU.ON`, which
    calls `ES.SCENARIO.SS` and `es.S.GOSUB "ES.MENU"` and opens the right-side System Menu (`環境設定` /
    `タイトルに戻る` / `ゲームを終了する` / `ゲームに戻る`).
  - Ignored while settings are visible (`code == 18` branch in `handle_button`). Pressing Plus while the
    System Menu (rather than settings) is open is not suppressed by `config_visible`, since the MENU layer
    IDs are `ES.MENU.*`, not `ES.CONFIG.*`.
- **B (`code == 2`)**:
  - Outside settings: emits `MOUSE_R` (except while the shortcut help screen `HELP.BG` is open, where B emits
    `KEY_BS` to close the help). Game dialog BACK buttons declare `"MOUSE_R"` in `es.BT.KEY.SET` (for example
    `BTN.BACK` in script `s60`/`s96` maps `MOUSE_R`, `BS`, `SPACE` to back), so B cancels/closes dialogs. In
    story, `MOUSE_R` also hides the message window (`BTN.ERASE.SHORTCUT`) and pressing B again restores it.
    Inside settings `ES.CONFIG.BTN.BACK.ON` is called on `es.IDSubTask` when `scenario_start.txt` is running
    and on `es.IDBtnTask` otherwise; both close settings and run `es.GSD.SAVE`.
- **R (`HostAction::QuickSave`)**:
  - Calls `es.IDBtnTask` label `ES.GAMEMAIN.BTN.QSAVE.ON` (script `s56` pc `469`). Do **not** use
    `ES.GAMEMAIN.BTN.QSAVE.ON.LEnd`: `.LEnd` is the label after the `IF` block on `QSAVE.ON` and contains only
    `RETURN` (script `s56` pc `476`), so jumping to it is a no-op.
  - `QSAVE.ON` checks auto mode (`ES.AUTO.LOOP`), snapshots state (`ES.SCENARIO.SS`), and invokes
    `es.S.GOSUB.OVER "ES.QSAVE"`. In default settings this opens the game's confirmation dialog
    「クイックセーブしますか？」 with `OK` and `キャンセル` buttons; confirming writes `save10001.sd` (quick-save
    slot base `@0x0485` = `10001`) via `es.Save`. The confirmation dialog can be disabled in game settings
    (`ES.CONFIG.CONF.QSAVE`); when disabled the script writes the quick-save slot directly.

### Unbound controller inputs

By design these produce no game action:

- **Single Joy-Con SL / SR** (`HidNpadButton_LeftSL`/`RightSL`/`LeftSR`/`RightSR`): not mapped (Joy-Con pair in
  `HidNpadStyleSet_NpadJoyDual` exposes the standard slots above; single Joy-Cons rely on the standard
  shoulder bits provided by Horizon).

### Additional shortcut bindings

These use the game's own keyboard/button hotkeys (verified in `es_gamemain.yst` / `メイン画面設計.txt` and in
`normal_runtime_parity` runtime tests):

- **R3 (`KEY_A` pulse)**: toggles auto mode (`@1121` flips `0`↔`1`); pressing L, R, or B while auto mode is
  active also stops it through the game's own `ES.AUTO.LOOP` hooks.
- **L3 (`KEY_BS` pulse)** and **right stick up** (`MOUSE_U`): open the backlog (`LOG`); inside the backlog,
  D-pad Up/Down (`KEY_UP`/`KEY_DOWN`) and right-stick scroll (`MOUSE_U`/`MOUSE_D`) scroll line by line, and
  L3 or B (`MOUSE_R`/`KEY_BS`) closes it. Right-stick down (`MOUSE_D`) in story advances text (`MOUSE_D` is
  in `TIP.CLICK`'s `KEY.SET` binding, verified in story).
- **ZR (`KEY_N` pulse)**: toggles skip mode (`@1120`), running the game's `BTN.SKIP.ON` handler (which stops
  auto mode and toggles `@1120` when allowed by settings; on unread-only default settings it stops at
  unread text).
- **Right stick left (`sticks[1].x`) → `KEY_P` (Previous Choice / `PREVSEL`)**: pulses `KEY_P` to trigger
  `BTN.PREVSEL`. If a previous choice snapshot exists and the confirmation dialog (`ES.PREVSELCONF.BTN.YES`)
  is visible, pushing right stick left again calls `ES.PREVSELCONF.BTN.YES.ON` directly to jump back (B
  cancels).
- **Right stick right (`sticks[1].x`) → `KEY_ENTER`**: pulses `KEY_ENTER` (keyboard confirm / advance text;
  also confirms highlighted selections in `es_select` where `KEY_ENTER` is handled).
- **Right stick horizontal detection**: `right_stick_x_direction` (`switch/src/input.rs`) uses a deadzone
  of `0.6` plus dominant-axis gating (`|x| > 1.5 * |y|`, where `y` is `scroll_y`) so diagonal pushes while
  scrolling with right-stick up/down do not trigger left/right actions. Triggering uses edge detection on
  direction changes (`stick_x_direction` resets to `0` when back inside the deadzone), and `Display` routes
  left to code `23` (`KEY_P`) and right to code `25` (`KEY_ENTER`). Both codes only act on their synthetic
  edge calls; no pad slot maps to code `25`.
- **While settings (`ES.CONFIG.*`) are open**: ZL, ZR, L3, R3, right-stick left/right, and Plus are all
  suppressed so shortcuts cannot fire behind settings; B closes settings via `ES.CONFIG.BTN.BACK.ON` as
  before.
- **Shortcut help overlay (`HELP.BG`, opened by `H`/`F12`)**: the script (`es.SHORTCUT` in `es_scenario.yst`)
  only exits on `KEY_H`, `KEY_F12`, or `KEY_BS` (not `MOUSE_R`). While `HELP.BG` is visible, pressing B emits
  `KEY_BS` on press and release instead of `MOUSE_R` (`b_as_backspace` tracks the press-time choice until
  release), so B closes the help overlay cleanly without also hiding the message window.

## Sticks, D-pad, and pointer movement

- **Left stick** (`self.pad.sticks[0]` inside `PadInput::update` in `pad.rs`): emits axis `(5, x)`
  (computed in `gamepad.rs` `axis_events`) and
  `(6, -y)` in `InputSnapshot.axes` (dispatched by `DisplayFlow::apply_snapshot` as kind `5` and kind `6` axis events;
  `DisplayFlow` is the platform-independent logic used by the Horizon `Display` shell).
  libnx reports positive stick Y upward; SDL's Switch backend negates stick Y for `LeftY`/`RightY`, and
  `pad.rs` applies the same negation so screen Y (downward positive) moves in the expected direction:
  pushing the left stick up makes `pointer_stick.1 < 0` and moves the cursor up. Values with
  `|raw_i16| < 8000` are deadzoned to `0.0`; otherwise normalized by `32768.0` (negative) or `32767.0`
  (non-negative), matching `axis_value` and legacy `yu_axis`.
  `apply_axis_event` stores kind `5`/`6` into `pointer_stick` (kind `7` into `scroll_y`). `move_pointer` runs
  `PointerMotion::step` each frame: reversing direction or releasing resets the acceleration timer
  (`self.held`), speed ramps from precise (`96 px/s` floor, `900 * curve^3` curve) to cruise (`POINTER_MAX_SPEED`
  = `1200 px/s` at full deflection, `900 * curve^3` blended by smoothstep ramp over ~0.45 s), and
  `advance_pointer_axis` accumulates subpixel remainders and clamps to `0..=width-1` / `0..=height-1`.
- **Right stick up/down** (`-self.pad.sticks[1].y`, kind `7` `scroll_y`): `wheel_direction` returns `-1` for
  `scroll_y < -0.35` (`wheel_button` → `MOUSE_U`, engine counter code `5`) and `1` for `scroll_y > 0.35`
  (`MOUSE_D`, counter code `6`), `0` inside the `WHEEL_DEADZONE` (`0.35`). `update_scroll` sets the button
  held on its first frame after direction change and releases it on the next frame (`scroll_release`), then
  repeats every `180 ms` while deflected. Thus `MOUSE_U`/`MOUSE_D` behave as wheel pulses. Pushing the right
  stick up gives negative `scroll_y` → `MOUSE_U` (scroll up).
- **D-pad**: sends `KEY_UP`/`KEY_DOWN`/`KEY_LEFT`/`KEY_RIGHT` via `button_names`, which map to VK codes
  `38`/`40`/`37`/`39` in `crates/yu-model/src/input/button_code_abi.rs`. Held state is tracked by the engine
  counters. Verified on local game data: `set_input` from these codes drives
  `input_counter(38/40/37/39)` positive while held.
- **Engine cursor warp**: after `poll_events` and `engine.tick_realtime()`, the main loop
  (`switch/src/app.rs`) calls `display.follow_engine_cursor(engine.cursor())`
  (`adopt_engine_cursor`): if the game/script warped its cursor, `Display` adopts the new position and clears
  subpixel carry so pointer motion continues smoothly from the warped point. Scripts that set cursor position
  and the game's own cursor hit-testing both use `engine.set_cursor` / `cursor()`.

## Touch

`TouchScreen::poll` (`switch/src/horizon/touch.rs`) calls `hidGetTouchScreenStates(&mut state, 1)` and
returns `Some((x, y))` from `touches[0]` when the returned sample count is nonzero and `state.count > 0`,
else `None`; `InputDevices::poll()` exposes it as `InputSnapshot.touch`. In `Display::poll_events`:

- Touch coordinates are mapped with `Viewport::screen_to_game` (`switch/src/viewport.rs`) against the
  current `NxWindow::size()` letterbox rectangle (e.g. `(x=160, y=0, width=960, height=720)` on a 1280×720
  screen for a 1024×768 game viewport) and the engine's current `engine.viewport()` size. Touches inside
  the letterbox black bars return `None` and are ignored (they never clamp to the edge or click); a finger
  starting in a black bar or dragging out into one releases `MOUSE_L` until lifted, preventing stuck clicks.
- On finger down inside the content (`touch_down == false` → `true`): emits `YuEvent::cursor(gx, gy)` (kind `2`,
  in game coordinates) and `YuEvent::button(13, true)` (`button_names(13)` = `["MOUSE_L"]`). Finger movement
  updates the cursor; finger up or dragging onto black bars emits `button(13, false)`.

## Pointer artwork and hand cursor

The pointer is drawn in `switch/src/presenter.rs` after the game frame in the present pass. Its
height scales with the swapchain height (`config.height * base_height / 720.0`, clamped to `20.0..=34.0` px).
Artwork comes from `localization/assets/pointers/pointer.png` (arrow, base height 26, hotspot `(4, 4)`) and
`hand.png` (hand, base height 30, hotspot `(9, 9)`), baked to RGBA by `switch/build.rs` (note
`yu_host::CURSOR_SRC_W`/`CURSOR_SRC_H` are legacy constants; `switch/build.rs` and `switch/src/gpu.rs` use
the actual PNG dimensions `ARROW_SRC_W`/`ARROW_SRC_H` = 46×48 and `HAND_SRC_W`/`HAND_SRC_H` = 64×64).
`pointer_hand` (`crates/yu-host/src/cursor.rs`, called from `switch/src/app.rs` in the frame loop) delegates
to `pointer_hand_for`, which selects the hand when the game cursor setting (`input_settings().cursor`)
is `11`, or when it is `0` and `pointer_is_hand` finds a visible layer with `.BTN.` in its ID under the
cursor (`rect_contains`); other settings show the arrow. Game hit testing uses `engine.cursor()`
(`input_settings` / `InputState`), independent of overlay artwork.

Cursor auto-hide follows `MOUSE MODE` (`InputSettings::mouse_mode`): `PointerVisibility::visible`
(`crates/yu-host/src/cursor.rs`, called in `switch/src/app.rs`) maintains cursor mode transitions and calls
`cursor_frame` (`crates/yu-host/src/pointer.rs`). In mode `1` (auto-hide, default `mouse_time_ms = 2500` ms)
`cursor_frame` wakes on keyboard activity (`keyboard: counter(0) > 0`, i.e. engine counter `0` for held
keyboard-source buttons) and hides a shown pointer once `wake_ms.saturating_add(time_ms) < now_ms` while
awake; mouse movement, move counter `7`, click counters `1`/`2`/`4`, or wheel counters `5`/`6` (gated by
the respective `*_reactive` settings; `key_flag` is `false` on Switch) return it to shown.

## Emergency screen

Minus presses `KEY_ESC` (`button_names(6)` → `["KEY_ESC"]`, engine VK code `27`). The script's camouflage
branch is entered when `(@1067 == 1 && _KEY_ESC == 1) || _WINDOW_EXEC_MIN == 1`
(`docs/reverse/15-port-contracts-and-emergency-screen.md`, [`§13.1`][emergency-ref])
and checks GSD setting `(1140, [115, 17])` (the ESC mode in game settings: `0` task-tray minimize,
`1`–`3` built-in dummy picture, above `3` a random dummy picture). Opening the screen pauses sound, exits
fullscreen, sets a decoy window caption, and draws the dummy picture over a black base; pressing Minus
again runs the script's restore path.

Because the Switch has no taskbar tray, `enable_emergency_escape`
(`crates/yu-host/src/emergency.rs`), called every frame in `switch/src/app.rs`, rewrites setting
`(1140, [115, 17])` (`VarRef(VarSpace::At, 0x0474)`, indices `[115, 17]`) from `0` to `1` so the script
takes the built-in dummy picture `1` branch instead of minimizing. Verified on local game data
(`minus_escape_toggles_the_emergency_screen` in `crates/yu-devtools/tests/normal_runtime_parity/emergency.rs`):
pressing `KEY_ESC` in story creates layers `:/W0/CAMOUFLAGE` and `:/W0/CAMOUFLAGE_BASE` and a second press
removes them.

## L fast-forward

L (slot `9`) → internal code `15` → `button_names(15)` = `["KEY_CTRL"]` → `Engine::set_input("KEY_CTRL", true)`.
In `crates/yu-model/src/input.rs` `code_of_button_name` strips `KEY_` and looks up `"CTRL"` in
`BUTTON_CODE_ABI`, which is VK code `17` (source `Keyboard`, enabled by default in `InputSettings::keyboard`).

`KEY_CTRL` drives fast-forward in two places that both work with held `KEY_CTRL`:

1. **Engine text reveal / click-wait skip**: `Engine` ticks the VM through `Vm::tick_at`
   (`crates/yu-engine/src/engine/tick.rs` `pump_vm`; `crates/yu-vm/src/vm/step.rs` `tick_at`), which calls
   `text_advance_buttons` (`crates/yu-vm/src/vm/access/text.rs`) whenever `scheduler.text_waiting()` is true
   and passes `RevealInput { click, skip }` into `TextState::advance_reveal`
   (`crates/yu-model/src/text/state.rs` `advance_reveal`, which calls `apply_advance(input.skip)` and
   `apply_advance(input.click || input.skip)`). Default `click_buttons` are
   `[1, 13, 0x3ff, 0x3ff]` (`MOUSE_L` = `1`) and default `skip_buttons` are `[17, 0x3ff, 0x3ff, 0x3ff]`
   (`KEY_CTRL` = `17`), also writable by script `TEXT[SKIPBUTTON...]`. `text_skip_requested`
   (`crates/yu-model/src/input/counter.rs`) tests `counter > 0` (excluding `0` and `0x3ff`), so holding L keeps
   advancing reveal/click waits every frame; releasing L makes the counter negative (`-1` and decreasing),
   which stops skip immediately.
2. **Game script `_KEY_CTRL` checks and CTRL-skip mode**: system variable `_KEY_CTRL` is bound in
   `crates/yu-model/src/input/binding.rs` (`_KEY_` prefix → `"KEY_CTRL"`) and reads
   `vm.input().counter("KEY_CTRL")` (`crates/yu-vm/src/sysvar.rs`), which is `counter_code(17)` and likewise
   `> 0` only while held. The game UI itself displays a `GAMEMAIN.TIP.CTRLSKIP` hint layer in story mode.

Verified on local game data (`l_hold_key_ctrl_advances_story_text` in
`crates/yu-devtools/tests/normal_runtime_parity/controls.rs`): in story, without input `es.ScenarioScript`
stays at the same script/PC over 120 frames; holding `KEY_CTRL` for 180 frames keeps `input_counter(17)` above
`0` and advances `es.ScenarioScript` past the text wait. Scripts can disable keyboard input (`INPUT KEY=0`),
which would also gate `KEY_CTRL` because its engine source is `Keyboard` (`source_of_code` in
`crates/yu-model/src/input/settings.rs`); in normal story scenes `keyboard` is enabled (`true`).

## Text input and engine dialogs

Script `DIALOG` commands enqueue `DialogRequest` entries on `Engine::pending_dialogs()`. The Switch host
drains them at the start of each main-loop iteration in `handle_engine_dialogs` (`switch/src/app.rs`)
through `decide_dialog_answer` (`switch/src/dialogs.rs`, tested with mock `KeyboardProvider`
implementations in `switch/tests/modules_coverage.rs` and `switch/tests/regression_fixes.rs`):

- Non-input requests (`input == false`) are answered immediately with the clamped `default_button` so
  scripts never block waiting for a desktop message box.
- Text-input requests (`input == true`) launch the libnx software keyboard via `swkbdShow` (pure Rust
  FFI in `switch/src/horizon/swkbd.rs` over the `SwkbdConfig` layout in
  `switch/src/horizon/swkbd_abi.rs`), pre-filled with `default_input`
  decoded through the script codec/tunnel, with `stringLenMax` bounded by `input_limit` (default 64, max
  500) and newline input disabled. The keyboard supports touch and controller navigation natively. On
  confirmation the entered UTF-8 text is re-encoded to the request's `request.codec` (falling back to
  `encode_lossy` for unmappable characters) and passed to `Engine::answer_dialog` with button `1`. On
  cancel (any non-`R_SUCCEEDED` result from `swkbdShow`, such as cancel code `0x5d59`) it answers with
  button `cancel_button` (the last button when more than one exists, otherwise the clamped
  `default_button`) and the original `default_input`
  bytes so `requires_text` dialog contracts are respected and the bound string variable keeps its prior
  value.
- `swkbd::run_keyboard` (`SwkbdApi` trait, injectable on hosts) encapsulates the create/configure/show/close
  sequence and is exercised with mock `SwkbdApi` implementations in `switch/tests/horizon_flow.rs`.
- `switch/src/horizon/swkbd_abi.rs` defines `SwkbdConfig` and its nested libnx `swkbd.h` structs with compile-time
  `size_of`/`align_of`/`offset_of` assertions; `swkbdConfigSetStringLenMax` and
  `swkbdConfigSetReturnButtonFlag` (`static inline` in C) are set through those Rust fields, while the
  non-inline libnx entry points (`swkbdCreate`, `swkbdConfigMakePresetDefault`, `swkbdConfigSetHeaderText`,
  `swkbdConfigSetGuideText`, `swkbdConfigSetInitialText`, `swkbdShow`, `swkbdClose`) are linked from
  `libnx.a` via `unsafe extern "C"`. No C source file is built; there is no SDL text-input path on Horizon.

[emergency-ref]: reverse/15-port-contracts-and-emergency-screen.md#131-emergency-camouflage-screen-verified-script-flow-and-port-mapping-c-p
