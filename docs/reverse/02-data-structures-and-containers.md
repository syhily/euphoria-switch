# Runtime Data Structures and Script Containers (Volume 02)

Task context (`ctx`), layer/image objects, `YSVR`/`YSLB` records, character case tables, and `YSTB`/`YSTL`
containers and prebinding.

← Previous: [01 — Evidence & Address Map](01-evidence-and-address-map.md)  
[Index](../RE-EUPHORIA.md) · Next: [03 — Command Schema & Tables](03-command-schema.md) →

## Contents

- [§2 Data structures](#2-data-structures-s-u-c)
- [§2.1 Task context (ctx)](#21-task-context-ctx-s-u-c)
- [§2.2 Layer node and image object](#22-layer-node-and-image-object-s)
- [§2.3 Variable (YSVR) and label (YSLB) records](#23-variable-ysvr-and-label-yslb-records-s)
- [§3.3 Script, variable, and label containers](#33-script-variable-and-label-containers-s-c)

## 2. Data structures [S, U, C]

### 2.1 Task context (`ctx`) [S, U, C]

Offsets below are identical in SDK and game unless a table cell states otherwise (`[S]` verified in
instruction displacements; GOSUB/`RETURN` parameter slots also confirmed by Unicorn vectors
`flow_command_vectors.json` `gosub_typed_params` / `gosub_positional_params_up_to_ten` and
`return_rint1`). Depth convention: `D` is a **1-based nesting depth** (`ctx` byte holds `D`, the slot
index inside 64-entry arrays is `D − 1`, and array-element byte offsets below write that `D − 1`
explicitly). For GOSUB arguments and RETURN results, `pos` is the **position index `1..10`** within
one typed group (not a raw keyword index).

| Offset | Type | Meaning `[S]` |
| --- | --- | --- |
| `+0x00` / `+0x04` | i64 / u32 | Per-task timestamp (`lo` dword compared at `0x404283` against frame timestamp `[0x7e0158]` SDK / game paired; `+0x04` high dword) |
| `+0x08` | u8 | Error/context latch: nonzero makes `RETURN` without a GOSUB frame report `0x18bb4` (`101300`) instead of unlinking the task (`0x444cc5` region; `return_without_frame` `[U]`). Also gates window creation (`0x45e66a` region) |
| `+0x09` | u8 | Blocked on text click-wait (set to `1` by `RETURNCODE` at `0x444d9a`; scheduler tests it at `0x4042a4` and skips dispatch while nonzero; cleared by text step `0x4046c9`) |
| `+0x0a` | u8 | IF nesting depth (`0`…`64`; `IF` increments then checks `>= 64` (`0x43e816`) reporting `0x18ce0` (`101600`) overflow) |
| `+0x0b + (D − 1)` | u8 | Loop-depth snapshot of IF level `D` (`IF` writes `ctx[0x550]` at `[ctx + 0x0b + old_if_depth]` `0x43e7ee`; `IFBREAK`/`IFCONTINUE`/`LOOPBREAK` restore loop depth via `[ctx + depth_new + base]` equivalents — see §6.1 exact addresses) |
| `+0x4c + 4*(D − 1)` | u32 | `if_pc` of IF level `D` (`IF` writes at `0x43e7d9` using pre-increment old IF depth, and `IFCONTINUE` reads `[ctx + 4*d + 0x48]` = `+0x4c + 4*(d − 1)` `0x43e98c`) |
| `+0x14c + 4*(D − 1)` | u32 | `endif_pc` of IF level `D` (`IF` writes `[ebx+0x1c]` of window array at `[ctx + 4*old_if_depth + 0x14c]` `0x43e7ff`; `IFEND` decrements depth then clears `[ctx + 4*new_depth + 0x14c]` `0x43e9e1`; `IFBLEND` reads `[ctx + 4*depth + 0x148]` = same slot for `depth` `0x43e88e`) |
| `+0x24c` | u8 | Byte immediately before GOSUB depth `+0x24d`. Within `ctx`, a continuous linear disassembly of the entire `.text` section found exactly two non-stack memory instructions with displacement `+0x24c` (and zero non-stack multi-byte accesses starting at another displacement that span `0x24c`): written by `DESER` (`0x448d80` SDK / `0x449f20` game; `mov byte ptr [esi + 0x24c], bl` at `0x448f48` SDK / `0x44a0e8` game) and read by `SER` (`0x44a77c` SDK / `0x44bad0` game; `movzx edx, byte ptr [esi + 0x24c]` at `0x44a988` SDK / `0x44bcdc` game), so it round-trips verbatim in the `SCRIPTPOS` snapshot (§15.6.2, `[S, U]`). Other `+0x24c` displacements in `.text` belong to other struct types (e.g. `0x4b38c8`), not `ctx`. Task `ctx` is allocated and zero-filled for `0x8030` bytes by `0x45c728` (SDK) / `0x45e918` (game) via `0x403230` / `0x4032d4` (calls `zerofill` through `[0x5B3480]` / `[0x5B4480]`), so `+0x24c` starts at `0`. Indirect writes via neighboring-array overruns or bulk block copies are not excluded (§15.6.2). |
| `+0x24d` | u8 | GOSUB frame depth byte. `GOSUB` reads it with `movsx ecx, byte [ctx+0x24d]` (`0x43dde9` SDK / `0x43eac5` game, signed `pre_D = int8(byte)`) before any parameter-slot or frame-array write: `pre_D == 63` is rejected by `pre_D + 1 == 0x40` (`je` at `0x43ddf6` SDK / `0x43ead2` game) reporting `0x18ce0` (`101600`) and returns `-1` with **zero `ctx` writes** (`[U]` both builds, §6.1). For `pre_D` `0`…`62`, `GOSUB` pushes frame index `pre_D` and increments this byte to `pre_D + 1`. Independently of `GOSUB`, `TASK[SCRIPTPOS=...]` (`kw` index `35`, §15.6.2) writes any raw byte `0`…`255` directly to `ctx+0x24d` via `DESER` without a depth check (`[U]` both builds). Full `GOSUB` `pre_D` `0`…`255` boundary table (including `64`…`255`): §15.6.2. |
| `+0x24e + (D − 1)`, `+0x28e + (D − 1)` | u8 | 64-entry `u8` arrays `if_snap` (`+0x24e`…`+0x28d`, IF depth at GOSUB frame `D`) and `loop_snap` (`+0x28e`…`+0x2cd`, LOOP depth at GOSUB frame `D`), with **no padding** between them; `+0x2ce`…`+0x2cf` are 2 alignment-padding bytes before the 4-aligned `u32` `ret_pc` array. `GOSUB` stores `if_snap` at `0x43e129` SDK / `0x43ee05` game and `loop_snap` at `0x43e13d` / `0x43ee19` (`gosub_no_params` `[U]` records `if_snapshot` `3`, `loop_snapshot` `4`). At `GOSUB` `pre_D = 64`, `if_snap[64]` lands on `+0x28e` and `loop_snap[64]` on `+0x2ce` (§15.6.2). |
| `+0x2d0 + 4*(D − 1)` / `+0x3d0 + 2*(D − 1)` / `+0x450 + 4*(D − 1)` | u32 / u16 / u32 | Three contiguous 64-slot arrays with **no padding** between them: `ret_pc` (`+0x2d0`…`+0x3cf`, `u32`), `ret_script` (`+0x3d0`…`+0x44f`, `u16`), and source-line `line` (`+0x450`…`+0x54f`, `u32`). `GOSUB` step (5) stores: `ret_pc = [0x7e04d8] + 1` (`[0x7e04d8]` SDK / `[0x7e4488]` game is the current instruction index global, loaded at `0x43e0e2` and incremented by `inc eax` at `0x43e0e7` SDK / `0x43edc3` game → `u32` store `0x43e0e8` / `0x43edc4`, e.g. `0x101` for instruction `0x100`); `ret_script = word [ctx+0x8028]` (`0x43e0fc` / `0x43edd8`); `line = [ctx+0x8024][pc_global]` using the **unincremented** `[0x7e04d8]` reloaded at `0x43e10a` (store `0x43e119` SDK / `0x43edf5` game). `gosub_no_params` `[U]` (`pc_global = 0x100`) records `return_pc = 257` (`0x101`), `return_script = 2`, `line = 123`. `DESER` writes `ret_pc` and `ret_script` and never writes `line` directly (§15.6.2). |
| `+0x550` | u8 | LOOP nesting depth (`0`…`64`; `LOOP` checks incremented depth `>= 64` at `0x44045e` → `0x18ce0`) |
| `+0x551 + (D − 1)` | u8 | IF-depth snapshot of LOOP level `D` (`LOOP` writes `ctx[0xa]` at `0x4403cc`; `LOOPEND` on continue restores `ctx[0xa]` from `[ctx + loop_depth + 0x550]` at `0x4406d9` for current loop level `loop_depth`) |
| `+0x594 + 4*(D − 1)` / `+0x694 + 4*(D − 1)` | u32 | Body `pc` (`LOOP pc + 1` in file instruction indices, `0x4403ad` `inc ebx` → stored at `0x4403b5`) / `exit_pc` (`LOOPEND` instruction index taken from argument window 1's `len` field via `len_arr[2]`, stored at `0x44040e` — see §3.1 note on compiler windows) of LOOP level `D`. In-loop instructions read these slots as `[ctx + 4*D + 0x590]` and `[ctx + 4*D + 0x690]` (`LOOPEND` `0x4406cc`/`0x4406cc`, `LOOPBREAK` `0x440526`), which are the exact same addresses (`0x590 + 4*D = 0x594 + 4*(D−1)`). |
| `+0x798 + 8*(D − 1)` / `+0x998 + 8*(D − 1)` | i64 | Counter (`1` on entry with nonzero `limit`, `0` when `limit == 0`) / limit (`SET` value evaluated via `evaluator[type_arr[1]]`, stored at `0x44043f`). `LOOPEND` reads limit at `[ctx + 8*loop_depth + 0x990]` (`0x440639`) and counter at `[ctx + 8*loop_depth + 0x790]` (`0x440655`), which equal `+0x998 + 8*(D − 1)` and `+0x798 + 8*(D − 1)` for `D = loop_depth`. |
| **GOSUB argument slots** (`pre_D` = `movsx` signed `int8` value of byte `ctx+0x24d` loaded into `ecx` at `0x43dde9` SDK / `0x43eac5` game; `D_new = pre_D + 1` signed from `lea edi, [ecx+1]` at `0x43ddf0`/`0x43eacc`; `pre_D` saved to `[esp+0xc]` at `0x43de63`/`0x43eb3f`, `11*D_new` saved to `[esp+8]` at `0x43de48`–`0x43de5b` / `0x43eb24`–`0x43eb37`; `pos` = position `1`…`10` held in loop register `ebp`) | | Destination offsets below are relative to `ctx` and depend **only on `pos` and `D_new`** — never on the value stored in `kw_table`. `kw_table` is `0x660ca0` SDK / `0x662a40` game; Group tests in main pass: `kw_table[pos]` at `0x43de67`, `kw_table[10 + pos]` at `0x43debf`, `kw_table[20 + pos]` at `0x43dece` (omit branch entry `0x43df1e`). decoder stores each supplied keyword's 1-based argument position `bl` (`1`…`argc`) into `byte [kw_table + kw]` (`0x41ffde`, §6.1). In `GOSUB` step (3), that byte value `kw_table[kw]` is used as the **argument-array index**: `PINT` reads `arg_int[kw_table[pos]]` (i64 at `0x660280 + 8*kw_table[pos]` SDK / `0x662020` game); `PSTR` reads `arg_str[kw_table[20+pos]]` (pointer at `0x660b00 + 4*kw_table[20+pos]` SDK / `0x6628a0` game); `PFLT` evaluates expression index `idx = kw_table[10 + pos]` via `call [0x7e064c]` (`0x43df90`–`0x43df9e` SDK: pushes `len_arr[idx]` at `[0x65fda0 + 4*idx]` and `expr_ptr[idx]` at `[0x660960 + 4*idx]`) / `call [0x7e4600]` (game `0x43ec6c`–`0x43ec7a`: pushes `[0x661b40 + 4*idx]` and `[0x662700 + 4*idx]`) returning `double` in `st0` (verified `[U]` on both builds with `kw_table[kw]` set to values different from `pos`: value sources followed `kw_table` values while destination offsets followed `pos`). Positions `pos = 1`…`10` are all written on every `pre_D != 63` entry, in one of two ways (§6.1 exact branch trace): normal path (main pass `pos = 1`…`k` then tail-clear pass `pos = k+1`…`10`, or main pass `pos = 1`…`10` when `k = 10`/no keywords), or the `argc_byte == 1 && kw_table[0] != 0` path (`argc_byte` = `[0x7e04dc]`/`[0x7e448c]`) which skips main pass and tail-clears all `pos = 1`…`10` (`0x43e1fc`–`0x43e201` → `0x43dfee` SDK / `0x43eed8`–`0x43eedd` → `0x43ecca` game). Formulas verified with 0 mismatches on real machine-code store traces on both builds across all 255 non-`63` `pre_D` × `pos` `1`…`10` in each group-supply scenario and in the tail-only scenario (12,750 TAIL stores/build) and randomized `kw_table` indices. At negative or overlapping `D_new`, final memory follows the exact store order (main pass `pos` ascending then tail pass ascending, or tail `1`…`10` alone). |
| `+0xba0 + 88*D_new + 8*pos` | i64 | `PINT` slot (frame stride `88` bytes, position stride `8` bytes): written with `arg_int[kw_table[pos]]` (`eax`/`ecx` loaded at `0x43de92`/`0x43de99` from `[kw_table[pos]*8 + 0x660280]`/`+0x660284`, stored by `0x43dea0`/`0x43dea7` SDK or `0x43eb7c`/`0x43eb83` game, base `edx` computed at `0x43de78`–`0x43de90`) when `kw_table[pos] != 0`. Zeroed in both dwords when omitted inside main pass (`0x43df3f`/`0x43df46` SDK, `0x43ec1b`/`0x43ec22` game) or inside tail pass (`0x43e03c`/`0x43e043` SDK, `0x43ed18`/`0x43ed1f` game). Example: `D_new=1, pos=1` → `ctx+0xc00` (`gosub_typed_params` `[U]` records `pint1` = `291` at position `1`). |
| `+0x21a0 + 88*D_new + 8*pos` | f64 | `PFLT` slot: written via `fstp qword ptr [edx + ebp*8 + 0x21a0]` (`0x43dfc7` SDK / `0x43eca3` game) when `kw_table[pos] == 0` and `kw_table[10 + pos] != 0`. Zeroed in both dwords when all three groups are omitted at `pos` in main pass (`0x43df4d`/`0x43df54` SDK, `0x43ec29`/`0x43ec30` game) or tail pass (`0x43e04a`/`0x43e051` SDK, `0x43ed26`/`0x43ed2d` game). Example: `D_new=1, pos=2` → `+0x2208`. |
| `+0x37a0 + 44*D_new + 4*pos` | char* | `PSTR` string buffer pointer slot (frame stride `44` bytes, position stride `4` bytes; slot address formed by `lea eax, [esi + ebx + 0x37a0]` at `0x43def5` SDK / `0x43ebd1` game with `ebx = 4*pos`): supplied only when `kw_table[pos] == 0`, `kw_table[10 + pos] == 0`, and `kw_table[20 + pos] != 0` (`0x43dece`–`0x43ded7`), copying `arg_str[kw_table[20 + pos]]` via helper `0x43e234` (SDK) / `0x43ef10` (game, `call` at `0x43df03` / `0x43ebdf`) and setting present flag `1`. Helper `0x43e234` behavior on slot pointer `p = [eax]` and source `s = edx`: if `p != NULL` and `s != NULL`, keeps/reallocs `p` (`realloc` `0x45f4c8` when existing buffer length + 1 < source length + 1, i.e. `strlen(p)+1 < strlen(s)+1` at `0x43e274` `jge`) and `memcpy`s `s`; if `p != NULL` and `s == NULL`, writes `byte [p] = 0` (`0x43e29b`); if `p == NULL` and `s != NULL`, allocates via `0x45f17c`, stores new pointer to `[eax]`, and copies; if both NULL, leaves slot untouched (`0x43e2a7` `je 0x43e295`). When all three groups are omitted at `pos`, handler reads pointer slot (`0x43df6f` SDK / `0x43ec4b` game) and writes `byte [p] = 0` if `p != NULL` (`0x43df7a` / `0x43ec56`), **leaving the pointer slot value itself unchanged** (tail pass identical logic at `0x43e05b`–`0x43e066` / `0x43ed37`–`0x43ed42`); in overlapping `D_new` ranges that slot memory can be overwritten by another position's store in the same pass. |
| `+0x7a7c + 11*D_new + pos` | u8 | Presence flag byte for position `pos` (frame stride `11` bytes, position stride `1` byte; base `ctx + [esp+8]` where `[esp+8] = 11*D_new`): set to `1` when any group supplies `pos` (`PINT` `0x43deb2`/`0x43eb8e`, `PFLT` `0x43dfd2`/`0x43ecae`, `PSTR` `0x43df11`/`0x43ebed`), set to `0` when omitted in main pass (`0x43df86` SDK / `0x43ec62` game) or tail pass (`0x43e073` SDK / `0x43ed4f` game, after zeroing `PINT`/`PFLT` dwords and clearing `[PSTR_ptr]` first byte at that `pos`). `gosub_typed_params` `[U]` records flags `0x7a88`…`0x7a8a` = `[1, 1, 1]` for `D_new = 1, pos = 1`…`3`. |
| **RETURN receiver slots** (`post_D` = GOSUB depth *after* `RETURN` decrements it, `0`…`63`; `pos` = `1`…`10`) | | `RETURN` decrements `ctx[0x24d]` at `0x444bdb`–`0x444be3`, then uses `post_D` in the receive-slot bases below (`0x444b8e` etc.). Slots `pos` beyond supplied receivers are zeroed (`0x444b68`–`0x444bd9`). |
| `+0x42a0 + 88*post_D + 8*pos` | i64 | `RINT` receiver value (`pre_D=1 → post_D=0, pos=1` → `0x42a8`, verified by `return_rint1` `f.q64(CTX + 0x42A8)` `[U]`; `post_D=1, pos=1` → `0x4300`). Store instruction `0x444a1e`. |
| `+0x58a0 + 88*post_D + 8*pos` | f64 | `RFLT` receiver double (`store` `0x444b45` for supplied, `0x444abb` for RSTR conversion clear). |
| `+0x6ea0 + 44*post_D + 4*pos` | char* | `RSTR` receiver string buffer pointer (stride 4 per position; `store` `0x444aed` clears previous buffer first byte to NUL if non-null). |
| `+0x7d3c + 11*post_D + pos` | u8 | Receiver type/present flag (`1` for supplied `RINT`/`RFLT`/`RSTR`, `0` for cleared slots; `return_rint1` checks `CTX + 0x7D3D` `[U]`). |
| `+0x7ffc` / `+0x8000` | u32 / u32 | Written by `RETURNCODE` from the first argument window's first dword (`window[0][0..4]` → `+0x7ffc` at `0x444ce8`) and second dword (`len` field, `window[0][4..8]` → `+0x8000` at `0x444cf4`). Read by `TASKINFO[TEXTLINE]` (kw 12) → `+0x7ffc` (`0x44a1db` → `0x44a37f`) and `TASKINFO[NEXTVOICE]` (kw 13) → `+0x8000` (`0x44a1ea` → `0x44a355`), returned as integers to `LET` (`0x44d3c8`). `[C]` across all 34,034 `RETURNCODE` instructions: `argc=1` and `type=0` on 100% of sites; the `+0x8000` dword is `0` (24,205) or `1` (9,829). Also `+0x7ffc` is written by `TASK` state restore `0x448d80` (`0x4493dc`). |
| `+0x8004` / `+0x8005` | u8 | Task enable flags (`0x40424c`/`0x404253`: scheduler skips task if either is `0`); initialized to `1` by task-context constructor `0x45c745`–`0x45c74b`. |
| `+0x8008` / `+0x800c` | u32 | `WAIT` frame counter and deadline (`timeGetTime + TIME`); decremented/polled by scheduler at `0x4042b0`–`0x4042fb` (§5). |
| `+0x8010` | u32 | Next instruction index (`ctx->pc`). Scheduler pre-increments (`ctx->pc = edi + 1` with current instruction `edi` also written to `[0x7e04d8]` at `0x404337`–`0x404346` and `0x4043a6`–`0x4043bb`) **before** calling the handler. |
| `+0x8014` | ptr | Pointer to 8-byte **dual per-PC handler-table descriptor**: `group[0]` = mode-0 `u32*` array (prebound to message-pump wrapper `0x451508` / `0x452d40`), `group[1]` = mode-1 `u32*` array (prebound to the static handler table indexed by `opcode`). Scheduler selects `[group + 4*flag]` with `flag = byte[0x596700] \| (byte[0x7e0288] == 0)` (`0x40434c`–`0x40436f` SDK; `0x4043fc`–`0x40441f` game) and calls `array[pc_index]`. Default initial bytes make `flag = 1` → normal command handlers run (`[S]` + loader Unicorn `[U]`). |
| `+0x8018` / `+0x801c` | ptr | `argc`: `u8` per instruction (`[ptr + pc]`) / `args`: `u32*` per instruction pointing to that instruction's `argc` 12-byte argument windows (`[ptr + 4*pc]`, each window `{kw u8 @0, pad u8 @1, type u8 @2, op u8 @3, len u32 @4, off u32 @8}`). |
| `+0x8020` / `+0x8024` | ptr | Expression byte pool base (`expr_pool + off` windows) / source line-number `u32` table (`[ptr + 4*pc]`). |
| `+0x8028` | u16 | Current script id (`script_no`; `GO`/`GOSUB`/`RETURN` compare old vs new and reload `+0x8014..+0x8024` via script loader `0x4495bd` when changed, e.g. `0x444c0c`–`0x444c5b`). |

**Loaded script descriptor** (`script_table[script_no]`, allocated `0x18` bytes at `0x4495e8`, fields copied into `ctx`
on script switch at `0x444c28`–`0x444c5b` and boot `0x45c560`–`0x45c593`):

| Script descriptor offset | Size | Contents |
| --- | --- | --- |
| `+0x00` | u32 | Instruction count (`header.count`, `[esi+8]`) |
| `+0x04` | ptr | `group` pointer: 8-byte pair of `u32[count]` handler arrays (`group[0]` mode-0 = `0x451508`/game `0x452d40`; `group[1]` mode-1 = static handler table indexed by `opcode`, prebound at `0x449855`/`0x44986d`/`0x449874` SDK and `0x44ab0f`/`0x44ab25`/`0x44ab2c` game) |
| `+0x08` | ptr | `argc` byte array (`count` bytes; `[buf+0x21 + 4*pc]` after XOR decryption → `argc` at `0x449884`) |
| `+0x0c` | ptr | `u32[count]` per-instruction pointers into argument-window region B (`ptr[pc]` advances by `12 * window1.argc` per instruction — specifically `12 * byte[regionA + 4*pc + 1]` at `0x449787`–`0x449790`) |
| `+0x10` | ptr | Start of decrypted region C (expression byte pool, `buf + 0x20 + s1 + s2`, computed at `0x44967b`/`0x449685`), copied to `ctx+0x8020` |
| `+0x14` | ptr | Start of decrypted region D (`u32[count]` source line numbers, `buf + 0x20 + s1 + s2 + s3`, computed at `0x449688`/`0x44968f`), copied to `ctx+0x8024` |

Here `s1..s4` are the header `u32` size fields at `+0x0c/+0x10/+0x14/+0x18` (`[esi+0xc]`, `[esi+0x10]`, `[esi+0x14]`,
`[esi+0x18]`). Loader allocation and pointer setup are at `0x44975f`–`0x44978e` (`desc+0xc` pointer array),
`0x4497a1`–`0x4497fd` (`desc+0x04` dual table and `desc+0x08` `argc` array). Unicorn runs of the real script loader on
`yst00000.ybn` (`[U]` both builds) confirmed `desc+0x10` offset from buffer base = `0x20 + s1 + s2`, `desc+0x14` first
four `u32` values `9, 10, 11, 12` (source line numbers), `arr1[pc]` equal to the static handler
table entry for `A[pc].opcode` with 0
mismatches, and `argc` byte array matching region A byte 1 with 0 mismatches (3,586 instructions).

**Argument windows and compiler-prepared control-flow targets `[S, C]`.** A decoded window is 12 bytes
`{kw u8, pad u8, type u8, op u8, len u32, off u32}` (decoder reads `word [p+2] & 0xff` as `type` at
`0x41ffa7`, `byte [p+3]` as `op` at `0x41ffbc`, `u32 [p+4]` as `len` at `0x41ffc7`, `u32 [p+8]` as `off`
at `0x41ffd1`). In control-flow instructions the compiler stores target instruction indices in the
`len` field of reserved trailing windows, which handlers read directly without running the
evaluator on them: `IF` (`0x43e7c0`) reads `if_pc` from its own instruction index (`[0x7e04d8]`),
`else_pc` from **window 1's `len` at `[args[pc] + 0x10]`** (`0x43e83a`), and `endif_pc` from **window 2's
`len` at `[args[pc] + 0x1c]`** (`0x43e7fc`). `ELSE` (`0x439418`) evaluates window 0 and on false jumps
to **window 1's `len`** (copied to `len_arr[1]` at `0x439469` and read back from `[0x65fda4]` at
`0x43948a`), or current `endif_pc` if that value is `0`. `LOOP` (`0x440384`) evaluates **window 0**
(slot 1 `type`/`off`/`len`) as `limit` and reads **window 1's `len`** (`len_arr[2]` at `0x65fda8`,
`0x4403d3`) as `exit_pc`. In compiled `LOOP` instructions (`[C]` all 110 `LOOP` instructions in
`yst00000.ybn` have `argc=2`, `window[0]` has `type=1`/`len=6` variable-ref or literal expression,
`window[1]` has `type=0, len = matching LOOPEND instruction index`, verified `pc=212` → `exit_pc=224`
where opcode is `44` = `LOOPEND`).

### 2.2 Layer node and image object `[S]`

Layer node (`0x38` bytes, offsets identical in both builds; `0x38` allocated at `0x45c6b4` SDK):
`+0x00` first child, `+0x0c` next sibling, `+0x10` parent, `+0x14` `char*` name (`malloc(0x105)` at
`0x45c6c2`–`0x45c6cd`), `+0x1c` name hash, `+0x28`/`+0x2c` signed 64-bit Z key (node field, outside image
object), `+0x30` layer-set (group) flag, `+0x34` pointer to image object (`0x600` bytes, refcounted).

Image object (`0x600` bytes). Constructor `0x45c7d4` (SDK) / `0x45e9c4` (game) zero-allocates `0x600`
bytes and sets: live `E = 1` (`+0x81` SDK / `+0x89` game), live `A = 0x100` (`+0x78` word SDK / `+0x80`
word game), `w = h = 1` (`+0x70/+0x74` dword SDK / `+0x78/+0x7c` dword game), `T` (`+0x7a` word) `= 0x100`
(`+0x82` word game), `+0x1ec = 0x80`, `+0x1f0 = 0x808080`, `flag7e = 0` (`+0x7e` SDK / `+0x86` game),
and `char*` pointers at `+0x4c` and `+0x1f8` each pointing to a freshly `malloc(0x105)` zero-terminated
string (they are **pointer fields, not inline arrays**; `CGEND` `free`s both via the pointers at
`0x4375a3`/`0x4375bb`).

Game build shifts offsets from `X` through live `E` by **+8 bytes** relative to SDK (except fields
after that block such as `+0x1ec`, `+0x1f0`, `+0x1f8`, which do not shift — note `+0x1ec/+0x1f0` are at
identical addresses in both ctors `0x45c808`/`0x45e9fe`). Pixel pointer, `REMALLOC`, and dirty-rect
fields stay at identical offsets:

| Field | SDK | Game | Type / width `[S]` and notes |
| --- | --- | --- | --- |
| Selected / current-TEXT flags | `+0x00` / `+0x01` | `+0x00` / `+0x01` | `u8` bytes. `TEXT[ID=…]` sets new layer `+0x01 = 1` (`0x44b306`) and clears previous text layer's `+0x01` (`0x44b21a`); `CGEND` clears `+0x01` (`0x437539`) |
| Dirty fields | `+0x04` counter, `+0x28/+0x30/+0x38/+0x40` rect (four `i64`), `+0x48` valid byte, `+0x4a` subtree byte | Same | §8.1 (`render_dirty_vectors.json` `[U]`) |
| File name / mask name pointers | `+0x4c` / `+0x1f8` | `+0x4c` / `+0x1f8` | `char*` (`malloc(0x105)` buffers, identical offset in both builds) |
| Reference count (`u64`) | `+0x50` | `+0x50` | Incremented by `1` at creation/alias attach (`0x45c854`–`0x45c858`); decremented on `CGEND` (`0x437563`–`0x43756c`) |
| `X` / `Y` (`i64`) | `+0x60` / `+0x68` | `+0x68` / `+0x70` | Game `+8` |
| `w` / `h` (`i32`) | `+0x70` / `+0x74` | `+0x78` / `+0x7c` | Game `+8` (`w`/`h` dwords at `0x45c7fe`/`0x45e9f1`) |
| Live alpha `A` (`u16`, `0x100` = 256) | `+0x78` | `+0x80` | Word store `0x426cd9` / game `0x42679c` |
| Mask-transition progress `T` (`u16`) | `+0x7a` | `+0x82` | Written by `CG` kw `33 T` (`0x420b44` reads `kw_table[0x21]` = kw 33 `T`, `mov word [ebp+0x7a], dx` at `0x420b99`; game `word [ebp+0x82]` at `0x421086`). Constructor default `0x100`. |
| Mask-transition softness `TA` (`u16`, signed read `movsx` at `0x420bb8`) | `+0x7c` | `+0x84` | Written by `CG` kw `35 TA` (`0x420ba6` reads `kw_table[0x23]` = kw 35 `TA`, `mov word [ebp+0x7c], si` at `0x420bcf`; game `word [ebp+0x84]` at `0x4210c2`) |
| `flag7e` transparency flag / `MODE` byte | `+0x7e` / `+0x7f` | `+0x86` / `+0x87` | `u8` bytes (`MODE` kw 36 = `kw_table[0x24]` store `mov byte [ebp+0x7f], dl` at `0x420c06` SDK / `0x4210ff` game) |
| Live `E` byte | `+0x81` | `+0x89` | `u8` (ctor `0x45c7ef`/`0x45e9df`, flush write `0x426ca5`/`0x426765`) |
| Pending E value (`u8`) / pending E flag | `+0x82` / `+0x83` | `+0x8a` / `+0x8b` | Written by `CG` kw 1 `E` (`kw_table[1]` = `0x660ca1`, store `0x4206ec`/`0x4206de` SDK; game `0x420bd3`/`0x420bc5`) |
| Pending A value (`u16`) / pending A flag | `+0x84` / `+0x86` | `+0x8c` / `+0x8e` | Written by `CG` kw 2 `A` via value compound helper `0x4217e0`/`0x421d9c` (`word` store at `0x420749` SDK / `0x420c33` game; flags set at `0x4206fd` SDK / `0x420be4` game) |
| Pixel buffer pointer (BGRA, row stride `w*4` bytes) | `+0x90` | `+0x90` | Same in both builds |
| `REMALLOC` flag | `+0x99` | `+0x99` | `u8`; written only by `CG[REMALLOC]` (`kw_table[0x1c]` = kw 28, store `0x42121f` SDK / `0x42171b` game) |

Window struct fields used by `WINDOW`/`WINDOWINFO`/`CGINFO` (`win+0x0c` client width, `+0x10` client
height, `+0x14` A, `+0x18` E, `+0x1d` caption C-string buffer, `+0x2ac`/`+0x2b0` cursor X/Y, `+0x2b6`/
`+0x2b7`/`+0x2b8` mouse move/click/wheel, `+0x2b9` cursor state byte) are at identical offsets in both
builds (`[S]`: in `WINDOW` handler `0x44e4f0`, `A` keyword `kw = 2` store is `0x44eba0` `mov dword ptr [ecx + 0x14],
edx` and `E` keyword `kw = 3` store is `0x44ebee` `mov byte ptr [ebp + 0x18], al`; §15.9). Engine scene buffers are
CPU memory; the device-to-surface readback call in startup self-test `0x40f00c` (`0x40f05c` calling
device vtable `+0x80`) is the only display self-test path touching it, not normal `CG`/`SAVE`/`CGINFO`.

### 2.3 Variable (`YSVR`) and label (`YSLB`) records `[S]`

Both schemas are fixed binary layouts read directly by engine loaders (`ysv` loader `0x449a58` SDK /
`0x44adac` game; `ysl` loader `0x455260` SDK / `0x457400` region game starting from entry containing
`0x4574ab`):

**`YSVR` (`ysbin/ysv.ybn`):**

- Header: `"YSVR"` (4 B), `version u32` (`474`), `count u16` (`+8` = **2,662**), records start at **`0x0a`** (`0x449a67`
  reads `movzx edx, word [esi+8]`; `0x449a6f add esi, 0xa`). The engine loader hardcodes a fixed **7-byte record
  header** — there is no runtime branch on a "with-flag" layout (`uc_ysv.py` probes two layouts for robustness, but this
  file parses with the 7-byte no-flag layout).

Exact 7-byte header layout read by `0x449a9d`–`0x449b3e` (SDK) and `0x44adf1`–`0x44ae8f` (game), relative to record
start `r`: `+0` `kind u8` (`byte [r]`), `+1` `file_id u16` (`word [r+1]` loaded at `0x449aa3` into `ecx` and compared
with requested `script_id` at `0x449ab3`), `+3` `slot u16` (`word [r+3]` read via `word [edx+2]` with `edx = r+1` at
`0x449ac6`, bounds-checked against `[[0x7e04d0]]` slot limit at `0x449aca` → error `0xdbbe6` (`900070`) when `slot >=
slot_limit`), `+5` `type u8` (`byte [r+5]` at `0x449b23` / `0x449ada`), `+6` `ndims u8` (`byte [r+6]` at `0x449b34` /
`0x449ade`). Record cursor `esi` advances by `4` (`r+3 + 4 = r+7`) past header after `kind`/`file_id` reads
(`0x449b3b`), so `ndims × u32` dimension sizes start at `r+7` (`0x449b4f`–`0x449b67`); numeric/string initializer
payload follows immediately after `4*ndims` dimension bytes (`0x449ae2`–`0x449b0c` computes skip stride for skipped
records: `esi + 4*ndims + 4` plus `8` for types `1`/`2` or `2 + u16_len` for type `3`, `0` extra for type `0` or `>3`).

Loader selection logic (`eax` input parameter to `0x449a58` moved into `edi` at `0x449a5f`):

- When `eax == -1` (`0xffffffff`, boot call at `0x45c3e1`): `cmp ebx, -1; je 0x449c22` → tests `kind == 1` (`cmp ebp,
  1`) and declares those records (`mov ebp, 1` → flag `ebp = 1` means *process this
  declaration*). This declares all **1,192** `kind=1` records (whose `file_id` is `0` in the file and
  ignored in this branch).
- When called per script from script loader (`eax = script_id` at `0x4498b8` → `ebx = script_id`):
  `cmp ebx, ecx` (`script_id == file_id` at `0x449ab3`) and `cmp ebp, 2` (`kind == 2` at `0x449ab7`)
  required to declare; otherwise it skips allocation and only advances `esi` past the record
  (`0x449ada`–`0x449bf9`).
- **`type` field values** (`byte [desc+0]` written from record `type`, `0x449b27`):
  - `1` = integer (`i64` initializer: 8 bytes after dims; `0x449bdd` calls `0x45aeb4` passing two stack
    dwords `[esi]`/`[esi+4]` and fills the whole array's elements with that `i64` value — `0x45af48`
    loop stores the same `ebp:ecx` qword to `[data + index*8]` up to element count, confirming "a
    single scalar initializer fills every array element").
  - `2` = float (`f64` initializer: 8 bytes after dims; `0x449b79` calls `0x45add8`).
  - `3` = string (`u16` byte length followed by payload bytes, `0x449b9c`–`0x449ba5`; payload passed to string evaluator
    slot `[0x7e0678]` SDK / `[0x7e462c]` game at `0x449bb0` and stored via `0x45ac2c`; `uc_task_loop._ysv_init_value`
    `[P]` also unwraps leading `0x4d` quoted-string packets and evaluates dynamic packets through `TagHarness`).
  - `0` (not handled by the `cmp 1 / cmp 2 / cmp 3` chain: falls straight through to `inc edi` at
    `0x449bf9` after advancing `esi` past `4 + 4*ndims` bytes without allocating/initializing values):
    `ysv.ybn` has **474** `type=0` records, all with `kind=1`, `ndims=0`, occupying `slot` values
    **526…999** exactly once each (slots `0..525` have `type` `1`/`2`/`3`, slots `526..999` are the 474
    `type=0` records, `kind=1` slots `1000..1191` are 192 further global declarations with types
    `1/2/3`, and `kind=2` records occupy `slot` range `1192` upward with max `5008`). `kind=3` never
    appears in this file (loader's `kind` checks only test `1` and `2`; `uc_ysv.py` also accepts `kind`
    `1/2/3` and `type` `0/1/2/3` when parsing).

**`YSLB` (`ysbin/ysl.ybn`) `[S]`:**

- Header: `"YSLB"`, `version u32` (`474`), `count u32` (`+8` = **3,222**); then `0x400`-byte block of 256
  `u32` hash-bucket metadata copied to `0x789340` (SDK `0x4552e8`–`0x4552fe`, with entry `[0]` forced to
  `0` at `0x4552fe`) / `0x78b0e0` (game `0x457503`–`0x457516`). Record stream starts at `0x0c + 0x400 = 0x40c` (`lea
  ebp, [edi + 0xc]` at `0x455298` then `0x400` bytes consumed by hash loop).
- Each record on disk (`0x45531a`–`0x45538d`): `{u8 name_len, name bytes (not NUL-terminated on disk), u32 hash, u32 pc,
  u16 script_id, u8 base_if, u8 base_loop}` (length `1 + name_len + 12` bytes).
- In-memory label record allocated by loader is `0x10` bytes (`push 0x10` calloc `0x4552ba`): `+0x00`
  `char*` name (copied `name_len` bytes into `malloc(name_len + 1)`), `+0x04` hash (`0x45535a`), `+0x08`
  target `pc` (`0x455368`), `+0x0c` `script_id` `u16` (`0x455373`), `+0x0e` `base_if` `u8` (`0x45537f`),
  `+0x0f` `base_loop` `u8` (`0x45538a`). The `count` pointers to these records are stored in an array at `[0x7e073c]`
  (SDK) / `[0x7e46f0]` (game), indexed sequentially `0..count-1` (`0x455329`–`0x455332` writes `ptr_array[i]` with `i =
  0..count-1`). Label lookup `0x4499c4` (SDK) / `0x44ad18` (game) hashes the target name via `0x454c84`, uses top byte
  `hash >> 24` to index the 256-entry `u32` metadata array (`0x789340` SDK / `0x78b0e0` game — holds per-bucket start
  offsets from the YSLB header, with entry `0` set to `0` by the loader) as lower bound and `[0x7e0738]` (SDK) /
  `[0x7e46ec]` (game) (`count`) as upper bound, scanning sequentially and comparing `record->hash` and
  `strcmp(record->name, target)`.

Exact byte-walk closure (`[S]`): `ysv.ybn` walks to byte **37,647** = file size, and `ysl.ybn`
(`0x400`-byte bucket block followed by `3,222` records of `13 + name_len` bytes from `0x40c`) walks
to byte **`0x1765d` = 95,837** = file size.

- **Character case-conversion tables (verified byte-for-byte in both PEs `[S]` and Rust source `[P]`):**
  - **`ASCII_FULL` (95 `u16` LE values, 190 bytes, `0x8140, 0x8149, ...`)**: located at **`0x597050` (SDK)** and
    **`0x598050` (game)** — both confirmed by exact byte-pattern search in the memory-mapped images (note SDK and game
    `ASCII_FULL` addresses are identical offset `+0x1000` apart). Matches `ASCII_FULL` in
    `crates/yu-vm/src/case_tables.rs`
    in both builds.
  - **`WIDE_TO_NARROW` (126 entries of 4-byte struct `{src u8, span u8, dst u16 LE}`)**: immediately following
    `ASCII_FULL` at **`0x597110` (SDK)** and **`0x598110` (game)** (504 bytes, ending `0x597308` SDK /
    `0x598308` game). All **126** `(src, span, dst)` triples match the binary structs with **0 mismatches** in
    both PEs and equal `WIDE_TO_NARROW` in `crates/yu-vm/src/case_tables/wide.rs` (`span` is the table's
    range-span field used by `zentohan` grouping `(code ^ dst) & 0xff00 == 0 && code > dst && code - dst < span`).
    - The 126th and final `WIDE_TO_NARROW` entries (`0x5972e8` onward) already cover half-width kana
    `src` `0xA1`–`0xDF` (`dst` `0x8142`, `0x8175`, `0x8176`, `0x8141`, `0x8145`, `0x815B`, `0x814A`,
    `0x814B` etc., `span = 1`); `WIDE_TO_NARROW` ends at `0x597308` SDK / `0x598308` game. The following
    4-byte-aligned words at `0x597308` (`{u16 0, u16 0}`) and subsequent tables are not part of
    `WIDE_TO_NARROW` (its 126-entry extent and `{src u8, span u8, dst u16}` layout are verified by code
    at `0x461626`–`0x4616ca` and by exact equality with Rust's `WIDE_TO_NARROW` above). The `0xDC` → `0x838F` rule in Rust
    `crates/yu-vm/src/case_tables.rs:60–62` (`if c == 0xdc { return 0x838f; }`) is **not** present in
    machine code as an immediate comparison (full
    `.text` scan found no `0x838F` immediate in code — it exists in data/table context); treat it as a
    port/source-level special case verified in Rust tests rather than a cited machine-code instruction.
    - **Keyboard input:** address `0x5720f5` is ASCII string data (`"ea\0south africa..."`, part of a
    language/country string table), **not** a keyboard virtual-key table (`[S]` raw bytes). Real keyboard
    state polling uses `GetKeyboardState` (`IAT slot 0x56d398` SDK / `0x5703a0` game):
    `0x403f1b` `push 0x660f40; call dword ptr [0x56d398]` reads into buffer **`0x660f40`**, and `SetKeyboardState`
    (`IAT 0x56d39c` SDK / `0x5703a4` game) is called with **`0x660e40`** at `0x403f06`/`0x403f0b` (two 0x400-byte
    cleared buffers at `0x660e40` and `0x660f40`, first cleared via `0x403ef8` `push 0x660f40` with `0x400`
    bytes at `0x403ef3`). Windows virtual-key codes index into the `GetKeyboardState` 256-byte state arrays;
    script-visible `KEY_*` variables live at `DECLS` indices (`crates/yu-model/src/sysvar_abi/decls.rs`,
    e.g. `_KEY_ESC` at index 236, verified).

Port schema and ABI cross-check (`[P]`): port uses game `ysc.ybn` (`YscmTable`) and the fixed 0474
sysvar ABI defined by `SysVarTable::builtin_abi()` in `crates/yu-model/src/sysvar_abi.rs` from `DECLS`
in `crates/yu-model/src/sysvar_abi/decls.rs` (`DECLS` index = variable `slot`: 50 `_PINT`, 54 `_RINT`,
96 `_WINDOW_EXEC_MIN`, 97 `_WINDOW_EXEC_CLOSE`, 236 `_KEY_ESC`), and never loads `YSCom.ycd` at runtime.
The 37 trailing CRT `errno` strings in `ysc.ybn` (after the 104 command records at byte `8,431`) are
byte-identical to the 37 in `YSCom.ycd` (e.g. `ファイルまたはディレクトリがありません。` for `ENOENT`,
`引数リストが長すぎます。` for `E2BIG`, many `' '` placeholders) and are distinct from `yse.ybn` script errors.

### 3.3 Script, variable, and label containers `[S, C]`

- **YSTB (`ysbin/ystNNNNN.ybn`)** (`[S]` parsed loader `0x4495bd` SDK / `0x44a75d` game and verified on
  all 588 extracted files):
  - `0x20`-byte header (`8` `u32` words total): `+0` magic `"YSTB"`, `+4` `version u32` (`474`), `+8`
    `count u32` (instruction count), `+0xc` `s1` (region A byte size = `count*4`), `+0x10` `s2` (region B
    byte size = `12 * sum(argc)`), `+0x14` `s3` (region C byte size), `+0x18` `s4` (region D byte size =
    `count*4`), `+0x1c` reserved (`0` on `yst00000.ybn`). File byte length equals `0x20 + s1 + s2 + s3 + s4`.
  - Region A at `0x20` (`s1` bytes): `count` records of 4 bytes `{opcode u8, argc u8, param u16}`.
    Region B at `0x20 + s1` (`s2` bytes): `sum(argc)` argument windows of 12 bytes
    `{kw u8, pad u8, type u8, op u8, len u32, off u32}` (12-byte window order matches decoder; `kw` is a
    single `u8` read by decoder at `0x41ff9c`, `pad` byte `+1` is zero in corpus, `type` byte at `+2`).
    Region C at `0x20 + s1 + s2` (`s3` bytes): expression byte pool. Region D at `0x20 + s1 + s2 + s3`
    (`s4` bytes): `count × u32` source line numbers.
  - **Decryption**: engine loader XORs each region's bytes **independently starting at key byte 0**
    (`key[byte_index & 3]` loop index restarts at `0` for each of the four regions — SDK XOR loops at
    `0x44969d`–`0x4496c0` (region A), `0x4496c9`–`0x4496e9` (region B), `0x4496f5`–`0x449711` (region C),
    `0x449720`–`0x449742` (region D); key bytes read from `[edi + 0x7e0204]` / `[ebx + 0x7e0204]`).
    Runtime key 4-byte array lives at `0x7e0204..0x7e0207` (SDK) / `0x7e41a4..0x7e41a7` (game) and is
    written at startup by `0x4596d4` (SDK `0x45983a`–`0x459856`; game `0x45b85a`–`0x45b876`) from the
    top-down bytes (`eax>>24`, `eax>>16`, `eax>>8`, `eax`) of the 32-bit hash (`0x454c84`) of the `YS_BIN`
    string pointer at `0x59673c` (default `"Yu-ris"` hashes to `0xd36fac96` → key `d3 6f ac 96` before
    game manifest setup replaces `YS_BIN`; shipped Euphoria scripts use key `78 1B 73 30`). Default
    key `D3 6F AC 96` and game key `78 1B 73 30` both appear as fallback candidates in harness reader
    `uc_ystb.py`. `DECRYPT.md` §8 describes the Chinese-localization executable `乐园.exe` (a different
    binary layout where key storage `0x7E58C8` and code offset `0x44A963` belong to that build — neither
    `0x44A963` nor `0x7E58C8` is the key code/address in `euphoriaHD.exe`).
  - `opcode` byte is the game command slot (`ysc.ybn` index; prebinding maps it to handler
    static handler table indexed by `opcode`). `port decode.rs` (`crates/yu-format/src/script/ystb/decode.rs`)
    resolves `opcode` via `table.name_of(opcode)` (`[P]`).
    - Layout selection by version number: `is_v2(version)` in `crates/yu-format/src/script/ystb.rs`
    returns `200 < version && version < 300` (`V2_MIN = 200`, `V2_MAX = 300`), selecting the two-region
    V2 layout (`[P]`). Version `474` (the value in header `u32` at `+4` of these YSTB files) is outside
    that range, so 0.474 scripts use the four-region layout above (called `V5` in `reverse/scripts/uc_ystb.py`).
- **Script load prebinding and label/literal patching** (`[S]` `0x4497a1`–`0x4498af` prebind body / `0x4498b0` `arg=1`
  tag init entry):**
  - Loader decrypts regions A–D in place (`0x4496ad`–`0x449742`), builds `desc+0xc` (`args[pc]` window pointers),
    allocates the 8-byte dual table and fills `arr0[pc]` with `0x451508` (SDK) / `0x452d40` (game) (`0x449855`),
    `arr1[pc]` with the static handler table entry at `0x788ba0`/`0x78a940` indexed by `opcode`
    (store at `0x449874`), and `argc` byte array
    (`desc+8`) with `region A byte 1` (`argc`, `0x449884`), then handles two special command slots
    (`0x449887`–`0x449893`):
    - **`opcode == 0x1d` (`29` = `GOSUB`)** (`0x4498c4`–`0x449954`): for every argument window `w` of the instruction
      (`12`-byte stride), if `w.kw == 0` (`#` label keyword) it first sets `word [w+2] = 0`, string-evaluates the
      window's expression bytes (`expr_pool + off`, length `len`) into buffer `0x5c0940` via `[0x7e0678]`, and if string
      evaluation succeeded (`byte [0x7e06c4] == 0`) looks up the label via `0x4499c4` returning index `i` into
      `[0x7e073c]`; when `i >= 0` it writes **`word [w+2] = i`** (`0x44993b` `mov word ptr [edi + 2], ax`).
      Unresolved/computed labels keep `word [w+2] == 0` and are evaluated at runtime by `GOSUB` (which calls `0x43e2e5`
      decoder-wrapper at `0x43ddd4` and label lookup `0x4499c4` at `0x43e0b8`).
    - **`opcode == 0x1c` (`28` = `GO`)** (`0x449959`–`0x4499b7`): string-evaluates **window 0**'s expression (`off`,
      `len` from first window pointer `args[pc]`) into buffer `0x5c0d40` via `[0x7e0678]`; if evaluation succeeds and
      `0x4499c4` returns label index `i >= 0`, writes **`dword [w0+4] = 0x10000000 + i`** (`0x4499af`–`0x4499b4`) into
      window 0's `len` field (`0x10000000` tag bit plus direct label index). Literal labels are therefore prebound at
      script-load time, while computed labels fall through to runtime string evaluation.
  - Harness note (`[P]`): `uc_task_loop.load_ystb` mirrors this prebinding in Python (`argptrs` per `pc`, `kw` remap on
    non-`--game`, `GOSUB` `word [w+2]` patching, `GO` `len = 0x10000000 | label_index`) using `HANDLERS` from its suite
    table and `uc_ysl.py` label records.
- **YSTL (`ysbin/yst_list.ybn`) layout difference between SDK and game `[S]`:**
  - Common header: `"YSTL"`, `version u32` (`474`), `count u32` (`+8` = `594`). Records start at `0x0c`.
  - SDK YSTL loader (`0x454e08`, loop `0x454e8a`–`0x454eee`) uses a **16-byte record tail** (`Old16`):
    record = `{u32 script_no, u32 name_len, name bytes, 16-byte tail}` and advances
    `ebx_new = (name_len + (ebx_old + 4)) + 0xc + 8 = ebx_old + 8 + name_len + 16`. It fills only
    `script_paths[script_no]` at `[0x7e05d0]` (`0x7e05d0` table sized `count*4`).
  - Game YSTL loader (`0x456ac0`, loop `0x456c4c`–`0x456cba`)
    uses a **20-byte record tail** (`New20`): advances `ebx` via `lea edi, [esi + ebx + 0x14]`, reads
    one extra `u32` at that position into a second pointer array at `0x7e4584` (`0x456ca7`), and sets
    `ebx_next = edi + 4` → total record size `4 + 4 + name_len + 20` bytes (`tail[0..4]` is read into
    the secondary table). The shipped `yst_list.ybn` matches **`New20`** on all 594 records (parse ends
    exactly at file length 58,438, `index` fields `0..593` in order; `New16` parsing fails at record 1).
    Tail layout per `crates/yu-format/src/script/ystl.rs` (`[P]`): `file_time` (two `u32` words),
    `var_count u32`, `label_count u32`, and `text_count u32` only in `New20` (e.g. `.yst` ERIS scripts
    have `text_count = 0` and `.txt` user scripts have nonzero `text_count`). The script manifest path pointer table is
    `0x7e05d0` (SDK) / `0x7e4580` (game), indexed by `script_no`
    (`0..593` — equal to the record ordinal and `index` field, sequential in this file). `script_no` maps
    to filename `yst{script_no:05d}.ybn` for entries that have a compiled script body (see exact criterion below):
    verified `es_font.yst` → `script_no 10` (`yst00010.ybn`), `es_saveload.yst` → `17` (`yst00017.ybn`),
    `es_scenario.yst` → `18` (`yst00018.ybn`), `es_sprite.yst` → `26` (`yst00026.ybn`), `es_config.yst`
    → `33` (`yst00033.ybn`), with matching instruction counts and `pc`/`line` locations.
  - **`YSTL` 594 entries vs 588 `ystNNNNN.ybn` script-body files (`[S, C]` exact bijection):** the tail fields
    in order are `file_time` (2 `u32`), `var_count` (`u32`), `label_count` (`u32`), and `text_count` (`u32`,
    present only in `New20`). Rust `Entry::has_script()` (`crates/yu-format/src/script/ystl.rs`) tests
    `var_count != u32::MAX && label_count != u32::MAX`. In this file exactly **6** entries have
    `var_count == label_count == 0xFFFFFFFF` — indices **`30` (`data\script\eris\global.yst`), `31`
    (`data\script\eris\macro.yst`), `66` (`data\script\eris\stdlib\macro.yst`), `69`
    (`data\script\puserdefine\productlib\global.txt`), `70` (`data\script\puserdefine\productlib\macro.yst`),
    `113` (`data\script\userdefine\macro.txt`)** — and those 6 are precisely the indices `NNNNN` with
    **no** `ysbin/yst{NNNNN:05d}.ybn` file on disk (`594 − 6 = 588`). The set of `index` values satisfying
    `has_script()` is **set-identical** to the set of `NNNNN` of all 588 `ystNNNNN.ybn` files present in
    `ysbin/` (`[C]` verified both directions). `label_count` matches `ysl.ybn`'s per-`script_id` label
    tally on sampled scripts (`script_no` 0: 152, 1: 3, 4: 11, 26: 304), and `text_count` is `0` on all
    71 `.yst` entries while nonzero on 453 of 523 `.txt` entries (`[C]`).
    - Command dump text files in `reverse/commands/` (`[S]` file inspection — auxiliary text exports; **authoritative
      slots come from parsing the binary schemas directly as above, not from these text files**):
    - `YST-LIST-GAME.txt`: 594 newline-delimited script path strings with no numeric prefix. `audit_corpus_coverage.py`
      `load_yst_names()` uses regex `r"\s*(\d+)\s+(.*)"`, matches **0** lines, and returns `{}`, so `src_name` in that
      script falls back to `ystNNNNN.ybn` basenames (which appear in `corpus_coverage_audit.json` `sample` strings as
      `ystNNNNN.ybn pc.../L...`).
    - `YSC-GAME-0474.txt`: 106 lines; `load_ysc()` (regex `r"\s*(\d+)\s+(\S+)\s+\(\s*(\d+)\)"`) matches 104 lines
      labeled `1..104` with names `CG` (label 1), `SYSTEMINFO` (label 77), `PRODUCT` (label 99), `PROJECTFOLDER` (label
      103) — labels `1..103` equal game `ysc.ybn` command indices (`CDDA` at index `0` is absent), while label `104` is
      a spurious record whose name is mojibake read past the command records into the trailing `errno` string area (it
      does not collide with labels `1..103`).
    - `YSCD-0474.txt`: 104 lines with numeric labels `0..102` — **its label numbers are shifted by −1 relative to `YSCD`
      indices**: label `0` is named `CG` (true `YSCD` index 1), label `97` is `);` (true index 98), label `98` is
      `SYSTEMMODE` (true index 99), and label `102` contains raw non-command bytes from the tail (`0x020e` header). Its
      header line reports `consumed 10011` (off by 4 from the true `10,007` command-records end). Do not use
      `YSCD-0474.txt` label numbers as `YSCD`/SDK command slots.
    - `TABLE-B-SDK.txt`: 95 tab-separated rows `slot` `0..94` → SDK explicit handler address. `TABLE-B-GAME.txt`: 110
      rows labeled `0..109` (`0..94` explicit game handler addresses and `95..109` zeros outside the handler table).
      `TABLE-B-NAMED.txt`: header row plus 95 rows with columns `cmd_id`, `ysc_idx` (`cmd_id − 1` for SDK rows),
      `command`, `kw_count`, `handler`, `status` (SDK slots `0..94`).
- **YSVR / YSLB**: layouts in §2.3.

Error-string table cross-check (`yse.ybn`): `yse.ybn` stores `u32 code` + NUL-terminated CP932 string
records (121 entries). All decimal error codes in `§3`–`§15` were cross-checked against this file
during the audit (e.g. `0x18a88 = 101000`, `0x18a92 = 101010`, `0x18a9c = 101020`, `0x18aa6 = 101030`,
`0x18b5a = 101210`, `0x18b64 = 101220`, `0x1a202 = 107010`, `0x1a5ea = 108010`, `0x1a658 = 108120`,
`0x1a694 = 108180`, `0xdbbaa = 900010`, `0xdbbbe = 900030`, `0xdbbd2 = 900050`, `0xdbbe6 = 900070`,
`0xdbfb0 = 901040`); `verify_doc_claims.py` also checks every `0x... = decimal` error-code pair
arithmetically and against `yse.ybn` when extracted (see [`§17.4`](21-reproduction-setup-and-evidence.md)).

---

← Previous: [01 — Evidence & Address Map](01-evidence-and-address-map.md)  
[Index](../RE-EUPHORIA.md) · Next: [03 — Command Schema & Tables](03-command-schema.md) →
