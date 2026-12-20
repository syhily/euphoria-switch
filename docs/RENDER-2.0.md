# Switch 2.0.0 · Final Design and Technical Acceptance

[GOAL-2.0.md](GOAL-2.0.md) tracks the execution queue and open status. This document defines the
target design, hard gates, and reproduction entry points. The semantic basis is
[RE-EUPHORIA.md](RE-EUPHORIA.md) (rendering pipeline in
[`§8`](reverse/12-rendering-and-compositor.md#8-rendering-dirty-rectangles-compositor-and-presentation-s-u-p),
graphics state tables in [`§7`](reverse/07-cg-layer-operations.md#7-graphics-commands-s-u-c-p)). File and
test paths below are relative to the
repository root.

## 1. Semantic authority and 2.0.0 scope

1. The in-game 0.474 build (`game/euphoriaHD.exe`) is authoritative where it differs from the 2012 SDK
   build (`yu-ris.exe`); the SDK build cross-checks structure and formulas. Both builds' addresses,
   offsets, and behavioral differences are recorded side by side in `RE-EUPHORIA.md`. Reverse-engineered
   `[S]` (static), `[U]` (Unicorn), and `[C]` (corpus) evidence take precedence over 474 game rules, old
   comments, and implementation guesses.
2. No Windows runtime, micro-script, screenshot, or GDI differential verification. Correctness sources
   are static control flow and integer formulas, Unicorn vectors, independent mathematical references,
   real game replay, and manually approved keyframes. Reference executors must not generate expected
   values by calling production pixel kernels.
3. Six established layer rules: SIZE2 creates no new alias (it writes into its own target buffer);
   COPY2 copies at command time into independent pixels; MERGE reads old source/target rows before
   writing in place; TEXT and image ops share one surface with no separate base image; SAVE captures at
   the command position; physical buffer allocation may be optimized for this port as long as
   observable results match.
4. RESIZE fill, BNO/FONT, both SIZE2 rounding paths, SIZE4, SAIDO, and ROTATION=1 are closed by static
   and Unicorn evidence ([`§7.5`](reverse/08-cgact-dispatch-and-blending.md#75-merge-and-merge2-kernels-s-u)–
   [`§7.10`](reverse/11-cgact-font-and-filters.md#710-cgacttext-and-font-s-u-c) — relative to `docs/`). Compiled
   setter `es.CM.SD.SET` is called with `PINT = 32` or `PINT = 128` (43 each), while all 7 compiled
   `CGACT[SAIDO=1]` sites are guarded by `SD != 128`, so compiled play applies SAIDO strength `32`, and
   `RZ=0` is default (`§7.8`/`§7.9.5`). `SD` (slot 1084, initial 128) and `RZ` are saved and restored by
   `LOAD` without range clamping, so other SAIDO strengths in `0..=256` (outside values are rejected by
   the handler's unsigned `SET <= 256` check) and nonzero ROTATION remain reachable-by-state and must be
   implemented. Proving absolute unreachability would require a complete official execution trace.
5. The original has no pre-baked bitmap font atlas. This port's proportional/bitmap font layout and
   rasterization are a port-owned contract, verified by layout properties and manually approved
   keyframes rather than Windows GDI pixel equality.
6. Preserve existing general capabilities. TRANSITION2, RID, and unused shader-only blend modes are
   not scheduled for new 2.0.0 adaptation; reopen the corresponding item immediately if real replay
   hits them.

## 2. Command, layer, and pixel protocol

### CG / layer state

- Missing image layers without `FILE`/`RID` are not created by `CG` (whether or not `A` is set; only
  `FILE=''` creates the 1×1 `(128,128,128,0)` pixel with `alpha_aware=false`). Creation requires `Z` and
  an existing parent group. Groups (`ID` ending `/`) require `Z`, `SX`, `SY` to be created; zero-dimension
  groups own no canvas and compose no children ([`§7.1`](reverse/07-cg-layer-operations.md#71-cg-create--update-s-u)).
- On an existing layer, `FILE` switches synchronously to a new logical content generation and resets
  dimensions, text association, and related state. Immutable decode caches may be shared; previous
  writable versions are never reused. `RID` (the only original image-object alias) is unused by Euphoria
  and remains unsupported in 2.0.0.
- E and A are split into live and pending state. Ordinary `CG` property writes modify only pending state;
  normal `CGACT`, `FILE`, `RESIZE`, and `SIZE` do not commit. Frame boundaries, group-ID `CGACT` (before
  ID2/ID3 lookup and the operation), and group `SX`/`SY` flush the whole root tree. Relative `A` uses live
  `A` and clamps to `0..=256`. `CGINFO[E/A]` and frame composition read live state. `COPY` copies source
  live E/A and pending A but preserves the target's pending E value and flag ([`§7.1.1`](reverse/07-cg-layer-operations.md#711-ea-pending-to-live-state-machine-s-u)).
- Layers with `E=0` are excluded from final draw passes (hidden-group dirty child refresh still applies).
  Hiding never skips `CGACT` writes. Zero-sized layers keep identity and attributes with no texture or
  Pass. Alpha=0 layers may skip an invisible final draw, but never a surface write readable later.
- `CGEND` releases path ownership; frozen copies, groups, text, save readbacks, and in-flight GPU work hold
  references until GPU completion and last-reader release. Same-name rebuilds and `FILE` rebinds create a
  new generation.

### CGACT / text / SAVE / LOAD

- `CGACT` selects at most one operation by fixed priority
  ([`§7.3`](reverse/08-cgact-dispatch-and-blending.md#73-cgact--fixed-priority-and-one-pixel-operation-s-u-c-p)). The
  engine's selection chain is `SIZE..SIZE5`, `ROTATION`, `SAIDO`, `MEIDO`, `SEPIA`, `AKARUSA`, `MONO`,
  `VERTICAL`, `HORIZONTAL`, `MOSAIC`, `BLUR..BLUR4`, `DIFFUSION`, `RASTER..RASTER3`, `WHIRLPOOL`,
  `REVERSE`, `RECTPAINT/2/3`, `TEXT` (with standalone `BNO` selecting the font slot after the pixel-op
  chain and returning `0`), then `MERGE`, `MERGE2`, `TRANSITION`, `TRANSITION2`, `XOR`, `AND`, `TRIM`,
  `RESIZE`, `COPY`, `COPY2`, `SWAP`, `SWAP2`, `TEXCOPY`. The port's `CGACT_PRIORITY`
  (`crates/yu-gfx/src/state/cg.rs:156`, 42 entries) has the identical relative order on those 41 shared
  pixel-op names plus the `ysc.ybn` keyword `ROTATION2` placed between `ROTATION` and `SAIDO` (note that
  §7.3 `[S]` proves the 0.474 `CGACT` handler itself never reads `kw 26 ROTATION2`, while the port maps it
  to `rotation2` and runs a rotation filter when no higher-priority op such as `ROTATION` is present — a
  divergence only on scripts that pass `ROTATION2` to `CGACT`, and Euphoria corpus `CGACT` sites pass
  `ROTATION2` 0 times per [`§11`](reverse/14-corpus-and-sdk-manual.md#11-euphoria-corpus-statistics-s-u-c-p)).
  `BNO` is not in `CGACT_PRIORITY` and only
  selects a font slot.
  Port `apply_cgact` clamps non-`raw_region` `X/Y/X2/Y2` with `.round().clamp(0.0, max)` to `w−1`/`h−1`;
  the 12 `raw_region` names are `RESIZE`, `MERGE`, `MERGE2`, `TRANSITION`, `TRANSITION2`, `XOR`, `AND`,
  and `SIZE..SIZE5`. Empty/reversed regions follow per-operation rules: reversed `RECTPAINT2/3` writes
  nothing but still applies its flag rule, while reversed `MERGE2` does neither.
- Ordinary regions include `X2`/`Y2` endpoints; `RESIZE` treats `X/X2/Y/Y2` as left/right/top/bottom border
  deltas. `COPY` copies pixels plus attributes (live E/A, pending A, position, blend, mask, filenames; not
  pending E or Z); `COPY2` copies pixels and transparency flag only. Both output compact `w/h` frozen at
  command time, unaffected by later source rewrites or `CGEND`.
- `MERGE`/`MERGE2` use the exact integer formulas of
  [`§7.5`](reverse/08-cgact-dispatch-and-blending.md#75-merge-and-merge2-kernels-s-u) (including dedicated `S=256`
  MERGE2 kernel, truncating `idiv` on `0x402340`, and low-byte wrap). Saturating substitutes are forbidden.
- `TRANSITION` uses `f = min(SET, 255) + 1` with pair vs scalar-tail split
  ([`§7.6.1`](reverse/08-cgact-dispatch-and-blending.md#761-transition-0x436228-sdk--0x435d1c-game-s-u-p)): MMX
  pairs use `A+((B−A)·f>>8)` (`f<128`), `(A+B+1)>>1` (`f=128`), `B+((A−B)·(256−f)>>8)` (`f>128`); odd last
  pixel of a row always uses `A+((B−A)·f>>8)` (`SET=127` → `127` on tail, `128` on pair). Alpha is blended
  like colour. `TRANSITION2` is specified in
  [`§7.6.2`](reverse/08-cgact-dispatch-and-blending.md#762-transition2-0x4363f4-sdk--0x435eec-game-s-u-p)
  (not scheduled for new 2.0.0 work).
- `RESIZE` fills `(128,128,128,0)` and sets transparency flag if any delta is positive (`§7.9.1`). Default
  `ScaleProfile::default()` in `yu-gfx` is `#[default] Modern`
  (`crates/yu-gfx/src/surface/scale.rs`), where SIZE4 `r=2` uses the pavgb-style pairwise
  average and SIZE2 uses the Modern profile; other ratios sum into wrapping `i16` lanes and divide by
  `ratio*ratio` storing the low byte (`crates/yu-gfx/src/surface/scale.rs` `size4`). `SIZE4` value selects
  the typed `ImageAction`: `4` or omitted `SIZE4` maps to `ImageAction::SizeBox` (`SurfaceEdit::Size4(...,
  false)`), `1` maps to `ImageAction::SizeSupersample` (`SurfaceEdit::Size4(..., true)`); both the legacy
  `SIZE4SS` action string and `BLUR5`/`BLUR6`/`TEXSSCOPY` extras were removed by `50018179`. Before
  applying either, `cgact_image` skips and publishes a new texture seq (`next_texture_seq`) without
  writing target pixels when `SizeBox` has `source.width / size.width == 0` or `SizeSupersample` has
  `size.width > source.width || size.height > source.height`
  (`crates/yu-gfx/src/state/cgact/image.rs`). Any other `SIZE4` value pushes an `IMAGEOP_UNSUPPORTED`
  diagnostic (`supported values are 1 and 4`) and returns without touching the target. `SAIDO`
  (`SAIDO=1` switch, strength `SET`) checks unsigned `SET` `0..=256` in `reject_cgact_frontend_args`
  (`0x18a88` outside), and the kernel itself is implemented over that domain. `ROTATION` freezes an
  immutable snapshot at command time (`SurfaceEdit::Rotation`, quadrant scanline spans per `§7.9.5`).
  `REMALLOC` is a `CG` parameter, not a `CGACT` pixel-op keyword: in the engine it sets `img+0x99` and
  SIZE allocation on a shrinking `ID2` reuses the buffer while still running the SIZE kernel and
  updating `w/h`. In the port today `CG[REMALLOC]` is only stored in `layer.extra`
  (`crates/yu-gfx/src/state/params.rs`) and is not read by SIZE allocation; `update_surface` publishes
  `FrozenSurface` values and physical texture allocation/reuse is handled separately.
- Decode exits normalize alpha-0 pixels to `(128,128,128,0)`. `FILE=''` with `SX`/`SY` keeps that gray at
  `(0,0)` and fills remaining pixels with `(0,0,0,255)`, published as an immutable snapshot. `RECTPAINT2`
  changes only alpha (`SET` low byte), preserving transparent RGB for later reads.
- `TEXT` selects without clearing and draws sequentially onto the shared layer surface. Euphoria's `BNO=1`
  uses `ANTIALIASING=0`, `BOLD=0`, `DRAWMODE=0`: 1-bpp path writes whole cell — DIB bit 0 (ink) gets ink
  colour and bit 1 gets background colour, both alpha 255; `DRAWMODE=1` writes ink only (§7.10). Out-of-bounds
  cells are rejected whole. Page break (`PageClear`) zeroes whole surface to `(0,0,0,0)` and resets derived
  text state; page full stops advancing without auto-clearing.
- `CGINFO[COLOR]` uses layer-local `SET`/`SET2` packed as `B | G<<8 | R<<16` (`-1` outside bounds, no X/Y
  subtraction). `ONMOUSE*` uses window cursor (or `SET`/`SET2` override) converted by subtracting layer and
  ancestor-group X/Y and reads even `E=0`/`A=0` layers' own pixels (§8.5). Missing layer → `0` for all
  fields; missing `FILE` asset → 1×1 default gray `0x808080` and `SX/SY` = 1.
- `SAVE` captures the layer's complete frozen version at command execution (Euphoria's 112×84 thumbnail is
  pre-shrunk by script). Engine `LOAD` (`§9.1`) restores one declared variable (no LET side-effect dispatch)
  or recreates one layer's `w/h`/pixels at live `E=1, A=256` pending clear — it does not restore tasks,
  control flow, text progress, sound, RNG, or input latches. The port's same-version snapshot saves that
  extra state per `§9.2` and resumes at the next command.

### Compositing and blending

- Groups and screens freeze ordered children, transforms, clipping, blending, and content versions.
  Static subtrees may be cached; complex children are evaluated independently and merged at their
  original Z position. One unsupported child must not force the whole group back to historical replay.
- Scene layer composition on **both** `soft` (CPU) and `wgpu` (single compute pass, deko3d on Switch)
  executes the game-build exact integer row kernels of [`§8.3`](reverse/12-rendering-and-compositor.md#83-cpu-scene-compositor-frame-timing-and-sampler-states-s-u-p)
  (`crates/yu-gfx/src/surface/engine_row.rs` on CPU via `UnmaskedRowStream`/`MaskedRowStream` with
  `KernelBuild::Game`, and the qword kernels in `exact_qword_kernels.wgsl` (`qw_body_step`) called from
  `exact_compose_tail.wgsl` on GPU via `crates/yu-render/src/wgpu/exact_compose.rs`), covering all 19
  `MODE` codes `0..18` and masked jobs `0x66`/`0x68` and unmasked jobs `0x65`/`0x67`, including `mm3`/`mm1`
  cross-row carry (`mm3` via `Carry.mm3` for unmasked `game` `mode 0` `pixel_alpha` (`job67`) `full`
  (`A >= 256`); `mm1` via `Carry.mm1` for masked `!job68` (`!pixel_alpha`) `mode 0` `slot == 1` where
  `ta != 256` steps `qw_k402f40` and `ta == 256` runs `k4030_px_bgra` without advancing carry; `slot`
  is `(i32(layer_a & 0xffff) << 16) >> 24`, i.e. the signed low byte of `layer_a`). `Carry` also holds
  `l0`/`l2` for `mode == 5` Screen (`qw_screen_game`/`qw_screen_sdk`), which do not cross rows (CPU
  `MmxRowState` likewise only carries `mm1`/`mm3` across rows). The legacy `RowKernel`
  (`crates/yu-gfx/src/surface/kernels/row_kernel.rs`) is not used by the soft or wgpu render path — only
  by reference/tests (as is the WGSL `engine_row_lib.wgsl`/`engine_row_dispatch.wgsl` pair used by
  `tests/wgpu/engine_row_wgsl.rs`). Since `5a141520`, `wgpu` `ExactComposer` runs **one parallel compute
  pipeline** (`exact_compose_main` in the concatenated `OUT_DIR/exact_compose.wgsl` built by
  `crates/yu-render/build.rs` from `exact_compose_head.wgsl` + `exact_qword_kernels.wgsl` +
  `exact_compose_tail.wgsl`, which is 1 DKSH stage of the 27-stage manifest): each thread
  (`s = wid.x * 64u + tid`, workgroup size 64) processes one body segment of `seg_q = 4` qwords (32
  bytes, `seg_a = pro + s * 32`, `seg_b = min(body_end, seg_a + 32)`), preceded by a `warm_q = 4` qword
  (32-byte) warmup run into its own register-local `Carry` to converge carry state, with no workgroup
  barriers and no serial prep_row_states pass. `Carry` starts zeroed; for `ry > 0` and segments
  `s == 0` (which also write the prologue and scalar tail), initial `Carry` is recovered before the
  warmup by replaying the previous row's last 32 body bytes (or full preceding rows when the previous
  row's aligned body is shorter than 32 bytes) when `masked_carry` or the `mm3` condition holds. It
  copies the clipped rect
  from a pooled write-only scratch texture back to `dst_tex` while reading initial `dst` pixels from an
  immutable texture view.
  There is no D3D9 fixed-function contract deviation on scene layer compositing:
  - `MODE=2` (Subtract) computes `max(src−dst, 0)` on both `soft` and `wgpu` (D3D9's `dst·(1−src)` belongs
    to the unused `DXDRAW` presenter, not the scene compositor).
  - `MODE=1` (Add) and all `flag7e=0/1` modes execute the exact integer kernels with their recorded alpha
    rules (`job67` writes alpha only for `mode 0` aligned MMX qword bodies; other `job67` modes keep `dst`
    alpha).
  - Masked transitions on both `soft` and `wgpu` run the exact `mask_transition_lut` and masked row kernels
    (no coverage-pass approximation). Both backends force final screen alpha to `255` to match the opaque
    presenter output.
- Euphoria literal `MODE` sites use `MODE=0` and `MODE=5` (Screen), and the remaining `MODE` codes
  `1–4, 6–18` also execute their exact recorded integer row kernels on both backends with 0 byte
  mismatches against `row_kernel_vectors.json` / `row_kernel_vectors_game.json` (13,680 cases = 27,360
  rows per build, **54,720 rows total across both builds**). Those vectors are verified on `engine_row.rs`
  CPU and on the test-only WGSL `engine_unmasked_row`/`engine_masked_row` GPU reference
  (`engine_row_wgsl_test.wgsl` + `engine_row_lib.wgsl` + `engine_row_dispatch.wgsl`, concatenated in that order by `tests/wgpu/engine_row_wgsl.rs`);
  the production `exact_compose.wgsl` is separately checked against `soft` by `wgpu_exact_compositor_matches_soft_*`.
  The 64K lookup tables (`cpu_blend_mode_tables.bin`, 1,048,576 bytes, uploaded into `tbl0`–`tbl3` in
  `ExactComposer`) serve `MODE` 3–18 on GPU.

## 3. Surface and GPU architecture (X1, X6, H1–H4)

```text
CG / CGACT / WORD / SAVE
        ↓ command-time freeze of inputs, properties, parameters, and order
publish immutable logical version ── no readers: keep recoverable representation, skip physical work
        ↓                                  small operations: execute directly on CPU by measurement
local invalidation propagation             WGPU deferred materialization (default): GPU batched exact pass → cached GPU texture
        ↓                                  CPU deferred materialization (only): explicit CPU pixel read / soft / non-GPU case
target readback / same-tick SAVE / CGINFO wait only for target dependency (CPU readback also forces materialization first)
                                           large surfaces: GPU batched encode and submit
        ↓
final visible-set composition → GPU completion → last reference released → resource to pool
```

1. **Single resolution**: Asset Runtime resolves `FILE` to an immutable content key and generation;
   Surface Runtime resolves images, fills, copies, crops, text, groups, and screens into frozen
   versions. Names, paths, and texture IDs are never pixel versions.
2. **Single authoritative write**: `SurfaceEdit` (defined in `crates/yu-gfx/src/state/cg.rs`) describes
   logical operations and `GfxState::update_surface`
   (`crates/yu-gfx/src/state/cgact/update.rs`, `pub(crate)`) is the sole logical authority that accepts
   surface edits, applies read-before-write and copy-on-write, and publishes immutable logical versions.
   This authority governs logical state and version publication, not the CPU or GPU location of physical
   pixel evaluation. Physical storage may be reused only when exclusive and order-safe.
3. **Recoverable deferral**: A live version holds at least one of immutable CPU pixels, protected GPU
   resources, reloadable raw data at a fixed generation, or complete immutable dependencies. Materialize
   before dependency invalidation if that cannot be guaranteed. Hidden, 0×0, 1×1, and constant surfaces
   use lightweight representations without changing `CGINFO`/`SAVE`/subsequent results. When WGPU reads
   an unmaterialized `Deferred` snapshot — `PixelStorage::Composite`
   (`crates/yu-gfx/src/surface.rs:214`) wrapping a `Deferred` graph of `Composite` nodes and `Patched`
   paint chains (`crates/yu-gfx/src/surface/composite.rs`) — whose dependencies are complete and
   recoverable, it materializes that snapshot on the GPU first into a GPU texture cached per frozen
   version. Only explicit CPU pixel reads (`FrozenSurface::pixel`/`to_texture` in
   `crates/yu-gfx/src/surface/frozen.rs`, `CGINFO` pixel queries, `SAVE` pixel extraction, and other
   non-GPU local readers) or the `soft` reference backend trigger CPU materialization through
   `FrozenAsset::pixels()` (`asset.pixels()`), which runs `Deferred` `pixels` (`Composite::execute` for
   the graph plus `Paint::apply` for `Patched` chains). Render-driven texture preparation
   (`prepare_frozen` in `crates/yu-render/src/wgpu/plan/prepare_frozen.rs` and
   `TextureCache::frozen_asset` in `crates/yu-render/src/wgpu/textures/cache/assets.rs`) must not
   default to calling `asset.pixels()` to software-compose full-screen `Deferred` graphs on the CPU and
   upload whole bitmaps just to render them.
4. **Local execution**: Content and property version bumps propagate invalidation to ancestors and
   cache static subtrees. Never build frame contract keys from full per-frame logs, text hashes, or
   Pass hashes.
5. **Bounded dependencies**: Writes with no readers and fully overwritten targets may be eliminated.
   Bound dependency depth, in-flight resources, and cached bytes. Forbid per-command submission,
   full-texture readback for ordinary image operations, and repeated CPU/GPU transfers.
6. **Logical single authority and zero log replay**: Logical write authority, command-log retirement,
   and physical execution location are three distinct contracts.
   - **(a) Logical write and publication**: All script-command pixel edits and property-induced pixel
     version changes enter through `SurfaceEdit` into `GfxState::update_surface` (or an existing
     command-time freeze path such as `paint_command_text`) and publish a new immutable `FrozenSurface`
     version. The CPU-side `FrozenSurface` graph is the sole logical pixel-state authority. GPU textures,
     materialized CPU `Texture` buffers, and `TargetSet` snapshots are discardable, rebuildable physical
     materialization caches of that logical version; none of them is an independent logical writer.
   - **(b) Zero command-log replay**: Once `update_surface` (or the command-time freeze path) handles an
     operation successfully, that operation must not remain in — or be re-inserted into — `image_log` or
     `copy_log` for frame-time replay (retired via log pruning such as `prune_rebound_image_ops` in
     `crates/yu-gfx/src/state/cgact/copy_binding.rs`). Neither the renderer nor the frame builder
     (`surface_producers` in `crates/yu-gfx/src/state/frame/emit.rs`, `collect_readers` in
     `crates/yu-gfx/src/state/frame/readers.rs`, and the emission paths in
     `crates/yu-gfx/src/state/frame/texture_ops.rs` and
     `crates/yu-render/src/wgpu/plan/build/texture_ops.rs`) may replay entries whose logical effect was
     already published. The same logical operation must never execute twice — never "published on CPU,
     then replayed from a log on GPU", and never the reverse. Operations deferred because source pixels
     were not resident retry in log order at the next `FrameStart` through `cgact_image`
     (`retry_deferred_image_ops` in `crates/yu-gfx/src/state/frame/baked.rs`); later operations on a layer
     behind a still-deferred earlier operation stay ordered behind it. Success removes entries from the
     log.
   - **(c) Physical execution location and one pixel kernel**: Because `update_surface` alone publishes
     logical versions, materializing a frozen `Deferred` snapshot (`Composite` layers and `Patched`
     chains) into a GPU texture on the WGPU path is compliant with — and preferred under — this contract.
     It adds no second logical writer and performs no command-log replay. CPU and GPU materialization of
     `Deferred` must share one pixel semantics: the game-build exact integer kernels of `KernelBuild::Game`.
     - CPU materialization runs the exact integer row kernels in
       `crates/yu-gfx/src/surface/engine_row.rs` (`UnmaskedRowStream`/`MaskedRowStream`), as
       `Composite::execute` (`crates/yu-gfx/src/surface/composite/execute.rs`) does.
     - WGPU materialization of `Composite` layers in `Deferred` runs the exact integer composition path
       (`exact_compose_main` / `qw_body_step` via `ExactComposer` in
       `crates/yu-render/src/wgpu/exact_compose.rs`) with the same sampling, `layer_a` (CPU `raw_alpha`)
       and `pixel_alpha`, mask-transition, and `MODE` rules as `Composite::execute`. `Paint` patches
       (`Paint::Color` for `RECTPAINT`/`RECTPAINT3`, `Paint::Alpha` for `RECTPAINT2`) are overwrite
       writes and may use the non-blended `paint.wgsl` / `ensure_paint_pipeline` path
       (`crates/yu-render/src/wgpu/shaders/paint.wgsl`; `blend: None` with `ColorWrites::ALL` or
       `ColorWrites::ALPHA` in `crates/yu-render/src/wgpu/pipelines/paint.rs`), only if layers and paint
       patches execute in their original logical order — do not append all `pass.paints` after all
       `pass.draws` when a patch precedes a later layer (`pass.paints` is currently encoded after the
       draw loop in `crates/yu-render/src/wgpu/render/encode.rs`). Using the ordinary fixed-function
       `quad.wgsl` blend pipelines (`crates/yu-render/src/wgpu/shaders/quad.wgsl`,
       `crates/yu-render/src/wgpu/pipelines/blend.rs`) in place of `KernelBuild::Game` layer blending is
       forbidden: fixed-function blending differs on `MODE=2` Subtract, `pixel_alpha` jobs, and alpha
       channel handling, and non-exact `quad` draws must never silently stand in for exact `Deferred`
       layers.
     - **No per-layer full-screen copy amplification**: `ExactComposer::encode_draw` currently dispatches
       a separate compute pass per `exact` draw and performs a `scratch → dst`
       `copy_texture_to_texture` (`crates/yu-render/src/wgpu/exact_compose.rs` `encode_draw`, driven from
       `crates/yu-render/src/wgpu/render/encode.rs`). Batched GPU materialization of multi-layer
       `Deferred` snapshots must not turn that into unbounded per-layer full-screen scratch copies every
       frame: batch or reuse intermediate state to bound redundant transfers while preserving exact
       layer order and byte-exact output, and cache each materialized result as a version snapshot in
       `TargetSet` (reused across frames for the same frozen version, never recomputed per frame). Switch
       **27-stage** DKSH compatibility (`docs/UAM.md`) is a hard constraint: reusing `exact_compose_main`
       adds no stage, whereas adding or modifying any compute entry point or pipeline variant requires
       updating `pipeline_programs()` in `crates/yu-render/src/wgpu/shader_specs.rs` (the `"exact compose"`
       program and its stage list), the 27-stage count and breakdown in `docs/UAM.md` (25 fragment stages
       \+ `exact compose` + `text glyph` compute stages), and the regenerated `.dksh` manifest together.
   - `FX`/`FY`/`FX2`/`FY2` regions freeze at command time in hundredths of a pixel (`scaled_hundredths`).
   - Scaling reuse is keyed by the input's frozen version/asset key, never a raw pointer address.
   - `RESIZE` freezes at command time via `SurfaceEdit::Resize` → `FrozenSurface::resized`
     (`pub(crate)` in `crates/yu-gfx/src/surface/frozen/edit.rs`; test `resize_into_id2_matches_the_engine`
     in `crates/yu-gfx/tests/state/resize_id2.rs`).
   - Text draws freeze at command time through `GfxState::paint_command_text`
     (`crates/yu-gfx/src/state/text/paint.rs`) and carry the source's transparency flag.
   - Command-time reads of non-resident `FILE` assets load them through the graphics sampler's store
     and publish pixels plus alpha-channel flag; the renderer store adopts them without a second decode
     (`command_time_reads_load_an_asset_that_is_not_resident_yet`,
     `published_pixels_are_adopted_without_a_decode`).
   - **Remaining log readers (open gap)**: text-layer source `SIZE`/`RECTPAINT` (mainly the text
     pipeline's `RECTPAINT3` clear markers and sizes over undrawn text) and screen `COPY2` whose inputs
     are not resident at command time still go through `image_log`/`copy_log` and are composed by the
     frame builder's log replay. Closing them means moving mode-0 text reveal and layout forward into
     command-time pixel painting, and fixing screen `COPY2` freeze ordering so its inputs are resident
     or recoverable at the command and frozen into `FrozenSurface` versions. What is being eliminated is
     `image_log`/`copy_log` replay itself, not GPU materialization of already-frozen immutable
     dependencies. Until these two migrate, they are the sole permitted log-replay remainder: track their
     residual entry counts explicitly under §6, never widen their scope, and never conflate GPU
     materialization of `Deferred` snapshots with this remaining log-replay debt (see `GOAL-2.0.md`).

## 4. AOT and asset optimization (A1–A8, C4, X5)

### Compilation and execution

- Build time performs parameter prebinding, control-flow and IR validation, and AArch64 code generation
  (`yu-aot` CLI in `crates/yu-vm/src/bin/aot.rs` → `Vm::generate_aot` in
  `crates/yu-vm/src/vm/plan/aot/generate.rs`, emitting native Rust source `target/yu-native.rs` compiled
  by `rustc` plus portable IR archive `target/yu-native.yuir` embedded via `include_bytes!` and indexed
  by `archive_slot`). Normal Switch scripts are designed to run on AOT/native chains with zero generic
  and unbound commands and zero `lowered_scripts` fallbacks on the normal path; there is no JIT or
  runtime machine-code generation (fallback at runtime is lowering to portable IR `Plan` ops and running
  the interpreter / inline chain, never native re-lowering). Archive loading (`chain::load` in
  `crates/yu-vm/src/vm/plan/aot/chain.rs`) returns `None` (causing `compile_script` to increment
  `lowered_scripts` and fall back to `lower_script`) when `data_loose` is set, `archive::abi(vm) != ABI`,
  the archive slot is out of bounds, script `fingerprint` or archive `sha256_hex` mismatches, decoded
  `window` count mismatches, or the archive fails decode/round-trip checks. Prebound `Plan::Cg` and
  `Plan::CgAct` share `apply_compiled_cg` and `apply_compiled_cgact`
  (`crates/yu-vm/src/vm/plan/apply/compiled.rs`) with runtime IR, so PC does not advance on failure and
  successful commands never execute twice (`GfxState` still owns keyword priority, ID lookup, freezing,
  and kernels). PGO (`generate.rs`) selects candidate blocks with `hits >= 2000 || (cgact && hits >= 100)`,
  scores them by `hits * shifts.max(1) * (if cgact { 32 } else { 1 })` (with an inner `10000`-hit
  non-resume-site eligibility window for covered PCs), and truncates to **1280 primary blocks plus 32
  leading-`Sink::CgAct` blocks** (1280+32 budget, raised from 960 in `9ec0592d`).
- Native control flow preserves `(script, pc, task, if_depth, loop_depth, gosub_depth, counters/limits, return slots)`
  ([`§2.1`](reverse/02-data-structures-and-containers.md#21-task-context-ctx-s-u-c) and
  [`§6`](reverse/05-main-loop-and-flow-vm.md#6-control-flow-and-task-scheduler-s-u-p)). Loop rules: `-1` infinite, `0`
  skip, `≤−2` runs once
  (`canonical_loop_limit`), `BREAK`/`CONTINUE` restore depth snapshots (`apply_if_break`), `GO` sets label
  depths, and `RETURN` not restoring IF/LOOP depths in engine matches valid flow (port truncates dangling
  frames on `RETURN`, observationally equivalent on well-formed flow).
- Numeric rules ([`§15.3.1`](reverse/06-expression-evaluator.md#1531-aot-numeric-and-nesting-boundaries-s-u-c-p)):
  expression `a / 0` and `a % 0` return `0`; integer arithmetic
  wraps in i64; `INT64_MIN / -1` → `INT64_MIN` with remainder `0`; float→int truncates toward zero and
  returns `INT64_MIN` on NaN/Inf/out-of-range (`trunc_f64_to_i64`). LET compound `/= 0` and `%= 0` keep the
  variable unchanged (and port also keeps value on the engine's `0.1 %= 0.2` #DE instead of crashing).
  Bounds/undeclared-variable errors follow 0.474 error paths (`0x1a202`, `0x1a5ea`). Original heap/stack
  corruption cases — strings ≥4096 bytes into 4 KiB adjacent slots and `BREAK`/`CONTINUE` with `n > depth+1`
  (`n = depth+1` is clean error `0x18bb4`) — use explicit safe port policies/diagnostics, never fake
  truncation or clean unwind.
- System-variable root writes ([`§15.4`](reverse/17-sysvars-dialog-window.md#154-system-variable-root-writes-24-dedicated-stores-s-u-c)–
  [`§15.4.1`](reverse/17-sysvars-dialog-window.md#1541-generic-input-counter-writes-51-roots-s-u-c)):
  75 root writes = 24 dedicated stores
  (clear empty strings, window event bytes, menu code, `KEYLAST`/`MOUSELAST` latches, or text context with
  no window/menu command, layer clear, or glyph rebuild) + 51 generic input-counter writes (state-dependent
  write rule, `_INP` index `0`/negative ignored, no input event injection, no latch aliasing). Variable LOAD
  bypasses LET setters; image LOAD restores only `w/h`/pixels and default live state.
- Each fused/linked prefix executes once (`Sink::advances_pc_implicitly` in
  `crates/yu-vm/src/vm/plan/aot.rs` is the single classification helper for whether a sink advances PC
  implicitly, shared by block construction, emission, and link generation). `--unfused`,
  `--pump-cap 200000`, and combinations compare PC, variables, stacks, returns, events, waits,
  scheduling, and first divergence; `fused_commands` accounting runs only in `fast_mode` (and only
  enables unbounded native chains when `limit == usize::MAX`, see `task_executor.rs`). Plan variants
  `LetStrParts`/`DeclareStrParts` share `eval_str_parts_into`
  (`crates/yu-vm/src/vm/plan/expr/eval.rs`) and `LetStrArray` handles string-array stores; on guard
  failure the inline chain rolls `st.script_id`/`st.pc` back to the failing instruction before
  `step_one_fast` re-executes it cleanly (`native.rs`).
- `CGACT` path normalization interns `ParsedPath` values via `PathInterner`
  (`crates/yu-gfx/src/path.rs`, bounded by `PATH_INTERN_LIMIT = 4096` with whole-cache clear on overflow).
  `IDNO` and trailing-slash paths bypass cache for full normalization. Cache holds parsed paths only
  (never generations/pixels) and is not saved; `perf` reports `path_intern` hits, misses, and entries.

### Assets and slow frames

- `FILE` semantics are never skipped by caches. Cache keys reference immutable bytes and generations;
  decoded pixels may be shared while layer versions and writable state are created fresh each time.
  Measure first/repeated read, first/repeated decode, upload, eviction, and re-upload separately.
- Pre-read/pre-decode scene resources before first use with time/byte upload budgets. Empty, solid,
  zero-size, and 1×1 surfaces skip pointless GPU allocations. Settings-button speedups come from AOT
  string/path elimination, no fake nodes, lightweight no-ops, and local invalidation — never from caching
  script-created writable slices across frames.
- Report VM, dispatch, host, strings, I/O, decode, upload, surface, GPU, synchronization, and present times
  separately per scenario. Never extrapolate microbenchmark or dispatch reductions into end-to-end speedup
  multipliers.

## 5. Correctness and exploration (C1–C4, E1–E8)

### Operation × source matrix

`Matrix` = parameterized independent pixel matrix; `Case` = targeted/local combination; `—` =
operation does not accept that source. Images are resident by default; text includes proportional and
bitmap; groups/screens cover their legal children. Every new source extends the independent model,
generator, reducer, and real follow-up consumption in the same change.

| Operation | Image | Solid color | COPY | Cropped | Text | Group | Screen |
| --- | --- | --- | --- | --- | --- | --- | --- |
| COPY / COPY2 | Matrix | Matrix | Matrix | Matrix | Case | Case | Case |
| RECTPAINT family | Matrix | Matrix | Matrix | Matrix | Case | — | Case |
| HORIZONTAL / VERTICAL / REVERSE | Matrix | Matrix | Matrix | Matrix | Case | — | Case |
| SIZE / SIZE2 | Matrix | Matrix | Matrix | Matrix | Case | — | Case |
| SIZE4=4 / SAIDO (full SET domain) | Matrix | Matrix | Matrix | Matrix | Case | — | Case |
| ROTATION | Matrix | Case | Case | Case | Case | — | Case |
| MERGE / MERGE2 | Matrix | Matrix | Matrix | Matrix | Case | Case | Case |
| MASK (same-size MID) | Matrix | Matrix | Matrix | Matrix | Case | Case | Case |
| TRANSITION | Case | Case | Case | Case | Case | Case | Case |
| SAVE | Matrix | Matrix | Matrix | Matrix | Case | Case | Case |

- **C1/E3**: Real `CG`/`CGACT`/`CGEND` interleaved with `COPY`/`COPY2`, self-copy, shared rewrite, and
  same-name rebuild; check pixels, existence, live/pending attributes, and `CGINFO` step by step. E3a
  covers legal double/triple events; E3b exhausts source × same/cross-frame × visible/hidden ×
  exclusive/shared × materialized/deferred × source exists/destroyed/rebuilt × before/after render ×
  pool reuse, listing legality and skip reasons.
- **C2/E4**: 3×3, 4×4, 7×5 with distinct colors and alphas; alpha enumeration
  `0/1/2/63/64/127/128/129/254/255/256`; coordinates including `-1`/`0`/`1`/last pixel/boundary/out-of-range.
  Verify flips, double invert, 180°, repeated fill, alpha-only edits, MERGE low-byte wrap, transparent
  RGB, blends, overlap, nearest/bilinear, mask transition first/middle/last, resolution, and reuse color
  bleed. CPU and GPU production compare against independent expectations with per-item declared
  sampling tolerances.
- **C3**: Same-tick `COPY2`→`SAVE`, hidden targets, allocation-failure retry, load reset, and old
  copies. `save_roundtrip` checks a 1024×768 frozen source and DNO 3 112×84 BGRA from a real `SLTEMP`
  copy, independently executing three `SIZE4` pavgb half-sizes and one threaded SIZE2 — all four
  channels pixel-exact — and checks slots, story, text, and continuation.
- **C4**: Real four-scenario stepwise diff for normal/AOT, unfused, capped, and capped+unfused; keyframe
  PNGs, diagnostics, critical flags, and script state match; separately verify default and AOT builds.

### Random, exhaustive, and stress testing

- **E1/E2**: Every commit runs fixed `[0, 10000)` (`YU_MATRIX_TIER=fixed`); every migration round runs
  at least 50,000 new seeds (`incremental` reserves from `target/render-campaigns/`). Tiers are `quick`
  (1,000), `incremental` (50,000), `deep` (1,000,000), and `release` (10,000,000); `release` reserves
  non-overlapping intervals via the `reserve` ledger. Persist reserved intervals and record generator
  SHA-256, Git commit, backend, interval, and command/frame counts; only `status` = passed passes.
  Preserve first divergence and minimal sequence on failure, then promote approved cases to permanent
  tests.
- **E5/E6**: Bounded-depth search compares full states (attributes, pixels, generation reference
  graph, ownership, pending execution, GPU in-flight/completed/reused). Coverage-guided testing raises
  low-frequency combination weights while keeping unbiased exploration.
- **E7**: Short (10–50), medium (100–1,000), long (10,000–100,000), and millions of commands; an instance
  holds copies across thousands of frames while repeatedly creating/destroying/reusing surfaces.
  `matrix::soak::continuous` (`--ignored`, `YU_MATRIX_CYCLES` default 2500) runs checkpoints, drains
  in-flight work at the end, and compares checkpoint medians without unbounded growth of surfaces,
  physical textures, bytes, or owners; RSS growth limit is max(5%, 4 MiB). E7b covers real game and
  Switch long runs.
- **E8**: 100% of source matrices, legal double-operation, and triple-operation classes proven for
  0.474 and used by the game (`matrix::combos::all_ordered_pairs_and_triples`); all attributes and
  permanent cases pass; unexplained static-frame, skip, freeze, or independent pixel differences are
  zero. Manually approved keyframes (title, settings, menu, story, save/load, CG gallery, transition)
  use a fixed clock/input/frame number; baseline updates require manual approval.

## 6. Resource, performance, and platform hard gates

- **X2–X4/L**: Two 20-round groups (settings toggle; menu/save-load/CG gallery), comparing exit medians
  of rounds 6–10 vs 16–20. Report logical nodes, physical layers, frozen versions, owners, in-flight,
  pool, unique physical allocations/bytes, high-water mark, cache, and RSS separately. Unreleased
  generations, orphan surfaces, and readerless frozen growth must be zero; RSS growth >5% or rising 5
  consecutive rounds requires investigation. Early pooling, color bleed, and duplicate
  decoding/upload for the same key at generation change must be zero.
- **X3/L1**: First settings exit must not create nodes for the ~9,600 `A=0` and 96 `E=0,A=0` `CG` calls
  on missing layers; existing layers still update pending attributes normally. Verify `CGINFO[EXIST]`,
  parent/child, Z, hit testing, empty surfaces, and same-name new generations.
- **R5/L3**: Verify rebuild before async completion, failure retry, hidden references, low-memory
  recovery, and no reuse before GPU completion.
- **Correctness hard gates**: All applicable C/X/H/E items pass; unexplained pixel, state, or save/load
  differences are zero; normal scripts run on AOT on Switch with zero `generic_commands`/`unbound_commands`
  (and `lowered_scripts` = 0); native dynamic share ≥70%; initialization reduced ≥50% from `1.1.0`
  (`c145a33`). Native dynamic share was defined uniformly as
  `sum(aot_commands) / sum(logical_commands)` over the measured scenarios. Because native-chain inline
  Plan ops now count into `archived_commands` and inline handlers into `runtime_commands` (not
  `aot_commands`), any measurement quoting this ratio must state which counter it uses and pair it
  with `generic_commands`/`unbound_commands`/`lowered_scripts` = 0.
- **Logical single-authority / zero-replay invariants**: All of the following hold alongside C1–C4/E1–E8
  and the hard gates above (no new gate numbering):
  - **Zero replay of migrated operations**: On real settings, button, font, and save replays, entries in
    `image_log`/`copy_log` for operations already published through `update_surface` or command-time
    freeze equal `0`. Only the two open remaining-log-reader classes in §3 item 6 (text-layer source
    `SIZE`/`RECTPAINT`/`RECTPAINT3` clear markers, and non-resident-input screen `COPY2`) may retain
    entries; record a per-scenario residual-count baseline for each class and require it to be
    monotonically non-increasing across rounds (never silently growing), with zero unexplained pixel,
    state, or save/load differences.
  - **Recoverability across lifetime boundaries**: `save_roundtrip` and `resource_lifecycle` (§7) pass,
    proving that `Deferred` representations and cached GPU snapshots stay recoverable across frames,
    `SAVE`/`LOAD`, and dependency invalidation or retirement (materialize before dependency invalidation
    whenever that recoverability cannot otherwise be guaranteed).
  - **CPU logical pixels = GPU materialized pixels**: On the same frozen logical version (same `CopyId`),
    explicit CPU pixel reads (`FrozenSurface::pixel`/`to_texture`, `CGINFO` pixel queries, `SAVE` pixel
    extraction) equal the GPU-materialized texture bytes, checked by comparing GPU `TargetSet` snapshot
    readback against `FrozenSurface::to_texture()` on identical frozen versions. The suite-level gates
    are the `capture` integration target (136 non-ignored tests; prefix with `YU_REQUIRE_GPU=1` whenever
    GPU execution is claimed), `gpu_command_oracle` (non-ignored `#[test]` running wgpu against the
    independent matrix oracle in `crates/yu-engine/tests/capture/matrix/cases_reads.rs`; invoke it
    without `--ignored` and with `YU_REQUIRE_GPU=1` so missing GPU hardware panics in `test_gpu_context`
    instead of early-returning as a false pass), the fixed 10,000 matrix
    (`YU_MATRIX_TIER=fixed YU_MATRIX_GPU=1` with `unsupported=0` and `skipped=0` — note that
    `matrix/campaign.rs` computes `gpu = tier != "fixed" && YU_MATRIX_GPU == "1"`, so `fixed` alone runs
    the `soft` comparator and GPU matrix coverage additionally requires a non-`fixed` tier with
    `YU_MATRIX_GPU=1`), and C4 agreement across normal, `--unfused`, and `--pump-cap` runs.
  - **Zero render-driven CPU `Composite::execute`**: In formal `--gpu` `euphoria-perf` replays, the count
    of full-screen CPU `Composite::execute` materializations triggered by render texture preparation
    (`prepare_frozen`, `TextureCache::frozen_asset`, and their GPU materialization helpers) is `0`; only
    synchronous CPU pixel reads (`pixel`/`CGINFO`/`SAVE` pixel extraction) or `soft` runs may trigger
    them. Measurement rule: count calls to `Composite::execute` (or `Deferred::pixels` cache misses) that
    originate on the render texture-preparation call stack, either with a temporary counter probe removed
    after measurement or as a reported field alongside `render_phases` / step stats in
    `crates/yu-devtools/src/perf/`; report the count per scenario next to `sum_render` rather than
    inferring it from frame time.
- **Formal optimization targets** (do not replace minimum hard gates): native dynamic share ≥95%,
  indirect dispatch reduced ≥70% from G040, and initialization / first exit / reopen `≤30/25/35 ms`.
  Measurements use the same RomFS/translations, GPU, `fast` profile, fixed clock `2026-11-12T12:34:20`,
  and inputs, running old-new-new-old-old-new serially; the first pair runs four scenarios with
  warmup/screenshots and the last two pairs run the two settings scenarios. Each round takes the max
  `max_ms` over open-0/1 and config-0/1/2, then the median of three rounds; keep raw samples and never
  sum peaks from different frames. Report `max_ms`, `wall_max_ms`, `max_render_ms`, and `p99_ms` /
  `wall_p99_ms` from the same runs together with `sum_render` and `mean_render_phases_ms`: shifting time
  from `pump` into `render` (or deferring work past the measured window) is not a reduction in total work.
- **S1 (release and hardware)**: Per `DEVELOPMENT.md`, `BUILD.md`, and `UAM.md`, verify default and AOT
  workspaces, relevant `--ignored` tests, same-package replay (normal / `--unfused` / `--pump-cap` /
  default agreement on opcodes, audits, logical commands, and zero critical diagnostics), ARM64 ELF,
  NSO, NPDM, NACP, DKSH manifest, NSP and hashes. On Switch record model, build hash, inputs, cold boot,
  frame distribution, settings/transition P95/P99, pointer first-slow-then-fast, click latency, deko3d
  synchronization, code size / instruction-cache behavior, memory, sleep/wake, long soak, and save/load.

## 7. Reproduction entry points

All tests live in `tests/` integration targets (not `--lib`). Run from the repository root; AOT runs
require `YU_AOT_RS` matching the RomFS, scripts, and translations (regenerate after changes via
`cargo run --locked -p yu-vm --bin yu-aot -- game target/yu-native.rs`). Matrix failures and campaign logs go under
`target/render-failures/` and `target/render-campaigns/` (override with `YU_MATRIX_DIR`). Set
`YU_MATRIX_GPU=1` for GPU comparison on non-fixed tiers.

```sh
cargo fmt --all --check && cargo check --workspace --all-targets --locked
cargo test --profile fast --locked -p yu-engine --test capture -- --test-threads=1
YU_REQUIRE_GPU=1 cargo test --profile fast --locked -p yu-engine --test capture -- --test-threads=1
cargo test --profile fast --locked -p yu-gfx -p yu-render --tests --test-threads=1
cargo test --profile fast --locked -p yu-render --features backend-soft,backend-wgpu --test soft --test wgpu -- --test-threads=1
YU_REQUIRE_GPU=1 cargo test --profile fast --locked -p yu-engine --test capture gpu_command_oracle -- --test-threads=1

YU_MATRIX_TIER=fixed cargo test --profile fast --locked -p yu-engine --test capture matrix::explore::explore -- --ignored --nocapture --test-threads=1
YU_MATRIX_SEED=42 cargo test --profile fast --locked -p yu-engine --test capture matrix::sequences::replay_seed -- --ignored --nocapture
cargo test --profile fast --locked -p yu-engine --test capture matrix::combos::all_ordered_pairs_and_triples -- --test-threads=1
YU_MATRIX_CYCLES=200000 cargo test --profile fast --locked -p yu-engine --test capture matrix::soak::continuous -- --ignored --test-threads=1

# Game-data smoke / save / lifecycle / normal-runtime parity (in yu-devtools):
cargo run --locked -p yu-vm --bin yu-aot -- game target/yu-native.rs
export YU_AOT_RS="$PWD/target/yu-native.rs"
cargo test --profile fast --locked -p yu-devtools --test save_roundtrip -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-devtools --test resource_lifecycle -- --ignored --nocapture --test-threads=1
YU_SMOKE_GAME=target/nsp/romfs/game cargo test --profile fast --locked -p yu-devtools --test save_roundtrip --test resource_lifecycle -- --ignored --test-threads=1

# Perf replay and screenshots (run from repo root):
cargo build --profile fast --locked -p yu-devtools --bin euphoria-perf
out=$(mktemp -d target/perf/replay.XXXXXX)
target/fast/euphoria-perf target/nsp/romfs/game --gpu --scenario title-config,menu-config,s139-sprites,hover-buttons --shots --out "$out"
```

For the zero-`Composite::execute` render-preparation gate, run the `--gpu` `euphoria-perf` scenarios above
with the render-preparation counter probe (or `render_phases` / frame-stat counter once added) and confirm
the reported render-materialization count is `0` in every scenario. To exercise GPU matrix comparison
with random seeds as well, run `matrix::explore::explore` or `matrix::sequences::replay_seed` with a
non-`fixed` tier (for example `YU_MATRIX_TIER=quick YU_MATRIX_GPU=1`) and `YU_REQUIRE_GPU=1`.
