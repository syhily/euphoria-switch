# Controls

The port maps the game's mouse-driven interface onto the controller, touch screen, and an on-screen
pointer (`crates/yu-host/src/input.rs`, `crates/yu-host/src/sdl/display.rs`,
`crates/yu-host/src/sdl/events.rs`).

| Input | Action |
| --- | --- |
| Left stick | Move the pointer; releasing or reversing the stick resets its acceleration timer to low speed (`PointerMotion`, `POINTER_MAX_SPEED` 1200 px/s). |
| Right stick up/down | Scroll; drives `MOUSE_U` / `MOUSE_D` while deflected past the `0.35` wheel deadzone, repeating every 180 ms. |
| A | `MOUSE_L` (confirm / left-click at the pointer position). |
| B | Cancel: `MOUSE_R` outside settings; when a visible layer ID contains `ES.CONFIG.` (settings screen), B instead activates `ES.CONFIG.BTN.BACK.ON` once via `HostAction::CloseConfig` (`sdl/display.rs`). |
| X | Open the save menu through `HostAction::SaveMenu` (`es.IDBtnTask` label `ES.GAMEMAIN.BTN.SAVE.ON`). |
| Y | Open the load menu through `HostAction::LoadMenu` (`es.IDBtnTask` label `ES.GAMEMAIN.BTN.LOAD.ON`). |
| L (hold) | Fast-forward: sends `KEY_CTRL` (`button_names(15)`). |
| R | Quick-save through `HostAction::QuickSave` (`es.IDBtnTask` label `ES.GAMEMAIN.BTN.QSAVE.ON.LEnd`). |
| Plus | Open settings on the title screen (`es.IDSubTask` label `ES.TITLE.BTN.CONFIG.ON` when `scenario_start.txt` is running); open MENU in-game (`ES.GAMEMAIN.BTN.MENU.ON`). Ignored while settings are open. |
| Minus (Back) | Sends `KEY_ESC` (input code `6`), toggling the game's emergency screen during the story (see below). |
| D-pad | Directional input (`KEY_UP`/`KEY_DOWN`/`KEY_LEFT`/`KEY_RIGHT`, codes `7`–`10`; SDL `ControllerButton` indices `11`–`14` are JoyDual/left- or right-controller physical D-pad positions). |
| Touch | Moves the pointer to the touched point (mapped through the game viewport) and presses/releases code `13` (`MOUSE_L`) on finger down/up. |

`Display::new` registers `SWITCH_CONTROLLER_MAPPING` (`crates/yu-host/src/sdl/display.rs`) to override
devkitPro's Xbox-style controller mapping with printed Nintendo button labels. SDL then delivers logical
`ControllerButton` values (`A=0, B=1, X=2, Y=3, Back=4, Start=6, LeftShoulder=9, RightShoulder=10`,
`DPadUp..DPadRight=11..14`), which `pad_button_code` maps to internal input codes (`A=0→1` `MOUSE_L`,
`B=1→2` `MOUSE_R`, `X=2→16` SaveMenu, `Y=3→17` LoadMenu, `Back=4→6` `KEY_ESC`, `Start=6→18` Config,
`LeftShoulder=9→15` `KEY_CTRL`, `RightShoulder=10→19` QuickSave, and `DPadUp..DPadRight=11..14`→`7`–`10`
`KEY_UP`/`KEY_DOWN`/`KEY_LEFT`/`KEY_RIGHT`). Codes `13` (touch/mouse left click), `14` (touch/mouse right
click: `button_names(14)` = `["MOUSE_R", "KEY_ESC"]`) and `5` (`KEY_ESC` via `button_names(5)`) exist in
`button_names`, while unmapped SDL buttons (Guide `5`, stick clicks, triggers `4`/`5` physical indices,
etc.) return `0` from `pad_button_code` and are ignored. Host actions
(`SaveMenu`/`LoadMenu`/`Config`/`QuickSave`/`CloseConfig`) call task labels via `Engine::call_task_at_label`
instead of `set_input`; other buttons set the named inputs in `button_names`.

## Pointer

The pointer is drawn in `crates/yu-host/src/gpu/presenter.rs` as a quad after the game frame in the present
pass, scaled relative to 1280×720 with height clamped to `20..=34` px. Its artwork comes from
`crates/yu-host/assets/pointer.png` (arrow, base height 26, hotspot `(4,4)`) and `hand.png` (hand, base
height 30, hotspot `(9,9)`), baked to RGBA by `crates/yu-host/build.rs`. `pointer_hand_for` in
`crates/yu-host/src/cursor.rs` selects the hand when the game cursor setting is `11`, or when it is `0`
and `pointer_is_hand` detects a hoverable game region under the cursor; other settings show the arrow.
Hit testing uses the game cursor position, independent of the overlay artwork.

## Emergency screen

Minus presses `KEY_ESC`. The script's camouflage branch is entered when
`(@1067 == 1 && _KEY_ESC == 1) || _WINDOW_EXEC_MIN == 1` (`docs/reverse/15-port-contracts-and-emergency-screen.md`,
[`§13.1`](reverse/15-port-contracts-and-emergency-screen.md#131-emergency-camouflage-screen-verified-script-flow-and-port-mapping-c-p))
and checks GSD setting `(1140, [115, 17])` (the ESC mode in game settings: `0` task-tray minimize,
`1`–`3` built-in dummy picture, above `3` a random dummy picture). Opening the screen pauses sound, exits
fullscreen, sets a decoy window caption, and draws the dummy picture over a black base; pressing Minus
again runs the script's restore path.

Because the Switch has no taskbar tray, `enable_emergency_escape`
(`crates/yu-host/src/emergency.rs`), called every frame in `crates/yu-host/src/run.rs`, rewrites setting
`(1140, [115, 17])` (`VarRef(VarSpace::At, 0x0474)`, indices `[115, 17]`) from `0` to `1` so the script
takes the built-in dummy picture `1` branch instead of minimizing.

## Text input

The Switch host currently handles text-field input through its controller/pointer and script paths only:
`crates/yu-host` does not call libnx `swkbd` and SDL text-input events are not wired in `sdl/events.rs`.
