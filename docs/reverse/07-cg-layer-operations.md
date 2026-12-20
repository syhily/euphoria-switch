# CG, CGEND, and Layer State (Volume 07)

`CG` creation/update, E/A pending-to-live state machine, ID path normalization, `CGEND`, verified 0.474 invariants,
and game-build handler parity.

← Previous: [06 — Expression Evaluator](06-expression-evaluator.md)  
[Index](../RE-EUPHORIA.md) · Next: [08 — CGACT Dispatch & Blending](08-cgact-dispatch-and-blending.md) →

## Contents

- [§7 Graphics commands](#7-graphics-commands-s-u-c-p)
- [§7.1 CG (create / update)](#71-cg-create--update-s-u)
- [§7.1.1 E/A pending-to-live state machine](#711-ea-pending-to-live-state-machine-s-u)
- [§7.1.2 ID path normalization](#712-id-path-normalization-s-u)
- [§7.2 CGEND](#72-cgend-s-u)
- [§15.1 Verified 0.474 invariants against common engine assumptions](#151-verified-0474-invariants-against-common-engine-assumptions-s-u-c-p)
- [§15.2 Game-build verification of remaining handlers](#152-game-build-verification-of-remaining-handlers-s-u-p)

## 7. Graphics commands [S, U, C, P]

Command handler addresses are in §3.1 and shared kernel addresses in §1.2.

Within `§7`, `CG`/`CGEND` (`§7.1`–`§7.2`) are in this volume; the other `CGACT` kernel sections
live in sibling volumes (all linked directly to the target section anchors):

- [`§7.3`–`§7.6.2`](08-cgact-dispatch-and-blending.md): `CGACT` dispatch, `MERGE`, `TRANSITION`
- [`§7.7`–`§7.8.2`](09-cgact-paint-and-tone-kernels.md): `RECTPAINT` and tone kernels
- [`§7.9`–`§7.9.5`](10-cgact-scaling-and-rotation.md): `SIZE`, `RESIZE`, `ROTATION`
- [`§7.10`–`§7.11`](11-cgact-font-and-filters.md): font, pixel queries, other filters

### 7.1 `CG` (create / update) [S, U]

Handler `0x42041c` (SDK) / `0x420900` (game); keyword indices in §3.2. Lookups use normalized path
(`0x422b61`/`0x423145`, hash + `strcmp`) or `IDNO` numeric mode. Evidence: `p3_cg_vectors.json`
(`run_p3_cg.py`, 6/6 suites with zero differing leaves on game), `ea_sequence_vectors.json`,
`render_compositor_vectors.json` (`r2_normal_file_sx_sy`), `unsized_set_vectors.json`
(`run_unsized_set.py`, 14/14 identical on game), `empty_canvas_flag_vectors.json`
(`run_empty_canvas_flag.py`).

**Creation and `FILE`/`RID`:**

- **Missing image layer** is created only with **`FILE` (or `RID`) and `Z`**, and with an existing parent
  group:
  - `FILE`/`RID` present but `Z` missing → error `0x18790`, return `-1`, nothing created.
  - Without `FILE` and without `RID`, returns **`0`** and creates **nothing regardless of `A`** (`A=0`,
    `A=0 Z=1`, `Z=1` all do one lookup and no loader call, `0x4215c6`–`0x421601` SDK;
    `cg_missing_layer_no_creation`, `p3_cg_vectors.json` `creation.no_file_no_rid_*`). Strict per-command
    error flag `(&DAT_00665a41)[cmd-1]` set by `ERROR` (`0x45aa4c`/`0x45ca6c`) turns this into error `0x18b6e`
    (`101230`, reported through the modal error reporter). Bare `A` without `FILE`/`RID` never creates a 1×1 layer in 0.474.
  - Blank-layer idiom `CG[ID=x E=1 Z=1 FILE='']` (gaiji chain `es_font.yst` L493) creates **1×1
    `(128,128,128,0)`** with no loader call and **`flag7e = 0`**. It composites via opaque job `0x65`:
    over green at `A=256` lands `(128,128,128,0)` verbatim (dst alpha included), at `A=128` gives
    `(64,192,64,128)` (`empty_canvas_flag_vectors.json` `[U]`). In `empty_canvas_flag_vectors_game_diff.json`
    all engine-default `engine_flag_*`/`rule` groups are identical on game; only the harness's forced
    `aware_flag_*` control groups differ (2014 blend-kernel changes, §8.3.3). Port keeps
    `alpha_aware = false` on `FILE=''` canvases (`empty_canvas_composites_opaque_like_job_0x65`) `[P]`.
- **`FILE=name` on an existing layer reloads synchronously** (decoders §1.2, realloc helper `0x426a28`/
  `0x4264e8`, dimensions ≤ 8192), normalizes every `alpha==0` pixel to **`(128,128,128,0)`** via `0x426af0`
  (`0x4265b0` game, global `0x596738`/`0x597738` = `0x00808080`), and timestamps load. It **preserves
  pending E/A values and flags** (`file_rebind` `pending_preserved=true`), replaces pixels/dimensions,
  clears text association, and updates `flag7e` from format (`CG[FILE]` canvas base flag clear; PNG
  decoder sets `flag7e` for colour types 4/6 and forces alpha 255 otherwise at `0x4259fe`; 32-bit BMP sets
  it at `0x425d8e`).
- **`MID=file`** loads a same-size mask and copies **Blue byte** into pixel alpha (`dst[3+4i] = src[4i]`),
  setting `flag7e=1`. Port `FrozenSurface::masked`, `mask_alpha`, and WGSL `composite.wgsl` mode 3 agree `[P]`.
- **`T`, `TID`, `TA`** store mask-transition fields (`t=128, tid="M", ta=64` with `flag7e=1` verified in
  `mask_properties`).
- **`RID=other`** shares the other layer's **image object** (`layer->img = other->img`, `refcount=2`
  verified). `CG` with both `FILE` and `RID` creates a fresh image object. `RID` is the engine's only
  image alias; Euphoria uses it 0 times (`[C]`); port reports `gfx.image.rid.unsupported` without creating
  a ghost node `[P]`.

**`SX`/`SY` and groups:**

- **Group (`ID` ending `/`) creation** requires **`Z`, `SX`, `SY` all present** (either axis may be `0`).
  Without any, returns `0` and creates nothing. `FILE` or `RID` on a group is rejected (`0x18ba0`, return
  `-1`).
- **Zero-dimension group** owns no canvas: compositor skips it regardless of `E`/`A` and composes **none**
  of its children; `CGINFO[SX]/[SY]` = `0`; `CGACT` `COPY2` from it is a no-op.
- **Parent check:** child `CG`/`CGACT`/`LOAD` whose parent group is missing or is an image layer fails with
  error `0x18786` (`100230`) and returns `-1` — **no implicit parent group is created** (`[S, U]`; port
  `unsized_set_is_never_composed` `[P]`).
- **`SX`/`SY` on group vs image with `FILE`:** both allocate an `SX×SY` canvas filled with **`0xFF000000`
  (opaque black)** and copy existing/decoded pixels **1:1 top-left** (cropping on shrink; never scaling).
  For `FILE=''`, `(0,0)` is `(128,128,128,0)` and extended pixels are `(0,0,0,255)`
  (`r2_normal_file_sx_sy`). Group `SX`/`SY` also triggers global E/A flush (§7.1.1). On existing image
  without `FILE`, `SX`/`SY` set logical size fields `[S]` (port `resolve_layer_size` defaults omitted axis to 1
  with diagnostic `[P]`).
- **Unconsumed keywords:** `CASH` and `MIPMAP` are never read by 0.474 `CG` canvas logic; `TEX` is stored
  with no soft-renderer effect (`font_slot_vectors.json`: `CG[ID MIPMAP TEX]` returns `0`, no error).

**Property writes and compound operators:** `X`/`Y` are i64 fields (`+0x60/+0x68` SDK, `+0x68/+0x70` game)
updated via `0x426f14` (`0x421d1c` game) with operator byte `op`: `0` `=`, `1` `+=`, `2` `-=`, `3` `*=`
(`__allmul`), `4` `/=` (`__alldiv` with **`/= 0` keeping old value**). Moving a layer dirties old rect.
`Z`/`SX`/`SY`/`E`/`A`/`T`/`TA`/`MODE` carry decoder range kinds `2/20/20/3/12/12/12/11` (§4.1). Relative
alpha operator results are in §7.1.1.

#### 7.1.1 E/A pending-to-live state machine [S, U]

| Field | SDK | Game |
| --- | --- | --- |
| Live E / pending E value / flag | `+0x81` / `+0x82` / `+0x83` | `+0x89` / `+0x8a` / `+0x8b` |
| Live A (`0..256`) / pending A value / flag | `+0x78` / `+0x84` / `+0x86` | `+0x80` / `+0x8c` / `+0x8e` |

Constructor sets **live E=1, live A=256** and zero pending fields. `CG[E]` and `CG[A]` write only pending
state. Relative `A+=n` reads **live A** (`movswl 0x78(%ebp)` at `0x420704`), clamps `0..256`, and
overwrites pending A: from live `A=200`, two consecutive `CG[A+=30]` both leave pending `230`. `CGINFO[E/A]`
reads live values only.

Compound operators (`0x4217e0` / `0x421d9c`; live `A=200`, RHS `30`): `=` → `30`, `+=` → `230`, `-=` → `170`,
`*=` → `256` (product `6000` clamped), `/=` → `6` (`200/30` truncating), `/=0` → `200` unchanged
(`p3_cg_vectors.json` `alpha_operators`, `ea_sequence_vectors.json` `cg_alpha_operator_matrix`). Record
encoding: integer assign type byte `0` / type word `0x0000`, `+=` type word `0x0100`, float record type
byte `2` / word `2`. Port `ArgValue` carries operator into `apply_layer_params` `[P]` (applied to live property,
then clamped; `/= 0` preserves value).

**Flush** (`0x426c74` / `0x426734`; entry alias `0x426c70` loads `[esp+4]` into `eax` then falls into `0x426c74` — note
`0x426c70` loads `eax` while `0x426c74` expects `eax`/`ebx` tree root per disassembly) applies **E then A**, clears
pending flags even when
unchanged, dirties only on live change, and traverses **pre-order depth-first** (node, children, sibling).
Exactly three triggers (`[S]` verified by enumerating all direct `call` sites of `0x426c74` / game `0x426734`):

| Trigger | Scope / timing | Call site SDK / game |
| --- | --- | --- |
| Frame loop | Whole root tree after VM and before compose | `0x404028` / `0x4040d8` |
| Group-ID `CGACT` (`ID` ends `/`, ID classifier returns `1`) | Whole root tree at `CGACT` entry before `ID2`/`ID3` lookup and before pixel op; sets canvas dirtied and composed with `in_dl = 1` (§8.3.1–§8.3.2) | `0x4270c7` / `0x426b13` (traversal root from `0x7e04a4` via `0x421911` / `0x421ecd`) |
| Group `SX`/`SY` in `CG` | Whole root tree after group canvas resize (two resize paths) | `0x420952` and `0x420a5d` / `0x420e3c` and `0x420f47` |

`0x426c70` (`mov eax, dword ptr [esp+4]` at `0x426c70`, falling straight through into `0x426c74`) is the
one-argument entry alias, and `0x426c74` recurses over child/sibling links via `call 0x426c74` at `0x426cfe`
inside its node loop (`0x426d06: jmp 0x426c79`). Pre-order flush order is verified by `ea_lifecycle_vectors.json`
`frame_flush_preorder` (6/6 cases identical on game in `ea_lifecycle_vectors_game_diff.json`).

Normal-image `CGACT`, `FILE`, `RESIZE`, and image `SIZE` never flush E/A.

State sequence from `(E,A)=(1,256)` with no pending flags (`ea_sequence_vectors.json`, `CGINFO` `0x437600`
captured at store `0x44d3c8` stubbed): `CG[E=0 A=128]` leaves live `1,256` and pending `0,128` flagged;
`CGINFO`, normal `CGACT`, `FILE`, `RESIZE`, and `SIZE` all leave it unchanged (`CGINFO` still `1,256`);
frame or group flush commits live `0,128` and clears flags; next `CGINFO` reports `0,128`. Group `CGACT`
dirty trace on `A→B→C` is `A,B,C` then `A` from operation (`A,B,C,A`); `FILE`/`RESIZE` keep pending `A=128`
with live `200` (`file_rebind_keeps_pending`, `resize_keeps_pending`); two `CG[E=0]` keep live E `1`
(`ea_lifecycle_vectors.json`, real flush `0x426c70`, child `+0x00` under `+0x30`, sibling `+0x0c`). Both
suites pass identically on game.

**`COPY` and E/A** `[S, U]` (`[U]` verified on both builds via `ea_sequence_vectors.json` and `ea_sequence_vectors_game.json`):
`COPY` (kw 58) copies pixels, **live E, live A, pending A + flag**, X/Y, MODE, flag, mask, and filenames,
but **preserves target's pending E value and flag** and never copies Z or GPU texture
(`copy_keeps_target_pending_e`: target `B` keeps `live_e=1, pending_e=0, flag=1`). `COPY2` copies
pixels/dimensions/transparency flag only. Port `apply_cgact` `[P]` follows these rules.

#### 7.1.2 ID path normalization [S, U]

**ID classifier** `0x40ccbc` (SDK) / `0x40d00c` (game) before every `CG`/`CGACT`/`CGEND` lookup (`eax` char out /
classifier status, `edx` ID, `ecx` base path string, stack flag; callers pass base from window/layer context, CG/CGACT
pass current base ID):

- Path-special table `0x665ac0` (game `0x667860`) marks `.`, `:`, `/` at startup (`0x458cc1`). Without a
  special byte, prefixes base only (`CGS1` → `W0/CGS1`), returns `0`.
- With one: leading `:` (and optional `/`) = absolute; leading `/` dropped; else base + `/` prefixed.
  CP932 components stepped via lead-byte table `0x5960a0` (`0x5970a0` game). `./` and `../` special only
  before separator (`../` removes preceding component and separators); trailing `.`/`..` literal;
  consecutive separators preserved as empty components (`W0//CGS1` → `W0/W0//CGS1` recorded edge).
  Trailing `/` stripped and returns **`1`**, otherwise `0`.
- Space outside a trail byte raises engine error `100242` and returns `-1` (handler skips command).
  Backslashes are never rewritten (CP932 trail byte `0x5C` stays part of name).
- Vectors `path_normalize_vectors.tsv` and `path_normalize_vectors_game.tsv` (`run_path_normalize_vectors.py`,
  20,570 cases per build / 41,140 rows, game identical to SDK). Port `path::normalize` matches every row
  (`normalize_matches_the_real_id_classifier` in `crates/yu-gfx/tests/path.rs` `[P]`); two unsafe
  memory-writing engine quirks (`../` leaving base's first byte `W`, `:/` writing nothing, observed as
  8 out of 41,140 rows in that test) are intentionally not copied and asserted in that test.

### 7.2 `CGEND` [S, U]

Handler `0x437400` / `0x436f14` → release `0x4374f8` / `0x43700c`: clears text flags (`img+0x01`, and
`ctx_text = 0` when current text layer), unlinks node, decrements 64-bit `img->refcount` (`+0x50`); **only
at zero** releases GPU texture (`0x40b404`/`0x40b754`), frees buffer `+0x90` and strings `+0x4c`/`+0x1f8`,
and frees image. `RID` sharing layers keep buffer alive until last reference; `COPY`/`COPY2` copies own
their buffers. Vector `cgend_id_release_path` (`ea_sequence_vectors.json`) executes real handler on a
2×2 layer (`1→0` refcount; free path inside `0x4374f8` host-stubbed in harness) and release path
`refcount 2→1` retains buffer.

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
[`§16.1`](16-cross-build-and-error-semantics.md#161-sdk--game-differences-and-verified-invariants-s-u-c-p).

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
| Masked transition reads and alpha | §8.4 | `p0_transition_mask_vectors_game.json` (3/3 `identical`); compositor `r2_mask_transition_tid_ta` in `render_compositor_vectors_game_diff.json` differs on 3 pixel leaves (`[69,79,89,222]` SDK vs `[70,80,90,223]` game etc., alpha-blend rounding — §8.3.3) | Exact masked row kernels on both `soft` (`MaskedRowStream` in `engine_row.rs`) and `wgpu` (`qw_body_step` masked branch in `exact_compose_tail.wgsl` / `exact_qword_kernels.wgsl`) with 0 pixel tolerance (§8.4, §8.3.4) |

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

---

← Previous: [06 — Expression Evaluator](06-expression-evaluator.md)  
[Index](../RE-EUPHORIA.md) · Next: [08 — CGACT Dispatch & Blending](08-cgact-dispatch-and-blending.md) →
