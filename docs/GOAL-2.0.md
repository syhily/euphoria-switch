# Switch 2.0.0 Development Goal · Execution Queue and Status

Sole execution entry point for Switch 2.0.0. The goal is a fixed-game Nintendo Switch 2.0.0 port with
100% AOT on the normal script path, one authoritative logical surface-write path with zero command-log
replay, long-lived resource reuse with stable reclamation, and conformance with
[RENDER-2.0.md](RENDER-2.0.md). Unexplained regressions
are zero; optimization targets never justify cutting correctness gates. Historical per-round commits
and superseded measurements live in git history (`git log -- docs/GOAL-2.0.md`), not here.

## 1. Open items

- **Single logical authority and zero-log-replay closeout (Ⅰ)**:
  `GfxState::update_surface` (`crates/yu-gfx/src/state/cgact/update.rs`, `pub(crate)` on `GfxState`, with
  the `SurfaceEdit` enum defined in `crates/yu-gfx/src/state/cg.rs`) is the sole authority that publishes
  immutable `FrozenSurface` logical versions. That is a rule about logical state and version publication,
  not a requirement to materialize every deferred pixel synchronously on the CPU. Two things close
  together (`RENDER-2.0.md` §3 item 6 and §6):
  - **Zero `image_log`/`copy_log` replay**: Image ops still deferred in `image_log` retry at `FrameStart`
    via `retry_deferred_image_ops` (`crates/yu-gfx/src/state/frame/baked.rs`, called from
    `crates/yu-gfx/src/state/dispatch/events.rs`) through `cgact_image`. The frame builder still reads
    `image_log` and `copy_log` (`surface_producers` in `crates/yu-gfx/src/state/frame/emit.rs`,
    `collect_readers` in `crates/yu-gfx/src/state/frame/readers.rs`, and `texture_ops.rs`). A probe on
    2026-12-21 (base `1083a2a1`, command-time log-write counts per `--gpu` scenario) showed the actual
    dominant residual was not mode-0 text at all but failed `asset_loader` lookups (`asset.missing` on
    absent `FILE` paths) never calling `ResidentAssets::mark_missing`, which prevented `layer_surface`
    from returning the contractual 1×1 default gray for missing assets and cascaded `COPY2` → `Snapshot`
    without `frozen_pixels` → `RECTPAINT3`/`SIZE2` log entries. Before that fix, command-time writes per
    scenario (`title-config` / `s139-sprites` / `menu-config` / `hover-buttons`) were `image_log`
    10,888 / 5,567 / 6,959 / 5,567 and `copy_log` 14 / 10 / 10 / 10. Marking failed `asset_loader` loads
    missing in `resident_asset` reduced them to `image_log` **4** (`rectpaint2`) and `copy_log` **1**
    (`screen_copy`) in every one of those scenarios, with 0 pixel SHA-256 differences across all 1,465
    frames on both `wgpu` and `soft` against `1083a2a1`. The sole remaining 1-entry `screen_copy` chain is
    a clear-only screen `COPY2` (`:/W0` → `CGS100`) that intentionally keeps the `ScreenSnapshot` +
    `copy_log` contract (`screen_copy_source.rs`/`screen_crop.rs` coverage), and its four trailing
    `rectpaint2` alpha passes. Its count must stay monotonically non-increasing.
  - **Decouple logical publication from physical materialization**: On WGPU, recoverable `Deferred`
    frozen snapshots (`PixelStorage::Composite` graphs and `Patched` paint chains) materialize on the
    GPU into textures cached in `TargetSet`, instead of `prepare_frozen`
    (`crates/yu-render/src/wgpu/plan/prepare_frozen.rs`) or `TextureCache::frozen_asset`
    (`crates/yu-render/src/wgpu/textures/cache/assets.rs`) calling `asset.pixels()` by default and
    running full-screen CPU `Composite::execute` plus whole-bitmap upload for rendering. CPU
    materialization serves explicit CPU pixel reads and the `soft` backend. Re-inserting group-copy and
    `RectPaint` history into `image_log` so the GPU replays `CopySource::Group` is rejected: local
    measurements on 2026-12-21 (base commit `50c4643d` with local experiment variants) showed that
    although it reduced `Composite::execute` from ~24–25 to 8 calls, it raised `menu-config` non-warm
    `sum_render` from ~1.85 s to ~2.18 s and degraded `config-2` `p99_ms` from 25–35 ms to a steady
    55–59 ms, with `sample` showing `queue.submit` blocked in Metal `MTLIOAccelBuffer dealloc`. The
    bottleneck is replaying command/group-history logs, not GPU materialization of a frozen `Deferred`
    dependency DAG.
- **Performance closeout (A4/A5/A8 and initialization)**:
  - Zero `generic_commands`/`unbound_commands` and `lowered_scripts` = 0 on normal replay scenarios
    have been re-verified on `f2d5763e` with C4 (`normal`/`--unfused`/`--pump-cap`/`--unfused --pump-cap`
    agreement and exact `opcode_hits`/`logical_commands` match). `AotStats::logical_commands()` is
    `native + archived + runtime + generic + unbound` (`crates/yu-vm/src/vm/frames.rs`): commands inlined
    into native chains count in `archived` (Plan) or `runtime` (handlers), not `native`. On `f2d5763e`
    under formal `--gpu --clock 12:34:20`, emitted native share is `0.9611` (`title-config`) / `0.9634`
    (`menu-config`), share including archived inline Plan is `0.9937` / `0.9933`, and non-generic
    share `(native + archived + runtime) / logical` is `1.0000`. Indirect-dispatch reduction relative
    to G040 is not re-quoted here because G040 binary counters are not rebuilt in the desktop harness.
  - The formal optimization target of initialization / first exit / reopen `≤30/25/35 ms` is **not yet
    met** on the formal `old-new-new-old-old-new` protocol (desktop Mac Metal, fixed `--clock 12:34:20`,
    same RomFS and AOT SHA-256): after M3 slices `a5bf0d66`, `a6862f3a`, and `f2d5763e`, median-of-three
    stage maximum `max_ms` is `open` `52.81 -> 51.77 ms` and `config` `60.33 -> 56.55 ms` (`open-0` 51.41,
    `open-1` 49.49, `config-0` 51.79, `config-1` 54.00, `config-2` 56.55 ms), with `p99_ms` medians
    dropping to `3.97–6.37 ms` on `open-0`/`config-*` and `5.97 ms` on `open-1`. Non-warm true
    `sum_render` (`sum(mean_render_ms * frames)`) medians dropped to `328.3 ms` (`title-config`, from
    `402.1`) and `1111.5 ms` (`menu-config`, from `1123.4`), and `encode` mean render phase medians fell
    from `0.15–0.64 ms` to `0.05–0.10 ms`. Switch hardware remains untested; `1.1.0` (`c145a33`) predates
    the workspace move under `engine/` with Switch-only `yu-host-switch` and has no desktop
    `euphoria-perf` target, so its ≥50% initialization comparison uses the recorded local baseline
    (~101.8 ms) rather than a freshly built desktop `c145a33` binary.
- **Release verification (S1)**:
  - **Release random replay**: run a clean-tree `release` tier campaign (10,000,000 cases, reserved
    interval under `target/render-campaigns/` by default — `YU_MATRIX_DIR` overrides the campaign root
    in `crates/yu-engine/tests/capture/matrix/campaign.rs`) to completion with `status` = passed.
  - **Clean-checkout release build and same-package replay**: build default (`EUPHORIA_AOT=0`) and AOT
    (`EUPHORIA_AOT=1`) packages from a clean checkout, record SHA-256 of ELF, NSO, NSP, NPDM, NACP, and
    verify the **27-stage** DKSH manifest (26 non-exact stages + 1 `exact compose` compute stage; see
    `UAM.md`). Verify same-package agreement of normal, `--unfused`, `--pump-cap`, and default builds
    on `opcode_hits`, audits, `logical_commands`, diagnostics, and zero critical findings, plus
    `save_roundtrip` and `resource_lifecycle` (§7 of `RENDER-2.0.md` — §7 lists the reproduction
    commands, not numbered items).
  - **Switch hardware acceptance**: complete every item in the S1 checklist of `RENDER-2.0.md` §6 on
    physical Switch hardware (cold boot, frame distribution, P95/P99, pointer acceleration, click
    latency, deko3d sync, instruction-cache/code size effects, memory, sleep/wake, long soak, save/load).

## 2. Fixed scope and evidence rules

1. Target semantics are **YU-RIS 0.474 in `game/euphoriaHD.exe`**, cross-checked against the 2012 SDK
   `yu-ris.exe`. Where the two builds differ, both are recorded in `RE-EUPHORIA.md` and the game build
   governs gameplay behavior. Grades: `[S]` static proof, `[U]` Unicorn execution, `[C]` compiled corpus,
   `[M]` manual intent, `[?]` uncovered (never write `[?]` as proven fact).
2. No Windows runtime, micro-script, screenshot, or GDI differential verification, and none is listed as
   a release gap. Formulas are verified with independent mathematical references and Unicorn vectors;
   the game is accepted with fixed inputs, keyframes, CGINFO, save/load, and long-run replay.
3. Kernel reachability: RESIZE, BNO/FONT, both SIZE2 rounding paths, SIZE4, SAIDO, and ROTATION are closed
   by static/Unicorn evidence
   ([`§7.5`](reverse/08-cgact-dispatch-and-blending.md#75-merge-and-merge2-kernels-s-u)–
   [`§7.10`](reverse/11-cgact-font-and-filters.md#710-cgacttext-and-font-s-u-c)). Only SAIDO `SET=32`
   and `RZ=0` are demonstrated
   in normal compiled play, but SD and RZ are saved/restored without clamping, so high-gain SAIDO and
   nonzero ROTATION remain reachable-by-state and stay implemented. Port font layout/rasterization is
   an independent port contract, not Windows GDI pixel equality.
4. Unused engine features (TRANSITION2, RID, shader-only blend modes) are not expanded for 2.0.0 unless
   real replay hits missing semantics.
5. Switch production execution uses build-time AArch64 AOT only — no JIT, dynamic executable memory, or
   runtime native re-lowering. 2.0.0 is unreleased and does not promise cross-version compatibility for
   saves or AOT archives; same-version save/load must restore recoverable state exactly.

## 3. Fixed architecture

Four deep modules reuse existing crates; keep small stable interfaces and do not add parallel production
pipelines or move crates between layers. "Parallel pipelines" means competing logical write/replay paths
or rival pixel-blend semantics — GPU materialization of a frozen `Deferred` version must execute the same
`KernelBuild::Game` exact composition semantics rather than introduce a second pixel semantics:

- **Script Compiler / Runtime**: build time decodes, prebinds parameters, validates control flow, and
  emits native blocks plus a portable IR archive via the `yu-aot` binary of crate `yu-vm`
  (`crates/yu-vm/src/bin/aot.rs`, output pair `.rs` + `.yuir`). Runtime keeps 0.474 tasks, IF/LOOP/GOSUB,
  variables, scheduling, and command boundaries; native code updates the same observable state at the
  same command boundaries. Prebound `Plan::Cg`/`Plan::CgAct` share `apply_compiled_cg`/`apply_compiled_cgact`
  (`crates/yu-vm/src/vm/plan/apply/compiled.rs`) with runtime IR.
- **Asset Runtime**: immutable RGBA, dimensions, and load state keyed by content key and generation
  (`ResidentAssets` / `FrozenAsset` in `yu-gfx`); read, decode, and upload measured separately. `FILE`
  always publishes a new layer generation and resets required state; immutable decode results may be
  shared, writable layers never.
- **Surface Runtime**: one current logical version per layer (`FrozenSurface` / `FrozenVersion`);
  commands freeze inputs, parameters, and order and publish through `GfxState::update_surface` with
  `SurfaceEdit` (`crates/yu-gfx/src/state/cg.rs`, `crates/yu-gfx/src/state/cgact/update.rs`).
  Copy-on-write, immutable old versions, text/group dependencies, and synchronous reads share one
  ownership model. Physical materialization (CPU `Texture` vs GPU texture) is separate from logical
  publication; deferred versions with complete immutable dependencies are materialized on the GPU first
  when WGPU reads them, and CPU materialization is reserved for explicit CPU pixel reads, the `soft`
  reference path, and rare non-GPU-expressible cases.
- **GPU Renderer**: consumes frozen versions and ordered composite work — local invalidation, batched
  encoding, final composition, readback, and post-completion reclamation — while the frame builder
  still resolves non-command-time `image_log`/`copy_log` entries into `CompositorFrame` ops until
  zero-log-replay closeout (Ⅰ) finishes. Scene layer composition on `soft` (`draw_image`) runs the exact
  integer row kernels in `crates/yu-gfx/src/surface/engine_row.rs` (`UnmaskedRowStream`/`MaskedRowStream`);
  on `wgpu` (`ExactComposer` compute pass) it runs the qword kernels in
  `exact_qword_kernels.wgsl`/`exact_compose_tail.wgsl` (concatenated into `OUT_DIR/exact_compose.wgsl`).
  Both use `KernelBuild::Game` semantics, not the legacy CPU `RowKernel`
  (`crates/yu-gfx/src/surface/kernels/row_kernel.rs`), which remains for reference/tests only (and
  `engine_row_lib.wgsl`/`engine_row_dispatch.wgsl`, which are test-only row-vector reference WGSL). The
  independent CPU reference model lives in tests. Preparing GPU textures for unmaterialized `Deferred`
  frozen snapshots (`PixelStorage::Composite` and its `Patched` chains) belongs to that same WGPU
  exact-composition duty: materialize them on the GPU through `exact_compose_main`/`qw_body_step` (with
  non-blended `paint.wgsl` allowed only for `Paint` overwrite patches in their original logical order)
  and cache the result in `TargetSet` per frozen version. Never route `Deferred` layer blending through
  ordinary fixed-function `quad.wgsl` blending, never drop or reorder patches, and never trigger CPU
  `Composite::execute` merely to render — CPU materialization is for explicit CPU pixel reads and `soft`
  comparison only.

## 4. Execution queue

### Ⅰ · 0.474 correctness and logical single-authority / zero-log-replay closeout (implemented; final release replay in Ⅳ)

1. **Finish zero-log-replay retirement and GPU-first `Deferred` materialization**:
   - Command-time `image_log`/`copy_log` writes in real settings/menu/button/sprite replays are retired
     at the root by marking failed `asset_loader` lookups missing (`resident_asset` in
     `crates/yu-gfx/src/state/cg/assets.rs`), eliminating the missing-`FILE` → `COPY2` → `RECTPAINT3`/`SIZE2`
     log cascade. Residual command-time log writes in `title-config,menu-config,s139-sprites,hover-buttons`
     are `image_log = 4` (`rectpaint2`) and `copy_log = 1` (`screen_copy`) per scenario (down from
     10,888 / 5,567 / 6,959 / 5,567 and 14 / 10 / 10 / 10), all belonging to the single clear-only
     `ScreenSnapshot` `COPY2` contract; require this residual to stay monotonically non-increasing and
     never re-introduce log replay of `update_surface`-published edits. Never push already-published
     group or `RectPaint` history back into `image_log` for GPU replay.
   - Materialize unmaterialized `Deferred` frozen snapshots GPU-first on WGPU: `prepare_frozen` and
     `TextureCache::frozen_asset` produce GPU textures with `KernelBuild::Game` exact semantics
     (`Composite` layers via `exact_compose_main`, `Paint` patches via non-blended `paint.wgsl` interleaved
     in original order) and cache them in `TargetSet` keyed by frozen version, without unbounded per-layer
     full-screen scratch copies or per-frame recompute. This GPU materialization is part of eliminating
     duplicate CPU composition and does not violate logical single authority: CPU `FrozenSurface` and its
     `Deferred`/`Patched` representation remain the logical state and recovery fallback, explicit CPU
     pixel reads (`pixel`/`to_texture`, `CGINFO`, `SAVE` pixel extraction) still return identical pixels,
     and recoverability is preserved across frames and `SAVE`/`LOAD` (materialize before dependency
     invalidation if recoverability cannot be guaranteed). All 27 Switch DKSH stages stay manifest-exact
     (`UAM.md`, `crates/yu-render/src/wgpu/shader_specs.rs`).
   - Exit: C4/X5/X6, H1–H4, C1–C4, E1–E8 checks pass (C1–C4 and E1–E8 are defined in `RENDER-2.0.md` §5;
     the other labels are kept for compatibility with existing references), together with all of these
     self-contained gates:
     - Real settings, button, font, and save replays contain `0` `image_log`/`copy_log` entries for
       operations handled by `update_surface` or command-time freeze. Per-scenario command-time log-write
       counts for `title-config`/`s139-sprites`/`menu-config`/`hover-buttons` are recorded in §1 above and
       must stay monotonically non-increasing and never silently growing (current measured: `image_log` 4,
       `copy_log` 1 each from the single `ScreenSnapshot` `COPY2` chain, down from 10,888/5,567/6,959/5,567
       and 14/10/10/10), with zero unexplained pixel, state, or save/load diffs.
     - On the same frozen logical version (same `CopyId`), explicit CPU pixel reads
       (`FrozenSurface::pixel`/`to_texture`, `CGINFO` pixel queries, `SAVE` pixel extraction) and
       GPU-materialized textures agree byte-for-byte, verified by comparing GPU snapshot readback
       against `FrozenSurface::to_texture()` on identical frozen versions.
     - `capture` (136 non-ignored tests, run with `YU_REQUIRE_GPU=1` when claiming GPU coverage), the fixed
       10,000 matrix (`YU_MATRIX_TIER=fixed YU_MATRIX_GPU=1`, `unsupported=0`, `skipped=0` — noting
       `matrix/campaign.rs` only enables GPU comparison on non-`fixed` tiers, so GPU equivalence also
       requires `gpu_command_oracle` with `YU_REQUIRE_GPU=1` and a GPU-enabled non-`fixed` tier),
       `save_roundtrip`, and `resource_lifecycle` all pass, and C4 normal / `--unfused` / `--pump-cap`
       (and combined) stepwise replays agree.
     - In formal `--gpu` `euphoria-perf` replays (`RENDER-2.0.md` §7), CPU `Composite::execute` full-screen
       materializations triggered by render texture preparation equal `0` (measured by a temporary
       counter probe removed after measurement, or a reported `render_phases`/frame-stat counter;
       synchronous CPU pixel reads are the only permitted trigger outside `soft`). Report `max_ms`,
       `wall_max_ms`, `max_render_ms`, and `p99_ms` from the formal three-round protocol
       (`RENDER-2.0.md` §6) and reject changes that only shift work between `pump` and `render` without
       reducing total frame/wall work. The `≤30/25/35 ms` stage targets, `≥95%` native dynamic share
       target, `generic`/`unbound` = 0 requirement, and all C1–C4/E1–E8 pixel and random-test standards
       remain unchanged and unrelaxed.

### Ⅱ · Script and initialization performance (partially closed; measured hotspots closed)

Deepen AOT by measured corpus benefit, not raw block count:

1. **Button/path hotspots**: fuse `_inttostr`, decimal formatting, string concatenation, and layer-path
   normalization; intern strings/paths; prebind CG/CGACT parameters and source/target slots without
   breaking script text edits, error behavior, or LOAD recovery. Eliminate per-frame temporary strings
   and duplicate lookups.
   - Status on `f2d5763e`: `PathInterner` (`crates/yu-gfx/src/path.rs`, `PATH_INTERN_LIMIT = 4096`,
     `IDNO`/trailing-slash bypass tested in `crates/yu-gfx/tests/path.rs`), zero-allocation
     `normalize_into` (`SmallVec<[u8; 64]>`) used on `CG`/`CGINFO` paths, and `StrPart` concatenation
     via `push_i64_decimal` (`crates/yu-vm/src/vm/plan/expr/eval.rs`) are in place. Prebound `Plan::Cg`/
     `Plan::CgAct` reuse argument scratch and string buffers (`eval_compiled_cg_arg_into` in
     `crates/yu-vm/src/vm/plan/apply/compiled.rs`, parity tested by `cgact_prebound_parity.rs`). The
     dominant remaining string-array loop hot spot found by sampling was `VARINFO SEARCH` linear
     `memcmp` (401-element string array searched >200,000 times per `title-config` replay from
     `start=0`); closed by slot-write-sequence result caching in `search_1d_str`
     (`crates/yu-model/src/value/search.rs`, `VarSlot::write_seq`, commit `a6862f3a`, tested by
     `crates/yu-model/tests/value/search_cache.rs`).
2. **Initialization and resources**: build-time scene resource sets and first-use order, pre-read and
   pre-decode before first use, time/byte-budgeted GPU upload, lightweight empty/solid representations,
   batched CGEND, and local invalidation. (In-chain inline dispatch for pure INFO queries, break/continue,
   `FONTINFO`/`MATH`, and graphics-domain commands such as `CGEND` is already implemented in
   `crates/yu-vm/src/vm/plan/aot/native.rs`; measure what remains on the current tree.)
3. **Complete native control flow inside emitted blocks**: `Plan::Gosub`/`Plan::Return` are already
   lowered to `Sink::Call`/`Sink::Return` (`crates/yu-vm/src/vm/plan/aot/lower.rs`) with local-return
   site linking (`generate.rs`, `control_flow.rs`, `emit_links.rs`), and `LOOPBREAK`/`LOOPCONTINUE`/
   `IFBREAK`/`IFCONTINUE` currently run via the inline bound-runtime path in `native.rs` rather than as
   dedicated `Sink` variants. Remaining native-block lowering work: loop break/continue depth snapshots
   directly in block code where profitable, `GO` label depth, induction variables and cross-fragment
   forwarding/CSE/DCE. Keep `LOOP` limits (`-1` infinite, `0` skip, `≤-2` once, `canonical_loop_limit`
   in `crates/yu-vm/src/vm/frames.rs`) and numeric rules exact per
   [`§6`](reverse/05-main-loop-and-flow-vm.md#6-control-flow-and-task-scheduler-s-u-p) and
   [`§15.3.1`](reverse/06-expression-evaluator.md#1531-aot-numeric-and-nesting-boundaries-s-u-c-p).
   Materialize before merges, aliases,
   exceptions, yields, saves, and host barriers. Loop rules and `IFBREAK`/`LOOPBREAK`/`GO`/`GOSUB`
   depth behavior are pinned by `flow_command_vectors` (`crates/yu-vm/tests/vm/handlers/if_break.rs`),
   `loop_limit_below_minus_one_runs_once_like_the_0474_loopend` (`crates/yu-vm/tests/vm/plan_ops.rs`),
   and `scalar_forwarding.rs`/`aot_rows.rs`; constant/forwarding/DCE exists in `IntExpr`/`DirectExpr` and
   `BlockValues` (`crates/yu-vm/src/vm/plan/aot/block_values.rs`). Remaining optional depth-snapshot
   lowering directly into emitted block code is deferred unless profiled profitable.
4. **System variables and boundaries**: preserve the 24 dedicated stores and 51 generic input-counter
   rules of [`§15.4`](reverse/17-sysvars-dialog-window.md#154-system-variable-root-writes-24-dedicated-stores-s-u-c)–
   [`§15.4.1`](reverse/17-sysvars-dialog-window.md#1541-generic-input-counter-writes-51-roots-s-u-c)
   (no window/menu side effects, state-dependent counter
   write
   rule, no input injection). Integer wrap, `INT64_MIN / -1`, and NaN/Inf conversion follow §15.3.1.
   Variable LOAD bypasses LET side-effect dispatch; image LOAD rebuilds only `w/h`/pixels with default
   image state ([`§9.1`](reverse/13-save-and-snapshots.md#91-load-restores-one-variable-or-one-layer-image-s-u-c)).
   Verified by `let_command_vectors_*` (`crates/yu-model/tests/input/frame_counter.rs`),
   `load_command_vectors_*` and `load_image_layer_matches_0474_vectors`
   (`crates/yu-gfx/tests/state/load_image.rs`), and numeric vectors `p3_eval_tag.rs` plus
   `int_compound_div_and_rem_by_zero_keep_the_value` / `trunc_f64_to_i64_follows_the_x87_integer_indefinite_rule`
   (`crates/yu-model/tests/value/`).
5. **Cross-instruction constants**: constant pool, further string folding, borrowing, path/number
   concatenation, integer constant propagation, and dead-write elimination on top of existing
   lowering (`IntExpr`/`DirectExpr` and `push_i64_decimal` already provide basic constant/int-to-string
   lowering in `yu-vm/src/vm/plan`). Remove dispatch and variable accesses replaced by native code;
   keep no duplicate shadow counters (`command_hits` must stay exact; `perf/exec.rs` checks
   `sum(opcode_hits) == logical_commands` and flags a critical finding on mismatch).

Exit of Ⅱ: stepwise diff of normal/unfused/capped combinations (C4/X5) passes; native dynamic share,
direct/indirect dispatch, VM overhead, string/path allocations, decode/upload, frame distributions,
code size, and AOT generation time are reported; stage targets or justified trade-offs are shown
without moving the bottleneck.

### Ⅲ · Resource and long-tail closeout on the unified architecture

| Work item | Completion condition |
| --- | --- |
| R1/R4/R5 | Implemented and verified in the unified version pipeline: dynamic text/style rewrites and group/screen freeze order (`crates/yu-engine/tests/capture/matrix/text.rs` `plain_text_rewrites_on_copy_source`, `text_surfaces_freeze_in_group_and_screen_order`; `crates/yu-gfx/tests/state/ea_lifecycle.rs`), mask transitions (`crates/yu-engine/tests/capture/masked_transition.rs`, `crates/yu-render/tests/wgpu/warm_budget.rs` `copy_keeps_group_pixels_after_group_is_redrawn`), failure retry and late missing-asset recovery (`crates/yu-engine/tests/capture/prefetch_retry.rs`, `prefetch_miss.rs` `missing_failure_recovers_*` and `prefetch_budget_drops_results_but_sync_path_still_works`), same-name rebuild and ownership (`soak.rs` `persistent_reader_across_rebuilds`, `task/profile.rs` `same_id_rebuild_starts_at_new_entry_after_taskend`, `size4.rs` `create_image_rebuilds_snapshot_readers_after_pruning_old_layers`), and pool reuse only after GPU completion (`crates/yu-render/tests/wgpu/recycled_copy.rs` `recycled_copy_clears_uncovered_pixels`, `soak.rs` retirement checks). Budget-eviction / low-memory recovery is covered by `prefetch_miss.rs` `cache_budget_evicts_only_unreferenced` and `live_assets_survive_budget_eviction`. |
| L0–L3 / Asset | Two 20-round `resource_lifecycle` groups pass on `f2d5763e` (`settings_cycles`, `save_load_gallery_cycles`, `boot_parity` both pass; exit medians rounds 6–10 vs 16–20 `textures` 160→160 and 218→218, `owners` 74→74 and 97→97, `frozen` 45→45 and 48→48, `bytes` unchanged). Generations are traced through `ResidentAssets`/`FrozenVersion` and `TextureCache` generation checks (`ensure_asset`); GPU completion precedes pooling and in-flight retirement checks pass in `soak.rs` (`t.frozen_versions == t.registered_versions == alive` every frame). |
| A1/A2/A3/A6/A7 | Implemented where measured benefit justified: hot-edge native-chain linking (`emit_links.rs`, `chain.rs` `Chain::step` with guard accounting; AOT profile counters `native_direct`/`native_indirect`/`native_guards`), loop/array scan fusion and induction-variable forwarding (`aot_scan.rs`, `scalar_forwarding.rs`), versioned/ABI-checked portable IR archive (`crates/yu-vm/src/vm/plan/archive.rs` with ABI, `sha256_hex`, fingerprint and window-count checks on `chain::load`), and prebound CG/CGACT tables (`apply_compiled_cg`, `apply_compiled_cgact`, `prebound.rs`). Normal Switch path has `generic`/`unbound`/`lowered` = 0 (verified by C4 and Switch cross-build). |
| Q1–Q6 | Completed (G053a–G053g: per-state `GfxConfig::compact_image_log`, three-state `ShiftEnd` without `usize::MAX` sentinel, warm time/byte upload budgets with off/default/saturated/over-budget tests in `crates/yu-render/tests/wgpu/warm_budget.rs`, LINT/LINT2 scalar vs numbered parity in `numbered_cg.rs`, no production Debug-string dispatch, `screen_snapshot_requests` naming). |

### Ⅳ · E1–E8 / S1 release acceptance

Run the full support matrix, conditional exhaustive search, property tests, fixed 10,000, new reserved
exploration intervals, permanent regression cases, long sequences, and long resource stress. Manually
approve real keyframes and verify default/AOT builds and Switch hardware per S1. All hard gates in
`RENDER-2.0.md` must pass; reopen each remaining gap individually.

Current coverage on `f2d5763e`:

- C1–C3 / H1–H4 / X2–X5: `capture` (136 non-ignored tests with `YU_REQUIRE_GPU=1` and default),
  `gpu_command_oracle`, `save_roundtrip` (1024×768 DNO + 112×84 BGRA `SLTEMP` pixel checks), and
  `resource_lifecycle` all pass. E5/E6 source pairs/triples and alpha/boundary coverage:
  `matrix::combos::all_ordered_pairs_and_triples` (plus GPU variant), `matrix/exhaustive.rs`,
  `clipped_rectangles_and_channel_extremes`, `layer_alpha_boundaries`.
- E1/E2/E8: `fixed` 10,000 every commit (`unsupported=0 skipped=0`), non-`fixed` `quick` GPU matrix,
  `replay_seed=42`, ledger reservation (`reserve` in `crates/yu-engine/tests/capture/matrix/campaign.rs`
  with non-overlapping intervals tested by `campaigns_never_reassign_reserved_seeds`). Final-tree
  `incremental` (50,000 new reserved seeds), `release` random tier, E7 `matrix::soak::continuous`, and
  S1 clean-checkout default/AOT package and same-package replay checks run after code freeze (see the
  final round report; ledger `status` and package SHA-256s recorded there). Fixed-clock keyframe PNGs
  are produced by `euphoria-perf --shots --clock 12:34:20`; formal human approval of baselines and
  Switch hardware acceptance remain hardware/reviewer steps outside this environment.

## 5. Per-round protocol

1. Verify `git status --short --branch`, current commits and diffs, and `origin/main`. Pick one
   verifiable slice of the active milestone and implement it; do not spend whole rounds on
   documentation-only churn.
2. Correctness migrations update targeted tests, independent models, generators, and reducers together.
   Every commit runs fixed 10,000 cases; every migration round runs at least 50,000 newly reserved seeds.
   Re-run only affected expensive checks. Real commands must execute the new path — skipped/unsupported
   cases count as errors, never silent passes.
3. Commit each item independently and push `origin/main` only when authorized by the task; protect
   concurrent edits and the index. Keys, game assets, raw traces, screenshots, archives, and NSPs stay
   local; releases and tags require separate authorization.
4. Keep documents current: retain design, gates, current measured status (with commit reference and
   measurement date), open gaps, and next entry points. Put completed per-round narratives in git commit
   messages, not in these documents. When new evidence overturns an assumption, update the relevant
   volume in `docs/reverse/` (indexed by `RE-EUPHORIA.md`) and this file before changing code.
