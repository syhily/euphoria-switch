# Controls

On Horizon the port reads controller and touchscreen directly via libnx (`switch/src/horizon/`, wrapped by
`InputDevices` in `pad.rs`/`touch.rs`) with no SDL window, joystick, or audio subsystem; audio uses libnx
`audout` (`switch/src/audio/output.rs`, `queue.rs`). Presentation (`switch/src/scene.rs` `ScenePresenter`)
composites `WgpuRenderer::screen_target()` and the cursor overlay onto the GPU deko3d swapchain (`WindowPresenter`,
up to 3 backbuffers, FIFO) into the 4:3 letterbox rect and redraws only when scene or cursor parameters changed.
The main loop targets `app_flow::FRAME_INTERVAL` (16.67 ms, ~60 Hz) via `next_frame_delay`: idle ticks sleep the
remaining budget to reach a steady 60 Hz input/pointer cadence, while ticks already paced by VSync present block
sleep `0` so they are never double-throttled to 30 Hz. Pointer integration uses real measured `dt` (capped at
0.05 s) so cursor speed stays constant across slow or dropped scene frames.

Polling chain each frame:

1. `InputDevices::poll()` (`switch/src/horizon/pad.rs`, `touch.rs`, `focus/`) runs `appletMainLoop()` first
   (`false` → `InputSnapshot.quit = true` → loop exits). It samples pad buttons/sticks
   (`padConfigureInput(1, 0x1f)` for Pro/Handheld/Joy-Con styles; `padInitializeWithMask` for
   `HidNpadIdType_No1 | HidNpadIdType_Handheld`) and touch (`hidGetTouchScreenStates`, first touch point),
   returning `InputSnapshot { buttons, axes, touch, quit, suspended }`. A libnx `appletHook`
   (`focus/platform.rs`, `OnFocusState`/`OnResume`) drives `suspended` (see Focus loss below).
2. `Display::poll_events` (`switch/src/display.rs`) forwards `InputSnapshot` to `DisplayFlow::apply_snapshot`
   (`switch/src/display_flow.rs`, platform-independent, shared with host tests). `DisplayFlow` converts
   `(slot, pressed)` transitions to kind-`3` `YuEvent::pad_button`, axes to kind `5`/`6`/`7`/`8`, touch to
   kind `2` cursor + kind `1` button code `13` (`MOUSE_L`) events, dispatches them, then updates pointer
   position, wheel scroll, and right-stick X shortcuts. After ticking, `follow_engine_cursor(engine.cursor())`
   → `adopt_engine_cursor` (`yu_host::input`) adopts script cursor warps (only when `cursor != engine_cursor`,
   also setting `sent_cursor` and resetting subpixel carry).

## Controller buttons

`PHYSICAL_BUTTONS` (`switch/src/gamepad.rs`) maps 17 slots to libnx button bits (`slot 5` has mask `0`).
Only transitions (`held ^ previous`, nonzero mask) emit `(slot, pressed)`; holding a button never repeats.
Physical labels below are Nintendo Switch printed labels (`HidNpadButton_*`).

| Switch button | libnx bit | Slot | `pad_button_code` | Action |
| --- | --- | --- | --- | --- |
| A (right) | `1<<0` | `0` | `1` | Confirm / left-click at pointer (`MOUSE_L`) |
| B (bottom) | `1<<1` | `1` | `2` | Cancel / right-click (`MOUSE_R`); closes open menu overlay or help (`KEY_BS`) |
| X (top) | `1<<2` | `2` | `16` | Save menu (`ES.GAMEMAIN.BTN.SAVE`, no overlay open) |
| Y (left) | `1<<3` | `3` | `17` | Load menu (`ES.GAMEMAIN.BTN.LOAD`, no overlay open) |
| Minus (`-`) | `1<<11` | `4` | `6` | Emergency screen (`KEY_ESC`, see [Emergency screen](#emergency-screen)) |
| Plus (`+`) | `1<<10` | `6` | `18` | Title: settings (`ES.TITLE.BTN.CONFIG`); in-game: System Menu (`ES.GAMEMAIN.BTN.MENU`) |
| L (left shoulder) | `1<<6` | `9` | `15` | Fast-forward while held (`KEY_CTRL`, see [L fast-forward](#l-fast-forward)) |
| R (right shoulder) | `1<<7` | `10` | `19` | Quick-save (`ES.GAMEMAIN.BTN.QSAVE`); press again on quick-save dialog to confirm (`ES.QSAVE.BTN.YES`) |
| D-pad Up / Down / Left / Right | `1<<13` / `1<<15` / `1<<12` / `1<<14` | `11` / `12` / `13` / `14` | `7` / `8` / `9` / `10` | Directional input (`KEY_UP`/`KEY_DOWN`/`KEY_LEFT`/`KEY_RIGHT`, VK `38`/`40`/`37`/`39` in `button_code_abi.rs`) |
| ZL (left trigger) | `1<<8` | `15` | `20` | Quick-load prompt (`ES.GAMEMAIN.BTN.QLOAD`); press again while `QuickLoad` is open to confirm (`ES.QLOADCONF.BTN.YES`; B cancels via `MOUSE_R`) |
| ZR (right trigger) | `1<<9` | `16` | `24` | Skip-mode toggle (`KEY_N` pulse via `pulse_input` → `BTN.SKIP.ON`) |
| L3 (left stick click) | `1<<4` | `7` | `22` | Backlog toggle (`KEY_BS` pulse; L3 or B closes backlog) |
| R3 (right stick click) | `1<<5` | `8` | `21` | Auto-play toggle (`KEY_A` pulse → `BTN.AUTO` hotkey) |

Single Joy-Con SL/SR (`HidNpadButton_LeftSL`/`RightSL`/`LeftSR`/`RightSR`) and slot `5` (mask `0`) are unbound.

## Input mapping rules (`input.rs`, `display_flow.rs`)

`pad_button_code(slot)` maps slots to internal codes (`0` when unbound, ignored). `handle_button(code,
pressed, engine)` builds `UiFlags { base_screen, screen, config_visible, quick_load_dialog,
quick_save_dialog, prev_select_dialog, help_visible }` from `engine.ui_screen_state()` (`ScreenState`
maintained by `yu-vm`: `base` from `ES.TITLE.LOOP`/`ES.GAMEMAIN.LOOP`, `overlay` from modal `*.LOOP`, cleared
on `es.S.RETURN*`, 180-frame label timeout) plus `config_visible(engine)` and `screen_layer_contains` on the
last frame's visible screen layers (`ES.QLOADCONF.BTN.YES`, `ES.QSAVE.BTN.YES`, `ES.PREVSELCONF.BTN.YES`,
`HELP.BG`). It then applies `button_actions` (`switch/src/input.rs`):

- **Native button triggers** (`host_action` codes `16` Save, `17` Load, `18` Config, `19` QuickSave, `20`
  QuickLoad, and `CODE_PREV_SELECT` `23`): emit `ButtonAction::TriggerButton(label)` executed by
  `yu_host::button::trigger_game_button`, which queues trigger flags on the game's own button slot so its
  `SYSTEM` loop (`es.BT.GOSUB.EXEC`) runs `.ON` on its own GOSUB frame (not `call_task_at_label`).
  - Ignored on title for every host action except Config (`18`); ignored whenever `active_screen` is
    `Some(...)`, except confirming an already-open matching dialog (R → `ES.QSAVE.BTN.YES`, ZL →
    `ES.QLOADCONF.BTN.YES`, right-stick left code `23` → `ES.PREVSELCONF.BTN.YES`).
  - Config label is `ES.TITLE.BTN.CONFIG` on title, `ES.GAMEMAIN.BTN.MENU` in-game.
- **Open-action debounce (`ShortcutGate`)**: trigger labels not ending in `.BACK`/`.CLOSE`/`.NO` are
  "open actions". They pass only when `ShortcutGate::ready(code, now)` is true (`250 ms` debounce,
  `SHORTCUT_DEBOUNCE`), and `record` is called only after `trigger_game_button` succeeds. Thus Plus, X, Y,
  R, ZL, ZR, L3, R3, and right-stick left/right cannot stack over an open menu (ZR/L3/R3 pulses are also
  blocked whenever `active_screen.is_some()`).
- **B (`code == 2`)**: on press with `active_screen` set (and `!cancel_pending`): triggers the overlay's
  close button once (`FontSelect` → `ES.CONFIGSELFONT.FONT.CLOSE`, `Config` → `ES.CONFIG.BTN.BACK`, `Menu` →
  `ES.MENU.BTN.BACK`, `Save`/`Load` → `ES.SAVE.BTN.BACK`/`ES.LOAD.BTN.BACK`, `QuickSave`/`PrevSelect` →
  `ES.QSAVE.BTN.NO`/`ES.PREVSELCONF.BTN.NO`) or `MOUSE_R` press for `QuickLoad`. Otherwise `KEY_BS` when
  `help_visible` (`HELP.BG` script only exits on `KEY_H`/`KEY_F12`/`KEY_BS`, not `MOUSE_R`), else `MOUSE_R`.
  `b_as_backspace` latches the choice until release; release emits the matching key release and clears it.
  `cancel_pending` blocks repeat B presses until `screen` becomes `None`, then resets.

Other code paths:

- `button_names(code)`: `1|13 → MOUSE_L`, `2 → MOUSE_R`, `14 → [MOUSE_R, KEY_ESC]`, `3 → KEY_SPACE`,
  `4 → KEY_TAB`, `5|6 → KEY_ESC`, `7..=10 → KEY_UP/DOWN/LEFT/RIGHT`, `11 → MOUSE_U`, `12 → MOUSE_D`,
  `15 → KEY_CTRL`; otherwise empty. `multi_input` calls `engine.set_input(name, pressed)` on press and
  release (`InputState.held` plus counter timeline: `1` on press frame, `+1` per held frame, `-1` on release
  and decreasing — `InputCounter::step` in `crates/yu-model/src/input.rs`).
- `pulse_button_name(code)` (single-frame `engine.pulse_input`): `21` (`CODE_AUTO`) → `KEY_A`, `22`
  (`CODE_BACKLOG`) → `KEY_BS`, `24` (`CODE_SKIP`) → `KEY_N`, `25` (`CODE_ENTER`) → `KEY_ENTER`. Suppressed
  while `active_screen` is open (and never emitted on release). `CODE_PREV_SELECT` (`23`) also pulses
  `KEY_P` on press when no screen is open.

Script hotkeys driven by pulses (verified in `es_gamemain.yst` and `normal_runtime_parity` tests):

- `KEY_A` toggles auto mode (`@1121` `0`↔`1`); L, R, or B also stops auto mode via `ES.AUTO.LOOP`.
- `KEY_BS` opens/closes backlog (`LOG`); inside backlog, D-pad Up/Down and right-stick up/down scroll line
  by line. Right-stick down (`MOUSE_D`) in story advances text (`TIP.CLICK` binding).
- `KEY_N` runs `BTN.SKIP.ON` (stops auto mode and toggles `@1120` per settings; unread-only default stops at
  unread text).
- Right-stick horizontal (`sticks[1].x`, axis kind `8`): `right_stick_x_direction(scroll_y, stick_x)` returns
  `0` inside deadzone `0.6` or when `|x| <= 1.5 * |scroll_y|` (dominant-axis gate); otherwise `-1`/`1` on
  edges relative to `stick_x_direction`. Left edge dispatches code `23` (`KEY_P` → `PREVSEL` prompt; second
  left push confirms `ES.PREVSELCONF.BTN.YES`), right edge dispatches code `25` (`KEY_ENTER` press). Both
  are suppressed while `config_visible(engine)`; `25` has no physical pad slot.

## Sticks and pointer movement

- **Left stick** (`switch/src/pointer.rs` `StickPointer`, `axis_events`): `axis_events` emits `(5, x)` and
  `(6, -y)` (libnx stick Y positive up, negated to screen Y down) after only a tiny per-axis noise floor
  (`|raw| < 900` → `0.0`, else `raw / 32768.0` (negative) or `raw / 32767.0` (non-negative)), so diagonal stick
  angles are not distorted by a square deadzone. `StickPointer` applies a 2D radial deadzone with hysteresis
  (`ENTER_DEADZONE = 0.14`, `RELEASE_DEADZONE = 0.09`): a resting stick starts moving at radius `0.14` and keeps
  moving down to `0.09` before stopping cleanly, eliminating boundary chatter. Deflection magnitude maps
  directly to speed with no hold-time ramp: for `t = (magnitude - 0.09) / (0.95 - 0.09)` clamped to `[0, 1]` and
  `OUTER_SATURATION = 0.95`, `speed = 36 + (1350 - 36) * (0.25*t + 0.75*t²)` logical px/s (36 px/s just past
  release threshold, ~175 px/s around 30% deflection, 1350 px/s at full tilt). `dt` is capped at `0.05` s.
  `advance_pointer_axis` accumulates subpixel remainders for the integer engine cursor
  (`0..=width-1`/`0..=height-1`), while `DisplayFlow::cursor_overlay_position` and `overlay_viewport_subpixel`
  pass the exact fractional position to the GPU cursor overlay so slow motion draws without 1-pixel stair-stepping.
- **Right stick up/down** (kind `7` `scroll_y = -sticks[1].y`): `wheel_direction` returns `-1` for
  `scroll_y < -0.35` (`wheel_button` → `MOUSE_U`, counter code `5`), `1` for `scroll_y > 0.35` (`MOUSE_D`,
  counter code `6`), `0` inside `WHEEL_DEADZONE` (`0.35`). `update_scroll` presses on entry/direction change,
  releases on the next frame (`scroll_release`), and repeats every `180 ms` while deflected.

## Touch

`TouchScreen::poll` reads `touches[0]` from `hidGetTouchScreenStates(&mut state, 1)` when sample count and
`state.count` are nonzero. `DisplayFlow::push_touch_events` drives `TouchSession::step` (`switch/src/viewport.rs`)
using `Viewport::new(screen, game)` from `yu_host::viewport::fit_viewport` (the same letterbox rect drawn by
the presenter, e.g. `(x=160, y=0, w=960, h=720)` on 1280×720 for a 1024×768 game viewport) and
`engine.viewport()` live logical size (tracks `GfxState` viewport changes such as `SYSTEM[SX/SY]`
wide-screen switches between 1024×768 and 1280×768, matching the compositor/presenter frame size):

- Inside content: emits kind `2` `YuEvent::cursor(gx, gy)` and kind `1` `button(13, true)` (`MOUSE_L`) on
  finger down, cursor moves while dragging.
- Black bars: touches in the black bars return `None` and are never clamped. A touch starting in a black bar
  or dragging into one sets `blocked` and releases `MOUSE_L` (`button(13, false)`) until lifted (`touch =
  None` also releases if down).

## Pointer artwork and auto-hide

`ScenePresenter` draws the pointer after the scene quad with a linear sampler and premultiplied blending.
Height scales with output height (`pointer_height`, `base_height` 44.0 arrow / 48.0 hand, clamped
`20.0..=56.0` px). Artwork: `localization/assets/pointers/pointer.png` (hotspot `(4, 4)`, 46×48) and
`hand.png` (hotspot `(9, 9)`, 64×64), baked row-padded RGBA by `switch/build.rs` into `cursor_baked` constants.

`pointer_hand` (`crates/yu-host/src/cursor.rs`, called from `switch/src/app.rs`) selects hand when game
`input_settings().cursor` is `11`, or `0` and a visible `.BTN.` ID layer contains the cursor
(`pointer_is_hand`); otherwise arrow. Game hit testing uses `engine.cursor()` independently.

Auto-hide (`MOUSE MODE`, `PointerVisibility::visible` and `cursor_frame` in `yu-host`): mode `1` (default
`mouse_time_ms = 2500`) wakes on keyboard activity (`counter(0) > 0`) and hides once
`wake_ms.saturating_add(time_ms) < now_ms` while awake; mouse movement, move counter `7`, click counters
`1`/`2`/`4`, or wheel counters `5`/`6` (gated by `*_reactive`; `key_flag` false on Switch) show it again.

## Emergency screen

Minus presses `KEY_ESC` (`button_names(6)` → `["KEY_ESC"]`, VK `27`). The script's camouflage
branch runs when `(@1067 == 1 && _KEY_ESC == 1) || _WINDOW_EXEC_MIN == 1`
([§13.1](reverse/15-port-contracts-and-emergency-screen.md#131-emergency-camouflage-screen-verified-script-flow-and-port-mapping-c-p))
and reads GSD setting `(1140, [115, 17])` (`0` taskbar minimize, `1`–`3` built-in dummy picture, `>3` random dummy
picture), pausing sound, exiting fullscreen, setting a decoy caption, and drawing the dummy picture over black;
pressing Minus again restores.

ESC mode is linked to setting `(1140, [115, 17])` (`VarRef(VarSpace::At, 0x0474)`, indices `[115, 17]`, radio group
`ESCMODE`). `EmergencyEscape` (`crates/yu-host/src/emergency.rs`, `sync(&mut engine)` around `tick_realtime` in
`switch/src/app.rs`, `finish` on loop exit) leaves settings `1`–`3` untouched so the script draws `dummy1`/`dummy2`/`dummy3`
with its matching caption (`UHYOO!ニュース`, `UHYOO!動画`, `クロックアップOnline…`). Setting `0` (taskbar tray,
unsupported on Switch) is temporarily mapped to `1` only on a `KEY_ESC` press edge
(`engine.input_counter_after_next_tick("KEY_ESC") == Some(1)`), kept at `1` while `CAMOUFLAGE` exists, and restored to `0`
once `CAMOUFLAGE` exits or after a 30-tick trigger grace period.

The shipped `pac/*.ypf` archives contain none of the three `"緊急回避用ダミー画像/dummy{1,2,3}"` images (direct lookup
fails with `asset.missing`, leaving only the black `CAMOUFLAGE_BASE`). Port `CG FILE=` handling (`take_file` in
`crates/yu-gfx/src/state.rs`, `CAMOUFLAGE_ASSETS`) maps those three script paths to ASCII asset keys
`emergency/dummy1`–`emergency/dummy3`. The opaque 1024×768 PNGs live in `localization/assets/emergency/dummy{1,2,3}.png`
(Chinese news portal, Bilibili JETOUR video page, and Chinese spreadsheet app) and draw at `(0, 0)` at native 1024×768
(`affine_scale == (1, 1)`). Switch embeds them in `HOST_ASSETS` and inserts them into `project.overlay()` via
`install_host_assets` (`switch/src/lib.rs`, called in `create_switch_engine`); `localization/assets/` is also synced into
RomFS `game/resources/` and embedded by desktop hosts. Verified by
`script_camouflage_files_resolve_to_embedded_ascii_emergency_assets` (`crates/yu-gfx/tests/camouflage.rs`) and
`minus_follows_settings_esc_mode_and_restores_on_second_press` (`switch/tests/emergency_screen.rs`,
`#[ignore = "requires local game data"]`).

## L fast-forward

Hold L (slot `9` → code `15` → `button_names(15)` = `["KEY_CTRL"]` → `set_input("KEY_CTRL", true)`):
`code_of_button_name` maps `"KEY_CTRL"` → VK `17` (source `Keyboard`, enabled by default in
`InputSettings::keyboard`). It drives both:

1. Engine text reveal/click-wait skip: `pump_vm` → `Vm::tick_at` calls `text_advance_buttons` during
   `scheduler.text_waiting()`, passing `RevealInput { click, skip }` to `TextState::advance_reveal`.
   Default `skip_buttons` include `17` (`KEY_CTRL`); `text_skip_requested` tests `counter > 0` (excluding
   `0`/`0x3ff`), so holding advances every frame and releasing (`counter` negative) stops immediately.
2. Game native Ctrl-skip: `ES.GAMEMAIN.BTDEF` (script 106) registers the virtual offscreen button
   `TIP.CTRLSKIP` with `es.BT.KEY.S.SET "CTRL"` (`_strtocode("CTRL")` → script code `0x1ed`, mapped by
   `es.BT.KEYCHECK` to input code `17`). While held, its `.ON` label (`ES.GAMEMAIN.TIP.CTRLSKIP.ON`) sets
   `@0x0464 = 1` each frame and clears it after the loop pass; `es.TX.Main.104` consumes `@0x0464` by setting
   the force-output flag `@0x0462 = 1`, and `es.WA.SET` / text wait loops treat `@0x0464 > 0` like skip mode.
   This path also drives the `GAMEMAIN.TIP.CTRLSKIP` UI state and is why L fast-forward stops at choices.

Because the script fast-forward loops yield on frame-counted `WAIT` and poll once per scheduler pass,
their wall-clock speed depends on VM logic ticks per second, not rendered frames per second. The game sets
`FPS SET=60 SKIP=1` at startup (`Vm::fps_skip()` persistent flag, separate from the one-shot `skip` render
flag consumed by `take_skip()`). While `fps_skip` is enabled, `Engine::tick_realtime_at` accumulates elapsed
wall time and runs the owed 60 Hz logic steps (`1..=8` per outer call) before doing the final render: intermediate
logic-only steps call `tick_logic_step` without GPU rendering or presentation, so slow Switch frames skip
presents (dirty stays false, `WindowPresenter` returns early) and Switch's per-iteration sleep keeps each
outer iteration at ~16.67 ms instead of letting `WAIT` counters stretch with render time. Fixed `Engine::tick()`
and non-`FPS[SKIP]` callers keep one logic step per call.

Scripts can disable keyboard input (`INPUT KEY=0`), which also gates `KEY_CTRL`.

## Text input and engine dialogs

`DIALOG` commands enqueue `DialogRequest` on `Engine::pending_dialogs()`, drained at the start of each
Switch main-loop iteration (`switch/src/app.rs` → `handle_engine_dialogs_with`: answers up to 16 non-input
dialogs per iteration and stops right after the first input dialog or on `answer_dialog` error)
via `decide_dialog_answer` (`switch/src/dialogs.rs` over `KeyboardProvider`; tested in
`switch/tests/modules_coverage.rs` and `regression_fixes.rs`; exact contract in
[RUST-API.md](RUST-API.md) under `euphoria-switch` → `dialogs`):

- Non-input requests (`input == false`) answer `(non_input_answer(buttons_count, default_button), None)`
  without opening the keyboard.
- Input requests decode `default_input`/`caption`/`text` with `yu_host::dialog::decode_dialog_text(tunnel, ...)`
  and launch libnx swkbd via `KeyboardProvider::prompt_text` (`SwitchKeyboard` → `show_text_keyboard` →
  `swkbdShow` in `switch/src/horizon/swkbd.rs` over `swkbd_abi.rs` `SwkbdConfig`, layout-checked with
  `size_of`/`align_of`/`offset_of` const asserts; `string_len_max` and `return_button_flag` written as Rust
  fields, non-inline functions linked from `libnx.a` via `unsafe extern "C"`), pre-filled with decoded
  `default_input`, `max_chars = swkbd_max_chars(input_limit)` (`0` → 64, else `min(input_limit, 500)`).
  Confirm truncates to `input_limit` chars (`truncate_to_char_limit`), encodes via `yu_format::codec::encode`
  (fallback `encode_lossy`), and answers button `1`. Cancel (non-`R_SUCCEEDED` `swkbdShow`, e.g. `0x5d59`)
  answers `cancel_button` (`buttons_count` when `>= 2`, else `default_button.clamp(1, count)`) and original
  `default_input` bytes so `requires_text` dialogs keep their prior value. `swkbd::run_keyboard`
  (`SwkbdApi` trait) wraps create/configure/show/close (mocked in `switch/tests/horizon_flow.rs`).
