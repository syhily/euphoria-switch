# Shader Pipeline Plan

Design record for the shader **pipeline plan**: one declarative description of every shader program and
pipeline stage variant the renderer can request, consumed by all four offline shader compilers (Switch DKSH,
macOS Metallib, Windows DXIL, Vulkan SPIR-V), by the runtime `PipelineCache`, and by a host-side validator
that needs no GPU. The idea is borrowed from upstream `yuris-kernel` `v2-rewrite`
(`crates/yu-render/wgpu/src/pipeline_plan.rs`); the hand-written JSON serializer and string enums of that
implementation are deliberately not copied.

## Status

- Phase 1 is implemented: `yu-shader` owns the WGSL assets, the layouts and the plan (`yu_shader::plan`);
  every offline tool iterates the plan; the desktop runtime loads
  precompiled stages per program through `GpuContext::create_program_shader_module`; every packaging script runs
  `shader-plan --verify`; `crates/yu-render/tests/pipeline_plan.rs` validates the plan on every host.
- The 35 deko3d GLSL keys of the Switch pack verified on hardware are byte-identical before and after the change.
  A program added later (`glyph mask`, two bind groups) is registered in the plan and ships in every pack; its
  fragment stage is the only new key.
- Phase 2 is implemented: `PipelineCache::new` builds a `BTreeMap<Program, ProgramResources>` (shader module, one
  bind group layout per group, one pipeline layout) from `plan::programs()`; every render pipeline is a `RenderKey`
  (`Quad(mode, pixel_alpha)`, `ConstantBlend`, `Glyph { over, mask }`, `Paint { alpha_only }`, `Program(p)`) built
  by one `build_render` whose entry names and override constants come from `plan::render_stage`. The hand-written
  `PipelineResources`, the `build_*` functions, the ten `ensure_*_pipeline` functions, the duplicated vertex layout,
  `ParamKind` and `ScaleVariant` are gone; `GpuContext::create_shader_module(label, wgsl)` and the transitional
  `wgpu::shaders` / `wgpu::layout_entries` re-exports were removed, callers name the `Program`.
- Phase 3 is implemented: MSL, HLSL and SPIR-V generation live in `yu_shader::backend::{msl, hlsl, spirv}` and are
  shared by `shader-plan --check` and the `shader-pack` bin. The three per-platform tool crates
  (`macos/tools/metallib-pack`, `windows/tools/dxil-pack`, `linux/tools/spv-pack`) and the `shader-dksh` bin were
  folded into one `shader-pack <dksh|msl|hlsl|spv> <out-dir>` bin; `shader-plan` and `shader-pack` are bins of
  `yu-shader` behind its `codegen` feature, so `yu-render` holds runtime code only.

## Why

Before this change the program inventory was hand-maintained in eight places that evolved independently:

| Place | Held | Problem |
| --- | --- | --- |
| `crates/yu-render/src/wgpu/shader_specs.rs` | 13 programs, layouts (shared through `layout_entries`), stages, constants | only fed `shader-dksh` |
| `pipelines/build/resources.rs`, `pipelines/build/resources/paint_families.rs` | the same programs at runtime, seven near-identical `build_*` functions, 27-field `PipelineResources`, 30-field `PipelineCache` | shader source and entry mirrored by hand; the vertex layout was duplicated twice in `pipelines/layout.rs` |
| `crates/yu-render/src/precompiled.rs` | `fnv1a(wgsl)` stems, `label.contains("quad")`, the `"SRC_MODE"` literal, `QUAD_SRC_MODES` | string sniffing |
| `macos/tools/metallib-pack/src/main.rs` | 10 programs, a `bg_for(label)` copy of the layouts, a vertex layout copy, `for src_mode in 0u32..13` | drifted |
| `windows/tools/dxil-pack/src/main.rs` | 11 programs, the same three copies, `0u32..13` | drifted |
| `linux/tools/spv-pack/src/main.rs` | 10 programs, `0u32..13` | drifted |
| `tools/build/build-windows.sh` (embedded Python) | 10 file names, `range(13)`, entry names | a fourth inventory |
| `tools/build/build-linux.sh` (embedded Python) | file-count check only | could not see the gap either |

Two defects had already shipped from that drift:

- `QUAD_SRC_MODES` is `[0, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]`, but both desktop packs emitted
  `0..=12`: `_src13` (constant blend) and `_src14` (glyph) were never precompiled on macOS/Windows and fell
  back to runtime WGSL compilation through `remap_module`, while `_src2` was compiled, shipped and never
  requested. The Python coverage check used `range(13)` too, so it could not see the gap.
- `metallib-pack` omitted `present`.

The two key schemes stay as they are: DKSH is content-addressed on the generated GLSL
(`sha256(glsl)`, recomputed by the deko3d HAL at pipeline creation), the desktop packs are content-addressed
on the WGSL input (`fnv1a(wgsl)` plus a `_src{N}` suffix). The plan does not change either key; it makes the
enumeration that feeds them single-sourced and verifiable.

## Goals and non-goals

- One plan is the only enumeration of programs, stage variants and override constants. Every offline tool and
  the runtime `PipelineCache` consume it; nothing mirrors it by hand.
- Host-side validation without a GPU: naga IR validity, every `@binding` used by an entry is declared in the
  program layout with a compatible type, every constant is a declared `override`, entry stages match, code
  generation for SPIR-V, MSL, HLSL and GLSL, pack coverage, and the Switch budget class per program.
- `plan_hash` is the single fingerprint of the shader set a build ships; it is written into every manifest
  and logged at startup, and a mismatch with an embedded pack is a warning.
- Not changed: the deko3d HAL lookup (`build_stage` → `sha256(glsl)` → embedded DKSH), the on-disk stem
  format of the desktop packs, and the native compiler steps (`xcrun metal` on macOS, the Docker `dxc` step for
  DXIL).
- No hand-written serializer. The plan is typed Rust; the only persisted artifacts are the manifest rows the
  tools already write plus one header line.

## Layout

The plan must reference the WGSL sources, which lived in `yu-render`. Letting the desktop tools depend on
`yu-render` would pull wgpu, `yu-gfx`, `yu-font` and `yu-vfs` into the macOS/Windows tool builds, so the
shader assets and the layout types move down to `yu-shader` (workspace layer 0, already depending on `naga`,
`sha2` and `wgpu-types`):

```text
crates/yu-shader/
  shaders/*.wgsl       moved from crates/yu-render/src/wgpu/shaders/ (exact compose = head + qword + tail)
  src/shaders.rs       pub const QUAD/PAINT/... and exact_compose_wgsl()
  src/layouts.rs       the BindGroupLayoutEntry builders moved from yu-render/wgpu/layout_entries.rs
  src/layouts.rs      the BindGroupLayoutEntry builders and VERTEX_ATTRIBUTES / VERTEX_STRIDE (the one vertex layout)
  src/pack.rs          the .entries and manifest.tsv formats (parse_entries, entries_text, manifest_text)
  src/plan.rs          the plan model, enumeration, plan_hash, stems, render_stage, ProgramSpec::layout
  src/plan/deko3d.rs   deko3d_glsl and deko3d_pack (the HAL-order enumeration every DKSH consumer shares)
  src/plan/validate.rs  structural checks and four-backend code generation per stage
  src/backend.rs       Target, Layout, constants, check_codegen dispatching to the writers below
  src/backend/glsl.rs  write() (overrides, shared-image split, GLSL emission, sampling tracking) with
                       glsl/bindings.rs (slots, binding map) and glsl/shadows.rs (deko3d text fixups)
  src/backend/         msl.rs (entry-point resources, vertex mappings, write), msl/constants.rs (hide_unused
                       IR pass), hlsl.rs (wgpu-hal DX12 binding map, write), spirv.rs (binding map, write)
  bin/shader_plan.rs   --print / --check / --verify <dir> --target {dksh,metallib,dxil,spv,all}
  bin/shader_pack/     main.rs (<dksh|msl|hlsl|spv> <out-dir>, shared pack skeleton), dksh.rs (devkitPro uam,
                       DKSH header parsing, budgets, manifest.tsv), msl.rs, hlsl.rs, spv.rs

crates/yu-render/
  wgpu/pipelines.rs    PipelineCache: ProgramResources from the plan (base module plus the precompiled
                       stage modules), RenderKey, the bind-group caches
  wgpu/pipelines/      blend.rs (fixed-function blend policy), bind_groups.rs (quad texture and glyph tint
                       groups), build.rs (prewarm and the one build_render with the precompiled→WGSL retry),
                       per-program param groups (paint, scale, composite, lerp, transform, param_groups)
  wgpu/device/         context.rs (device, adapter, error scopes, ProgramModules) and code.rs
  wgpu/resources.rs    GpuResources: the device context, pipeline cache, GPU texture cache, targets and
                       layer surfaces that every frame phase borrows
  wgpu/frame/          the frame plan builders (build/, text/, prepare_frozen/, content.rs) with
                       frame/passes/ (the plan model and Planner); yu_shader::plan stays the shader plan
  tests/pipeline_plan.rs
```

## Model

The plan is split in two because the offline compilers only need the **shader stage matrix**; blend factors,
write masks and primitive state are fixed-function and never enter a compiled shader. The fixed-function
matrix (`quad_mode` behind `blend_state` and `src_mode`, `quad_blend_key`, glyph and constant blend states) is
renderer policy and stays in `yu-render` (`wgpu/pipelines/blend.rs`); `PipelineCache` joins the two.

```rust
pub enum Program { Quad, Paint, Lerp, Merge, Composite, Transform, Resample, Transition, ScalePsB, ScalePsA, Present, ExactCompose }

pub enum Budget { General, ExactCompose }   // thresholds live in one table in plan.rs

pub struct StageVariant {
    pub program: Program,
    pub stage: naga::ShaderStage,
    pub entry: &'static str,
    pub constants: &'static [(&'static str, f64)],
    pub budget: Budget,
}

pub fn programs() -> &'static [ProgramSpec];   // wgsl, groups() from layouts, vertex_buffers flag
pub fn stages() -> Vec<StageVariant>;          // the one enumeration, deterministic order
pub fn plan_hash() -> &'static str;            // sha256 over (program, wgsl sha256, layouts, stage, entry, constants)
impl StageVariant { pub fn desktop_stem(&self) -> String }   // fnv1a(wgsl) + optional "_src{N}"
pub fn deko3d_glsl(v: &StageVariant, sampling: &mut glsl::Sampling) -> Result<glsl::Source, String>;
pub fn validate(v: &StageVariant, targets: &[Target]) -> Result<(), Vec<String>>;
```

`stages()` enumerates in the same order `collect_program_stages` used (quad over `QUAD_SRC_MODES`, then the
`render_program` list, then the six exact compose entries), so the 35 GLSL keys of the Switch pack are
unchanged and the pack verified on hardware keeps working.

Because every pipeline's `(module, entry, constants)` comes from a `stages()` row, "compiled stages ⊇ stages
the runtime can request" holds by construction; `prewarm` and the `ensure_*` paths consult the plan instead
of carrying their own constants.

### Raster fast path

`raster_simple_layers` (on for Switch, off on desktops) routes a layer draw to hardware blending when
`blend == Normal && !transition_mask` (`frame/passes/planner/draw.rs`). `pixel_alpha` is not part of that test, so
layers with pixel alpha take the fast path too: without pixel alpha the constant-colour blend is the CPU alpha
formula; with pixel alpha the hardware blend rounds differently. `tests/wgpu/raster_simple.rs` pins both the
tolerance (`raster_simple_layers_match_exact_output_within_rounding`: at most 2 RGB steps over four stacked layers,
1 alpha step on pixels an alpha-aware layer leaves uncovered) and the fallback
(`raster_routing_backs_off_when_the_frame_reads_the_screen`: frames that read the screen take the exact path).

The quad `SRC_MODE` branches in `quad.wgsl`, the `quad_mode()` table in `wgpu/pipelines/blend.rs` and the
`ExactKernel` set are three landing points of one blend semantics. `tests/wgpu/pipelines.rs` guards that the
table routes exactly `QUAD_SRC_MODES` (plus `CONSTANT_SRC_MODE` and `GLYPH_SRC_MODE`, which have their own draw
kinds), and the `exact_composite_test` cases guard the kernels against the soft compositor.

## Phases

### Phase 1 — the plan is the only enumeration (no runtime behaviour change)

1. Move the 15 `.wgsl` files and the layout builders into `yu-shader`; `yu-render::wgpu::shaders` and
   `layout_entries` become explicit re-exports; `yu-render/build.rs` (which only concatenated the exact compose
   parts) is deleted in favour of `concat!`.
2. `plan.rs` with the model above; `deko3d_glsl` wraps `backend::glsl::write` with the layout slots and
   binding map of the program.
3. `backend.rs` with `write_spirv`, `write_msl`, `write_hlsl` behind the `codegen-check` feature
   (`spv-out`, `msl-out`, `hlsl-out`; renamed `codegen` in Phase 3). `yu-render` exposes it through its
   dev-dependencies (so the host test always has it); Switch builds do not enable it and do not gain the extra
   naga backends.
4. `shader-dksh` iterates `stages()` (Phase 3 folds it into `shader-pack dksh`); the `"exact compose"` name
   comparison becomes `Budget::ExactCompose`;
   `manifest.tsv` starts with `# plan=<hash> naga=<version> stages=<n>`.
5. `metallib-pack` and `dxil-pack` depend on `yu-shader` by path and iterate the plan. Their layout copies,
   vertex copies, `fnv1a_hex`, program lists, `0..13` loops and `#[test]`s inside `src/main.rs` are removed;
   the Metal-specific `hide_unused_constants` IR pass stays in the tool for this phase (Phase 3 moves it into
   `yu-shader::backend` and folds the tools into `shader-pack`).
6. `precompiled.rs` loads stems from `desktop_stem` per program, `remap_module` keys on
   `(module, entry, constants)` instead of the `"SRC_MODE"` literal, every miss is listed in one
   `log::warn!` per program, and a `plan` header in `.entries` that differs from `plan_hash()` is reported.
7. `shader-plan` prints the matrix (`--print`) and verifies a pack directory against the current plan
   (`--verify <dir> --target <t> [--expect-entries|--expect-binaries]`). `build-switch.sh` and
   `build-macos.sh` call it after their packs; `build-windows.sh` replaces the Python heredoc with it.
8. `tests/pipeline_plan.rs` (every host, no GPU): enumeration is deterministic and free of duplicate
   `(program, stage, entry, constants)`; bindings used by each entry are declared with compatible types;
   constants are declared overrides and finite; entries exist with the declared stage; four-backend code
   generation succeeds; the quad program built in HAL order (VS then FS sharing one `glsl::Sampling`) yields
   the same keys as `stages()`.

### Phase 2 — `PipelineCache` consumes the plan

`PipelineCache::new` builds a `BTreeMap<Program, ProgramResources>` from `programs()` (`Present` and
`ExactCompose` stay with the window presenter and the exact composer, which own their own device objects);
`PipelineResources`, `paint_families.rs` and the duplicated vertex layouts went away. The per-program
`ensure_*_pipeline` / `*_pipeline()` pairs were replaced by one `ensure_render(ctx, key)` / `render(key)` pair
keyed on `RenderKey`, so `render/encode` switches pipelines on the typed key instead of a `u8` kind. wgpu pools
bind group layouts by entries, so the glyph-mask pipeline layout shares the quad group-0 layout object with the
quad bind groups even though each program builds its own layouts.

### Phase 3 — shared code generation

The MSL, HLSL and SPIR-V writers moved into `yu_shader::backend` (`msl::write` applies the `hide_unused`
constants pass, the per-entry-point resource map and the vertex attribute mappings; `hlsl::write` builds the
wgpu-hal DX12 binding map; `spirv::write` renumbers bindings per descriptor set). `plan::validate` and the
`shader-pack` bin call the same functions, so host validation generates the sources that ship. Everything that
only needs `yu-shader` lives there: the three tool crates and the `shader-dksh` bin became the
`shader-pack <dksh|msl|hlsl|spv> <out-dir>` bin (`src/bin/shader_pack/`, one module per target) next to
`shader-plan`, both behind the `codegen` feature (the former `codegen-check`); the packaging scripts and CI call
`cargo run -p yu-shader --features codegen --bin …`, so the devkitPro image no longer builds wgpu and
`yu-render` to produce the DKSH pack. `plan::deko3d_pack()` enumerates the DKSH stages in HAL order for
`--print`, `--verify --target dksh` and `shader-pack dksh`.

## Implementation notes

- `create_shader_module(label, wgsl)` must compare WGSL **content**, not pointers: `const` strings are inlined
  into every crate that uses them, so `yu_shader::shaders::LERP` and a re-export of it have different addresses.
  The pointer variant silently routed every runtime-created module to the unplanned fallback during development.
- `.entries` files start with `# plan=<hash>` and list `entry wg_x wg_y wg_z` rows; the runtime parser skips
  `#` lines and reports a header that differs from the running `plan_hash()`. `manifest.tsv` starts with the same
  header and lists `key\tname\tprogram\tentry`; `switch/build.rs` reads the first two columns.
- `shader-pack msl` runs `xcrun metal`/`metallib`; the Metal `hide_unused` constants pass, the MSL entry-point
  resource map and the vertex attribute mappings live in `yu_shader::backend::msl`, and their unit tests in
  `yu-shader/tests/backend.rs` (`yu-shader` dev-depends on itself with `codegen-msl` so the tests compile the
  writers). The HLSL binding map follows wgpu-hal DX12: every bind group shares `space 0` with cbv/srv/uav
  counters continuing across groups, samplers live in `space 255` with per-group indices, and the sampler index
  buffer takes the next `srv` register.
- `plan::deko3d_pack()` mirrors the deko3d HAL: every render pipeline starts from a fresh `glsl::Sampling` and
  builds its vertex stage before its fragment stage with that one sampling. `shader-plan --print`,
  `--verify --target dksh` and `shader-pack dksh` share the enumeration, and `quad_hal_order_keys_match_the_plan`
  pins that the HAL order yields the same keys as a fresh sampling per stage.

## Verification

- Phase 1 keeps behaviour: `bash tools/rust-lints.sh all`, `cargo test --workspace --tests --locked
  --no-fail-fast`; `shader-plan --print` lists exactly the GLSL keys of the previous `manifest.tsv`.
- `YU_REQUIRE_GPU=1 bash tools/run-tests.sh gpu`; the `pipelines`, `raster_simple` and `exact_composite_test`
  targets are the ones to watch.
- macOS: `cargo run -p yu-shader --features codegen --bin shader-pack -- msl <dir>` writes the pack, then
  `shader-plan --verify <dir> --target metallib --expect-binaries` checks it; `build-macos.sh` produces `_src13`,
  `_src14` and `present` entries in `Resources/metallib`, and the startup log reports
  `precompiled set plan=… missing=0`.
- Windows: `shader-pack hlsl <dir>` writes the HLSL sources and `build-list.txt` for the Docker `dxc` step;
  `shader-plan --verify` replaces the Python check; two more DXIL modules (the quad `_src13`/`_src14` variants)
  and no `_src2`.
- Switch: `build-switch.sh` runs `shader-plan --verify target/switch-gpu-shaders`; the on-device `gpu-check`
  self-check still reports `PASS wgpu scene vectors` (keys unchanged).

## Decisions

- WGSL assets live in `yu-shader`; the alternative (tools depending on `yu-render`) was rejected for build
  weight.
- A precompiled miss on desktop stays a fallback to runtime compilation, now logged once per program with the
  missing `(entry, constants)` list; the Switch path is precompiled-only as before.
- `plan_hash` covers content (program name, WGSL digest, layouts, stage, entry, constants) and not the naga
  version; the naga version is recorded separately in manifest headers for provenance.

## Organization review

Rule (also in `AGENTS.md`, "Layering"): each item lives in the lowest crate and module that satisfies its
imports, and each kind of artifact has one home. The findings below are every place `yu-shader` and
`yu-render` broke that rule when the review ran; the order is the order to fix them in.

### `yu-shader`

| Id | Finding | Fix |
| --- | --- | --- |
| S1 (done) | GLSL generation was not shaped like the other backends: `--check` called `lib.rs::write_glsl`, the deko3d path went through `pipeline::build_stage`, and the text fixups sat in `lib.rs` and `shadows.rs` | `backend/glsl.rs` holds the one `write()` with `backend/glsl/{bindings,shadows}.rs`; the HAL, `plan::deko3d_glsl` and `check_codegen(Glsl)` all call it |
| S2 (done) | `pipeline` was the deko3d GLSL generator under a name that suggested layouts | folded into `backend::glsl`; the HAL imports `yu_shader::backend::glsl` |
| S3 (done) | The vertex layout was written three times (`Vertex`, `pipelines/layout.rs`, `backend/msl.rs`) | `yu_shader::layouts::VERTEX_ATTRIBUTES` and `VERTEX_STRIDE` are the one source; `tests/pipeline_plan.rs` pins them to `Vertex` |
| S4 (done) | `check_codegen` carried seven arguments and a `cfg_attr(unused_variables)` patch | `backend::Layout { groups, vertex_buffers }` from `ProgramSpec::layout()`; the writers and `check_codegen` take `&Layout` |
| S7 (done) | `.entries` and `manifest.tsv` were parsed in three places | `yu_shader::pack` parses and formats both files; `shader-plan` and `yu-render::precompiled` use it. `switch/build.rs` keeps reading the first two manifest columns itself: its build script has no `yu-shader` build-dependency, and adding one would compile naga on the host during the Switch build |
| S5 (done) | `desktop_stem` embeds the quad `_src{N}` rule and the quad mode count is written as `14` three times | `StageVariant::desktop_stem()` next to the variant type; `QUAD_SRC_MODE_COUNT` is the one length behind `QUAD_SRC_MODES`, `quad_constants` and `QUAD_CONSTANTS` |
| S6 (done) | `shader-plan --target glsl` and `--target dksh` were two names for one target | the CLI accepts `dksh` only |

### `yu-render`

| Id | Finding | Fix |
| --- | --- | --- |
| R1 (done) | `WgpuRenderer` is a 30-field borrow bag: nine environment structs (`TexturePassEnv` 25 fields, `CopyInput` 19, `TextPassInput` 18, `PlanInput` 18, ...) peel the same resources off it every frame | `WgpuRenderer.gpu: GpuResources { ctx, pipelines, gpu_textures, targets, surfaces }` (`wgpu/resources.rs`); `PlanInput` and `prepare_frozen` take `&mut GpuResources` and destructure it once, so the frame-internal environment structs receive the five reborrows from one place; `FrozenPrepareCaches` is gone and the public `gpu_textures`/`targets` fields became accessors. Grouping the three readback caches or the two text upload caches would add a level of indirection without removing any environment field, so they stay as they are |
| R3 (done) | Precompiled stages are attached by rewriting descriptors: a global `precompiled_modules` registry, `with_remap_render` swapping modules by `(module, entry, constants)` scan, then a `precompiled_disabled` fallback; `precompiled::Format` mirrors `backend::Target` | `ProgramResources` owns `ProgramModules { base, stages }` (stage modules found by variant identity; `StageVariant` cannot be `Ord` because of its `f64` slice) and `build_render` picks the stage's module; the precompiled→WGSL retry is `GpuContext::retry_without_precompiled`, shared by render, compute and present; `device/context.rs` keeps device, adapter and error scopes only; `Format` became `backend::Target` |
| R2 (done) | Three "plans": `wgpu::plan` (frame plan builders), `wgpu::passes` (the frame plan model and `Planner`), `yu_shader::plan` | `wgpu::frame/` holds the builders with `frame/passes/` under it; `yu_shader::plan` is the only `plan` module |
| R4 (done) | `pipelines.rs` mixes fixed-function blend policy with `PipelineCache`, `RenderKey` and tint groups; `ensure_bind_group` lives in `paint.rs`; `ParamGroupCache` wraps `BoundedGroupCache` without adding anything | `pipelines/blend.rs` (policy), `pipelines/bind_groups.rs` (texture and tint groups), `PipelineCache.param_groups` is a `BoundedGroupCache<ParamKey>`; per-program files keep their param groups |
| R5 (done) | `AuxPipeline` is a runtime alias of the single-variant `Program`s | `DrawKind::Aux { bind_index, program: Program }` |
| R7 (done) | `device::code::TARGET` reports every pipeline, bind group and target failure | `PIPELINE` for pipeline creation, lookup and precompiled failures; `BIND_GROUP` for bind group creation and lookup; `TARGET` for render targets and textures; the two readback map failures use the existing `READBACK` |
| R8 (done) | Five files exceed 450 lines (`device/context.rs`, `exact_compose.rs`, `exact_compose/sequence.rs`, `plan/prepare_frozen.rs`, `render/encode/pass.rs`) | R3 shrank `context.rs`; `frame/prepare_frozen/composite.rs` holds the GPU composite build, `render/encode/pass/exact.rs` the exact draw run and `exact_compose/sequence/rect.rs` the rectangle algebra; `exact_compose.rs` sits at 451 lines |

`core::exact::ExactKernel` mirrors `EXACT_COMPOSE_ENTRIES` across crates on purpose (`core` stays free of
GPU crates) and `tests/pipeline_plan.rs` guards it.

### Order

1. S1-S4, S6 and S7 (done): no behaviour change; `shader-plan --print` and the three desktop packs stayed
   byte-identical, and a fake `uam` showed the DKSH manifest path still writes 36 rows with the same key set.
2. R3, R4, R2 and R5 (done): covered by the Metal GPU tests with a real metallib pack; the frame builders
   moved under `wgpu/frame/` without a behaviour change.
3. R1 (done): one mechanical pass introducing `GpuResources`.
4. S5, R7 and R8 (done): no behaviour change; `shader-plan --check` still validates the same
   56 stages and plan hash, and the metallib pack built before the change still verifies.
