# Main Loop, Text Stream, and Flow/Task VM (Volume 05)

The main tick, `WAIT` and text stream control codes, `SYSTEMINFO`, flow commands
(`IF`/`LOOP`/`GOSUB`/`RETURN`/`GO`/`TASK`), and Z-order task scheduling.

← Previous: [04 — Argument Decoder](04-argument-decoding.md)  
[Index](../RE-EUPHORIA.md) · Next: [06 — Expression Evaluator](06-expression-evaluator.md) →

## Contents

- [§5 Main loop, WAIT, and the text engine](#5-main-loop-wait-and-the-text-engine-s-u-c-p)
- [§6 Control flow and task scheduler](#6-control-flow-and-task-scheduler-s-u-p)
- [§6.1 Flow commands](#61-flow-commands-s-u-p)
- [§6.2 Task scheduler transitions](#62-task-scheduler-transitions-s-u)

## 5. Main loop, WAIT, and the text engine [S, U, C, P]

- **Task visit and `WAIT`** `[S, U]` (handler `0x44e460` / game `0x44f784`, both instruction starts verified):
  scheduler decrements `ctx+0x8008` (WAIT frame counter) at `0x4042ba` and skips dispatch while
  `ctx+0x8008 + ctx+0x800c != 0` (`0x4042fb`), so a task dispatches only when both its frame counter and
  deadline field `ctx+0x800c` are `0` (`[S]`). `WAIT[FRAME=n]` sets `ctx+0x8008`; `WAIT[TIME=t]` sets
  `ctx+0x800c = now + t` (`timeGetTime`). Returns `-1` (yield) only for nonzero `FRAME` or `TIME`, with
  **`FRAME` taking precedence over `TIME`** (vectors `wait_frame`/`wait_zero`/`wait_time` in
  `flow_command_vectors.json`). `FRAME=0`, `TIME=0`, or bare `WAIT` return `0` and continue in the same tick
  (verified in `p0_arg_range_vectors.json` `commands` group entries `WAIT FRAME=0` (`ret: 0`) and `WAIT FRAME=3` (`ret:
  0xffffffff`); port `op_wait` uses `wait_outcome` `[P]`).
  Corpus `WAIT` usage from `corpus_coverage_audit.json` `keywords_used`: `FRAME` **132** sites, `TIME` **18**
  sites (sum `132 + 18 = 150` equals total `WAIT` command count `150`, so there are **0** bare `WAIT` sites).
- **Cursor corner poll** `[S]` (`0x4043ec`–`0x40452f` inside scheduler):
  64-bit counter `[0x5b3610]`/`[0x5b3614]` increments each scheduler pass and runs `GetCursorPos` (IAT
  `[0x56d3a0]` SDK / `[0x5703a8]` game — `call dword ptr [0x5703a8]` at game `0x4044f2` verified) only when
  the counter modulo `1024 == 0` (`shld`/`shr` by 10 at `0x40441b`–`0x40442f`). Screen size globals
  `HORZRES`/`VERTRES` are `0x7e042c`/`0x7e0430` (SDK). It ORs bits into byte **`0x5b3618`** (game **`0x5b4618`**)
  for four 8–9 px corners (`[S]` `or` instructions at `0x404461`, `0x40448a`, `0x4044b2`, `0x4044d7`):
  - **bit `1`** when `mouse_x <= 8 && mouse_y <= 8` (top-left);
  - **bit `2`** when `mouse_x <= 8 && mouse_y >= VERTRES − 9` (bottom-left);
  - **bit `4`** when `mouse_x >= HORZRES − 9 && mouse_y <= 8` (top-right);
  - **bit `8`** when `mouse_x >= HORZRES − 9 && mouse_y >= VERTRES − 9` (bottom-right).
  After each poll it checks `cmp ecx, 0xf; je 0x40452f` (`0x4044f2`/`0x4044f5`) which writes `0` to `0x5b3618`
  when all four corner bits are set simultaneously (`0x0F`); otherwise the OR'd byte persists. It does not
  pump window messages or compose frames. (All four corner bits `1/2/4/8` are set independently by this poll.)
- **`WORD`** `[S, U]` (SDK command slot 90 handler `0x450780`; game command slot **91** handler `0x451af8`,
  game `ysc.ybn` `WORD` index 91 — all addresses instruction starts and slots verified in §3.1):
  calls decoder, then reads `len` of slot 1 from `[0x65fda4]` and string pointer from
  `expr_pool + [0x65ff44]` (`0x45079a`–`0x4507c5`).
  - Overflow check `lea ecx, [eax + esi − 1]; cmp ecx, 0x1ffe; jge 0x4508ff` (`0x4507a9`–`0x4507b3`, signed
    `jge`): `cur_len + arg_len − 1 >= 0x1ffe` reports error **`0x18e70`** (`102000`, `yse.ybn` message
    `文字数が多すぎます`) and returns `-1` (`0x4508ff`–`0x45090e`).
  - Copies `arg_len` bytes to `[text_ctx+0x38]` at offset `cur_len` via memcpy kernel `[0x5b348c]` (`0x4507d3`),
    adds `arg_len` to `text_ctx+0x60` and writes NUL terminator `0` at `[buf + new_len]` (`0x4507e6`–`0x4507ec`).
  - Per character `b` (`0x450810`–`0x4508d8`): `lead = byte [b + 0x5960a0]` (game lead table `0x5970a0`);
    stores style arrays from `text_ctx+0x28`, `+0x2c`, `+0x30`, `+0x31`, `+0x32`, and width word from
    `text_ctx+0x20` into `[text_ctx+0x40]` word array; writes code byte **`'1' + lead`** (`lea eax, [esi + 0x31]`
    at `0x450899` → ASCII `'1'` (`0x31`) for half-width `lead=0`, ASCII `'2'` (`0x32`) for full-width `lead=1`);
    stores horizontal advance word at `[text_ctx+0x48][code_index]` computed as **`requested_width / (2 − lead)`**
    (`ecx = 2 − lead` at `0x4508ab`–`0x4508af`, `mov eax, [edi+4]` width from `text_ctx+4`, `cdq; idiv ecx` at
    `0x4508b5`–`0x4508b6`) — so **1-byte half-width char advances `width / 2`, and 2-byte full-width char
    advances `width`**; increments
    `code_index` (`text_ctx+0x64`). At end writes NUL `0` to code-byte array `[text_ctx+0x3c][code_index]`
    (`0x4508e9`) and returns **`0`** (no yield). Corpus count: **37,774** sites (`[C]`, §11).
- **`RETURNCODE`** `[S, U, C]` (SDK `0x444cd0` / game `0x445bf4`, slot 64 on both builds; body
  `0x444cd0`–`0x444da4`): calls **no argument decoder**. Reads `w0 = args[pc]` directly and:
  1. Stores first dword `w0[0..4]` to **`ctx+0x7ffc`** (`0x444ce8`) and second dword `w0.len` (`[w0+4]`) to
     **`ctx+0x8000`** (`0x444cf4`). These two dwords are later read as integers by `TASKINFO` keywords
     `TEXTLINE` (kw 12 → `ctx+0x7ffc`) and `NEXTVOICE` (kw 13 → `ctx+0x8000`) and returned to `LET`. `[C]` across
     all **34,034** `RETURNCODE` corpus instructions: `argc == 1` on 100%, the `+0x8000` dword is `0`
     (**24,205**) or `1` (**9,829**), and window `type` is `0`.
  2. Appends stream code bytes to code array `[text_ctx+0x3c]` at code index `[text_ctx+0x64]`:
     - If `byte [text_ctx+0x1c]` (`OUTPUTMODE`) is **nonzero**: appends `'C'` (`0x43` at `0x444d19`) if
       `[text_ctx+0x10]` nonzero; appends `'R'` (`0x52` at `0x444d5a`) if `[text_ctx+0x08]` nonzero (also storing
       current `text_ctx+0x20`/`+0x24` words into pitch/style word arrays `+0x40`/`+0x44`); appends `'P'`
       (`0x50` at `0x444d75`) if `[text_ctx+0x0c]` nonzero.
     - If `[text_ctx+0x1c]` is **zero**: appends none of `'C'/'R'/'P'` and sets `byte [text_ctx+0x36] = 1`
       (`0x444d80`).
  3. Always appends `'E'` (`0x45` at `0x444d90`), increments `text_ctx+0x64`, sets `byte [ctx+9] = 1`
     (`0x444d9a`), and returns **`-1`** (`0x444d9e` — task yields while text click-wait flag `ctx+9` is set).
- **`TEXT`** `[S, U]` (handler `0x44b1b4` SDK / `0x44c508` game; **SDK command slot 80, game `ysc.ybn` slot 81**
  per §3.1; `call 0x41ff31` on SDK preceded by `mov eax, 0x50` at `0x44bd` = 80):
  - When `ID` (kw 0, string) is supplied: clears previous text layer's `img+1` byte to `0` (`0x44b21d` via
    `[[text_ctx]+0x34]`), searches text-layer node list by hash (`0x482864` with `0x7fffffff` mask) and
    `strcmp`, sets current text node pointer `[text_ctx]` (`mov [eax], ebp` at `0x44b2f9`) to the matched
    node, and sets new `img+1 = 1` (`0x44b306`). **Never clears pixels** (no pixel `memset` in `TEXT`).
  - Keyword writes verified in handler: kw 1 `OUTPUTMODE` writes `byte [text_ctx+0x1c]` (`0x44b322`); kw 2/3/4
    `CLICKBUTTON`/`CLICKBUTTON2`/`CLICKBUTTON3` write globals `0x596798`/`0x59679c`/`0x5967a0` mapping value `0`
    to `0x3ff` (`0x44b33b`/`0x44b362`/`0x44b389`); remaining `ysc.ybn` `TEXT` keywords (indices verified from
    file): `5/6/7/8/9` `CLICKBUTTON4`/`SKIPBUTTON`/`2`/`3`/`4`, `10 WAIT`, `11 RETURN`, `12 PAGE`,
    `13 CLICKRETURN`, `14 CLICKPAGE`, `15 CLICK`, `16 CLEAR`, `17 AUTORETURN`, `18 AUTOPAGE`, `19 AUTOCLICK`
    (`CLEAR` and page/return keywords drive text stream state — §5 stream codes below).

- **Text step and per-character dispatch** `[S, U]`:
  - Per-character loop **`0x4047b0`** (game **`0x404860`**) inside text step `0x404598` (game `0x404648`).
  - Reads code byte `ch = [code_array + code_index]` where `code_array = [text_ctx+0x3c]` and `code_index =
    [text_ctx+0x6c]`; bounds check `lea esi, [eax − 0x31]; cmp esi, 0x41; ja default_error` (`0x404801`–`0x404807`,
    so only `ch` in `0x31..0x72` passes), then **`mov esi, [eax*4 + 0x56d37c]; jmp esi`** (`0x404809`/`0x404810`
    — index is the **unmodified byte `ch` in `eax`**, not `ch − 0x31`; game table **`0x57037c`** via
    `0x4048b9`). Table entries read directly from PE bytes (`tbl + 4*ch`):
    - `'1'` (`0x31`) → SDK `0x404982` / game `0x404a32` (half-width draw path; calls glyph advance check
      `0x404aa8` and page-full pre-pass `0x404afc` SDK / `0x404b58` game — both instruction starts verified).
    - `'2'` (`0x32`) → SDK `0x40488b` / game `0x40493b` (full-width draw path).
    - `'C'` (`0x43`) → SDK `0x40485e` / game `0x40490e`: sets `byte [text_ctx+0x35] = 1` and dword `[0x7e0a40] = 0`,
      then **returns immediately** (`0x404862`–`0x404873`) **without incrementing `code_index`** (`code_index`
      stays unchanged — matches `click_wait` vector `index: 0, wait_flag: 1`).
    - `'E'` (`0x45`) → SDK `0x404a62` / game `0x404b12`: jumps straight to `inc ecx; mov [text_ctx+0x6c], ecx`
      at `0x404a62` — increments `code_index` by 1 without drawing pixels.
    - `'P'` (`0x50`) and `'p'` (`0x70`) → SDK `0x404828` / game `0x4048d8`: calls zero-fill memset kernel
      `[0x5b3480]` (`0x403184`, call at `0x40483a`) with `(dst = [img+0x90], byte_count = 4*w*h)`, sets
      `x = [text_ctx+0x14] = 0` and `y = [text_ctx+0x18] = 0`, sets `edi = 1` (dirty marker), and jumps to
      `0x404a62` (`code_index += 1`). Default `'3'`, `'c'`, and other bytes in range all point to default error
      stub `0x404874` (`push 1; push 0xdbbaa; call 0x45cb9c` — error code `0xdbbaa` = **900010**), as do
      out-of-range bytes via `ja 0x404874`.
    - `'R'` (`0x52`) and `'r'` (`0x72`) → SDK `0x404812` / game `0x4048c2`: sets `x` (`text_ctx+0x14`) to `0` and
      adds `movsx` word `[text_ctx+0x44] + 2*code_index` (pitch word array) to `y` (`text_ctx+0x18`), then jumps
      to `0x404a62` (`code_index += 1`). Note `0x404a62`/`0x404a6e` path also calls dirty helper `0x408320`
      when `edi != 0`.
- **Page-full pre-pass `0x404afc`** (game **`0x404b58`**, call target verified from game `'2'` path and instruction
  start) `[S, U]`: reads `y = [text_ctx+0x18]`, `pitch_arr = [text_ctx+0x44]`, `code_index = [text_ctx+0x6c]`,
  computes `eax = y + movsx word [pitch_arr + 2*code_index + 2] + 2` (`0x404b19`–`0x404b25` — pitch at next
  index `code_index + 1` plus 2 px margin) and `cmp eax, [img+0x74]` (`img->h`), **`jge 0x404d71`** at `0x404b2c`
  → returns `-1` when **`y + next_pitch + 2 >= h`** (signed `>=`). Also performs horizontal advance check at
  `0x404b4f`–`0x404b62` (`x + char_width + 2` vs `img->w`). On `page_full` return pixels are left unchanged.

**`text_state_vectors.json` (`run_text_vectors.py`, 6/6 groups identical on game in `text_state_vectors_game_diff.json`
`identical_cases: 6, differing_leaves: 0`)** `[U]`:

| Scenario key | Observed result |
| --- | --- |
| `metrics` | `fixed_half` `[8, 20, 8, 20, 1]`, `fixed_full` `[16, 20, 16, 20, 2]`, `proportional_ink` `[6, 8, 6, 8, 3]`, `proportional_blank` `[4, 4, 4, 4, 4]`; `textout_after_same_address_rewrite` = `6` |
| `gdi_object_cache` | first creates GDI objects (`GetDC, CreateDIBSection, ...` 7 calls); `hit` makes **0** calls (`[0, []]`); `bold_change` deletes and recreates |
| `page_clear` (`P,E` on 4×4 buffer `(9,8,7,6)`) | all 16 pixels `[0,0,0,0]`, `index: 2`, `x: 0, y: 0`, `dirty_calls: 2` |
| `click_wait` (`C,E`) | `index: 0`, `wait_flag: 1` (`text+0x35`), pixels unchanged |
| `newline` (`R,E`, line pitch 6) | `x: 0, y: 6`, `index: 2` |
| `page_full_prepass` | `return: "0xffffffff"` (`-1`), `character_pointer: "0x12040100"` (reset to line start), `pixels_unchanged: true` — no auto-clear until page break |

**`SYSTEMINFO`** (game-only command at `ysc.ybn` slot **77**, game handler `0x449594`; absent from SDK static
handler table — SDK slot 77 is `TASK`) `[S, U, C]`:

- Keyword indices in game `ysc.ybn` verified directly from file bytes (5 keywords): `0 SCRIPTFILE`,
  `1 SCRIPTNUM`, `2 TEXTNUM`, `3 NO`, `4 LET`. Handler reads `kw_table` and `arg_int`/`arg_str` slots.
- Static machine-code semantics `[S]` (`0x449594` disassembly):
  - `SCRIPTNUM` (kw 1): returns dword **`[0x7e44a0]`** — the **YSTL script manifest count** (total script count,
    not the current script number). Stored to `LET`.
  - `TEXTNUM` (kw 2): checks `1 <= NO <= [0x7e44a0]` using `NO` (kw 3); if in range returns dword at
    `[[0x7e4584] + 4*NO − 4]` (the per-script `text_count` array written by game `YSTL` `New20` loader
    `0x456ac0` from each 20-byte tail's 5th `u32`, indexed `NO − 1`); out of range returns `0`. Stored to `LET`.
  - `SCRIPTFILE` (kw 0): looks up script path string in manifest path table `[0x7e4580]` at `NO − 1` (empty
    string `0x7e989c` when `NO` out of range) and copies it to the `LET` string target. Returns `0` on success.
- **`[U]` harness boundary — no successful `[U]` return vector exists in `p2_remaining_commands_game.json`:**
  all 3 recorded `SYSTEMINFO` cases (`NO+LET+SCRIPTNUM`, `NO+LET+TEXTNUM`, `LET+SCRIPTFILE` — exact JSON keys)
  have **`ret: null`**, `external.fault: "read"`, and `vars.LET = -999` (`LET` unchanged). The harness hits an
  unmapped external memory read before `LET` completes, so the behaviour above is stated on `[S]` static
  disassembly and not mislabelled as an executed Unicorn return value.
- **Corpus sites `[C]`:** exactly **5** sites, all in `es_text.yst` (`yst00028`, YSTL index 28): verified via
  YSTB parse at `(pc, line)` = `(2046, 3606)` (`kw 1 + LET`), `(2235, 3852)` (`kw 1 + LET`), `(2254, 3890)`
  (`kw 0 + NO + LET`), `(2255, 3891)` (`kw 2 + NO + LET`), `(2288, 3940)` (`kw 2 + NO + LET`) — source lines
  **L3606–L3940**. Used for script `KIDOKU` read-tracking queries.

---

## 6. Control flow and task scheduler [S, U, P]

### 6.1 Flow commands [S, U, P]

IF/LOOP stacks live in `ctx` (§2.1). Overflow of `0x18ce0` (`101600`, `yse.ybn` nesting-limit message)
returns `-1` from the handler, **with different exact thresholds per stack** (verified `[S]` in
disassembly and `[U]` in Unicorn on SDK):

- **IF and LOOP stacks: maximum 64 active levels** — handler increments depth byte first and tests
  signed **`>= 64`** (`cmp edx, 0x40; jge` at `0x43e816`/`0x43e819` SDK for `IF` after `inc`/`mov` at
  `0x43e80b`–`0x43e810`; `LOOP` post-increment check at `0x44045e` region). At `pre_depth = 63` the
  handler writes slot 63, sets depth to `64`, and returns `-1` (`0x18ce0`); tested values `pre_depth = 63` gave
  `depth_after = 64` and `ret = -1` for both `IF` (`cmd 30`) and `LOOP` (`cmd 41`).
- **GOSUB stack: maximum 63 successfully pushed frames via `GOSUB` itself** — `GOSUB` reads depth with
  `movsx ecx, byte [ctx+0x24d]` (`signed8`, signed old depth `pre_D`) at `0x43dde9` (SDK) / `0x43eac5`
  (game) before any `ctx` write in the handler, computes `lea edi, [ecx+1]` (`0x43ddf0` / `0x43eacc`), and
  tests `cmp edi, 0x40` (`64`), `je` at `0x43ddf6` (SDK) / `0x43ead2` (game) —
  **equality `je` on `pre_D + 1 == 64` (`pre_D == 63`)**, not `jge`. On that branch (`0x43e206` SDK /
  `0x43eee2` game) `GOSUB` calls reporter `0x45cb10` / `0x45eef0` with code `0x18ce0` (`101600`), returns
  `-1`, and performs **zero writes to `ctx`** (no GOSUB frame-array stores, no parameter-slot or
  presence-flag writes, `ctx[0x24d]` stays `63`, `ctx->pc` unchanged — verified `[U]` both builds with real
  reporter code and only the modal popup stubbed: `ctx_writes = []`, `stop_byte = 1`). For `pre_D` = `0`…`62`
  it writes frame index `pre_D` and increments `ctx[0x24d]` to `pre_D + 1` (`1`…`63`). For `pre_D == 64`
  (reachable via `TASK[SCRIPTPOS=...]`, §15.6.2) `pre_D + 1 = 65 != 64` passes the `je` and `GOSUB` pushes
  slot index `64` (`ctx[0x24d]` → `65`, returns `0` on label match); full behavior for `pre_D`
  `64`…`255` is tabulated in §15.6.2 part 2
  ([`20-scriptpos-format-and-bounds.md`](20-scriptpos-format-and-bounds.md#scriptpos-byte-format-malformed-input-bounds-and-gosub-overlap-geometry)).

How `LV` (`n`) is read by `IFBREAK`/`IFCONTINUE`/`LOOPBREAK`/`LOOPCONTINUE` `[S]` (shown at `IFBREAK`
`0x43e8d2`–`0x43e8ea`): decoder (`0x41ff31`) zeroes 100 bytes at `0x660ca0` (`0x41ff37`–`0x41ff44`) and
stores keyword position `bl` (`1..argc`) at byte `[0x660ca0 + kw_index]` (`0x41ffde`). Handler reads
`pos = byte [0x660ca0]` (`kw_table[kw_index=0]`, holding `kw_pos` of `LV`); if `pos == 0` (`LV` absent)
`n = 1`; if `pos != 0` it loads `kw_val` from `qword [pos*8 + 0x660280]` and uses `kw_val` only when signed
`kw_val > 0` (`test edx, edx; jg` at `0x43e8e4`–`0x43e8e6`), falling back to `n = 1` when `kw_val <= 0`.
Decoder `kind = 1` on `LV` rejects `LV < 0` before handler entry (§4.1), so script code only ever produces
`n = 1` (`LV` omitted or `LV = 0`) or `n = LV >= 1`.

All handler addresses below are paired SDK / game command-handler entries (§3.1); internal instruction
addresses cite SDK machine code unless paired. Behavior is `[S, U]` (static disassembly plus Unicorn
execution in `flow_command_vectors.json` and `flow_sequence_vectors.json` on both builds, 21/21 and
12/12 cases `identical` in their `*_game_diff.json` files).

| Command (SDK / game handler) | Behavior `[S, U]` |
| --- | --- |
| `IF` (`0x43e7c0` / `0x43f49c`) | Writes slot `D = if_depth` (`byte [ctx+0xa]`) before incrementing: `if_pc = current_pc` (`[0x7e04d8]` SDK) to `ctx + 4*D + 0x4c` (`0x43e7d9`), loop-depth snapshot `ctx[0x550]` to `ctx + D + 0x0b` (`0x43e7ee`), `endif_pc = window[2].len` (`[ebx+0x1c]`) to `ctx + 4*D + 0x14c` (`0x43e7ff`). Increments `if_depth` (`0x43e810`); `>= 64` → `0x18ce0` and `-1`. Evaluates window 0 (`type` byte `[w+2]` via `call [edx*4 + 0x7e0630]` at `0x43e82c` with `len` `[w+4]` and `expr_pool + off`); if `eax \| edx == 0` sets `ctx->pc` (`+0x8010`) to `window[1].len` (`[ebx+0x10]`) when nonzero else `endif_pc` (`0x43e83a`–`0x43e852`); true leaves scheduler-advanced `ctx->pc`. Returns `0`. |
| `IFEND` (`0x43e9cc` / `0x43f6a8`) | `if_depth == 0` → reports `0x18bb4` (`101300`) and returns `-1` (`0x43e9d8` guard; game `0x43f6b4`). Else `if_depth--`, zeroes popped `endif_pc` slot `ctx + 4*(L−1) + 0x14c`, leaves `ctx->pc` at scheduler-advanced next instruction, returns `0`. |
| `ELSE` (`0x439418` / `0x439490`) | `if_depth == 0` → reports `0x18bb4` and returns `-1` (`0x439424` `test eax, eax` / `0x439426` `je`). At `depth > 0`: `argc == 0` (`byte [type_arr + [0x7e04d8]] == 0`) returns `0` with no action (`0x43943c`–`0x439444`). Else evaluates window 0 (`0x43947c`); on false jumps `ctx->pc` to window 1 `len` (`[edi+0x10]` copied to `[0x65fda4]` at `0x439469`) if nonzero else current level's `endif_pc` at `[ctx + 4*depth + 0x148]` (`0x439499`–`0x4394a4`, equal to `+0x14c + 4*(depth−1)`); on true falls through. Returns `0`; never pops `if_depth`. |
| `IFBLEND` (`0x43e880` / `0x43f55c`) | Jumps `ctx->pc` to current level's `endif_pc` without popping; `if_depth == 0` reports `0x18bb4` and returns `-1` (`ifblend_depth0` vector). |
| `IFBREAK` (`0x43e8c0` / `0x43f59c`) | `n` per rule above; `d = if_depth − n + 1` (`sub ecx, edx; inc ecx` at `0x43e8f8`–`0x43e8fa`); `d == 0` → `0x18bb4` and `-1` (`0x43e8fb` `je`). For `d != 0`: sets `if_depth = d` (byte, `movsx ecx, cl` sign-extends `d` for indexing), `ctx->pc = dword [ctx + 4*d + 0x148]` (target `endif_pc`, equal to `+0x14c + 4*(d−1)`), and `loop_depth = byte [ctx + d + 0xa]` (`= ctx[0xb + (d−1)]` IF-entry loop snapshot), returns `0`. Vector `ifbreak_n2` (`if_depth = 3`, `loop_depth = 7`, `LV = 2` → `d = 2`, `endif_pc` at `ctx+0x150` = `0x2222`, loop snapshot at `ctx+0xc` = `5`) yields `pc: 8738`, `if_depth: 2`, `loop_depth: 5`. |
| `IFCONTINUE` (`0x43e948` / `0x43f624`) | Same `n` rule and `d = if_depth − n + 1` (`d == 0` → `0x18bb4`, `-1` at `0x43e9a9`). Sets `if_depth = d`, `ctx->pc = dword [ctx + 4*d + 0x48]` (target `if_pc` `+0x4c + 4*(d−1)` at `0x43e98c`), restores `loop_depth = byte [ctx + d + 0xa]` (`0x43e996`–`0x43e99b`), then decrements `if_depth` to `d − 1` (`dec eax` / store at `0x43e9a1`–`0x43e9a2`) so re-executing `IF` pushes that level again. Vector `ifcontinue_n2` (`if_pc` at `ctx+0x50` = `0x1111`) yields `pc: 4369`, `if_depth: 1`, `loop_depth: 5`. |
| `LOOP` (`0x440384` / `0x441060`) | Decodes command slot `0x29` (41) at `0x440387`. Evaluates `limit` (i64) from window 0 (`type` `[0x65fc04]`, `len` `[0x65fda4]`, `off` `[0x65ff44]` via `call [type*4 + 0x7e0630]` at `0x4403f7`); reads `exit_pc` (`LOOPEND` index) from window 1 `len` (`[0x65fda8]` at `0x4403d3`). Stores at 0-based slot `D_old` (`L_new = D_old + 1`): `exit_pc` to `+0x694 + 4*D_old`, `body_pc = pc + 1` to `+0x594 + 4*D_old`, `if_depth` snapshot byte `ctx[0xa]` to `ctx + 0x551 + D_old` (`0x4403cc`), `counter = 1` at `+0x798 + 8*D_old`, `limit` at `+0x998 + 8*D_old`; increments `loop_depth` (`0x440455`). New `loop_depth >= 64` → `0x18ce0`, `-1`. If `limit == 0` (low/high dword OR == 0): zeroes `counter` and `limit` and sets `ctx->pc = exit_pc` (`0x44049f`–`0x4404a6`), so `LOOPEND` runs immediately and pops (body runs **0** times). Otherwise leaves `ctx->pc` untouched (scheduler had already advanced it past `LOOP`). Returns `0`. |
| `LOOPEND` (`0x440620` / `0x4412fc`) | `loop_depth` `L == 0` → reports `0x1a658` (`108120`, `yse.ybn` message `LOOPEND に対応する LOOP がありません。`) and returns `-1` (`0x4406fb`–`0x440713`). Reads `limit` at `[ctx + 8*L + 0x990]` (`= +0x998 + 8*(L−1)`) and `counter` at `[ctx + 8*L + 0x790]` (`= +0x798 + 8*(L−1)`). Continues when `limit == -1` as i64 (`lea ecx,[ebp+1]; lea edx,[ebx+1]; or ecx,edx; je` at `0x440647`–`0x44064f`) or signed 64-bit `counter − limit < 0` (`sbb` + `jl` at `0x440665`–`0x44066b`): increments `counter` (`add`/`adc` at `0x4406b1`), sets `ctx->pc = body_pc` (`[ctx + 4*L + 0x690]` at `0x4406cc`), restores `if_depth = byte [ctx + L + 0x550]` (`0x4406d9`–`0x4406e1`, i.e. snapshot byte `ctx[0x551 + (L−1)]`). Otherwise (`counter >= limit` signed): pops (`loop_depth = L − 1`), zeroes popped `counter`, `limit`, and `body_pc` slots, leaves `ctx->pc` and `if_depth` unchanged, returns `0` (`0x44066d`–`0x4406b0`). |
| `LOOPBREAK` (`0x4404d8` / `0x4411b4`) | Same `n` rule and `d = loop_depth − n + 1`; `d == 0` → `0x18bb4` and `-1` (`0x44051b` `je`); `d != 0`: sets `loop_depth = d`, `ctx->pc = exit_pc` of slot `d` (`[ecx + edx*4 + 0x690]` = `+0x694 + 4*(d−1)` at `0x440526`), restores `if_depth` from loop snapshot `byte [ctx + edx + 0x550]` (`0x440533`–`0x44053b`), zeroes that slot's `counter` and `limit` (`+0x790/+0x798` and `+0x990/+0x998` via `edx` index), leaves `body_pc` intact; returns `0`. Vector `loopbreak` (`loop_depth = 2`, `LV = 1` → `d = 2`, slot `exit_pc` at `ctx+0x698` = `0x3000`) jumps to `0x3000` (`12288`) with `counter`/`limit` cleared and `loop_depth` still `2` (the `LOOPEND` at `0x3000` then pops it; `loopbreak_from_entry` shows post-`LOOPEND` `depth: 0`). |
| `LOOPCONTINUE` (`0x440590` / `0x44126c`) | Same `n` rule and `d = loop_depth − n + 1` (`d == 0` → `0x18bb4`, `-1`). Sets `loop_depth = d`, `ctx->pc = exit_pc` of slot `d` (`0x4405d9`), restores `if_depth` from loop snapshot (`0x4405e6`–`0x4405ee`), and keeps `counter`/`limit` unchanged so the `LOOPEND` at `exit_pc` runs its normal counter test (`loopcontinue` keeps `counter: 4`, `limit: 9`, `pc` `12288`). Returns `0`. |
| `GO` (`0x43dc28` / `0x43e904`) | Pre-bound label index in window 0 `len` high nibble `0x10000000` (`(len & 0xf0000000) != 0` → index `len & 0x0fffffff`); else string-evaluates label and resolves via `0x4499c4` (miss → `0x1a694` = `108180`, returns `-1`). Sets `if_depth` and `loop_depth` to label record base depths (`rec+0xe`/`rec+0xf`) plus active GOSUB-frame base snapshots when GOSUB depth `g > 0`; rejects `>= 64` with `0x18ce0`. Sets `ctx->pc` to label `pc` and reloads script tables on cross-script jump (`[0x7e04d4]` SDK). Returns `0` on success (`go_same_script_in_gosub`, `go_cross_script` vectors). |
| `GOSUB` (`0x43ddc8` / `0x43eaa4`) | Push GOSUB frame (at most **63** successfully pushed frames via `GOSUB` itself; `pre_D == 63` rejected with **zero `ctx` writes** before parameter fill), fill or clear parameter slots and presence flags (`+0x7a7c + 11*D_new + pos`) for all positions `pos = 1`…`10` (`kw_table` base `0x660ca0`, float base `0x660caa`, string base `0x660cb4`), resolve label and jump; exact 5-step order, slot formulas, and `pre_D` boundary rules below and in §15.6.2. |
| `RETURN` (`0x444948` / `0x445868`) | **No GOSUB frame (`ctx+0x24d == 0`):** if `ctx[8] == 0` unlinks current task node (`0x449f14` / game `0x44b268`) and returns `-1`; if `ctx[8] != 0` reports `0x18bb4` and returns `-1` without unlinking (`p0_flow_let_ops_vectors.json` group `return_without_frame` sub-keys `no_frame_task_unlinked` / `no_frame_ctx8_set` — group identical on game). **With frame:** decrements GOSUB depth, writes supplied `RINT`/`RFLT`/`RSTR` values and present flags into caller receive slots (§2.1), restores caller `pc` and (if cross-script) script tables, and **does not restore IF/LOOP depths** (`with_frame_depths_kept` keeps IF `7`, LOOP `8`; `gosub_go_cross_script_return` restores script `2` and `pc` `257`). Returns `0` on normal return. |

**GOSUB exact step order and stack frame (`[S, U]`, verified in both PEs and on both builds in Unicorn):**

Exact execution order of `GOSUB` (`0x43ddc8` SDK / `0x43eaa4` game; stack frame `sub esp, 0x14`
after four `push`es = `0x24` bytes on stack below return address; target `ctx` is read from
global `[0x7e04c4]` SDK / `[0x7e4474]` game — in `TASK` step-2 resolve target `ebx` differs from
`GOSUB`'s fixed global `[0x7e04c4]`):

1. **Decode arguments:** `mov eax, 0x1d; call 0x43e2e5` at `0x43ddcf`/`0x43ddd4` SDK (game
   `mov eax, 0x1d` at `0x43eaab`, `call 0x43efc1` at `0x43eab0`), `eax` = 29 = command slot of
   `GOSUB`. Decoder return `al` is sign-extended (`movsx eax, al` at `0x43ddd9` / `0x43eab5`);
   non-zero (`test eax, eax; jne` at `0x43dddc` / `0x43eab8`) jumps to `0x43e1d0` / `0x43eeac` (`mov eax, 0xffffffff`)
   returning `-1` with no `ctx` stack or parameter-slot writes.

2. **Depth check before any `ctx` write** (`0x43dde4`–`0x43ddf6` SDK / `0x43eac0`–`0x43ead2`
   game): reads `ecx = movsx byte [ctx+0x24d]` (signed `pre_D`); if `pre_D + 1 == 64` (`cmp edi, 0x40`,
   `je` at `0x43ddf6` / `0x43ead2`) jumps to `0x43e206` / `0x43eee2`, which pushes `0x40`,
   string pointer from `[SCRIPT_INFO + 0x74]` (`0x43e20b`–`0x43e211` SDK), `1` (`flag = 1`, sets
   stop byte `1` inside `0x45cb10`/`0x45eef0`), and code `0x18ce0` (`101600`), calls the
   reporter, and returns `-1` at `0x43e1d0` / `0x43eeac` with **zero `ctx` writes** (`[U]`
   memory-write hook on `ctx`: `ctx_writes = []`, `ctx[0x24d] = 63`, `ctx->pc` unchanged; global
   stop byte becomes `1`).

3. **Fill or clear parameter slots and presence flags** (reached only when `pre_D != 63`; writes
   every position `pos = 1`…`10` in one of the branch shapes below; full slot/flag formulas and
   all EIPs in §2.1 `GOSUB argument slots`):

   - Branch 3a (`argc_byte == 1 && kw_table[0] != 0`): `argc_byte` is `byte [0x7e04dc]` (SDK) /
     `[0x7e448c]` (game) written by the decoder (`0x43ddfc`/`0x43de03`–`0x43de06` SDK,
     `0x43ead8`/`0x43eadf`–`0x43eae2` game). Jumps to `0x43e1ed` (SDK) / `0x43eec9` (game),
     tests `byte [kw_table]` (`0x660ca0` / `0x662a40`): if nonzero, `ebp = 1` (`0x43e1fc` /
     `0x43eed8`) and jumps to the tail-clear check (`0x43dfee` / `0x43ecca` via `jmp 0x43dfee`
     at `0x43e201` / `jmp 0x43ecca` at `0x43eedd`), entering the **tail-clearing loop** directly
     for `pos = 1`…`10` (`TAIL` stores at `0x43e03c`/`0x43e043`/`0x43e04a`/`0x43e051`/`0x43e073`
     SDK, `0x43ed18`/`0x43ed1f`/`0x43ed26`/`0x43ed2d`/`0x43ed4f` game). Zero main-pass stores
     execute on this branch (`[U]` verified both builds). If `kw_table[0] == 0` (`je 0x43de0c`
     at `0x43e1f6` / `je 0x43eae8` at `0x43eed2`), it falls through to Branch 3b's pre-scan.
   - Branch 3b (all other `pre_D != 63` entries): reverse pre-scan `0x43de0c`–`0x43de33` (SDK) /
     `0x43eae8`– `0x43eb0f` (game) scans `eax` from `10` down to `1` until
     `kw_table[pos] + kw_table[10+pos] + kw_table[20+pos] != 0`; on find, `inc eax` (`0x43e1e7`
     SDK / `0x43eec3` game) yields `EAX = k + 1` where `k` is the largest such `pos`; if none
     found (`eax` reaches `0`), `mov eax, 0xb` at `0x43de35` sets `EAX = 11` (`cmp eax, 1; jle 0x43e1dd`
     at `0x43de3a` is not taken since `11 > 1`). Main pass starts at `mov ebp, 1` (`0x43de43`)
     and loops while `ebp < EAX` (`cmp ebp, eax; jl` at `0x43dfe2`/`0x43dfe4` SDK / `0x43ecbe`/`0x43ecc0`
     game). Thus when `k` keywords positions exist (`k` = highest supplied `pos` in `1`…`10`),
     main pass visits `pos = 1`…`k`;
     **when no group is supplied at any `pos` (`EAX = 11`), main pass also visits all `pos = 1`…`10`**
     (`[U]` verified). At each main-pass `pos` it tests in priority order:
     - `kw_table[pos]` (`PINT`, `0x43de67`): loads `i64` from `arg_int[kw_table[pos]]` (`[kw*8 + 0x660280]`
       and `+0x660284` at `0x43de92`/`0x43de99`, game base `0x662020`) into
       `+0xba0 + 88*D_new + 8*pos` (`0x43dea0`/`0x43dea7` SDK, `0x43eb7c`/`0x43eb83` game) and
       sets present flag `1` (`0x43deb2` / `0x43eb8e`), with signed `D_new = pre_D + 1`;
     - `kw_table[10 + pos]` (`PFLT`, `0x43debf`): evaluates expression index
       `kw_table[10 + pos]` via evaluator `call [0x7e064c]` (`0x43df9e` SDK: args
       `[0x65fda0 + 4*idx]` `len_arr` and `[0x660960 + 4*idx]` `expr_ptr`) / `call [0x7e4600]` (`0x43ec7a`
       game: args `[0x661b40 + 4*idx]` and `[0x662700 + 4*idx]`) and stores `double` via `fstp`
       to `+0x21a0 + 88*D_new + 8*pos` (`0x43dfc7` / `0x43eca3`) plus flag `1` (`0x43dfd2` /
       `0x43ecae`);
     - `kw_table[20 + pos]` (`PSTR`, `0x43dece`): copies `arg_str[kw_table[20 + pos]]` (`[kw*4 + 0x660b00]`
       at `0x43defc` / `0x43ebd8` with base `0x6628a0` on game) via helper `0x43e234` /
       `0x43ef10` (`0x43df03` / `0x43ebdf`) into the slot at `+0x37a0 + 44*D_new + 4*pos` (`lea`
       `0x43def5` / `0x43ebd1`) and sets flag `1` (`0x43df11` / `0x43ebed`);
     - Omitted (all three zero): zeroes both dwords of `PINT` (`0x43df3f`/`0x43df46` SDK /
       `0x43ec1b`/`0x43ec22` game) and `PFLT` (`0x43df4d`/`0x43df54` / `0x43ec29`/`0x43ec30`)
       slots and flag byte (`0x43df86` / `0x43ec62`), and if the existing `PSTR` pointer slot (`0x43df6f`
       / `0x43ec4b`) is non-NULL writes `byte [ptr] = 0` (`0x43df7a` / `0x43ec56`),
       **leaving the pointer slot value itself unchanged**.

     After main pass `ebp = k + 1` (or `11`), tail-clearing loop (`0x43dff7`–`0x43e07f` SDK /
     `0x43ecd3`– `0x43ed5b` game) runs iff `ebp <= 10` (`cmp ebp, 0xa; jg` at `0x43dfee`/`0x43dff1`
     SDK, `0x43ecca`/`0x43eccd` game — `jg` skips straight to step 4 at `0x43e081`/`0x43ed5d`
     when `ebp == 11`, including the no-keywords case) and clears `pos = k+1`…`10` (`TAIL` EIPs
     listed in Branch 3a). Final memory at overlapping addresses for out-of-range `D_new`
     follows exact execution order: main pass `pos = 1`…`k` interleaved per position, then tail
     pass `pos = k+1`…`10` (or tail `pos = 1`…`10` alone on Branch 3a).

4. **Resolve target label** (`0x43e081`–`0x43e0bf` SDK / `0x43ed5d`–`0x43ed9b` game): loads
   `kw0 = byte [kw_table]` (`edx`); computes `(op_arr[kw0] << 8) + type_arr[kw0]` (`mov eax, [edx*4 + 0x6600e0]`,
   `shl eax, 8`, `add eax, [edx*4 + 0x65fc00]`, `jne 0x43e0c5` at `0x43e088`–`0x43e099` SDK;
   game `op_arr` `0x661e80`, `type_arr` `0x6619a0` at `0x43ed64`–`0x43ed75` → `jne 0x43eda1`).
   If nonzero, `eax` (computed as `(op << 8) + type`) is used directly as the label-table index
   without a lookup call (`jne 0x43e0c5` jumps straight to `mov ebx, [0x7e073c]`). Otherwise
   string-scans `arg_str[kw0]` (`edi = [kw0*4 + 0x660b00]`) for NUL to get its length `edx` and
   calls `0x4499c4` (`call` at `0x43e0b8` with `eax = edi` string pointer, `edx` length) SDK /
   `0x44ad18` (`0x43ed94`) game. Miss (`test eax, eax; jl` at `0x43e0bd`/`0x43e0bf` SDK,
   `0x43ed99`/`0x43ed9b` game) jumps `0x43e1c0` / `0x43ee9c`, reporting `0x1a694` (`108180`) and
   returning `-1` via `0x43e1d0` / `0x43eeac`. Parameter slots from step 3 have
   **already been written** on this label-miss path (`[U]`: `pre_D = 62` with missing label
   reports `108180` after step 3 writes, whereas `pre_D = 63` stops at step 2 and reports
   `101600`).

5. **Push GOSUB frame and jump** (`0x43e0c5`–`0x43e150` label load + stores, `0x43e0db`–`0x43e150`
   stores; game `0x43eda1`–`0x43ee2c`): reads label record `eax = [label_table + 4*eax]` (`[0x7e073c]`
   SDK / `[0x7e46f0]` game), target `pc` `edi = [eax + 8]` (`0x43e0ce`), target script id
   `bx = word [eax + 0xc]` (`0x43e0d1`). Loads `ctx` from `[0x7e04c4]`/`[0x7e4474]` and re-reads
   `ebp = movsx byte [ctx+0x24d]` (**signed** `pre_D` at `0x43e0db` / `0x43edb7`). Stores in
   this exact order:
   - `ret_pc = [0x7e04d8] + 1` (`mov eax, [0x7e04d8]` at `0x43e0e2` / `0x43edbe`, `inc eax` at
     `0x43e0e7` / `0x43edc3`, `u32` store to `+0x2d0 + 4*ebp` at `0x43e0e8` / `0x43edc4`);
   - `ret_script` (`word [ctx+0x8028]` to `+0x3d0 + 2*ebp`, `0x43e0fc` / `0x43edd8`);
   - `line = [ctx+0x8024][pc_global]` (`pc_global` = unincremented `[0x7e04d8]`/`[0x7e4488]`
     reloaded at `0x43e10a` / `0x43ede6`, line table dword load `0x43e116`/`0x43edf2`, store to
     `+0x450 + 4*ebp` at `0x43e119` / `0x43edf5`);
   - `if_snap = byte [ctx+0xa]` (to `+0x24e + ebp`, `0x43e129` / `0x43ee05`);
   - `loop_snap = byte [ctx+0x550]` (loaded from `[ctx+0x550]` via `movzx eax, byte [edx+0x550]`
     at `0x43e136` / `0x43ee12`, stored to `+0x28e + ebp` at `0x43e13d` / `0x43ee19`);
   - `inc byte [ctx+0x24d]` (`0x43e14a` / `0x43ee26`) and `ctx->pc = label_pc` (`mov [edx+0x8010], edi`
     at `0x43e150` / `0x43ee2c`).

   Reloads script tables when target script differs from `word [ctx+0x8028]` (`cmp eax, ebx; je`
   at `0x43e15d`– `0x43e15f` SDK; `0x43e161`–`0x43e1b3` SDK / `0x43ee3d`–`0x43ee8f` game reload
   block). IF and LOOP depths are **not** reset on entry for normal in-range `pre_D` (`gosub_return_sequence`
   keeps `if_depth: 3, loop_depth: 4`). Returns `0` on success. For out-of-range `pre_D`,
   overlapping frame stores alias neighboring fields — e.g. at `pre_D = 64`, `line` writes to
   `+0x550` **before** `loop_snap` is loaded from `[ctx+0x550]`, so `loop_snap` reads
   `line & 0xFF` (measured `123`, not initial `loop_depth` `4`), and at `pre_D = 255` (`ebp = -1`)
   `if_snap` overwrites `ctx+0x24d` with `byte [ctx+0xa]` before `inc byte [ctx+0x24d]`
   (measured `3` → `4`, not `0`; full table and read/write traces in §15.6.2, part 2 at
  [`20-scriptpos-format-and-bounds.md`](20-scriptpos-format-and-bounds.md#downstream-gosub-behavior-for-pre_d-produced-by-deser--task-u-both-builds-identical-results)).

`RETURNBREAK` is `0x4905c0` (SDK) / `0x445bf0` (game) (`xor eax, eax; ret`). `TASK` / `TASKEND` spawn/end tasks
(`TASK` `0x4484f0` SDK / `0x449690` game, `TASKEND` `0x449c90` SDK / `0x44afe4` game — `TASK` is SDK slot 77 / game slot
78, `TASKEND` is SDK slot 78 / game slot 79 per §3.1).

Boundary behavior `[S, U]`:

- `LV = 0` (or omitted) selects `n = 1`: on `IFBREAK`/`IFCONTINUE` `d = depth` (unchanged `if_depth`),
  jumping to current top `endif_pc`/`if_pc` and restoring loop snapshot; on `LOOPBREAK`/`LOOPCONTINUE`
  `d = loop_depth`, targeting the innermost loop. In `flow_command_vectors.json` the `*_n0` harness
  vectors set only `ctx[0xa]` (or `ctx[0x550]`) and leave target `endif_pc`/`exit_pc` slots at the
  harness's initialized `0x100` (`ifbreak_n0`/`ifcontinue_n0` record `pc: 256, if_depth: 3, loop_depth: 0`;
  `loopbreak_n0`/`loopcontinue_n0` record `pc: 256, if_depth: 0, loop_depth: 2`), so
  their `pc` reflects pre-seeded slot memory rather than a special `n = 0` no-op path.
- `n = depth + 1` gives `d = 0` → clean error `0x18bb4` (`101300`) and return `-1` (guard `d == 0` is the
  only bounds check besides `n <= 0` fallback). For `n > depth + 1` (`d < 0`) the handlers test only
  `d == 0` (`je`), so negative `d` writes byte-truncated depth and indexes stack arrays at negative
  offsets — **out-of-bounds stack corruption `[S]`**, not a clean unwind. Script `LV` cannot pass
  negative values through decoder `kind = 1` (§4.1).

**Port policies `[P]`** (`crates/yu-vm/src/vm/handlers/control/gosub.rs` `op_return` and flow helpers):
`op_return` truncates `if_stack`/`loops` to `frame.if_depth`/`frame.loop_depth` on `RETURN` (unlike
engine non-restoration above) and returns `Finish` when task frame count ≤ 1; port `LOOP` uses shared
`canonical_loop_limit` / `loop_continues` (`−1` infinite, `0` skip, `≤−2` run once — matching engine)
and `apply_if_break`. Port diagnoses invalid break/continue levels safely rather than emulating
out-of-bounds writes.

Unicorn evidence summary `[U]` (`reverse/evidence/`):

- `flow_command_vectors.json`: **21 cases**, **21/21 identical** on game
  (`flow_command_vectors_game_diff.json` `identical_cases: 21, differing_leaves: 0`). `loop_3` records `pc: 256, body:
  257, exit: 12288, counter: 1, limit: 3, if_snapshot: 4, return_code: 0`; `loop_0` records `pc: 12288, counter: 0,
  limit: 0, loop_depth: 1` (popped by the
  `LOOPEND` that follows).
- `flow_sequence_vectors.json`: **12 cases**, **12/12 identical** on game
  (`flow_sequence_vectors_game_diff.json` `identical_cases: 12, differing_leaves: 0`):
  `loop_3_full_cycle` steps through counters `1, 2, 3` then pops (`depth` returns to `0`);
  `loop_0_entry_exit` runs body **0** times and ends `depth: 0`; `loop_minus2_one_iteration` runs body
  **1** time then pops (`depth` `0`); `loop_minus1_infinite` keeps stepping without pop.
- `p0_flow_let_ops_vectors.json`: **3/4 groups identical** on game (`loopend`,
  `if_break_else_ifblend`, `return_without_frame`); the single differing group `let_ops` has one
  differing leaf, the `#DE` fault instruction address `0x4606c9` SDK vs `0x462b29` game (§15.3.1).

### 6.2 Task scheduler transitions [S, U]

Scheduler loop `0x404208` (SDK) / `0x4042b8` (game) with task-manager pointer in `eax`. Task nodes are
doubly-linked (`+0x8` prev, `+0xc` next, `+0x10` manager, `+0x34` context; manager count `+0x20`).
`0x404578(root, index)` is 1-based walking `+0xc` — scheduling runs **tail to head**.

- Task whose context timestamp (`ctx+0/+4`) equals frame timestamp (`[0x7e0158]`/`[0x7e015c]` SDK) is
  skipped as already run. Current task context/node globals `[0x7e04c4]`/`[0x7e04c8]` (SDK).
- Handler return byte `al` is written to byte `[0x7e0274]` after every handler call (`0x404372` SDK);
  the loop continues to the next instruction only when **both** `byte [0x7e05e8]` (SDK) / `[0x7e459c]`
  (game) is `0` (checked at `0x404377`–`0x404380`) **and** `[0x7e0274]` is `0` (`0x404326`–`0x40432b` on
  the next pass, or `[0x7e05e8]`/`[0x7e0274]` checks at `0x404387`–`0x4043a0`). Either a nonzero
  handler return byte or a nonzero abort flag byte (`0x7e05e8`/`0x7e459c` — set by `END` or by any
  `flag=1` error reporter call, including A-type expression errors that left decoder return `0`)
  branches to slice exit `0x404506` and ends that task's instruction slice (§4).
- Decrements `ctx+0x8008` at `0x4042ba` and skips dispatch while `ctx+0x8008 + ctx+0x800c != 0` (`0x4042fb`):
  `WAIT FRAME=2` makes task skip one pass and run when counter reaches 0. Text click-wait (`ctx+9`) skips
  until cleared by text engine. `TASKEND` unlink helper `0x449f14` handles head/middle/tail and manager
  count.
- **Task creation and Z insertion** (`0x457c44` SDK / `0x459df4` game): node inserted by signed 64-bit Z
  key at `node+0x28/+0x2c` (strict `<` — insert before first node with strictly greater key; no separate
  priority field). Startup task node created at `0x45909e` has `Z=100`; `TASK` without `Z` uses `Z=1`.
  Equal-Z nodes keep creation order head-to-tail, so **tail-to-head pass runs newer equal-Z tasks first**
  (vector `task_z_insertion`: `T`,`U` default `Z=1`, `V=50`, `W=200`, `X=−5` plus startup node produce
  head-to-tail `X,T,U,V,W` and scheduled order `W,V,U,T,X`). Port orders by descending Z, then
  descending `seq` (`insert_sorted`/`sort_nodes`).

`scheduler_vectors.json` (`run_scheduler_vectors.py`): six real-scheduler vectors stubbing only time
source `0x56d3dc`, cursor poll `0x56d3a0` (returns `(0,0)`), and text step `0x404598` (returns `0`):
base order `C→B→A`; timestamp equality skips `B` (`0x404288`–`0x404296`); `WAIT 2/1/0` skip/run; click
wait removes `B` from ready set; unlink helper removes middle node; hand-inserted head node runs
`C→B→A→D` (tests traversal, not `TASK` insertion).

---

← Previous: [04 — Argument Decoder](04-argument-decoding.md)  
[Index](../RE-EUPHORIA.md) · Next: [06 — Expression Evaluator](06-expression-evaluator.md) →
