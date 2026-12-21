# CGACT Dispatch, MERGE, and TRANSITION Kernels (Volume 08)

`CGACT` fixed-priority dispatch, image-op dispatcher, `MERGE`/`MERGE2`, and `TRANSITION`/`TRANSITION2` kernels.

← Previous: [07 — CG Layer Operations](07-cg-layer-operations.md)  
[Index](../RE-EUPHORIA.md) · Next: [09 — Paint & Tone Kernels](09-cgact-paint-and-tone-kernels.md) →

## Contents

- [§7.3 CGACT — fixed priority and one pixel operation](#73-cgact--fixed-priority-and-one-pixel-operation-s-u-c-p)
- [§7.4 Image-op dispatcher 0x429f19 (SDK) / 0x4299a1 (game)](#74-image-op-dispatcher-0x429f19-sdk--0x4299a1-game-s-u)
- [§7.5 MERGE and MERGE2 kernels](#75-merge-and-merge2-kernels-s-u)
- [§7.6 TRANSITION and TRANSITION2](#76-transition-and-transition2-s-u-p)
- [§7.6.1 TRANSITION (0x436228 SDK / 0x435d1c game)](#761-transition-0x436228-sdk--0x435d1c-game-s-u-p)
- [§7.6.2 TRANSITION2 (0x4363f4 SDK / 0x435eec game)](#762-transition2-0x4363f4-sdk--0x435eec-game-s-u-p)

## CGACT dispatch and blending kernels (part of §7)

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
`MERGE` leave target unchanged (`ua == 0 && !merge2` skip in `merge.rs:133` `[P]` and kernel).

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

---

← Previous: [07 — CG Layer Operations](07-cg-layer-operations.md)  
[Index](../RE-EUPHORIA.md) · Next: [09 — Paint & Tone Kernels](09-cgact-paint-and-tone-kernels.md) →
