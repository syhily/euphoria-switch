# Argument Decoder and Keyword Range Kinds (Volume 04)

Argument decoding (`0x41ff2c`/`0x41ff31` and game twins), A-type vs B-type error paths, `kind` range tables, and
float-to-int truncation rules.

← Previous: [03 — Command Schema & Tables](03-command-schema.md)  
[Index](../RE-EUPHORIA.md) · Next: [05 — Main Loop & Flow VM](05-main-loop-and-flow-vm.md) →

## Contents

- [§4 Argument decoding](#4-argument-decoding-s-u-c)
- [§4.1 Keyword range kinds and float-to-int conversion](#41-keyword-range-kinds-and-float-to-int-conversion-s-u-c)

## 4. Argument decoding [S, U, C]

Wrapper `0x41ff2c` (SDK, `movzx eax, byte [esp+4]`) falls through into the decoder body at `0x41ff31`;
game wrapper `0x420410` falls through to `0x420415`. `eax` = command slot `cmd`; handlers also set `eax`
to their own command slot and call `0x41ff31` / `0x420415` directly (`CG` at `0x42041c` / `0x420900` calls
with `eax=1`, `CGACT` at `0x426fd4` / `0x426a20` with `eax=2`).

Each argument window is **12 bytes**: `kw u8 @+0`, `pad u8 @+1`, `type u8 @+2`, `op u8 @+3`, `len u32 @+4`,
`off u32 @+8` (`ctx->args` at `ctx+0x801c` holds `u32*` per instruction, `ctx->argc` at `ctx+0x8018` is
`u8*` per instruction, `ctx->expr_pool` at `ctx+0x8020`; decoder reads them at `0x41ff47`–`0x41ff65` SDK
/ `0x42042b`–`0x420449` game).

Per-slot arrays written for `i = 1 .. argc` (1-based slot `i`, `p` advanced by `12` per window at
`0x41ffdb` / `0x4204bf`):

| Array | SDK | Game | Written at (SDK / game) |
| --- | --- | --- | --- |
| `kw_table[kw] = i` (`u8[100]`, zeroed at entry) | `0x660ca0` | `0x662a40` | `memset` `0x41ff39` / `0x42041d`; store `0x41ffde` / `0x4204c2` |
| keyword index array (`u32[i] = kw`) | `0x65fa60` | `0x661800` | `0x41ffa0` / `0x420484` |
| `type` array (`u32[i] = byte[p+2]`) | `0x65fc00` | `0x6619a0` | `0x41ffb5` / `0x420499` |
| `op` array (`u32[i] = byte[p+3]`) | `0x6600e0` | `0x661e80` | `0x41ffc0` / `0x4204a4` |
| `len` array (`u32[i] = dword[p+4]`) | `0x65fda0` | `0x661b40` | `0x41ffca` / `0x4204ab` |
| `off` array (`u32[i] = dword[p+8]`) | `0x65ff40` | `0x661ce0` | `0x41ffd4` / `0x4204b5` |
| `arg_int` (`i64[i]` at `+8*i`, lo/hi dwords) | `0x660280` | `0x662020` | `0x4203b4` (flag 0) / `0x420898` (game) |
| `arg_str` (`char*[i]` at `+4*i`, 4 KiB buffer per slot) | `0x660b00` | `0x6628a0` | lazy `malloc(0x1000)` `0x420361` / `0x420845` |
| string-eval `expr_ptr` array (`u32[i]`) | `0x660960` | `0x662700` | `0x42001a` (flag 2 uses `0x660960`) |
| lvalue snapshot arrays (3 slots per `i`) | `0x6605a0`, `0x660740`, `0x6608e0` (byte) | `0x662340`, `0x6624e0`, `0x662680` (byte) | copied from `[0x793160]`/`[0x793168]`/`byte [0x793171]` (game `0x794f00`/`0x794f08`/`0x794f11`) |
| `argc_global` byte | `0x7e04dc` | `0x7e448c` | `0x41ff65` / `0x420449` |

Two distinct schema fields govern each keyword — never conflate them:

- **`flag`** (table `[0x7e04e8]` / `[0x7e4498]`, selected per `cmd` and indexed by `kw` at `0x41ffe4`–`0x41fffb`
  / `0x4204c8`–`0x4204db`) selects **value evaluation and storage**:
  - `flag == 0` (`0x420393` SDK / `0x420877` game): numeric evaluator `eval_int[type]` called at
    `call [0x7e0630 + 4*type]` SDK (`[0x7e45e4 + 4*type]` game) with `(expr_pool + off, len)`; 64-bit result
    `edx:eax` stored into `arg_int[i]`, and the three lvalue globals copied into the lvalue arrays.
  - `flag == 1` (`0x420041` SDK / `0x420525` game): string evaluator `call [0x7e066c + 4*type]` SDK
    (`[0x7e4620 + 4*type]` game) called with `(dst_buf, expr_pool + off, len)` where `dst_buf` is
    `arg_str[i]` (`malloc(0x1000)` on first use); the three lvalue globals are copied into the lvalue arrays.
  - `flag == 2` (`0x42000d` SDK / `0x4204f1` game): stores `expr_pool + off` into `expr_ptr[i]`
    (`0x660960` / `0x662700`) and leaves `arg_int[i]` at its existing value (loaded into `esi:edi` for
    range checking).
  - Any other `flag` (`3, 4, 5, 6, 8` appear in compiler metadata; `ysc.ybn` uses `0, 1, 2` — verified
    in `ysc.ybn`): falls through `0x420031` / `0x420515` with `arg_int[i]` unchanged and evaluates nothing.
- **`kind`** (range-checker table `[0x7e04ec]` / `[0x7e449c]`, indexed by `kw` at `0x4200ac`–`0x4200c2` /
  `0x420590`–`0x4205a6`) selects **range validation on `esi:edi`** (for `flag=0` the freshly evaluated
  `arg_int[i]`; for `flag=2` the pre-existing `arg_int[i]`; for `flag=1` also the current `arg_int[i]`):
  `kind == 0` or `kind > 28` skips the range check (`0x4200bf` `cmp edx, 0x1b; ja 0x420188`); `kind 1..28`
  dispatches through `0x56d7bc` / `0x5707bc` (§4.1).

Return value and error propagation (`[S, U]` — verified in disassembly **and** by pure Unicorn execution
of real decoder `0x41ff31`/`0x420415` together with the real error reporters on both builds, with only
Win32 `ShowCursor`/`DialogBoxParamA` IAT entries replaced by machine-code counting stubs):

The decoder has **two distinct error paths that must not be conflated**:

1. **Decoder's own `kind` range-check failure (B-type):**
   - On `kind` check failure, control jumps to a failure stub (e.g. `0x4201c3` or `0x420197` region on
     SDK, `0x4206a7` on game) which calls error reporter **`0x45cb10`** (SDK) / **`0x45eef0`** (game)
     with second stack argument `flag = 1`, `add esp, ...` (caller cleans stack), then executes
     `mov eax, 1` (`0x4201c3` / game `0x4206a7`) and jumps to the epilogue (`0x42018a` `test eax, eax; jne` → `0x420406`
     `mov eax, 0xffffffff` SDK; game `0x42066e` `test eax, eax; jne` → `0x4208ea`
     `0xffffffff`). The decoder returns **`-1` (`0xffffffff`) immediately** and **does not decode or
     write any remaining argument windows**.
   - What the real error reporter does (`[S, U]` on both builds): reporter `0x45cb10` (SDK) / `0x45eef0`
     (game) formats the message into static buffer `0x787be0` (game `0x789980`), then calls the modal
     error dialog function `0x457ac4` (SDK) / `0x459c74` (game) (`mov eax, buf; call ...; ret` at SDK
     `0x45cb38` / game `0x45ef18`, both verified exact call instructions). Inside the formatter
     (`0x45cbc8` → `0x45cc60` on SDK for `0x45cb10`/`0x45cb70`; `0x45cc84` → `0x45ccba` for
     `0x45cb40`/`0x45cb9c`; game equivalents write at `0x45f040`/`0x45f09a` for game reporter paths),
     the second argument `flag` byte is written to **global stop/abort flag byte `[0x7e05e8]`** on SDK
     (**`[0x7e459c]`** on game — game twin confirmed by game scheduler reads and game `END` command
     write). Modal dialog function `0x457ac4` (`0x459c74` game) has a re-entry guard byte
     `byte [0x5c5024]` (`[0x5c6c24]` game): if nonzero it returns immediately without popping a second
     dialog (`test edx, edx` at SDK `0x457ace`/`0x457ad0` is the entry guard when `edx != 0`; the static
     byte guard is at `0x459c77`–`0x459c85` on game and SDK equivalent). When not already showing a
     dialog, it calls `0x439298` (`0x439310` game, internal dialog prep helper), then `ShowCursor(1)`
     (`call [0x56d314]` SDK / `call [0x57031c]` game — IAT names verified), then **`DialogBoxParamA`**
     (`call [0x56d334]` SDK / `call [0x57033c]` game, template resource `0x7e5fd0` SDK / `0x7e9fd0` game)
     and **returns normally without calling `ExitProcess`** (`[S, U]` — measured `ShowCursor` count `1`,
     `DialogBoxParamA` count `1`, reporter returned cleanly, abort byte became `1`).
   - Command handlers conventionally start with `call decoder` then `movsx eax, al; test eax, eax; jne fail` (e.g. `CG`
     `0x42041c` at `0x420391`–`0x42039d`, `LOOP` `0x440391`–`0x44039d`), so a `-1`
     decoder return causes the handler to **return `-1` before executing its command logic** (arguments
     already decoded into `arg_int` slots *before* the failing window remain written there — measured:
     `X=7` before failing `Z=0` left `arg_int[1] = 7` while handler returned `-1`). Example: `CG[A=999]`
     fails decoder `kind` (`0..256`, error `0x18a88` = `101000`) and skips the `CG` body.
2. **Expression-evaluation error *inside* the tag machine (A-type: undeclared variable `108010`, array
   index out of bounds `107010`, string/number mixing `160010`, unregistered tag `900030`):**
   - Inside the tag machine, the tag handler calls tag reporter **`0x45cb70`** (SDK) / game tag reporter
     (`0x45ef50` etc.) with `flag = 1` and returns `al = -1` (`0xff`); tag machine aborts with `eax = -1`
     at `0x41d851` (§15.3). The reporter sets **`byte [0x7e05e8]` (SDK) / `[0x7e459c]` (game) to `1`** and
     shows the modal error dialog (measured `ShowCursor` = `1`, `DialogBoxParamA` = `1`).
   - **Crucial difference `[S, U]`:** the typed evaluators (`0x41d890` `INT_EVAL`, `0x41d8c0` `INT2_EVAL`,
     `0x41d940` `FLOAT_EVAL`, `0x41d744`/`0x41d85c` string evaluators — see §15.3 table) **do not inspect
     the tag machine's `eax` return value**: they read value stack slot 0 (`qword [0x7931c0]` or
     `double [0x7951c0]` or string length `[0x7931bc]`) and return that residual value. The decoder's
     `flag == 0` call site `call [0x7e0630 + 4*type]` (`0x4203a6` SDK / `0x42088a` game) **does not check
     an error flag after the call either** — it stores `edx:eax` into `arg_int[i]` (`0x4203b4` SDK /
     `0x420898` game), copies lvalue globals, proceeds to `kind` range check on that residual value, and
     if `kind` passes returns **`0`** and **continues decoding all remaining windows**!
   - Measured Unicorn results identical on both builds: `CG` windows `[undeclared var 1999 on kw 3 X, i8(9) on kw 4 Y]`
     produced `decoder return = 0`, `arg_int[1] = 0` (residual slot-0 value), `arg_int[2] = 9`
     (**second window still evaluated and written**), `ShowCursor`/`DialogBoxParamA` called **once**
     (re-entry guard suppressed a second modal), and `byte [0x7e05e8]`/`[0x7e459c]` = **`1`**. Contrast
     with B-type range failure where `decoder return = -1` and remaining windows are not decoded.
   - **Consequence for command execution and scheduler `[S, U]`:** on an A-type expression error, the
     decoder returns `0` so the command handler runs with the residual (partially written) `arg_int`
     slots rather than aborting early. However, because `byte [0x7e05e8]`/`[0x7e459c]` is now `1`, the
     scheduler stops running subsequent instructions of that task as soon as the current handler returns:
     inner task loop in SDK scheduler at `0x404331`–`0x404382` increments `ctx->pc` (`[ctx+0x8010]` at
     `0x40433d`–`0x404340`), saves current `pc` to `[0x7e04d8]` (`0x404346`), dispatches handler
     `call [ecx + edi*4]` via `[ctx+0x8014]` table at `0x40436f`, stores handler's `al` into byte
     `[0x7e0274]` (`0x404372`), and **checks `byte [0x7e05e8]` at `0x404377` (`test ecx, ecx` at
     `0x40437e`) jumping to slice exit `0x404506` when nonzero** (`0x404382` `jmp 0x404506`); if abort
     byte is `0` and handler return byte `[0x7e0274]` is `0`, it loops to the next instruction
     (`0x404380` `je 0x404326`). Game scheduler twin reads `[0x7e459c]` at game `0x404427`/`0x404437` and
     `0x404609`. The outer frame loop (`0x403ff6`–`0x404011` SDK; game `0x4040ad`/`0x4040b9` region)
     reads the abort byte, ORs it with scheduler return value, writes it back (`0x404009`), and when
     nonzero branches to error/shutdown handling (`jne 0x4041ec`). The `END` command (`0x439505` SDK /
     `0x43957d` game) writes the **same byte** to `1` (`0x7e05e8` / `0x7e459c`) — this byte is the shared
     **script execution stop / break-to-error-ui flag**, not an `END`-only boolean.

**Wine cross-oracle precision on §4 (`[U]` Wine runs, both builds, `0x40a` native dialog close and
hardware execution breakpoints in W2):**

- **B-type failure window itself is already written in `arg_int`.** Because `arg_int[i]` is stored at
  `0x4203b4` (SDK) / `0x420898` (game) *before* the `kind` range check on that window, a failing window
  also updates its own `arg_int` slot: running `CG[A=999, X=7]` on the real decoder (`arg_int` prefilled
  with `0x7777888800000000 + i` non-zero sentinels) returns `eax = 0xffffffff`, writes `arg_int[1] = 999`
  (`0x3e7`), leaves `arg_int[2]`'s sentinel (`0x7777888800000002` — or pre-existing `0x1234...` sentinel
  in the scheduler slice) unchanged for the undecoded `X=7` window, sets `kw_table[2] = 2` and leaves
  `kw_table[3] = 0`, calls reporter `0x45cb10`/`0x45eef0` (`flag = 1`, stop byte `1`), and makes the
  `CG` handler return `al = 0xff` (`-1`) before its body. In a real W2 debugger-driven scheduler slice
  (`0x404204` / `0x4042b4` wrapper, unmodified reporter code, `DialogBoxParamA` IAT counting stub), Wine
  and Unicorn agree on every compared field, `ctx->pc = 1`, `[0x7e04d8]` (`pc` global) `= 0`, stop byte
  `= 1`, and return byte `[0x7e0274]` `= 0xff`.
- **A-type expression error continues decoding, but handler-body completion depends on body memory
  reads.** Direct decoder runs on `CG` with windows `X = <undeclared slot 1999>` (`kind = 0` on `X`, so
  the residual stack slot 0 value passes) followed by `Y = 9` confirm on Wine and Unicorn: reporter
  `0x45cb70`/`0x45ef50` is called (`flag = 1`), stop byte becomes `1`, decoder returns `0`, and
  `arg_int` for `Y` (`i = 2`) is written with `9` while `kw_table[3] = 1`, `kw_table[4] = 2` are set. On
  `ERROR[COM_CG = <undeclared slot 1999>]` (handler `0x45aa4c` SDK / `0x45ca6c` game, `int_stack0`
  pre-set to `1` so `kind = 3` range `0..1` passes), the handler body executes and writes its side-effect
  byte (`0x665a41` SDK / `0x6677e1` game, prefilled `0x5A`, observed `0x01` in both Wine and Unicorn);
  the scheduler then sees stop byte `1` and never dispatches the next instruction (`IFBLEND` at
  `pc = 1`, `0x43e880` SDK / `0x43f55c` game: **0 hardware-breakpoint hits** in W2, while the dispatch
  instruction `0x40436f`/`0x40441f` hits exactly once per dispatched `w2_sched_` case), leaving
  `ctx->pc = 1` and `[0x7e04d8]` `= 0`.
- **Counterexample to unconditional "A-type handler body runs to completion":** running the full real
  `CG` handler (`0x42041c` / `0x420900`) on `CG[X = <undeclared slot 1999>, Y = 9]` faults on both Wine
  and Unicorn with `0xC0000005` reading address `0` at `0x40cc64` (SDK) / `0x40cfb4` (game), the
  instruction `mov ebx, dword ptr [eax]` in helper `0x40cc50` / `0x40cfa0` entered with `eax = 0`
  (a NULL pointer passed to that helper from the `CG` body), with `completed = 0` and FPCW `0x027f`
  in both engines (the counting `DialogBoxParamA` stub records `dlg_calls = 1` from the tag
  reporter before the body faults, in both Wine and Unicorn). What is universal in both Wine
  and Unicorn is **decoder-level** continuation (later windows still decoded into `arg_int`)
  and **scheduler** stop after the slice exits; body-level completion is handler-specific.
- **Harness artifact avoided in this comparison:** `uc_task_loop.py` (`step_frame`) zeroes `0x7e05e8`
  at frame start and replaces reporter entries with record-only callbacks that return immediately
  without executing the reporter store. Its full-loop B-type observation (`stop = 0`, `ret_byte = 0xff`
  causing exit via `0x40439e` when `mode` byte `0x7e033c != 0`) is a property of that harness's stubs,
  not a contradiction of the real reporter writing `stop = 1`. The W1/W2 Wine comparisons here run the
  real reporter and formatter instructions (only `DialogBoxParamA` and `ShowCursor` IAT slots are
  counting stubs), and Unicorn is run with the identical IAT stub semantics plus a `< 0x1000` non-`fs:`
  NULL-read guard. See [`§17.8`](22-wine-cross-oracle.md#178-wine-in-docker-w1-w2-real-dialogboxparama-and-image-audit-s-u)
  and `compare_wine_unicorn.py`, `wine_cases.py`, `wine_unicorn_oracle.py`.

### 4.1 Keyword range kinds and float-to-int conversion [S, U, C]

Range jump table `0x56d7bc` (SDK) / `0x5707bc` (game) is indexed by `kind` (`0` entry unused):
`1` and `2` → `0x420168` (SDK) / `0x42064c` (game) (`min[k]` lower bound, 64-bit signed), `3–23` → `0x42013a` /
`0x42061e` (`min[k]..max[k]` unsigned 32-bit span),
`24` → `0x420128`, `25` → `0x42011a`, `26` → `0x420107`, `27` → `0x4200f1`, `28` → `0x4200d1`.
`min`/`max` arrays at `0x5965a0`/`0x596600` on SDK (game `0x5975a0`/`0x597600`) are read as `u32` only in `kind 3..23`
(`mov edi, [eax*4 + max]; mov eax, [eax*4 + min]` at `0x42013e`/`0x420149`); `kind 1`–`2` read `min[k]` only (`mov eax,
[eax*4 + 0x5965a0]` at `0x42016c`), and `kind 24`–`28` use immediates/globals instead of `min`/`max` table entries
(their unused `k = 24..28` slots hold non-range `.rdata` adjacent data such as `0x4080c`, `0x40c08`). For `k = 0..23`
both `min[k]` and `max[k]` are byte-identical between SDK and game (verified by comparing all `24 * 4 = 96` bytes of
each table in both PEs `[S]`).

| Kind | Check on `esi:edi` (width and signedness from machine code) | Error code (hex / decimal) | `min[k]..max[k]` and keywords using this kind (`ysc.ybn` members; §3.2 schema differences noted) |
| --- | --- | --- | --- |
| 1 | 64-bit signed `value < min[1]` fails | `0x18a92` / 101010 | `min=0` (`>= 0`): `WAIT FRAME/TIME`, `VARACT PUSH/POP`, `SOUND FADE/LOOP`, `IFBREAK`/`IFCONTINUE`/`LOOPBREAK`/`LOOPCONTINUE LV`, `FONTINFO NO`, `MOUSE TIME`, `WINDOW FLASH/FLASHTIME`, `PREP TEXTVAL` |
| 2 | 64-bit signed `value < min[2]` fails | `0x18a92` | `min=1` (`>= 1`): `CG Z`, `CGACT Z2/SX/SY/FX/FY/FSX/FSY`, `MENU Z/CODE`, `MOVIE SX/SY`, `TASK Z`, `VARACT POS/LENGTH/DIMSIZE`, `FONT NO`, `ERRORINFO NO` |
| 3–23 | 32-bit unsigned span: `u32(value − min[k]) > u32(max[k] − min[k])` fails (`sub edx, eax; sub edi, eax; cmp edx, edi; ja fail` at `0x420154`–`0x42015c` — **low 32 bits only**) | `0x18a88` / 101000 | `3`: `0..1` (`CG E`, `CGACT SAIDO`/`MEIDO`/`TRIM`/`RESIZE`/`RECTPAINT*`/`MERGE*`/`TRANSITION*`/`COPY` switches, `CG REMALLOC`/`TEX`); `4`: `0..2` (`MOUSE MODE`, plus `WINDOW MINIMIZE` on game only); `5`: `0..3` (`WINDOW Z/CLOSEMODE`, `ROTATION` switch, `SIZE`/`SIZE2`/`SIZE3`/`SIZE5`, `FQU`); `6`: `1..3` (`DIALOG DEFBUTTON`); `7`: `0..4` (`SIZE4`, `ICON`, `ONMOUSE*`, `CGINFO TRIM`, `FILEACT CGCASH`); `8`: `0..8` (`GRADATION`); `9`: `1..8` (`PREP SERIAL_*`); `10`: `0..15` (`MIPMAP`); `11`: `0..18` (`MODE`); `12`: `0..256` (`A`, `T`, `TA`, `INPUTLIMIT`, `VOLUME`, `CURSOR`, `F`, `FSD`); `13`: `1..256` (`FONT SX/SY`, `FPS SET`); `14`: `0..512` (`PAN`/`PITCH`/`SPEED`); `15`: `0..1024` (`CLICKBUTTON*`/`SKIPBUTTON*`); `16`: `1..1024` (`LOAD`/`SAVE DNO`); `17`: `128..1024` and `19`: `1..2048` (table entries exist; **0 keywords use kinds 17 or 19** in both schemas); `18`: `0..2048` (`TEXT WAIT`); `20`: `0..8192` (`CG SX/SY`); `21`: `1..8192` (`CG TSX/TSY`); `22`: `16..8192` (`SYSTEM SY`, `WINDOW SY/WSY`); `23`: `128..8192` (`SYSTEM SX`, `WINDOW SX/WSX`) |
| 24 | 32-bit unsigned `(u32)(value + 1) <= 0x1000000` fails otherwise (`add eax, 1; cmp eax, 0x1000000; ja` at `0x420128`–`0x420132`); `min[24]=0` unused | `0x18a9c` / 101020 | `FONT COLOR2` (`0..0xFFFFFF` pass; `0x1000000` fails; `-1` wraps `+1` to `0` so **`-1` passes** this check, `-2` fails) |
| 25 | 32-bit unsigned `u32(value) > 0xFFFFFF` fails (`cmp esi, 0xffffff; ja` at `0x42011a`); `min[25]=0` unused | `0x18aa6` / 101030 | `FONT COLOR` and `CG FMD` (`0..0xFFFFFF`; `-1` fails) |
| 26 | 32-bit unsigned `u32(value) > client_w − 1` fails | `0x18a88` | `MOUSE X` (`client_w = [win_ptr + 0xc]` via `[0x7e06ec]` / game `0x7e46a0`) |
| 27 | 32-bit unsigned `u32(value) > client_h − 1` fails | `0x18a88` | `MOUSE Y` (`client_h` at `win + 0x10`) |
| 28 | 64-bit signed `< 0` vs `>= 4` (`sub eax, 0; jl` then `sub eax, 4; sbb` on high dword, `0x4200d1`–`0x4200e6`) | negative `0x18b64` (101220); `>=4` (incl. `2^32`) `0x18b5a` (101210) | `WINDOW NO`, `WINDOWEND NO`, `WINDOWINFO NO` (`0..3` pass decoder; handler validates window mapping) |

Note on `kind 3..23` bit width `[S]`: the comparison loads `esi` (low 32 bits of the 64-bit value) and
subtracts `min` in 32-bit registers, so `value = 2^32 + 1` passes `kind 3` (`u32` span `1` is inside
`0..1`), whereas `kind 1`, `2`, and `28` use `edx`/`edi` high-dword `sbb` chains and are true 64-bit checks.

**`WINDOW MINIMIZE` build difference:** in `YSCD` (and SDK static command slot layout) `MINIMIZE` has
`kind = 3` (`0..1`); in game `ysc.ybn` `MINIMIZE` has `kind = 4` (`0..2`) (`MOUSE MODE` is `kind = 4` in
both). `MAXIMIZE` is `kind = 3` (`0..1`) on both. `p0_window_vectors_game.json` handler vectors are
5/5 leaf-identical on game because the harness feeds already-decoded integers to the handler, bypassing
decoder range checks.

**Float-typed integer keywords:** a float expression on an integer keyword (record type byte `2`,
evaluator `0x41d8c0` SDK / `0x41dda4` game `eval_int2`) is converted via x87 **truncation toward zero**
(`INT64_MIN` when NaN/Inf/out-of-range, §15.3.1) *before* range checks and handler use (`CG` uses
`X`/`Y`/`Z`/`A`/`T` whose `flag = 0`). In the 588 compiled script bodies (`[C]` scanned directly from
YSTB windows with `ysc.ybn` keyword indices), windows with `type` byte `+2 == 2` (float expression
record) on `CG` appear on **38** distinct instructions (`A, T, X, Y, Z`) and on `CGACT` on **7** distinct
instructions (including `SET` with `flag = 2` which is *not* evaluated by the decoder; for `flag = 0`
range-checked integer keywords, 23 `CG` instructions on `A/T/Z` and 3 `CGACT` instructions on
`FSX/FSY/SX/SY` have `type = 2`).

**Verified vectors:**

- `p3_decoder_table_vectors.json` (`run_p3_decoder_table.py`): real SDK decoder (`0x41ff31`) over all
  104 `ysc.ybn` commands with no args and with all keywords → returns `0`, no errors; `range` records
  cover **195** keywords on corpus-used commands (70 used commands in `corpus_coverage_audit.json`)
  with **360** low/high boundary probes rejecting one step outside range with the expected decimal
  error code (`0x18a88` → `101000`, `0x18a92` → `101010`, `0x18a9c` → `101020`, `0x18aa6` → `101030`).
  `p3_decoder_table_vectors_game_diff.json` reports 5/6 groups identical and **1 differing leaf** (the
  `jump_table` base address array, `0x56d7bc` vs `0x5707bc`); note the harness supplies its own
  `kind`/`flag` tables from `ysc.ybn` into the SDK run, and passes `cmd_id` unshifted on SDK even for
  slots `>= 77` (it tests decoder mechanics, not SDK's original `ysbin/ysc.ybn` keyword membership).
- `p0_arg_range_vectors.json` and game counterpart files (`run_p0_arg_ranges.py`): `WAIT FRAME=-1` → `0x18a92`;
  `DEFBUTTON` 0/4, `ICON` 5, `INPUTLIMIT` 257, `FONT SX` 0/257, `SY` 300 → `0x18a88`; `FONT COLOR`
  16777216 → `0x18aa6`, `COLOR2` 16777216 → `0x18a9c`; `MOUSE X` 1024 and `-1` in 1024×768 → `0x18a88`;
  `WINDOW NO` 4 → `0x18b5a`, −1 → `0x18b64`, `NO=3` passes decoder then handler reports `0x18bc8`.

**Port policy:** the port converts floats with x87 truncation (`trunc_f64_to_i64` in
`crates/yu-model/src/value/coerce.rs` re-exported as `yu_model::value::trunc_f64_to_i64` and also defined in
`crates/yu-gfx/src/state/query.rs`; `yu_gfx::state::query::int_arg` and the private `keyword_int` helper in
`apply_layer_params` (`crates/yu-gfx/src/state/params.rs`); test
`float_typed_integer_keywords_truncate_toward_zero` in `crates/yu-gfx/tests/state/float_keyword.rs`) and stores
each keyword's `kind` byte as `ParamDecl.checker` (and `a.flag` as `ParamDecl.kind` via `ParamKind::from_code`)
in `crates/yu-model/src/tables/yscm.rs`. A pure range-table
helper `keyword_range_check(kind, value, client_w, client_h)` is implemented in `yscm.rs` (kinds `1..=28`:
kind 1/2 lower bound `0x18a92` = `101010`, kind 3..23 unsigned range check `0x18a88` = `101000`, kind 24
`0x18a9c` = `101020`, kind 25 `0x18aa6` = `101030`, kind 26/27 client width/height − 1 `0x18a88`, kind 28
`0x18b64` = `101220` negative / `0x18b5a` = `101210` when `>= 4`, and `0` error pass for kind `0` and `29..=255`),
verified against `p0_arg_range_vectors.json` in `crates/yu-model/tests/tables/range_checks.rs`
(`keyword_range_checks_match_all_195_recorded_range_probes`). However, **the production command decoder
and dispatcher do not yet call `keyword_range_check` on every keyword** (it has no production
caller in `yu-vm`/`yu-gfx` outside `yu_model::tables` re-export; `CGACT` separately enforces its
handler-level `SET` range rules and `ID2`
requirements via `reject_cgact_frontend_args` in `crates/yu-gfx/src/state/cgact/image/status.rs`, §7.3).

Unified cross-build error, handler-return, and scheduler-stop semantics (and the four-reporter stop-byte matrix)
are summarized in
[`§16.2`](16-cross-build-and-error-semantics.md#162-error-reporting-handler-return-values-and-scheduler-stop-semantics-s-u-c).

---

← Previous: [03 — Command Schema & Tables](03-command-schema.md)  
[Index](../RE-EUPHORIA.md) · Next: [05 — Main Loop & Flow VM](05-main-loop-and-flow-vm.md) →
