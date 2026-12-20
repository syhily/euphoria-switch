# Expression Evaluator, Tag Machine, and LET Boundaries (Volume 06)

Expression tag machine (`0x41d780`/`0x41dc64`), all 31 tag handlers, x87 control word `0x027F`, integer wrap, and
AOT numeric/nesting boundaries.

← Previous: [05 — Main Loop & Flow VM](05-main-loop-and-flow-vm.md)  
[Index](../RE-EUPHORIA.md) · Next: [07 — CG Layer Operations](07-cg-layer-operations.md) →

## Contents

- [§15.3 Expression evaluator and tag machine](#153-expression-evaluator-and-tag-machine-s-u-c-p)
- [§15.3.1 AOT numeric and nesting boundaries](#1531-aot-numeric-and-nesting-boundaries-s-u-c-p)
- [§15.7 x87 control word of the running engine](#157-x87-control-word-of-the-running-engine-s-u)

## Expression and numeric semantics (part of §15)

### 15.3 Expression evaluator and tag machine [S, U, C, P]

Tag machine `0x41d780` (SDK) / `0x41dc64` (game) walks `(tag u8, len u16 LE, payload)` records
(disassembly `0x41d780`–`0x41d859` on SDK, all addresses below verified exact instruction starts `[S]`):

- Prologue resets evaluation state (`0x41d785`–`0x41d7c2`):
  `word [0x7981c0] = 1` (`ecx = 1` stored at `0x41d78a`), then `ecx` is set to `0` and stored to
  `word [0x7989c2]` (value
  stack depth, `0x41d793`), `byte [0x7989c5]` (bracket nesting depth, `0x41d79a`), `byte [0x793173]`
  (`0x41d7a0`), dwords `[0x793178]` and `[0x79317c]` (`0x41d7a6`/`0x41d7ac`), `byte [0x793172]` and
  `byte [0x793171]` (`0x41d7b2`/`0x41d7b8`), and `word [0x7981c2]` (`0x41d7be` stores `cx = 0`).
- Loop (runs when `len_arg > 0`, `edx` is the byte length passed in `edx`, expression byte pointer in
  `eax` copied to `ebx` at `0x41d783`): sets shared cursor dword `[0x7989c8] = expr_ptr + offset`
  (`0x41d7d0`), reads `u16` record `len` from `[edi + ebx + 1]` (`0x41d7d5`), advances loop offset
  `edi += len + 3` (`0x41d7da`), and dispatches `call dword ptr [tag*4 + 0x798e60]` (`0x41d7e1` SDK;
  game `call [ecx*4 + 0x79ac00]` at `0x41dcc5`). Handlers return `al = 0` on success or `al != 0` on
  error; `movsx ecx, al; test ecx, ecx; jne 0x41d851` (`0x41d7e8`–`0x41d7ed`) branches to
  `mov eax, 0xffffffff` / `ret` at `0x41d851`–`0x41d859` (**tag machine returns `-1` immediately**, without
  running the string epilogue). Otherwise loops while `offset < len_arg` (`cmp edi, esi; jl` at
  `0x41d7ef`–`0x41d7f1`).
- String epilogue (runs on normal loop completion only when `byte [0x7989c4] >= 3`, checked at
  `0x41d7f3`–`0x41d7fa`): reads `slot = word [0x7981c2]` (`0x41d7fc`); if `slot != 0`, computes the byte
  length of the NUL-terminated string in temp slot pointer `[slot*4 + 0x7971c0]` by scanning bytes
  (`0x41d80d`–`0x41d818`), stores that length to `dword [0x7931bc]` (`0x41d820`), copies `len` bytes from
  the temp slot into caller buffer `dword [0x7931b8]` via `call [0x5b348c]` (`0x41d825`–`0x41d833`), and
  writes terminator `0` at `[dest + len]` (`0x41d83c`–`0x41d847`). Returns **`0`** via `xor eax, eax` at
  `0x41d84b`.

**Evaluator internal state and mode byte `[S]`** (SDK globals; verified in handler bodies):

- `byte [0x7989c4]` is the **evaluation mode byte** set by each evaluator entry point below. Literal and
  arithmetic handlers branch on `mode & 1` (integer mode) and on `byte [0x7989c5]` (array bracket nesting
  depth): whenever `(mode & 1) != 0` **or** `byte [0x7989c5] != 0`, numeric literals push onto the integer
  value stack; otherwise they push onto the float value stack.
- `word [0x7989c2]` is the **value stack depth** (`0..N`, incremented by push, decremented by binary op pop).
  Parallel per-slot arrays indexed by stack slot `s` are: 64-bit integer slot at `0x7931c0 + 8*s` (lo/hi
  dwords), `double` slot at `0x7951c0 + 8*s`, string temp-slot handle word at `word [0x7981c2 + 2*s]`
  (`0` for non-string values; tag `43` tests this word first at `0x41ed0e`–`0x41ed18` to choose string
  concatenation vs numeric addition), and secondary tag word at `word [0x7981c0 + 2*s]` (tested at
  `0x41ed1a` in `+` and in array index checks).

| Evaluator entry (role verified from machine code `[S]`) | SDK | Game |
| --- | --- | --- |
| Tag machine (`eax = expr_ptr`, `edx = byte_len`, returns `0` / `-1` in `eax`) | `0x41d780` | `0x41dc64` |
| Integer evaluator: sets mode byte `1`, calls tag machine, **ignores tag machine `eax` return code** and unconditionally returns `edx:eax = qword [0x7931c0]` (stack slot 0) at `0x41d8b1`–`0x41d8bf` (`[0x7931b8]` set to `0`). | `0x41d890` | `0x41dd74` |
| Float-to-int evaluator: sets mode byte `2`, calls tag machine (ignoring its `eax` return code), loads `double` from `qword [0x7951c0]`, sets FPCW `RC = 11` (`fnstcw` then `or eax, 0xc00` then `fldcw`), executes `fistp qword [esp+0x14]` and restores FPCW, returning int64 `edx:eax` (`0x41d8e1`–`0x41d90d`). This is the `eval_int2` used for float-typed integer keywords and for the `float_to_int_*` vectors (`FLT_TO_INT_EVAL` in `run_p3_eval_tags.py`). | `0x41d8c0` | `0x41dda4` |
| String evaluator (startup slots 16–18, installed at `0x7e0670`/`0x7e0674`/`0x7e0678` SDK): takes 3 stack args `(dst_buf, expr_ptr, byte_len)`; sets mode byte `3`, stores `dst_buf` to `[0x7931b8]` and `0` to `[0x7931bc]`, calls tag machine, returns `eax = dword [0x7931bc]` (string byte length from epilogue) at `0x41d76f`. Since mode `3` has bit 0 set (`3 & 1 = 1`), numeric expressions inside it evaluate in **integer** arithmetic (`(mode & 1) != 0` literal branch). | `0x41d744` | `0x41dc28` |
| String evaluator (startup slot 19, `[0x7e067c]` SDK / `[0x7e4630]` game): identical structure to `0x41d744` but sets mode byte **`4`** (`0x41d863`) and returns `eax = dword [0x7931bc]` (`0x41d887`). Mode `3` vs mode `4` difference is explained by bit 0 of `mode` (`test al, 1`): mode `3` has `mode & 1 == 1` (so numeric literals and arithmetic use the **integer** value stack like mode `1`), while mode `4` has `mode & 1 == 0` (so bare numeric literals push **doubles** onto the float stack like mode `2`); both modes `3` and `4` satisfy `mode >= 3` at tag-machine epilogue `0x41d7f3` so both produce a string result. Verified by Unicorn (`[U]`): `i8(123)` + tag `115` gives `"123"` under mode `3` vs `"123.000000"` under mode `4`; `f64(1.5)` + tag `115` gives `"1"` under mode `3` vs `"1.500000"` under mode `4`; `i8(2)` + `i8(3)` + `+` + tag `115` gives `"5"` under mode `3` vs `"5.000000"` under mode `4`. In `run_p3_eval_tags.py` the `tag_115_cast_to_string_int*` vectors explicitly use `STR3_EVAL` (`0x41d744`, mode `3`) and `tag_115_cast_to_string_float*` use `STR4_EVAL` (`0x41d85c`, mode `4`) — the decimal places in those two vectors come from the **evaluator mode chosen by the caller**, not from tag `115` inspecting an intrinsic literal tag alone. | `0x41d85c` | `0x41dd40` |
| Int-to-float evaluator (int64 from value stack → x87 `ST(0)`): sets mode byte `1`, calls tag machine, executes `fild qword ptr [0x7931c0]` and returns with value on x87 `ST(0)` (`0x41d935`–`0x41d93e`); `eax`/`edx` are not the return value. | `0x41d914` | `0x41ddf8` |
| Float evaluator (`double` on x87 `ST(0)`): sets mode byte `2`, calls tag machine, executes `fld qword ptr [0x7951c0]` and returns on x87 `ST(0)` (`0x41d961`–`0x41d96a`). Used by `run_p3_eval_tags.py` `ev_flt`, which reads `FLOAT_STACK` (`0x7951c0` SDK) after calling. | `0x41d940` | `0x41de24` |

Startup installs `0x41d744` at `0x7e0670`/`0x7e0674`/`0x7e0678` and `0x41d85c` at `0x7e067c` on SDK
(`0x458e03`–`0x458e1a`); on game `[0x7e4630] = 0x41dd40` is written at game `0x45ae3a` and game float
evaluator `0x41de24` sits in the startup eval table (`game_map.startup_eval_table()`). Game string
evaluator slots are `0x7e4624`/`0x7e4628`/`0x7e462c`/`0x7e4630` (slot table base `0x7e4620`).

`0x45af90` initializes the 256-entry `tag_table` at `0x798e60` (SDK) by filling all 256 slots with
default handler `0x41f7a8` (game `0x41fc8c`), then installing specific handlers:

- **`arg = 1`** (runtime expression mode — startup calls `push 1; call 0x45af90` at `0x458e30` SDK,
  and `0x4498b0` `push 1` for script execution mode): slot `72` (`0x798f80` = table `+0x120`) =
  `0x41db78` (variable value read), slot `86` (`0x798fb8`) = `0x41e1c4` (variable reference / index), slot `118`
  (`0x799038`) = `0x41e2a8` (lvalue reference handler).
- **`arg = 0`** (label-name pre-resolution during script load — `0x449800` `push 0` / `0x449802`
  `call 0x45af90`): those three slots all receive `0x41e350` (label/string reference mode).
- Unregistered tags all fall through to slot **`0` default handler `0x41f7a8` (SDK) / `0x41fc8c`
  (game)**. Handler `0x41f7a8` executes `push 1; push 0xdbbbe; call 0x45cb70; add esp, 8; mov eax, 0xffffffff; ret`
  (`0x41f7a8`–`0x41f7bc` SDK; game `0x41fc8c`–`0x41fca0` pushes the same
  `0xdbbbe` and calls game reporter `0x45ef50`): reports **`0xdbbbe` = `900030`** (`yse.ybn`
  `[内部エラー] 不正な識別子を検出しました。`) and makes the tag machine return `-1`.
  In `p3_eval_tags_vectors.json` (`run_p3_eval_tags.py` `ev_int` wrapper), `tag_0_unknown` (expression
  bytes `00 00 00`, one tag-`0` record of `len = 0`) records `errors: [900030]` and `"result": 0`.
  That `0` is the value stack slot 0 residual (`0x41d890` reads `qword [0x7931c0]` unconditionally
  without checking tag machine `eax` — see evaluator table above), **not** a `0` return from the tag
  machine. The same rule explains why all error vectors in `p3_eval_tags_vectors.json` show `result: 0`
  alongside non-empty `errors` arrays (the harness slot 0 happens to hold `0` on abort).

All **31 registered tag keys** (including `0`) in `reverse/scripts/eval_tags.json` (SDK) and
`eval_tags_game.json` (game) match the address list below with 0 mismatches (verified by reading both
JSON maps and comparing every key/address pair). `run_p3_eval_tags.py` executed **63 vectors**
(`p3_eval_tags_vectors.json` `vectors` dict has 63 keys, `handler_count = 31`, `tags_exercised` lists
the 31 tags `[0, 33, 37, 38, 41, 42, 43, 44, 45, 47, 60, 61, 62, 65, 66, 70, 72, 73, 76, 77, 79, 82, 83, 86, 87, 90, 94,
105, 115, 118, 124]`) and recorded **4/4 groups `identical`** in
`p3_eval_tags_vectors_game_diff.json` (`identical_cases: 4, compared_cases: 4, differing_leaves: 0`,
`[U]` both builds). Every `expression_hex` quoted below was decoded into `(tag u8, len u16 LE, payload)`
records directly from `p3_eval_tags_vectors.json` and matches the stated byte stream exactly.

**31 tag handlers (`tag: SDK / game` handler entry addresses `[S]`; observed vector results `[U]` read
from `p3_eval_tags_vectors.json`):**

| Tag (hex) | SDK / game handler | Verified meaning and exact vector record bytes → recorded result |
| ---: | --- | --- |
| `0` (`0x00`) | `0x41f7a8` / `0x41fc8c` | Default table entry for all unregistered tags (prefilled by `0x45af90` loop). Reports `900030` and makes tag machine return `-1`. Vector `tag_0_unknown` (`00 00 00` = tag 0, `len=0`) → `errors: [900030]`, harness slot 0 residual `result: 0`. |
| `33` (`0x21`) | `0x41ef98` / `0x41f47c` | Binary `!=`. `tag_33_ne` records `[i8(3), i8(4), tag 33 len 1]` (`42 01 00 03 42 01 00 04 21 01 00`) → `result: 1`. |
| `37` (`0x25`) | `0x41f500` / `0x41f9e4` | Binary remainder `%`. `tag_37_mod` = i8 `-7` (`f9`), i8 `2`, tag 37 → `result: -1`; `tag_37_mod_zero` = i8 `1`, i8 `0`, tag 37 → `result: 0` (division by zero returns `0`). |
| `38` (`0x26`) | `0x41f608` / `0x41faec` | Binary logical AND. `tag_38_logical_and` = i8 `1`, i8 `0`, tag 38 → `result: 0`. |
| `41` (`0x29`) | `0x41e360` / `0x41e844` | Array subscript close/apply (`]` close), 0-based row-major indexing with unsigned bounds check (`107010` out-of-bounds, `160010` string index). Exact stack layout, byte records, and error paths below. |
| `42` (`0x2a`) | `0x41f3d4` / `0x41f8b8` | Binary multiply `*`. `tag_42_mul` (`i8(3)` + `i8(4)` + tag 42) → `result: 12`. |
| `43` (`0x2b`) | `0x41ecf8` / `0x41f1dc` | Binary `+` (numeric add or string concatenate). Decrements stack depth and inspects slot's string handle `word [0x7981c2 + 2*idx]` and type word `word [0x7981c0 + 2*idx]` (`0x41ed0b`–`0x41ed2a`): non-zero string handle → string concatenation (`"AB"` + `"CD"` → `result_hex` `41424344` = `"ABCD"`); numeric → float `fadd` (`1.5 + 2.25 = 3.75` in `tag_43_add_float`) or integer add (`3 + 4 = 7` in `tag_43_add_int`). |
| `44` (`0x2c`) | `0x4905c0` (SDK) / `0x445bf0` (game) | Explicit no-op stub (`xor eax, eax; ret`, shared with command stubs `LABEL`/`DEBUGLIST`). Leaves value stack untouched: `tag_44_noop` = `i8(7)` (`42 01 00 07`) + `44 01 00 00` → `result: 7`. None of the 63 vectors emits tag `44` for array subscripts (multi-index vectors use consecutive `i8` pushes followed by one `tag 41`), so do not claim tag `44` is required between array dimensions. |
| `45` (`0x2d`) | `0x41f370` / `0x41f854` | Binary subtract `-`. `i8(3)` − `i8(4)` + tag 45 → `result: -1`. |
| `47` (`0x2f`) | `0x41f44c` / `0x41f930` | Binary divide `/` (signed truncation toward zero). `tag_47_div_negative` = `i8(-7)` (`f9`) / `i8(2)` → `result: -3`; `tag_47_div_zero` = `1 / 0` → `result: 0` (no `#DE` raised). |
| `60` (`0x3c`) | `0x41f1a4` / `0x41f688` | Binary `<`. `tag_60_lt` (`i8(2)`, `i8(3)`) → `1`. |
| `61` (`0x3d`) | `0x41ee28` / `0x41f30c` | Binary `==`. `tag_61_eq` (`i8(3)`, `i8(3)`) → `1`. |
| `62` (`0x3e`) | `0x41f108` / `0x41f5ec` | Binary `>`. `tag_62_gt` (`i8(2)`, `i8(3)`) → `0`. |
| `65` (`0x41`) | `0x41f578` / `0x41fa5c` | Binary bitwise AND `&`. `tag_65_bitand` (`i8(6)` payload `06`, `i8(3)` payload `03`) → `6 & 3 = 2`. |
| `66` (`0x42`) | `0x41e58c` / `0x41ea70` | i8 literal (`len = 1`). Sign-extends payload byte (`movsx eax, byte [cursor+3]`, `0x41e5ab`). Push target depends on `(mode & 1) != 0` or `bracket_depth != 0` (`0x41e58f`–`0x41e5a3`): integer → 64-bit slot in `0x7931c0` (`cdq` sign extension, `0x41e5b7`/`0x41e5be`); float mode with `bracket_depth == 0` → converts `i8` to `double` via `fild`/`fstp` into `0x7951c0` (`0x41e5d0`–`0x41e5dd`)! Also zeroes the slot's string-handle word (`word [0x7981c2 + 2*s] = 0`) and increments stack depth `word [0x7989c2]` (`0x41e5e4`–`0x41e5f5`). `tag_66_i8` (payload `fe` = `-2`) → `result: -2`. |
| `70` (`0x46`) | `0x41e750` / `0x41ec34` | f64 literal (`len = 8`). Same mode/bracket-depth branch (`0x41e753`–`0x41e767`): in integer mode or inside array brackets, executes `fld qword [payload]` with FPCW `RC=11` (`or` `0xC00`) and `fistp` into integer stack slot `0x7931c0` (`0x41e775`–`0x41e793`); in float mode pushes raw IEEE `double` dwords into `0x7951c0` (`0x41e798`–`0x41e7b2`); then increments stack depth (`0x41e7b9`–`0x41e7ca`). `tag_70_f64` (`0x4044000000000000` = `2.5`, run in float mode) → `result: 2.5`. |
| `72` (`0x48`) | `0x41db78` / `0x41e05c` | Direct variable value read (`tag 72` `len = 3` payload `(scope_byte, slot u16 LE)`). Advances shared cursor `[0x7989c8]` by 3 (`0x41db81`), stores mapped scope byte into `[0x793172]` (`0x60` → `1`, `0x23` → `2`, else `0` at `0x41db8c`–`0x41dbab`), loads `word` slot into `dword [0x793160]` (`0x41dbb1`), zeroes index-offset globals `[0x793168]`/`[0x79316c]`, checks `VARS[slot]` non-NULL for `slot >= 1000` (`0x41dbdc`–`0x41dbed` → on NULL jumps to `0x41dc3a` which pushes `0x1a5ea` = `108010` at `0x41dc3c` and returns `-1`), then loads variable value (for a 1-D/nd array read without subscript `tag 72` reads element `0` at offset `[0x793168]=0` — verified in Unicorn `[U]` reading declared array `[10,20,30]` via tag `72` alone → **`10`**, while reading scalar slot `1100` → `42`). Unlike tag `86`, tag `72` does **not** push an index placeholder frame or increment bracket depth `byte [0x7989c5]` — it completes one value push and returns `al = 0`. `var_missing` (payload `40 cf 07` = scope `0x40`, slot `1999`) → `errors: [108010]`, residual `result: 0`. |
| `73` (`0x49`) | `0x41e67c` / `0x41eb60` | i32 literal (`len = 4`). `tag_73_i32` (payload `c0 1d fe ff` = `-123456`) → `result: -123456`. |
| `76` (`0x4c`) | `0x41e6e4` / `0x41ebc8` | i64 literal (`len = 8`). `tag_76_i64` (payload `35 fb 04 8e e0 fe ff ff` = `-1234567890123`) → `result: -1234567890123`. |
| `77` (`0x4d`) | `0x41d96c` / `0x41de50` | Quoted string literal with escape processing (payload in vectors includes surrounding `"` `0x22` bytes: `len = 4` payload `22 41 42 22` → `result_hex` `4142` = `"AB"`). Escapes in `tag_77_string_escapes` (payload bytes `22 41 5c 6e 42 5c 74 43 5c 5c 44 5c 5c 45 22`): `\n` (`5c 6e`) → byte `0x0a` and `\t` (`5c 74`) → byte `0x09`, whereas `\\` (`5c 5c`) collapses to **one** backslash byte `0x5c` — output `result_hex` is `410a4209435c445c45` (hex bytes `41 0a 42 09 43 5c 44 5c 45`, i.e. `A`, LF, `B`, TAB, `C`, `\`, `D`, `\`, `E` — 9 bytes total, **not** `"C\D\E"` with two backslashes). |
| `79` (`0x4f`) | `0x41f5c0` / `0x41faa4` | Binary bitwise OR `\|`. `tag_79_bitor` (`i8(4)`, `i8(1)`) → `4 \| 1 = 5`. |
| `82` (`0x52`) | `0x41e7d8` / `0x41ecbc` | Unary minus (numeric). `tag_82_neg_int` (`i8(5)`) → `-5`; `tag_82_neg_float` (`f64(2.5)`) → `-2.5`; `unary_neg_int64_min` (`i64(INT64_MIN)`) → `INT64_MIN` (64-bit two's-complement wrap). |
| `83` (`0x53`) | `0x41f2d4` / `0x41f7b8` | Binary `<=`. `tag_83_le` (`i8(3)`, `i8(3)`) → `1`. |
| `86` (`0x56`) | `0x41e1c4` / `0x41e6a8` | Indexed variable reference opener (`var_ref` open, emitted before index expressions and closed by tag `41`). Advances cursor by 3 past `(scope, slot u16)` (`0x41e1ca`), maps scope byte into `[0x793172]`, stores `slot` into `[0x793160]`, checks `VARS[slot]` non-NULL when `slot >= 1000` (`0x41e21f`–`0x41e230` → else `0x41e293`/`0x41e295` reports `108010`), and **opens an index frame**: records current value-stack depth `word [0x7989c2]` into `byte [0x7989e0 + bracket_depth]` and `slot` into `dword [0x798a60 + 4*bracket_depth]` (`0x41e249`/`0x41e24f`), pushes a placeholder `0` i64 value with string handle `0` onto the value stack and increments stack depth, then **increments bracket depth `byte [0x7989c5]` by 1** (`0x41e28a`–`0x41e292`). Subsequent index tags evaluate while bracket depth > 0 (so numeric literals are forced to integer). Standalone `tag_86_var_ref_index` vector in `p3_eval_tags_vectors.json` actually contains three records (`tag 86` slot `1101` + `i8(1)` + `tag 41` = `56 03 00 40 4d 04` `42 01 00 01` `29 01 00 00`), indexing `[10,20,30]` at `1` → `20`. |
| `87` (`0x57`) | `0x41e604` / `0x41eae8` | i16 literal (`len = 2`). `tag_87_i16` (payload `2e fb` LE = `-1234`) → `result: -1234`. |
| `90` (`0x5a`) | `0x41f23c` / `0x41f720` | Binary `>=`. `tag_90_ge` (`i8(3)`, `i8(4)`) → `0`. |
| `94` (`0x5e`) | `0x41f760` / `0x41fc44` | Binary bitwise XOR `^`. `tag_94_xor` exact JSON `expression_hex` is `42 01 00 05 42 01 00 01 5e 01 00 00` — i.e. `i8(5)` and `i8(1)` followed by tag `94` → `5 ^ 1 = 4` (`result: 4`, matches JSON; independently re-executed in Unicorn with `(6, 3)` also giving `6 ^ 3 = 5` on both builds). |
| `105` (`0x69`) | `0x41e954` / `0x41ee38` | Cast value to int64. `tag_105_cast_to_int` = string literal `"456"` (`22 34 35 36 22`) + tag 105 → `result: 456`; `tag_105_cast_to_int_negative` = `"-12"` + tag 105 → `-12`. |
| `115` (`0x73`) | `0x41e834` / `0x41ed18` | Cast value to string. Verified `result_hex` from JSON: int `123` (`i8` payload `7b`) → hex `313233` (`"123"`); int `-12` (`i8` payload `f4` = `-12`) → hex `2d3132` (`"-12"`); float `1.5` (`0x3ff8000000000000`) → hex `312e353030303030` (`"1.500000"`); `π` (`6e 86 1b f0 f9 21 09 40`) → hex `332e313431353930` (`"3.141590"`). |
| `118` (`0x76`) | `0x41e2a8` / `0x41e78c` | Lvalue reference marker for variable slot (`len = 3` payload `(scope_byte, slot u16 LE)`). Advances cursor by 3, stores mapped scope into `[0x793172]` and `slot` into `[0x793160]` (`0x41e2d8`–`0x41e2dc`), checks `VARS[slot]` non-NULL for `slot >= 1000` (`0x41e2ee`–`0x41e2ff`, on NULL jumps to `0x41e338` reporting `108010`), then **sets `byte [0x793171] = 1`** (`0x41e301` — this is the lvalue flag consumed by decoder/`LET` lvalue arrays at `0x4203da`–`0x4203e1`), pushes integer `0` onto value stack slot `word [0x7989c2]` with string handle `0`, increments `word [0x7989c2]` and returns `0` (`0x41e308`–`0x41e337`). `tag_118_lvalue_ref` on slot `1100` (`payload 40 4c 04`) pushes placeholder `0` → `result: 0, errors: []` (`[U]`). |
| `124` (`0x7c`) | `0x41f6b4` / `0x41fb98` | Binary logical OR `\|\|`. `tag_124_logical_or` (`i8(0)` payload `00`, `i8(3)` payload `03`) → `0 \|\| 3` result `1`. |

**Tag `41` handler details (`0x41e360` SDK / `0x41e844` game) `[S, U]`:**

- Tag `41` (`]` close, array subscript apply)

  Array subscript close/apply (`]` close). Decrements bracket depth `byte [0x7989c5]`
  (`0x41e36b`–`0x41e36f`), retrieves variable slot `dword [0x798a60 + 4*depth]` and scope byte
  `[0x798c60 + depth]` saved by tag `86` (`0x41e401`–`0x41e416`), uses saved stack-base byte
  `[0x7989e0 + depth]` (`ecx` at `0x41e377`) to gather index values from the value stack into index
  array `[0x793178 + 8*i]` (count byte `[0x793173]` at `0x41e42e`), checks each
  `dims[d] − 1 < (unsigned)idx` (`0x41e451`–`0x41e460`: loads `dword [desc + d*4 + 4]` dimension size
  `dim`, `dec eax` → `dim − 1`, `cmp ecx, eax; ja` unsigned jump — catches negative indices as large
  unsigned values; only `d < ndims` dimensions are bounds-checked, line `cmp ebx, edi; jl` compares
  loop index against collected count byte), computes row-major linear index with running multiplier
  over declared `ndims = byte [desc + 1]` (`movsx ebx, byte [ebp + 1]` at `0x41e472`), writes byte
  offset `[0x793168]`/`[0x79316c]`, collapses stack depth back to `base` (`mov word ptr [0x7989c2], cx` at `0x41e516`),
  and reads/stores element via `0x41e015` (int context: `(mode & 1) != 0` or `esi`
  depth nonzero) or `0x41dc5d` (float context). Results `[U]`: `tag_41_array_read` (`56 03 00 40 4d 04` `42 01 00 01`
  `29 01 00 00` on slot `1101` `[10,20,30]`) → `20` (0-based index 1).
  `tag_41_array_two_dimensions` = tag `86` slot `1104` (`0x0450`, declared `dims (2,3)`, init flat
  `[1,2,3,4,5,6]`) + `i8(1)` + `i8(2)` + one `tag 41` → **`result: 6`** (row-major `i0 * 3 + i1` =
  `1*3 + 2 = 5` 0-based offset = element `6`; independently probed `idx(0,2) → 3`, `idx(1,0) → 4`,
  `idx(1,2) → 6`). Out-of-bounds: `tag_41_array_oob_high` (index `3` on 3-element array) and
  `tag_41_array_oob_negative` (index `-1` = `0xff`) both log **`errors: [107010]`** (`0x1a202` =
  `107010`) and leave residual `result: 0`. Using a string-typed value as an index triggers the
  `word [0x7981c2 + ...] != 0` check at `0x41e3d5`–`0x41e3df` → reports **`0x2710a` = `160010`** and
  returns `-1` (`0x41e3e1`–`0x41e3f9`, `[S]`).

Additional tag-machine facts `[S, U]`:

- **Division `/` (`0x41f44c` / `0x41f930`) and remainder `%` (`0x41f500` / `0x41f9e4`) return `0` on
  division by zero** (no `#DE` in the expression evaluator), otherwise signed 64-bit `__alldiv`/`__allrem`
  truncating toward zero (`−7 / 2` → `−3`, `−7 % 2` → `−1`).
- **Float-to-int truncation** happens in three verified places, all setting FPU control word with
  `0x0C00` (`or` `0xC00` → rounding control `RC = 11` = truncation toward zero) before `fistp`/`fistpll`:
  (1) inside `eval_int2` (`0x41d8c0`) epilogue after tag machine returns (`0x41d8e7`–`0x41d901` — used
  for float-typed integer keywords and for all `float_to_int_*` vectors via `FLT_TO_INT_EVAL`);
  (2) inside tag `70` (f64 literal) and tag `43`/numeric handlers when `(mode & 1) != 0` or bracket
  depth `byte [0x7989c5] != 0` (`0x41e778`–`0x41e793` in tag `70`); (3) cast tag `105` (`0x41e954`)
  on float/string input. Under x87 this yields the **integer-indefinite value `INT64_MIN`
  (`0x8000000000000000`)** for out-of-range doubles, `±Inf`, and `NaN` — not saturation (`[S, U]`).
- **Type dispatch and non-short-circuit logic `[U]`** (all verified by direct Unicorn probes on
  `0x41d780` tag handlers):
  - Binary arithmetic (`+` tag `43`, `*` tag `42`, etc.) inspects per-slot type/string words
    (`word [0x7981c2 + 2*s]`, `word [0x7981c0 + 2*s]` at `0x41ed0b`–`0x41ed2a`) and the mode byte:
    `i8` literals inside array brackets (bracket depth `byte [0x7989c5] > 0`) are forced to integer;
    outside brackets in `FLOAT_EVAL` (mode `2`) `i8(1) + f64(2.5)` gives `3.5` (the `i8` was converted
    to double on push), whereas in `INT_EVAL` (mode `1`) `f64(1.5) + i8(2)` gives integer `3` (the
    `1.5` literal was truncated to `1` on push). Mixing string and numeric operands in `+` reports
    error **`0x2710a` = `160010`** (`yse.ybn` `数値(変数)と文字列(変数)を演算しようとしました。`) and
    aborts the tag machine (`0x41edf6`/`0x41ee0f` push `0x2710a` and call `0x45cb70`, `0x41ee0c` returns
    `-1` — both verified instruction paths `[S]`).
  - Logical AND `&&` (tag `38`) and logical OR `||` (tag `124`) are **not short-circuit**: both operands
    are evaluated on the value stack before the operator tag runs. Probe with `i8(0)` + undeclared
    `var_missing(1999)` + `tag 38` still logged `errors: [108010]`; same for `i8(1)` with `tag 124`.
    Truth value is evaluated in the current stack numeric representation: `f64(0.5) && f64(0.25)` in
    `FLOAT_EVAL` returns `1.0`, whereas the identical tag stream through `INT_EVAL` returns integer
    `0` (because `0.5` and `0.25` both truncate to integer `0` on push).
- **Undeclared variable (`0x1a5ea` = decimal `108010`, `yse.ybn` `変数は有効ではありません。`):**
  pushed at **3 SDK sites** (`0x41dc3c` inside tag `72`, `0x41e295` inside tag `86`, `0x41e33a` inside
  tag `118`; game sites `0x41e120`, `0x41e779`, `0x41e81e`). At `0x41e21f`–`0x41e23b` (tag `86`),
  `0x41dbdc`–`0x41dbef` (tag `72`) and `0x41e2ee`–`0x41e301` (tag `118`): **`slot < 1000` (`0x3e8`,
  signed `jl`) skips the descriptor NULL check** (`[0x7e04cc]` VARS pointer table); for `slot >= 1000`
  it checks `VARS[slot]` (`[[0x7e04cc] + slot*4]`, game `[0x7e447c]` VARS pointer table) for NULL and on
  NULL reports `108010` via `0x45cb70` (game tag reporter) and returns `-1`. Also in tag `72`/`86`/`118`
  an extra branch reads byte `[0x793170]` (`0x41dbc6`/`0x41e209` — lvalue/subscript mode context flag
  set to `1` by consumers such as `LET` left-value context at `0x43eae7` and reset on exit): when
  `[0x793170] != 0` and bracket depth `byte [0x7989c5] == 0`, tag `72`/`86` diverts to a context branch
  (`0x41dc33` / `0x41e242`) rather than immediately reading the scalar. Scope byte mapping (verified
  `[S]` `sete` sequence in `0x41db8c`–`0x41dba8` and confirmed in Unicorn `[U]` reading `[0x793172]`):
  payload byte `0x60` → stored byte `1`; payload byte `0x23` (`'#'`) → stored byte `2` (the two conditions
  are summed: `0x60` gives `1 + 0 = 1`, `0x23` gives `0 + 2 = 2`); any other byte (including `0x40`) →
  stored byte `0`. For scalar slot `1100` under ordinary read mode (`byte [0x793170] == 0`), scope bytes
  `0x40`, `0x23`, and `0x60` all read the variable value `42` (`[U]`); the scope byte's runtime distinction
  is recorded in global `[0x793172]` (and copied to lvalue snapshot arrays by decoder/`LET`).
  Tag `118` explicitly sets lvalue flag byte `[0x793171] = 1` at `0x41e301` (game twin of `[0x793171]`
  is `0x794f11` — game value used by decoder `0x4203e0` SDK counterpart).
  Vector `var_missing` (expression bytes `48 03 00 40 cf 07` = single tag `72` (`0x48`), `len = 3`,
  payload `40 cf 07` where payload byte 0 is `0x40` scope and slot `u16` is `0x07cf = 1999 >= 1000` with
  NULL `VARS[1999]` descriptor) records `errors: [108010]` and residual `result: 0` (`[U]`).
- **4 KiB string temp slots** live at `0x7971c0[]` (SDK) / `0x798f60[]` (game), lazily `malloc`ed with
  size **4096** bytes per slot (`temp_slot_malloc_bytes: [4096, 4096]` in JSON). Concatenation handler
  tag `43` at `0x41ecf8` (`0x41f1dc` game) copies with unbounded `strlen`/`memcpy` and writes the
  terminator at the combined length — **allocation size, not a truncation limit**:
  - `string_concat_4095`: `result_length: 4095`, `next_slot_first_byte: 66` (sentinel `'B'` untouched),
    `overflowed_slot: false`, `errors: []`.
  - `string_concat_4096`: `result_length: 4096`, `next_slot_first_byte: 0`, `overflowed_slot: true`,
    `errors: []` — the terminating NUL lands one byte past the 4,096-byte allocation into the adjacent
    slot's first byte. Longer strings overwrite adjacent heap progressively.
- Port evaluator (`yu_model::expr` in `crates/yu-model/src/expr/`, used by `yu-vm` via `yu_model::expr`,
  `[P]`) replays all 63 vectors in `real_evaluator_tags_match_0474_vectors`
  (`crates/yu-model/tests/expr/p3_eval_tag.rs`): for `string_concat_4095`/`4096` it asserts the full
  concatenated byte length (4,095 or 4,096 bytes, `"the port keeps the full length"`) with no adjacent-slot
  overflow, rather than emulating heap corruption.

#### 15.3.1 AOT numeric and nesting boundaries [S, U, C, P]

Integer arithmetic results are low 64 bits (`i64` wrap); division/remainder truncate toward zero with
remainder sign of dividend. Values below are read directly from `p3_eval_tags_vectors.json` (`[U]`
both builds, 4/4 groups `identical` in `p3_eval_tags_vectors_game_diff.json`):

| Expression (vector key) | Engine int64 result `[U]` |
| --- | --- |
| `INT64_MAX + 1` (`int64_max_add_1`) / `INT64_MIN − 1` (`int64_min_sub_1`) | `−9223372036854775808` (`INT64_MIN`) / `9223372036854775807` (`INT64_MAX`) |
| `INT64_MAX * 2` (`int64_max_mul_2`) | `−2` |
| `INT64_MIN * −1` (`int64_min_mul_minus_1`) / `−INT64_MIN` (`unary_neg_int64_min`) | `−9223372036854775808` (`INT64_MIN`) |
| `INT64_MIN / −1` (`int64_min_div_minus_1`) | `−9223372036854775808` (`INT64_MIN`; CRT magnitude-division algorithm avoids `idiv` overflow `#DE`) |
| `INT64_MIN % −1` (`int64_min_mod_minus_1`) | `0` |
| `1 / 0` (`tag_47_div_zero`) / `1 % 0` (`tag_37_mod_zero`) | `0` / `0` |
| `−7 / 2` (`tag_47_div_negative`) / remainder probe (`tag_37_mod`) | `−3` / `−1` |

Float→int (`fistpll` after OR-ing control word with `0xC00`):

| Double input (vector key) | Engine int64 `[U]` |
| --- | --- |
| `1.9` (`float_to_int_1_9`) / `−1.9` (`float_to_int_neg_1_9`) | `1` / `−1` |
| `2^63` (`float_to_int_2_pow_63`) or below `INT64_MIN` (`float_to_int_below_min`) | `INT64_MIN` (`−9223372036854775808`) |
| `+Inf` (`float_to_int_pos_inf`), `−Inf` (`float_to_int_neg_inf`), `NaN` (`float_to_int_nan`) | `INT64_MIN` (`−9223372036854775808`) |

`INT64_MIN` is the **x87 integer-indefinite** result, not saturation. AArch64 `fcvtzs` differs on
NaN/Inf and `INT64_MIN / −1`, so AOT must implement this explicitly: port routes script-visible
float→int conversions through `trunc_f64_to_i64` (`crates/yu-model/src/value/coerce.rs`, re-exported as
`yu_model::value::trunc_f64_to_i64` in `crates/yu-model/src/value.rs`, pinned by
`trunc_f64_to_i64_follows_the_x87_integer_indefinite_rule` in `crates/yu-model/tests/value/trunc.rs` —
`[P]`; note `yu-gfx` `state/query.rs` also defines its own `pub fn trunc_f64_to_i64` for `EngineValue`).

**`LET` compound operators** (`[S, U]`): operator byte indexes `0x7e09f8[op]` for INT targets and
`0x7e0a1c[op]` for FLT targets on SDK; game tables `0x7e49b0` and `0x7e49d4`, initialized at `0x45ab74`
SDK / `0x45cb94` game. All 18 SDK and 18 game handler addresses below are exact instruction starts:

| Op | INT SDK (game) | FLT SDK (game) |
| --- | --- | --- |
| `=` | `0x41f7c0` (`0x41fca4`) | `0x41fad4` (`0x41ffb8`) |
| `+=` | `0x41f810` (`0x41fcf4`) | `0x41fb24` (`0x420008`) |
| `-=` | `0x41f860` (`0x41fd44`) | `0x41fb70` (`0x420054`) |
| `*=` | `0x41f8b0` (`0x41fd94`) | `0x41fbbc` (`0x4200a0`) |
| `/=` | `0x41f90c` (`0x41fdf0`) | `0x41fc08` (`0x4200ec`) |
| `%=` | `0x41f978` (`0x41fe5c`) | `0x41fc68` (`0x42014c`) |
| `&=` | `0x41f9e4` (`0x41fec8`) | `0x41fd24` (`0x420208`) |
| `\|=` | `0x41fa34` (`0x41ff18`) | `0x41fdc8` (`0x4202ac`) |
| `^=` | `0x41fa84` (`0x41ff68`) | `0x41fe6c` (`0x420350`) |

Semantics executed through real `LET` `0x43ed98` in `p0_flow_let_ops_vectors.json` (`[U]` SDK + game
parity per group in `p0_flow_let_ops_vectors_game_diff.json` — 3/4 groups `identical`, 1 leaf differing
in `let_ops` noted below):

- `/= 0` and `%= 0` jump straight to epilogue: **variable keeps its value** (distinct from expression
  `a / 0` returning `0`).
- INT target RHS is already-converted int64 (`@i -= 2.7` subtracts `2`; `10 /= 2.7` → `5`;
  `10 %= 2.7` → `0`).
- FLT target (`=`, `+=`, `-=`, `*=`, `/=`) evaluates RHS with float evaluator (`0x41d940` SDK /
  `0x41de24` game) and uses x87 under `0x027F` = IEEE binary64: `-7.9 -= 2.9` → `-10.8`,
  `0.1 += 0.2` → `0.30000000000000004`, `100.5 /= 7.0` → `14.357142857142858`; `/= 0.0` writes nothing.
- FLT `%=`, `&=`, `|=`, `^=` perform **int64** operation on both operands truncated toward zero
  (`fistp`) and store back as double: `100.5 %= 7.0` → `2.0`, `-7.9 %= 2.9` → `-1.0`,
  `100.5 &= 7.0` → `4.0`, `-2.5 &= 7.0` → `6.0`, `100.5 |= 0.0` → `100.0`,
  `10000000000.0 |= 7.0` → `10000000007.0`.
- FLT `%=` zero check is on the **double** value before truncation: `0.1 %= 0.2` passes the nonzero
  check, truncates both operands to `0 % 0`, and reaches `divl` in CRT remainder helper → unhandled
  integer divide exception (`#DE`). This is the single cross-build difference in
  `p0_flow_let_ops_vectors_game_diff.json`: `let_ops` leaf `float.%=.0.1 %= 0.2.fault` has SDK address
  **`0x4606c9`** vs game address **`0x462b29`** (both are exact instruction starts in their respective
  `.text` sections executing the faulting `divl`). Port keeps the variable's value instead (same as
  `%= 0`), pinned by `let_compound_ops_match_the_0474_operator_table` (`[P]`).

Corpus `LET` operator byte distribution `[C]` (direct count of byte `+3` (`op` field in the 12-byte
`LET` window record) across all **12,102** `LET` commands in the 588 YSTB scripts, opcode `39`):
`=` (op `0`) **10,762**; `+=` (1) **960**; `-=` (2) **116**; `*=` (3) **203**; `/=` (4) **24**; `%=`
(5) **10**; `&=` (6) **2**; `|=` (7) **25**; `^=` (8) **0**. Sum = `10762+960+116+203+24+10+2+25+0 = 12,102`. `LET` in
`ysc.ybn` has 0 named keywords (`nkw = 0`) and uses positional windows (`§4`).

**4 KiB string temp boundary `[U]`:** covered in §15.3 — 4,095 non-NUL bytes + NUL fit in the 4,096-byte
slot leaving the next slot's first byte (`66`) untouched; 4,096 non-NUL bytes write the terminating NUL
into the adjacent slot's first byte (`next_slot_first_byte: 0`, `overflowed_slot: true`). Port keeps an
explicit safe-output policy (`[P]`).

**Control-flow boundaries `[S, U]`** (matching §6.1 handler disassembly):

- `LOOP` limit `-1` is infinite (`LOOPEND` `limit == -1` special branch); `0` skips body (`LOOP` jumps
  straight to `exit_pc` and `LOOPEND` pops); `< -1` (e.g. `-2`, `-3`) runs body **1** time and pops at
  first `LOOPEND` (`counter` starts at `1`, signed `1 < -2` false → pop). Verified by
  `loop_minus2_one_iteration` and `loop_0_entry_exit` sequence vectors on both builds.
- `IFBREAK`/`IFCONTINUE`/`LOOPBREAK`/`LOOPCONTINUE` `LV` value `<= 0` (i.e. `LV = 0` after decoder)
  falls back to `n = 1`; `n = depth + 1` (`d = 0`) reports error `0x18bb4` (`101300`) and returns `-1`;
  `n > depth + 1` (`d < 0`) handlers test only `d != 0` and index arrays with negative `d` while
  byte-truncating depth (SDK handler entries `0x43e8c0`, `0x43e948`, `0x4404d8`, `0x440590`;
  paired game handler entries `0x43f59c`, `0x43f624`, `0x4411b4`, `0x44126c` from `game_map.handler`) — **out-of-bounds
  memory writes `[S]`**, not a clean unwind. Port diagnoses invalid levels safely (`[P]`).

### 15.7 x87 control word of the running engine [S, U]

Evidence `p0_fpcw_vectors.json` and `p0_fpcw_game.json` (`run_p0_fpcw.py`; static counts also
independently re-counted from exact instruction starts on both PEs `[S]`). Unicorn's reset FPU control
word is `0x0000` (24-bit precision, exceptions unmasked — `p0_fpcw_vectors.json` key
`unicorn_default_fpcw`); `common.new_uc()` installs **`0x027F`** before engine code runs
(`harness_fpcw`).

Static instruction counts `[S]` (from `p0_fpcw_vectors.json` per-build subobjects `sdk_yu_ris_exe` and
`game_euphoriaHD_exe`, verified against exact instruction starts):

| Item | SDK `yu-ris.exe` | Game `euphoriaHD.exe` |
| --- | --- | --- |
| `fldcw` sites | **462** (`fldcw_frame_slot` **456** + `fldcw_absolute` **6**) | **490** (`fldcw_frame_slot` **484** + `fldcw_absolute` **6**) |
| `fnstcw` sites | **238** | **252** |
| `fninit` (`state_resets`) | **0** | **0** |
| `fnsave` / `frstor` / `fnstenv` / `fldenv` | **2 / 2 / 2 / 2** (paired save/restore only) | **2 / 2 / 2 / 2** |
| `fnclex` | **2** | **2** |
| `_PC_24` (`0x20000`) precision loads (`pc24_sites`) | **`[]` (0)** — no `_PC_24` load anywhere | **`[]` (0)** — no `_PC_24` load anywhere |

- The **6 absolute `fldcw` sites on SDK** are `0x460770`, `0x460e0c`, `0x460ebc`, `0x461160`,
  `0x46126c`, `0x4614dc` — every one executes `fldcw word ptr [0x571b98]`, and the `u16` at `0x571b98`
  is **`0x027F`** (verified by disassembly and reading `.rdata` `[S]`). They sit in CRT `_CI*`
  transcendental helpers (`fsin`, `fcos`, `fptan`, etc.) forcing 53-bit precision before argument
  reduction and restoring afterwards. Frame-slot `fldcw` sites are compiler `fistp` save/truncate/
  restore pairs (`fldcw` from `[esp+...]` stack slot after `fnstcw`).
- CRT initialization (`crt_fp_initializer` in JSON `[S]`, dynamic Unicorn runs `[U]`): SDK leaf
  `0x45f390` (`__xi_a` first entry at `xi_a = 0x596e48`, `startup_call = 0x45ffde`, `pc53_helper = 0x463bae` which
  executes `push 0x30000; push 0x10000; call 0x469cbc`); game leaf `0x461770`
  (`xi_a = 0x597e48`, `startup_call = 0x4623be`, `pc53_helper = 0x465f7e` which executes
  `push 0x30000; push 0x10000; call 0x46c08c`). `WinMainCRTStartup` runs `__xi_a[0]` before `WinMain`,
  calling `_control87(_PC_53, _MCW_PC)` (`0x10000`/`0x30000`) and `fnclex`.
  - `dynamic.crt_fp_initializer_from_reset_word`: `fpcw: '0x23f'`, `fpcw_canonical: '0x27f'`,
    `fpsw: '0x100'`. From real x87 reset `0x037F` the result is `0x027F`; raw Unicorn leaf `_control87`
    reads `0x023F` because Unicorn's `fnstcw` omits reserved bit 6 (`0x40`) which `fpcw_canonical`
    normalizes (`| 0x40` → `0x027F`).
  - `dynamic.crt_fp_initializer_from_unicorn_word`: `fpcw: '0x200'`, `fpcw_canonical: '0x240'`,
    `fpsw: '0x100'` — starting from Unicorn reset `0x0000` (or `0x0200` canonical) precision becomes
    `_PC_53` while exception mask bits remain cleared (`0x0200` / canonical `0x0240`), i.e. exceptions
    stay unmasked if process started from `0x0000` (normal Windows thread starts from CRT reset word
    `0x037F` giving `0x027F` with all 6 exception bits masked; `fninit` is never called).

`_controlfp` (`0x469cbc` SDK / `0x46c08c` game) has **13 `E8` call sites in each binary** (all verified
in exact instruction-start sets via direct `E8 rel32` scan to the respective target `[S]`, listed
separately because the address sets differ between builds):

- **SDK (13):** `0x463bb8`, `0x4c51f2`, `0x4c5204`, `0x4c520f`, `0x4c52b1`, `0x50e34e`, `0x50e363`,
  `0x50e4eb`, `0x50e500`, `0x51096c`, `0x515594`, `0x5156bf`, `0x516aae`.
- **Game (13):** `0x465f88`, `0x4c75a2`, `0x4c75b4`, `0x4c75bf`, `0x4c7661`, `0x510703`, `0x510718`,
  `0x5108a0`, `0x5108b5`, `0x512d21`, `0x517949`, `0x517a74`, `0x518e63`.
- Argument patterns (from `p0_fpcw_vectors.json` `controlfp_entries` and disassembly `[S]`): the
  `_PC_53` setter uses `(new = 0x10000, mask = 0x30000)`; `_PC_64` entries pass `new = 0x0` (`_PC_64`
  macro value is `0` on x86 MSVC — JSON `new` field records `'0x0'`, `mask = 0x30000`); exception
  masking uses `(-1, 0x8001f)` (`0xffffffff` new with mask `_MCW_EM` low bits `0x8001f`); saved-word
  restore uses mask `0xb001f` (`[ebx+0x2a0]` region in static shader/image code); COM media object
  methods save/set `_PC_64` (`mask = 0x30000`) and restore `[eax/esi+0x114]`-style saved field with
  mask `0x30000`/`0xb001f`.

Dynamic `_controlfp` runs from starting control word `0x027F` (`dynamic.controlfp_from_0x027f` `[U]`):

- `(new = 0x0, mask = 0x30000)` (key `"0x0,0x30000"`, i.e. `_PC_64`) → **`0x37f` (`0x037F`)**.
- `(new = 0x10000, mask = 0x30000)` (`_PC_53`) → **`0x27f` (`0x027F`)**.
- `(new = -1, mask = 0x8001f)` → **`0x27f` (`0x027F`)**.
- `query_then_restore_0xb001f`: `queried: '0x9001f'`, final `fpcw: '0x27f'` (`0x027F`) — mask
  `query_then_restore_0xb001f`: `queried: '0x9001f'`, final `fpcw: '0x27f'` (`0x027F`) — restoring
  with mask `0xb001f` (`0xb001f & 0x30000 = 0x30000` precision mask, low `0x1f` exception masks)
  after querying a word under `_PC_53` leaves `fpcw` at `0x027F`.

Float evaluator `0x41d940` (SDK) / `0x41de24` (game) and rotation kernel `0x434a64` (SDK) / `0x434544`
(game) executed under three control words (`dynamic.expression_evaluator` and
`dynamic.rotation_kernel_4x4_45` in `p0_fpcw_vectors.json` and `p0_fpcw_game.json`; both groups are
`identical: true` in `p0_fpcw_game_diff.json` — note `p0_fpcw_game_diff.json` compares only these two
dynamic groups, **not** the differing static `fldcw`/`fnstcw` address counts). Exact values `[U]`:

| Control word | `0.1+0.2` | `123456789.0*1.0` | `1.0/3.0` | `-7.9-2.9` | `0.1*0.2` | Rotation 4×4 at 45° |
| --- | --- | --- | --- | --- | --- | --- |
| `0x0000` (`unicorn_reset_word_0x0000`) | `0.30000001192092896` | `123456792.0` | `0.3333333432674408` | `-10.800000190734863` | `0.019999999552965164` | `source_pixels_drawn: []`, `zero_pixels: 16`, `fixed_point_sin: 46340`, `corner_k0: 2` (draws nothing — precision loss collapses transform) |
| `0x027F` (`crt_word_0x027f`) | `0.30000000000000004` | `123456789.0` | `0.3333333333333333` | `-10.8` | `0.020000000000000004` | `source_pixels_drawn: [14]`, `zero_pixels: 15`, `fixed_point_sin: 46340`, `corner_k0: 1` |
| `0x037F` (`library_word_0x037f`) | `0.30000000000000004` (same as `0x027F`) | `123456789.0` | `0.3333333333333333` | `-10.8` | `0.020000000000000004` | same as `0x027F` (`[14]`, 15 zeros) |

Both builds' script arithmetic is IEEE binary64 (`f64`) under `0x027F`/`0x037F` — rotation kernel
`source_pixels_drawn: [14]` is source pixel index **14** of the 4×4 input block (`corner_k0` 1 at
`0x027F`/`0x037F` vs 2 and empty output under `0x0000`). Port runs script floats as Rust `f64` (`[P]`).

---

← Previous: [05 — Main Loop & Flow VM](05-main-loop-and-flow-vm.md)  
[Index](../RE-EUPHORIA.md) · Next: [07 — CG Layer Operations](07-cg-layer-operations.md) →
