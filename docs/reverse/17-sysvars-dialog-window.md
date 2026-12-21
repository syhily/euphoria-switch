# Sysvar Writes, Dialog, and Window Commands (Volume 17)

System-variable root writes (24 dedicated stores, 51 generic input-counter roots), `LET` dispatch and input-counter
event loop, `DIALOG`/`_`, and `WINDOW`/`WINDOWINFO`.

← Previous: [16 — Cross-Build & Errors](16-cross-build-and-error-semantics.md)  
[Index](../RE-EUPHORIA.md) · Next: [18 — Remaining Commands](18-remaining-commands-and-audit.md) →

## Contents

- [§15 Cross-build semantics, boundaries, and port contracts](#15-cross-build-semantics-boundaries-and-port-contracts-s-u-c-p)
- [§15.4 System-variable root writes (24 dedicated stores)](#154-system-variable-root-writes-24-dedicated-stores-s-u-c)
- [§15.4.1 Generic input-counter writes (51 roots)](#1541-generic-input-counter-writes-51-roots-s-u-c)
- [§15.4.2 Complete LET dispatch and read-back](#1542-complete-let-dispatch-and-read-back-u)
- [§15.4.3 Input-counter event loop](#1543-input-counter-event-loop-u)
- [§15.8 DIALOG and _ text-out](#158-dialog-and-_-text-out-s-u-c-p)
- [§15.9 WINDOW and WINDOWINFO](#159-window-and-windowinfo-s-u-c-p)

## 15. Cross-build semantics, boundaries, and port contracts [S, U, C, P]

Cross-checks of engine rules, game-build parity, and boundary behavior against both 0.474 binaries.
Grades follow §0.1: `[S]` static disassembly/data, `[U]` Unicorn execution (labeled SDK-only when no
game run backs it; both builds when game JSON or a game diff backs it), `[C]` corpus bytecode
observation, `[M]` manual intent, `[P]` port source or deliberate port contract.

Other subsections of `§15` live in their owning subsystem volumes:

- [`§15.1`–`§15.2`](07-cg-layer-operations.md): layer invariants and game-build handler parity
- [`§15.3`](06-expression-evaluator.md) and [`§15.7`](06-expression-evaluator.md): evaluator and x87 control word
- [`§15.5`–`§15.6`](18-remaining-commands-and-audit.md): boundaries and remaining-command audit
- [`§15.6.2`](19-scriptpos-serializer.md) (`19-scriptpos-serializer.md` and `20-scriptpos-format-and-bounds.md`)

### 15.4 System-variable root writes (24 dedicated stores) [S, U, C]

System variable `92` (`_SCREEN_COLOR` in 0.474 ABI): `LET` dispatch instruction `0x442307`
(`mov eax, dword ptr [0x7e0434]` on SDK, exact instruction start verified `[S]`) reads backing global
`0x7e0434` on SDK / `0x7e43e4` on game (game value paired via `game_map.displacement(0x442307, 0x7e0434)`).

Strict `(tag u8, len u16, data)` walk over **12,102** corpus `LET` assignments (`[C]`, 0 parse failures):
system-variable references use tag `0x56` (`86`, variable-reference helper) with data `(scope byte, slot u16)`.
Only the **first variable reference** in a `LET` packet is the assignment root (references inside
array subscripts are index reads). Result: **75 root writes across 17 distinct variable names** — **8
dedicated-store variable names** (24 sites below) and **9 generic input-counter variable names**
(51 sites in §15.4.1). The 75 `(script, pc, line, slot)` tuples match the 75 data rows of
`system_lets.tsv` (76 lines including 1 header line) with **zero set difference in either direction**
(independently re-parsed from the 588 YSTB scripts `[C]`). Integer RHS packets like `42 01 00 00` are
tag `0x42` (`66`, i8 literal) with `len = 1` and data byte `0` (value `0`), not an opcode. All 20
numeric dedicated stores assign `0` and all 4 string stores assign `""` (`[C]`).

Effect codes (LET dedicated stores — all clear backing state and **none** request a window/menu/input
action; verified by disassembly and `let_command_vectors.json` `[U]`):

- **T**: immediate C-string byte-by-byte copy loop from string-evaluator result buffer `[0x5bbbe0]`
  on SDK (`0x43f05e` / `0x43f0b0` load `mov edi, [0x5bbbe0]`) and `[0x5bcbe0]` on game (`0x43fd3a` /
  `0x43fd8c` load `mov edi, [0x5bcbe0]`) into the buffer pointed to by `text_ctx+0x38` (`_TEXT`,
  store block `0x43f0a8` SDK / `0x43fd84` game — loads `text_ctx` from `[0x7e0584]` SDK / `[0x7e4534]`
  game and dest `esi = [eax+0x38]`) or `text_ctx+0x3c` (`_TEXT_FLAG`, store block `0x43f056` SDK /
  `0x43fd32` game — dest `esi = [eax+0x3c]`) until NUL; on SDK both jump to `0x43f089` (`xor eax, eax`,
  return `0`; game equivalent `0x43fd65` `xor eax, eax`). Immediate read-back through string-evaluator
  switch indices `100` (`0x41deae` in string helper `0x41de04`, reads `[text_ctx+0x38]` via jump table
  `0x56d5f0` entry `100` at `0x56d780`) and `101` (`0x41de97`, table entry `101` at `0x56d784`, reads
  `[text_ctx+0x3c]`) yields `""` for the empty corpus writes. No text-layer clear, cursor
  (`text_ctx+0x68`) move, glyph invalidation, or frame flush occurs in `LET`.
- **W**: clear one window-event byte (`mov byte ptr [addr], 0` via zeroed `edx`) in store blocks
  (`0x43f411`/`0x43f42a`/`0x43f443`); read-back `0`. No WinAPI call or flush; later OS event can set it.
- **M**: clear 64-bit menu-code latch (`mov ecx, ...` zero and two dword stores at `0x43f48e`); read-back
  `0`. No menu command invoked; later menu event replaces it.
- **I**: clear one 32-bit last-input latch (`mov dword ptr [addr], edx` with `edx = 0` at `0x43f3df`/
  `0x43f3f8`); read-back `0`. Key-state arrays, mouse coordinates, and hardware button state are not
  cleared; later input event replaces it.

Attempting `LET` on a non-writable system variable hits the default rejection branch in `LET`:
SDK `0x43f070`–`0x43f088` (`push 1; push 0x18b1e; call 0x45cb70`) reports **`0x18b1e` = `101150`**
(`yse.ybn` `代入が許可されていないシステム変数です。`) and returns `-1`; a second push site for the
same code is `0x43f32e` (`[S]`).

`LET` is `0x43ed98` (SDK) / `0x43fa74` (game). All 24 dedicated store blocks (`[S, C]` — store block
SDK/game address pairs verified by `game_map.instruction()` and byte comparison of the store
instruction encodings, e.g. `8bd0 8815 9c067e00` vs `8bd0 8815 50467e00` at `0x43f42a`/`0x440106`):

| Script (`.yst`) | pc / line | Variable = value | Store block SDK / game | Effect |
| --- | --- | --- | --- | --- |
| es_scenario | 204 / 472 | `_WINDOW_EXEC_CLOSE = 0` | `0x43f42a` / `0x440106` | W |
| es_scenario | 217 / 536 | `_WINDOW_EXEC_MIN = 0` | `0x43f443` / `0x44011f` | W |
| es_scenario | 239 / 565 | `_MENUCODE = 0` | `0x43f48e` / `0x44016a` | M |
| es_scenario | 248 / 582 | `_MENUCODE = 0` | `0x43f48e` / `0x44016a` | M |
| es_scenario | 252 / 588 | `_MENUCODE = 0` | `0x43f48e` / `0x44016a` | M |
| es_scenario | 265 / 659 | `_MENUCODE = 0` | `0x43f48e` / `0x44016a` | M |
| es_scenario | 266 / 660 | `_WINDOW_EXEC_CAPTION = 0` | `0x43f411` / `0x4400ed` | W |
| es_scenario | 494 / 1387 | `_WINDOW_EXEC_CLOSE = 0` | `0x43f42a` / `0x440106` | W |
| es_screenchange | 96 / 201 | `_WINDOW_EXEC_CLOSE = 0` | `0x43f42a` / `0x440106` | W |
| es_select | 488 / 841 | `_KEYLAST = 0` | `0x43f3f8` / `0x4400d4` | I |
| es_select | 489 / 842 | `_MOUSELAST = 0` | `0x43f3df` / `0x4400bb` | I |
| es_select2 | 132 / 427 | `_KEYLAST = 0` | `0x43f3f8` / `0x4400d4` | I |
| es_select2 | 133 / 428 | `_MOUSELAST = 0` | `0x43f3df` / `0x4400bb` | I |
| es_txexec | 0 / 9 | `_KEYLAST = 0` | `0x43f3f8` / `0x4400d4` | I |
| es_txexec | 1 / 10 | `_MOUSELAST = 0` | `0x43f3df` / `0x4400bb` | I |
| es_txexec | 78 / 119 | `_KEYLAST = 0` | `0x43f3f8` / `0x4400d4` | I |
| es_txexec | 79 / 120 | `_MOUSELAST = 0` | `0x43f3df` / `0x4400bb` | I |
| es_text | 101 / 173 | `_TEXT = ""` | `0x43f0a8` / `0x43fd84` | T |
| es_text | 102 / 174 | `_TEXT_FLAG = ""` | `0x43f056` / `0x43fd32` | T |
| es_text | 174 / 313 | `_TEXT = ""` | `0x43f0a8` / `0x43fd84` | T |
| es_text | 175 / 314 | `_TEXT_FLAG = ""` | `0x43f056` / `0x43fd32` | T |
| es_text | 1089 / 1739 | `_KEYLAST = 0` | `0x43f3f8` / `0x4400d4` | I |
| es_text | 1094 / 1740 | `_MOUSELAST = 0` | `0x43f3df` / `0x4400bb` | I |
| es_text | 2211 / 3803 | `_WINDOW_EXEC_CLOSE = 0` | `0x43f42a` / `0x440106` | W |

Backing state and producers/consumers (`[S]` — store/read addresses verified as instruction starts
on the named build; OS event producer addresses in the last column are SDK unless a game address is
also given):

| Variable | Backing state and read-back (SDK / game) `[S]` | Event producer / later consumer (SDK addresses `[S]`) |
| --- | --- | --- |
| `_TEXT` | `text_ctx+0x38` is a `char*` pointing to the text byte buffer (text context global `[0x7e0584]` SDK / `[0x7e4534]` game); string-evaluator switch index `100` (`0x41deae` inside helper `0x41de04` on SDK, jump table `0x56d5f0[100]`) copies bytes from `[text_ctx+0x38]` | Text output adds char cursor `text_ctx+0x68` to base (`0x404afc`); `LET` does not move cursor |
| `_TEXT_FLAG` | `text_ctx+0x3c` parallel per-character style/flag pointer (string-evaluator switch index `101` at `0x41de97` inside helper `0x41de04` on SDK, jump table `0x56d5f0[101]`, copies bytes from `[text_ctx+0x3c]`) | Text output reads flag byte at character offset (including `'2'` full-pitch branches in `0x404afc`) |
| `_WINDOW_EXEC_MIN` | byte `0x7e0698` / `0x7e464c` (verified in store bytes above); read `0x4422d7` | OS handler writes at `0x4524a1`; script polls and clears |
| `_WINDOW_EXEC_CLOSE` | byte `0x7e069c` / `0x7e4650`; read `0x4422ca` | OS handler sets `1` at `0x45242b`; `LET 0` does not close the window |
| `_WINDOW_EXEC_CAPTION` | byte `0x7e06a0` / `0x7e4654`; read `0x4422bd` | OS handler writes at `0x451d4f`; `LET 0` does not change the window caption string |
| `_MENUCODE` | int64 `0x7e0168/0x7e016c` / `0x7e4108/0x7e410c` (two dword stores in `0x43f48e` vs `0x44016a`); read `0x442286` | `WM_COMMAND` path stores `wParam & 0xffff` at `0x45177f`; `LET 0` issues no menu command |
| `_KEYLAST` | int32 `0x7e0684` / `0x7e4638`; read `0x44219f` | Window message path writes key code at `0x451f04`; `LET 0` resets latch only |
| `_MOUSELAST` | int32 `0x7e0688` / `0x7e463c`; read `0x442194` | Button messages write `1`/`2`/`4` at `0x451d82`/`0x452045`/`0x45202f`; `LET 0` synthesizes no click |

#### 15.4.1 Generic input-counter writes (51 roots) [S, U, C]

Remaining 9 variable names and site counts `[C]` (`5 + 21 + 2 + 4 + 2 + 2 + 2 + 11 + 2 = 51`):
`_INP` (5), `_MOUSE_L` (21), `_MOUSE_R` (2), `_KEY_H` (4), `_KEY_F7` (2), `_KEY_F12` (2), `_KEY_BS`
(2), `_KEY_ENTER` (11), `_KEY_SPACE` (2). `LET` maps ordinary key/button IDs through table byte `[ebp + 0x6658c3]` on
SDK (`0x43f303` `movzx eax, byte ptr [ebp + 0x6658c3]`) and `[ebp + 0x667663]` on game (`0x43ffdf` `movzx eax, byte ptr
[ebp + 0x667663]`) and calls common store helper `0x43f4b4` (SDK) / `0x440190` (game) at `0x43f316` SDK / `0x43fff2`
game (all addresses verified in exact instruction-start sets `[S]`). `_INP` entry is `0x43f3a3` (SDK) / `0x44007f`
(game): `_INP` index guard at `0x43f3a3`–`0x43f3aa` (`sub edi, 0; jl skip` then `or edi, ebx; je skip` on index register
pair `edi:ebx`) skips `call 0x43f4b4` at `0x43f3b8` when the signed index is negative or zero (`je`/`jl` → `0x43f3ce`
read-back). Harness vector confirms index `0` leaves initial value `7` unchanged (`[U]`).

Backing storage `[S]`: signed 64-bit counters at `0x661740[index]` (SDK) / `0x6634e0[index]` (game)
and per-counter state byte at `0x661340[index]` (SDK) / `0x6630e0[index]` (game) — both game addresses
verified via `game_map.displacement` from `0x43f3a3`, `0x43f4b4`, and `0x43ed98`.

Helper rule in `0x43f4b4` (64-bit `sub`/`or` sign test on RHS before storing — `[S]`):

```text
state == 0:  negative RHS → store RHS;   non-negative RHS → store 0
state != 0:  positive RHS → store RHS;   zero or negative RHS → store 0
```

So positive assignments are **conditional writes**, not unconditional read-back values. Generic
evaluator reads return the counters (`0x44217a` for mapped buttons, `0x4421aa` for `_INP` on SDK —
SDK-only instruction addresses). Input processing updates counters at `0x4517c4`/`0x4517dc` (present
in both builds' instruction-start sets) and state/value at `0x4517f4`/`0x451814` (SDK instruction
addresses). `LET` does not synthesize a key/click, flush the queue, or modify hardware state.

All 51 sites `[C]` (`script pc/line = RHS` with evaluated constant RHS; the four `_INP` sites with value `11` store RHS
expression bytes `42 01 00 10 42 01 00 05 2d 01 00 00` — i8 literal tag `0x42` values `0x10 = 16` and `5` joined by tag
`0x2d` (`45`, subtraction) = `16 − 5 = 11` — verified from `system_lets.tsv` `rhs` field):

| Variable | Count | Sites and RHS |
| --- | ---: | --- |
| `_INP` | 5 | es_sprite 1017/1373, 1020/1374, 1023/1375, 1026/1376 = 11; es_button 2751/3931 = 2 |
| `_MOUSE_L` | 21 | es_sprite 1128/1477 = 2; es_log 235/527, 257/632 = 3; es_scenario 104/225, 507/1413 = 2; es_vomode 381/730, 413/797, 445/903, 467/1016 = 3; es_eris 61/129, 76/157, 91/185, 106/213, 127/255, 148/287, 171/323, 207/372 = 5; es_txexec 66/77 = 3; es_button 2787/4006, 2859/4108 = 2; es_button 2929/4273 = 0 |
| `_MOUSE_R` | 2 | es_scenario 508/1414, es_text 2224/3829 = 3 |
| `_KEY_H` | 4 | es_scenario 463/1338, 512/1418; es_text 2040/3596, 2228/3833 = 3 |
| `_KEY_F7` | 2 | es_text 2039/3595, 2227/3832 = 3 |
| `_KEY_F12` | 2 | es_scenario 462/1337, 511/1417 = 3 |
| `_KEY_BS` | 2 | es_scenario 513/1419, es_text 2229/3834 = 3 |
| `_KEY_ENTER` | 11 | es_scenario 261/644, 509/1415 = 3; es_eris 62/130, 77/158, 92/186, 107/214, 128/256, 149/288, 172/324, 208/373 = 5; es_text 2225/3830 = 3 |
| `_KEY_SPACE` | 2 | es_scenario 510/1416, es_text 2226/3831 = 3 |

AOT must keep these as input-counter writes with the helper's state-dependent rule — folding into
`KEYLAST`/`MOUSELAST`, clearing all inputs, or event injection changes behavior. Port implements these
as system-variable counter writes (`[P]`).

#### 15.4.2 Complete `LET` dispatch and read-back [U]

`run_let_vectors.py` produced `let_command_vectors.json` (**14 cases**) and
`let_command_vectors_game.json`; `let_command_vectors_game_diff.json` records **`identical_cases: 14, compared_cases:
14, differing_leaves: 0`** (14/14 identical on game). Twelve cases use real left
and right expression packets and evaluators; two `_INP` cases control only the left-value result
(slot `122` plus index) and then run the real `_INP` branch and store.

| Case `[U]` | Write path and immediate read-back |
| --- | --- |
| `_MENUCODE = 0x123` / `= 1.9` | `0x123` stored; `1.9` converted to `1` |
| `_WINDOW_EXEC_MIN/CLOSE/CAPTION = 0` | Each nonzero byte → `0` |
| `_KEYLAST / _MOUSELAST = 0` | Each nonzero latch → `0` |
| `_TEXT / _TEXT_FLAG = ""` | Empty length `0` read back; unrelated `text_ctx+0x68` value `7` stays `7` |
| `_MOUSE_L = 3` (state `2`) / `= 3` (state `0`) / `= 0` (state `2`) | Read-back `3` / `0` / `0` |
| `_INP[1] = 2` (state `2`) / `_INP[0] = 2` (initial `7`) | Stores counter `1` = `2` / index-0 guard leaves `7` |

#### 15.4.3 Input-counter event loop [U]

`input_loop_vectors.json` (`run_input_loop.py`) and `input_loop_vectors_game.json` are **byte-for-byte
equal as parsed JSON** (verified directly: `input_loop_vectors.json == input_loop_vectors_game.json`),
closing the `LET → event producer → script read` loop on both builds:

- `let_then_event_increment`: `_MOUSE_L` mapped to counter `5` with state `2`: `LET = 3` stores `3`
  (`after_let: 3`); producer `0x4517dc(5)` increments it to `4` (`after_producer: 4`, `counter: 4`,
  `state: 2`, `producer: '0x4517dc'`).
- `reset_then_decrement`: producer `0x4517f4(5)` sets counter `-1` and state `0` (`after_reset: [-1, -1, 0]`);
  `0x4517c4(5)` then decrements to `-2` (`after_decrement: [-2, -2, 0]`,
  `producers: ['0x4517f4', '0x4517c4']`).
- `generic_event_leaves_latches`: generic event on counter `5` leaves dedicated `KEYLAST`/`MOUSELAST`
  latches at their prior `0x7f = 127` values (`keylast: 127, mouselast: 127`) — paths never alias.
- `state0_negative_write`: `state: 0, rhs: -5, read_back: -5` (state `0` stores negative RHS).
- `state0_positive_write_zeroes`: `state: 0, rhs: 3, read_back: 0` (state `0` zeroes positive RHS).

### 15.8 `DIALOG` and `_` text-out [S, U, C, P]

`p0_dialog_underscore_vectors.json` and `p0_dialog_underscore_vectors_game.json` are **3/3 groups
`identical`** in `p0_dialog_underscore_vectors_game_diff.json` (`identical_cases: 3, compared_cases: 3,
differing_leaves: 0` — `[U]` both builds; script `run_p0_dialog_underscore.py`).
Handlers (`§3.1`): `DIALOG` `0x438b9c` (SDK) / `0x438ad0` (game) — slot **10** in both builds,
**21 corpus sites `[C]`**; `_` `0x44e138` (SDK) / `0x44f45c` (game) — slot **94 on SDK / 95 on game**
(`ysc.ybn` index 95 confirmed), **3,775 corpus sites `[C]`**.

- **`DIALOG` `[S, U]`:**
  - Win32 `MessageBoxA` type flags (`[S]`): `OK = 0`, `OKCANCEL = 1`, `YESNO = 4`, `YESNOCANCEL = 3`
    with precedence **`INPUT` > `YESNOCANCEL` > `YESNO` > `OKCANCEL` > `OK`**.
  - Return code mapped to **1-based** ordinals written into `LET` (`INT` or `FLT` target; `STR` target
    raises `0x18b14` = **`101140`**, `yse.ybn` `変数を初期化しないで使用しようとしました。`):
    `OK`/`OKCANCEL` write `IDOK(1)→1`, `IDCANCEL(2)→2`; `YESNO`/`YESNOCANCEL` write `IDYES(6)→1`,
    `IDNO(7)→2`, `IDCANCEL(2)→3`.
  - `DEFBUTTON` (`kw_index` `18`, `kind = 6` range `1..3` verified from `ysc.ybn`): handler maps
    `1→0`, `2→0x100`, `3→0x200`, other values → `0` (default branch `[S]`). Value `4` is rejected
    earlier by decoder `kind 6` with error **`0x18a88` (`101000`)** (`p0_arg_range_vectors.json`
    confirms `DEFBUTTON=4` fails in decoder — `[U]` both builds via `p0_arg_range_vectors_game_diff`
    2/2 `identical`). Port implementation in `crates/yu-vm/src/vm/handlers/system.rs` (`[P]`).
  - `ICON` (`kw_index` `19`, `kind = 7` range `0..4` verified from `ysc.ybn`): maps `1→0x40`,
    `2→0x20`, `3→0x30`, `4→0x10`, others → `0` (`[S]`). `ICON=4` passes decoder, `ICON=5` fails `kind 7`
    with `0x18a88` (`101000`) (vectors confirm both).
  - `INPUT` (`kw_index` `16`) opens modal template `"IDD_YSI"` via `DialogBoxParamA` (`DialogProc`
    `0x4392f8` SDK / `0x439370` game — both verified instruction starts): `DialogProc` disables
    `SC_CLOSE` and enforces `EM_SETLIMITTEXT` when `INPUTLIMIT > 0` (`INPUTLIMIT` `kw_index` `17`, `kind = 12`
    range `0..256` verified from `ysc.ybn`). On success writes `1` to `LET` and input bytes to
    `LETSTR` (`kw_index` `10`; non-`STR` raises `0x18b14` = `101140`); if `DialogBoxParamA` returns `-1`
    handler returns `-1` leaving both untouched. Under Unicorn `DialogBoxParamA` / `MessageBoxA` are
    import-call boundaries scripted by the harness.
- **`_` text-out `[S, U, P]`:**
  - Formats `INT` (`_i64toa` base 10), `FLT` (MSVC CRT `sprintf("%f")` after real `_cfltcvt_init`
    `0x45f3a7` — SDK address), and `STR` via string evaluator slot 18 (`[0x7e0678]` SDK /
    `[0x7e462c]` game).
  - Rejects `len > 0x400` with `0x18e8e` (**`102030`**, `yse.ybn` `表示文字数が多すぎるため表示することができません。`)
    and buffer overflow `byte_len + len >= 0x1ffe` with `0x18e70` (**`102000`**, `文字数が多すぎます。`).
  - Preserves CP932 double-byte characters (`flag = '2'`, full pitch) and folds every single-byte char
    `< 0x20` or `>= 0x7f` (including half-width katakana `0xA1..0xDF`) to space `0x20` (`flag = '1'`,
    half pitch). Fold instructions verified on SDK at **`0x44e244`** (`cmp eax, 0x20`), **`0x44e249`**
    (`cmp eax, 0x7f`), **`0x44e265`** (`mov byte ptr [edi+ecx], 0x20`) — all exact instruction starts
    `[S]`. Port `TextState::fold_text_out_bytes` (associated function on `yu_model::text::TextState`,
    defined in `crates/yu-model/src/text/state.rs:119`, re-exported in `crates/yu-model/src/text.rs`) and `op_text_out`
    (`crates/yu-vm/src/vm/handlers/text/info.rs`) match (`[P]`).

### 15.9 `WINDOW` and `WINDOWINFO` [S, U, C, P]

`p0_window_vectors.json` and `p0_window_vectors_game.json`: **5/5 groups `identical`** in
`p0_window_vectors_game_diff.json` (`identical_cases: 5, compared_cases: 5, differing_leaves: 0` —
`[U]` both builds; script `run_p0_window.py`).
Handlers (`§3.1` `[S]`): `WINDOW` `0x44e4f0` (SDK, slot **87**) / `0x44f814` (game, slot **88**),
**45 corpus sites `[C]`**; `WINDOWINFO` `0x450130` (SDK, slot **89**) / `0x4514a8` (game, slot **90**),
**40 corpus sites `[C]`**; `WINDOWEND` `0x4500b0` (SDK, slot **88**) / `0x451428` (game, slot **89**),
**0 corpus sites `[C]`** (absent from the 70 corpus-observed commands).

- **`NO` mapping and defaults `[S]`:** `NO` (`WINDOW` `kw_index` `0`, `kind = 28` 64-bit signed `0..3` — `< 0` fails with
  `0x18b64` (`101220`) and `>= 4` fails with `0x18b5a` (`101210`) per §4.1; `MINIMIZE` is `WINDOW` `kw_index` `14` with
  `kind` 3 (`0..1`) on SDK vs `kind` 4 (`0..2`) on game) maps through `u32` table `0x7e0494`
  (SDK) / `0x7e4444` (game — verified at `0x45016e` SDK `mov ecx, [edi*4 + 0x7e0494]` and game
  `0x4514e6` `mov ecx, [edi*4 + 0x7e4444]`, where `−1` = no bound window). Window init (`0x458458`
  SDK) sets `A = 256`, `CLOSEMODE = 1`, `MINMODE = 1`, `MAXMODE = 1` when `NO == 0` else `0` and copies title
  C-string into `win+0x1d` (`yscfg` title for window `0`).
- **`CAPTION` `[S, U]`:** CP932 C-string at `win+0x1d`. `WINDOW[CAPTION=""]` stores `" "` (space string
  at `0x7e67f4` SDK / `0x7ea7d4` game — verified `mov edi, 0x7e67f4` at SDK `0x44eb43` and game
  `mov edi, 0x7ea7d4` at `0x44fe67`). `WINDOWINFO[CAPTION=1 LET=$var]` writes title into `STR`
  variable and is a **silent no-op** if `LET` is non-`STR` (`0x4501ce` SDK). All **12**
  `WINDOWINFO[CAPTION]` corpus sites read title before confirmation `DIALOG`s (`[C]`).
- **`A` and `E` independent `[S, U]`:** `A` (`win+0x14`) and `E` (`win+0x18`) are independent:
  `WINDOW[A=0]` does not change `E`.
- **`CGID` `[S, U]`:** `WINDOW[CGID=name]` binds window to existing layer by name without requiring
  `CAPTION` (`window_cgid_layer_name` vector); combined `CAPTION`/`CLOSEMODE`/`NO`/`SX`/`SY`/`X`/`Y`
  updates behave identically on both builds for tested vectors.
- **Size, window-0 constraints, and `WINDOWINFO` defaults `[S, U]`:**
  - `SX` (`win+0x0c`) and `SY` (`win+0x10`) update individually; new secondary windows require
  - `SX` (`win+0x0c`) and `SY` (`win+0x10`) update individually; new secondary windows require
    `CAPTION` (else error `0x18bc8` = `101320`) and default omitted `SX`/`SY` to `128`.
  - `WSX`/`WSY` query/resize client rect (`GetClientRect` / aspect-preserving `MoveWindow`).
    `FLASH`/`FLASHTIME` call `FlashWindowEx` without persistent state.
  - Window `0` rejects `Z=3` and `CLOSEMODE=3` with `0x18bbe` (`yse.ybn` main-window `0～2` range
    message).
  - `WINDOWINFO` on missing window writes `0` (`INT`), `0.0` (`FLT`), or `""` (`STR`) without error
    (`0x450667` SDK).
  - `NO` post-check: `NO=3` passes decoder `kind = 28` (`0..3` signed 64-bit check, §4.1) and handler post-check reports
    `0x18bc8` when window `3` lacks required caption/setup (`p0_window_vectors.json`).
  - Exact decimal codes from `yse.ybn` (`[S]`): `0x18bc8` = **`101320`** (missing-window attribute
    message) and `0x18bbe` = **`101310`** (`%s[%s=%I64d]` main-window allowed range `0`–`2` message).
- Port `[P]`: `yu-gfx` (`crates/yu-gfx/src/state/window.rs` `apply_window`, `parse_window_args` in
  `crates/yu-gfx/src/state/window/args.rs`,
  `crates/yu-gfx/src/state/window/args.rs`, `crates/yu-gfx/src/state/dispatch/events.rs` routing
  `Domain::Window` → `dispatch_window`, `crates/yu-gfx/src/frame.rs`, and
  `crates/yu-gfx/src/state/query/windowinfo.rs`) and `yu-vm` (`WINDOW` routed as `Domain::Window` in
  `crates/yu-vm/src/vm/handlers/build_handler_table.rs` / `dispatch.rs`, `WINDOWINFO` dispatched via
  `HandlerKind::Windowinfo` → `op_info(st, cmd, "WINDOWINFO")` in
  `crates/yu-vm/src/vm/handlers/media_info/info.rs`) implement these rules, pinned by
  `window_and_windowinfo_match_0474_unicorn_vectors` (`crates/yu-gfx/tests/state/window.rs`).

---

← Previous: [16 — Cross-Build & Errors](16-cross-build-and-error-semantics.md)  
[Index](../RE-EUPHORIA.md) · Next: [18 — Remaining Commands](18-remaining-commands-and-audit.md) →
