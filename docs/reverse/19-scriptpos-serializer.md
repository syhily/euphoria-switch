# SCRIPTPOS Serializer Scope and Handler Paths (Volume 19)

`TASKINFO[SCRIPTPOS]` (`SER`) and `TASK[SCRIPTPOS]` (`DESER`) snapshot scope, handler entry/return paths, and
keyword metadata.

← Previous: [18 — Remaining Commands](18-remaining-commands-and-audit.md)  
[Index](../RE-EUPHORIA.md) · Next: [20 — SCRIPTPOS Format & Bounds](20-scriptpos-format-and-bounds.md) →

## Contents

- [§15.6.2 SCRIPTPOS ctx serializer pair (TASKINFO write, TASK read) and exact GOSUB depth bounds](#1562-scriptpos-ctx-serializer-pair-taskinfo-write-task-read-and-exact-gosub-depth-bounds-s-u-c)

## SCRIPTPOS serializer (part of §15.6)

### Scope, handler entry points, and return paths

#### 15.6.2 `SCRIPTPOS` `ctx` serializer pair (`TASKINFO` write, `TASK` read) and exact GOSUB depth bounds [S, U, C]

`SCRIPTPOS` has different `ysc` keyword metadata on its two commands (`[S]` verified in
`ysc.ybn` v474): in **`TASK`** it is keyword index **35** with **`flag = 1, kind = 0`** (string
argument); in **`TASKINFO`** it is keyword index **19** with **`flag = 0, kind = 3`** (`0..1`
numeric range check by decoder, `flag = 0` non-string). Neither handler consumes `TASKINFO`'s
numeric `SCRIPTPOS` value beyond testing presence. All claims below are verified `[S]` against
both PEs and `[U]` by executing real `SER`, `DESER`, `GOSUB`, `TASK`, and `TASKINFO` machine
code under Unicorn on **both builds** (reproduced read-only per §0.1). Where `decoder` was
bypassed to isolate handler logic, `kw_table`, `arg_str`, `arg_int`, and lvalue arrays were
pre-populated using the post-decoder layout from §4 (and separately cross-checked by running the
real decoder `0x41ff31` / `0x420415` on the corpus instructions quoted below).
**Snapshot scope (`SER`/`DESER` coverage boundary, measured `[U]` on both builds):**

Three snapshot mechanisms must be kept distinct: variable/image save files (`SAVE`/`LOAD`, §9 and [`§9.1`](13-save-and-snapshots.md#91-load-restores-one-variable-or-one-layer-image-s-u-c)),
the port's full-game snapshot (§9.2), and this single-task control-flow snapshot (`SCRIPTPOS`).
`SCRIPTPOS` snapshots
**only one target task's control-flow stacks, selected scalar fields, and script path/name**.

Verified in Unicorn on both builds with donor `ctx` `if_depth = 3`, `D_byte = 3`, `loop_depth = 1`,
non-zero `VARS` variables (integer slot `2000` = `777`, string slot `2001` = `"HELLO_VAR"`), non-zero
parameter slots, and target `ctx` pre-filled with sentinel `0x5A` over `[ctx, ctx + 0x9000)`:

- **`DESER` writes exactly 16 merged `ctx` byte intervals** (write-hook union, identical on both
  builds): `0xa` to `0xd`, `0x4c` to `0x57`, `0x14c` to `0x157`, `0x24c` to `0x250`, `0x28e` to `0x290`,
  `0x2d0` to `0x2db`, `0x3d0` to `0x3d5`, `0x550` to `0x551`, `0x594` to `0x597`, `0x694` to `0x697`,
  `0x798` to `0x79f`, `0x998` to `0x99f`, `0xb98`, `0x7ffc` to `0x7fff`, `0x8010` to `0x8013`, `0x8028`
  to `0x8029`. (`+0x8028` u16 `script_id` is written on manifest match at `0x44953d` SDK / `0x44a6dd`
  game.) By field group:
  - `+0x0a` (`if_depth` byte);
  - IF frames (`i` in `0..max(0, int8(if_byte))−1`): `ctx[0xb + i]` byte, `ctx[0x4c + 4*i]` u32 `if_pc`,
    `ctx[0x14c + 4*i]` u32 `endif_pc`;
  - `+0x24c` byte and `+0x24d` `D_byte`;
  - GOSUB frames (`i` in `0..max(0, int8(D_byte))−1`): `ctx[0x24e + i]` u8 `if_snap`, `ctx[0x28e + i]`
    u8 `loop_snap`, `ctx[0x2d0 + 4*i]` u32 `ret_pc`, `ctx[0x3d0 + 2*i]` u16 `ret_script`;
  - `+0x550` (`loop_depth` byte) and LOOP frames (`i` in `0..max(0, int8(loop_byte))−1`):
    `ctx[0x551 + i]` u8, `ctx[0x594 + 4*i]` u32 `body_pc`, `ctx[0x694 + 4*i]` u32 `exit_pc`,
    `ctx[0x798 + 8*i]` 8-byte `counter` (`eax` + `cdq` high dword), `ctx[0x998 + 8*i]` 8-byte `limit`;
  - trailing `+0xb98` byte, `+0x7ffc` u32, `+0x8010` u32 `ctx->pc`, and matched `word [ctx+0x8028]`
    `script_id`.
- **`DESER` does not write** (verified unchanged from pre-call sentinels/values on both builds):
  - ordinary script variable values in `VARS` (slot `2000` stayed `777`, slot `2001` stayed
    `"HELLO_VAR"`);
  - typed parameter slots `PINT`/`PFLT`/`PSTR` and presence flags (sample `PINT` dword qword at `+0xbc8`
    stayed `0x5A5A5A5A5A5A5A5A`, flag bytes at `+0x7a88` stayed `0x5A`);
  - `+0x450` source-line array directly (dwords `+0x450`…`+0x45c` stayed `0x5A5A5A5A` for
    non-overlapping depths);
  - any `ctx` byte outside the 16 intervals above — valid for non-overlapping depths `if_depth` `0..64`,
    `D_byte` `0..64`, `loop_depth` `0..64` (64-slot arrays fill only their own slots: `if_pc`
    `+0x4c..+0x14b`, `if_snap` `+0x24e..+0x28d`, `loop_snap` `+0x28e..+0x2cd`, `ret_pc` `+0x2d0..+0x3cf`,
    `ret_script` `+0x3d0..+0x44f`, `line` untouched).
- **Out-of-range boundary:** `D_byte` `65..127` (positive `int8` `> 64`) writes past the 64 GOSUB slots
  into padding and neighboring arrays per the overlap order below, so this clean scope boundary no
  longer applies. `D_byte` `128..255` has negative `int8` (`0` frame iterations) but still writes raw
  `ctx+0x24d` to `128`…`255`.
- **Versus `SAVE`/`LOAD` and port `§9.2`:** variable `LOAD` restores one declared variable without
  touching `pc` or stacks; `SAVE` thumbnails write one layer image; port `§9.2` snapshots all tasks,
  scheduler state, text, PRNG, and layers. `SCRIPTPOS` restores only one task's stacks/`pc`/`script_id`
  in the running engine.

Read-only replay of §15.6.2 (snapshot scope intervals, reporter matrix, `GOSUB pre_D` boundaries) on
both builds: `python3 reverse/scripts/run_scriptpos_ctx_replay.py` (locates exes via `paths.py`; never
writes `reverse/evidence/`; summary JSON optional under `reverse/.work/results/`). Guide: [`§17.4`](21-reproduction-setup-and-evidence.md#174-verifying-the-documentation-against-the-engine).

**Where `SCRIPTPOS` is handled (`[S, U]`):**

- **Write (`TASKINFO` → string variable):** handler `0x449f8c` (SDK) / `0x44b2e0` (game) (SDK
  command slot `79`, game slot `80`). `LET` is `kw` index `1` (`flag = 0, kind = 0` in `ysc`);
  its assigned parameter position `let_pos = byte [kw_table + 1]` supplies
  `esi = lvalue_a[let_pos]` and context dword `lvalue_b[let_pos]` (SDK `0x449fb2`, `0x449fb9`,
  `0x449fc0`, `0x449fc7` and game `0x44b306`, `0x44b30d`, `0x44b314`, `0x44b31b`; `lvalue_a` =
  `0x6605a0` SDK / `0x662340` game, `lvalue_b` = `0x660740` SDK / `0x6624e0` game, §1.1).
  Verified on the full handler in Unicorn: when `kw_table[1] = 3` and `lvalue_a[3] = 1060`,
  `0x440288` (SDK) / `0x440f64` (game) is called with `eax = 0x424` (`0x0424` = `1060`,
  the `LET` slot index), `edx = lvalue_b` value, and `ecx = stack_buf` pointer holding the serialized snapshot,
  and `TASKINFO` returns `0`. Target task `ctx` (`ebx`) is current task `ctx` (`[0x7e04c4]` SDK
  / `[0x7e4474]` game at `0x449fdf`/`0x44b333`) when `ID` is omitted (`byte [kw_table] == 0`),
  or the matched task node's `ctx` `[node + 0x34]` when `ID` matches a task (`0x44a0fc` /
  `0x44b450`). At the `SCRIPTPOS` check (`0x44a260` SDK / `0x44b5b4` game — reads
  `byte [kw_table + 19]`, i.e. `byte [0x660cb3]` / `[0x662a53]`, and tests only nonzero
  presence, never loading `SCRIPTPOS`'s `arg_int` value): if `VARS[esi]` (`[0x7e04cc]` SDK /
  `[0x7e447c]` game) is non-NULL and `[desc + 0] == 3` (string variable), `TASKINFO` calls `SER`
  with `eax = stack_buf`, `edx = target_ctx` and then the store helper to write `stack_buf` into
  the `LET` variable; otherwise it skips serialization and returns `0`.

- **Read (`TASK` from string argument):** handler `0x4484f0` (SDK) / `0x449690` (game) (SDK
  command slot `77`, game slot `78`, decoder command argument `eax = 0x4d`). Target task context
  `ebx` (`[U]` verified by tracking `ebx` from handler entry to the `call DESER` instruction and
  checking which `ctx` is modified):

  - When `ID` is omitted (`kw_table[0] == 0`), `TASK` loads current task node `esi = [0x7e04c8]`
    (SDK at `0x448546`) / `[0x7e4478]` (game at `0x4496e6`) and reads `ebx = [esi + 0x34]` (`node->ctx`)
    at `0x448b36` SDK / `0x449cd6` game (`[0x7e04c4]`/`[0x7e4474]` current `ctx` and
    `[0x7e04c8]`/`[0x7e4478]` current task node are distinct globals in §1.1; `[node + 0x34]` is
    the node's `ctx` field).
  - When `ID` is supplied and resolves via task-list lookup `0x422b61` (SDK) / `0x423145` (game)
    to a node `esi`, `ebx = [esi + 0x34]` at `0x44859e` / `0x44973e` is the matched task's `ctx`
    (verified with two distinct `ctx` buffers `0x1040000` and `0x1050000`: `ID` omitted restored
    into `0x1040000`; `ID` supplied restoring into `0x1050000` left `0x1040000` untouched).
  - Between target resolution and the `SCRIPTPOS` branch `DESER` call, no `ebx` write executes
    on this path (parameter loads at `0x4489b5`–`0x4489e5` / game `0x449b55`–`0x449b85` target
    `ecx`/`eax`/`edx`), and `ebx` at `DESER` entry equals the resolved target `ctx` (`[U]` both
    builds).
  - At the `SCRIPTPOS` check (`0x4489e5` SDK / `0x449b85` game — reads `byte [0x660cc3]` /
    `[0x662a63]`, which is `kw_table + 35`), `TASK` reads `arg_str[pos]` and calls `DESER` (`0x448d80`
    SDK / `0x449f20` game) with `eax = string_ptr`, `edx = target_ctx` (`0x448a00` / `0x449ba0`).

**`DESER` return paths (complete CFG enumeration from aligned entry to all `ret` instructions) `[S, U]`:**

Both `DESER` functions have exactly **4 `ret` instructions** (SDK `0x449550`, `0x449569`,
`0x449592`, `0x4495b7`; game `0x44a6f0`, `0x44a709`, `0x44a732`, `0x44a757`), and
`mov eax, 0xffffffff` appears only once in each (`0x4495a8` SDK / `0x44a748` game). Every branch
into that `-1` epilogue comes from one of two `je` edges at function entry (`0x448d95` or
`0x448d9d` SDK; `0x449f35` or `0x449f3d` game), i.e. `string_ptr == NULL` or
`target_ctx == NULL` only. There is no fall-through into `0x4495a8` from above: the instructions
between the preceding `ret` at `0x449592` and `0x4495a8` are three tail blocks that each end in
an unconditional `jmp` (`0x449593`–`0x449598` `jmp 0x449532`, `0x44959a`–`0x44959c`
`jmp 0x449532`, `0x44959e`–`0x4495a3` `jmp 0x448f30` SDK; game twins `0x44a733`/`0x44a73a`/`0x44a73e`
jumping to `0x44a6d2`/`0x44a0d0`). With non-NULL pointers `DESER` never returns `-1` on a
normal-return path (it can still fault on an out-of-bounds read or write, below).

`DESER`'s `eax` on normal return is:

- **`-1`** only when `string_ptr == NULL` or `target_ctx == NULL`.
- **`0`** (`xor eax, eax`) on magic mismatch (`0x44955d` SDK / `0x44a6fd` game) or when the
  decoded script path matches no manifest entry (`0x449586` / `0x44a726`).
- **`ebx` = end character offset** of the consumed snapshot from string start (`ebx` at
  `0x449544` / `0x44a6e4`), computed as `ebx = ecx + 0x1a + L` (`lea ebx, [ecx + 0x1a]` at
  `0x4494e4` and `add ebx, esi` at `0x4494fa`, game `0x44a684`/`0x44a69a`, where `ecx` is the
  `tail_base` offset defined in item 8 below and `ecx + 0x1a` is the character offset of the
  first raw path byte, so `ebx` equals total string byte length when no trailing bytes follow).
  `DESER` itself never checks for trailing bytes and returns `ebx` regardless.

After `call DESER`, `TASK` tests `test eax, eax; jl` (`0x448a05`/`0x448a07` SDK; `0x449ba5`/`0x449ba7`
game): negative `eax` jumps to `TASK`'s `-1` failure epilogue (`0x448c8f` `mov eax, 0xffffffff`
SDK; game `jl 0x449e2f`); `eax >= 0` continues to the script-reload check. Full `TASK` handler
results measured under Unicorn on both builds (`ID` omitted, running the real error reporters
and stop-byte logic while stubbing only the modal popup `0x457ac4`/`0x459c74` to count calls;
script loader `0x4495bd`/`0x44a75d` counted at its entry with plain `ret`):

| Input scenario on `TASK[SCRIPTPOS=...]` | `DESER` return `eax` | Real `TASK` final `eax` | Stop byte `[0x7e05e8]` / `[0x7e459c]` (initial `0`) | Modal dialog fn called | Side effects in `ctx` and script reload |
| --- | --- | --- | --- | --- | --- |
| `string_ptr == NULL` (`arg_str[pos] == NULL`) | `-1` (`0xffffffff`) | **`-1`** | `0` (unchanged) | `0` calls | Target `ctx` **not** written by `DESER` (stays at pre-probe `gosub = 9`, `pc = 0x777`); script-loader calls = `0` |
| Valid 8-byte magic but snapshot's embedded script path not found in manifest | `0` (`xor eax, eax` at `0x449586` / `0x44a726`) | **`0`** | **`1`** | `1` call (`0x457ac4`/`0x459c74` with message buffer `0x787be0`/`0x789980`) | Reporter `0x45cb40`/`0x45ef20` receives `arg0 = 0x18ef2` (`102130`) and `arg1 = 1` (`flag` = second stack argument, read by reporter as `byte [esp+0xc]` after its `push esi`); it sets stop byte `1` (`stop_byte = flag`). **`DESER` already wrote `IF`/`GOSUB`/`LOOP` stacks, `+0x24c`, `pc` (`+0x8010`), etc. before the name lookup** (probe `ctx` GOSUB depth changed from sentinel `9` to snapshot's `5` and `pc` from `0x777` to `0x1234`), **leaves `word [ctx+0x8028]` unchanged** (stays `7` in isolated sentinel probe; only the matched branch `0x44953d`/`0x44a6dd` writes `script_id`), so `TASK`'s comparison sees no change and makes `0` loader calls |
| Magic mismatch (first two dwords differ from `01 02 03 04` / `05 06 07 08`) | `0` (`xor eax, eax` at `0x44955d` / `0x44a6fd`) | **`0`** | **`1`** | `1` call | Reporter `0x45cb9c`/`0x45ef7c` receives `arg0 = 0xdbba0` (**`900000`**), `arg1 = 1` (`0x449551`–`0x449558` / `0x44a6f1`–`0x44a6f8`) and sets stop byte to `1` (direct Unicorn test of both reporter bodies: `flag = 1` → stop byte `1`, `flag = 0` → stop byte `0` even when pre-set to `7`). No `ctx` stack or `pc` fields written; `script_id` unchanged, loader calls = `0` |
| Valid snapshot matching a manifest script | End character offset (`ebx`, e.g. `70`, `74`, `269`, `270` in probes; `mov eax, ebx` at `0x449544` / `0x44a6e4`) | **`0`** on tested `ID`-omitted restore paths (normal epilogue `xor eax, eax` at `0x448b2c` / `0x449ccc`) | `0` (unchanged) | `0` calls | Writes matched index to `word [ctx+0x8028]` (`0x44953d` / `0x44a6dd`); if this differs from the `script_id` saved before `DESER` (`ebp` at `0x4489f0`/`0x449b90`, compared at `0x448a14`/`0x449bb4`), calls script loader `0x4495bd`/`0x44a75d` (`1` call when restored index `1` ≠ initial `0`, observed executing `0x448a18`/`0x449bb8`) and reloads `ctx` script table pointers `+0x8014`…`+0x8024` from `script_table[script_id]` (`[0x7e04d4]` SDK / `[0x7e4484]` game) |

If `DESER` itself faults (out-of-bounds read or write on malformed strings such as negative `L`
or unterminated short buffers), `TASK` aborts via the memory fault and produces no handler
return value at all.

Continuation of `§15.6.2` (byte format, malformed-input bounds, GOSUB overlap geometry, and the exact
`GOSUB` `pre_D` depth table): `20-scriptpos-format-and-bounds.md` ([open](20-scriptpos-format-and-bounds.md)).

---

← Previous: [18 — Remaining Commands](18-remaining-commands-and-audit.md)  
[Index](../RE-EUPHORIA.md) · Next: [20 — SCRIPTPOS Format & Bounds](20-scriptpos-format-and-bounds.md) →
