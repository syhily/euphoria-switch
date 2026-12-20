# Cross-Build Differences and Error Semantics (Volume 16)

Cross-build difference and invariant summary, six-class error/return/stop table, four-reporter stop-byte matrix,
and Wine cross-oracle confirmation.

← Previous: [15 — Port & Emergency Screen](15-port-contracts-and-emergency-screen.md)  
[Index](../RE-EUPHORIA.md) · Next: [17 — Sysvars, Dialog & Window](17-sysvars-dialog-window.md) →

## Contents

- [§16 Cross-build differences and error semantics](#16-cross-build-differences-and-error-semantics-s-u-c-p)
- [§16.1 SDK / game differences and verified invariants](#161-sdk--game-differences-and-verified-invariants-s-u-c-p)
- [§16.2 Error reporting, handler return values, and scheduler stop semantics](#162-error-reporting-handler-return-values-and-scheduler-stop-semantics-s-u-c)

## 16. Cross-build differences and error semantics [S, U, C, P]

This volume centralizes cross-build comparisons and error-return/stop semantics. Handler-level
verification details remain in their owning sections (linked per row); per-handler evidence tables are
not duplicated here.

### 16.1 SDK / game differences and verified invariants [S, U, C, P]

**Cross-build differences (verified):**

| Area / command | SDK (address / value) | Game (address / value) | Gameplay or port impact | Evidence | Detail |
| --- | --- | --- | --- | --- | --- |
| Schema record count (`ysc` / `YSCD`) | `YSCD` 103 records (`count u32` at `+8`), 103 runtime slots `0..102` | `ysc.ybn` 104 commands (`YSCM` v474, 9,476 B) | Game inserts `SYSTEMINFO` and `PRODUCT` and removes the `);` compiler placeholder; shared slots shift by `+1` from slot `77` upward | `[S]` `ysc.ybn` parse; §3 | [`§3.1`](03-command-schema.md#31-complete-dual-command-and-handler-table-slots-0103-s) |
| Game-only `SYSTEMINFO`, `TASK` slot and YSTB `opcode` | No `SYSTEMINFO`; `TASK` `cmd_slot` `77` (YSTB `opcode` `77` in SDK-compiled code), handler `0x4484f0` | `SYSTEMINFO` at `cmd_slot` `77` (handler `0x449594`); `TASK` at `cmd_slot` `78` (handler `0x449690`) | Euphoria YSTB `TASK` instructions carry `opcode` byte `78` (`yst00017.ybn` `pc=440` byte `0` is `78`); prebinding indexes the static handler table by `opcode` | `[S, C]` loader prebinding and YSTB scan | [`§3.1`](03-command-schema.md#31-complete-dual-command-and-handler-table-slots-0103-s) |
| Game-only `PRODUCT` vs SDK `);` placeholder command | `YSCD` slot `98` compiler placeholder (default handler `0x4514f0`); `SYSTEMMODE` at slot `99` (default handler `0x4514f0`) | `PRODUCT` at `cmd_slot` `99` (explicit handler `0x452b38`); `SYSTEMMODE` at slot `100` (default handler `0x452d28`) | SDK slot `98` holds the `);` placeholder (14 unstored slots use default `0x4514f0`), while game slot `98` is `_IFEND`; `PRODUCT` (`99`) is game-only | `[S]` rebuilt handler table (89 SDK / 91 game explicit `mov` stores) | [`§3.1`](03-command-schema.md#31-complete-dual-command-and-handler-table-slots-0103-s) |
| `CG` keyword `LINT2` (`kw_index`) | `CG` has 39 keywords (`kw_index` `0..38`, last is `LINT` at `38`); no `LINT2` | `CG` has 40 keywords: `LINT2` at `kw_index` `39` (`flag = 0, kind = 0`) | Euphoria compiled `CG` has 4 windows with `kw` byte `39`, valid only under game `ysc.ybn` (out of range in `YSCD`'s 39-keyword array) | `[S, C]` `ysc.ybn` and 588-script YSTB window scan (4 sites) | [`§3.2`](03-command-schema.md#32-keyword-indices-flag-vs-kind-and-schema-differences-s-u-c) |
| `CGINFO` keyword positions (`LINT2` insertion) | `LINT` at `kw_index` `19`; `LET`/`SET`/`SET2` at `kw_index` `20`/`21`/`22` (23 keywords) | `LINT2` inserted at `kw_index` `20`; `LET`/`SET`/`SET2` at `kw_index` `21`/`22`/`23` (24 keywords) | `kw_index` of `LET`/`SET`/`SET2` on `CGINFO` shifts by `+1` on game; compiled script windows use game indices | `[S]` `ysc.ybn` vs `YSCD` keyword lists | [`§8.5`](12-rendering-and-compositor.md#85-cginfo-hit-testing-and-keyword-slots-u) |
| `MATH3D` position scale (`1.0` vs `1.28`) | `MATH3D` `0x440d50`: position terms multiplied by `1.0` (no `1.28` `fmul`); probe FLT `31..34` = `[462.0, 384.0, 100.0, 100.0]` | `MATH3D` `0x441a2c`: `fmul qword ptr [0x572570]` (`1.28` IEEE `7b 14 ae 47 e1 7a f4 3f`, 6 sites `0x441f2c`, `0x441f9b`, `0x44229a`, `0x442309`, `0x4425be`, `0x4425d7`); probe `[434.0, 384.0, 100.0, 100.0]` | Game projection uses `1.28` position scale; port models game `1.28` | `[S, U]` `p1_word_font_math_win_vectors_game_diff.json` (`identical_cases: 3, compared_cases: 4, differing_leaves: 1`) | [`§15.6`](18-remaining-commands-and-audit.md#156-corpus-driven-command-audit-and-remaining-command-semantics-s-u-c-p) |
| `LOAD` saved image header offsets (`+8` shift) | `LOAD` `0x43f52c` reads `w/h` `+0x70`, `x/y` `+0x60`, alpha `+0x78`, `E` `+0x81` | `LOAD` `0x440208` reads `w/h` `+0x78`, `x/y` `+0x68`, alpha `+0x80`, `E` `+0x89` (2014 offsets) | Raw `.sd` embedded `0x600` image headers are not cross-build header-compatible; port `yu-save` uses the YSSD `0x138` container with the game `0x600` header layout (`WH_OFFSET = 0x78`), not SDK header offsets | `[S, U]` `load_command_vectors.json` and game vectors (`run_load_vectors.py`) | [`§9.1`](13-save-and-snapshots.md#91-load-restores-one-variable-or-one-layer-image-s-u-c) |
| `FILEINFO[EXIST]` internal VFS convention | `FILEINFO` `0x43ab60`: normalizes `/` to `\` and treats nonzero internal lookup return as present | `FILEINFO` `0x43ac20`: calls `0x43b704` returning status `0` when present; maps `0` to `1`, `1`/`-1` to `0` | Script-visible `EXIST` value (`1` present, `0` missing) is identical; only the internal status convention differs | `[S, U]` `p2_system_media_vectors_game_diff.json` (`identical_cases: 9, compared_cases: 9, differing_leaves: 0`) | [`§15.6`](18-remaining-commands-and-audit.md#156-corpus-driven-command-audit-and-remaining-command-semantics-s-u-c-p) |
| MMX blend kernels (Normal per-pixel and full Screen) | Normal per-pixel `A < 256` `0x401d8c` weights sum `255`; Normal per-pixel `A >= 256` `0x4020d4` folds `(sa<<8)\|src_R`; full-effect Screen `d+s−(d*s>>8)` | Normal per-pixel `A < 256` weights sum `256` (`e+1`); Normal per-pixel `A >= 256` `0x4020f8` per-channel weights `sa+1` and `256−sa`; full-effect Screen `0x4028c4` `d+s−(d*(s+1)>>8)` | `cpu_blend_grid` 22,010/23,040 identical (1,030 differ), `cpu_blend_rows` 1,142/1,200 identical (58 differ); port ships `KernelBuild::Game` | `[U]` `cpu_blend_grid_game_diff.json` and `cpu_blend_mm3_game.json` | [`§8.3.3`](12-rendering-and-compositor.md#833-integer-cpu-blend-kernels-and-build-differences-u) |

**Verified identical invariants (do not assume divergence):**

| Mechanism | Verified scope and identical behavior on both builds | Evidence and reproduction |
| --- | --- | --- |
| Decoder A/B error paths | Identical structure on both builds: B-type `kind` failure returns `-1` from `0x41ff31`/`0x420415` without decoding later windows; A-type tag error sets stop byte `1` yet decoder returns `0`, decodes remaining windows, and evaluator returns stack-slot-0 residual | `p0_arg_range_vectors_game_diff.json` (`identical_cases: 2, compared_cases: 2, differing_leaves: 0`); [`§4`](04-argument-decoding.md#4-argument-decoding-s-u-c) |
| All 4 error reporters' stop-byte rule | Identical rule: `stop_byte = flag` (2nd stack arg `u8` written verbatim to `[0x7e05e8]` SDK / `[0x7e459c]` game). `flag = 0` clears a stop byte even when initially `7`; `flag = 1` writes `1` | `run_scriptpos_ctx_replay.py` (32 Unicorn cases per build, all pass); §16.2 below |
| 31 tag handlers and tag machine | Identical 63 vectors across all 31 tag handlers (`handler_count = 31`), `4/4` diff groups identical. Tag machine `0x41d780`/`0x41dc64` returns `-1` on handler `al != 0` | `p3_eval_tags_vectors_game_diff.json` (`identical_cases: 4, compared_cases: 4, differing_leaves: 0`); `run_p3_eval_tags.py` |
| Evaluator mode byte `1..4` bit 0 rule | Identical: modes `1`/`3` (`mode & 1 == 1`) push integer arithmetic on the i64 stack; modes `2`/`4` push doubles; modes `3`/`4` both satisfy `mode >= 3` string epilogue | `p3_eval_tags_vectors.json` `tag_115_cast_to_string_*`; [`§15.3`](06-expression-evaluator.md#153-expression-evaluator-and-tag-machine-s-u-c-p) |
| GOSUB depth threshold (`pre_D`) | Identical `movsx` depth read (`0x43dde9` SDK / `0x43eac5` game) and `je` equality on `pre_D + 1 == 64`: `0..62` push index `pre_D` (depth becomes `pre_D+1`); `63` rejected with `101600` and `-1` and zero `ctx` writes; `64` passes `je` and pushes index `64` | `run_scriptpos_ctx_replay.py` (`gosub_pre_d` checks `0, 62, 63, 64` on both builds); [`§6.1`](05-main-loop-and-flow-vm.md#61-flow-commands-s-u-p) |
| IF / LOOP overflow threshold | Identical: increment depth byte first, then test signed `>= 64`; at `pre_depth = 63` write slot `63`, set depth `64`, report `0x18ce0` (`101600`), and return `-1` | `flow_command_vectors.json` and §6.1 depth tests |
| Tag `77` escapes and tag `94` XOR | Tag `77` collapses `\\` (`5c 5c` bytes) to one byte `0x5c` (escape vector `result_hex` `410a4209435c445c45`, 9 bytes). Tag `94` is bitwise XOR (`5 XOR 1 = 4`: `tag_94_xor` records `result: 4`) | `p3_eval_tags_vectors.json` (`tag_77_string_escapes`, `tag_94_xor`); [`§15.3`](06-expression-evaluator.md#153-expression-evaluator-and-tag-machine-s-u-c-p) |
| `SCRIPTPOS` `SER`/`DESER` format and snapshot scope | Identical 8-byte magic, `'a'..'p'` 2-char encoding, `pos_d` offset formula, same 16 restored `ctx` intervals, and same untouched regions (`VARS` values, parameter slots, `+0x450` line array) | `run_scriptpos_ctx_replay.py` (SDK and game `snapshot_scope` results equal); [`§15.6.2`](19-scriptpos-serializer.md#1562-scriptpos-ctx-serializer-pair-taskinfo-write-task-read-and-exact-gosub-depth-bounds-s-u-c) |

### 16.2 Error reporting, handler return values, and scheduler stop semantics [S, U, C]

All rows below were checked on both PEs (`[S]` instruction pairing and `[U]` Unicorn execution). The four
error reporters write to global stop byte `[0x7e05e8]` (SDK) / `[0x7e459c]` (game). They do not call
`ExitProcess`: they format a message into static buffer `0x787be0` (SDK) / `0x789980` (game), call modal
dialog `0x457ac4` (SDK) / `0x459c74` (game) (which has its own re-entry guard byte), and return normally.

| Class | Representative error codes / triggers | Reporter (SDK / game) | Stop byte written by reporter | Decoder return `al` | Later windows decoded? | Handler runs / non-atomic partial writes? | Final task `pc` and stack depth effects | When scheduler stops this task's slice | Detail |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1. Decoder `kind` range failure (B-type) | `0x18a88` (`101000`), `0x18b64` (`101220`), e.g. `CG[A=999]` | `0x45cb10` / `0x45eef0` (`flag = 1`) | Writes **`1`** (`flag`) | **`-1`** (`mov eax, 0xffffffff` epilogue) | **No** — decoder stops immediately; earlier windows and **the failing window itself** already wrote `arg_int` (`0x4203b4` / `0x420898` stores before range check, e.g. `arg_int[1] = 999` on `CG[A=999]`); only later unprocessed windows keep their sentinels | **Handler body skipped** — prologue `movsx eax, al; test eax, eax; jne` returns `-1` | `ctx->pc` remains scheduler-preincremented `pc + 1`; IF/LOOP/GOSUB depths unchanged by body | Stop byte is `1`: scheduler exits inner task loop after current handler returns (`0x404331`–`0x404382` SDK stop-byte checks; game `0x404427`/`0x404437` region) | [`§4`](04-argument-decoding.md#4-argument-decoding-s-u-c) |
| 2. Tag-machine expression error (A-type) | `108010` (`0x1a5ea` undeclared var), `107010` (`0x1a202` OOB index), `160010` (`0x2710a` string index), `900030` (`0xdbbbe` unknown tag) | Tag reporter `0x45cb70` / `0x45ef50` (`flag = 1`) | Writes **`1`** | **`0`** — tag machine returns `-1` (`0x41d851` SDK / `0x41dd35` game), but typed evaluator ignores it and returns stack slot 0 residual; decoder sees no error | **Yes** — later windows still evaluated and stored (e.g. `Y=9` after failing `X` still writes `arg_int[2] = 9`) | **Handler body executes** with residual/partial `arg_int` when body memory accesses permit (side effects are not rolled back); `CG[X=<undeclared>]` faults in its body (`0x40cc64` / `0x40cfb4` `mov ebx, [eax]` NULL read with `eax = 0`, reproduced in both Wine and Unicorn) whereas `ERROR[COM_CG=<undeclared>]` runs its body to completion (`0x665a41`/`0x6677e1` written) | `ctx->pc` advances normally during scheduler dispatch and handler; depths/state modified by handler body persist | Scheduler reads stop byte `1` after handler returns and stops running further instructions of this task slice | [`§4`](04-argument-decoding.md#4-argument-decoding-s-u-c) |
| 3. Direct four-reporter call (matrix below) | Any `(code, flag)` call to one of the 4 reporters | `0x45cb10` / `0x45cb40` / `0x45cb70` / `0x45cb9c` (game `0x45eef0` / `0x45ef20` / `0x45ef50` / `0x45ef7c`) | **Writes `flag` verbatim** (`0`→`0`, `1`→`1`, `2`→`2`, `127`→`127`), even overwriting initial `7` | Not applicable | Not applicable | Not applicable (writes static message buffer and formatter context fields, not `ctx` stacks) | Does not modify task `pc` or IF/LOOP/GOSUB depths | If `flag = 0`, stop byte becomes `0` and scheduler does **not** stop for it; when `flag != 0` (engine callers pass `1`), stop byte is nonzero | [`§4`](04-argument-decoding.md#4-argument-decoding-s-u-c) |
| 4. Handler business error returning `-1` | `IFEND` depth 0 `0x18bb4` (`101300`); `GOSUB` `pre_D == 63` `0x18ce0` (`101600`); `GO`/`GOSUB` missing label `0x1a694` (`108180`); `LOOPEND` depth 0 `0x1a658` (`108120`); `IF`/`LOOP` overflow `0x18ce0` (`101600`) | `0x45cb10` or `0x45cb40` / game `0x45eef0` or `0x45ef20` (`flag = 1` at these call sites) | Writes **`1`** | `0` (decoder succeeded) | Yes (decode already finished) | Handler returns `-1`, **partial writes vary**: `GOSUB pre_D==63` and `IFEND`/`LOOPEND` depth 0 write zero `ctx` stack data; `GOSUB` label miss has **already written parameter slots** in step 3; `IF`/`LOOP` overflow has **written slot 63 and set depth to `64`** | `pc` not redirected by body (stays scheduler-advanced `pc + 1`); `IF`/`LOOP` overflow leaves depth `64`, `GOSUB pre_D==63` leaves depth `63` | Stop byte `1` halts subsequent instructions of this task slice after handler returns | [`§6.1`](05-main-loop-and-flow-vm.md#61-flow-commands-s-u-p) |
| 5. Non-error control flow / silent ignore returning `0` | `LOOP` `limit == 0` (jump `exit_pc`, 0 body iterations); `TASKINFO` `LET` target non-type-3 (skip serialization, return `0`); `MOUSE` `CURSOR` outside `1..13` (default arrow IDC `0x7F00`); tag `37` `%` and tag `47` `/` integer division/modulo by zero (`result: 0`) | None | **Unchanged** (`0` stays `0`) | `0` | Yes | Handler **runs and returns `0`** (`tag 37`/`tag 47` push integer `0` — distinct from float `LET` `%=` `0.1 %= 0.2` hardware `#DE` fault listed in §15.2) | `pc` and depths follow normal non-error semantics (e.g. `LOOP` jumps to `exit_pc` and `LOOPEND` pops it) | Scheduler **continues** executing subsequent instructions of the task | [`§15.3`](06-expression-evaluator.md#153-expression-evaluator-and-tag-machine-s-u-c-p) |
| 6. External object / out-of-bounds / undefined boundary | Game `PRODUCT` / `SYSTEMINFO` COM object reads faulting (`ret: null`, `fault: read` in vectors); tag `72` with `slot < 1000` skipping `VARS` NULL check (`cmp eax, 0x3e8; jl 0x41dbef` at `0x41dbdc`/`0x41dbe1` SDK); malformed `SCRIPTPOS` buffers (negative `L`, truncated page) and `D_byte > 63` overlapping writes (§15.6.2) | No clean error return path (memory fault or unchecked pointer dereference) | Undefined on fault paths (no reporter write on that path) | Undefined on hardware fault (`ret: null` in harness); negative `L` can pass signed `jle` and fault in `memcpy` or `[esp+esi]=0` | Undefined once faulted | **No rollback** of partial writes made before a fault; `D_byte > 63` without fault writes overlapping arrays in loop order | Undefined after unhandled fault; for non-faulting `D_byte` `0..63` normal scope applies (§15.6.2), for `128..255` `0` frame iterations and `ctx+0x24d` still written raw | Only non-faulting paths return to scheduler; fault paths abort the Unicorn run (real OS exception handling outside scope) | [`§15.5`](18-remaining-commands-and-audit.md#155-remaining-uncovered-items-and-explicit-boundaries-s-u-c-p) |

**Four-reporter stop-byte matrix (direct Unicorn calls):**

Every reporter reads `flag` as a signed byte at `byte [esp+0xc]` after `push esi` (its
**second stack argument**), passes it to its formatter, and the formatter writes that byte
**unconditionally** to the stop byte (`flag byte is copied verbatim`; formatters
**unconditionally overwrite** with `mov byte ptr [stop_global], dl`):

| Reporter (§1.1 label) | SDK reporter → formatter / stop write EIP | Game reporter → formatter / stop write EIP | Stop byte initial `0`, `flag` = `0`/`1`/`2`/`127` → final | Stop byte initial `7`, `flag` = `0`/`1`/`2`/`127` → final |
| --- | --- | --- | --- | --- |
| Range formatted (`0x45cb10`) | `0x45cb10` → `0x45cbc8`, store at `0x45cc60` (`[0x7e05e8]`) | `0x45eef0` → `0x45efa8`, store at `0x45f040` (`[0x7e459c]`) | `0`, `1`, `2`, `127` | `0`, `1`, `2`, `127` |
| Alt formatted (`0x45cb40`) | `0x45cb40` → `0x45cc84`, store at `0x45ccba` (`[0x7e05e8]`) | `0x45ef20` → `0x45f064`, store at `0x45f09a` (`[0x7e459c]`) | `0`, `1`, `2`, `127` | `0`, `1`, `2`, `127` |
| Non-`vsnprintf` (`0x45cb70`) | `0x45cb70` → `0x45cbc8`, store at `0x45cc60` | `0x45ef50` → `0x45efa8`, store at `0x45f040` | `0`, `1`, `2`, `127` | `0`, `1`, `2`, `127` |
| Wide-format (`0x45cb9c`) | `0x45cb9c` → `0x45cc84`, store at `0x45ccba` | `0x45ef7c` → `0x45f064`, store at `0x45f09a` | `0`, `1`, `2`, `127` | `0`, `1`, `2`, `127` |

This matrix matches the §4 reporter descriptions (engine callers pass `flag = 1`, so the stop byte
becomes `1`). Direct Unicorn reproduction (read-only, never writes `reverse/evidence/`):
`python3 reverse/scripts/run_scriptpos_ctx_replay.py` (also run by
`python3 reverse/scripts/verify_doc_claims.py --with-unicorn`).

**Reader checklist:**

- **Does an error code mean the current command was rolled back or not executed?** No. On B-type decoder
  range failure the handler body is skipped, yet earlier windows already wrote `arg_int` slots. On A-type
  tag errors the handler body runs to completion with residual/partial arguments and its variable/layer
  writes persist.
- **Does returning `-1` mean `ctx` stacks were untouched?** Only for specific commands. `GOSUB` with
  `pre_D == 63` writes zero `ctx` bytes, and `IFEND`/`LOOPEND` at depth `0` reject before popping. `IF`/`LOOP`
  overflow writes slot `63` and sets depth to `64` before returning `-1`; `GOSUB` label miss writes
  parameter slots before failing.
- **Does every call to an error reporter set stop byte `1`?** Only when `flag = 1` is passed. All four
  reporters write their `flag` argument verbatim: `flag = 0` writes `0` and can clear an already-set stop
  byte.
- **Does an expression error stop execution mid-command?** No. The tag machine itself stops and returns
  `-1` (`0x41d851` SDK / `0x41dd35` game), but the evaluator returns stack slot 0's residual value, so
  the decoder finishes decoding remaining windows and the handler body executes. Subsequent instructions
  of that task are skipped by the scheduler once it observes stop byte `1` after the handler returns.

**Wine cross-oracle confirmation (`[U]` Wine execution of unmodified `.text` in a 32-bit Wine process):**

- In `reverse/scripts/run_wine_suite.py` (`wine_launcher.exe` in `--mode w1` and `--mode w2`), both PEs
  run inside a 32-bit `win32` Wine 9.0 prefix in a `linux/amd64` Docker container. Main-thread game
  entry points are never started for W1 cases (process stays `CREATE_SUSPENDED`; the worker DLL is
  loaded via `CreateRemoteThread(LoadLibraryA)` on a separate thread, mapping the PE through Wine's
  native loader at preferred base `0x00400000` with its real IAT resolved to Wine exports). Only the
  `DialogBoxParamA` and `ShowCursor` IAT slots are replaced by stdcall counting stubs (returning `1`,
  `ret 0x14` and `ret 4`); no `.text` byte is modified (`wine_text_code_bytes_written = 0`).
- `wine_trace_summary.json` records 8 scenarios with `mismatched_fields = 0` and
  `all_nonzero_completed = true`:
  - `wine_scenarios` = 8 total scenarios (4 W1/W2 shared-input comparison scenarios plus 2 unstubbed
    `DialogBoxParamA` scenarios and 2 whole-exe startup-observation scenarios);
  - `wine_w1_cases_per_build` = 54 shared W1 cases per build (108 across SDK + game) matched against
    Unicorn (`reporter` 32-case `init ∈ {0,7}` × `flag ∈ {0,1,2,127}` matrix, `SER`/`DESER` including
    `0x106` path clamp and non-zero `0x5A` `ctx` sentinels, `GOSUB` `pre_D ∈ {0,1,62,63,64}`, direct
    decoder A/B cases, tag `94` XOR, and 3 scheduler/full-handler cases including the `0xC0000005`
    fault at `0x40cc64`/`0x40cfb4`);
  - 15 W2 cases per build (30 across SDK + game) under `CreateProcessA(DEBUG_ONLY_THIS_PROCESS)` with
    hardware execution breakpoints in `DR0`–`DR3` (`Dr7 = 0x55`): stop-store EIPs `0x45cc60`/`0x45f040`
    (`bp0` = 15 hits per build), range reporter `0x45cb10`/`0x45eef0` (`bp1` = 11), scheduler dispatch
    `call [ecx+edi*4]` at `0x40436f`/`0x40441f` (`bp2` = 2), and next-instruction `IFBLEND` entry
    `0x43e880`/`0x43f55c` (`bp3` = **0** hits per build — neither `w2_sched_b_cg_a999` nor
    `w2_sched_a_err_com_cg_undef` executes its `pc = 1` successor). All 15 per build match Unicorn.
- **Unstubbed real `DialogBoxParamA` matrix** (`real_wine_dialogboxparama_sdk` and
  `real_wine_dialogboxparama_game`): with the IAT pointing at Wine's real `user32!DialogBoxParamA`, the
  modal dialog `IDD_YSE` opens under Xvfb and blocks until answered (nobody clicks on Xvfb; an
  un-assisted modal loop blocks indefinitely until the per-case timeout). The dialog procedure
  `0x45b1c8` (SDK) / `0x45d1e8` (game) ignores `IDOK` and `WM_CLOSE` (its `WM_INITDIALOG` removes
  `SC_CLOSE` from the system menu via `DeleteMenu`) and calls `EndDialog` only for `WM_COMMAND` `0x40a`
  (`0x45b2ca`–`0x45b2e5` SDK). Driving that native close message (`WM_COMMAND 0x40a`) from an external
  thread closes the dialog cleanly with `EndDialog` returning `eax = 0x40a` (`1034`): all 6 cases
  per build (`init ∈ {0,7}` × `flag ∈ {0,1,2,127}` subset `{0,1}` plus `{2,127}`) complete with
  `stop_after == flag` and match Unicorn on `completed`, `fpcw`, and read regions. This also pins down
  the reporter's `eax` convention: `eax` is the return value of modal function `0x457ac4`/`0x459c74`
  (the `DialogBoxParamA` return value on the dialog path, or buffer pointer on re-entry-guard early
  return).
- **Anti-debug check and W2 equivalence:** neither PE imports `IsDebuggerPresent`,
  `CheckRemoteDebuggerPresent`, `NtQueryInformationProcess`, or `NtSetInformationThread`, and none of
  those strings occurs in either file. W2 launches both targets under `DEBUG_ONLY_THIS_PROCESS` and
  produces the same results as W1 on identical inputs.

---

← Previous: [15 — Port & Emergency Screen](15-port-contracts-and-emergency-screen.md)  
[Index](../RE-EUPHORIA.md) · Next: [17 — Sysvars, Dialog & Window](17-sysvars-dialog-window.md) →
