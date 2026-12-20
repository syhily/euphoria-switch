# 06 — Cross-Build Semantics, Expression/LET Boundaries, Sysvars, and Remaining Commands

YU-RIS 0.474 (`yu-ris.exe` 2012 SDK build and `game/euphoriaHD.exe` 2014 game build) reverse-engineering reference —
sections §15 of the complete reference.

- **Index and full section directory:** [`docs/RE-EUPHORIA.md`](../RE-EUPHORIA.md)
- **Grades and binary artifacts:** §0.1–§0.2 in [`01-binaries-and-layout.md`](01-binaries-and-layout.md). Section
  numbers (`§`) are global to the whole reference and are unchanged across volumes.

---

## 15. Cross-build semantics, boundaries, and port contracts [S, U, C, P]

Cross-checks of engine rules, game-build parity, and boundary behavior against both 0.474 binaries.
Grades follow §0.1: `[S]` static disassembly/data, `[U]` Unicorn execution (labeled SDK-only when no
game run backs it; both builds when game JSON or a game diff backs it), `[C]` corpus bytecode
observation, `[M]` manual intent, `[P]` port source or deliberate port contract.

### 15.1 Verified 0.474 invariants against common engine assumptions [S, U, C, P]

| Topic | 0.474 engine fact (verified on both builds) | Port contract `[P]` |
| --- | --- | --- |
| Bare `CG[ID]` probe on a missing layer | Returns **`0`** at `0x4215f8` (`xor eax, eax`, SDK) without creating a node (`0x4215c6`–`0x421601`, game `0x421b35` `xor eax, eax` region). When the per-command strict flag byte `[0x665a41 + cmd − 1]` set by `ERROR` (`0x45aa4c`) is nonzero, it instead reports **`0x18b6e` (`101230`)** via `0x45cb10` at `0x4216ec` and returns `-1` (`0x4216d8`–`0x421700`; game strict flag byte `[0x6677e1]` read at `0x421b26`) (`[S]`). Under Unicorn the error reporter is a stubbed call boundary; in a Windows process the reporter chain (`0x45cb70` → `0x457ac4` SDK) calls `ShowCursor(1)` and a `DialogBoxParamA` modal dialog rather than terminating the process (`[S]`). | Returns `0` with no node and emits a verbose diagnostic. |
| `CG` with `A` but no `FILE`/`RID` | `A` without `FILE`/`RID` does not create a layer. Explicit blank-layer creation is `CG[ID E=1 Z=1 FILE='']` (§7.1). Static `CG` sites carrying `A` without `FILE`/`RID` number **80** in Euphoria bytecode (`[C]`); dynamic loop traces in settings-close execution reach **9,696** missing-layer `CG` calls (`9,600` with `A=0` plus `96` with `E=0, A=0` — dynamic execution counts from traced runs, not static instruction counts) and still create **0** nodes in 0.474 (`[U]`). | Same no-node rule; bare `A` never allocates a layer. |
| Layer pixel storage | Every layer owns an eager CPU pixel buffer at `img+0x90` (`[S]`); `COPY`/`COPY2` results do not lazily depend on a hidden source layer's pixels (`[U]`, §7.1.1). | Deferred composition versions must hold immutable pixels, a protected GPU resource, or a complete immutable dependency graph (`RENDER-2.0.md` §3). |
| Font advance | Glyph advance comes from GDI glyph metric/bbox computation (`0x43d4c8` SDK / `0x43e1a4` game, `[S]`); `WORD` text-stream horizontal advance is `requested_width / (2 − lead)` — `width/2` for 1-byte, `width` for 2-byte (`§5`, `[S, U]`). Half-width advance is not unconditionally `SX/2` when metrics differ. | Port font metric contract (`meido_channel`/glyph metrics); exact Windows GDI glyph rasterization out of scope. |
| Text and image ops on the same layer | Text is pixels in the layer buffer; page break (`'P'`/`'p'` in text stream) clears the layer (`0x404828` SDK / `0x4048d8` game, `[S, U]`). Image ops and `TEXT` writes share that single pixel surface (`[U]`). | Single-surface ordered writes. |
| Text encoding in official builds | Both `yu-ris.exe` and `euphoriaHD.exe` operate on CP932 script strings (`[S]`). | UTF-8/GBK translation overlay is a port-specific patch, not an engine rule. |

### 15.2 Game-build verification of remaining handlers [S, U, P]

Per-handler game verification details below; cross-build differences and invariants summary is in
[`§16.1`](07-cross-build-and-error-reference.md#161-sdk--game-differences-and-verified-invariants-s-u-c-p).

`cgact_pixels_game.tsv` runs all **98 data rows** (100 file lines minus 2 `#` comment lines) of
`cgact_pixels.tsv` on `euphoriaHD.exe` through `uc_cgact_game.py`; the 98 non-comment rows are
line-for-line identical to SDK (`[U]`). Handler mapping comes from `map_sdk_to_game.py`,
`map_normalized.py`, and `game_map.py` (full mapping in §1 and §3.1). Structural differences required
when writing game harness code `[S]`:

- **Command slots ≥ 77 shift by +1:** game inserts `SYSTEMINFO` at slot `77` (`0x449594`), pushing
  `TASK` to `78`, `WORD` to `91`, `_` to `95`, and appending `PRODUCT` at slot `99` (`0x452b38`);
  SDK has no `SYSTEMINFO` or `PRODUCT` (`WORD` 90, `_` 94; §3.1).
- **Image fields `X`…`E` shift by `+8`** on game (`§2.2`); pixel buffer stays `+0x90`, `REMALLOC` `+0x99`.
- **`CGINFO` `kw_index` positions `LET`/`SET`/`SET2` are `21`/`22`/`23` on game vs `20`/`21`/`22` on SDK** (§8.5).
- **`WINDOW MINIMIZE` (`WINDOW` `kw_index` `14`) range kind is `4` (`0..2`) on game vs `3` (`0..1`) on SDK**
  (§3.2, §4.1).
- **Data layout addresses paired in `function_pairs` / `uc_cgact_game.G`** (supplementing §1 tables,
  SDK addresses listed first where applicable):
  record keyword/type/len/expr-offset arrays on game at `0x661800`/`0x6619a0`/`0x661b40`/`0x661ce0`;
  `result_i64` `0x794f00` (game; lvalue side globals `0x794f08`/`0x794f11` on game, `0x793168`/
  `0x79316c`/`0x793171` on SDK); string evaluator slot 19 at `[0x7e4630]` = `0x41dd40` on game
  (SDK `[0x7e067c]` = `0x41d85c`); tag handler table `0x79ac00` on game (`0x798e60` SDK); worker job
  `0x793204` on game; events `0x794c00`–`0x794e00` on game; `SetEvent`/`WaitForSingleObject` IAT
  `0x570240`/`0x57023c` on game; `yscfg` switches `0x59704c`/`0x597050` on game; window table
  `0x7e46a0` on game (`0x7e06ec` SDK). Address checks pass in `check_game_addresses.py`
  (`sdk_game_address_check.json`).

Game handler twins used most often (`game_map.handler(sdk_h)` → game address, `[S]`): `CG` `0x420900`,
`CGACT` `0x426a20`, `CGEND` `0x436f14`, `CGINFO` `0x437114`, `LET` `0x43fa74`, `LOAD` `0x440208`,
`SAVE` `0x445ccc`, `IF` `0x43f49c`, `IFEND` `0x43f6a8`, `LOOP` `0x441060`, `LOOPEND` `0x4412fc`,
`GO` `0x43e904`, `GOSUB` `0x43eaa4`, `RETURN` `0x445868`, `INT` `0x43f7a8` (full table in §3.1).

**Feature parity summary:** engine columns cite `[U]` evidence (with exact parity scope noted from
the `*_game_diff.json` files); port column is `[P]` throughout.

| Item | Rule section | Game-build Unicorn evidence `[U]` and exact parity scope | Port status `[P]` |
| --- | --- | --- | --- |
| E/A pending/live, relative A, COPY pending E | §7.1.1 | `ea_lifecycle_vectors_game.json` (6/6 groups `identical`), `ea_sequence_vectors_game.json` (9/9 groups `identical`) | Consistent (`ea_sequence_matches_0474_vectors`) |
| `CG[SX/SY]` canvas sizing (not scaling) | §7.1 | `render_compositor_vectors_game.json` group `r2_normal_file_sx_sy` (`identical: true` in `render_compositor_vectors_game_diff.json`) | Consistent (`resolve_layer_size`) |
| Alpha-0 → `(128,128,128,0)` decode normalizer | §7.1 | `p0_redeclare_vectors_game.json` | Consistent (`decode_asset`) |
| Page clear / full stop / `TEXT` no-clear | §5 | `text_state_vectors_game.json` (6/6 `identical`) | Consistent (`PageClear`) |
| Control-flow stacks (port `RETURN` truncation differs on unbalanced frames) | §6.1 | `flow_command_vectors_game.json` (21/21 `identical`), `flow_sequence_vectors_game.json` (12/12 `identical`), `p0_flow_let_ops_vectors_game.json` (`return_without_frame` group `identical`) | Consistent on tested vectors (`apply_if_break`, `canonical_loop_limit`, `loop_continues`); `op_return` truncates IF/LOOP stacks |
| `INT`/`FLT`/`STR` redeclaration | §15.2 | `p0_redeclare_vectors_game_diff.json` (`identical_cases: 2, compared_cases: 2, differing_leaves: 0` — groups `transparent_normalisation` and `redeclaration` both `identical: true`; twins `normalise: 0x4265b0`, `int: 0x43f7a8`, `flt: 0x43d3c8`, `str: 0x448fbc` on game) | Consistent (`reset_declared`) |
| `COPY` vs `COPY2` fields and `CGINFO[COLOR]` | §7.1.1, §7.4, §7.10.2 | `cgact_matrix_vectors_game_diff.json` (41/41 `identical`); `render_residual_vectors_game.json` — `render_residual_vectors_game_diff.json` has only 2 differing leaves, `r6_save_thumbnail.euphoria_112x84.compressed_len` (`1545` SDK vs `1546` game) and `r6_save_thumbnail.euphoria_112x84.total_slot_bytes` (`1557` vs `1558`) from the game `.sd` header layout (§9); `COLOR` pixel values match | Consistent on tested fields (`copy_attributes` in `crates/yu-gfx/src/state.rs`) |
| CPU blend kernels | §8.3.3 | `cpu_blend_grid_game_diff.json` (`cpu_blend_grid`: 22,010/23,040 identical, 1,030 differ; `cpu_blend_rows`: 1,142/1,200 identical, 58 differ; `cpu_blend_capture`: 66/76 identical, 10 differ; `cpu_blend_transition`: 798/798 identical); `p1_math3d_and_blends_vectors_game_diff.json` (`euphoria_hd_math3d` identical, `cpu_compositor_blends.mode5_screen.cases.0.rgba` differs `[149,200,244,255]` SDK vs `[149,200,243,255]` game) | Exact integer row kernels (`engine_row.rs` `KernelBuild::Game`) pinned on both `soft` and `wgpu` with 0 tolerance (§8.3.3) |
| `LET` compound operators | §15.3.1 | `p0_flow_let_ops_vectors_game.json` (`0x7e49b0`/`0x7e49d4` from init `0x45cb94`); diff 3/4 groups `identical` (only `0.1 %= 0.2` #DE address differs) | Closed (`let_compound_ops_match_the_0474_operator_table`); keeps value on `0.1 %= 0.2` instead of faulting |
| Keyword range kinds | §4.1 | `p0_arg_range_vectors_game.json` (2/2 `identical` for evaluated behavior) | Documented policy: converts floats, does not enforce `kind` ranges |
| Float-typed integer keywords | §4.1 | `p0_arg_range_vectors_game.json` | Closed (`trunc_f64_to_i64`, `float_typed_integer_keywords_truncate_toward_zero`) |
| Compound `*=`/`/=` on `CG` (`/=0` keeps) | §7.1 | `ea_sequence_vectors_game.json` (`cg_alpha_operator_matrix` `identical: true`) | Closed for `CG` |
| Whole-cell glyph bounds, `X<0` clamp | §7.10 | `bno_command_vectors_game.json` (6/6 `identical`, incl. `right_edge_rejects_whole_cell`) | Closed (`ImageGlyph::paint`, `GlyphImage::draw_onto`) |
| `FPS[SKIP]` frame skip | §8.3.1 | `render_frame_timing_vectors_game.json` (`frame_skip_0x5b3600` `identical: true`, 4/4 groups identical) | Closed (`Vm::take_skip`, test module `frame_skip` in `crates/yu-engine/tests/engine/frame_skip.rs`) |
| Masked transition reads and alpha | §8.4 | `p0_transition_mask_vectors_game.json` (3/3 `identical`); compositor `r2_mask_transition_tid_ta` in `render_compositor_vectors_game_diff.json` differs on 3 pixel leaves (`[69,79,89,222]` SDK vs `[70,80,90,223]` game etc., alpha-blend rounding — §8.3.3) | Exact masked row kernels on both `soft` (`MaskedRowStream`) and `wgpu` (`engine_masked_row` in WGSL `engine_row_dispatch.wgsl`) with 0 tolerance (§8.4) |

`SIZE4` value selects kernel (`4` box filter, `1` mode-41 supersampler, §7.9.3/§7.9.4): port maps `1` to
`ImageAction::SizeSupersample` and `4` (or omitted `SIZE4`) to `ImageAction::SizeBox`, reporting
`IMAGEOP_UNSUPPORTED` for other values and leaving target untouched (`[P]`, pinned by
`size4_value_selects_box_filter_or_supersampler` in `crates/yu-gfx/tests/state/size4.rs`, plus skip-on-
upscale conditions in `cgact_image`). `default_paths_game.json` (checked by
`default_paths_are_identical_on_the_game_build` in `crates/yu-gfx/tests/surface/default_paths.rs` and
`profiles_match_the_startup_kernel_selection` in `crates/yu-gfx/tests/surface/sampled_kernels.rs`)
pins engine `SIZE2`/`SIZE4` profile selection; `size2_remalloc_reuse` in
`crates/yu-render/tests/soft/imageop/matrix.rs` compares only `scale::bilinear` output pixels against the
recorded engine pixels (it does not test buffer-pointer reuse, and `CG[REMALLOC]` in the port is stored
in `layer.extra` without a SIZE allocator reader, §7.9.1–§7.9.2) (`[U]`).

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

### 15.5 Remaining uncovered items and explicit boundaries [S, U, C, P]

Kernel pixel behaviors verified in §7 are closed `[U]` on both builds within their documented input
domains (`SAIDO` full `SET`, `SIZE2` both paths, `SIZE4` box and mode 41, `RESIZE`, `BNO`/`FONT`,
`ROTATION`). Original-state reachability is stated precisely (not conflated with kernel domain):

- **`SAIDO` (`[C]`):** handler rejects `SET > 256`; `SET` domain `0..256` is kernel-tested. Compiled
  `es.CM.SD.SET` calls in Euphoria pass `32` and `128` (§7.8.1); `LOAD` restores saved slot `1084`
  without clamping (§7.8.1). Therefore `SET = 32` (and `128`) is reachable in normal compiled calls,
  other `0..256` values are reachable via save-data restoration, and values `> 256` are rejected by
  the command handler. Port keeps full `0..256` kernel behavior (`[P]`).
- **`ROTATION` (`[C, S]`):** `SET = (360 * 1000000) − slot_3435` where slot `3435` is assigned in
  `es_sprite.yst` L7407 (`FLT`) from the sum of two array elements, and slot `3435` is **not** a
  `YSVR` initial-data record in `ysv.ybn` (§7.9.5); strings `es.SP.RZ.SET` and `es.EF.COM.RZ` do not
  occur in YSTB bytecode, and rotation argument packets using `DNO = +48` or `+71` do not occur in the
  corpus. Nonzero `ROTATION` kernel paths are implemented in port for save/LOAD and variable-state
  generality (`[P]`).
- No original bitmap glyph atlas ships as a standalone image asset — any port atlas is a port-owned
  asset contract (`[P]`).

Outside deterministic pixel-verification scope (`[P]` policy boundaries):

- **Shader blend modes `4, 8, 10–18`** in `DXDRAW` presenter: states recorded `[S]`; shader pixel
  programs are not reimplemented in the software path; **0 literal corpus sites** (`[C]`, §8.2).
  Port keeps explicit unsupported/unverified diagnostics per mode.
- **Windows GDI glyph pixels and decoded movie pixels:** out of scope (Switch host has no Windows GDI
  and cannot guarantee identical GDI rasterization or video decode). GDI vectors validate calls,
  metrics, layout, caches, and structure only (`[U]`); movie commands are verified at metadata, query,
  and layer-structure level (`[U]`).
- **wgpu scaled-layer screen pixels:** drawn by GPU sampling so interpolated values follow GPU filter
  rounding rather than integer CPU kernels. Materialized results (`COPY2`/`SAVE` snapshots,
  command-time freezes, `bilinear_hundredths` CPU results) are bit-exact on CPU semantics (`[P]`).
- **Engine memory-corruption / external-fault inputs:** 4 KiB+ string temp-slot overflow, break/
  continue `n > depth + 1` (`d < 0`), missing required `TRANSITION`/`TRANSITION2` targets, `0.1 %= 0.2`
  `#DE`, and null/unloaded COM/media object dereferences documented in §15.3/§15.6 — these fault or
  corrupt memory in the original (`[S]`/`[U]` boundary); port uses safe explicit policies or
  diagnostics rather than emulating crashes (`[P]`).

**Whole-exe Wine startup boundary (observed in Wine, not claimed as Microsoft Windows behavior and not
claimed to reach first screen):** running `euphoriaHD.exe` and `yu-ris.exe` end-to-end under `xvfb-run`
in a bare Wine 9.0 `win32` prefix (working directory containing the exe plus read-only symlinks to
mounted `game/` data files, zero `.text` or memory byte patches, debugger `--mode observe` with hardware
execution breakpoints only) records:

- `euphoriaHD.exe` creates its main window and then calls reporter 0 `0x45eef0` with code `0x18786`
  (`100230`, `yse.ybn` layer-set-missing error) and `flag = 1` from call site `0x4232de` inside the
  layer-set lookup function `0x423145` (invoked by `CG`/`CGACT` paths such as `0x420976`); stop byte
  `[0x7e459c]` becomes `1` and a modal `IDD_YSE` `#32770` dialog remains open at 20 s.
- `yu-ris.exe` calls reporter 3 `0x45cb9c` with code `0xdbfa6` (`901030`, an internal memory-leak
  diagnostic slot in `yse.ybn`) and `flag = 1` from call site `0x454f33` inside the script-list/manifest
  loader function `0x454e08` (which references `ysbin\yst_list.ybn` at `0x7e59b0`); stop byte
  `[0x7e05e8]` becomes `1` and a modal `IDD_YSE` dialog remains open at 20 s.
- Whole-exe first-screen gameplay VM execution in Wine is **not verified** and **not claimed**
  (`reached_first_screen_gameplay_vm = false` in `claims/wine_trace_summary.json`); Wine also logs ALSA
  sound-device errors and `Microsoft.Windows.Common-Controls` manifest warnings. Gameplay-level command
  behavior is verified via the mapped-PE W1 cases and W2 scheduler slices instead.

### 15.6 Corpus-driven command audit and remaining command semantics [S, U, C, P]

`audit_corpus_coverage.py` scans **588** scripts (**182,233** commands, **70** distinct commands) into
`corpus_coverage_audit.json` with each `(command, keyword_set)` pair and representative site
(`[C]`); positional commands (`LET`, `IF`, `RETURNCODE`, `S_INT`, …) form one `(none)` set. Script
`--coverage-files` compares against `EUPHORIA_COMMAND_COVERAGE` first-hit events from `euphoria-perf`;
`--harness-coverage` merges `uc_coverage.py` handler-entry keyword files. Values read directly from
`corpus_replay_coverage.json`: `corpus_pairs` = **374**, `executed_pairs` = **212**, `uncovered` = **162**
(`uncovered_in_loaded_scripts` 154 + `uncovered_in_unloaded_scripts` 8), `uncovered_classes` =
**`{"suite": 92, "suite-atoms": 70}`** (92 exact suite-executed and 70 every-keyword-atom
suite-executed). `corpus_unreachable.json` exists and parses to **`{}` (an empty JSON object)** —
there are no documented unreachable pairs. Rust consumer test
`crates/yu-host/tests/corpus_replay_coverage.rs` reads `corpus_replay_coverage.json` (`[P]`).

Command semantics below were executed with `uc_cmd.py` (`CmdHarness`: real handler machine code,
variable store, evaluator table). Where a `*_game.json` or `*_game_diff.json` is cited, behavior is
`[U]` on both builds (with any differing leaves stated); rows citing SDK-only JSON are `[U]` SDK +
`[S]` static cross-check on game. Full handler addresses per build are in §3.1 and globals in §1.

| Command / subsystem | Verified behavior | Evidence `[U]` (and parity scope) |
| --- | --- | --- |
| **`VARACT`** (309 corpus sites `[C]`) | `DIMSIZE=n` reallocates and zero-fills on growth, truncates on shrink (`+=`/`-=` adjust size). `PUSH=n` shifts right from 0-based `n` and zeroes slot `n`; `POP=n` shifts left and zeroes tail (string arrays same). `COPY`/`CUT` with `POS`/`LENGTH` count **CP932 characters** (1-based; `POS=0` acts as `1`). `UPPER`/`LOWER` fold ASCII half-width letters only. `UPPER2`/`LOWER2` use CRT `CharUpperA`/NLS — host NLS boundary; port `fullwidth_case` is a port contract for Japanese NLS (`[P]`). | `p1_var_save_vectors.json` and `p1_var_save_vectors_game.json`; `p1_var_save_vectors_game_diff.json` has **`differing_leaves: 0`** (`[U]` both builds, `varact` game twin `0x44d3b8`). |
| **`VARINFO`** (114 corpus sites `[C]`) | `LENGTH` counts CP932 characters; `STRTYPE` returns `1` (single-byte first char) or `2` (double-byte), with empty string raising `0x18c4a`; `SEARCH` with `STR`/`NO` scans 1-D string array from 0-based `NO` returning index or `−1`. | `p1_var_save_vectors.json`, `p1_var_save_vectors_game.json` (`differing_leaves: 0` — `[U]` both builds; game `varinfo` twin `0x44ed04`). |
| **SAVE arrays** | Slot header `[0,1,0,0]` + `u32(comp_len)` + `u32(raw_len)` followed by zlib stream over `u32(vtype) u32(ndims) u32 dims[] u32(payload_len) payload` (SDK serializer `0x445b34` + zlib `0x482b04`; game serializer `0x446a6c` (`save_serializer` twin) + zlib `0x484eb0` — all four verified as exact instruction starts in their respective PE `[S]`). 2-D `INT`, 1-D `FLT`, 1-D `STR` (CP932 and empty) round-trip exactly. | `p1_var_save_vectors.json`, `p1_var_save_vectors_game.json` (`differing_leaves: 0` — `[U]` both builds; thumbnail `.sd` slot header difference is separate, §9). |
| **`WORD` / `FONTINFO`** | `WORD` appends raw argument bytes with per-char style snapshot via lead-byte table `0x5960a0` (SDK) / `0x5970a0` (game); advance is **`requested_width / (2 − lead)`** — `width/2` for 1-byte (`lead = 0`), **full `width`** for 2-byte (`lead = 1`) (§5); overflow `cur_len + len − 1 >= 0x1ffe` raises `0x18e70` (`102000`). `FONTINFO` reads live style fields `SX`/`SY` (`text_ctx+0x20/+0x24`), `COLOR`/`COLOR2` (`+0x28/+0x2c`), `ANTIALIASING` (`+0x34`). | `p1_word_font_math_win_vectors.json`, `p1_word_font_math_win_vectors_game.json`; diff `p1_3_word_style_snapshot` and `p1_3_fontinfo` both `identical: true` (`[U]` both builds). |
| **`MATH` / `MATH3D`** | `MATH` trig/`SQRT`/`RND` (MT19937) and **`MATH3D` position-scale difference** (SDK `1.0` vs game `1.28` `fmul`, sole differing leaf `math3d_out_31_34`). Full engine, evidence, and port details below. | `p1_word_font_math_win_vectors.json`, `p1_word_font_math_win_vectors_game.json`, `p1_word_font_math_win_vectors_game_diff.json` (`[U]` both builds); `p1_math3d_and_blends_vectors.json` (`euphoria_hd_math3d` model-vs-exe on game). Port `math3d_project` (`crates/yu-vm/src/vm/handlers/media_info/math3d.rs`) takes `pos_scale` and `op_math3d` (`crates/yu-vm/src/vm/handlers/media_info/math3d.rs`) passes `self.math3d_position_scale`, writing `31..34` (as `Float`, or `trunc_f64_to_i64` for `Int` targets). `crates/yu-engine/src/math3d_scale.rs` `detect` auto-detects the unique `1.28` double constant with exactly 6 VA references in game-style exes (`REFS = 6` in `crates/yu-engine/src/math3d_scale.rs`, entry points `math3d_scale::detect` and `math3d_scale::detect_in_exe`), default scale `1.0` (`BootConfig::default()` `math3d_position_scale: 1.0` in `crates/yu-vm/src/vm/config.rs`) (`[P]`). |
| **Sound / movie volume and pan** | Volume `v` (`0..256`) → `round(log10(v/256)*4000)` clamped `[-10000, 0]`, `v=0` → `-10000` (amplitude gain `(v/256)^2`). Pan `p` (`0..512`): `gauge = p` for `p ≤ 256` else `512 − p`, dB scaled by `log10(gauge/256)` to left/right; `p<0` or `p>512` resets centre (`0` dB). Port `pan_hundredths_db` matches (`[P]`). Game twin helpers `0x41c8d0` (volume), `0x41ca40` (pan), `0x444f70` (movie volume). | `p2_system_media_vectors.json` and game diff (`p2_system_media_vectors_game_diff.json` `identical_cases: 9, compared_cases: 9, differing_leaves: 0` — `[U]` both builds). |
| **`FPS` / `INPUT`** | `FPS[SET=n]` stores `[0x5966d0]` (`0x5976d0` game); `FPS[SKIP=1]` sets `[0x5966d4]` (`0x5976d4` game) consumed by frame pacing (§8.3.1 — skips compose/present/dirty-clear while running VM/flush and pacing/menu updates, then updates skip flag for next frame). `INPUT[KEY/PAD/MOUSE]` writes device-enable bytes; enabling MOUSE from `0` shows cursor. Handlers `FPS` `0x43dba0`/`0x43e87c` and `INPUT` `0x43ea14`/`0x43f6f0` (`§3.1`, slots 23 and 35). | `p2_system_media_vectors.json` + `_game` diff (`9/9 identical` — `[U]` both builds). |
| **`MOUSE`** (never waits; stores window/global state only) | Writes mouse mode, timing, and cursor state globals only (never waits). `MODE` range, exact `CURSOR` `1..13` IDC mapping, and handler addresses below. | `p2_mouse_vectors.json` and `p2_mouse_vectors_game_diff.json` (`identical_cases: 6, compared_cases: 6, differing_leaves: 0` — 6/6 groups identical on game, `[U]` both builds; `CURSOR` mapping table above is `[S]` from `0x443580`–`0x443933`). |
| **`MOVIEINFO` / `YMVINFO` / `TASKINFO` / `SYSTEM`** | `MOVIEINFO[VOLUME]` reads `0x596780` (`0x597780` game). `YMVINFO[NUM/SX/SY/FPS]` reads YMV globals. `TASKINFO` (`0x449f8c` SDK / `0x44b2e0` game): `LINE` current frame source line, `LINE0` root frame line, `FILE` writes script path into the `LET` string variable (`SCRIPTPOS` is a separate full-`ctx` stack serializer to `LET` — §15.6.2). `SYSTEM[SX=n SY=m]` (`0x448148`/`0x449128`, `SYSTEM` slot 76 both) writes screen globals and resizes window `0` (`win+0x0c/0x10`), ignoring nonpositive values. | `p2_system_media_vectors.json` + game diff (`9/9 identical` — `[U]` both builds). |
| **`FILEINFO`** | `EXIST` script-visible value is `1` present / `0` missing on both builds (`[U]`), but **internal VFS convention differs `[S]`**: SDK (`0x43ab60`) normalizes `/`→`\` and checks lookup at `0x43ba95` treating nonzero as present; game (`0x43ac20`) calls VFS lookup `0x43b704` with `/` path in `ECX` returning status `0` for present and maps status `0`→`1`, `1`/`-1`→`0`. `RELATION` calls Win32 `FindExecutableA` (IAT `0x56d278` SDK, verified import name) and trims trailing space; Switch port returns empty association (`[P]`). | `p2_system_media_vectors.json` + game diff (`9/9 identical` for tested probes — `[U]` both builds; VFS path convention is static `[S]`). |
| **`TASK` / `TASKEND` via system media suite** | `TASKEND[ID]` (`0x449c90` / `0x44afe4`, `TASKEND` is SDK slot 78 / game slot 79 per §3.1) unlinks task via `0x449f14`/`0x44b268`. `TASK[SCRIPTPOS=s]` (`SCRIPTPOS` = keyword index `35` of `TASK`, string argument) deserializes `s` into the target task's `ctx` (`IF`/`LOOP`/`GOSUB` stacks, `pc`, and script id on valid restore), returning `0` on normal restore as well as on snapshot-rejected error paths, and `-1` when `DESER` returns negative (§15.6.2). `TASK` creation and Z ordering verified in flow suites (`§6.1`–`§6.2`). | `p2_system_media_vectors.json` + game diff (`9/9 identical`), `flow_sequence_vectors.json` + game diff (`12/12 identical`) (`[U]` both builds); §15.6.2 read-only `[U]` reproduction both builds. |

**MOUSE handler details (`0x443374` SDK / `0x4440a4` game) `[S, P]`:**

- `MOUSE` keywords, globals, and `CURSOR` resource mapping

  Keywords (`ysc.ybn` slot `55`, 11 keywords with `kind`/`flag` verified `[S]`): `0 MODE` (`kind = 4`
  range `0..2` — so `MODE` `>2` or `<0` is rejected by the **decoder** with `0x18a88` before handler
  entry), `1 TIME` (`kind = 1` `>=0`), `2 MOVE` (`kind = 3` `0..1`), `3 CLICK` (`kind = 3`), `4 WHEEL`
  (`kind = 3`), `5 X` (`kind = 26` client width), `6 Y` (`kind = 27` client height), `7 CURSOR` (`kind = 12` `0..256`),
  `8 HX` (`kind = 12` `0..256`), `9 HY` (`kind = 12` `0..256`), `10 ID` (`flag = 1`
  string). Handler `[S]` (`0x443374` SDK / `0x4440a4` game, slot `55` both): `MODE=0`
  (`0x4433be`–`0x4433e8`) if `[0x59675c] == 1` sets cursor flag `[0x7e05dc] = 2` and clears
  `[0x59675c]`, sets `win[+0x2b9]` and bytes `[0x596764]` and `[0x596760]` to `0`; `MODE=1` branch at
  `0x443870` and `MODE=2` branch at `0x443852` write `[0x596760]` (mode byte; game twin `0x597760`
  verified at game `0x444118`) and `[0x596764]` (game `0x597764`, game `0x444113`) with `[0x59675c]` =
  cursor-hide/auto state byte (game `0x59775c`, game `0x4440f4`/`0x444104`); `[0x7e05dc]` cursor flag
  = game `0x7e4590` (paired at `0x4433cd`). `TIME` stores low 32 bits raw at `0x596768` / `0x597768`
  (`0x443423`, game `0x444153` — idle timeout, not a `WAIT`). `MOVE`/`CLICK`/`WHEEL` store low byte at
  `win+0x2b6`/`0x2b7`/`0x2b8`. `CURSOR` (`0x44356a`–`0x443933`) dispatches on `CURSOR` value `1..13`
  via explicit `cmp`/`je` chain to `LoadCursorA` (`IAT [0x56d2a0]` = `LoadCursorA` verified) resource
  IDs — exact mapping `1→0x7F01`, `2→0x7F02`, `3→0x7F03`, `4→0x7F04`, `5→0x7F82`, `6→0x7F83`,
  `7→0x7F84`, `8→0x7F85`, `9→0x7F86`, `10→0x7F88`, `11→0x7F89`, `12→0x7F8A`, `13→0x7F8B`, and values
  outside `1..13` (including `0`, `14`, `255` — all pass `kind 12` `0..256`) fall through `0x4435f5`
  to default arrow **`0x7F00`**; `CURSOR` omitted (`[0x660ca7] == 0`) skips `LoadCursorA` and proceeds
  to `HX`/`HY`/`ID` (`0x443625`). `HX`/`HY` store 16-bit hotspots (`u16` loads from `kw_val` at
  `0x443630`/`0x443647`); `ID` builds custom cursor from asset name (`0x443662` onwards, string slot
  `[0x660b00]`). `X`/`Y` store window cursor position and warp cursor via Win32 APIs. Port
  `InputState::apply_mouse`, `cursor_frame` follow (`[P]`).

**MATH and MATH3D details (`[S, U, P]`):**

- `MATH` / `MATH3D` engine behavior and port mapping

  `MATH` (`0x440714` SDK / `0x4413f0` game, §3.1): `SIN`/`COS`/`TAN`/`ACOS`/`POW`/`ATAN2` return C
  libm doubles bit-exact on probes (`POW(2,5)` = `32.0`); `POW` calls the statically linked Borland
  x87 `pow` (`0x460b59` SDK, `fyl2x` then `frndint`/`f2xm1`/`fscale` expansion at `0x4666e0`) under
  `0x027F` (53-bit significand), so non-exact `log2(10)*k` products such as `POW(10,15)` yield
  `1000000000000003.5` and truncated `INT` `1000000000000003` instead of exact `10^15` on host `powf`
  (boot array `1146` indices `15..18` in `vm_boot_task_loop.json`, SDK and game identical `[U]`); `ASIN(0.5)`
  within 1 ulp under `0x027F` (§15.7). **`SQRT` is
  `MATH` keyword index `14`** (`kind = 3`, `ysc.ybn` confirmed). `RND[SET=a, SET2=b]` is MT19937
  (state `0x5c5040`, index `0x5966d8` on SDK): `min(a,b) + rand % (abs(b−a)+1)` (seed `5489` vector
  `rnd_mt19937_seed5489_10_20` → `16`). **`MATH3D` build difference `[S, U]`:** handler `0x440d50`
  (SDK) vs `0x441a2c` (game), command slot `47` both (`§3.1`): SDK multiplies camera/position terms by
  `1.0` (no `1.28` `fmul` in `0x440d50..0x4413f0`); game multiplies position terms at `0x441f2c` and
  `0x441f9b` (`fmul qword ptr [0x572570]`, double `1.28` — plus 4 further references at
  `0x4425be`/`0x4425d7` region giving exactly **6** `0x572570` references in the image). For identical
  probe inputs (`p1_4_math_and_math3d` in `p1_word_font_math_win_vectors.json` /
  `p1_word_font_math_win_vectors_game.json`) SDK writes FLT indices `31..34` =
  **`[462.0, 384.0, 100.0, 100.0]`** while game writes **`[434.0, 384.0, 100.0, 100.0]`**
  (`math3d_out_31_34` is the **sole differing leaf** of `p1_4_math_and_math3d` and of the whole
  4-group suite: `identical_cases: 3, compared_cases: 4, differing_leaves: 1`; the other 3 groups
  `p1_3_word_style_snapshot`, `p1_3_fontinfo`, `p1_4_windowinfo` are `identical: true`).
  `p1_math3d_and_blends_vectors.json` group `euphoria_hd_math3d` passes `pos_scale: 1.28` to both
  sides' model checks (`exe_out_31_34 == rust_out_31_34`, e.g. `[181.0, -100.8, 150.0, 80.0]`) — it
  models game projection explicitly rather than comparing SDK vs game exes. `INT` outputs truncate via
  x87 (`fistpll` with RC truncation).

#### 15.6.1 The remaining-command suite (`run_p2_remaining_commands.py`) [U, S]

`p2_remaining_commands.json` and `p2_remaining_commands_game.json` each have **23 top-level command
keys** (`CASES` in script lists 23 tuples: 21 shared command names `S_INT`, `S_FLT`, `S_STR`, `END`,
`SAVEEND`, `MOVIEEND`, `SOUNDEND`, `YMVEND`, `FLASHEND`, `FLASH`, `SOUNDINFO`, `MOVIE`, `YMV`, `MENU`,
`MENUINFO`, `LABELINFO`, `CLIPACT`, `TRAY`, `FILEACT`, `ERROR`, `FLASHINFO`, plus game-only `PRODUCT`
and `SYSTEMINFO`). On SDK, the 21 shared commands execute and `PRODUCT`/`SYSTEMINFO` are recorded as
`{"skipped": "2014-only command (the game table's appended command 99)"}` and `...command 77...`
strings (not executed values). On game all 23 run via startup handler table (`PRODUCT` slot `99`,
`SYSTEMINFO` slot `77`).

Game parity from `p2_remaining_commands_game_diff.json` (`[U]`):

- Summary fields in JSON: `identical_cases: 20, compared_cases: 21, differing_leaves: 3` (note: these
  summary counters count only the 21 shared command groups; `PRODUCT` and `SYSTEMINFO` entries in the
  same file carry `{"skipped": ...}` markers). Per-group `identical` flags: **20 of 21 shared groups
  have `identical: true`**, and only **`FILEACT`** has `identical: false`.
- The **3 differing leaves** are all `FILEACT` `external.site_offset` instruction offsets relative to
  handler entry (offsets relative to the `FILEACT` handler entry — §3.1 SDK `0x43957c` / game `0x4395f4`):
  `FILEACT.FILE+DELETE.external.site_offset` `1275` SDK → `1229` game, `FILEACT.FILE+EXEC.external.site_offset`
  `1904` → `1858`, `FILEACT.FILE+EXEC2.external.site_offset` `1588` → `1542`. All three shifts are
  **exactly `−46` bytes** (`1229−1275 = −46`, `1858−1904 = −46`, `1542−1588 = −46`); the import names
  (`DeleteFileA`, `ShellExecuteExA`) and arguments match. (`FILEACT` handler addresses from §3.1 are
  SDK `0x43957c` and game `0x4395f4`.)

Verified behaviors below are transcribed directly from the JSON entries (`ret: 4294967295` written as
`-1`; `ret: null` means Unicorn stopped at an external API/COM/object-read boundary before the handler
returned — never read as a return value of `0`). All entries below have `errors: []` unless an error
list is explicitly shown; decimal error codes verified against `yse.ybn` (`[S]`):

- **Stub and end commands `[U]`:**
  - `S_INT`, `S_FLT`, `S_STR` (`0+0` case): all `ret = 0`, `vars` unchanged (`{"0": -999}` sentinel
    intact), `global_writes: []` — explicit stub `0x4905c0` (SDK) / `0x445bf0` (game) (`xor eax, eax; ret`).
    Contrast with *unassigned* handler-table slots which point to default error handler `0x4514f0` (SDK) /
    `0x452d28` (game) reporting `0xdbbd2` = `900050` and returning `-1` (§3).
  - `END` (`0x4394dc` SDK / `0x439554` game, slot `12` both): `(none)` writes byte `1` at `0x7e05e8` (`0x439505` `mov
    byte ptr [0x7e05e8], 1`; `gw` shows `[0]→[1]`), `ret = 0`; `END[RESTART]` also writes the low byte of the `RESTART`
    keyword value to `0x7e0284` (`0x439500` `mov byte ptr [0x7e0284], al` — vector used `RESTART=1` so `gw` lists
    `[0]→[1]` at `0x7e0284` plus `0x7e05e8`), `ret = 0`. Game twins verified in game disassembly: `[0x7e4224]`
    (`0x439578`) for `RESTART` and `[0x7e459c]` (`0x43957d`) for the end flag (`[S, U]`).
  - `SAVEEND` (`(none)`), `MOVIEEND` (`(none)`), `SOUNDEND` (`ID`), `YMVEND` (`(none)`): all `ret = 0`,
    `global_writes: []`, `vars: {}` (for `SOUNDEND` case `vars` unchanged).
  - **`FLASHEND` (`(none)`):** `ret: null` — stops at `user32.dll!DestroyWindow` import fetch at
    `site_offset: 35` (external Win32 boundary; does **not** return `0` inside Unicorn). On game the
    `FLASHEND` group is `identical: true` in the diff (same `DestroyWindow` boundary).
- **`MENU`, `MENUINFO`, `LABELINFO` `[U]` (all `identical: true` on game):**
  - `MENU` `ID+NAME+Z` and `ID+NAME+Z+CODE`: **`ret = -1` with `errors: []`** (no error code reported).
  - `MENU` `ID+Z+E`, `ID+Z+A`, `ID+Z+CHECK` (missing `NAME`): **`ret = -1` with error `100260`**
    (raised via `0x45cb10` in SDK JSON `errors: [["0x45cb10", 100260]]`; `yse.ybn` text is the
    missing-`NAME` message — code `0x187a4` = `100260`). Script-visible `MENU` layers created with
    `NAME` and valid combinations require full asset/state setup beyond these minimal vectors.
  - `MENUINFO` (all 7 cases `LET+ID+A`/`NAME`/`EXIST`/`Z`/`E`/`CHECK`/`CODE`): all `ret = 0`, `LET`
    written to `0`, no error.
  - `LABELINFO`: `#+LET+EXIST` → `ret = 0`, `vars` has `LET: 1` (and input `EXIST` untouched at `-999`);
    `#+LET` (without `EXIST`) → `ret = 0`, `LET` left unchanged at `-999` (`vars: {"LET": -999}`) —
    confirms without `EXIST` it writes nothing.
- **`SOUNDINFO` and `FLASHINFO` `[U]` (both `identical: true` on game):**
  - `SOUNDINFO` (all 6 cases with `LET`): `ret = 0`, `LET` written to `0`, `errors: []`.
  - `FLASHINFO` (all 5 cases with `LET` — `PLAY`, `X`, `FRAME`, `TOTALFRAME`, `VAR`): `ret = 0`, `LET`
    written to `0`, `errors: []`. (Corpus notes for these info commands live in §11.)
- **`FLASH` and `YMV` `[U]` (`identical: true` on game):**
  - `FLASH` `FILE+PLAY`: `ret = -1`, `errors: [104060]` (`0x1967c`, `yse.ybn` `ファイルが存在しません`),
    and writes globals `0x7e057c` `0→1024` and `0x7e0580` `0→768` before failing file open; ActiveX/COM
    Flash playback is a Windows host boundary.
  - `YMV` `ID+FRAME` and `ID+FILE` (unloaded layer ID): both **`ret = -1` with error `101250`**
    (`0x18b82` = `101250`, `yse.ybn` `指定したレイヤ[ID=%s] が見つかりません` — distinct hex `0x18b78`).
- **`MOVIE`, `CLIPACT`, `TRAY` `[U]` (`identical: true` on game):**
  - `MOVIE`: `VOLUME` `ret = 0`; `PLAY` `ret = 0` (`PLAY` argument slot (`kw_pos` entry) untouched);
    `X+Y+SX+SY` `ret = 0` and writes dwords at `0x7e050c`, `0x7e0510`, `0x7e0514`, `0x7e0518` on SDK (`MOVIE`
    handler `0x443b7c` writes them, e.g. `0x443bd6` / `0x443d03` reference `0x7e050c`) from `0` to `1` —
    game globals `0x7e44bc`, `0x7e44c0`, `0x7e44c4`, `0x7e44c8` verified in game `MOVIE` handler `0x4448ac`
    (`0x444906`/`0x444946`/`0x444986`/`0x4449c6` stores) (`[S]`); `FILE` has **`ret: null`** with `external`
    kind `object`, `fault: read` (null/unloaded media object dereference — external boundary).
  - `CLIPACT`: `TEXT` (get) `ret = 0`; `TEXT+SET` has **`ret: null`** stopping at import
    `kernel32.dll!GlobalAlloc` fetch (`site_offset: 113`, arg `flags = 0x42 = 66`) — clipboard memory
    allocation is the external boundary.
  - `TRAY`: `E` alone → **`ret = 0`** (no external call); `E+NAME+ID+MENUID` → **`ret: null`** with
    `external` kind `object`, `fault: read` (shell notify icon / menu COM object dereference — external
    boundary; not `ret = 0` and not an explicit import fetch).
- **`FILEACT` `[U]` (`identical: false` on game only in the 3 `site_offset` integers above):**
  - `FILE` (`ret = 0`), `FILE+PARAM` (`ret = 0`), `FILE+CGCASH` (`ret = 0`), `FILE+SOUNDCASH`
    (`ret = 0`) all return `0` with no external boundary and no variable/global writes.
  - External API/COM boundaries with `ret: null`:
    `FILE+FILE2+COPY` → `kernel32.dll!CopyFileA` (`site_offset` `1207` SDK);
    `FILE+DELETE` → `kernel32.dll!DeleteFileA` (`1275` SDK / `1229` game);
    `FILE+EXEC` → `shell32.dll!ShellExecuteExA` (`1904` SDK / `1858` game);
    `FILE+EXEC2` → `shell32.dll!ShellExecuteExA` (`1588` SDK / `1542` game);
    `FILE+CREATE` and `FILE+FOLDER` → `external` kind `object`, `fault: read` (shell COM object
    dereference, `site_offset: null`).
  - `FILE+ID+JPG`, `FILE+ID+PNG`, `FILE+ID+BMP`: all **`ret = -1` with error `101250`** (same missing
    layer ID error code `0x18b82`).
- **`ERROR` `[U]` (`identical: true` on game):** cases `COM_CG`, `NO`, `SET`, `COM_CGACT`, `COM_CLIPACT`
  all record `ret = 0`, `global_writes: []` in this harness (sets the per-command strict flag table byte
  `[0x665a41 + cmd − 1]` used by `§15.1` / `CG` probe — `0x45aa4c` handler region `[S]`; harness
  `global_writes` filter records only tracked ranges).
- **`PRODUCT` and `SYSTEMINFO` (game-only commands, `ysc.ybn` slot `99` and `77`) `[S, U]`:**
  - `PRODUCT` (game handler `0x452b38`, **32 keywords** in `ysc.ybn` slot 99: `COM` (`kind 1`), `LET`
        (`kind = 1` for `COM`), `LET` (`kind = 0`), `PINT`…`PINT10` (`kind = 0`, 10 keywords),
    `PFLT`…`PFLT10` (`kind = 0`, 10 keywords), `PSTR`…`PSTR10` (`flag = 1, kind = 0`, 10 keywords)
    — count `1 + 1 + 10 + 10 + 10 = 32` and kinds verified directly from `ysc.ybn`): game JSON cases
    `COM+LET`, `COM+LET+PINT`, `COM+LET+PSTR` all record **`ret: null`** with `errors: []`, `LET` still
    at `-999`, and `external` kind `object`, `fault: read` — they stop at an external COM object read
    before producing a script-visible return value. No success `[U]` result is claimed for `PRODUCT`;
    SDK has no `PRODUCT` command; SDK slot **98** is the compiler placeholder `");"` whose 32 keywords are all named
    `");"`, while game places `PRODUCT` at slot 99 and `SYSTEMMODE` at slot 100 (§3.1–§3.2).
  - `SYSTEMINFO` (game handler `0x449594`, 5 keywords `SCRIPTFILE`, `SCRIPTNUM`, `TEXTNUM`, `NO`,
    `LET`): all 3 game cases (`NO+LET+SCRIPTNUM`, `NO+LET+TEXTNUM`, `LET+SCRIPTFILE`) record
    **`ret: null`** at an external `object` read boundary (`LET` remains `-999` in JSON). Static
    disassembly semantics are documented in §5; no successful Unicorn return is claimed here.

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

Three snapshot mechanisms must be kept distinct: variable/image save files (`SAVE`/`LOAD`, §9 and [`§9.1`](05-save-corpus-and-port.md#91-load-restores-one-variable-or-one-layer-image-s-u-c)),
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
writes `reverse/evidence/`; summary JSON optional under `reverse/.work/results/`). Guide: [`08-reproducing-and-verification.md`](08-reproducing-and-verification.md#174-verifying-the-documentation-against-the-engine).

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

**Exact `SCRIPTPOS` byte format (`[S, U]` with nonzero mutually distinct probes on both builds):**

Verification probe used `if_depth = 3`, `D_byte = 4`, `loop_depth = 2` with all fields non-zero
and mutually distinct: IF loop snapshots `0x11, 0x12, 0x13`, `if_pc`
`0x11223344, 0x12233455, 0x13344566`, `endif_pc` `0x55667788, 0x56677899, 0x576689AA`; `+0x24c`
= `0x77`; GOSUB `if_snap` `0x31`…`0x34`, `loop_snap` `0x41`…`0x44`, `ret_pc`
`0xDEADBEEF, 0x01020304, 0x89ABCDEF, 0xFEDCBA98`, `ret_script` `0x1234, 0xBEEF, 0x00FF, 0xABCD`;
LOOP `if_snap` `0x61, 0x62`, `body_pc` `0x12345678, 0x9ABCDEF0`, `exit_pc`
`0xCAFEBABE, 0x0BADF00D`, `counter` `0x1122334455667788` and `-5`, `limit` `0x8000000000000000`
and `0x7FFFFFFF`; trailing `+0xb98 = 0x55`, `+0x7ffc = 0xA1B2C3D4`, `+0x8010` `pc` =
`0x01020305`; script name `data\script\eris\test.yst` of byte length `L = 25`. Produced string
byte length and `SER` return `eax` were both `269` on SDK and game (`8 + 2 + 54 + 2 + 2 + 80 + 2 + 68 + 26 + 25 = 269`),
and field-by-field decoding matched every input field below.

Encoding alphabet and exact decoding arithmetic (`[S]` from aligned instruction blocks; verified
on complete `DESER` machine code in Unicorn on 2,000 random `u32` character octets including
digits and arbitrary non-NUL bytes, 2,000 random `u16` character quads, and all 65,536
`(c0, c1)` byte pairs for `u8` (including `0x00`) with 0 mismatches on both builds):

- Header bytes `0`…`7` are the raw 8 bytes `01 02 03 04 05 06 07 08` (checked via two dwords
  compared against `0x04030201` and `0x08070605` at `0x448da3`–`0x448db7` SDK). After byte 7,
  fields are sequences of **2-character groups**. When serializing numeric byte `b`, `SER` emits
  `chr(0x61 + ((b >> 4) & 0xF))` then `chr(0x61 + (b & 0xF))` — i.e. `'a'` (`0x61`) through
  `'p'` (`0x70`).
- `DESER` **does not check character range** and takes no length parameter. For a 1-byte group
  with input bytes `(c0, c1)`, the decoded byte stored is
  `val8(c0, c1) = (((c0 - 0x61) << 4) + (c1 - 0x61)) & 0xFF` (implemented as `dec` or
  `add -0x61` on zero-extended byte reads, `shl` by `4`, sum, truncated to `dl`). Measured
  results for the `ctx+0x24c` group: `'aa'` → `0x00`, `'ap'` → `0x0F`, `'pp'` → `0xFF`, `'az'` →
  `0x19`, `'00'` (`0x30, 0x30`) → `0xBF`, `('0', 'a')` (`0x30, 0x61`) → `0xF0`. NUL bytes inside
  fixed-length character runs are read like any other byte (the cursor advances by computed
  offsets, never testing NUL).
- For a 32-bit (`u32`) field encoded as 4 groups MSB byte first (8 characters `s[0]`…`s[7]` at
  consecutive character positions), let `d[k] = s[k] - 0x61` for `k = 0`…`7`, and `sx8(x)` mean
  truncate `x` to 8 bits and sign-extend to 32 bits. `DESER`'s exact `u32` result is the sum
  modulo `2^32` of these 8 contributions:

  - `k = 0` and `k = 1`: `((d[k] & 0xFF) << (28 - 4*k)) & 0xFFFFFFFF` (shifts `28` and `24`;
    machine code does `dec edx` on zero-extended `s[0]` at `0x448e80` and `add edx, -0x61` on
    zero-extended `s[1]` at `0x448e73`, then `shl` by `28`/`24` — `shl 28` keeps only the low 4
    bits where `d[0]` and `s[0]-1` are congruent mod `16` because `0x60` is a multiple of `16`,
    and `shl 24` keeps only the low 8 bits of `d[1]`);
  - `k = 2`…`7`: `(sx8(d[k]) << (28 - 4*k)) & 0xFFFFFFFF` (shifts `20, 16, 12, 8, 4, 0`, each
    read via `movzx` → `add -0x61` → `movsx edx, dl` → `shl`).

  When all 8 characters are in `'a'`…`'p'`, `d[k]` is `0`…`15` and the formula reduces to
  ordinary big-endian `u32` decoding (`0xDEADBEEF` encodes as `'noknloop'`, groups
  `0xDE, 0xAD, 0xBE, 0xEF`, round-trips to `0xDEADBEEF`). With non-`'a'`…`'p'` bytes, the `sx8`
  terms for `k = 2`…`7` carry or borrow into higher bits (for example `'0'` gives `d = -49`), so
  this exact expression must be used instead of a naive per-byte mask.

Field order and character widths. Throughout, `int8(b)` means the signed 8-bit interpretation of
byte `b` (`b` if `b < 128` else `b − 256`), and offsets are character offsets from the start of
the whole string. Cursor `ecx` (relative to string pointer `ebp`) advances by exact machine-code
constants: `ecx = 0xa` (`10`) before the IF loop (`0x448de2`) or on negative `if_depth` (`0x44959e`),
`add ecx, 0x12` per IF frame (`0x448f1d`), `add ecx, 4` after the two groups `+0x24c` and
`D_byte` (`0x448f69`), `add ecx, 0x14` per GOSUB frame (`0x449096`), `add ecx, 2` past
`loop_depth` (`0x4490ca`), and `add ecx, 0x22` per LOOP frame (`0x44932a`). Writing `if_byte`
for the decoded `if_depth` byte `val8` and `loop_byte` for the decoded `loop_depth` byte `val8`,
with `pos_d = 12 + 18*max(0, int8(if_byte))` (verified at `if_byte` =
`0x00, 0x01, 0x03, 0x04, 0x40, 0x7F` giving `pos_d` = `12, 30, 66, 84, 1164, 2298` and at
negative `if_byte` = `0x80, 0xC0, 0xFF` giving `pos_d = 12` on both builds):

1. `if_depth` (`ctx+0xa`) — `2` chars (offsets `8`…`9`), decoded via `val8` then `movsx ebx, dl`
   (`0x448dcd` SDK), stored to `byte [ctx+0xa]` at `0x448dd7`. The following `IF` loop runs
   `max(0, int8(if_byte))` iterations.
2. `IF` frames — `18` chars (`9` groups) per frame, `max(0, int8(if_byte))` frames:
   - chars `0`…`1` of frame (`1` group): `IF` loop-depth snapshot `ctx[0xb + i]` (`1` byte);
   - chars `2`…`9` (`4` groups): `if_pc` `ctx[0x4c + 4*i]` (`u32`);
   - chars `10`…`17` (`4` groups): `endif_pc` `ctx[0x14c + 4*i]` (`u32`).

   Frame index `i` is `0`-based (`0`…`max(0, int8(if_byte)) − 1`). All 3 probe frames
   round-tripped exactly.
3. Unnamed byte `ctx+0x24c` — `2` chars at offsets `pos_d − 2` and `pos_d − 1` (i.e. group start
   `pos_d − 2 = 10 + 18*max(0, int8(if_byte))`, read via `ecx` at `0x448f30` and stored to
   `byte [ctx+0x24c]` at `0x448f48` SDK). Round-trips verbatim (`0x77` probe round-tripped to
   `0x77`).
4. GOSUB depth byte `D_byte` (`ctx+0x24d`) — `2` chars at offsets `pos_d` and `pos_d + 1` (read
   via `ecx + 2` and `ecx + 3` at `0x448f4e`/`0x448f53`). `DESER` writes `byte [ctx+0x24d]` with
   `val8` of this group unconditionally (`0x448f63` SDK) before testing it with
   `test edx, edx; jle` (`0x448f6c`/`0x448f6e`).
5. GOSUB frames — `20` chars (`10` groups) per frame starting at offset `pos_d + 2 + 20*i`,
   `max(0, int8(D_byte))` frames (`cmp edx, ebx; jl` with `ebx = movsx byte [ctx+0x24d]`
   reloaded each iteration at `0x44908f` SDK, loop test `cmp edx, ebx` / `jl 0x448f7d` at
   `0x4490a1`/`0x4490a3` SDK). Each frame's 20 characters at frame-relative
   character positions `0`…`19` contain:
   - `chars 0..1` (`1` group): `if_snap` byte `ctx[0x24e + i]` (write `0x448f9c` SDK);
   - `chars 2..3` (`1` group): `loop_snap` byte `ctx[0x28e + i]` (write `0x448fbe` SDK);
   - `chars 4..11` (`4` groups, `u32`): `ret_pc` `ctx[0x2d0 + 4*i]` (`u32` write `0x44903f`
     SDK);
   - `chars 12..19` (`4` groups): `ret_script` — on serialize, `SER` zero-extends the `u16` word
     `ctx[0x3d0 + 2*i]` (`movzx ebp, word [...]` at `0x44aafd` SDK) and encodes it as 4 groups
     (so real `SER` output always has `'aaaa'` in `chars 12..15` and the two groups of the `u16`
     in `chars 16..19`); on deserialize, `DESER` reads **only `chars 16..19`** (`[ecx + ebp + 0x10]`…`[+0x13]`
     at `0x449046`–`0x449077`) into `si` and stores `word [ctx + 0x3d0 + 2*i]` at `0x449087`.
     With `e[0]`…`e[3]` equal to the four character bytes at `chars 16`, `17`, `18`, `19`, the
     exact stored 16-bit value is
     `val16 = ((d[0] << 12) + ((d[1] & 0xFF) << 8) + (sx8(d[2]) << 4) + sx8(d[3])) & 0xFFFF`
     (where `d[i] = e[i] - 0x61`) (machine code uses `dec edx` on `e[0]` then `shl 12`,
     equivalent modulo `2^16` because `0x60 << 12` is a multiple of `2^16` — verified on full
     `DESER` with 2,000 random quads, 0 mismatches on both builds). `DESER`
     **never reads `chars 12..15` of `ret_script`** (verified by filling `chars 12..15` with
     `'pppp'`: restored `ret_script` values were still exactly `0x1234`, `0xBEEF`, `0x00FF`,
     `0xABCD`).

   Within each iteration `i`, the four writes execute in order: `if_snap` (`0x448f9c`) →
   `loop_snap` (`0x448fbe`) → `ret_pc` (`0x44903f`) → `ret_script` (`0x449087`) on SDK (game
   twins in order: `0x44a13c` → `0x44a15e` → `0x44a1df` → `0x44a227`). `DESER`
   **does not write `+0x450` directly on any path** (no store with displacement `+0x450` in the
   complete `DESER` CFG, and a `+0x450`…`+0x54F` region pre-filled with `0xDEADBEEF` remained
   byte-identical after a clean `D_byte = 4` round-trip on both builds); `+0x450` bytes change
   only indirectly when an overlapping `ret_pc` or `ret_script` write reaches them (see overlap
   rules below).
6. `loop_depth` (`ctx+0x550`) — `2` chars (`1` group) at offsets
   `pos_d + 2 + 20*max(0, int8(D_byte))` and `+1` (`loop_pos`), decoded via `val8` and
   `movsx edx, dl` (`0x4490ba` and store `byte [ebx+0x550]` at `0x4490c4` on SDK; game
   `0x44a25a`/`0x44a264`, tested with `test edx, edx` at `0x4490cd`).
7. `LOOP` frames — `34` chars (`17` groups) per frame starting at offset
   `loop_pos + 2 + 34*i`, `max(0, int8(loop_byte))` frames. Each frame's 17 groups map
   to:
   - group `0` (`chars 0..1`): `if_snap` `ctx[0x551 + i]` (`1` byte);
   - groups `1`…`4` (`chars 2..9`): `body_pc` `+0x594 + 4*i` (`u32`, `4` groups);
   - groups `5`…`8` (`chars 10..17`): `exit_pc` `+0x694 + 4*i` (`u32`, `4` groups);
   - groups `9`…`12` (`chars 18..25`): `counter` low 32 bits from `+0x798 + 8*i` (high 32 bits
     of the `i64` are **discarded** by `SER`, which reads only `dword [+0x798 + 8*i]` at
     `0x44ad99` SDK); `DESER` reconstructs `eax`, executes **`cdq` (`0x44927b` SDK)** and stores
     low dword `eax` (`+0x798 + 8*i`) and high dword `edx` (`+0x79c + 8*i`) at `0x44928a`/`0x449291`,
     so the resulting `i64` equals `sign_extend_i32(decoded_u32_low32)`;
   - groups `13`…`16` (`chars 26..33`): `limit` low 32 bits from `+0x998 + 8*i` (high 32 bits
     discarded on `SER`; `DESER` `cdq` at `0x44930b` SDK stores `+0x998`/`+0x99c` at `0x449315`/`0x44931c`).

   Nonzero probe results (identical on SDK and game): `counter = 0x1122334455667788` →
   serialized low 32 `0x55667788` → restored `i64` `0x0000000055667788`; `counter = -5` → low 32
   `0xFFFFFFFB` → restored `i64` `-5`; `limit = 0x8000000000000000` (low 32 = `0`) → restored
   `limit = 0`; `limit = 0x7FFFFFFF` → restored `0x7FFFFFFF`.
8. Trailing state — `26` encoded characters plus `L` raw unencoded bytes starting at
   `tail_base = loop_pos + 2 + 34*max(0, int8(loop_byte))` (for the `269`-byte probe
   `tail_base` is `218` and raw path starts at `218 + 26 = 244`). `ecx` equals `tail_base`
   throughout item 8; fields read `ecx`-relative offsets `0..1`, `2..9`, `0xa..0x11`,
   `0x12..0x19` (`0x449344`–`0x4494ca`):
   - `ctx+0xb98` (`1` group = `2` chars at `tail_base`…`tail_base+1`): byte `ctx+0xb98` (probe
     `0x55` round-tripped; store `0x44935c` SDK);
   - `ctx+0x7ffc` (`4` groups = `8` chars at `tail_base+2`…`tail_base+9`): `u32` at `ctx+0x7ffc`
     (probe `0xA1B2C3D4` round-tripped; store `0x4493dc` SDK);
   - `ctx->pc` (`4` groups = `8` chars at `tail_base+10`…`tail_base+17`): `u32` at `ctx+0x8010`
     (probe `0x01020305` round-tripped; store `0x44945c` SDK);
   - script-path byte length `L` (`4` groups = `8` chars at `tail_base+18`…`tail_base+25`):
     decoded via the `u32` formula above into `esi`, then clamped by
     **`cmp esi, 0x106; jle` (`0x4494da`/`0x4494e0` SDK; `0x44a67a`/`0x44a680` game — signed `jle`)**,
     replacing `esi` with `0x106` (`262`) only when `signed32(esi) > 262` (`0x4494e2`/`0x44a682`);
   - raw path bytes: `memcpy` via slot `[0x5B348C]`/`[0x5B448C]` with arguments
     `(dst = esp, src = ebp + tail_base + 0x1a, n = esi)` (`lea edx, [esp]`,
     `lea ecx, [ebp + ecx + 0x1a]`, `push esi`/`push ecx`/`push edx`, `call [0x5B348C]` at
     `0x4494e4`–`0x4494f1` SDK / `0x44a684`–`0x44a691` game; `ebp + tail_base + 0x1a` is exactly
     the first raw path byte), then NUL terminator store `mov byte ptr [esp + esi], 0` (`0x4494fc`
     SDK / `0x44a69c` game), then case-insensitive comparison via `call 0x45f2c0` at `0x44951c`
     (push operands at `0x449518`/`0x449519`; game comparator `0x4616a0`) (`_stricmp` semantics
     folding `'A'`…`'Z'`, returns `0` on equality) against manifest names `MAN_TAB[i]` (`[0x7e05d0]`/`[0x7e4580]`,
     count `[0x7e04f0]`/`[0x7e44a0]`).

**`DESER` short-input and malformed-input boundaries (`[U]` both builds):**

- **No length parameter; NUL does not stop fixed-field reads:** `DESER` advances its cursor by
  fixed offsets computed from the decoded depths, never checking for a NUL terminator. In
  Unicorn with mapped pages `[0x5000000, 0x5002000)` and an unmapped guard page at `0x5002000`:
  - An 8-byte magic `01 02 03 04 05 06 07 08` placed at `[guard − 8, guard)` faulted with
    `UC_ERR_READ_UNMAPPED` reading address `guard + 1` (`0x5002001`) at `0x448dbd` (SDK) /
    `0x449f5d` (game) — `movzx edi, byte ptr [ebp + 9]`, the second character of the `if_depth`
    pair at offsets `8` and `9` (offset `8` itself is at `guard` in that layout and would also
    fault).
  - With the 8-byte magic followed by NUL at `guard − 1` (bytes `[guard − 9, guard)`), the same
    instruction `0x448dbd` / `0x449f5d` faulted reading `guard` (`0x5002000`), the byte
    immediately past the NUL.
  - With magic + `'aa'` (`if_depth = 0`) + NUL at `guard − 1` (11 bytes ending at `guard`),
    reading the second character of the `+0x24c` group faulted at `0x448f30` (SDK) / `0x44a0d0`
    (game) reading `guard` (`0x5002000`): for `if_depth = 0`, `ecx` is `10`, so `+0x24c` is read
    at `[ebp + 10]` and `[ebp + 11]`, where `ebp + 11 = guard`.

  Truncated strings crossing into unmapped pages therefore read out of bounds and fault rather
  than returning an error code, and an embedded NUL does not terminate those reads.
- **Negative `L` bypasses the signed clamp and reaches both `memcpy` and `[esp + esi] = 0`:**
  any decoded `L` in `0x80000000`…`0xFFFFFFFF` is negative as `int32` and passes `jle`
  unchanged. These values are encodable using only valid `'a'`…`'p'` characters (e.g.
  `0xFFFFFFFF` from eight `'p'`s). With `memcpy` hooked at its entry to record its three stack
  arguments (and copy only the first 16 bytes into `dst` so the emulator does not run off a page
  during the probe), Unicorn recorded `n = 0xFFFFFFFF` (`4294967295` as `u32` `size_t`) for
  `L = 0xFFFFFFFF` and `n = 0x80000000` for `L = 0x80000000` (in unbounded real execution
  `memcpy` with that `n` runs off mapped pages and faults). Execution then reaches
  `mov byte ptr [esp + esi], 0` (`0x4494fc` SDK / `0x44a69c` game): for `L = 0x80000000` (`esi = -2147483648`)
  Unicorn faulted with `UC_ERR_WRITE_UNMAPPED` writing to `esp − 0x80000000`, while for
  `L = 0xFFFFFFFF` (`esi = -1`) Unicorn wrote byte `0` to the exact address `memcpy_dst − 1` (`esp − 1`
  in the active stack frame, hook-verified address `0x90FFEDF` when `dst = 0x90FFEE0`),
  corrupting one stack byte below `dst` before the manifest search runs (results from there
  depend on the clobbered stack contents, not a clean stable return value). Positive `L = 263` (`0x107`)
  and boundary `L = 262` (`0x106`) both produced `memcpy` `n = 262` with no fault.

**Minimal reproducible Unicorn recipe (both builds):**

- Map PE sections at their `ImageBase` virtual addresses and reserve scratch memory outside the
  image (we used `ctx` buffers at `0x1040000`, string buffers at `0x1080000`, and stack
  `[0x9000000, 0x9020000)` with `esp` set to `0x90F0000` and `[esp] = RET_MAGIC` where
  `emu_start(entry, RET_MAGIC)` stops after `ret`).
- Fill the four runtime CRT slots `0x5B3480`…`0x5B348C` (SDK) / `0x5B4480`…`0x5B448C` (game)
  with `zerofill`, `memset`, `fill32`, `memcpy` addresses from
  `reverse/scripts/check_game_addresses.py` (verified values: SDK `0x403184`, `0x401A88`,
  `0x4019A0`, `0x401780`; game `0x403228`, `0x401A88`, `0x4019A0`, `0x401780` — `SER`/`DESER`
  use the `memcpy` slot at `+0xC`, which is cdecl with caller `add esp, 0xc` cleanup after the
  call). These slots hold `0` in the on-disk `.data` image.
- For `DESER` success paths populate the script manifest array pointer at `[0x7e05d0]`/`[0x7e4580]`
  and count at `[0x7e04f0]`/`[0x7e44a0]`; for error formatter paths also set `[0x7e04e0]`/`[0x7e4490]`
  (script info struct with string pointers at `+0x74`/`+0x134`/`+0x138`) and readable
  `ctx+0x8024` line-table and in-range `ctx+0x8028` script id. Stub modal dialog `0x457ac4`/`0x459c74`
  with a plain `ret` (pops return address only; `eax` is input message pointer) to skip GUI
  calls while keeping real stop-byte writes.
- Call `SER` (`0x44a77c`/`0x44bad0`) with `eax = output_buf`, `edx = donor_ctx` (custom register
  convention, no stack args, `ret` pops return address only). Call `DESER` (`0x448d80`/`0x449f20`)
  with `eax = input_string_ptr`, `edx = dest_ctx` (same plain `ret` convention).
- Crafting a minimal string directly without `SER`: emit raw magic `01 02 03 04 05 06 07 08`,
  `enc2(if_b)` (`'aa'` for `if_depth = 0`), `enc2(b24c)` (`'aa'` for `+0x24c = 0`),
  `enc2(D_byte)`, then `k` GOSUB frame blocks where `k = D_byte` for `0 ≤ D_byte ≤ 127` and
  `k = 0` for `128 ≤ D_byte ≤ 255` (negative `int8(D_byte)` skips the frame loop, so emitting
  `0` frames keeps `loop_depth` aligned), then `'aa'` (`loop_depth = 0`), then `13` tail groups
  = `enc2(b98) + enc_u32_be(v7ffc) + enc_u32_be(pc) + enc_u32_be(L)` (`1 + 4 + 4 + 4 = 13`
  groups = `26` characters; combined with the `loop_depth` group that is `28` characters after
  the last GOSUB frame before the raw name bytes), and finally `L` raw script-name bytes (plus a
  NUL after them). Here `enc2(b) = chr(0x61 + ((b >> 4) & 0xF)) + chr(0x61 + (b & 0xF))`,
  `enc_u32_be(v)` is `enc2` of bytes
  `(v >> 24) & 0xFF, (v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF`, and each 20-char GOSUB frame
  block is
  `enc2(if_snap[i]) + enc2(loop_snap[i]) + enc_u32_be(ret_pc[i]) + enc_u32_be(ret_script_u16[i])`
  (the `u16` is zero-extended to `u32` so its first two groups are `'aaaa'`, matching `SER`
  output and putting the `u16` groups at `chars 16..19` where `DESER` reads them). Verified with
  this exact construction on `D_byte` = `0, 1, 63, 64, 65, 100, 127, 128, 255` on both builds
  with `N = 'data\script\eris\test.yst'` (`L = 25`) as well as `N = 'test.yst'` (`L = 8`, `L`
  field `'aaaaaaai'`).

**GOSUB frame-array geometry and `DESER` overlap order (`[S, U]` both builds):**

The four GOSUB arrays written by `DESER` and by `GOSUB` step (5) have these exact 64-slot spans
and boundaries (`line` at `+0x450` is written by `GOSUB` step (5) but never directly by `DESER`):

| Array | Element type & width | Start offset | Last byte of slot `i` (`0`…`63`) | End of 64 valid slots | First index `i` touching padding (if any) | First index `i` reaching next array |
| --- | --- | --- | --- | --- | --- | --- |
| `if_snap` | `u8` | `+0x24e` | `+0x24e + i` (`+0x28d` at `i=63`) | `+0x24e`…`+0x28d` | none (adjacent to `loop_snap`, no gap) | `i = 64` writes `+0x28e` = `loop_snap[0]` |
| `loop_snap` | `u8` | `+0x28e` | `+0x28e + i` (`+0x2cd` at `i=63`) | `+0x28e`…`+0x2cd` | **`i = 64` writes `+0x2ce`**, `i = 65` writes `+0x2cf` (the 2 alignment-padding bytes between `u8[64]` and 4-aligned `u32` array `ret_pc`) | **`i = 66` writes `+0x2d0`** = byte 0 of `ret_pc[0]` |
| `ret_pc` | `u32` (4 bytes) | `+0x2d0` | `+0x2d0 + 4*i + 3` (`+0x3cf` at `i=63`) | `+0x2d0`…`+0x3cf` | none (`+0x3d0` is 4-byte aligned, no gap) | **`i = 64` writes `+0x3d0`…`+0x3d3`** = both `u16` words `ret_script[0]` and `ret_script[1]` (requires `D_byte ≥ 65` in `DESER` so the loop reaches `i = 64`); `i = 96` (`0x2d0 + 4*96 = 0x450`) writes `line[0]` (`+0x450`…`+0x453`) |
| `ret_script` | `u16` (2 bytes) | `+0x3d0` | `+0x3d0 + 2*i + 1` (`+0x44f` at `i=63`) | `+0x3d0`…`+0x44f` | none (`+0x450` is 4-byte aligned, no gap) | **`i = 64` writes `+0x450`…`+0x451`** = low 16 bits of `line[0]` (requires `D_byte ≥ 65`); `i = 96` writes `+0x510`…`+0x511` inside `line` |

Because every iteration `i` writes `if_snap[i]` → `loop_snap[i]` → `ret_pc[i]` → `ret_script[i]`
in that fixed order and `i` increases `0, 1, 2, …`, an address touched by multiple stores ends
up with the value written by the **last** store that reaches it. Two verified consequences:

- **`D_byte = 100` write-hook trace of `ctx+0x2d0` (`[U]` both builds):** recording every memory
  write to `[ctx + 0x2d0 … ctx + 0x2d3]` with distinct `loop_snap[i] = 0xA0 + (i mod 32)` and
  `ret_pc[i] = 0xDEAD0000 + i` recorded **5 writes** in this exact order:

  1. `i = 0`, EIP `0x44903f` (SDK) / `0x44a1df` (game) `ret_pc` store
     `mov dword ptr [edx + ebx*4 + 0x2d0], edi`: writes `ret_pc[0]` (`0xDEAD0000` in probe) to
     `ctx+0x2d0` (4-byte write);
  2. `i = 66`, EIP `0x448fbe` (SDK) / `0x44a15e` (game) `loop_snap` store
     `mov byte ptr [edx + ebx + 0x28e], al`: writes `loop_snap[66]` to byte at `ctx+0x2d0` (`1`
     byte);
  3. `i = 67`, same EIP: writes `loop_snap[67]` to `ctx+0x2d1`;
  4. `i = 68`, same EIP: writes `loop_snap[68]` to `ctx+0x2d2`;
  5. `i = 69`, same EIP: writes `loop_snap[69]` to `ctx+0x2d3`.

  `ret_pc[0]` is never rewritten later by a `ret_pc` store (only `i = 0` targets `+0x2d0`), and
  at `D = 100` the `ret_script` stores (`+0x3d0` at `i = 0` up to `+0x496`…`+0x497` at `i = 99`)
  never touch `+0x2d0`…`+0x2d3`. The final dword at `ctx+0x2d0` is therefore `loop_snap[66..69]`
  in little-endian byte order (`A2, A3, A4, A5` → `0xA5A4A3A2`, matching the final memory read
  on both builds). When `loop_snap[66..69]` are `0` (as in an all-zero donor template), those
  four byte stores overwrite `ret_pc[0]` with `0` — explaining why an all-zero template produced
  `ret_pc[0] == 0`.

- **`D_byte = 64` vs `D_byte = 65` overlap boundary (`[U]` both builds):** with
  `ret_pc[i] = 0xDEAD0000 + i`, `ret_script[i]` varying per frame, and `line[0]` preset to
  `0xDEADBEEF`:
  - At `D_byte = 64` the loop runs `i = 0`…`63` only: with `ret_script[i] = 0x1234 + i` the
    dword at `+0x3d0` was `0x12351234` (`ret_script[0]` and `ret_script[1]` written by `i = 0`
    and `i = 1`, **not** overwritten by any `ret_pc`), and `line[0]` stayed `0xDEADBEEF` (`ret_script[63]`
    writes `+0x44e`…`+0x44f`, stopping before `+0x450`).
  - At `D_byte = 65` the loop also runs `i = 64`: `ret_pc[64]` writes `0xDEAD0040` over `+0x3d0`…`+0x3d3`,
    overwriting `ret_script[0]` and `ret_script[1]` (nothing later in the loop writes back to
    `+0x3d0`). And `ret_script[64]` writes its `u16` value (e.g. `0x1234`) into `+0x450`…`+0x451`,
    turning `line[0]` from `0xDEADBEEF` into `0xDEAD1234`. Inside iteration `i = 64` the store
    order is `if_snap` → `loop_snap` → `ret_pc[64]` → `ret_script[64]`, and `ret_pc[64]` (`+0x3d0`)
    and `ret_script[64]` (`+0x450`) target disjoint addresses.

**Downstream `GOSUB` behavior for `pre_D` produced by `DESER` / `TASK` (`[U]` both builds, identical results):**

| `pre_D` in `ctx+0x24d` (byte value) | `DESER`/`TASK` writes on producing it | Subsequent `GOSUB` result (step 2 depth check, parameter fill, frame push) |
| --- | --- | --- |
| `0`…`62` | `int8` ≥ 0 so `DESER` runs `D_byte` frame iterations (`0`…`62`); `ctx+0x24d = D_byte` | Passes depth `je`; parameter fill uses signed `D_new = pre_D + 1` (`1`…`63`); step (5) writes frame index `ebp = pre_D` (`0`…`62` within 64-slot arrays) and increments `ctx+0x24d` to `pre_D + 1` (`1`…`63`); returns `0` on label match (`gosub_no_params` and `gosub_typed_params` vectors `[U]`) |
| `63` | `63` frame iterations; `ctx+0x24d = 63` | Stopped at step (2) by `pre_D + 1 == 64` (`je 0x43e206` SDK at `0x43ddf6` / `je 0x43eee2` game at `0x43ead2`, from `movsx` signed `pre_D` at `0x43dde9`); reports `101600` (`0x18ce0`), returns `-1`, **zero `ctx` writes** (`ctx+0x24d` stays `63`, `ctx->pc` unchanged) |
| `64` | `64` iterations (indices `0`…`63` fill each 64-slot array exactly without intra-GOSUB overlap); `ctx+0x24d = 64` | Passes depth `je` (`65 != 64`); parameter slots written with signed `D_new = 65`; step (5) pushes at `ebp = 64` in order: `ret_pc` u32 (`[0x7e04d8]+1`) to `+0x3d0` (`0x43e0e8` writes `0x101` over `ret_script[0..1]`), `ret_script` u16 (`word [ctx+0x8028]`) to `+0x450` (`0x43e0fc`), `line` u32 (`[ctx+0x8024][[0x7e04d8]]`) to `+0x550` (`0x43e119` — overwrites `loop_depth` byte `ctx+0x550` with `line & 0xFF`, verified `4` → `123` when line was `123`), `if_snap` (`byte [ctx+0xa]`) to `+0x28e` (`0x43e129`, `loop_snap[0]` becomes `3` in probe), `loop_snap` to `+0x2ce` (`0x43e13d` — its source byte is loaded from `[ctx+0x550]` at `0x43e136` **after** the `line` store, so it reads the just-written `line & 0xFF` = `123`, not the old `loop_depth` `4`, verified by read hook), then `inc byte [ctx+0x24d]` → `65` (`0x43e14a`); `ctx[0x550]` low byte ends at `123` and returns `0` on label match (`[U]` exact store/read trace identical on both builds) |
| `65`…`127` | `D_byte` frame iterations (`int8` = `65`…`127`), so `ctx` already holds an overlapping GOSUB stack | Passes depth `je`; parameter fill uses signed `D_new = pre_D + 1` (`66`…`128`); step (5) writes frame index `ebp = pre_D` (`65`…`127`) — `ret_pc` at `+0x2d0 + 4*pre_D` (`+0x3d4` for `65` up to `+0x4cc` for `127`, crossing into `line` at `pre_D = 96` `0x450`), `line` at `+0x450 + 4*pre_D` (reaching `+0x64c` at `pre_D = 127`), `if_snap` at `+0x24e + pre_D` (reaching `+0x2cd` at `pre_D = 127` inside `loop_snap`), `loop_snap` at `+0x28e + pre_D` (reaching `+0x30d` at `pre_D = 127` inside `ret_pc`), then `inc byte [ctx+0x24d]` → `pre_D + 1` (`66`…`128`); returns `0` on label match |
| `128`…`255` | **`0`** frame iterations (`int8` negative → `test edx, edx; jle`); `ctx+0x24d` still receives raw byte `128`…`255` | Passes depth `je` (`pre_D` read with `movsx` so `pre_D` signed is `-128`…`-1`, `pre_D + 1` is `-127`…`0` ≠ `64`); parameter fill writes parameter/flag slots using signed `pre_D` (negative offsets — formulas in §2.1 give e.g. `PINT` `pos=1` offset `+0xba0 + 88*(pre_D+1) + 8` = `ctx − 0x2000` at byte value `128` and `ctx + 0xba8` at byte value `255`); step (5) frame index `ebp` is **signed `pre_D`** (`-128`…`-1`, re-read with `movsx` at `0x43e0db` SDK / `0x43edb7` game), so frame stores go to negative-offset addresses: `ret_pc` at `+0x2d0 + 4*ebp` (`+0xd0` for byte `128`, `+0x2cc` for byte `255`), `if_snap` at `+0x24e + ebp` (for byte `255`, `ebp = -1` → `+0x24d` **overwrites `ctx+0x24d` itself with `byte [ctx+0xa]` `if_depth`**, `0x43e129`), `loop_snap` at `+0x28e + ebp` (`+0x28d` for byte `255`). The subsequent `inc byte [ctx+0x24d]` (`0x43e14a`) then increments that overwritten byte (measured with `if_depth = 3` and byte `pre_D = 255`: final `ctx+0x24d` = `4`, not `0` — `[U]` verified with write-hook listing every write to `+0x24d`); returns `0` on label match |

`GOSUB` parameter-slot destination-offset formulas and store order at non-`63` `pre_D` were
verified by tracing every parameter store EIP and write address on real handler machine code
over all 255 non-`63` `pre_D` values × `pos` `1`…`10` (2,550 `(pre_D, pos)` pairs per scenario
per build) in supplied-group scenarios (`PINT`-only, `PFLT`-only, `PSTR`-only) plus tail-only
clearing via `argc == 1 && kw_table[0] != 0` (12,750 TAIL stores per build) and randomized
`kw_table` index values: **all four destination-offset formulas in §2.1** (`+0xba0 + 88*D_new + 8*pos`,
`+0x21a0 + 88*D_new + 8*pos`, `+0x37a0 + 44*D_new + 4*pos`, and present flag
`+0x7a7c + 11*D_new + pos`, with signed `D_new = int8(pre_D) + 1`)
**had 0 mismatches on both builds**, and destination offsets depend only on `pos` (loop variable
`ebp`), not on the `kw_table` value (which supplies the argument-array index). At `pre_D = 63`
those slots are never touched because the handler returns at step (2) before step (3). At
negative or overlapping `D_new` values, final memory at a given `ctx` address is determined by
write order across all executed stores (main-pass stores in `pos` order `1`…`k` followed by
tail-clearing stores for `pos = k+1`…`10`, or tail-only clearing of `1`…`10` on the
`argc == 1 && kw_table[0] != 0` branch), not by the offset formula of one slot in isolation.

`GO` (`0x43dc28` SDK / `0x43e904` game) also reads the GOSUB depth for its label-depth
adjustment (`movsx edi, byte [ebp+0x24d]` at `0x43dcaf` SDK / `0x43e98b` game and `movzx` array
loads from `+0x24d + g` and `+0x28d + g` at `0x43dcba`/`0x43dcca` SDK and `0x43e996`/`0x43e9a6`
game per §6.1); when `ctx+0x24d` is outside `0`…`63` these reads themselves address beyond the
64-entry snapshot arrays before the `>= 64` depth check.

**Corpus usage (`[C]` via YSTB parse, real decoder, and handler runs):**

`SCRIPTPOS` (`kw = 35` of `TASK`, `kw = 19` of `TASKINFO`) occurs at exactly **4** compiled
sites in the 588 Euphoria script bodies. In all 4 sites `ID` (`kw` index `0`, string `flag = 1`)
references variable slot **`1059`** (`tag 72` payload bytes `24 23 04` → `scope = 0x24`,
`slot u16 LE` `0x0423` = `1059`, mapped scope `[0x793172]` = `0` since `0x24` is neither `0x60`
nor `0x23` per §15.3) as its task selector, and the 4 sites carry different `SCRIPTPOS`
sources/targets, verified by feeding each instruction's exact compiled 12-byte window records
into the real engine decoder under Unicorn (`ret al = 0`, `errors = []` on both SDK and game,
producing identical `kw_table` and `lvalue_a` values below; `lvalue_b` was `0` at these
positions in all four runs):

| Site (`script_no` and `.yst` path verified in `yst_list.ybn` per §3.3) | `pc` / line (`L`) | Command and exact windows `(kw_index, vtype, raw packet hex)` | Real decoder output (`kw_table` `(kw → pos)` and `lvalue_a` `(pos → slot)`) | Data role in this instruction |
| --- | --- | --- | --- | --- |
| `yst00017` (`data\script\eris\es_saveload.yst`) | `pc=440` / `L763` | `TASK`: `(0, 3, 480300242304)` (`ID`), `(35, 3, 480300247108)` (`SCRIPTPOS`) | `kw_table`: `(0 → 1, 35 → 2)`; `lvalue_a`: `(1 → 1059, 2 → 2161)` | Reads `ID` string from slot **`1059`** (`arg_str[1]`) and `SCRIPTPOS` snapshot string from variable slot **`2161`** (`0x0871`, `arg_str[2]` via payload `24 71 08`) — `SCRIPTPOS` does **not** read slot `1059` |
| `yst00018` (`data\script\eris\es_scenario.yst`) | `pc=377` / `L1133` | `TASKINFO`: `(0, 3, 480300242304)` (`ID`), `(19, 1, 42010001)` (`SCRIPTPOS` = `i8(1)`), `(1, 3, 480300242404)` (`LET`) | `kw_table`: `(0 → 1, 1 → 3, 19 → 2)`; `lvalue_a`: `(1 → 1059, 2 → 1059, 3 → 1060)` (`pos 3` is `LET` position `let_pos = kw_table[1] = 3`) | Writes serialized snapshot of task `ID` (slot `1059` string) into string variable slot **`lvalue_a[3] = 1060`** |
| `yst00019` (`data\script\eris\es_scenarioflow.yst`) | `pc=7` / `L31` | `TASKINFO`: `(0, 3, 480300242304)` (`ID`), `(19, 1, 42010001)` (`SCRIPTPOS` = `i8(1)`), `(1, 3, 480300242804)` (`LET`) | `kw_table`: `(0 → 1, 1 → 3, 19 → 2)`; `lvalue_a`: `(1 → 1059, 2 → 1059, 3 → 1064)` | Writes serialized snapshot of task `ID` (slot `1059`) into string variable slot **`lvalue_a[3] = 1064`** (`0x0428`, payload `24 28 04`) |
| `yst00018` (`es_scenario.yst`) | `pc=456` / `L1315` | `TASK`: `(0, 3, 480300242304)` (`ID`), `(35, 3, 480300242804)` (`SCRIPTPOS`) | `kw_table`: `(0 → 1, 35 → 2)`; `lvalue_a`: `(1 → 1059, 2 → 1064)` | Reads `ID` string from slot **`1059`** and `SCRIPTPOS` snapshot string from variable slot **`1064`** (`0x0428`) — the **same slot `1064`** written by `TASKINFO` at `es_scenarioflow.yst` `pc=7` |

Verified per-site producer/consumer facts (no unproven 1-to-1 pairing assumed between different
slots):

- **Direct snapshot link on `1064`:** `es_scenarioflow.yst` `pc=7` (`TASKINFO ... LET=slot1064`)
  writes the serialized snapshot to slot **`1064`** via `LET`, and `es_scenario.yst` `pc=456` (`TASK`
  with `SCRIPTPOS` = slot `1064`) reads `SCRIPTPOS` from slot **`1064`**. Both read (never
  write) `ID` from slot `1059`.
- **Slot `2161` and slot `1060` at `es_saveload.yst` (`yst00017`) are distinct variables with separate sources:**
  across all script bodies in the unpacked corpus scripts, the exact 6-byte `tag 72` reference
  `480300247108` to slot `2161` appears at exactly four instructions, all in `yst00017.ybn`:
  - `pc=374` (`L608`, `STR`): windows `(kw=0 SET, 480300247108)` and `(kw=0 SET, 4d02002222)`
    initialize slot `2161` to the empty string `""`;
  - `pc=409` (`L710`, `LOAD`): windows `FILE=480300247408` (slot `1140`), `DNO=4201000b` (`11`),
    `LET=480300247108` (slot `2161`) pass slot `2161` as `LOAD`'s `LET` target;
  - `pc=440` (`L763`, `TASK`): reads `2161` as the `SCRIPTPOS` string input (`arg_str[2]`);
  - `pc=441` (`L764`, `LET`, handler `0x43ed98` SDK): windows `(kw=0, 480300242404)` (slot
    `1060`) and `(kw=0, 480300247108)` (slot `2161`) decode to `kw_table[0] = 2` and `lvalue_a`
    `(1 → 1060, 2 → 2161)`. Executing the real `LET` handler on these two windows with slot
    `1060` initialized to `"AAA"` and slot `2161` to `"BBB"` left `2161 = "BBB"` and set
    **`1060 = "BBB"`** (and reversing window order set `2161` to `1060`'s prior value): `LET`
    assigns from its **second** window into its **first** window. Thus `pc=441` copies `2161`
    into `1060` immediately **after** `pc=440` consumed `2161`; `2161` is **not** filled from
    `1060` by that `LET`, and no claim is made here that `TASKINFO` at `es_scenario.yst`
    `pc=377` (which writes `1060`) is the producer of the string read from `2161` at `pc=440`.
- `SER` applies no clamp to `ctx+0x24d`, so a snapshot of a task whose `ctx+0x24d` already held
  `64`…`255` would serialize that byte verbatim. This section does not assert what `D_byte`
  values occur in ordinary unmodified corpus gameplay snapshots.

**Wine cross-oracle runs and Z3 proofs for `SER`/`DESER`/`GOSUB` and kernels (`[U]` Wine runs and SMT):**

- **`SER`/`DESER` return registers and fields in Wine.** `SER` has 2 `ret` instructions (SDK `0x44b19c` /
  `0x44b1b3`, game `0x44c4f0` / `0x44c507`); it returns total serialized bytes on the normal path and
  `-1` (`0xffffffff`, SDK `0x44b1a7` / game `0x44c4fb`) on NULL input. In Wine W1, `ser_normal` and 5
  `DESER` cases (`deser_L_clamp_0x250` with `L = 0x250 > 0x106`, `deser_null_ctx`, `deser_match1` writing
  `word [ctx+0x8028] = 1`, `deser_magic_bad`, `deser_unmatched_path`) produce byte-for-byte identical
  output buffers (`outb` SHA-256), `ctx` fields, and stop bytes to Unicorn on both builds. Independent
  cold-context blind review reproduced the 16 merged write intervals, non-zero-sentinel preservation
  outside them, `0x106` tail string-length clamp (`cmp esi, 0x106; jle`), and 4 `DESER` `ret` exits
  without seeing any section of this document beforehand (`claims/blind_review_reconciliation.json`).
- **`GOSUB` depth boundary and slots in Wine.** Wine W1 runs `GOSUB` (`0x43ddc8` SDK / `0x43eaa4` game,
  invoking real `GOSUB_DEC`) for `pre_D ∈ {0, 1, 62, 63, 64}` with distinct non-zero parameters: both
  engines agree on `pre_D = 63` rejection (`eax = -1`, parameter slots and context regions compared
  byte-for-byte by SHA-256) and acceptance at `pre_D = 62` (`D_new = 63`) and `pre_D = 64` (`D_new`
  arithmetic uses byte wrap / `int8` readback exactly as modeled), and identical `ctx`/`arg_int`/slot
  bytes. Z3 proves the four effective-address formulas (`PINT` `0xBA0 + 88*D_new + 8*pos`, `PFLT`
  `0x21A0 + 88*D_new + 8*pos`, `PSTR` `0x37A0 + 44*D_new + 4*pos`, flag `0x7A7C + 11*D_new + pos`) equal
  the instruction address expressions for all 32-bit `pre_d`/`pos` bit-vector inputs, and proves
  `pre_D = 63` is the unique byte in `0..255` with `int8(pre_D) + 1 == 64`.
- **Z3 integer proofs (`reverse/scripts/verify_smt_equivalence.py`, 16 propositions, all `unsat` with
  `sat` negative controls).** Proved properties are bit-vector instruction models translated from the
  machine code vs the simplified closed formulas: `SCRIPTPOS` `val8` (`0x61` base), `u32` exact 8-char
  bit-vector model and big-endian equivalence on `'a'..'p'` (and `k = 2..7` `movsx dl` vs `sub 0x61`
  per-position equivalence), `u16` `ret_script` model and big-endian-on-legal-domain equivalence,
  `counter`/`limit` low-32-bit roundtrip `cdq` sign extension (plus explicit counterexample
  `orig = 0x80000000` with non-sign-extended high dword), `GOSUB` `pre_D` properties and EA formulas,
  Normal opaque scalar blend head (`d + ((s - d) * a >> 8) & 0xff` on `0x4012d1`), and tag `94` 64-bit
  XOR. `smt_propositions` = 16. The script also disproves naive overgeneralizations explicitly (e.g.
  plain big-endian equality on arbitrary 8-bit bytes outside `'a'..'p'` has `sat` counterexamples), and
  every `unsat` proposition carries a negative control that must be `sat` when one constant or bound
  is relaxed. **x87 boundary:** Z3 `FloatingPoint` is IEEE-754, whereas the engine runs x87 with FPCW
  `0x027F` (53-bit significand rounding on an 80-bit extended stack). This proof script does **not**
  claim full x87 floating-point equivalence; it verifies only pure integer/bit-vector semantics and
  exact IEEE-754 `double` bit constants (`1.28`), leaving x87 numerics to execution evidence. The
  65,536-input `val8` space is also exhaustively enumerated in Python with 0 mismatches.

**Mutation testing audit (`reverse/scripts/mutation_audit.py`, claims in `claims/mutation_summary.json`):**

Mutants are generated only at `capstone`-aligned instruction boundaries from verified function entries
in in-memory PE copies (never modifying the `.exe` files): Jcc polarity flips (`0x70..0x7f` low byte
XOR 1 and `0f 8x` second opcode byte XOR 1), displacement `±1` on decoded `disp` byte offsets, immediate
`xor 1` (and `+1` on threshold constants `0x40`, `0x106`, `0x61`, `0xa`, etc.), and store mutations
(unhooked `store_skip` via code hooks, `const0`/`const1` store-value hooks, `int3`, and ModRM source-bit
flip on the stop-byte stores). Each mutant runs in a fresh Unicorn instance (FPCW `0x027F`, instruction
cap `count = 2,000,000`, per-mutant wall timer budget 10 s). Unmutated baseline suites must pass 100%
before any mutant is counted (`baseline_ok = true`). Classification keeps `killed_assertion`,
`killed_loop_bound` (instruction cap exhausted), `killed_crash` (unexpected Unicorn fault/exception),
`killed_env` (harness setup failure, 0 here), and `timeout` (wall timer exceeded) separate;
`assertion_kill_bps` (`killed_assertion + killed_loop_bound`, basis points of non-equivalent mutants)
and `pure_assertion_kill_bps` (`killed_assertion` only) are reported alongside total detection
(`detection_bps`, including `killed_crash`).

Both the pre-augmentation (`baseline`) probe suites and the augmented (`augmented`) probe suites were run
against **the same 1,750 mutants** (875 per build). `mutation_mutants_total` = 1750 and
`mutation_assertion_kill_bps` = 10000 on the augmented suite (pure assertion kill rate also 10000 bps;
`survived_non_equivalent` = 0). The pre-augmentation suite's pure assertion kill rate was
`mutation_baseline_pure_assertion_kill_bps` = 5813 (5,813 bps = 58.13% pure assertion; including
its 12 loop-bound kills `mutation_baseline_total_detection_bps` = 5884 = 58.84% total detection).
694 non-equivalent mutants survived the pre-augmentation suites, and all 694 were killed by the
augmented probes: `survived_non_equivalent` went from **694** before augmentation to **0** after
augmentation. SDK and game counts are identical per target:

| Target suite | Function / range tested | SDK / game function or store EIPs | Mutants per build | Equivalent proven | Baseline `killed_assertion` / non-eq survivors | Augmented `killed_assertion` (pure) / non-eq survivors | Augmented pure assertion kill |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `deser` | `DESER` + return/paths | `0x448d80` / `0x449f20` | 206 | 0 | 190 / 13 (+3 loop-bound) | 206 / 0 | 100% |
| `ser` | `SER` + encoding loops | `0x44a77c` / `0x44bad0` | 266 | 5 | 212 / 46 (+3 loop-bound) | 261 / 0 | 100% |
| `gosub` | `GOSUB` handler | `0x43ddc8` / `0x43eaa4` | 132 | 11 | 32 / 89 | 121 / 0 | 100% |
| `flow_depth` | `IF`/`LOOP` depth `>= 64` checks, non-atomic slot-63 writes | handler bodies via flow suites | 128 | 8 | 25 / 95 | 120 / 0 | 100% |
| `decoder_range` | Decoder `0x41ff31` / `0x420415` range dispatch and `-1` error exit | body entries `0x41ff31` / `0x420415` | 114 | 8 | 12 / 94 | 106 / 0 | 100% |
| `reporter_stores` | 4 reporter stop-byte stores | `0x45cc60`/`0x45ccba` and `0x45f040`/`0x45f09a` | 10 | 0 | 8 / 2 | 10 / 0 | 100% |
| `tag_arith` | tag `94` XOR and tag `37` modulo-by-zero branch | `0x41f796`/`0x41fc7a` (`94` XOR) and `0x41f53b` region (`37` `%`) | 19 | 0 | 11 / 8 | 19 / 0 | 100% |
| **Total (both builds)** | 14 `(build, target)` pairs | — | **1,750** (875 each) | **64** (32 each) | **980** pure kills / **694** non-eq survivors | **1,686** (pure) / **0** non-eq survivors | **100%** (10000 bps) |

Representative mutants that **survived the pre-augmentation probes and were killed after adding probes**
(all verified on both builds, full list of 24 examples in `claims/mutation_summary.json`):

- **Decoder store displacement `disp_minus1` (SDK `0x41ffca`, `mov [ebx*4+0x65fda0], edi` -> `0x65fd9f`):**
  the pre-augmentation probe checked only one `arg_int` slot and `dlg_calls`, so corrupting the `len`
  array destination passed. The augmented decoder full-state checks in `suite_decoder_range` (inline in
  `reverse/scripts/mutation_probes.py` — the `dec full-state` block plus its `assert_undisturbed` and
  `assert_kw_table` helpers; there is no function named `assert_dec_state` in the script) check `kw_arr`,
  `type_arr`, `op_arr`, `len_arr`, `off_arr`, `arg_int`, `arg_str`, `lvalue_a`/`lvalue_b`/`lvalue_flag`,
  `arg_flt`, and `kw_table` (`assert_kw_table({3: 1, 0: 2}, "dec full-state")`) against non-zero distinct
  sentinels and kill `disp_minus1` on every array store.
- **Stop-byte store forced to constant `1` (`reporter_stores` `const1` at `0x45cc60`/`0x45ccba`):**
  the pre-augmentation reporter test only checked that a `flag = 1` call sets `stop = 1`. Adding the
  full `init ∈ {0, 7}` × `flag ∈ {0, 1, 2, 127}` bidirectional matrix killed both `const1` (because
  `flag = 0` must write `0`) and `const0` (because `flag = 1` must write `1`).
- **`GOSUB` tail argument-clear bound `cmp ebp, 0xa` (`0x43dfee` region):** the pre-augmentation probe
  checked `pos` slots `1..10` only, so clearing an extra `pos = 11` passed. The augmented suite adds a
  10-argument case with non-zero `PINT`/`PFLT`/`PSTR`/flag sentinels at `pos = 11` and kills the
  off-by-one immediate.
- **`GOSUB` parameter-source displacement `disp_minus1` (`0x43df6f` `0x37a0 -> 0x379f` PSTR base, etc.):**
  the baseline probe used `pos`-heavy cases where shifted slot indices often hit empty slots. The
  augmented matrix exercises distinct `PINT`/`PFLT`/`PSTR` positions (`kw_index != kw_pos != value !=
  slot`) and exact `ctx` depth/line overlap cases (`pre_D = 64` line store aliasing `+0x550`, `pre_D`
  `255` sentinel).
- **`SER` nibble-mask `and 0xf` (`0x44b136` etc.) and decoder `push 0x1000` malloc size (`0x420361`):**
  the baseline `SER` strings had even hex nibbles, masking `and 0xf` corruption; odd-byte string vectors
  and `L >= 256` long manifest paths kill it. For `push 0x1000`, fixing the heap stub's argument stack
  offset and asserting two-string allocation stride (`ptr2 - ptr1 == 0x1010`) killed the size mutation.
- **Tag `94` XOR high dword / tag `37` zero stores (`tag_arith`):** small positive operands left the high
  dword `0`, hiding `xor_hi`/`mod_store_hi` mutations. Negative and 64-bit asymmetric operands kill them.

**Equivalence justification examples (`equivalent_proven`, 64 total across both builds, all listed with
`reason` in `claims/mutation_summary.json`):** `push 8` packet-size immediates that feed equivalent
stack argument widths (changing the pushed size still yields the same downstream field reads under
the exercised domain), high-byte of `u16` character-pair encodings when both nibbles decode into the
same low byte value at the consuming store, redundant re-zeroing of `kw_table` slots that `memset`
already cleared and no reachable schema combination overwrites, and pre-scan `jmp` branches that
converge to the identical join point before any state divergence. Each equivalence entry carries the
exact EIP and instruction-level reason; mutants classified `equivalent` that later get killed are
flagged `equivalence_broken` and fail the audit.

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
    `[S]`. Port `yu_model::text::TextState::fold_text_out_bytes`
    (`crates/yu-model/src/text/state.rs`, re-exported in `crates/yu-model/src/text.rs`) and `op_text_out`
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
