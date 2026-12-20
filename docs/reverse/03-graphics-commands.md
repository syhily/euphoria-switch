# 03 — Graphics Commands (`CG`, `CGACT`, `CGEND`, `CGINFO`, Pixel Kernels, `FONT`)

YU-RIS 0.474 (`yu-ris.exe` 2012 SDK build and `game/euphoriaHD.exe` 2014 game build) reverse-engineering reference —
sections §7 of the complete reference.

- **Index and full section directory:** [`docs/RE-EUPHORIA.md`](../RE-EUPHORIA.md)
- **Grades and binary artifacts:** §0.1–§0.2 in [`01-binaries-and-layout.md`](01-binaries-and-layout.md). Section
  numbers (`§`) are global to the whole reference and are unchanged across volumes.

---

## 7. Graphics commands [S, U, C, P]

Command handler addresses are in §3.1 and shared kernel addresses in §1.2.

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

### 7.3 `CGACT` — fixed priority and one pixel operation [S, U, C, P]

Handlers `0x426fd4` (SDK) / `0x426a20` (game). `CGACT` decodes arguments once (`call 0x41ff31` / `0x420415`
with `eax = 2`), then selects **at most one pixel operation per command**. Selection order is hard-coded in
the handler's branch chain (`[S]` traced through every `kw_table` read in `0x426fd4..0x429d00` / game twin):

```text
ID (kw 0) / ID2 (kw 1) / ID3 (kw 2) / ID4 (kw 3) lookups and common coordinate locals
→ SIZE (kw 20) → SIZE2 (21) → SIZE3 (22) → SIZE4 (23) → SIZE5 (24)   [dispatcher call 0x430838 / game 0x430308]
→ ROTATION (kw 25; `SET` angle read at `[eax*8 + 0x660280]` where `eax = kw_table[25]`, `0x429b28`–`0x429b2f`)
→ SAIDO (kw 27) → MEIDO (kw 28) → SEPIA (29) → AKARUSA (38) → MONO (39)
→ VERTICAL (40) → HORIZONTAL (41) → MOSAIC (42) → BLUR (43) → BLUR2 (44) → BLUR3 (45) → BLUR4 (46)
→ DIFFUSION (47) → RASTER (48) → RASTER2 (49) → RASTER3 (50) → WHIRLPOOL (55) → REVERSE (51)
→ RECTPAINT (52) → RECTPAINT2 (53) → RECTPAINT3 (54) → TEXT (kw 57, preceded by BNO handling)
→ MERGE (30) → MERGE2 (31) → TRANSITION (32) → TRANSITION2 (33) → XOR (34) → AND (35) → TRIM (36)
→ RESIZE (37) → COPY (58) → COPY2 (59) → SWAP (60) → SWAP2 (61) → TEXCOPY (62)
```

- **Keywords present in `ysc.ybn` but never read by `CGACT`** `[S]`: `kw 4 Z2` (`kw_table` byte `0x660ca4`)
  and `kw 26 ROTATION2` (`0x660cba`) have **zero reads** inside `CGACT` (the sole `.text` reference to
  `0x660cba` is at `0x421136` (`movzx edx, byte ptr [0x660cba]`) inside an unrelated handler whose own kw index 26 lands
  on that global byte;
  `kw 20 SIZE` is read via its address `0x660cb4` loaded as an immediate into a register, e.g. `mov ebp, 0x660cb4` at `0x427392`).
  `Z2` and `ROTATION2` therefore never trigger or select a `CGACT` operation on either engine build.
- **BNO without TEXT** is not a pixel operation: after the `SIZE`/`ROTATION`/tone/`RECTPAINT` chain and
  before the `TEXT` branch, if `BNO` (kw 56) is present and `TEXT` (kw 57) is absent, `CGACT` sets the global
  font-slot number via `0x403660` (SDK, `call 0x403660` at `0x429912` and also at `0x429ac6` before `TEXT`;
  game twin `0x403704`, calls at `0x429367` and `0x42951b`, writing `[0x5b353c]` SDK / `[0x5b453c]` game) and
  returns `0`. `BNO` is never part of the pixel-kernel priority competition in the engine `[S]`; also
  `SET` on `ROTATION` (kw 25) is **not** range-clamped by the decoder (`SET` has `flag=2, kind=0` in
  `ysc.ybn`); `ROTATION` reads its angle directly from `arg_int` as a signed 64-bit integer truncated in use.
- **Terminal execution** `[S, U]`: each selected branch calls its kernel or dispatcher and returns
  immediately (`0x429918` success `0`, or `-1` on error, e.g. `0x427f02`–`0x427f1c` after SAIDO). So `SIZE`
  beats `MEIDO`/`RECTPAINT`/`MERGE2`/`COPY2` and `MEIDO` beats `RECTPAINT` (`size_is_terminal`,
  `meido_is_terminal_over_rectpaint` in `cgact_command_vectors.json`, 8/8 cases identical on game).
- **Mode arithmetic** `[S]` (`SIZE` dispatcher `0x430838` / game `0x430308`, byte arg at `[esp+0x24]`):
  `SIZE` passes mode `10` (`0x0a`); `SIZE2`/`SIZE3`/`SIZE4`/`SIZE5` pass `20 + value` / `30 + value` /
  `40 + value` / `50 + value` (`add ebx, 0x14/0x1e/0x28/0x32` at `0x427c2b`/`0x427ce2`/`0x427d99`/`0x427e50`).
  `SIZE` always passes fixed mode `10` regardless of its `0..3` switch value (`0x427b7e` immediate `0xa`;
  §7.9.2). `ROTATION` calls wrapper `0x4337f4` (SDK) / `0x4332cc` (game) rather than `0x430838`, passing
  mode = `ROTATION` switch value `+ 10` (`mov ebx, [eax*8 + 0x660280]; add ebx, 0xa` at `0x429b28`–`0x429b32`,
  so `ROTATION=1` → mode `11`) and angle `SET` in its stack arguments. Port `ScaleProfile` and `SIZE4`
  handling `[P]` (in `crates/yu-gfx/src/state/cgact/apply.rs` and `prebound.rs`): `SIZE4=4` or omitted `SIZE4`
  maps to `ImageAction::SizeBox` (`SurfaceEdit::Size4(..., false)`), `SIZE4=1` maps to
  `ImageAction::SizeSupersample` (`SurfaceEdit::Size4(..., true)`), and any other value reports
  `IMAGEOP_UNSUPPORTED` leaving target pixels untouched (`SIZE4SS` was retired in `50018179`).
- **Front-end `SET` checks inside handler** `[S, U]` (after decoding, before calling the kernel — these run
  even though `SET` itself has decoder `kind = 0`):
  - `SAIDO` (`SAIDO=1` switch): checks `SET` **unsigned `<= 256`** (`cmp eax, 0x100; ja 0x429338` at
    `0x427ea7`/`0x427eac`; game `0x4278f3`/`0x4278f8` → `0x428d8d`). Outside values report `0x18a88` (`101000`)
    and return `-1`.
  - `MEIDO` (kw 28) and `SEPIA` (kw 29): check `SET` unsigned `<= 0xFFFFFF` (`0x427f2c`, `0x427fb1` → error
    paths reporting `0x18a88`), passing colour `SET` to `0x429f19` op `0x0a` (MEIDO) / `0x24` (SEPIA).
  - `AKARUSA` (kw 38) and `MONO` (kw 39): check `SET` unsigned `<= 256` (`0x428036`, `0x4280bb`).
  - `MOSAIC` (kw 42) and `BLUR`..`DIFFUSION` (kw 43–47): check `SET` unsigned `<= 256` (`0x42824a`, `0x42834d`,
    `0x4283d2`, `0x428457`, `0x4284dc`, `0x428565`).
  - `TRIM` (kw 36): checks `SET` unsigned `<= 15` (`cmp eax, 0xf; ja` at `0x428cfe`/`0x428d01` SDK, game
    `0x428753`/`0x428756`). Note `CGINFO` `TRIM` is a *different* keyword on `CGINFO` with decoder `kind = 7`
    (`0..4`); `CGACT` `TRIM` has decoder `kind = 3` (`0..1` on `TRIM` switch value itself) plus this internal
    `SET <= 15` check on its `SET` parameter.
  - `VERTICAL` (kw 40), `HORIZONTAL` (kw 41), and `REVERSE` (kw 51): if `SET` is supplied, check `SET` unsigned
    `<= 1` (`0x428140`/`0x4281c3`/`0x4286a4`; `0..1` branch). `SET` omitted defaults to `0` (local slot
    `[esp+0x54]` initialised to `0` at `0x427aa7`–`0x427ab8`), and `SET=0` behaves identically to `SET=1` for
    these three kernels (the `SET` argument is not read by the flip/invert kernels after validation).
  - `MOSAIC` (kw 42) additionally rejects **any supplied** `X`/`Y`/`X2`/`Y2` keyword (`kw 8, 9, 10, 11` table
    bytes non-zero at `0x428255`–`0x42828b`), reporting `0x18ba3` (`101283`, message-table slot `+0xa8`) and
    returning `-1`. `DIFFUSION` (kw 47) similarly checks `X/Y/X2/Y2` and rejects with `0x18ba4` (`0x42962e`).
  - `MERGE` (30), `MERGE2` (31), `TRANSITION` (32), `TRANSITION2` (33), `XOR` (34), and `AND` (35) require
    `ID2` to be present (`ebx != 0` target image pointer at `0x428a62` etc.) and otherwise report `0x18bb2`
    (`101298`, `0x429759`..`0x429855`) and return `-1` without touching layers. Passing `ID2` equal to `ID`
    (explicit same-layer name) is **accepted** (`ebx != 0`); only omitted `ID2` fails.
  - Port `[P]`: these handler front-end rules are enforced at the start of `GfxState::cgact_image` via
    `reject_cgact_frontend_args` (`crates/yu-gfx/src/state/cgact/image/status.rs`) before glyph-tint or
    other fast paths run. Rejected calls push a recoverable `IMAGEOP_UNSUPPORTED` diagnostic containing the
    exact engine hex code and leave all layer pixels and `flag7e` untouched (the Rust renderer does not
    execute a failed script's operation; game scripts observe the engine's `ret = -1`).

**Regions and clamping** `[S, U]`: ordinary `X/Y/X2/Y2` clamp to `[0, w−1]`/`[0, h−1]`; regions are inclusive
and default to whole layer. **Exactly 12 keywords suppress clamping** (checked for `X/Y/X2/Y2` at
`0x427335`–`0x4273c9` and matching blocks): `RESIZE`, `MERGE`, `MERGE2`, `TRANSITION`, `TRANSITION2`,
`XOR`, `AND`, and `SIZE..SIZE5` (kw `37, 30, 31, 32, 33, 34, 35, 20, 21, 22, 23, 24`). `RECTPAINT`, `TEXT`,
and `COPY2` clamp. Port `apply_cgact` uses the same 12-name `raw_region` list `[P]`. `FX/FY/FX2/FY2`
hundredths are handled in hundredths for `SIZE2` (§7.9.2).

**Implicit targets** (`cgact_implicit_vectors.json`, `run_cgact_implicit.py`, **20/20 cases identical on
both builds** in `cgact_implicit_vectors_game_diff.json`) `[U]`:

- `CGACT` never creates a missing `ID` (returns `0`, nothing created). `COPY2` without `ID2` errors
  `0x18bb0` (`101296`).
- Missing target `ID2` (`COPY`, `COPY2`, `SWAP`, `MERGE`, `SIZE`) is created with `Z=1`, live `A=256`,
  live `E=1` regardless of source Z; initial creation size matches source for `RECTPAINT2`/flips/`SWAP`
  (`cgact_implicit_layers_match_the_engine`). `Z` is a node field (`+0x28`) and `COPY` never copies Z.
- `RESIZE` into missing `ID2` (`resize_id2_vectors.json`, `run_resize_id2.py`, **9/9 cases identical on
  game**) `[U]`: omitted deltas default to `(X, X2, Y, Y2) = (0, w−1, 0, h−1)`, so `575×768` source (with or
  without `SX/SY` — `RESIZE` ignores `SX/SY`) yields `1149×1535`; explicit `X=10, X2=-3, Y=0, Y2=5` yields
  `582×773`. Port freezes at command time via `FrozenSurface::resized`
  (`resize_into_id2_matches_the_engine` in `crates/yu-gfx/tests/state/snapshot_index.rs`) `[P]`. No
  corpus site resizes into `ID2` (`[C]`, `corpus_coverage_audit.json` `RESIZE` sites pass `ID` only).

**`CGINFO` on missing layer vs missing asset:**

- Missing layer → engine `CGINFO` writes `0` for every numeric field (verified in engine vectors and port
  test `cginfo_on_a_missing_layer_answers_zero_for_every_field` `[P]`).
- Missing `FILE` asset → `CGINFO[SX]/[SY]` and `CGINFO[COLOR]` values from port
  (`cginfo_color_of_a_missing_asset_answers_the_default_gray` `[P]`): size `1×1` and default gray
  `(128,128,128,0)` → the packed value `8421504` (port `resolve_asset_size` default `(1, 1)` at
  `crates/yu-vm/src/vm/handlers/media_info.rs:37`). Engine-side `CGINFO[COLOR]` pixel packing is in §7.10.2.
- `CGINFO[ONMOUSE*]` on hidden `E=0` layer reads its own pixel, not layers beneath (§8.5) `[U]`.

Core command vectors (`cgact_command_vectors.json`, **8/8 identical on game**) `[U]`:

| Vector | Observed result |
| --- | --- |
| `clamp_without_operation` (2×2, `X=-5,Y=99,X2=-7,Y2=88`) | Clamped locals `(0,1,0,1)`, no pixel write, return `0` |
| `raw_reversed_region_with_operation` (+ `MERGE2`) | Raw locals `(-5,99,-7,88)`; pixels and `flag7e=0` unchanged |
| `copy2_id_to_id2` | Lookups `["A","B"]`; independent target buffer |
| `size_is_terminal` / `meido_is_terminal_over_rectpaint` | Only first op's dispatcher (`0x430838` / `0x429f19`) runs |
| `rectpaint3_reversed_region` | Pixels unchanged; `flag7e` set to `1` |
| `size_flag_copy_set` / `size_flag_copy_clear` | Target `flag7e` copies source (`1` / `0`) |

Port `CGACT_PRIORITY` contract `[P]` (`crates/yu-gfx/src/state/cg.rs:156`): the Rust slice has **42 entries**.
After `50018179` removed the non-474 `BLUR5`, `BLUR6`, and `TEXSSCOPY` extras, it contains exactly the **41
pixel-operation names** that the 0.474 engine's selection chain reads plus `ROTATION2` (`ysc.ybn` `CGACT`
keyword index `26`, which `[S]` above proves is **never read** by the engine's `CGACT` handler):

- `ROTATION2` is placed between `ROTATION` and `SAIDO` in `CGACT_PRIORITY` and maps to
  `ImageAction::Other("rotation2")` (`crates/yu-gfx/src/state/cg.rs` `IMAGE_ACTIONS`), which the port
  executes as a rotation filter (`crates/yu-render/src/soft/render/image_op/filters.rs` calls
  `crate::soft::imagefilters::apply_rotation(&mut texture, set)`; wgpu maps it to transform mode `9` in
  `crates/yu-render/src/wgpu/plan/pixel_op/filters.rs`). So when `ROTATION` and `ROTATION2` are both
  supplied `ROTATION` still wins, but when `ROTATION2` is supplied alone (with no higher-priority op) the
  port rotates the target whereas the 0.474 engine's `CGACT` handler ignores `kw 26` and either runs
  `BNO` or returns `0` (`CGACT` `ysc.ybn` 63-keyword test table: `KW_NAMES` in
  `crates/yu-gfx/tests/state/cgact_filter_bake.rs`).
- It omits `BNO` (engine `BNO` alone only sets font slot; port handles standalone `BNO` after `selected`
  returns `None` in `crates/yu-gfx/src/state/cgact/apply.rs` and `prebound.rs` via `select_style_slot`) and
  places `TEXT` *after* `RECTPAINT3` and immediately before `MERGE` — matching engine order
  (`RECTPAINT3` → `TEXT` → `MERGE`) once `BNO` is handled outside pixel selection. On the **41 shared
  pixel-operation names**, the relative order of `CGACT_PRIORITY` is identical to the engine order listed above.

### 7.4 Image-op dispatcher `0x429f19` (SDK) / `0x4299a1` (game) [S, U]

`al`/op = dispatcher operation; `[ebp+0x2c]` byte (`flag`) = whether a second layer is supplied (`test ecx, ecx; jne
0x42a95a` at `0x429f86`).
`run_p3_dispatcher.py` executes all **27 cases** through real command pipeline on both builds —
**27/27 identical, zero differing leaves** (`p3_dispatcher_vectors.json`, `p3_dispatcher_vectors_game_diff.json`).

Dispatcher ops recorded: `1` AKARUSA, `2–5` BLUR..BLUR4, `6` COPY, `7` COPY2, `8` DIFFUSION,
`9` HORIZONTAL, `0x0a` (10) MEIDO, `0x11` MONO, `0x12` MOSAIC, `0x13–0x15` RASTER..RASTER3,
`0x16` RECTPAINT family (with `mode` 1/2/3; entries `0x17`/`0x18` also branch to in-place RECTPAINT paths via
`0x429f9b`–`0x429fc0`: `cmp ebx, 0x17` → `je` target `0x42a171` (jump at `0x429fba`), `0x19` REVERSE, `0x1B` SAIDO,
`0x23` VERTICAL,
`0x24` SEPIA, `0x25` WHIRLPOOL.

- **New-buffer self path:** allocates `4*w*h + 4*w + 4` bytes (`(4*h + 4)*w + 4` at `0x429fdf`: 4×4 → 84,
  2×2 → 28, **4×2 → 52 and 2×4 → 44** — non-square cases distinguish `w` from `h`), runs kernel, frees old
  buffer, publishes new pointer and `w/h` (`old_buffer_freed=true`, `buffer_replaced=true`).
  `WHIRLPOOL` additionally allocates scratch blocks (`allocation_sizes=[84, 16, 16, 32]` on 4×4).
- **In-place ops:** `MONO` (`0x11`) and `RECTPAINT` family (`0x16` with `mode=1/2/3`, plus `0x17`/`0x18`)
  mutate target with **no allocation** (`allocation_sizes=[]`, `old_buffer_freed=false`).
  `RECTPAINT2` sets alpha from **`SET` low byte** (`SET=0x80123456` → alpha `0x56` = 86). `MERGE`/`MERGE2`,
  `TEXT`, and same-size `SIZE`/`SIZE2` also write into existing target buffer (§7.9.2, §10).
- **`COPY` (op 6) and `COPY2` (op 7):** dispatched with `flag=1`, source `ID`, target `ID2`. `COPY` copies
  pixels and image attributes (§15.2 item 7 — `COPY` handler wrapper also applies attribute list; Rust
  `copy_attributes` mirrors it `[P]`). `COPY2` produces compact independent allocation (`2×2` region → 28-byte
  allocation) and leaves source unchanged.
- Every executed op materializes CPU pixels at command time; resulting buffer is plain CPU memory.

### 7.5 `MERGE` and `MERGE2` kernels [S, U]

Command direction: **`ID` = source → `ID2` = target** (`merge_copy_vectors.json` proves `ID` source
overwrites `ID2` target starting at `(X,Y)` through target right/bottom edges, not bounded by `X2/Y2`).
Target buffer is written in place; source/target rows are read before blending. Kernel choice by **source
layer alpha `S`** (`0x100` = 256; target layer alpha `D` used in MERGE2):

| Command | Source layer alpha `S` | Kernel SDK / game | Arguments |
| --- | --- | --- | --- |
| MERGE | `256` | `0x4025e4` / `0x402668` | `(dst, src, width*4)` |
| MERGE | `≠ 256` | `0x402514` / `0x402598` | `(dst, src, S, w)` |
| MERGE2 | `256` | `0x402444` / `0x4024c8` | `(dst, src, D, w)` |
| MERGE2 | `≠ 256` | `0x402340` / `0x4023c4` | `(dst, src, D, S, w)` |

Kernel pointer slots `0x5b34d0..0x5b34dc` SDK / `0x5b44d0..0x5b44dc` game (init at `0x403412`–`0x403430`).
Lookup tables: T1 (`d*s/255`) `0x60ea7e` (SDK) / `0x61081e` (game), T2 (`256*s/a`) `0x767460` (SDK) /
`0x769200` (game). Exact formulas (`T1[d][s] = floor(d*s/255)`, `T2[a][s] = floor(256*s/a)` with `a=0 → 0`;
`>>` arithmetic shift; result stored as low byte `& 0xFF` without saturation):

```text
core(dst, src, d'):
    Aout = (d' + As − T1[d'][As]) & 0xFF
    Cout = (Cd + ((Cs − Cd) * T2[Aout][As] >> 8)) & 0xFF

0x4025e4 : core(dst, src, Ad)

0x402514 : w = ((As − T1[Ad][As]) * S) >> 8 ; Aout = (Ad + w) & 0xFF
           Cout = (Cd + ((Cs − Cd) * T2[Aout][As] * S) >> 16) & 0xFF

0x402444 : d' = (Ad * D) >> 8 ; core(dst, src, d')

0x402340 : a1 = (Ad * D) >> 8 ; t = ((As + 1) * a1) >> 8 ; w = ((As − t) * S) >> 8
           Aout = (a1 + w) & 0xFF ; den = Aout + 1 ; delta = ((Cs − Cd) * S) >> 8
           Cout = (Cd + trunc(delta * As / den)) & 0xFF      # signed idiv, truncates toward zero
```

**`ID2` requirement, region placement, target dimensions, and `flag7e` `[U]`** (verified with Unicorn and
in `cgact_subregion_survey.json` / `cgact_full_filter_vectors.json`):

- Omitting `ID2` (`target == source` implicit fallback is **not** performed by the engine) returns `-1` with
  `0x18bb2` (`101298`); all layers stay byte-identical (`rejected_cases` in the survey and the 8 rejected
  `MERGE`/`MERGE2` cases in `full_filter` all show untouched initial pixels and `flag7e`). Supplying
  `ID2` equal to `ID` succeeds and blends the layer with itself in place.
- `X/Y` is the placement offset of the source's `(0, 0)` on the target (`raw_region`: `X/Y` are **not**
  clamped). Explicit `X2/Y2` and `SET` are **ignored** by the `MERGE`/`MERGE2` pixel kernels (Unicorn probe:
  adding `X2, Y2, SET` to `MERGE` changes no pixel and no flag). Source pixels outside the target bounds are
  clipped; target pixels outside the overlap keep their original target-buffer pixels.
- Target buffer is never reallocated or resized by `MERGE`/`MERGE2`: it keeps its pre-existing width/height.
  In `cgact_subregion_survey.json`, initial `B` is `4×4` and stays `4×4` after `MERGE.sub`/`MERGE2.sub` (with
  source `5×4`), whereas non-`MERGE` sub-region filters generally resize `B` (see §7.11). Source layer `A`
  is never modified when `ID2` is present (`source A must be untouched` asserted in `cgact_evidence.rs` and
  `cgact_filter_bake.rs`).
- Target `flag7e` is set to `1` after a successful `MERGE`/`MERGE2` regardless of source `flag7e` and target's
  initial `flag7e` (when source and target are the same layer, `1` is still written). Layer alpha `S` and `D`
  in the table below are the layer alpha words `A` (`+0x78`/`+0x80`), **not** the per-pixel alpha bytes.

Port implementation `[P]`: `apply_merge_at_layers` in `crates/yu-gfx/src/surface/merge.rs` (tables built
with `floor` formulas; loop skips transparent upper pixels when `ua == 0 && !merge2` — matching the engine
kernels leaving `dst` untouched on zero-alpha source — and writes `lp[3] = a_out`).
32-bit `imull` wrap in `0x402514` before `>>16` (`merge_overflow_vectors.json`): at extreme `S` (e.g.
`S = 4096` with `As = 255`, `T2[Aout][As] = 290`, product `(Cs − Cd) * T2 * S` exceeds 32 bits for some
channels) the 32-bit wrapped multiply and the unbounded i64 product differ by multiples of `65,536` after
`>>16`, which vanish modulo `& 0xFF` on output bytes. In all 3 `scalar_alpha` probes (`S = 256, 4096, 65535`) the
recorded `official` output matches both `matches_wrapped` and `matches_math` (`true` for all
entries in the JSON), so the low-byte result is identical either way. Port `apply_merge_at_layers` clamps
`src_la`/`dst_la` with `.min(256)` `[P]` (`crates/yu-gfx/src/surface/merge.rs:85`); kernel `T2[a][s]` with `a = 0` is
`0` in the table.

Verified kernel outputs (`merge_golden_full.tsv` — 22,540 rows read by
`matches_22540_unicorn_vectors` in `crates/yu-gfx/tests/surface/merge.rs:16`, which asserts
`(cases, direct_probes) == (20580, 1960)` (`0x4025e4` MERGE 980 + `0x402444` MERGE2 8,820 + `0x402514`
MERGE-alpha 3,920 + `0x402340` `S != 256` rows 6,860 = **20,580** dispatch-reachable rows checked bit-exact,
plus **1,960** `0x402340` `S == 256` rows counted as direct-probe rows skipped in the `match` at lines 32–34).
All **22,540** TSV rows also satisfy the four scalar formulas above (`0` mismatches on independent Python
re-evaluation).

| Kernel | `dst` | `src` | `D` | `S` | Output |
| --- | --- | --- | --- | --- | --- |
| `0x4025e4` | `(50,60,70,0)` | `(200,100,50,1)` | 256 | 256 | `(200,100,50,1)` |
| `0x4025e4` | `(50,60,70,128)` | `(200,100,50,128)` | 256 | 256 | `(149,86,56,192)` |
| `0x402514` | `(50,60,70,0)` | `(200,100,50,2)` | 256 | 200 | `(28,122,38,1)` (alpha wraps `50+234→28`) |
| `0x402444` | `(50,60,70,255)` | `(200,100,50,255)` | 256 | 256 | `(200,100,50,255)` (normal opaque MERGE2) |
| `0x402340` (direct probe only, never at `S=256` dispatch) | `(50,60,70,255)` | `(200,100,50,255)` | 256 | 256 | `(199,99,51,255)` (`den=256`) |
| `0x402340` | `(50,60,70,128)` | `(200,100,50,128)` | 128 | 128 | `(134,82,59,112)` |
| `0x402340` | `(50,60,70,0)` | `(200,100,50,100)` | 256 | 1 | `(50,60,226,0)` (`70−100` wraps) |

Complete-handler `merge_copy_vectors.json` (`run_merge_copy_vectors.py`, 3/3 identical on game; merge
`0x435ac4`→`0x4355a4`, merge2 `0x43605c`→`0x435b44`, copy kernel `0x42bc48`→`0x42b718`): on 4×4 with
`X=1,Y=1,X2=2,Y2=2`, opaque MERGE2 writes pixels `5..15` leaving `0..4` unchanged (reaches target edges);
source alpha 128 with `D=256` calls `0x402340` per row giving `(87,70,65,254)` first pixel; `COPY2` result
survives source overwrite, source refcount 0, and same-name `FILE` rebind. Transparent source pixels in
`MERGE` leave target unchanged (`ua == 0 && !merge2` skip in `merge.rs:129` `[P]` and kernel).

### 7.6 `TRANSITION` and `TRANSITION2` [S, U, P]

#### 7.6.1 `TRANSITION` (`0x436228` SDK / `0x435d1c` game) [S, U, P]

`ID` = A (`from`), `ID2` = B (`to`), `ID3` = **target**. Entry (`0x43623d`–`0x436262`) null-checks the three
layer-object pointers (`ID`/`ID2`/`ID3`); a null layer object substitutes `0` for its image pointer (`ebx`/
`esi`/`ebp` null stubs `0x4363e1`/`0x4363d6`/`0x4363cf`) rather than branching straight to exit. Buffer
pointers `+0x90` of all three images are checked non-null at `0x4362df`–`0x43630b`; if any pixel buffer is
null the function returns `0` without writing (`0x4363c5`).

Weight `f = min_signed(SET, 255) + 1` (signed `jg` clamp to `255` at `0x4362c0`–`0x4362cf`). Geometry helper
`0x435c88` sets `[0x7e0a5c]` (`width` in pixels), `[0x7e0a60]` (`height` in rows) and offsets from target
dimensions and `X/Y` placement. The handler calls **`[0x5b34a0]`** once per target row (`0x436397`) with byte
count `[0x7e0a5c] * 4` (`0x436384`–`0x43638e`) and `(dst, A_row, B_row)`.

Row-kernel pointer `[0x5b34a0]` (game `[0x5b44a0]`) depends on CPU startup level (`0x403254` SDK / `0x4032f8`
game, `[S]` stores at `0x4032f6` level 1 / `0x4033ef` level 2 / `0x4034e8` level 3 in SDK; game stores to
`0x5b44a0` at `0x40339a` level 1 and `0x403493`/`0x40358c` levels 2/3):

| CPU level | Row kernel SDK / game | Behaviour per BGRA byte (all shifts arithmetic) |
| --- | --- | --- |
| Level 1 | `0x402cac` / `0x402d50` | Complete 8-byte MMX qwords (`count >> 3` qwords): `f < 128` → `A + ((B − A)*f >> 8)`; `f == 128` → **`(A >> 1) + (B >> 1)` (`psrlw 1` + `paddw`, rounds down)**; `f > 128` → `B + ((A − B)*(256 − f) >> 8)`. |
| Level 2 or 3 | `0x402a48` / `0x402aec` | Same MMX formulas except **`f == 128` uses `pavgb` (`(A + B + 1) >> 1`, rounds up)**. |
| Scalar tail (both levels) | Scalar loops in each kernel (`0x402b24` / `0x402d88` 4-byte steps + `0x402c77` / `0x402f0a` byte tail) | Last `byte_count & 7` bytes (for BGRA rows the last 0 or 4 bytes = final odd pixel) **always use `A + ((B − A) * f >> 8)`** for every `f`, including `f == 128` and `f > 128`. |

`[U]` direct Unicorn execution of all four row-kernel bodies across widths `1..19` and `f = 0..257` (plus
`300`): SDK `0x402cac` ≡ game `0x402d50`, and SDK `0x402a48` ≡ game `0x402aec`; the only difference between
level 1 and level 2/3 kernels is `f == 128` on complete MMX qword bytes (0 mismatches at every other `f`).

`cpu_blend_transition.tsv` (real handler on level-2/3 default setup, **798 data rows** = 2 colour pairs ×
widths `1, 2, 3` × all `SET` values `0..256`) is matched by this model with **0 mismatches on all 798 rows**
(`pair 0`: `A=(0,0,255,255)`, `B=(255,0,0,255)`; `pair 1`: `A=(1,3,5,10)`, `B=(200,100,50,20)`): `SET = 127`
(`f = 128`) gives `128` on the MMX pair of 2×1 and `127` on 1×1 and on the last odd pixel of 3×1; `SET = 128`
(`f = 129`) gives `128` on all three widths. Alpha blends with the same per-byte formula. Written in place
into `ID3` with `flag7e` set (`0x4362b8`). `cpu_blend_transition_game.tsv` data rows are byte-identical to
SDK. Used once in the corpus (`es_sprite.yst` pc5301/L7612, `[C]` verified by direct YSTB scan).

Port `[P]` (`transition_pixel` / `blend_transition` in `crates/yu-render/src/soft/imageop.rs:142`):
`if scalar_tail || weight < 128` → linear form, `else if weight == 128` → `(a + b + 1) >> 1` (`pavgb` form),
else third form (plus `clamp(0, 255)` which is a no-op for valid weights); `blend_transition` sets
`scalar_tail` at `ww % 2 == 1 && x == ww - 1` — matching the engine's level-2/3 kernel on odd-width rows.

#### 7.6.2 `TRANSITION2` (`0x4363f4` SDK / `0x435eec` game) [S, U, P]

Not used by the Euphoria corpus (`[C]` 0 sites in YSTB scan); verified by `p0_transition2_vectors.json` and
`p0_transition2_vectors_game.json` (`run_p0_transition2.py`, **7/7 groups identical across builds** in
`p0_transition2_vectors_game_diff.json`).

- **Roles and placement** `[U]` (`roles` in vectors): `ID` = A (`from`), `ID2` = B (`to`), `ID3` = mask,
  `ID4` = target. A, B, and mask are left unchanged; result is written into `ID4` with `flag7e` set
  (`0x436496` SDK / `0x435f8e` game); `ID4`'s former pixels and alpha are ignored (`target_pixels_ignored`,
  `id4_alpha_ignored`). Missing layer objects substitute null image pointers on entry (`0x43673c`/`0x436731`/
  `0x43672a` stubs and `ebp` from `ecx`), and each branch checks its required `+0x90` pixel buffers before
  writing (`0x436573`–`0x4365a5` checks all four buffers in the blend branch), returning `0` if a required
  buffer is null. Regions use `X/Y/X2/Y2` placement via `0x435c88`.
- **Progress weight `f`** (`0x43649a`–`0x4364b5` SDK / `0x435f95`–`0x435fb0` game, signed i32):
  `edx = min_signed(SET, 255)`, then `inc edx; neg edx; add edx, 0x101` → **`f = 256 − min_signed(SET, 255)`**
  (e.g. `SET = −50` → `f = 306`, `SET = 300` → `f = 1`). Branches on `f`:
  - `f == 256` (`cmp edx, 0x100; je` at `0x4364c5`/`0x4364cb` → `0x43669f`; game `0x435fc0`/`0x435fc6` →
    `0x43619a`): **`SET <= 0` copies A** (`ID` buffer) to `ID4` via `[0x5b348c]` (game `[0x5b448c]`) row-copy
    kernel (`0x401780` at all CPU levels).
  - `f <= 1` (`cmp eax, 1; jg 0x436573` at `0x4364d3`/`0x4364d6` → fallthrough `0x4364dc`; game `0x435fce`/`0x435fd1`
    fallthrough `0x435fd7`): **`SET >= 255` copies B** (`ID2` buffer) to `ID4` via `0x401780`.
  - `f > 1` (including `1 < f <= 256` and all negative `SET` where `f = 256 − SET > 256`): jumps to `0x436573`,
    calls the weight-table builder (`eax = f`, `edx = SET2` loaded from `[esp+0x6c]` at `0x4365ab` — handler
    normalizes absent `SET2` to `0` before this point, hence `set2_0_equals_absent`) and blends per pixel
    using the mask. Negative `SET` therefore enters the builder with `f > 256` (not forced to pure A; for
    `SET = -50, SET2 = 0`, `f = 306` gives `T[j] = min(306, 255) + 1 = 256`, which is pure A — matching
    `grid` `SET = -50` rows where `set2 = None` (`0`) yield `out = A`, while negative `SET` with non-zero
    `SET2` produces the wrapped formula weights verified in `grid`).

- **Weight-table builder `0x436860` (SDK) / `0x43635c` (game)** `[S, U]`: writes **256 `i32` entries** to a
  global LUT at **`0x767060` (SDK) / `0x768e00` (game)**. Inputs: `eax = f`, `edx = SET2`. All arithmetic is
  32-bit wrapping with arithmetic shifts (`>>`):

  - **`SET2 == 256`** (hard threshold): let `ebx = 256 − f` (`esi = -f`, `ebx = esi + 0x100`).
    - If `ebx > 800` (`jg 0x436900`): `memset(T, 0, 4*ebx)` and no `256` fill (since `ebx >= 256`).
    - If `ebx <= 800`: runs `for eax = 1 .. ebx (inclusive): T[eax−1] = 0` (`mov [eax*4 + lut − 4], 0` at
      `0x4368c4`–`0x4368d5`) **only when `-f >= −255`** (`cmp eax, 0xffffff01; jl 0x4368d9` at `0x4368bd`);
      when `f > 255` (`-f < −255`) the zero loop is **skipped**. Then if `ebx < 256` writes `256` to
      `T[ebx..255]` (`0x4368d9`–`0x4368fc`, address `eax = 4*ebx` into `T` up to byte offset `< 0x400`).
    - For normal `0 <= f <= 256` this reduces to `T[j] = 0` for `j < 256 − f` and `T[j] = 256` for
      `j >= 256 − f`.
  - **`SET2 != 256`**: `base = ((SET2 >> 1) * f) − (SET2 << 7) + f` (32-bit wrapping); loop accumulator `ebx`
    starts at `0` and adds `SET2` each step (`0x43689a`), so at step `j` (`0..255`) it holds `j * SET2`
    (mod 2^32). `v = ((j * SET2) >> 1) + base`; then `esi = min_signed(v, 255)` (`cmp esi, 0xff; jle` clamp
    at `0x436886`) and **`T[j] = esi + 1`** (`inc esi` at `0x436893`). Thus `v >= 256` maps to `256`, and
    negative `v` stays negative (`T[j] = v + 1 <= 1`, routed to copy B by the pixel loop). With `SET2 = 0`
    and `1 < f < 256`, `base = f` and `T[j] = f + 1` for all `j` (uniform weight, mask ignored).

  Both builders were executed directly in Unicorn over `f ∈ {−50, −10, −1, 0, 1, 50, 128, 200, 255, 256, 306}`
  × `SET2 ∈ {256, 0, 3, 128, 300, −5}`: SDK and game outputs are **identical (0 differing entries)** and match
  the exact loop model above. Port `transition2_weight_table`
  (`crates/yu-render/src/soft/imageop/transition2.rs:102` `[P]`) implements `SET2 == 256` as `j < (256 − f)`
  (exact for `0 <= f <= 256`; outside that range the engine's `f > 255` zero-loop skip is not reproduced)
  and the `SET2 != 256` formula with running `acc.wrapping_add(set2)` after each entry, so entry `j` computes
  `v = (j*set2 >> 1) + base` with `i32` wrapping — algebraically identical to the machine accumulator loop.

- **Pixel blend** (row kernel `0x436758` SDK called per row at `0x436669`; pixel loop `0x43677a`–`0x4367e9`):
  `w = T[mask_byte_0]` — mask **Blue** byte (`movzx ecx, byte ptr [ebx + eax]` with byte offset advancing by 4).
  `cmp eax, 1; jg blend` (`0x436789`/`0x43678c`, signed `jg`):
  - `w <= 1` (signed, i.e. `w < 2`): copy **B** (`ID2` pixel) unchanged, all 4 bytes (`0x43678e`–`0x4367a5`).
  - `w > 1` (signed `w >= 2`): for each channel `c` (BGRA, alpha included):
    `out[c] = (B[c] − (((B[c] − A[c]) * w) >> 8)) & 0xFF` (`imul` 32-bit then `sar 8` then `sub` from `B`,
    low byte stored without saturation). **`w` is the weight of A**: `w = 256` gives `A`.

`lut` vectors in `p0_transition2_vectors.json` record `T` at indices `[0, 1, 2, 3, 63, 127, 199, 255]`
(`run_p0_transition2.py:202`); all 8 recorded `(SET, SET2)` pairs match this builder with 0 mismatches on
both builds. All **1,440** rows of `grid` (**10** `SET` values `[-50, -1, 0, 1, 7, 64, 128, 199, 255, 256]` ×
**8** `SET2` choices `[None, 0, 3, 64, 128, 255, 256, 300]` × **6** mask bytes `[0, 5, 64, 128, 200, 255]` ×
**3** A/B colour pairs — factorization verified from JSON) match the full composition model above with
**0 mismatches**. Port tests `transition2_sweeps_match_the_kernel_on_both_builds` (`transition2.rs`)
and `blend_transition.rs` check the Rust implementation against these vectors `[P]`.

### 7.7 `RECTPAINT` family [S, U]

Kernel `0x42ba64` (SDK) / `0x42b528` (game), in place over inclusive region `X..X2, Y..Y2`:
`RECTPAINT` (52) writes `(SET & 0xFFFFFF) | 0xFF000000`; `RECTPAINT2` (53) sets only byte 3 (`alpha` =
**low byte** of `SET`, e.g. `0x80123456` → `0x56`); `RECTPAINT3` (54) writes full `SET` BGRA dword
(alpha = high byte `(SET >> 24) & 0xFF`).

**Transparency flag (`flag7e`) rule** — `rectpaint_flag_vectors.json` (`cases` group is `identical: true`
on game in `rectpaint_flag_vectors_game_diff.json` with `differing_leaves: 0`, covering all 14 case rows in
`cases`; port `paint_flag` (`crates/yu-gfx/src/state/cg.rs:144`, re-exported as `yu_gfx::state::paint_flag`) and its
call sites in `crates/yu-gfx/src/state/cgact/image.rs` `[P]`):

| Action | Flag condition (for target layer of the operation) | Resulting `flag7e` |
| --- | --- | --- |
| `RECTPAINT` (52), in place (no `ID2`) | Always | Unchanged (`0` stays `0`, `1` stays `1`) |
| `RECTPAINT` (52), with `ID2` | Always | Copies **source** `flag7e` onto target `ID2` |
| `RECTPAINT2` (53) | `alpha` (`SET` low byte) `== 255` AND region covers whole layer | `0` |
| `RECTPAINT2` (53) | `alpha` `< 255`, or partial region (even when region writes 0 pixels) | `1` |
| `RECTPAINT3` (54) | Alpha byte `((SET >> 24) & 0xff) == 255` AND region covers whole layer | `0` |
| `RECTPAINT3` (54) | Alpha byte `!= 255`, or partial region (even when `b3 == 255` or region writes 0 pixels) | `1` |

Here `alpha` for `RECTPAINT2` is `SET & 0xff` (`0x80123456` → alpha `0x56` = 86). Whole-layer coverage is
tested on the **original requested coordinates before clamping** (`X <= 0`, `Y <= 0`, `X2 >= w-1`,
`Y2 >= h-1`, with omitted edges defaulting to the bounds): e.g. `(X, Y, X2, Y2) = (0, 0, 10, 2)` on `4×4`
covers the whole 4×4 pixel area when painted but has `X2 = 10 > w-1 = 3`, which is still accepted as whole
(`x2 >= w-1` holds), whereas `(0, 0, 3, -1)` has `Y2 = -1 < h-1` and counts as partial (`flag = 1`). Reversed
clamped regions such as `(X, Y, X2, Y2) = (0, 0, 3, -1)` write only row 0 (y clamped `0..0`) and set `flag = 1`.

Verified vector rows: `RECTPAINT2 set=255 region=[-1,-1,-1,-1]` → `flag=0`; `set=255 region=[0,0,0,0]` →
`flag=1`; `RECTPAINT3 set=0xff030236` (`4278985782`) with whole region → `flag=0` (even when `X2/Y2` is
clipped back from `10` to `w-1`, whole coverage is preserved); the same `RECTPAINT3` with partial region
`(1,1,2,2)` on `4×4` → `flag=1` (Unicorn re-verified); `set=0x000c2200` (`795702`, alpha `0`) → `flag=1`.
`SET` omitted defaults to `0` (`RECTPAINT` paints black opaque, `RECTPAINT2` paints alpha `0`, `RECTPAINT3`
paints all zeros).
With `ID2` present, target layer `B` is first filled with **source layer `A`'s pixels** (and resized to
source `W×H`), then the rectangle region is painted; outside the painted region `B` therefore holds source
pixels, not `B`'s previous pixels (`cgact_subregion_survey.json` `RECTPAINT*.sub.id2_1` all match this with
100% deterministic bytes).

**Partial and boundary regions** (`cgact_pixels.tsv` non-comment rows — 98 data rows — are byte-identical to
`cgact_pixels_game.tsv` row for
row `[S, U]`; `render_boundary_vectors.json` has `identical_cases: 21` in `render_boundary_vectors_game_diff.json`;
port `Paint::apply` (`crates/yu-gfx/src/surface.rs:171`) and private `paint_axis`
(`crates/yu-gfx/src/surface.rs:246`) plus `yu_gfx::state::cg::region_covers_whole`
(`crates/yu-gfx/src/state/cg.rs:125`, re-exported in `yu_gfx::state`) `[P]`):

- Absent edge defaults to bound (`X→0`, `X2→w−1`, `Y→0`, `Y2→h−1`), then each endpoint is clamped to
  `0..size−1`, then loop runs inclusive.
- A region entirely before buffer (`X=-5, X2=-3`) clamps to `(0, 0)` and **paints column 0**; a region
  entirely beyond it (`X=5, X2=9` on width 4) clamps to `(3, 3)` and **paints column 3**. Region that
  remains reversed after clamping writes no pixels and still applies the flag rule above.
- Explicit `(0,0)-(w-1,h-1)` counts as whole layer for `RECTPAINT2` alpha-255 flag (`region_covers_whole`
  also treats omitted edges as whole bounds; `rectpaint53_0_0_3_3_set0000ff` → `flag=0`).
- Reversed `COPY2` region note: `COPY2` (kw 59) is outside the 12 raw-region keywords (§7.3) and clamps its
  `X/Y/X2/Y2` coordinates. Reversed-region cases (cases copy2_reversed_2_1 and copy2_reversed_3_1 in
  `cgact_matrix_vectors.json`, 41/41 matrix groups identical on game in `cgact_matrix_vectors_game_diff.json`)
  pass identically on both engine builds; port `apply_cgact` mirrors that behavior (`[P]`).

### 7.8 Tone kernels (`MEIDO`, `AKARUSA`, `REVERSE`, `SAIDO`) [S, U, C, P]

`SAIDO` (kw 27 switch, `SET` strength checked `<= 256` unsigned in handler, §7.3) scales saturation around
grey; `MEIDO` (kw 28, `SET` colour checked `<= 0xFFFFFF` unsigned at `0x427f2c`) uses three per-channel LUTs;
`AKARUSA` (kw 38 switch, `SET` strength `<= 256` checked at `0x428036`) adds brightness; `REVERSE` (kw 51)
inverts colour. All four preserve source alpha on full-region runs (with the sub-region alpha quirk noted
below). `MONO` (dispatcher op `0x11`, kw 39 switch with `SET <= 256` check at `0x4280bb`) runs in place
(`p3_dispatcher_vectors.json` shows no allocation) and has **0** corpus `CGACT` sites (`[C]` direct YSTB
scan). Corpus `CGACT` tone keyword counts from direct YSTB scan (`[C]`): `MEIDO=1` **10** sites,
`AKARUSA=1` **7** sites, `REVERSE=1` **4** sites, `SAIDO=1` **7** sites.

- **`MEIDO`** (kernel `0x42ef58` SDK / `0x42ea28` game): three 256-entry LUTs built per channel `v` of `SET`
  (`B/G/R` bytes of the 24-bit `SET`) with `hi = max(v − 128, 0)`, `lo = max(128 − v, 0)`:
  `lut[x] = (x + (((255 − x) * hi) >> 7) − ((x * lo) >> 7)) & 0xFF` (low byte stored). Verified by **1,036**
  pixels in `p0_tone_kernel_vectors.json` and `p0_tone_kernel_vectors_game.json` (`run_p0_tone_kernels.py`;
  `p0_tone_kernel_vectors_game_diff.json` reports **5/5 groups identical, 0 differing leaves**, game twin
  kernels `MEIDO 0x42ea28`, `AKARUSA 0x42b8a8`, `REVERSE 0x42f6d0`, `SAIDO 0x42f7b8`). Port
  `apply_meido` / `meido_channel` (`crates/yu-gfx/src/surface/glyph.rs`) and WGSL `transform.wgsl` mode 3 `[P]`.
- **`AKARUSA`** (kernel `0x42bdd8` / `0x42b8a8`): `out = clamp(c + SET − 128, 0, 255)` for `SET` in `0..256`
  (1,036 pixels verified on both builds; `SET = 128` is identity). Sub-region quirk on original when
  `x0 = 1 > 0`: alpha in output comes from column `x0 − 1` (`subregion_x0_1_set128` on 2×2 input alphas
  `11, 22, 33, 44` returns `[[40,50,60,11], [100,110,120,33]]` — alpha `11` and `33` instead of `22` and `44`;
  `subregion_x0_1_set64` likewise keeps `11, 33`; general rule verified for `x0=1,2,3`: alpha comes from source
  `(ox, Y0+oy)` with `ox` relative to `0` (so source column `x0-1` for pixel `ox=0`, and column `ox` in
  general). Port `apply_cgact_filter_rgba` reproduces this exact quirk (§7.11) `[P]`. All 7 corpus
  `AKARUSA` sites pass `AKARUSA=1` (`[C]`).
- **`REVERSE`** (kernel `0x42fc00` / `0x42f6d0`): `out[c] = 255 − c` (`255 − B, 255 − G, 255 − R`) with alpha
  preserved on full region (1,000 pixels verified on both builds). Same sub-region alpha quirk on original
  (`subregion_x0_1` yields `[[215,205,195,11], [155,145,135,33]]`; general alpha source is `(ox, Y0+oy)`
  just like `AKARUSA` and `SAIDO`); port `apply_cgact_filter_rgba` reproduces the same rule `[P]`.
  All 4 corpus `REVERSE` sites pass `REVERSE=1` (`[C]`). Also `VERTICAL` (kw 40) and `HORIZONTAL` (kw 41)
  are exact mirrors on RGBA with source alpha (§7.11).

#### 7.8.1 `SAIDO` kernel formula [S, U]

SDK `0x42fce8`, game `0x42f7b8`. `p0_tone_kernel_vectors.json` `saido` records **2,080** pixels (recomputed
from `run_p0_tone_kernels.py:170-208` and JSON structure): `257` `SET` values `0..256` × 4 sample pixels
(`1,028`) + `13` boundary `SET` values `{0, 1, 32, 64, 127, 128, 129, 130, 192, 200, 254, 255, 256}` × 4
boundary pixels (`52`) + `250` random `(SET, pixels)` cases × 4 pixels (`1,000`) = **2,080** (all identical
on game). Kernel arguments (`run_p0_tone_kernels.py:56-64`): `eax = DST`, `edx = SRC`, `ecx = x0`, stack
args `[y0, x1, y1, w, h, out_w, out_h, SET]` (`SET` read at `[esp+0x38c]` at `0x42fd59`).

Grey is looked up from a stack LUT built for sums `0..765` (`ebx = 0 .. 0x2fd` at `0x42fd29`–`0x42fd42` using
signed `imul 0x55555556` division-by-3 = `trunc(sum/3)`), stored at `[esp + sum + 4]` and read as `byte`
(`0x42fe31`/`0x42ffa2`) → `gray = (B + G + R) // 3` for non-negative byte sums. Exact scalar formula
(re-evaluated in Python against **all 2,080** recorded JSON pixels: **0 mismatches**; `>>` arithmetic shift,
`trunc_div` signed division truncating toward zero):

```text
gray = (B + G + R) // 3

if SET < 128:
    k = 128 - SET
    out[c] = (c + ((gray - c) * k >> 7)) & 0xFF     for c in (B, G, R)
else:
    a = SET - 128
    d[c] = c - gray
    trial[c] = c + (a * d[c] >> 7)
    gain = a
    for c in (B, G, R):                              # overshoot pass, 0x430000..0x430096
        if trial[c] > 255:
            lim = trunc_div((255 - c) * 128, d[c])   # d[c] != 0 whenever trial[c] > 255
            if lim < gain: gain = lim
    for c in (B, G, R):                              # undershoot pass, 0x43009d..0x4301d9
        if trial[c] < 0:
            lim = trunc_div((-c) * 128, d[c])        # d[c] != 0 whenever trial[c] < 0
            if lim < gain: gain = lim
    out[c] = (c + (d[c] * gain >> 7)) & 0xFF         for c in (B, G, R)
out_alpha = source_alpha
```

One shared `gain` per pixel is applied to all three colour channels: both passes take `min(gain, lim)`
(`cmp ebx, eax; jle skip; mov ebx, eax` in each step, so signed minimum is kept). Example on `(10,100,250,7)`
at `SET = 192`: `gray = 120`, `d = (−110, −20, +130)`, `a = 64` gives `trial = (−45, 90, 315)`. The overshoot
pass on `R` (`trial = 315 > 255`) limits `gain` from `64` to `trunc((255−250)*128/130) = 4`; the undershoot
pass on `B` (`trial = −45 < 0`) limits `gain` to `min(4, trunc((−10)*128/(−110)) = 11) = 4`. Output = `(10 + ((-110*4)
>> 7), 100 + ((-20*4) >> 7), 250 + ((130*4) >> 7))` =
`(10 − 4, 100 − 1, 250 + 4)` = `(6, 99, 254, 7)` — matches JSON and Unicorn trace.

Outputs on input BGRA `(10, 100, 250, 7)` from `saido.boundary` (identical on game):

| `SET` | Output |
| --- | --- |
| `0` | `(120,120,120,7)` |
| `127` | `(10,100,248,7)` |
| `128` | `(10,100,250,7)` (identity) |
| `129` | `(9,99,251,7)` |
| `192` / `200` / `255` | `(6,99,254,7)` |

**Corpus `SAIDO` and `SD` data flow (`[C]` direct YSTB/YSLB/YSVR binary parse):**

- All **7** `CGACT[SAIDO=1]` sites are in `es_sprite.yst` at `(pc, source line)`: `(3017, 4404)`, `(3055, 4460)`,
  `(3587, 5418)`, `(3617, 5455)`, `(3748, 5648)`, `(3866, 5861)`, `(5808, 8368)`. Each is inside an enclosing
  `IF (... != 128)` condition on the value passed as `SET` (verified by block-stack parse of enclosing `IF`
  instructions at those source lines: every site's innermost enclosing `IF` compares that exact `SET`
  variable with `128` using tag `0x21` `!=` and i16 `128`).
- Label `es.CM.SD.SET` is called via `GOSUB` **86** times (`[C]`, `sd_calls.tsv` and direct scan agree):
  `PINT = 32` 43 times, `PINT = 128` 43 times. In `ysl.ybn`, label `es.CM.SD.SET` is record index `2802`,
  **script 26 (`es_sprite.yst`), `pc = 4805`**. Its function body (`pc4805..4807`, L6837–L6839) calls
  `es.WA.SET` then executes `LET` writing global **slot 1084** (`V` packet `40 3c 04` → slot `0x043c` =
  1084) from `_PINT[1]` (the first `PINT` argument). Exact window bytes at `pc4806` L6838 (`cid = 39` `LET`): target
        window 0 `48 03 00 40 3c 04` (tag `72` slot `0x043c` = **1084**) and RHS window 1 `56 03 00 40 32 00 42 01 00 01
        29 01 00 00` (tag `86` reference to slot `0x0032` = **50**, which is `_PINT` in `DECLS_0474[50]`, indexed by
        `i8` `1` and closed by tag `41`; `_PINT[idx]` reads `ctx + 0xba0 + 88*g + 8*idx`, matching GOSUB `PINT` store
        slots — §2.1 and §13.1). Strings `es.SP.SD.SET` and `es.EF.COM.SD` appear **0** times in any
  of the 588 YSTB expression pools.
- Global **slot 1084** in `ysv.ybn` (`YSVR` parsed directly from `+0xa`, all 2,662 records consumed to exact
  EOF `37,647`) has `kind = 1, type = 1` (integer scalar, `ndims = 0`), **initial value `128`**.
- Persistence of slot 1084: `SAVE` at `es_sprite.yst` L4066 (`pc2800`) saves `SET = slot 1084` with runtime
  `DNO = (<slot 3212> + 231)`, and `LOAD` at L4236 (`pc2940`) restores `LET = slot 1084` from
  `DNO = (<slot 3214> + 231)`. `DNO` is a computed expression (not a fixed literal `+71`), and neither
  `LOAD` variable restoration nor `LET` applies an `0..256` range clamp to slot 1084. However, compiled
  writes through `es.CM.SD.SET` supply `32` or `128`, and every `CGACT[SAIDO]` call site is guarded by
  `SET != 128`, so compiled play applies `SAIDO` strength `32` (or any value restored into slot 1084 that is
  `!= 128` and `0 <= SET <= 256`, since values outside `0..256` are rejected by the `CGACT` front-end
  `SET <= 256` unsigned check before reaching the kernel). Thus `SAIDO` strength `32` is demonstrated in
  normal compiled play, and other `SET` values within `0..256` (such as `200`) are **reachable-by-state** via
  unclamped save-data restoration into slot 1084.

#### 7.8.2 Reachability vectors and conclusion [U, C]

`reachability_vectors.json` and `reachability_vectors_game.json` (`run_reachability_vectors.py`,
**10/10 cases identical on both builds** in `reachability_vectors_game_diff.json`; Rust consumer
`reachability_vectors_match_the_kernels` in `crates/yu-render/tests/soft/imageop/reachability.rs` `[P]`):

- `SAIDO` kernel on `[(10,100,250,7),(200,50,0,200),(0,128,255,255),(255,255,255,1)]` (`saido_kernel_32` etc.
  in JSON): `SET=32` → `[(92,115,152,7),(112,74,62,200),(95,127,159,255),(255,255,255,1)]`; `SET=128` →
  identity (`equals source`); `SET=200` → `[(6,99,254,7),(200,50,0,200),(0,128,255,255),(255,255,255,1)]`
  (only the first pixel changes at `SET=200`). All match the scalar formula above; the three `SET` values
  produce three distinct outputs.
- `ROTATION` (`0x434a64` / `0x434544`) on that 2×2 pixel block: `SET=0` and `SET=360` equal source;
  `SET=180` → `[(255,255,255,1),(0,128,255,255),(200,50,0,200),(10,100,250,7)]`; `SET=45` → four `(0,0,0,0)`
  pixels; `SET=90` → `[(204,204,204,204),(0,0,0,0),(200,50,0,200),(0,0,0,0)]` (showing untouched prefill and
  zeroed span pixels); `SET=270` → `[(204,204,204,204),(0,0,0,0),(204,204,204,204),(0,0,0,0)]` (`summary`
  `rotation_injective_angles: [45, 90, 180, 270]`).

These vectors prove kernel-level acceptance of `SAIDO` `SET` values `32`/`128`/`200` and `ROTATION` angles
`0/360/180/45/90/270` (all within the engine's handler input ranges). Combined with the script data flow
above, `SAIDO` at `32` is exercised by normal compiled calls, and `SET` values in `0..256` beyond `32`/`128`
are reachable via `LOAD` into slot 1084. Exact non-reachability of a specific intermediate angle or `SET`
inside those ranges would require a full official execution trace, which is not claimed here.

### 7.9 Size, resize, and rotation kernels [S, U, C]

Shared SIZE-family dispatcher `0x430838` (SDK) / `0x430308` (game); `SX`/`SY` at `CGACT` are absolute output pixel dimensions.

#### 7.9.1 `RESIZE` and `img+0x99` (`REMALLOC`) [S, U]

`RESIZE` (kw 37 switch with decoder `kind = 3` on switch value `0..1`; border delta keywords `X/X2/Y/Y2` have
`kind = 0`. Kernel `0x437019` SDK / `0x436b21` game; copy helper `0x437280` / `0x436d94`, both verified
instruction/function starts in respective PEs):

- `X/X2/Y/Y2` are **relative border deltas**: X = left, X2 = right, Y = top, Y2 = bottom. Positive expands
  that side, negative crops it. Kernel computes `new_w = old_w + X + X2`, `new_h = old_h + Y + Y2`
  directly (no absolute-region conversion). Non-positive output dimensions reject the operation.
- **Omitted keywords default to `(0, w−1, 0, h−1)`** of source in the handler's coordinate slots
  (`resize_id2_vectors.json`), so bare `RESIZE` expands right/bottom by `w−1`/`h−1` giving `(2w−1)×(2h−1)`
  (`575×768` → `1149×1535`). SDK manual example `X=10, Y=20, X2=-30, Y2=-40` = left `+10`, top `+20`,
  right `−30`, bottom `−40`, matching machine code. All 24 corpus sites (`es_button.yst` ×12,
  `es_sprite.yst` ×12) pass explicit deltas.
- **Fill operand is a memory load, not immediate colour:** SDK `0x4370d6` is `push dword [0x596738]`
  (`DAT_00596738 = 0x00808080`), game `0x597738` (`0x00808080`). `fill32` (`0x4019a0`, same address in
  both builds, args `(dst, byte_count, value)` at stack `+4/+8/+0xc`) writes `byte_count/8` qword pairs
  via `movq` plus one dword when `(byte_count/4) & 1` — fills every added pixel with **BGRA
  `(128,128,128,0)`**. Port `apply_resize` and wgpu resize pass fill `0x00808080` (BGRA), verified by
  `cgact_pixels_match_0474_unicorn_vectors` and `extent.rs`.
- Copy geometry (`0x437280`): source starts at `(max(−X, 0), max(−Y, 0))`, destination at
  `(max(X, 0), max(Y, 0))`, old right/bottom clipped by X2/Y2. Verified 2×2→4×3 `X=0, X2=2, Y=0, Y2=1`:

  ```text
  (10,20,30,40)     (50,60,70,80)     (128,128,128,0) (128,128,128,0)
  (90,100,110,120)  (130,140,150,160) (128,128,128,0) (128,128,128,0)
  (128,128,128,0)   (128,128,128,0)   (128,128,128,0) (128,128,128,0)
  ```

- **Flag (`flag7e`):** target `flag7e` becomes `1` if any delta is positive (`X`/`X2`/`Y`/`Y2` > 0), otherwise
  it inherits source `flag7e` (`source_flag7e || any_positive` verified in Unicorn on both `ID` and `ID2`
  cases; `apply_resize` / `image.rs` use this exact formula). Non-positive output dimensions reject the
  operation (engine returns `-1`, port keeps previous surface and emits `IMAGEOP_UNSUPPORTED`).

Port `apply_cgact_filter_rgba` and `resize_rgba` (`crates/yu-gfx/src/surface/cgact_filter.rs`) share the exact
BGRA→RGBA and resize formulas with §7.11 and are verified against both recorded JSON evidence and
`GfxState` end-to-end layer baking (`crates/yu-gfx/tests/state/cgact_filter_bake.rs`).

- **`img+0x99` single writer:** written only by `CG[REMALLOC]` (kw 28, store at `0x42121f` SDK / `0x42171b`
  game, value via `0x4217e0`), and only read by SIZE-family entry (`cmp byte [ebx+0x99], 1` at `0x43094a`
  SDK / `0x43041a` game). `RESIZE` never touches it. When `0x99 == 1` with `ID2` and both dimensions
  shrink, SIZE dispatcher reuses `ID2` allocation without free/pointer publication but **still runs the
  mode kernel and updates `w/h`** (proved by §7.9.2 vector).

#### 7.9.2 `SIZE` and `SIZE2` allocation and sampling [S, U]

Shared dispatcher `0x430838` (SDK) / `0x430308` (game). `SX`/`SY` at `CGACT` are **absolute output pixel dimensions**
(not percentages; `CGACT` `SX`/`SY` have
decoder `kind = 2` `>= 1` and the `CGACT` handler also checks `SX−1 <= 0x1FFF` unsigned, i.e. `1..8192`, at
`0x427b4e` before calling the size dispatcher). Mode byte passed to dispatcher `0x430838` at `[esp+0x24]`
(`movsx edi, byte ptr [esp + 0x84]` after pushes at `0x4308cf`): `SIZE` = fixed `10` (`0x0a`, immediate
`mov byte ptr [esp+0x24], 0xa` at `0x427b7e`); `SIZE2`/`3`/`4`/`5` = `20`/`30`/`40`/`50` + keyword value
(`add ebx, 0x14/0x1e/0x28/0x32` at `0x427c2b`/`0x427ce2`/`0x427d99`/`0x427e50`; so `SIZE2=1` → 21, `SIZE4=4` →
44, `SIZE4=1` → 41).

**Allocation / reuse:**

- No `ID2`: always allocates new output.
- With `ID2` (`ID` input → `ID2` output): equal output dims reuse `ID2`'s own buffer (in-place overwrite);
  different dims allocate and replace — **except** `ID2` `img+0x99 == 1` and both dimensions shrinking →
  reuse `ID2` allocation and still run kernel, then update `w/h`.
- Unicorn vector `[U]` (engine behavior): In `size2_remalloc_reuse` (`cgact_matrix_vectors.json`):
  2×2 input scaled by `SIZE2` into a 4×4 `REMALLOC` target reuses the same buffer pointer
  (`ptr_before == ptr_after` in the recorded engine run), updates target logical size to `2×2`
  (`B.w = 2, B.h = 2`), and writes the sampled pixels
  (`[[0,10,20,200],[3,13,23,203],[12,22,32,212],[15,25,35,215]]` into the reused layout).
  `cgact_matrix_vectors_game_diff.json` reports **41/41 groups identical on game, 0 differing leaves**.
  So "`REMALLOC` leaves pixels untouched" is false. **Port `[P]` boundary:** Rust's
  `crates/yu-render/tests/soft/imageop/matrix.rs` tests only the `size2_remalloc_reuse.B.pixels` bytes via
  `scale::bilinear(..., ScaleProfile::Legacy)` — it does not assert buffer-pointer reuse. In current
  `yu-gfx`, `CG[REMALLOC]` is parsed only into `layer.extra` (`crates/yu-gfx/src/state/params.rs`) and is
  never read by SIZE/`update_surface` allocation (`SurfaceEdit` publication swaps `FrozenSurface`
  textures rather than `ID2`'s `img+0x99` C++ buffer).
- `SIZE` family copies source `flag7e` transparency flag to target (or leaves unchanged if source==target).

**`SIZE` nearest kernel** (`0x40fc74` / game `0x40ffcc`; worker `0x41d5ec` / `0x41dad0`):
`step_x = trunc(((x1 − x0 + 1) << 16) / dst_w)` (16.16 fixed), `map[i] = (i*step_x) >> 16`. Worker
zero-fills leading/trailing out-of-range columns and out-of-range rows; no edge clamp (`1024→1025`
repeats last column only because truncated step maps index 1024 to 1023).

**`SIZE2` bilinear coordinate mapping (hundredths):** `rx = x2 − x`, `dw = 100*out_w`, `den = dw − 100`
(or `100` when zero, i.e. `out_w = 1`), `f = trunc((x % 100) * 256 / 100)` (C signed `%` and `/`):

```text
if dw < rx:  a = f, b = 0      else:  a = 0, b = f
map_x[i] = trunc(rx * (i*256 + a) / den) + b        (same independently for y)
ix = trunc(x / 100) + (map_x[i] >> 8) ; fx = map_x[i] & 255
```

Fractional-start vectors (`cgact_pixels.tsv` `size2_fx_*`, `hundredth_starts_match_the_0474_worker` on
8×1 source `B = 30*i`, output 1×1 `rx=100`):

- `FX` 0/10/20/30/40/50/60/70 → `B` 0/2/5/8/11/15/17/20.
- Output 3×1 `rx=100`: `FX=0` → `0/15/30`; `FX=33` → `9/24/39`; `FX=50` → `15/30/45`.
- Output 1×1 `rx=200`: `FX` 0/25/50/75 → `B` 0/15/30/45.

Rounding region to whole pixels first agrees only by coincidence. The 2 corpus sites
(`es_sprite.yst` L8160/L8183) feed `FX/FY/FX2/FY2/FSX/FSY` from sprite variables. Port materializes this
on CPU on both backends via `bilinear_hundredths` (`crates/yu-gfx/src/surface/scale.rs`) and
`scaled_hundredths` (`crates/yu-gfx/src/surface/frozen/scale.rs`, `SurfaceEdit::ScaleHundredths`).

**Two different bilinear rounding kernels:** direct `0x41004c` (SDK) / `0x4103a4` (game) vs threaded
setup `0x410c34` / `0x410f8c` + worker `0x41d2f8` / `0x41d7dc`:

```text
Direct:     h0 = floor((p00*(256−fx) + p01*fx) / 256)
            h1 = floor((p10*(256−fx) + p11*fx) / 256)
            out = floor((h0*(256−fy) + h1*fy) / 256)

Threaded:   out = floor((p00*(256−fx) + p01*fx)*(256−fy) / 65536)
                + floor((p10*(256−fx) + p11*fx)*fy / 65536)
```

Direct uses `psrlw 8` after each horizontal `paddusw` (`0x410b4f`–`0x410b75`); threaded uses two `pmulhuw`
and `paddusb`. RGB and alpha use identical arithmetic. Selection at `0x430bc5`–`0x430c61` (SDK) and
`0x430695`–`0x430731` (game: threaded `0x410f8c` called at
`0x4306ef`, direct `0x4103a4` called at `0x430731`): threaded iff `[0x5b34ec] != 0` and `[0x59604c] != 0`
(game `[0x5b44ec]` and `[0x59704c]`). `default_paths.json` records `size2_cpu_feature_0 = ['0x41004c']` and
`size2_cpu_feature_1 = ['0x410c34']` (identical on game). Verified: direct
matches 36 boundary-weight vectors + 500 random 4-pixel cases; threaded matches every pixel of 3×3→5×4
differential.

**Port deterministic profile `[P]`:** port configuration field `scale_profile` in `GfxState` config
(`crates/yu-gfx/src/state/config.rs:25`, `GfxConfig::default()` at `config.rs:44` sets
`crate::ScaleProfile::default()`) defaults to `ScaleProfile::Modern` (`#[default]` on `ScaleProfile` in
`crates/yu-gfx/src/surface/scale.rs`), avoiding dependence on x86 `cpuid` dispatch.

Direct sample vectors (`p00=(10,20,30,40), p01=(50,60,70,80), p10=(90,100,110,120), p11=(130,140,150,160)`):

| fx | out at fy=128 | fy | out at fx=0 |
| --- | --- | --- | --- |
| 0 | `(50,60,70,80)` | 0 | `(10,20,30,40)` |
| 1 | `(50,60,70,80)` | 1 | `(10,20,30,40)` |
| 127 | `(69,79,89,99)` | 127 | `(49,59,69,79)` |
| 128 | `(70,80,90,100)` | 128 | `(50,60,70,80)` |
| 254 | `(89,99,109,119)` | 254 | `(89,99,109,119)` |
| 255 | `(89,99,109,119)` | 255 | `(89,99,109,119)` |

Generated source `p(i)` with BGRA `((37i+11)&255, (73i+7)&255, (29i+101)&255, (53i+23)&255)`:
direct `3×3→5×4` starts `(11,7,101,23) (29,43,115,49) (48,80,130,76) (66,116,144,102) (85,153,159,129)` on
row 0 and ends `(233,189,19,85) (123,97,33,111) (14,6,48,138) (32,42,62,164) (51,79,77,191)` on row 4.
Threaded `3×3→5×4` differs from direct **only** at flat row-major indices
`5, 7, 10, 11, 12, 13, 14`, with threaded values `(84,152,157,127)`, `(121,54,187,181)`,
`(158,212,131,149)`, `(134,121,146,176)`, `(110,29,159,201)`, `(128,67,174,143)`, `(146,103,189,84)`
respectively. Full 20-pixel vectors are asserted by `hundredth_starts_match_the_0474_worker` / scale
tests rather than duplicated here. Direct `5×4→3×3` rows are `(11,7,101,23) (85,153,159,129) (159,43,217,235)` /
`(160,170,190,36) (106,60,120,142) (52,78,178,248)` / `(54,78,24,50) (128,224,82,156) (202,114,140,6)` (9 pixels, 3 rows
— exact matrix).

#### 7.9.3 `SIZE4=4` (mode 44) integer box filter [S, U]

Both corpus `SIZE4` sites pass `SIZE4=4` (`es_eris.yst` pc332/L782 and `es_system.yst` pc184/L434) →
dispatcher mode `44`. Setup `0x40ca40` (SDK) / `0x40cd90` (game); worker `0x41cffc` (SDK) / `0x41d4e0`
(game) (232 normalized instructions identical). Setup splits rows across workers when worker gate
`DAT_005966f4` is `> 0` (real play has gate `1`).

CPU startup `0x403254` (SDK) / `0x4032f8` (game) picks CPU level from SSE bytes `0x5b34ec`/`0x5b34f0`
and config bytes `0x59604c`/`0x596050` (`0x59704c`/`0x597050` game): level ≤ 1 installs **divide**
helper `0x40171c` at `[0x5b34cc]` (`0x5b44cc` game); level ≥ 2 installs **MMX2 `pavgb`** helper `0x4016d8`.
**Both helpers reside at identical addresses `0x40171c` and `0x4016d8` in SDK and game binaries** (code
identical — verified byte comparison and game CPU init stores). `default_paths.json` / `default_paths_game.json` record
`startup_cpu_levels = {level1: '0x40171c', level2: '0x4016d8', level3: '0x4016d8'}`, `size4_divide_pointer =
['0x40171c', '0x40171c']`, and
`size4_pavgb_pointer = ['0x4016d8', '0x4016d8']` (`default_paths_game_diff.json` **5/5 identical**).
`[0x5b34cc]` is stored twice in startup (`0x403364` writes `0x40171c`, `0x40345d` writes `0x4016d8`, level 3
shares level 2's store — `[S]` verified store table).

Worker uses **one ratio from width only** for both axes:

```text
r = trunc(src_w / dst_w)
source block for output (x, y) = (X + x*r, Y + y*r) size r×r
out channel = sum(block channels) / (r*r)       # signed division truncating toward zero
```

- `X2`/`Y2` and source height do not determine ratio. No clipping, boundary clamp, or zero fill: leftover
  rows/cols ignored when output smaller; excessive output reads beyond source allocation.
- `r = 0` (upscale such as 3×3→5×4) reaches **division by zero (#DE)** — not an upscaler. Port skips
  `ImageAction::SizeBox` when `source.width / size.width == 0` and skips `ImageAction::SizeSupersample`
  when `size.width > source.width || size.height > source.height` (advancing `next_texture_seq()` without
  running the kernel, in `crates/yu-gfx/src/state/cgact/image.rs` `image.rs:134–141`).
- `r = 1` (including same size) copies top-left-aligned 1×1 grid.
- Generic `r != 2` accumulation wraps as **signed 16-bit** before division and stores low byte; alpha
  averaged like RGB.

Special `r = 2` path calls four-pixel row helper `[0x5b34cc]`:

```text
0x40171c (divide): out = floor((p00 + p01 + p10 + p11) / 4)          # unpack, paddusw, psrlw 2
0x4016d8 (pavgb):  out = avg_up(avg_up(p00, p10), avg_up(p01, p11))  # avg_up(a,b) = (a+b+1)>>1
```

For channel `(0,0,0,3)` divide gives `0` and pavgb gives `1`; 999 of 1,000 random 2×2 BGRA inputs differ on
at least one channel. In port `size4` (`crates/yu-gfx/src/surface/scale.rs:199`), `ratio == 2 && profile ==
ScaleProfile::Modern` computes the pairwise average `avg_up(avg_up(p00,p10), avg_up(p01,p11))` with
`a0 = p00 + p10 + 1`, `a1 = p01 + p11 + 1`, `out = ((a0>>1) + (a1>>1) + 1) >> 1` (the exact `0x4016d8`
expression with cross-row pairing `p00,p10` and `p01,p11`; the `average` helper `(a+b).div_ceil(2)` is
written inline in this loop), while other ratios and `ScaleProfile::Legacy` use wrapping `i16` `sums[c]`
and `(sums[c] as i32 / count) as u8` (low byte of `sum / (ratio*ratio)`).

Worker-level vectors with `p(i) = (i, 10+i, 20+i, 30+i)`:

```text
3×3→5×4: x86 divide-by-zero fault (r=0)
5×4→3×3: p0 p1 p2 / p5 p6 p7 / p10 p11 p12                         (r=1)
4×4→2×2: (2,12,22,32) (4,14,24,34) / (10,20,30,40) (12,22,32,42)   (r=2)
5×5→2×2: (3,13,23,33) (5,15,25,35) / (13,23,33,43) (15,25,35,45)   (r=2, row/col 4 unread)
3×3→2×2: p0 p1 / p3 p4                                            (r=1)
```

Allocation/reuse decisions are those of §7.9.2.

#### 7.9.4 `SIZE4=1` (mode 41) partial supersampler [S, U]

Kernel `0x4325f4` (SDK) / `0x4320cc` (game), both instruction starts verified; selected when
`SIZE4=1` (port maps to `ImageAction::SizeSupersample` / `SurfaceEdit::Size4(..., true)` calling
`size4_supersample`).

- Executes only when `out_w <= region_w && out_h <= region_h`; upscale returns **without writing
  destination**. For `k = 0…2*out_n − 1`:
  `map_n[k] = ((trunc(k*65536 / (2*out_n)) * region_n) >> 8)`.
- Four samples at map pairs `(2x,2y)`, `(2x+1,2y)`, `(2x,2y+1)`, `(2x+1,2y+1)` with fractional weights
  `fx`, `fy`:

  ```text
  h0 = p00 + ((p01 − p00)*fx >> 8) ; h1 = p10 + ((p11 − p10)*fx >> 8)
  sample = (h0 + ((h1 − h0)*fy >> 8)) & 255
  out = (sample00 + sample01 + sample10 + sample11) >> 2
  ```

  Alpha treated like RGB.
- Scalar reference matched all written pixels for `5×4→3×3`, `6×5→4×4`, `3×3→3×3`, `8×8→5×5`. Main
  loops write only `x < out_w − 1` and `y < out_h − 2`: **last column and last two rows are left
  unwritten**, and upscale leaves whole destination unwritten. Those bytes keep previous allocation
  contents (`U` = untouched, not a colour):

  ```text
  3×3→5×4: all 20 pixels U (prefill 0xCC in harness)
  5×4→3×3: (1,11,21,31) (3,13,23,33) U
           U             U             U
           U             U             U
  ```

  Port tests represent untouched regions explicitly rather than inventing a fixed official BGRA value.

#### 7.9.5 `ROTATION=1` and `RZ` data flow [S, U, C]

`ROTATION` branch (`0x429ad1` in SDK `CGACT`): when `X` (kw 8), `Y` (kw 9), `X2` (kw 10), and `Y2` (kw 11)
are all absent (`kw_table` bytes `0x660ca8..0x660cab` all zero at `0x429ad1`–`0x429b00`), it selects wrapper
mode = `ROTATION` value + 10 (`mov ebx, [eax*8 + 0x660280]; add ebx, 0xa` at `0x429b28`–`0x429b32`, so
`ROTATION=1` → mode `11`; note keyword `ROTATION` is kind 5 `0..3` so value `1` gives mode `11`, and value `0`
gives mode `10` if `ROTATION=0` is passed — corpus passes `ROTATION=1`) → wrapper `0x4337f4` (SDK) /
`0x4332cc` (game) at `0x429b48`. When any of `X/Y/X2/Y2` is present it branches to `0x429b68` instead. In the
corpus call no `X/Y/X2/Y2` are passed (site args are only `ID`, `ROTATION`, `SET` — `[C]` verified), so mode
`11` path applies:
→ kernel `0x434a64` / `0x434544` (both instruction starts verified). Wrapper preserves source `w/h`,
allocates/reuses destination, copies four BGRA channels for written pixels, and sets transparency flag
according to angle.

`SET` is integer degrees (floats truncated toward zero before handler). Kernel computes
`angle = C_remainder(angle, 360)`, `theta = angle * 3.1415926535 / 180`, `s = trunc(65536*sin(theta))`,
`c = trunc(65536*cos(theta))` via x87 `fsincos`/`fistp` with control word `0xC00` (truncate toward zero —
not Ghidra's generic `ROUND`). With `cx = w/2`, `cy = h/2` (integer division):

```text
base_x = cx*65536 + s*cy − c*cx
base_y = cy*65536 − cx*s − c*cy
sx = (base_x + c*x) >> 16
sy = (base_y + s*x) >> 16
copy source[sy*w + sx] only when 0 <= sx < w and 0 <= sy < h; otherwise leave destination pixel untouched
```

Non-cardinal positive angles use **quadrant scanline spans with zero fill** (not full-canvas sampling).
Corner points computed in kernel's x87 operation order under process control word `0x027F` (53-bit
precision, §15.7) and truncating conversion:

```text
P0 = (trunc(cx − cos*cx + sin*cy),               trunc(cy − sin*cx − cos*cy))
P1 = (trunc((w−cx−1)*cos + cx + sin*cy),         trunc((w−cx−1)*sin + cy − cos*cy))
P2 = (trunc((w−cx−1)*cos + cx − sin*(h−cy−1)),   trunc((w−cx−1)*sin + cy + cos*(h−cy−1)))
P3 = (trunc(cx − cos*cx − sin*(h−cy−1)),         trunc(cy − sin*cx + cos*(h−cy−1)))
A(Q) = Q.x + 1 + trunc((h − Q.y)*(−s)/c)     B(Q) = Q.x + 1 + trunc((−Q.y*c + h*c)/s)
C(Q) = Q.x + 2 + trunc((h − Q.y)*(−s)/c)     D(Q) = Q.x + 2 + trunc((−Q.y*c + h*c)/s)
```

Per row use current `y` of named pair, clamp start to `>= 0` and end to `<= w−1`, copy for `start <= x < end`,
and advance pair `y` components after each row:

| Angle range | Start | End (exclusive) | Pair advanced |
| --- | --- | --- | --- |
| 0…90 | `max(C(P0), D(P2))` | `min(B(P0), A(P2))` | P0, P2 |
| 90…180 | `max(C(P1), D(P3))` | `min(B(P1), A(P3))` | P1, P3 |
| 180…270 | `max(D(P0), C(P2))` | `min(A(P0), B(P2))` | P0, P2 |
| 270…360 | `max(D(P1), C(P3))` | `min(A(P1), B(P3))` | P1, P3 |

- Exactly `90°`/`270°`: `start = max(w/2 − h/2, 0)`, `end = min(w/2 + h/2, w − 1)`, `x < end`.
- `0°` row-copies source; `180°` fully reverses axes; **negative C remainder** enters no writing branch
  and leaves destination allocation untouched (`U`).

Exact per-row write order: `memset(row, 0, start*4)` → `start <= x < end` sampling loop (no-write on
out-of-bounds source leaves the just-zeroed pixel at `0` if inside span) → `memset(current_ptr, 0, (w − end)*4)` where
`current_ptr` is `row + end*4` only when loop ran, else `row + start*4`. This order
explains even-sized 90°/270° and overhanging span bytes.

Scalar model with this exact order matched **4,380 real-kernel vectors** (`rotation_vectors.tsv`,
`run_rotation_vectors.py` over 3×3, 4×4, 5×5, 7×7, 4×6, 6×4, 8×8, 9×5, 12×12, 2×3, 1×1, 5×2 for every
angle 0…359 plus −45, −1, 360, 450, 725):

- Game kernel `0x434544` produces the identical table (`rotation_vectors_game.tsv`).
- Requires process control word `0x027F`: under Unicorn reset `0x0000` (24-bit precision) `fsincos`
  collapses sin 45° and cos 45° and 45° square corners shift by one pixel (§15.7).
- Port `crates/yu-gfx/src/surface/rotation.rs` `apply` (f64 transliteration of exact op order) is bit-exact
  on all 4,380 vectors (`matches_unicorn_vectors` in `crates/yu-gfx/tests/surface/rotation.rs`, plus
  `soft_cgact_rotation_matches_unicorn_vectors` and GPU counterpart in `capture`). Only `sin`/`cos`
  libm inputs could differ in last bit (matched x87 `fsincos` for every integer angle).

Unicorn samples (source `p(i) = (i+1, i+11, i+21, i+31)`, digits `1`…`9` denote pixels `p(0)`…`p(8)`,
`0` = zero-filled pixel `(0,0,0,0)`, `U` = untouched `0xCC` prefill):

```text
3×3, 0°:    1 2 3 / 4 5 6 / 7 8 9
3×3, 90°:   3 6 0 / 2 5 0 / 1 4 0        (last column zero; source top-right lands top-left)
3×3, 180°:  9 8 7 / 6 5 4 / 3 2 1
3×3, 45°:   all nine = (0,0,0,0)
3×3, −45°:  all nine = U
5×5, 45°:   only (3,2),(2,3),(3,3),(2,4) copied from source indices 12,11,17,15; rest (0,0,0,0)
4×4, 45°:   only (2,3) copied from source index 9; all other pixels (0,0,0,0)
```

In top-left CPU coordinates 90° is counter-clockwise; manual says "clockwise" but executable mapping is
authoritative.

**Corpus `ROTATION` site and angle-source variable data flow** (`[C]` direct YSTB/YSLB/YSVR binary parse,
packet-exact): sole `ROTATION` site is `es_sprite.yst` **pc5335 / L7677** with arguments `ID` (`kw 0`),
`ROTATION = 1` (`kw 25`), and `SET = (360 * 1000000) − slot_3435` (raw packets: `0x49` i32 `360`, `0x49` i32
`1000000`, tag `42` `*`, tag `72` var-ref payload `40 6b 0d` → scope byte `0x40` and slot u16 `0x0d6b` =
**3435**, tag `45` `-`). Kernel takes C remainder of the angle modulo `360` — **no divide by one million
and no `48°` constant**. Since `360 * 1000000` is an exact multiple of `360`, `SET mod 360 == (−slot_3435) mod 360` (C
signed remainder).

- **Slot 3435** is not a static record in `ysv.ybn` (`[S]` all 2,662 `YSVR` records parsed to exact EOF; no
  record has `slot == 3435`). Across all 588 script bodies it has **exactly one** assignment: `FLT` at
  **`es_sprite.yst` pc5161 / L7407** setting slot 3435 to `<arr A>[i] + <arr B>[i]` (two array elements summed
  as float). It is read by `IF (slot 3435 != 0)` at L7643 (`pc5318`) and `LET` at L7656 (`pc5328`) prior to
  the `ROTATION` site.
- Claims that `RZ` comes from `es.EF.COM.RZ` or `LOAD[DNO=+48]` are **not supported** by the
  binaries or scripts: the strings `es.SP.RZ.SET`, `es.EF.COM.RZ`, and `es.EF.COM.SD` occur **0** times in
  the expression pools of all 588 decrypted YSTB script bodies (they exist as label names in `ysl.ybn`
  pointing into `es_sprite.yst` — `es.EF.COM.RZ` at `pc1593` L2249 and `es.SP.RZ.SET` at `pc4235` L6230 —
  but no compiled `GOSUB`/string packet references them), and no `LOAD` or `SAVE` references slot 3435.
- Because the site is guarded by `slot 3435 != 0` and its source is a computed runtime sum of two array
  elements written by `FLT`, non-multiple-of-360 angles from script state are **reachable in normal compiled
  play**; exact value distribution at runtime requires a real execution trace and is not assumed here.
  Full kernel behaviour across `0..359` and negative angles is verified by `rotation_vectors.tsv`.

### 7.10 `CGACT[TEXT]` and `FONT` [S, U, C]

- **`BNO` (kw 56):** sets current font slot global `[0x5b353c]` (game `[0x5b453c]`) via `0x403660`
  (called at `0x429ac6` before TEXT loop). Does not select a different blitter — all 8 slots use the
  GDI/DIB path described in this section (`0x43d4c8` / game `0x43e1a4`). **No pre-baked `fnt_s*` bitmap atlas**
  is used by this path (glyphs are rasterized through GDI `TextOutA`). All **9** corpus `BNO` sites
  (`es_sprite.yst` L847–L1168, `[C]` direct YSTB scan) use `BNO=1, TEXT=1` (`strict-review-summary.json`
  `target_values.BNO` = `{"1": 9}`). Ink and background colours come from the font slot's colour fields
  configured by `FONT`, not from `CGACT[TEXT]`'s `SET` keyword.
- **`TEXT` blit and `DRAWMODE`:**
  - Per-character path in `CGACT` `TEXT` branch calls `0x405554` (SDK; `call 0x405554` at `0x428a1e`, SDK
    instruction start `0x405554` verified) / game twin `0x405604` (`call 0x405604` at `0x428473`, game
    instruction start `0x405604` verified) → GDI rasterization `0x43d4c8` (`0x43e1a4` game) `TextOutA` into
    per-slot `size×size` 1-bpp DIB → blitters `0x405d88` (SDK; instruction start verified) / `0x4060d0`
    (game; instruction start verified) and `0x4078f0` (instruction start in both PEs) write tinted pixels
    into layer buffer at `(x, y)`. Text becomes plain surface pixels
    (later image ops overwrite it; `COPY`/`COPY2` copy it).
  - DIB cleared to `0xFF`, black `TextOutA`: **DIB bit `0` = glyph ink**, **DIB bit `1` = non-ink
    background** (`run_bno_vectors.py`, `bno_command_vectors.json`, both builds `bno_command_vectors_game.json`):
    - **`DRAWMODE = 0` (default, initialized at `0x45c1cb` by `mov byte ptr [edi + 0x5b35f8], dl` with `edx`
      zeroed at `0x45c1c9` — instruction start `0x45c1cb` verified in SDK `insn_starts`; game twin store to
      `0x5b45f8` at `0x45e1ec` also verified): writes the whole cell** — `ink_pixel` `[0, [3,2,1,255]]`, `non_ink_pixel`
      `[1, [0,0,0,255]]`, `changed_count = 64` on 8×8 (64 pixels changed),
      one raster call and one blit call. Bit `0` receives ink/foreground colour and bit `1` receives
      background colour, both alpha 255, no source-over.
    - **`DRAWMODE = 1`:** writes only ink pixels (`changed_pixels = [[0, [3,2,1,255]]]`), leaving non-ink
      destination pixels untouched. Neither mode does source-over blending.
- **Coordinates, passes, and bounds:**
  - `TEXT` is outside the 12 raw-region keywords, so `X=-1` clamps to `0` (`negative_x_clamped_to_zero`
    → ink at `x=0`). Two 1-byte glyphs at requested width 16 advance 8, placing ink at `x=0` and `x=8`
    (`two_glyph_advance`).
  - `SET=1` on `CGACT[TEXT]` draws 9 blit passes (8 directional outline offsets plus centred fill) in
    recorded order (`outline.coordinates` in `bno_command_vectors.json`): `(1,−1), (1,0), (1,1), (0,−1), (0,0), (0,1),
    (−1,−1), (−1,0), (−1,1)` — outer loop `dx = +1, 0, −1`, inner loop `dy = −1, 0, +1`
    (`4294967295` in the JSON dump is unsigned `−1`). Fill `(0,0)` is the **5th pass**, followed by
    `(0,+1), (−1,−1), (−1,0), (−1,+1)`. Port `TextDraw::composite_offsets` (`crates/yu-gfx/src/text.rs:130`)
    follows this order.
  - Whole-cell bounds: blitter `0x405d88` (`0x4060d0` game) rejects a cell when `x + size − 1 > w − 1` (or
    y) — **no partial right/bottom edge write** (`right_edge_rejects_whole_cell`: `unchanged=true` even
    though raster and blit entry were reached). Port `ImageGlyph::paint`
    (`crates/yu-gfx/src/surface/glyph.rs:65`, checks `end_x > w || end_y > h` before painting) and
    `GlyphImage::draw_onto` (`crates/yu-font/src/image.rs:109`) check right/bottom endpoints.

#### 7.10.1 `FONT` slots, glyph metrics, and cache invalidation [S, U, C]

There are **8 font slots** (`0x403788` / game `0x40382c` init loop). `FONT` (`0x43c830` / game `0x43d50c`)
selects slot via `BNO` and installed GDI face via `NO`/`NAME` (`0x403670`/`0x4036fc`) and fills LOGFONT/
style fields. Character mapping is OS CP932 font mapping — **no pre-baked bitmap atlas exists**. Port's
proportional/bitmap font stack and any port-side cache are port-owned contracts with their own metrics.

`font_slot_vectors.json` (`run_font_slots.py`, **9/9 cases identical on game** in `font_slot_vectors_game_diff.json`):

- `FONT[BNO=n COLOR COLOR2]` (corpus set) returns `0` with no GDI call.
- `BNO` with an enumerated face `NO` the font list does not hold reports error `0x45cb10` code `101010`
  (`NO=0` with `BNO, SX, SY, BOLD, ANTIALIASING, COLOR, COLOR2`) or `101240` (`NO=2` alone).
- `TEXT[OUTPUTMODE=n]` returns `0` without error; `CG[ID MIPMAP TEX]` returns `0` without error (stored
  D3D texture settings have no soft-renderer effect).

Each slot owns LOGFONT, HFONT, compatible HDC, and one `size×size` 1-bpp DIB (`0x43d819` / `0x43e4f5`).
Per character `0x43d4c8` (`0x43e1a4`):

1. Ensures GDI objects match face/height/cell/bold.
2. Clears DIB to `0xFF`, selects font/bitmap, sets black text on white DIB, calls `TextOutA(0,0)` with byte
   length `char_width_table[first_byte] + 1` (1 or 2 CP932 bytes).
3. Scans zero bits as ink when face is proportional, stores cell width/height into `0x7e0848[slot]` /
   `0x7e0868[slot]` (`0x7e47fc` / `0x7e481c` game) and returns metrics.

Proportional flag from `LOGFONTA.lfPitchAndFamily & 3` (`0x403621–0x403640`): `FIXED_PITCH` → 0,
`DEFAULT`/`VARIABLE_PITCH` → 1.

- Fixed-pitch: `advance = requested_width / (3 − encoded_char_len)` (`requested_width/2` for 1-byte,
  `requested_width` for 2-byte), `cell_height = requested_height`.
- Proportional: scans DIB ink bounds and uses `min(requested_width, ink_metric_x/4 + 4)` and
  `min(requested_height, ink_metric_y/4 + 4)` (`0x43d63c`–`0x43d6a5`, integer division). `TextOutA` starts
  at `(0,0)`; line pitch comes from text context metric arrays.

Controlled-DIB metric results (`requested_width=16, requested_height=20`):

| Controlled input | `(advance, cell height)` |
| --- | --- |
| Fixed-pitch, 1-byte char | `(8, 20)` |
| Fixed-pitch, 2-byte char | `(16, 20)` |
| Proportional ink pattern | `(6, 8)` |
| Proportional blank space cell | `(4, 4)` |

GDI object cache vs rasterization (real `0x43d819` and `0x43d4c8` executed with stubs):

- `0x43d819` caches GDI objects per slot by glyph-pointer/face params, requested sizes, bold, and face
  index. Identical second call returns `0` with **no WinAPI calls**; changing `BOLD` calls `DeleteObject`/
  `DeleteDC` and recreates first.
- **Every glyph metric call still clears DIB and runs `TextOutA` again** even on object-cache hit: writing
  the same character address twice produces **two rasterizations**, so string edits at the same buffer
  address never read stale bitmaps. (Port's glyph cache is separately keyed by character and every
  rasterizing style field — `font_changes_and_character_edits_never_reuse_a_glyph` in `yu-font` tests.)
- Space, missing glyphs, and half/full-width substitution have no special engine branch — GDI maps them
  and the same metric branch consumes result. Port tests its own space/missing-glyph policy as a port
  contract.
- Colour/gradation/outline/alpha are applied at blit (`0x405554` selects pass count, `0x405d88`/`0x4078f0`
  colour & whole-cell bounds), so `FONT` colour changes affect next glyph write without touching existing
  pixels. `PageClear` and image ops have their separate semantics (§5, §7.7).

---

#### 7.10.2 `CGINFO` pixel queries (`COLOR` and `TRIM`) [S, U]

Handler `0x437600` (SDK) / `0x437114` (game); both call the decoder with `eax = 4` first (`0x43760c` SDK).
Keyword positions: `COLOR` is kw 17 (`flag = 0, kind = 3` `0..1`) and `TRIM` is kw 18 (`flag = 0, kind = 7`
`0..4`) in both schemas, whereas `LET`/`SET`/`SET2` are `20/21/22` on SDK's schema layout and `21/22/23` in
game `ysc.ybn` (§8.5). The `kw_table` byte test for `COLOR` (`0x437af8` reads `0x660cb1` = `0x660ca0+17` on
SDK) and `TRIM` (`0x437b07` reads `0x660cb2` = `0x660ca0+18`) tests **whether the keyword was supplied**
(`kw_table[kw] != 0`), not the keyword's numeric value. Decoder `kind` still constrains values in the real
pipeline: `TRIM` values `-1` and `5` fail decoder `kind = 7` and return `-1` with error `101000` (`0x18a88`),
`0` and `4` pass (`[U]` verified by direct runs of decoder `0x41ff31` with `kind[18] = 7`).

**`CGINFO[COLOR]`** (`0x437efb`–`0x437f76` SDK) `[S, U]`:

- Query coordinates are read from **`SET` and `SET2`** (`kw_table[21]` / `kw_table[22]` on SDK at
  `0x4377a5`–`0x4377d0`; on game `SET`/`SET2` sit at kw `22`/`23`). Supplying `X`/`Y` without `SET`/`SET2`
  does not set these query coordinates.
- Checks `0 <= x < w` and `0 <= y < h` against the layer's own pixel buffer width `+0x70` and height `+0x74`
  (`0x437f0b`–`0x437f31`, signed `jl`/`jge` — no layer X/Y offset subtraction and no parent-canvas scaling).
  Out-of-bounds (negative or `>= w`/`h`) writes i64 **`-1`** to `LET` and returns handler status `0`.
- In bounds reads `img->pixels + 4*(y*w + x)` and packs `byte0 | (byte1 << 8) | (byte2 << 16)` — for BGRA
  pixels that is **`B | (G << 8) | (R << 16)`**, ignoring alpha byte `+3` (`0x437f42`–`0x437f76`).
- Corroborated by `render_residual_vectors.json` `r6_cginfo_color` (2×2 layer at world `(10,20)`: `(0,0)` →
  `3351057`, `(1,0)` → `6706500`, alpha-0 pixel `(0,1)` → `8421504` (the packed `(128,128,128,0)` value,
  `128 + 128*256 + 128*65536`), `(1,1)` → `13417386`; queries `(-1,0)`, `(0,-1)`, `(2,0)`, `(0,2)`, `(10,20)`
  all write `-1`. In `render_residual_vectors_game_diff.json` group `r6_cginfo_color` has 0 differing leaves —
  the only 2 differing leaves in that file are `r6_save_thumbnail.euphoria_112x84.compressed_len` and
  `r6_save_thumbnail.euphoria_112x84.total_slot_bytes` (§9).
- Also verified directly in Unicorn on **both** SDK `0x437600` and game `0x437114`: on a 4×4 layer at world
  `(100,200)` with pixel `(x,y)` bytes `(10x, 20y, 1, 255)`, `COLOR` with `SET=1, SET2=2` (`21, 22` on SDK;
  `22, 23` on game) returns `0x1280a` (`byte0 = 10` | `(40 << 8)` | `(1 << 16)` = `10 + 10240 + 65536 = 75786`,
  confirming `byte0` is the low byte of the packed integer), and `SET=-1, SET2=0` returns `-1`.

**`CGINFO[TRIM]`** (`0x437b16`–`0x437c05` and `0x437e72`–`0x437ec1` SDK) `[S, U]`:

- Scans all `w × h` pixels of `img->pixels` and tests **alpha byte `+3 != 0`** (`movzx edi, byte ptr [...+3]`
  at `0x437ba1`, `test edi, edi; je skip` — `alpha = 1` counts). Computes the non-empty alpha bounding box
  `(xmin, xmax, ymin, ymax)` in layer-local coordinates (all initialised to `-1` if no pixel has `alpha != 0`,
  see `0x437b36`–`0x437b45` and `0x437ee1`–`0x437ef4`).
- Writes **one** value (not four) to `LET` via the numeric variable store `0x44d3c8` (called at `0x437c2d`)
  and returns `0`. Selection by `SET` (`[esp+0x38]` low dword and `[esp+0x34]` high dword checked as zero
  64-bit integer at `0x437e82`–`0x437ebc`):
  - `SET == 1` → **`ymin`**
  - `SET == 2` → **`ymax`**
  - `SET == 3` → **`xmin`**
  - `SET == 4` → **`xmax`**
  - Any other `SET` (`<= 0`, `>= 5`, or high dword nonzero, e.g. omitted `SET` = `0`): writes `0`.
  If no pixel has nonzero alpha, the bounding values are all `-1` and the `SET` selection above is applied
  to those `-1`s — **except** the `SET` selector itself still selects among them: `SET=1..4` yields `-1`
  (verified directly; the all-`-1` locals are moved into `esi`/`edx`/`[esp+0x40]` in `0x437ee1`–`0x437ef9`
  and selected by the same code — confirmed by Unicorn `empty TRIM` probes below).

  Verified in Unicorn on **both** SDK `0x437600` and game `0x437114` (passing `TRIM=1`, with lvalue target
  bound to a declared variable slot):
  - Layer 8×8 with non-empty alpha pixels at `(x=3, y=2)` (alpha `50`) and `(x=5, y=7)` (alpha `200`), so
    `xmin=3, xmax=5, ymin=2, ymax=7`: `SET=1 → 2 (ymin)`, `SET=2 → 7 (ymax)`, `SET=3 → 3 (xmin)`,
    `SET=4 → 5 (xmax)` — identical results on SDK and game (`TRIM=0` as keyword value also triggers the scan
    and gives the same results because `TRIM`'s value is not read).
  - Layer with all-zero alpha (`2×2` or `4×4`): `SET=1/2/3/4` all return `-1` on both builds.
  - In `p0_cginfo_vectors.json` (`trim` group, keys `trim_0`..`trim_5`), those bare `TRIM=n` probe vectors
    record `vals: [0]` because the harness passed no `SET` (`SET` value defaults to `0` → selector falls
    through to `0`) and its `LET` argument was not bound to a declared variable; `p0_cginfo_vectors_game_diff.json`
    reports `trim` (and `basic_queries`, `onmouse`) `identical: true` on game (`[U]`).

For `CGINFO[ONMOUSE*]` hit testing and `CGINFO` window-table addresses, see §8.5.

### 7.11 Other `CGACT` pixel filters and sub-region rules (`MONO`, `MOSAIC`, `TRIM`, `BLUR`, `RASTER`, flips) [S, U, P]

Evidence: `cgact_subregion_survey.json` and `cgact_subregion_survey_game.json`
(`run_cgact_subregion_survey.py [--game] [--check] [--write-evidence]`) run **23** filter keywords × full/sub
`(1,1,2,2)` region × with/without `ID2` = **92** cases per build on source `5×4` (`B` initially `4×4` filled
with BGRA `[9,19,29,39]` when `ID2` is given), each executed **twice** with `malloc` fill `0x00` and `0xAB` to
distinguish deterministic pixel bytes from uninitialised/out-of-bounds memory: each case stores a per-byte
`pixel_mask` (`1` where the two `malloc` fills produce identical bytes, `0` otherwise). Per build there are
**86** accepted (`ret = 0`) cases and **6** rejected cases (`MOSAIC.sub.id2_0`, `MOSAIC.sub.id2_1`, and
`MERGE`/`MERGE2` without `ID2`), all with unchanged layer pixels on rejection
(`all_rejected_layers_untouched: true`). Accepted `cases` maps and `unchanged_layers` are **identical**
between SDK and game; only the `errors` representation differs (SDK stores `"0x18ba3"` strings via a logger
hook while game stores decimal numbers from `c.errors`). Without `--check` and without `--write-evidence`,
`run_cgact_subregion_survey.py` emits text to `.work/results/` via `emit_text` (`--check` compares the
recorded file under `reverse/evidence/`).

Additional evidence: `cgact_full_filter_vectors.json` and `cgact_full_filter_vectors_game.json`
(`run_cgact_full_filter_vectors.py [--game] [--check]`) execute **744** cases per build across 24 keywords
over 4 sizes `(w,h) ∈ {(7,5), (4,6), (8,4), (6,7)}`, `f7e ∈ {0,1}` (source alpha `((x*53 + y*37) & 255)` when
`f7e=1` else `255`), and multiple `SET`/`SET2` values with `ID2` present/absent (initial `B` is `(w+1)×h` filled
with `[9,19,29,39]`, initial `B` `flag7e` = 0): **736 accepted + 8 rejected**, with
`harness_unmapped_fault_cases` empty on both builds. The recording script writes `img + FLAG` using the
build-specific `FLAG` offset (`0x7e` SDK, game `GameCGAct.FLAG`) and sets SDK string-table pointers
`0x7E04E0`/`0x7E04E4` to a mapped scratch buffer so rejection paths never dereference null
(`run_cgact_full_filter_vectors.py` `get_instance` / `run_once`). Without `--check`, it writes to
`reverse/evidence/` (or pass `--check` for read-only verification). Accepted pixels, `pixel_mask`, and
`out_flag7e` for all **736** accepted cases are **byte-for-byte identical** between SDK and game (asserted by
`cgact_full_filter_vectors_accepted_pixels_identical_between_builds`).

Early `p0_tone_kernel_vectors*.json` entries `subregion_x0_1_set128`/`subregion_x0_1` invoked kernels directly
with a hand-built stack frame; `run_cgact_subregion_survey.py` and `run_cgact_full_filter_vectors.py` go
through the full `0x426fd4` command handler, so their recorded shapes, target-layer writes, and `flag7e`
include the complete command-level behaviour.

**Common region, `ID2`, and `flag7e` rules `[U, P]`** (`apply_cgact_filter_rgba` and `cgact_filter_bake.rs`):

- Coordinates `X/Y/X2/Y2` clamp to `[0, W-1]`/`[0, H-1]` (default `0` for `X/Y` and `W-1`/`H-1` for `X2/Y2`),
  inclusive. Whole-layer mode is used when the **unclamped** requested box covers the whole layer; otherwise
  `SAIDO`, `AKARUSA`, `REVERSE`, `MEIDO`, `SEPIA`, `HORIZONTAL`, `VERTICAL`, `RASTER*`, `MOSAIC`, and `BLUR*`
  write a **compact `ow×oh` result** (`ow = x1-x0+1`, `oh = y1-y0+1`) containing the filtered sub-region
  (they do **not** leave region-exterior pixels in place). Explicit full-coverage region `X=0,Y=0,X2=W-1,Y2=H-1`
  produces the same full-layer output as omitting the region.
- With `ID2` given (different layer): source layer `A` and its pixels and `flag7e` remain **unchanged**; result
  pixels go into `B`, and `B`'s dimensions become the output dimensions (compact `ow×oh` for sub-region
  filters, full `W×H` for full-layer filters, `W×H` kept for `MONO`/`RECTPAINT*`).
- `flag7e` (`alpha_aware` on port layers): non-paint filters copy **source `flag7e`** to `B` when `ID2` is
  present (and leave it unchanged in place). `RECTPAINT*` and `RESIZE` follow §7.7 / §7.9.1;
  `MERGE`/`MERGE2` set target `flag7e = 1` (§7.5). Per-pixel alpha byte `p[3]` below is separate from layer
  `flag7e`.

**Exact per-filter pixel formulas `[U, P]`** (BGRA memory byte indices `0=B, 1=G, 2=R, 3=A`; port
`apply_cgact_filter_rgba` takes RGBA slices and computes the equivalent RGB-mapped output with identical
channel weights):

- **`MONO`** (op `0x11`, runs with no allocation for in-place): first **copies the whole source buffer** into
  the destination (hence with `ID2` output is `W×H` including source pixels outside the region), then for
  each pixel inside `[X0..=X1] × [Y0..=Y1]` computes `v = 255` if `R+G+B >= 3*SET` else `0` and writes
  `(v, v, v, src_alpha)` (alpha kept from source pixel; `SET` in `0..=256`). Output `W×H`. Earlier port code
  used luma thresholding; corrected and verified 0 mismatch on all deterministic `MONO` bytes.
- **`MOSAIC`** (kernel `0x42f238`, block size `s = max(SET, 1)`; rejects region with `0x18ba3` so accepted
  calls have `ow=W`, `oh=H`): 1-D blocks along an axis of length `n` are **centre-aligned** via
  `mosaic_axis_blocks(n, s)`: compute `ys = n >> 1`, repeatedly subtract `s` while `ys >= s` (i.e.
  `ys = (n >> 1) % s`); if `ys > 0` emit block `(0, min(ys, n))`, then starting at `cur = ys` emit
  `(cur, min(cur+s, n))` stepping `cur += s` until `cur >= n`. Examples: `n=4, s=4` → `[(0,2), (2,4)]`
  (`ys = 2 % 4 = 2`), `n=5, s=2` → `[(0,2), (2,4), (4,5)]`, `n=7, s=3` → `[(0,3), (3,6), (6,7)]`. Each block
  writes the **RGB block mean** `floor(sum / count)` for all pixels in the block and **keeps each source
  pixel's own alpha**. Verified 0 mismatch on all deterministic `MOSAIC` bytes in both evidence files.
- **`SAIDO`** (`0x42fce8` / `0x42f7b8`), **`AKARUSA`** (`0x42bdd8` / `0x42b8a8`), **`REVERSE`** (`0x42fc00` /
  `0x42f6d0`), **`MEIDO`** (`0x42ef58` / `0x42ea28`), **`SEPIA`**: colour formula for `MEIDO` is per-channel
  `meido_channel(c, target)` with `target = (SET>>16)&0xFF` for R, `(SET>>8)&0xFF` for G, `SET&0xFF` for B, and
  for `SEPIA` is `base = (117*B + 601*G + 306*R) << 10`, `B_out = clamp(trunc_div(base - 0x2c33311, 2^20))`,
  `G_out = clamp(trunc_div(base - 0x46361, 2^20))`, `R_out = clamp(trunc_div(base + 0x11e1400, 2^20))`
  (`0x11e1400 = 18,748,416`, exact constant also in `soft/imagefilters/merge.rs` and `transform.wgsl` mode 7).
  `SAIDO`, `AKARUSA`, and `REVERSE` alpha on **sub-region** comes from source **`(ox, y0+oy)`** (column `ox`
  without adding `x0`); `MEIDO` and `SEPIA` sub-region alpha comes from the colour source pixel
  `(x0+ox, y0+oy)` (alpha = `p[3]` of the colour sample).
- **`HORIZONTAL`** (kw 41, `SET` `0..=1` ignored after validation): full-region source `(W-1-ox, oy)`;
  sub-region source colour **and alpha** at `(W-1-x0-ox, y0+oy)` (horizontal flip within the compact
  `ow×oh` window: for `W=6, reg=(2,1,4,3)` output columns `ox=0..2` read source x `3,2,1`).
- **`VERTICAL`** (kw 40): full-region source `(ox, H-1-oy)`; sub-region source colour **and alpha** at
  `(x0+ox, y1-y0-oy)` (vertical flip within the window: for `y0=1, y1=3` output rows `oy=0..2` read source
  y `2,1,0` at source x `x0+ox`). Port takes `p[3]` from the colour sample `(sx, sy)` for both flips, which
  matches Unicorn on both `(x, y)` coordinate probes and alpha probes.
- **`RASTER` / `RASTER2` / `RASTER3`** (kw `48/49/50`; `SET`/`SET2` are unbounded `int` parameters, no
  `0..=256` check on `RASTER*` `SET`): `cdeg = f32(0.01745329238474369)`,
  `shx = trunc_i64(f32(sin(f32(y0 + oy + SET2) * cdeg)) * f32(amp_sin))`, and
  `shy = trunc_i64(f32(cos(f32(x0 + ox + SET2) * cdeg) * f32(amp_cos)))`, where amplitudes are
  `RASTER` `(amp_sin, amp_cos) = (SET, 0)`, `RASTER2` `(0, SET)`, `RASTER3` `(SET, SET)`.
  Then `rx = ox + shx` (**relative `ox`, no `x0` offset**): `sx = 0` if `rx < 0`, else `x1 - 1` if `rx > x1`
  (`x1` = clamped `X2`; `x1` itself is reachable and overshoot goes to `x1-1`), else `sx = rx`. And
  `ry = (y0 + oy) + shy`, `sy = clamp(ry, y0, y1)`. Output compact `ow×oh`, all 4 bytes including alpha from
  source `(sx, sy)`. Verified 0 mismatch on all deterministic `RASTER*` bytes.
- **`TRIM`** (kw 36, `SET` mask `0..=15`): bits mean `1` = right, `2` = left, `4` = bottom, `8` = top. A border
  row/column is empty when every pixel in it has `alpha == 0` (RGB values do not matter). `2` advances `left`
  from `0` while column `left` is empty across full `0..H`; `1` moves `right` down from `W` while column
  `right-1` is empty over `left..right`; `8` advances `top` while row `top` has all alpha `0` over
  `left..right`; `4` moves `bot` down similarly. Output is compact `(right-left)×(bot-top)` (copies cropped
  pixels with alpha preserved), ignores `X/Y/X2/Y2` for crop bounds, and copies source `flag7e` to `ID2`.
  All-transparent edge cases on the original exhibit bounds-loop quirks (e.g. `mask=2` on an all-transparent
  `4×4` reported `5×4` with uninitialised content, `mask=15` reported `1×1`); port clamps counts non-negative
  and never reads or writes out of allocation bounds.
- **`BLUR` / `BLUR2` / `BLUR3` / `BLUR4`** (kw `43..46`, `SET` `0..=256`): full-region output keeps source `W×H`;
  **sub-region output is compact `ow×oh`** (`2×2` for `(1,1,2,2)` on `5×4`), copying source `flag7e` to target.
  - `BLUR` (Box) is a two-pass box mean (horizontal radius `r = max(SET, 1)` clamped to row bounds, then
    vertical radius `r` clamped to column bounds). When source `flag7e = 0` (`alpha_aware == false`), alpha is
    preserved from the source pixel on full-region runs; when `flag7e = 1`, alpha is averaged along with RGB.
    Verified **0 mismatch** on all `BLUR.full` deterministic bytes in both evidence files.
  - **`BLUR2` / `BLUR3` / `BLUR4` non-determinism and original memory-safety quirks (important):**
    - `BLUR2` with source `flag7e = 0` **writes only RGB 3 bytes and leaves the freshly allocated buffer's alpha
      byte uninitialised** (`B` alpha `pixel_mask` = 0: `BLUR2.full.id2_0` target `B` has `60/80` deterministic
      bytes, and the source `A` `80` bytes account for the total `140/160`).
    - For `BLUR2`/`BLUR3`/`BLUR4`, when `2*SET` approaches or exceeds the row width `W`, the original sliding
      window is **not** a standard clamped symmetric box blur (e.g. `BLUR3` on `7×5` `SET=3,4` matches radius
      1 and 2 but not any simple vertical box radius; window spans cross rows and the divisor count behaves
      non-standardly, and very large `SET` on direct kernel calls can read unmapped memory).
    - On **sub-region** runs (`(1,1,2,2)` on `5×4`), target `B` is resized to compact `2×2`, but the target
      `B` `pixel_mask` has only **0/16** deterministic bytes for `BLUR.sub` and `BLUR2.sub` and **4/16** for
      `BLUR3.sub` and `BLUR4.sub` (the aggregate `80/96` or `84/96` counts in earlier notes summed the
      untouched source layer `A`'s `80/80` deterministic bytes plus target `B`'s `0` or `4` deterministic
      bytes; target `B` itself has 16 channel bytes, of which `0` or `4` are `malloc`-fill-independent). The
      original sub-region blur writes out of the compact allocation or reads heap-dependent bytes, so its
      target pixels are **not a deterministic function of the input image**.
    - Because those sub-region outputs and the non-reset-window `BLUR2/3/4` cases are **not deterministic
      functions of the input pixels**, the Rust port implements memory-safe box-blur kernels for `BLUR*` and
      tests assert their output dimensions (`W×H` full, `ow×oh` sub), source-layer immutability with `ID2`,
      and `flag7e` propagation (`cgact_evidence.rs` asserts all 14 survey non-exact blur cases and all 96
      `BLUR2/3/4` full-filter cases structurally, while asserting exact deterministic bytes for every other
      filter). This is an explicit, evidenced boundary of original determinism, not an omitted formula.

**Rust tests directly consuming these evidence files `[P]`:**

- `crates/yu-gfx/tests/surface/cgact_evidence.rs`:
  - `cgact_subregion_survey_evidence_matches_exact_pixel_kernels_sdk` / `_game`: verifies all 86 accepted
    dimensions, `pixel_mask` coverage structure, source-`A` immutability with `ID2`, target `flag7e` values,
    and **all 5,048 deterministic target bytes** (`pixel_mask == 1`) across the exact modelled filters,
    `MERGE`/`MERGE2` (`apply_merge_at_layers` into original target `B` base pixels), and `resize_rgba`, with
    **0 mismatches**; verifies all 6 rejected cases return `-1` with error `0x18ba3` (`MOSAIC`) or `0x18bb2`
    (`MERGE`/`MERGE2`) and untouched layers.
  - `cgact_subregion_survey_two_builds_are_pixel_identical`: asserts `cases` maps and rejected return/layer
    state are identical between SDK and game JSON and error codes match numerically (`0x18ba3`, `0x18bb2`).
  - `cgact_full_filter_vectors_evidence_matches_exact_kernels_sdk` / `_game`: verifies all 744 cases
    (736 accepted + 8 rejected with `0x18bb2`), source-`A` immutability, exact output dimensions, target
    `flag7e` (both kernel-override and source `flag7e` propagation rules), and **all 75,696 deterministic
    target bytes** across 632 exact-kernel cases and 8 `MERGE` cases, with **0 mismatches**.
  - `cgact_full_filter_vectors_accepted_pixels_identical_between_builds`: asserts all 736 accepted cases have
    identical `layers`, `pixel_mask`, and `out_flag7e` between builds.
- `crates/yu-gfx/tests/state/cgact_filter_bake.rs`: end-to-end `GfxState` `CGACT` command dispatch using
  `SAIDO`/`MEIDO`/`SEPIA`/`AKARUSA`/`MONO`/`MOSAIC`/`HORIZONTAL`/`VERTICAL`/`REVERSE`/`RASTER*`/`RECTPAINT*`
  across full/sub/`ID2` combinations, asserting `GfxState` layer pixels (RGBA internal surfaces compared
  per BGRA channel) and `flag7e` match the survey evidence for the **53** cases that are baked synchronously
  at command time (`2,960` deterministic bytes verified 0 mismatch) and logical size/`flag7e` on the rest,
  plus front-end `SET` range rejections and flag propagation rules.
- `cgact_filter.rs` (`apply_cgact_filter_rgba`) is shared by `FrozenSurface::apply_cgact_filter` (`GfxState`
  baking) and `soft` `imagefilters`; `wgpu` deferred filters run the matching integer formulas in
  `transform.wgsl` (`mono` `R+G+B >= 3*SET` keeping alpha, centre-aligned block-mean `mosaic`, `blur` alpha
  flags, and `raster` `sx` upper-bound `x1` reachability). Full-frame `soft` vs `wgpu` comparison
  `wgpu_cgact_filters_match_soft_on_full_frame` (`crates/yu-render/tests/wgpu/filter_exactness.rs`) checks
  **23 filter cases × 2 `flag7e` states** (full and sub-region, `ID` and `ID2`) for **0 RGBA difference**.
