# Rendering, Blend Modes, and Compositor (Volume 12)

Dirty-rect propagation, D3D9 presenter modes, CPU scene compositor and integer blend kernels, masked transitions
(`T`/`TID`/`TA`), and `CGINFO` hit testing.

← Previous: [11 — Font, Queries & Filters](11-cgact-font-and-filters.md)  
[Index](../RE-EUPHORIA.md) · Next: [13 — SAVE, LOAD & Snapshots](13-save-and-snapshots.md) →

## Contents

- [§8 Rendering: dirty rectangles, compositor, and presentation](#8-rendering-dirty-rectangles-compositor-and-presentation-s-u-p)
- [§8.1 Dirty-rect propagation](#81-dirty-rect-propagation-u)
- [§8.2 D3D9 presenter blend modes (MODE)](#82-d3d9-presenter-blend-modes-mode-s-u)
- [§8.3 CPU scene compositor, frame timing, and sampler states](#83-cpu-scene-compositor-frame-timing-and-sampler-states-s-u-p)
- [§8.3.1 Real pipeline](#831-real-pipeline-s-u)
- [§8.3.2 Composition rules, group canvases, and Z order](#832-composition-rules-group-canvases-and-z-order-u)
- [§8.3.3 Integer CPU blend kernels and build differences](#833-integer-cpu-blend-kernels-and-build-differences-u)
- [§8.3.4 Explicit port contracts vs closed items](#834-explicit-port-contracts-vs-closed-items-s-u-p)
- [§8.4 Mask transitions CG[T/TID/TA] in CPU compositor](#84-mask-transitions-cgttidta-in-cpu-compositor-s-u-p)
- [§8.5 CGINFO hit testing and keyword slots](#85-cginfo-hit-testing-and-keyword-slots-u)

## 8. Rendering: dirty rectangles, compositor, and presentation [S, U, P]

Main scene composition in YU-RIS 0.474 is a **CPU BGRA compositor** followed by a single fullscreen
upload/present per window. D3D `DXDRAW` per-layer path (`0x40d040` / `0x40d390`) is not used by Euphoria.

### 8.1 Dirty-rect propagation [U]

`0x408320` (`0x408670` game) walks **up** parent pointers (`+0x10`) and unions each ancestor's **own
image bounds** into that ancestor's dirty rect (not the child's changed sub-rectangle). `0x426b68`
(`0x426628` game) marks the node and its **ancestors** dirty — not descendants.

`render_dirty_vectors.json` (`run_render_dirty.py`) executes real `0x408320`/`0x426b68` on synthetic
trees (dirty fields `+0x04` counter, `+0x28/+0x30/+0x38/+0x40` i64 rect, `+0x48` valid, `+0x4a` subtree):

| Case | Observed |
| --- | --- |
| Child `(2,3)` 4×4 inside 8×8 parent | Parent rect `(2,3)–(5,6)`, valid=`1`, subtree=`1`, counter=`1` |
| Child `(6,6)` 4×4 overhanging 8×8 parent | Parent rect `(6,6)–(9,9)` — **not clipped** to parent size |
| Child starts at `x=8` (outside) | No update at all (`valid`/`subtree` stay `0`) |
| Child starts at `x=−2` | Negative origin kept: `(−2,1)–(1,4)` |
| Two children | Rectangles unioned at each level |
| Grandparent chain (parent at `(2,3)` 16×16) | Parent gets child rect `(1,1)–(4,4)`; grandparent gets **parent's own bounds** `(2,3)–(17,18)` |
| Parent entirely outside grandparent | Grandparent skipped, parent still updated |
| `0x426b68` on parent | Parent `+0x4a=1` and dirty valid=`1`; child remains clean |

Port consequence: wgpu dirty rectangles reach partial uploads only for text layers (`touch_rect` clamps
them; `draws_incremental_reports_dirty_rect_covering_changes`).

### 8.2 D3D9 presenter blend modes (`MODE`) [S, U]

`render_state_vectors.json` and `render_state_table.tsv` (`run_render_states.py`, run on both builds —
game presenter `0x40d390`) execute real presenter `0x40d040` against a stubbed D3D9 device for `MODE`
0–9 and record `SetRenderState` (`vtable+0xe4`), SetTextureStageState (`+0x10c`), SetPixelShader, and
`DrawPrimitiveUP`. `yu-gfx` consumes `render_state_table.tsv` mechanically
(`blend_factors_match_0474_presenter_states` and `fixed_pipeline_states_match_0474_presenter_vectors`).

Constants: `SRCBLEND=0x13`, `DESTBLEND=0x14`, `BLENDOP=0xab` (`ADD=1`, `SUBTRACT=2`, `REVSUBTRACT=3`,
`MIN=4`, `MAX=5`); factors `ZERO=1`, `ONE=2`, `SRCCOLOR=3`, `INVSRCCOLOR=4`, `SRCALPHA=5`, `INVSRCALPHA=6`,
`INVDESTCOLOR=10`. Recorded fixed-function triples (`SRCBLEND, DESTBLEND, BLENDOP`):
modes `0, 1, 2, 3, 5, 6, 7, 9` → `(5,6,1), (5,2,1), (1,4,3), (1,3,1), (10,2,1), (2,2,5), (2,2,4), (10,4,1)`.

| `MODE` | Manual name | SRCBLEND | DESTBLEND | BLENDOP | D3D9 presenter colour result | Port `soft` / `exact_compute` and quad (`exact_compute=false`) handling (§8.3) |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | Normal (`通常`) | SRCALPHA (5) | INVSRCALPHA (6) | ADD (1) | Standard alpha blend | Exact integer Normal row kernel (`blend_unmasked_engine_row` / `blend_masked_engine_row`); quad uses standard alpha blend (`SRC_MODE` 0/1) |
| 1 | Add (`加算`) | SRCALPHA (5) | ONE (2) | ADD (1) | `dst + src·src_alpha` | Exact integer Add row kernel (`min(d+s,255)` scalar / MMX rule); quad uses `SrcAlpha`/`One` with `w` alpha (`SRC_MODE` 0/1) |
| 2 | Subtract (`減算`) | ZERO (1) | INVSRCCOLOR (4) | REVSUBTRACT (3) | `dst*(1 − src)` | Row kernel `max(src−dst,0)`; quad approximates with `max(src−(1−w),0)` blended via `(OneMinusDst, OneMinusSrcAlpha, Add)` (`SRC_MODE` 3/4), exact for white highlight bars |
| 3 | Multiply (`乗算`) | ZERO (1) | SRCCOLOR (3) | ADD (1) | `dst*src` | Exact CPU Multiply row kernel; quad outputs `src*w + (1−w)` with `(Dst, Zero, Add)` (`SRC_MODE` 5/12) |
| 5 | Screen (`スクリーン`) | INVDESTCOLOR (10) | ONE (2) | ADD (1) | Screen blend | Exact CPU Screen kernel (SDK `d+s−(d*s>>8)` / game `0x4028c4` `d+s−(d*(s+1)>>8)`); quad outputs `src*w` with `(OneMinusDst, One, Add)` (`SRC_MODE` 6/7) |
| 6 | Lighten (`比較(明)`) | ONE (2) | ONE (2) | MAX (5) | `max(dst, src)` | Exact CPU Lighten row kernel; quad outputs `src*w` with `Max` (`SRC_MODE` 8/9) |
| 7 | Darken (`比較(暗)`) | ONE (2) | ONE (2) | MIN (4) | `min(dst, src)` | Exact CPU Darken row kernel; quad outputs `1−(1−src)*w` with `Min` (`SRC_MODE` 10/11) |
| 9 | Exclusion (`除外`) | INVDESTCOLOR (10) | INVSRCCOLOR (4) | ADD (1) | `src*(1−dst) + dst*(1−src)` | Exact CPU Exclusion row kernel (`d+s−2*floor(d*s/255)` target); quad outputs `src*w` with `(OneMinusDst, OneMinusSrc, Add)` (`SRC_MODE` 6/7), algebraically exact |
| 4, 8, 10–18 | D3D9 shader-only modes (in CPU compositor: integer modes) | — (set none of these states) | — | — | Pixel shader path on `DXDRAW` (CreatePixelShader `0x414614` / `0x414970`) | Have exact 64K integer LUT tables in CPU compositor (`cpu_blend_mode_tables.bin`); 0 literal corpus sites; fully modelled on `soft` and `wgpu` |
| Other (incl. 100, 98) | Fallback | SRCALPHA (5) | ONE (2) | ADD (1) | Add blend; vertex alpha forced `0xFF000000` for shader modes and 100/98 per mode switch | — |

`render_state_table.tsv` holds the exact `(SRCBLEND, DESTBLEND, BLENDOP)` triples above. These triples
describe only the optional D3D9 `DXDRAW` presenter (`0x40d040`); normal scene composition runs on the CPU
compositor (`0x421911` / `0x421ecd`), whose row kernels implement all 19 `MODE` codes `0..18` (§8.3.3).
Port `soft` and `wgpu` scene layer compositing both execute those exact integer row kernels rather than
the D3D9 fixed-function triples (`yu-render` `blend_state`/`src_mode` in `pipelines.rs` serve the fragment
quad path when `RenderTuning::exact_compute = false`).

When shader mode selected, `0x40d040` picks vertex/pixel shader variants by `mode` range switch (`2–3`,
`4–7`, `8–15`, `16–31`, `32–63`, `64–127`, `128–255`). Each draw is
`DrawPrimitiveUP(TRIANGLESTRIP, 2, data, stride=0x54)` (two triangles, 4 vertices, stride 84).
Function issues `SetPixelShader(0)` and does not call `SetSamplerState`/`SetFVF`/`SetVertexDeclaration`
(done by device setup).

**Texture stage states** (SetTextureStageState vtable `+0x10c`; stage enums `1 COLOROP, 2 COLORARG1, 3 COLORARG2, 4
ALPHAOP, 5 ALPHAARG1, 6 ALPHAARG2`; `TEXTUREFACTOR` state `60`):

- MODE 0: stage 0 `SELECTARG1(TEXTURE)`, alpha `MODULATE(TEXTURE, TFACTOR)`, stages 1/2 `DISABLE`,
  factor `a << 24` (layer alpha only).
- MODE 1: stage 0 alpha `MODULATE(TEXTURE, DIFFUSE)`, no factor write.
- MODE 2: stage 0 `MODULATE(TEXTURE, DIFFUSE)` for colour and alpha, no factor.
- MODE 3 / 5: stage 0 `MODULATE(TEXTURE, DIFFUSE)` (alpha MODE 3 `SELECTARG1(TEXTURE)` / MODE 5
  `MODULATE(TEXTURE, DIFFUSE)`), stage 1 `MODULATEALPHA_ADDCOLOR(CURRENT, TEXTURE)` with alpha
  `SELECTARG1(CURRENT)`; MODE 3 writes factor `0xFFFFFFFF`, MODE 5 none.
- MODE 6: stage 0 as MODE 5, stage 1 `DISABLE`, no factor. MODE 7: as MODE 3 but stage 1 arg 2 `TFACTOR`
  and factor `0xFFFFFFFF`. MODE 9: stage 0 as MODE 5, stage 1 `DISABLE`, no factor.

**Corpus usage `[C]`:** 36 `CG` sites specify `MODE` (7 distinct static sets): literal `MODE=0`
(`es_button.yst` L3105, `es_oprain.yst` L42–43, `es_sprite.yst` L529/5847/5850–5851, `es_cgmode_bgv.yst`
L425) and `MODE=5` Screen (`es_opsnow.yst` L281–282, with animated `A`); remaining 26 read `MODE` from
script variables in `es_button.yst`/`es_sprite.yst`. No literal site uses shader-only modes.

### 8.3 CPU scene compositor, frame timing, and sampler states [S, U, P]

#### 8.3.1 Real pipeline [S, U]

Binary imports only `Direct3DCreate9` and has only two `DrawPrimitiveUP` call sites (`0x40d735` SDK /
`0x40da8b` game under `CG[DXDRAW]`, and `0x411afd` / `0x411e55` final fullscreen quad). Corpus uses
`DXDRAW` 0 times.

Main frame tick `0x403f2c` (game `0x403fdc`) executes in order:

1. `0x41208c` (`0x4123e4`) pre-tick bookkeeping.
2. `do { 0x404208 [0x4042b8] } while ([0x7e06c0] != 0)` — scheduler loop (text step `0x404598` /
   `0x404648`, `WAIT`); rerun flag `[0x7e06c0]` (`0x7e4674` game) loops scheduler before flush.
3. `0x426c74` (`0x426734`) global E/A flush across root tree.
4. 4-window loop `0x408618` (`0x408968`) → `0x421911` (`0x421ecd`) recursive CPU scene compositor.
5. `0x412644` (`0x41299c`) frame pacing and next-frame skip flag `[0x5b3600]` (`0x5b4600`). When set
   (`FPS[SKIP=1]`), VM and E/A flush still ran but compose, present, and dirty-clear are skipped for
   that frame and flag consumed (`render_frame_timing_vectors.json` `frame_skip_0x5b3600` — live alpha
   updated, dirty preserved, flag cleared; also `render_frame_timing_vectors_game.json`).
6. `0x412748` (`0x412aa0`) fullscreen menu bar check.
7. 4-window loop `0x40f424` (`0x40f780`) → `0x40f538` (`0x40f894`) → `0x41127c` (`0x4115d4`): uploads
   single composed CPU buffer of `window+0x124` via `UpdateSurface` and draws one fullscreen quad
   (`game/yscfg.dat` dword[8] = 1 selects D3D9 present mode 2, GDI `StretchDIBits` fallback).
8. `0x412858` (`0x412bb0`) present FPS counter → `0x412864` (`0x412bbc`) recursive dirty-state clear.

Group `CG[ID='G/' SX=…]` synchronously runs `0x426c74` flush and `0x421911` compose inside `CG`
(`render_frame_timing_vectors.json`); group `CGACT` runs flush at entry and composes `in_dl=1` (§7.1.1, §8.3.2).

#### 8.3.2 Composition rules, group canvases, and Z order [U]

Vectors `render_compositor_vectors.json` and game counterpart files (`run_render_compositor.py`; structural leaves
identical across builds, 7 differing pixel leaves confined to the two kernels changed in 2014 per
`render_compositor_vectors_game_diff.json`), `group_canvas_history_vectors.json`
(`run_group_canvas_history.py`, identical on both builds):

- **Siblings and Z:** stored in ascending signed 64-bit Z by `0x457c44` (`0x459df4` game), strict `<`
  (equal Z appends at tail). `CG[Z=…]` calls `0x429ecc` (`0x429954` game) to **unlink and reinsert at tail
  of target Z bucket even when Z is unchanged** (port `reinsert_z_tail`, test
  `cg_z_update_reinserts_at_tail_of_target_z_bucket`).
- **Occluder cull:** `0x421911` scans tail-to-head for a topmost full-cover opaque Normal occluder
  (`MODE=0`, `A=256`, `flag7e=0`); if found, skips dirty-rect zeroing and lower siblings.
- **Skipped layers:** skips `E=0`, `A<=0` (`A` clamped `0..=256` in jobs, job not dispatched when `A==0`), `0×0`
  (including unsized/zero-dim groups and their children), and layers with a non-empty mask string (`img+0x4c`)
  whose `T` (`+0x7a`/`+0x82`) equals `0` (`T < 0` is not skipped by the `T==0` test; `T >= 256` ignores the mask
  and uses unmasked job `0x65`/`0x67`).
- **Groups:** recurse in **post-order** with `in_DL = 1`, forcing `child_group->img+0x7e = 0` — child
  group composites into parent as **opaque** surface ignoring per-pixel alpha (modulated by group `A`
  and optional `T/TID/TA` mask). Empty visible groups clear their canvas and cover parent in black
  (port `empty_visible_group_covers_its_parent_with_black`); hidden `E=0` groups skip parent draw but
  still refresh dirty child buffers when dirtied via `0x426b68`, reusing retained canvas when shown.
- **Group canvas history:** when group dirty rect is valid, `0x421911` clamps it to canvas and zeroes it
  before redrawing visible children (becomes black zeros, never stale pixels); child change propagates
  old+new bounds union to group. Clean group is not recomposed (sibling-only dirt reuses its canvas).
- **Child coordinates and clipping:** child `(x, y)` are parent-local integer coordinates clipped by
  `0x4227c0` with sub-rect dirty preservation. `TSX`/`TSY` unread by `CG`; `FX..FPY` belong only to
  unused `DXDRAW`.

Synchronous Unicorn compositor harness `reverse/scripts/uc_compositor.py` (and game twin
`uc_compositor_game.py`) loads real PE via `common.new_uc()` (`0x027F` x87 word), runs startup init
(`0x403254` CPU levels, `0x453650` blend init, `0x458cd5` startup), sets `DAT_005966f4 = 1`, and hooks
`SetEvent`/`WaitForSingleObject` IAT slots with a synchronous trampoline calling real workers
(`0x41cf04`/`0x41cdc4`/`0x41cccc`/`0x41cb9c`, plus image workers `0x0b`/`0x15`/`0x29` where needed) inline.
No D3D/GDI calls occur in `0x421911`.

Out-of-scope D3D details: texture tiling (`0x40b438`), `D3DFORMAT`/mip chains/`LockRect`, `DXDRAW`
(`0x40d040`), `FX..FPY`, `TSX/TSY`, `RID`. D3D9-only shader blend modes `4`, `8`, `10–18` do have integer CPU
kernels in `0x421911` (§8.3.3), even though normal scene composition never uses `DXDRAW`.

#### 8.3.3 Integer CPU blend kernels and build differences [U]

Evidence: `cpu_blend_grid.tsv` / `cpu_blend_rows.tsv` / `cpu_blend_capture.tsv` and game twins
(`run_cpu_blend_grid.py`, reference model `blend_reference.py` with 0 mismatches on 24,316 pixels; game
`cpu_blend_grid_game_diff.json` and `cpu_blend_mm3_game.json`), plus `p1_math3d_and_blends_vectors.json`.

Per row call `kernel(dst_row, src_row, A, w*4)` with slot `A>>8` and `A=0` scheduling no job. Evidence rows are BGRA
memory bytes (4 bytes per pixel: B, G, R, A). The production port uses `crates/yu-gfx/src/surface/engine_row.rs` (`UnmaskedRowStream`/`MaskedRowStream`,
operating on BGRA rows with `KernelBuild::Game` and `KernelBuild::Sdk` where selected) on `soft` `draw_image`
and CPU-side row comparisons, and integer vector kernels (`exact_qword_kernels.wgsl` + `exact_compose_tail.wgsl`) on
`wgpu` `ExactComposer`. `engine_row_lib.wgsl` and `engine_row_dispatch.wgsl` are test-only WGSL row-kernel
fragments used with `engine_row_wgsl_test.wgsl` by `tests/wgpu/engine_row_wgsl.rs`. Legacy
`kernels/row_kernel.rs` and `kernels/blend.rs` (`RowKernel`) remain only for reference/tests — no non-test
`crates/` code calls `RowKernel`.

**Scalar lookup kernels** (`0x65` table functions such as `0x415014` for mode 3, and `0x67` scalar
functions such as `0x415120`/`0x41506c`, verified by disassembly and 54,720 row vectors):

- Formula per byte `b`: `out[b] = (d[b] + ((T[d_b][s_b] − d[b]) * eff >> 8)) & 0xFF` (`imul`, `sar 8`).
- Targets `T` in table index `(s << 8) | d` (base `0x666060` for mode 3 SDK): Multiply `floor(s*d/255)`
  (`s` is the source byte shifted by 8 in `shl reg, 8`), Screen `d+s−T`, Exclusion `d+s−2T`,
  Lighten/Darken `max`/`min`, Difference `|d−s|`, Divide `min(255, s*255/d)` with `d=0 → 255`. Add target
  `min(d+s, 255)`; Subtract target `max(s−d, 0)` (`0x414cc4` SDK / `0x415020` game).
- **Job `0x65` (`flag7e != 1`, unmasked opaque job) scalar kernels** loop `i` from `0` to `byte_count − 1`
  (`w*4` bytes, **including byte `+3` of each pixel**) with `eff = A` (or `eff = 256` when `A >= 256` in the
  full-effect table wrapper `k_op_scalar_table_row`), stepping **1 byte per iteration** (`inc eax` at
  `0x415056`).
- **Job `0x67` (`flag7e == 1`, per-pixel alpha job) scalar kernels** (`k_px_scalar_table_row`, e.g.
  `0x415120` for `A < 256` and `0x41506c` for `A >= 256`) read `src[3]` alpha `sa` and compute
  `eff = ((sa * A + A) >> 8)` (for `A < 256`, algebraically `((sa+1)*A)>>8`) or `sa + 1` (for `A >= 256`),
  and write **only the 3 colour bytes** (`+0, +1, +2`), leaving byte `+3` (`dst` alpha) untouched.
- **`job67` with `mode == 0`** uses the Normal MMX kernels described below (8-byte aligned qword body
  writes alpha via `mm3` chain; scalar head/tail write 3 colour bytes only).

**MMX kernels (what the game runs) and SDK vs game differences:**

- **Normal opaque (`flag7e=0`):** `A < 128` → `d + ((s−d)*A >> 8)`; `A = 128` → `pavgb` `(d+s+1)>>1`;
  `A > 128` → `s + ((d−s)*(256−A) >> 8)` (same both builds).
- **Normal per-pixel `A < 256`** (`0x401d8c` SDK): with `e = (A·sa) >> 8`:
  - SDK: `hi(s*e) + hi(d*(e ^ 0xFF))` (weights sum to 255).
  - **Game:** `hi(s*(e+1)) + hi(d*((e ^ 0xFF)+1))` (weights sum to 256).
- **Normal per-pixel `A >= 256`:**
  - **SDK `0x4020d4`:** folds `(sa<<8) | src_R` into every channel (`out_c = hi(s_c*f) + hi(d_c*(f^0xFF00))`,
    where `hi` is high word of product — a fully opaque pixel is not an exact copy).
  - **Game `0x4020f8`:** clean per-channel `sat((s_c*(sa+1))>>8 + (d_c*(256−sa))>>8)` computed via
    `pmulhuw` on destination words in `mm3` without clearing `mm3` first: after pixel `k`, `mm3` holds
    `[pB,pG,pR,pA]`, and pixel `k+1`'s `punpcklbw` interleaves its low 4 bytes `[lo(pB),hi(pB),lo(pG),hi(pG)]`
    with `[dB,dG,dR,dA]`, putting `(dB<<8)|lo(pB_prev)` in the B word and `(dR<<8)|lo(pG_prev)` in the R
    word (B/R ±1 carry from second pixel of pair on; G/A carry zero high bytes; `mm3` threads across a
    job's row calls and starts from prior kernel state — recorded job-entry state in
    `cpu_blend_mm3_game.json` is `0` for every cell). Exact port `engine_row.rs` reproduces this `mm3`
    chain across row calls in `MmxRowState` on BGRA rows (verified bit-exact on `row_kernel_vectors_game.json`
    and `cpu_blend_rows_game.tsv`); legacy `RowKernel` also models a per-channel approximation of it.
- **Full-effect Screen:** SDK `d+s−(d*s>>8)` → **game `0x4028c4`** `d+s−(d*(s+1)>>8)` (`paddusw` before
  `pmulhuw`/`psubusw`), both with previous-pair product leakage in B/R (`mm0/mm2` never cleared).
- **Other MMX:** opaque Add `min(255, d + (s*A >> 8))`; full-effect Multiply `d*(s+1) >> 8`;
  Lighten/Darken `pmaxub`/`pminub` over all four bytes (dst alpha gets `max(d_a,s_a)`/`min`); Subtract
  `max(src−dst, 0)` zeroing dst alpha.
- **Row shape:** Normal kernels run scalar head pixels until dst pointer 8-byte aligned and a scalar
  tail when `w` odd; Multiply full runs one pixel per iteration.

**Exact integer row-kernel evidence and 19-mode coverage `[U]`:**

- **Job tables:** compositor dispatches unmasked `flag7e == 0` via job `0x65` (table `0x787560` SDK /
  `0x789300` game), unmasked `flag7e == 1` via job `0x67` (`0x787600` / `0x7893a0`), masked `flag7e != 1`
  via job `0x66` (table `0x7876a0` / `0x789440`, indexed by `mode*8 + (A>>8)*4`), and masked `flag7e == 1`
  via job `0x68` (`0x787740` / `0x7894e0`).
- **64K lookup tables** (`cpu_blend_mode_tables.bin` and `.json`, `run_cpu_blend_mode_tables.py`): 16 tables ×
  65,536 bytes = 1,048,576 bytes covering `mode` `3..18` in ascending order, indexed by `(src << 8) | dst`
  (the `(src, dst)` probe wrappers are verified separately). SDK table addresses start at `0x666060`
  (`mode 3`) and game at `0x667e00` (full per-mode address map in `sdk_table_addresses` and
  `game_table_addresses`); `sdk_game_tables_identical: true` and SHA-256
  `75234a14…` recorded in the JSON.
- **Full machine-code row vectors:** `row_kernel_vectors.json` (SDK) and `row_kernel_vectors_game.json`
  (`run_row_kernel_vectors.py`) each record `6,840` unmasked + `6,840` masked = `13,680` cases × 2 rows,
  i.e. `27,360` rows per build and **54,720 rows** across both builds, executed on the live PEs.
  Port `crates/yu-gfx/src/surface/engine_row.rs` (`blend_unmasked_engine_row`,
  `blend_masked_engine_row`, `UnmaskedRowStream`, `MaskedRowStream`) matches all **54,720** rows with
  **0 byte mismatches** on `KernelBuild::{Sdk, Game}` (`row_kernel_evidence.rs`), and the same row kernels
  in WGSL (`engine_row_wgsl_test.wgsl` + `engine_row_lib.wgsl` + `engine_row_dispatch.wgsl` as assembled in
  `crates/yu-render/tests/wgpu/engine_row_wgsl.rs`) match all 54,720 rows on a real GPU compute
  `crates/yu-render/tests/wgpu/engine_row_wgsl.rs`) match all 54,720 rows on a real GPU compute
  device (`wgsl_engine_row_matches_recorded_vectors_on_gpu`). `engine_row_matches_game_build_evidence`
  additionally checks `cpu_blend_grid_game.tsv` (23,040 pixels), `cpu_blend_rows_game.tsv` (1,200 pixels),
  and `cpu_blend_capture_game.tsv` (76 pixels) with 0 mismatches.
- **`flag7e` / job `0x65`/`0x67` alpha behaviour:** `0x65` scalar/lookup kernels step 1 byte at a time and
  write 4-byte RGBA/BGRA chunks including alpha; `job67` (`0x67`) writes pixel alpha **only** for `mode 0`
  inside the 8-byte-aligned MMX qword body (via `mm3`/`src` chain); scalar head/tail of `job67` (including
  `width_bytes == 4` tails) and **all `job67` runs with `mode != 0` write only the 3 colour bytes and keep
  `dst` alpha**. In particular `0x4020f8` (game `Normal` per-pixel `A >= 256`) blends `src` alpha into the
  4th byte of each qword in the MMX body (not preserving `dst` alpha), whereas its scalar tail
  `0x402239`–`0x40229c` writes 3 bytes only. Cross-row register carry is confined to two cases:
  `unmasked mode 0 job67 layer_a >= 256` on `KernelBuild::Game` (`state.mm3`), and masked `!job68 mode 0`
  `slot == 1 && ta != 256` (`state.mm1` only advances inside `k_402f40_row` when `ta != 256`; at `ta == 256` dispatch
  still routes to `k_402f40_row` which immediately delegates to `k_4030e4_row` without touching `state.mm1`;
  `slot = (((layer_a as u16 as u32) << 16) as i32) >> 24`).
- **Legacy `RowKernel` vs exact `engine_row.rs`:** `kernels/row_kernel.rs`, `kernels/blend.rs`, and
  `blend_reference.py` remain as early evidence/probe tools (the `blend_reference.py` grid model covers
  24,316 sampled pixels); the exact runtime compositor path for both `soft` (`draw_image`) and `wgpu`
  uses `engine_row.rs` and the `MODE` integer row kernels for all `0..18`, including `mode 4`, `8`, and
  `10–18`. `engine_row.rs` also guards `layer_a <= 0` at entry (no job dispatched when `A == 0`).

`render_compositor_vectors_game_diff.json` records 7 pixel leaves differing between SDK and game runs
(attributable to these changed kernels; game `r2_cpu_blend_modes` matches `KernelBuild::Game`).

**Sampler and present (`render_sampler_vectors.json`):** `0x4599f8` (`0x45ba18` game) programs
`MAGFILTER=LINEAR`, `MINFILTER=LINEAR`, `MIPFILTER=POINT`, `ADDRESSU/V=CLAMP` on stages 0–2 from defaults
`0x5966e4=1, 0x5966e8=1, 0x7e01e0=0` and `FVF=0x444` for present mode 2. Present scaling `0x41127c` modes
`0–3` (`0x7e046c` = 0 centered 1:1, 1 fit-width, 2 fit-height, 3 stretch; plus D3D half-texel bias) are
Windows desktop policies. Switch port uses `fit_viewport` (`crates/yu-host/src/viewport.rs`, 4:3
centered letterbox/pillarbox to 1280×720 / 1920×1080 with linear filtering, no `-0.5` bias) and
`gfx_state.set_filter(yu_gfx::TextureFilter::engine_settings(Linear, Linear, Point))`
(`crates/yu-engine/src/engine/boot/run.rs:184–188`).

**Residuals (`render_residual_vectors.json`):** `CGINFO[COLOR]` local-coordinate bounds and
`B | G<<8 | R<<16` packing and `SAVE` thumbnail serializer (`0x445b34` + real zlib `0x482b04`) verified
byte-identical round-trip for 2×2 and 112×84 (§7.9, §9). `p1_word_font_math_win_vectors.json` and game counterpart files
(`run_p1_word_font_math_win.py`) record the game-only `MATH3D` 1.28 scale difference (§15.6).

**Replay oracle and 16-scenario frame matrix** (the maintained status and boundary are in
[`RE-EUPHORIA.md`](21-reproduction-setup-and-evidence.md)): real CPU compositor root
`0x421904` (SDK) / `0x421ec0` (game) on root window with opaque-black prefill compares against soft
`last_surface` RGB digests (`EUPHORIA_FRAME_DIGEST`). Across 16 scenarios game build strict RGB matches
100% of non-GDI frames (`boot-title` 780/780, `title-config` 540/540, `full-run` 540/540, other 13
917/917 each); SDK matches `boot-title`/`title-config`/`full-run` and has the documented 127-frame
kernel-build delta (frames 621–747, max delta 1) in the other 13. Post-`CGACT TEXT` frames are
`pixel_not_comparable["gdi-text"]`. Both `soft` and `wgpu` layer compositing now run the exact CPU row
kernel semantics (§8.3.3, §8.3.4), so GPU layer output matches `soft` and the recorded game vectors with
0 tolerance.

#### 8.3.4 Explicit port contracts vs closed items [S, U, P]

| Item | Engine 0.474 (both builds unless noted) | Port status / contract |
| --- | --- | --- |
| Scene layer blend `MODE` 0–18 (`soft` and `wgpu`) | Integer row kernels of `job 0x65`/`0x66`/`0x67`/`0x68` above (`KernelBuild::Game` in port) | **Closed**: `soft` (`draw_image` → `UnmaskedRowStream` / `MaskedRowStream` in `engine_row.rs`) and `wgpu` (`ExactComposer` dispatching independent and stateful kernels in `exact_qword_kernels.wgsl` / `exact_compose_tail.wgsl`) both execute the game-build exact integer formulas with **0** pixel tolerance |
| `wgpu` exact compositor implementation | Compositor CPU row kernels + linear/point sampling | `ExactGpuParams::dispatch` in `crates/yu-render/src/core/exact.rs` selects `exact_compose_main` or `exact_mask_main` for independent pixels. Stateful draws use `exact_tiles`, `exact_rows`, `exact_seeds` (cross-row `mm1` and `mm3` only) and `exact_resolve`. Screen tracks even/odd pixels separately and resets each row. The 96-byte uniform has a 256-byte stride; binding 9 stores 16 bytes per 32-pixel tile and per row. Source and output use separate textures. Four `Rgba8Uint` LUTs hold modes 3–18. `RenderTuning::exact_compute = false` selects the approximate quad path. Switch gameplay uses `WgpuRenderer` executing these shared kernels (verified on Switch hardware); the CPU `SoftRenderer` reference implementation lives only in test-only `yu-test-support` for differential tests. |
| GPU `MODE=2` Subtract | CPU `max(src−dst,0)` (unlike D3D9 presenter `dst*(1−src)`) | `soft` and `exact_compute=true` compute `max(src−dst,0)` exactly; quad (`exact_compute=false`) computes `max(src−(1−w),0)` with `(OneMinusDst, OneMinusSrcAlpha, Add)` (identical for white bars, never produces black bars) |
| GPU `MODE=1` Add (`flag7e=1`) | Integer `0x65`/`0x67` Add kernels (not D3D9 `SrcAlpha/One/Add`) | Both `soft` and `wgpu` run the exact integer Add kernels |
| `MEIDO`, `MID`, mask transitions | §7.10/§7.8/§8.4 integer formulas and LUT | Masked transitions on `soft` and `wgpu` use `mask_transition_lut` + exact masked row kernels (`MaskedRowStream` on CPU / `mask_transfer` and `masked` in `exact_compose_tail.wgsl`/`exact_qword_kernels.wgsl` on `wgpu`), and `MEIDO` uses `meido_channel` / `apply_meido` (`crates/yu-gfx/src/surface/glyph.rs`, `crates/yu-gfx/src/surface/cgact_filter.rs`; wgpu `transform.wgsl` mode 3 for filter passes, `§7.8`) |
| Screen mapping | Windows `0x41127c` modes 0–3 | Switch contract `fit_viewport` (4:3 centered, linear); final screen alpha forced to `255` on both `soft` and `wgpu` (matching presenter opaque output) |
| Transparent flag plumbing | `Layer::alpha_aware` (`flag7e`) and asset alpha channel | `pixel_alpha` in layer drawing matches `soft` (`layer.alpha_aware` or asset alpha channel); verified by `gpu_screen_blend_pixels` (`crates/yu-engine/tests/capture/screen_scale.rs`), `gpu_normal_mmx_matches_game_capture_within_fixed_pipeline_rounding` (0 tolerance despite the legacy test name), and `wgpu_exact_compositor_matches_soft_composited_frames` (19 `BlendMode::ALL` modes × 6 `layer_a` values `1,64,128,200,255,256` × 2 `pixel_alpha` states = **228** composited-frame cases vs `SoftRenderer`) plus `wgpu_exact_compositor_matches_soft_on_carry_and_subpixel_stress` (48 carry/subpixel stress scenarios including 12-layer carry stacks and masked transitions, in `crates/yu-render/tests/wgpu/exact_composite_test.rs`) |

### 8.4 Mask transitions `CG[T/TID/TA]` in CPU compositor [S, U, P]

Compositor rebuilds a 256-entry `i32` LUT at **`0x767060` (SDK) / `0x768e00` (game)** (`[S]` verified:
SDK compositor `0x421911` writes at `0x421f77`/`0x421f94`/`0x42214c`/`0x422381`, game compositor `0x421ecd`
references `0x768dfc`/`0x768e00`). This is the **same global 256-entry buffer address also used by
`TRANSITION2`** (§7.6.2), shared across sequential non-overlapping operations. Inputs are live `T`
(`word +0x7a` SDK / `+0x82` game), `TA` (`word +0x7c` / `+0x84`), and layer alpha `A` (`word +0x78` / `+0x80`).
**17,920 LUT entries** (`total_lut_entries_verified: 17920` = 70 parameter combinations × 256 entries) match
the model in `p0_transition_mask_vectors.json`, and `p0_transition_mask_vectors_game_diff.json` reports
**`identical_cases: 3`** (all 3 groups `lut_and_polarity`, `kernel_edges`, `mid_channel_and_ctor_defaults`
identical on game).

**LUT weight formula (`eff`)** — verified in Python against all 7 `T/TA/A` `lut_samples_0_64_128_255` vectors
at indices `[0, 64, 128, 255]` with **0 mismatches** (the values stored in the LUT are already scaled by
layer `A`):

```text
# Exact port function: mask_transition_lut(t, ta, layer_a) in crates/yu-gfx/src/surface/engine_row.rs
# Inputs are live T (word +0x7a/+0x82), TA (word +0x7c/+0x84), and layer A (word +0x78/+0x80).
# Compositor normally dispatches masked jobs only when 0 < T < 256; the LUT function itself
# evaluates the machine-code arithmetic for any integer t/ta/layer_a without pre-saturating t.
if TA == 256:                                                         # exact == 256, not >= 256
    raw(m) = 0 if m < 256 - t else 256
    eff(m) = (raw(m) * layer_a) >> 8                                  # arithmetic >> 8 (`sar`)
else:                                                                 # TA != 256
    base = (TA >> 1) * t - (TA << 7) + t                              # arithmetic TA >> 1, wrapping i32 mul/sub/add
    v(m) = min(((m * TA) >> 1) + base, 255)                           # min clamps above only; negatives stay negative
    eff(m) = ((v(m) + 1) * layer_a) >> 8                              # wrapping i32 mul, then arithmetic >> 8
```

This exact formula matches all 7 `lut_samples_0_64_128_255` vectors in `p0_transition_mask_vectors.json`
(e.g. `t64_ta64_a256` gives `[-6079, -4031, -1983, 256]`, `t128_ta128_a256` gives `[-8063, -3967, 129, 256]`,
and `t128_ta256_a256` gives `[0, 0, 256, 256]`) and is verified on all 17,920 recorded LUT entries by the
evidence generator and on `kernel_edges` by `masked_row_kernel_matches_p0_transition_mask_vectors_and_lut_samples`.

**Layer skip and job selection in compositor `[S]`** (`0x421b13`–`0x4225cf`, `job` IDs stored to job slot
`[0x791464 + stride]`):

- Pre-checks before pixel blend (`0x421b2d`–`0x421b5d`): live `E` byte (`+0x81`) == 0 or live `A` word (`+0x78`)
  == 0 skips the layer. Then `img+0x4c` string first byte is checked (`movsx edi, byte [ecx]` where `ecx = [ebx+0x4c]`
  at `0x421b4b`–`0x421b4e`):
  - If byte at `[img+0x4c]` is `0`: `T` is **not** tested and flow continues at `0x421b62` (note
    `uc_compositor.py`'s `add_node` sets `img+0x4c` to `mask_str`, which is empty `""` when `mask_name=""`
    and non-empty `"M"` when a mask layer name is set).
  - If byte at `[img+0x4c]` is non-zero: `word [img+0x7a]` (`T`) is tested and `T == 0` skips the layer
    (`0x421b52`–`0x421b5d`). Game twin `[S]`: `0x4220e9`–`0x422122` (`E` `+0x89`, `A` `+0x80`, name byte
    `[+0x4c]`, `T` `+0x82`; the skip is `mov ebp,[ebp+0xc]; jmp 0x422233` at `0x42211f`). The skip needs
    only the name string, never the mask image `[U]`: on the game build (`uc_compositor_game.Compositor`,
    2×2 canvas, layer `FD` with `E=1`, `A=256`, `TA=4` and opaque black pixels over `BG`), `TID="MISSING"`
    with no such layer in the tree and `T=0` yields no job for `FD` and the canvas keeps the `BG` pixel;
    the same holds with the mask layer present (`E=1` or `E=0`). `TID=""` with `T=0` draws `FD` (job
    `0x65`, `mask` `None`). With the mask layer absent, `T=256` and `T=128` both draw `FD` through job
    `0x65` (unmasked blend, `mask` `None`), so a missing mask image degrades to the unmasked job and
    only `T == 0` hides the layer. (`add_node`'s `ta`/`t_param` keywords land in `+0x7a`/`+0x7c`, i.e.
    `T`/`TA`.)
- After dirty-rect and bounds checks (`0x421b62`–`0x421c11` area), on the non-`flag7e` path (`byte [img+0x7e] != 1`
  at `0x421da7`, where `+0x7e` is `flag7e` in engine while harness writes `flag7e` there too):
  - If `T >= 256` (`movsx ecx, word [ebx+0x7a]; cmp ecx, 0x100; jl 0x421f04` at `0x421db9`–`0x421dc3`):
    sets job **`0x65`** at `0x421dd8` (unmasked blend) — so `T >= 256` ignores the mask (`op_ta256_t64_a128`
    / `op_ta256_t64` in `r2_mask_transition_tid_ta`).
  - If `T < 256` (`0x421f04`): compares layer dimensions `img->w/h` (`+0x70/+0x74`) against mask dimensions
    (`0x421f04`–`0x421f2a`), then reads `TA` (`word [ebx+0x7c]` at `0x421f30`) and layer `A`:
    - `TA != 256`: builds LUT with `TA != 256` branch formula and scales by `A` (`0x421f47`–`0x421faf`), job
      **`0x66`** (`0x421fc0`) when `flag7e == 0` (job **`0x68`** stored into `[0x791464]` at `0x4221ec` on the `flag7e
      == 1` branch starting `0x4221c5`–`0x4221dd` condition).
    - `TA == 256` (`cmp eax, 0x100; je 0x4220f6` at `0x421f3c`–`0x421f41`): hard-threshold LUT branch at
      `0x4220f6` (`T` threshold `m < 256 - T` → `0`, else `256`, scaled by `A`).

**Worker dispatch and exact pixel kernels `[S, U]`** (verified by executing these machine-code functions
directly in Unicorn and matching all 6 `kernel_edges` rows pixel-for-pixel on SDK and game):

- **Job `0x66` worker `0x41cdc4`:** selects function pointer from table `0x7876a0` indexed by
  `mode*8 + (A >> 8)*4` (`0x41ce3d`–`0x41ce51`), calls it with **6 stack args `(dst_row, src_row, mask_row, T, TA,
  byte_count)`** (`0x41cec6`–`0x41cedb`):
  - For `MODE = 0` and `A < 256` (`A >> 8 == 0`): table entry = **`0x414854`** (game twin **`0x414bb0`** at
    table `0x789440[0]`). Machine code (`0x414854`–`0x4148f5`):
    reads `w = LUT[mask_blue]` where `mask_blue` is **mask byte `+0` (`[eax + mask_row]` at byte offset
    multiple of 4, `0x41487c`–`0x414880`)**; skips pixel when `w <= 1` signed (`cmp ebp, 1; jle skip`);
    otherwise for **3 colour bytes only** (`c = 0, 1, 2`):
    `out[c] = dst[c] + (((src[c] − dst[c]) * w) >> 8)` (arithmetic `sar 8`, low byte stored), **alpha byte
    `+3` untouched**! Reproduced `t128_ta65_a128_op` `[[20,40,60,255],[20,40,60,255],[45,60,75,255],[120,120,120,255]]`
    exactly via Unicorn with `eff` LUT.
  - For `MODE = 0` and `A >= 256` (`A >> 8 == 1`, i.e. `A = 256`): table entry = **`0x414830`** (game twin
    **`0x414b8c`**, verified as `0x789440[1]` / `0x7876a4` slot). Wrapper `0x414830` forwards the 6 stack
    args `(dst_row, src_row, mask_row, T, TA, byte_count)` unchanged to **`call [0x5b349c]`** (game pointer
    global `[0x5b449c]`). Pointer global initialization writes `0x4030d8` at level 1 (`0x4032ec`) and
    `0x402f40` at levels 2 and 3 (`0x4033e5` / `0x4034de`); both bodies verified `[S, U]`:
    - **`0x402f40` (SDK) / `0x402fe4` (game) non-LUT MMX path (`TA != 256`):**
      - Setup (`0x402f5e`–`0x402f75`): `ecx = TA >> 1` (signed `sar 1`), `mm6` = `ecx` low 16 bits repeated
        per 16-bit lane (`shl 16; add` pattern), `eax` = `T + T*(TA>>1) − (TA << 7)` (32-bit arithmetic),
        `mm5` = `u16(eax)` repeated per 16-bit lane, `mm4` = `1` per 16-bit lane (`0x00010001`).
      - Per 8-byte mask block (`0x402fcb`–`0x40303d`): `w_raw[c] = (m[c] * (TA>>1) + (T + T*(TA>>1) − 128*TA)) & 0xFFFF`
        for each mask byte `m[c]` (`c` indexes the 4 bytes of each pixel, **all 4 bytes including alpha**);
        `packuswb` saturates signed 16-bit `w_raw` to `0..255` (`w_sat`); unpacked `w_sat` is incremented
        by `1` (`paddw mm2, mm4`) giving **`w2 = w_sat + 1`** (`1..256`).
      - First 4 pixels of each MMX block pair use `punpcklbw mm1, mm3` (`0x402fec`) where `mm1` is **not
        zeroed at row entry**: on entry its low 4 bytes form bits `0..7` of `s_eff` while `src` byte goes
        to bits `8..15` (`s_eff = (mm1_byte | (src_byte << 8)) & 0xFFFF`), and the next 4 bytes of the block
        pair use `movd mm3, src` (zero-extended `mm3`) with clean `s_eff = src_byte << 8`. Within a row,
        each qword iteration updates `mm1` to the value just produced so subsequent qwords chain on the
        preceding qword's output; across rows, job `0x66` caller `0x41cdc4` (game `0x41d290`) does not load
        a constant into `mm1` before `call eax` (`0x41cedb`), so the chain carries across rows. Port
        `MaskedRowStream` holds this `mm1` in `MmxRowState` across rows, and `row_kernel_vectors*.json`
        records 2 consecutive rows per case with fresh MMX reset before row 0.
      - Output per byte lane: `out = sat_u8(dst + ((s_eff * w2) >> 16) − ((dst << 8) * w2 >> 16))`
        (`pmulhuw`, `paddw`/`psubw`, `packuswb` — written to all **4 bytes including alpha**). When
        `mm1` low bytes are zero (`s_eff = src << 8`), this simplifies to
        `out = sat_u8(dst + ((src*w2) >> 8) − ((dst*w2) >> 8))`.
        `python3 reverse/scripts/run_mm3_initial_replay.py` reproduces this read-only on both builds (`0x402f40`
        SDK / `0x402fe4` game with physical `mm1` preset via `UC_X86_REG_ST1`): `mm1` reaches the first
        `punpcklbw mm1, mm3` (`0x402fec` SDK / `0x403090` game) unchanged, and fixed probe inputs (`dst`
        bytes `16..47`, `src` `100..131`, `mask` `10..41`, `T = 128`, `byte_count = 32`) give exact
        identical 32-byte outputs on SDK and game — for `TA = 0`, `mm1 = 0` yields hex
        `3a3b3c3d3e3f404142444446464748494a4c4c4e4e4f5051525454565658585a` while `mm1 = 0xFFFFFFFFFFFFFFFF`
        yields `3a3c3c3e3e3f404142444446464748494a4c4c4e4e4f5051525454565658585a` (differing at byte offsets
        `1` and `3` via `punpcklbw` low-byte lane interleave), and for this probe `TA ∈ {65, 128, 255}`
        yields identical bytes across tested `mm1` values (`[U]` replay script, never writes
        `reverse/evidence/`).
    - **`TA == 256` branch (`0x4030b0` → scalar helper `0x4030d8` entry `0x4030e4` SDK; game twin helper
      `0x403188` — game instruction start verified):** builds LUT via `w = [0x767060 + 4*mask_byte]`
      (nonzero LUT path) and for `w > 1` computes for **3 colour bytes only** (`c = 0, 1, 2`):
      `out[c] = dst[c] − (((dst[c] − src[c]) * w) >> 8)` (identical algebra to `dst + ((src − dst)*w)>>8`),
      **leaving byte `+3` (alpha) untouched** (`0x40311c`–`0x403166` never writes `+3` in the `TA == 256`
      branch), leaving alpha untouched on this `TA == 256` scalar path. By contrast, when `TA != 256` the
      MMX path `0x402f40` (SDK) / `0x402fe4` (game) writes all **4 bytes including alpha**: in
      `t128_ta65_a256_op_alpha` (`TA = 65 != 256`, `dst alpha = 200`, `src alpha = 128`), the output alpha is
      `128` on pixels where the blend is active, while skipped pixels keep `dst` alpha or write blended
      values per lane (`src` bytes map through `s_eff` across the 4 lanes of the packed block).
  - **Job `0x68` worker (`0x41cb9c`)** (`MODE = 0` → table `[0x787740]` = **`0x4148f8`**, game reads LUT at
    `0x768e00`): per-pixel path (`flag7e = 1`), disassembly `0x4148f8`–`0x4149a1`: reads `w = LUT[mask_blue]`
    (`0x414924`–`0x414928`, mask Blue byte), skips when `w <= 1` (`cmp ecx, 1; jle` at `0x414932`/`0x414935`),
    otherwise for `c = 0, 1, 2` computes
    `out[c] = dst[c] + (((src[c] − dst[c]) * (src[3] * w)) >> 16)` (`src[3]` is `src` alpha byte at `+3`,
    loaded at `0x414937` from `[esi + eax − 1]` with `eax` pre-incremented by 4; `imul` by `w`, `sar 0x10`,
    `add` to `dst[c]`), and **leaves alpha byte `+3` untouched** (`0x414937`–`0x414983` never writes
    `[...+3]`). Executing `0x4148f8` with `eff` LUT reproduced both `flag7e = 1` rows of `kernel_edges`
    (`t128_ta65_a256_al` and `t128_ta65_a128_al`) **bit-for-bit**, and on game the twin kernel leaves alpha
    untouched identically (`p0_transition_mask_vectors_game_diff.json` `kernel_edges` identical).

**Recorded `kernel_edges` reference rows (`p0_transition_mask_vectors.json`)** — masks per pixel are
BGRA `[0,0,255,255], [64,0,191,255], [128,0,127,255], [255,0,0,255]` (`mask Blue` byte 0 values `0, 64, 128, 255`; `mask
byte 2` values `255, 191, 127, 0` for per-channel `A=256` kernel), `dst = (20,40,60,dst_a)`,
`src = (220,200,180,src_a)`, `T=128` (except last `192`), `TA=65`:

| Vector key | Params (`A`, `flag7e`, `src_a`, `dst_a`) | Job | Recorded output BGRA pixels (also identical on game) |
| --- | --- | --- | --- |
| `t128_ta65_a256_op` | `A=256, flag7e=0, src_a=255, dst_a=255` | `0x66` | `[20,40,180,255]`, `[20,40,180,255]`, `[20,40,60,255]`, `[220,40,60,255]` |
| `t128_ta65_a128_op` | `A=128, flag7e=0, src_a=255, dst_a=255` | `0x66` | `[20,40,60,255]`, `[20,40,60,255]`, `[45,60,75,255]`, `[120,120,120,255]` |
| `t128_ta65_a256_op_alpha` | `A=256, flag7e=0, src_a=128, dst_a=200` | `0x66` | `[20,40,180,128]`, `[20,40,180,128]`, `[20,40,60,128]`, `[220,40,60,128]` (alpha overwritten to `128`) |
| `t128_ta65_a256_al` | `A=256, flag7e=1, src_a=255, dst_a=255` | `0x68` | `[20,40,60,255]`, `[20,40,60,255]`, `[70,80,90,255]`, `[219,199,179,255]` (alpha kept `255`) |
| `t128_ta65_a128_al` | `A=128, flag7e=1, src_a=128, dst_a=255` | `0x68` | `[20,40,60,255]`, `[20,40,60,255]`, `[32,50,67,255]`, `[70,80,90,255]` (alpha kept `255`) |
| `t192_ta65_a256_op` | `A=256, flag7e=0, src_a=255, dst_a=255` | `0x66` | `[20,40,180,255]`, `[70,40,180,255]`, `[220,40,180,255]`, `[220,40,60,255]` |

Constructor defaults (`mid_channel_and_ctor_defaults` in `p0_transition_mask_vectors.json`, identical on
game): image constructor sets `live_e = 1, live_a = 256, t(+0x7a) = 256, ta(+0x7c) = 0` — so default `TA` is
`0` (uniform fade transition softness `0`, not `256` hard threshold; at `TA = 0` and `T = 128`, LUT `raw`
formula gives `min(0 + 0 − 0 + 128, 255) + 1 = 129`, matching `t128_ta0_a256` sample `[129, 129, 129, 129]`).
Also `mid_sets_flag7e: 1` (`CG[MID]` sets `flag7e = 1` and copies mask bytes).

Port `[P]`: `soft` `draw_image` uses `MaskedRowStream` (`crates/yu-render/src/soft/render/draw/image.rs`
→ `blend_masked_engine_row` with `MaskedRowParams::new(t, ta, layer_a, pixel_alpha, mode_code)`), which
implements both job `0x66` and job `0x68` for all 19 `MODE` codes and preserves the `mm1` chain across
rows. On `wgpu`, the masked slot-1 normal path without pixel alpha uses `exact_mask_main` at `ta == 256`.
For other `ta` values, `mask_transfer` computes per-channel state functions for the first pixel of each pair.
`exact_tiles` composes them over 32-pixel tiles, `exact_rows` computes exclusive tile prefixes, `exact_seeds`
propagates the final state across rows, and `exact_resolve` writes both pixels of each pair and scalar tails.
The test `masked_carry_survives_segments_rows_and_odd_tails` includes a persistent carry across 513 pixels.
Verified by
`masked_row_kernel_matches_p0_transition_mask_vectors_and_lut_samples`,
`mask_transition_tid_ta_matches_0474_compositor_vectors`,
`composite_masked_transition_matches_compositor_evidence`, `gpu_masked_transition_pixels`, and
`wgpu_exact_compositor_matches_soft_on_carry_and_subpixel_stress` (masked cases with varied `T`, `TA`,
`flag7e`, and alpha across 48 scenarios plus 12-layer stacks vs `SoftRenderer`).

Port `[P]` frame builder: `GfxState::transition_skips_layer` (`crates/yu-gfx/src/state/frame/emit.rs`) applies the
`0x421b52` pre-check before the mask is resolved — a layer or group whose `TID` names a non-empty id with live
`T == 0` is omitted from the frame even when that `TID` layer does not exist. The game reaches exactly that state
after every load (#6): `es.Load` calls `ES.SCENARIO.END` (s18 pc295), whose `es.SP.DELALL2.SET` (s26 pc2382)
deletes every sprite slot — unlike `es.SP.DELALL.SET` (s26 pc2375), which keeps `LNO_FD` — so the fade layer's
`SPLTRn`/`SPLTRBUFn` are gone; `es.L.LOAD` then redraws `SPLn` and `es.SP.DRAW` issues
`CGACT[ID=SPLTRBUFn ID2=SPLTRn SIZE=1 SX SY]` (pc5353) followed by `CG[SPLn TID=SPLTRn T TA]` (pc5358), and in
the port `SPLTRn` stays absent after that `CGACT` (whether the official handler creates a missing `ID2` when
`ID` is also missing is not recorded in `cgact_implicit_vectors_game.json`, which only covers a present `ID`).
The fade layer therefore has to be hidden by its `T` alone. `0 < T < 256` with a missing mask keeps the
unmasked `Op::Layer` fallback, matching job `0x65` above. Regression: `transition_skip` in
`crates/yu-gfx/tests/state/`.

### 8.5 `CGINFO` hit testing and keyword slots [U]

`CGINFO` (`0x437600` SDK / `0x437114` game) with `ONMOUSE`/`ONMOUSE2`/`ONMOUSE3`
(`p0_cginfo_vectors.json` and game counterpart files — game run `p0_cginfo_vectors_game.json` leaf-identical apart
from keyword index slots below):

- Query point is window cursor (`window+0x2ac`/`+0x2b0`) or explicit `SET`/`SET2` override. First checked
  against **window client size** (`0..w_win−1`, `0..h_win−1`), then converted to layer-local coordinates
  by subtracting the layer's own `X`/`Y` **and every ancestor group's `X`/`Y`** (parent walk stops at
  root whose name pointer is NULL).
- Out-of-window or negative or `>= w_img`/`>= h_img` local coordinates return **`-1`**.
- Packing: `ONMOUSE` → `B | G<<8 | R<<16`; `ONMOUSE2` → alpha byte; `ONMOUSE3` → `A<<24 | R<<16 | G<<8 | B`.
  **`E=0` and `A=0` do not gate the result** (`cginfo_onmouse_of_a_hidden_transparent_layer_answers_its_own_pixel`).
- `TRIM` writes four LET targets (alpha bounding box); `COLOR` uses local `SET/SET2` coordinates with
  same `B | G<<8 | R<<16` packing and `-1` bounds rule (§7.9).
- **Keyword numbering difference:** game inserted `LINT2` at keyword 20 of `CGINFO`, so handler reads
  `LET`, `SET`, `SET2` at keyword indices **`21/22/23` on game** vs **`20/21/22` on SDK**
  (`arg_types` base `0x660ca0` SDK / `0x662a40` game, `0x7e46a0` game window table — verified by
  `check_game_addresses.py` `keywords` 3/3 via `derived_displacement`). Port resolves keywords by name
  (unaffected). Harnesses must use game slots on game; `run_p4_replay_oracle.py` `oracle_args` maps
  trace 2014 slots `21/22/23` to SDK `20/21/22` for SDK replays.

---

← Previous: [11 — Font, Queries & Filters](11-cgact-font-and-filters.md)  
[Index](../RE-EUPHORIA.md) · Next: [13 — SAVE, LOAD & Snapshots](13-save-and-snapshots.md) →
