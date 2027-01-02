# GPU Surface Model Migration: Research and Decision

## 1. Executive Summary

### Decision

**Recommended: Route C, migrating to a command-time GPU surface model**, shaped as "semantics publish a version
immediately; the GPU side is encoded in batches within the tick." `yu-gfx` submits an ordered `SurfaceCommand`
to the surface backend before the command returns; `yu-render` and the Switch HAL record the operations into
the same tick's encoder; only synchronous read points (`SAVE`, `CGINFO[ONMOUSE*/COLOR]`, `TRIM`,
screen-source reads, and debug export) do `flush + fence + readback`; at the end of the tick the remaining
commands are submitted and presented. This directly fixes `SAVE`, `CGINFO[ONMOUSE*/COLOR]`, and `TRIM`
reading pre-processing pixels and removes the public replay log, baked tables, retry, and screen-snapshot
replay. Complete the CPU reference and wgpu first, then measure fence/readback/budget on Switch hardware, and
only then delete the old path.

| Route | Prerequisites | Cost | Main risks |
| --- | --- | --- | --- |
| **A. Keep the replay model and keep patching** | Keep maintaining `image_log`/`copy_log`, reader closures, and frozen/baked/snapshot bindings; add catch-up or special replay for every command-time read point | Smallest short-term change; reuses the existing `CompositorFrame` and tests | State is scattered per layer name, so SWAP/CGEND/LOAD keep producing binding errors; command-time reads need repeated replay; `TRIM`, text, and group sources are prone to reordering; long-term cost is unbounded |
| **B. Catch-up freeze as the long-term solution** | Accept that `catch_up` performs a bounded replay for layers on the GPU path; keep maintaining the CPU frozen-surface cache and text fallback | Fixes SAVE/CGINFO faster than A; can reuse `processed_layer_pixels`, `WgpuSnapshotSource`, and existing diagnostics | Catch-up is still a second pixel source of truth; the first read has a CPU replay long tail and memory peak; same-tick COPY→SAVE, TRIM, group sources, and hidden layers still need compensation; does not eliminate the dozen-plus per-layer index states |
| **C. Command-time GPU surface model (recommended)** | Define `SurfaceVersion`/`SurfaceCommand`/`SurfaceSink`; implement one encoder per tick, flush/readback, and a COW version pool; first nail down the SIZE/TRIM/text/group/LOAD/SWAP contracts; measure on Switch hardware | About 9–16 nominal engineering weeks; requires migrating wgpu, capture, the soft reference, tests, and Switch budgets; the GPU failure policy must be complete | COW/version-retirement and fence mistakes pollute stale snapshots or cause OOM; mid-tick readback may jitter; unimplemented semantics such as SIZE3/SIZE5 and E-mote still need separate evidence |

### Decision conditions

1. `W0`, groups, normal layers, `COPY2`, `SAVE`, transition from/to/mask, and external textures all use
   `SurfaceVersion`.
2. Each tick submits only once by default; read points flush first, and encoding continues after the read
   completes.
3. `SIZE3`/`SIZE5` stay explicitly `Unimplemented`; the migration does not count as implementing them, and an
   official/sample evidence task tracks them.
4. `yu-test-support::soft` stays as the test reference; its production replay role is removed.
5. The first round of Switch experiments must report readback latency, flush count, live version bytes, upload
   bytes, and p95/p99.

**Scope**: command-time semantic correctness is the first-stage gate; aggressive batching, asynchronous
readback, and dead-write elimination are deferred. The public `CompositorFrame.passes` per-op replay contract
becomes "current layer versions + `PresentFrame`"; `CompositorFrame` may remain during the transition as a
test/debug projection.

**Decision gate**: complete the CPU reference, the desktop wgpu comparison, the command-time read points, and
the version budget tests first; only after those pass, enable the Switch path and delete the old replay
bookkeeping.

### Evidence

**Fact.** `GfxState` currently maintains `copy_log`, `image_log`, `frozen_pixels`, `screen_snapshots`,
`baked_images`, `pending_baked`, `pending_copies`, text lists, reader counts, and per-layer tail state side by
side (`crates/yu-gfx/src/state/core.rs:73-146`). `CGACT` only calls `update_surface` when there are no log
dependencies and the input can be frozen; if the layer already has `image_target_counts` or `baked_images`,
that path fails outright (`crates/yu-gfx/src/state/cgact/update.rs:24-34`). At frame time,
`GfxState::frame()` then plans the copy/image passes (`crates/yu-gfx/src/state/frame/build.rs:13-63`).

**Inference.** The main gain of the migration is moving pixel authority from logs and frame-time replay to
versioned surfaces, rather than turning every pixel operation into an immediate `queue.submit`. This removes
the public replay bookkeeping, the CPU catch-up at command-time read points, and screen-snapshot replay, while
keeping GPU passes, resource pools, exact composition, and private version caches.

**To be measured.** How many `flush` calls a single Switch tick contains, the real wait time of `MAP_READ`,
and the version-pool peak at 720p/1080p and under CG load all need hardware measurement. The current HAL
queue implementation signals a fence and flushes on every submit (`switch/src/deko3d/queue.rs:42-100`); under
budget pressure it waits in 2 ms steps for at most 8 rounds and then falls back to `dkQueueWaitIdle`
(`switch/src/deko3d/queue.rs:28-31,56-72`). That is enough to show mid-tick submits have a definite cost, but
not to derive a specific millisecond figure.

## 2. Migration Checklist

In this table, "removable" means removable from the semantic main path; a feature of the same name that is
needed for diagnostics, compatibility, or resource recycling may remain as a private implementation.

| Responsibility | Fact: current location and semantics | Replacement in the new model | Removable? |
| --- | --- | --- | --- |
| `readers` closure, dead-write elimination | `state/frame/readers.rs:8-95` recursively collects readers from the visible tree, copies, snapshots, text, and groups to decide which layers enter replay | At command time each operation reads the `SurfaceVersion` current at that moment; present walks only visible versions | **Public responsibility removable**; the dependency graph may stay for diagnostics/batching |
| `image_target_counts` and other log gates | `update_surface` refuses the CPU fast path when `image_target_counts` is non-empty (`state/cgact/update.rs:24-34`) | `LayerSlot` holds the single current version; all writes go through `SurfaceSink` | Removable |
| `baked_images` / `pending_baked` | After a successful frame, mark a layer and sequence number as baked so later replays skip it; commit/failure in `state/frame/baked.rs:145-175` | The current version is itself the result; a private `(layer, version)` content cache replaces it | Public table removable; private cache stays |
| `baked_copies` / `pending_copies` | Record that a copy result has been materialized on the GPU so the next frame can skip it (`state/frame/texture_ops.rs:161-183`) | `CopySnapshot { version }` references the result directly | Public table removable |
| `compact_baked_image_log` | Only every 60 frames, and only once the log exceeds 4096 entries, does it delete image ops covered by baked results (`state/frame/baked.rs:100-143`) | No log is produced; versions are recycled by reference/fence | Removable |
| `retry_deferred_image_ops` | At frame start, reorder image ops that overlap their targets and call `cgact_image` again (`state/frame/baked.rs:10-98`; event entry `state/dispatch/events.rs:69-75`) | A failed command produces a `Diag` when the command returns; a missing source or device failure keeps the old version or installs an explicit empty version | Replay retry removable; a one-shot retry policy stays only for recoverable asset loading |
| `frozen_pixels` | `FrozenVersion` stores a CPU surface per `CopyId`; `retire_frozen_pixels` recycles based on layer references, snapshot readers, and indirect readers (`state/cg/frozen.rs:11-87`) | `SurfaceVersion` has both a CPU mirror (on demand) and a GPU texture; recycling via version reference counting + GPU fence | Old table removable; an equivalent version registry stays |
| COPY freezing | `cgact_copy` may freeze the source for a normal copy, calls `freeze_composite` for group sources, and puts the result into `frozen_pixels` or the replay log (`state/cgact/copy.rs:128-171,186-238`) | COPY/COPY2 read the source version at command time and create an independent target version; a group source reads the frozen group version | Freeze-specific branches removable; COPY's version-snapshot semantics stay |
| `screen_snapshots` | `capture_screen_snapshot` builds a complete tree, passes, text, and layer set (`state/snapshot.rs:46-139`), later used as replay input for the COPY2 screen source | The `W0` version frozen at the update stage; COPY2 only references that version, and later UI changes do not affect it | Whole-frame `ScreenSnapshot` removable; `(W0, version)` reference stays |
| `prepare_frozen` | At wgpu frame start, materialize `FrozenSurface` assets/fills into snapshot textures (`yu-render/src/wgpu/frame/prepare_frozen.rs:43-122`) | Assets upload at command time, or `SurfaceVersion::Asset` is lazily materialized into a GPU texture once; no more per-frame preparation from replay inputs | Frame-time responsibility removable; per-version lazy materialization stays |
| Group offscreen | `frame/group.rs:14-48` identifies visible group content and the tree emits `PassTarget::Offscreen`; `TargetSet` manages offscreen RTs (`yu-render/src/wgpu/textures/targets.rs:21-29,132-167`) | A group is a layer in storage; the group version materializes on demand and present takes it directly. The RT can be cached while versions inside the group are unchanged | Replay group pass removable; group version/RT cache stays |
| Transitions | `cgact_transition` only writes an `ImageOp` (`state/cgact/transition.rs:141-175`); the present planner then invokes the lerp/transition shader (`yu-render/src/wgpu/frame/pixel_op/transition.rs:18-167`) | TRANSITION produces the target version at command time; display-type T/TID still uses from/to/mask versions in present | Reverse derivation from logs removable; the transition shader and version dependencies stay |
| Text GPU stage | `CGACT[TEXT]` first tries `paint_command_text` and falls back to `push_text_draw` (`state/cgact/text.rs:38-67`); the current planner also applies text at the end of the layer | Text is an ordered `SurfaceCommand::Text` that writes the target version directly; auto text is also written within the command sequence | `text_draws` as pixel authority removable; font layout/glyph cache stays |
| CPU composition fallback, gaiji chains, auto text | `catch_up` produces layer pixels via replay and caches up to 16 layers/32 MiB (`state/catch_up.rs:25-60,185-253`); `EngineOptions` injects CPU drawing via `set_text_rasterizer` (`engine/options.rs:20-41`) | GPU glyphs are preferred; when a shader/gaiji chain/device capability is missing, the current version goes through a controlled CPU fallback and a new version is uploaded; auto text uses the same SurfaceSink | Replay catch-up removable; CPU rasterizer stays as fallback/test |
| `SIZE` logical aliasing | wgpu scale sets the target content to the source content when there is no region (`wgpu/frame/pixel_op/scale.rs:96-100`); current `SIZE/SIZE2` semantics include logical size and UV | The target version must be the resampled result, and version metadata holds the display size; a GPU resample pass can generate the new texture | Logical aliasing cannot stay as semantics; a private identity cache may stay |
| `SIZE3/SIZE5` | The action table registers the names but has no `SurfaceEdit` or GPU action mapping (`state/cg.rs:64-82,84-122`) | Explicit `Unimplemented` that records the command and the old version; implement separately once official/sample evidence exists | Diagnostics cannot be removed; must not silently succeed before implementation |
| `TRIM` frame-time readback | `apply_geometry_ops` uses `trim_bounds` during planning; without an asset key it reads back the texture and caches `(tex, hash, set)` (`wgpu/frame/pixel_op/geometry.rs:94-126`); the bbox algorithm reads alpha in 64→512 bands (`wgpu/readback/trim.rs:22-138`) | Run bbox on the current source version at command time; GPU versions flush first, then region readback/reduction; install the trimmed version and update the size immediately | Frame-time implementation removable; command-time readback stays |
| `LOAD` restore | `GfxCapture::restore` re-encodes PNG, writes the overlay, then calls `set_layer_asset` (`engine/capture/layer_capture.rs:140-170`) | Install the `CapturedImage` directly as a new surface version; clear old text, processing, snapshots, and cache epochs; write PNG asynchronously only when persistence needs it | PNG round trip removable; LOAD lifecycle must stay |
| `CGEND` lifecycle | Delete the subtree, mark `pending_removed`, clear text, and at frame end run `retire_orphan_copies`/`retire_frozen_pixels` (`state/cg/layers.rs:45-122`; `state/dispatch/events.rs:77-82`) | Delete the layer slot; versions stay referenced by COPY/SAVE/transition until readers finish; GPU textures return to the pool only after the fence | Old pending/log cleanup removable; reference counting and deferred recycling stay |
| `SWAP` identity semantics | The current `cgact_swap` swaps texture, fill, status, attributes, text, and several name-keyed indexes (`state/cgact/swap.rs:42-158,209-240`) | Separate the name mapping from layer identity; swap slot identity/attribute mapping without copying pixels; the version owner becomes a stable `SurfaceHandle` | Name-keyed sync tables removable; the SWAP command must stay |
| Movie | `YMV` changes the layer texture to `TextureRef::Movie` and clears copy/image/text when the frame changes (`state/movie/ymv.rs:135-200`); the movie overlay can produce a movie-only frame directly (`state/frame/build.rs:13-15`) | `ExternalVersion { provider, asset, frame, epoch }`; the MovieProvider supplies the texture on read, and write operations materialize into a normal version first; the overlay is a present input | Replay branch removable; external provider/overlay stay |
| E-mote external textures | The current Layer has movie/extra fields, and `TextureRef`/`Layer` store external texture identity; the specific E-mote commands are not an image write path that `dispatch` currently wires up (`state/dispatch/commands.rs:137-165,195-215`) | Unified `ExternalSurface` with version and size; unknown external objects must be explicitly `Unimplemented` and must not be faked as normal textures | External texture interface cannot be removed; full E-mote semantics to be measured |
| Capture mirror chain | `SAVE` prefers catch-up/frozen, then snapshot mirror/chain, and defers when missing (`engine/capture/layer_capture.rs:29-60`) | `SurfaceReadback::read(version, region)`; `(SurfaceKey, version, size)` cache; within the same tick, read the just-installed version directly | Soft replay/chain guessing removable; version cache stays |
| Exact compose | `RenderTuning.exact_compute` defaults to true (`yu-render/src/core/tuning.rs:20-38`); the planner emits exact draws for complex blends (`wgpu/frame/passes/planner/draw.rs:195-211,240-269`) | Both present and command-time image passes reuse the exact shader; exact remains the default | Not removable |
| `raster_simple_layers` | Only layers with normal blend, no transition, and no pixel alpha take the simple raster path (`wgpu/frame/passes/planner/draw.rs:195-209`); tests bound the error against exact (`yu-render/tests/wgpu/raster_simple.rs:118-164`) | Stays as a present optimization; any screen read or exact version generation still goes back to exact | Not removable; scope narrows to the proven present path |
| `screen_prefix_reuse` | `ScreenContent` keeps the previous frame's layer signature, and tests verify that appending a layer draws only the tail (`wgpu/frame/passes.rs:149-160`; `yu-render/tests/wgpu/screen_prefix.rs:110-159`) | Current layer version numbers become the signature; the screen target prefix can be reused but takes no part in semantics or readback | Public tuning can be demoted to a private optimization; screen prefix reuse is not required by the migration |
| `snapshot_defer` | The `RenderTuning` field exists and defaults to false (`core/tuning.rs:7-11,20-38`); `prepare_frozen` can defer asset snapshots (`frame/prepare_frozen.rs:59-69`) | Unified into a version lazy-materialization policy driven by references/budget | Old switch removable or turned into an internal policy |
| Other `RenderTuning` | `prefetch`, asset cache, warm upload, glyph workers, etc. live in `core/tuning.rs:2-18`; they affect resource preparation and do not change pixel semantics | Asset decode/upload queues and glyph caches keep working; each policy is bounded by the version publication point | Not removable; redefine metrics and budgets |
| `image_results` / `layer_tail` / `glyph_chains` | `GfxState` keeps scale identity, glyph chains, and per-layer tails (`state/core.rs:76-88,135-143`) for replay reuse/recovery | Replaced by version content hash, glyph atlas key, and command sequence number | Old fields removable; glyph data structures stay |
| `snapshot_reads` / `snapshot_meta` | Maintain readers and crop/source/file metadata per CopyId (`state/core.rs:82,146`; `state/cgact/snapshots.rs:57-113`) | Metadata hangs on the immutable `SurfaceVersion`; readers are Arc/handle references | CopyId indexing removable; metadata semantics stay |

## 3. Target Architecture

### 3.1 Authoritative data model

**Suggested type sketch.** The types below belong to the `yu-gfx` semantic layer and contain no `wgpu` or deko3d
types. The module layout follows this repository's `foo.rs` + `foo/` submodule convention
(`docs/DEVELOPMENT.md:114-128`).

```rust
// crates/yu-gfx/src/surface/version.rs
pub struct SurfaceKey {
    pub layer: LayerId,
    pub epoch: u64,
}

pub struct SurfaceVersion {
    pub key: SurfaceKey,
    pub version: u64,
    pub size: SizeU32,
    pub display_size: SizeU32,
    pub base: SurfaceBase,
    pub content: SurfaceContent,
}

pub enum SurfaceContent {
    Gpu(GpuSurfaceHandle),
    Cpu(Arc<PixelSurface>),
    External(ExternalSurface),
}

pub enum SurfaceBase {
    Asset(AssetKey),
    Movie { asset: AssetKey, frame: u32, epoch: u64 },
    Solid { rgba: [u8; 4] },
    Empty,
    Version(SurfaceVersionId),
}

pub struct SurfaceCommand {
    pub seq: u64,
    pub target: SurfaceKey,
    pub kind: SurfaceCommandKind,
}
```

A real implementation must place `GpuSurfaceHandle` on the `yu-render` backend side; `yu-gfx` holds only an
opaque id or sends commands through a trait. Suggested modules:

```text
crates/yu-gfx/src/surface.rs
crates/yu-gfx/src/surface/command.rs   // SurfaceCommand / SourceRef / operation parameters
crates/yu-gfx/src/surface/version.rs   // SurfaceKey / SurfaceVersion / metadata
crates/yu-gfx/src/surface/store.rs     // layer slots, references, COW semantics
crates/yu-gfx/src/surface/session.rs   // SurfaceSink, readback requests, command order
crates/yu-render/src/wgpu/surface_store.rs
crates/yu-render/src/wgpu/surface_store/encode.rs
crates/yu-render/src/wgpu/surface_store/readback.rs
crates/yu-render/src/wgpu/present.rs
switch/src/deko3d/surface_store.rs     // only if the HAL needs its own resource policy
```

### 3.2 Copy-on-write and version lifecycle

- **Current version**: each `LayerSlot` exposes a single `current: SurfaceVersionId`. Later commands read the
  current version, never an old log.
- **Write rule**: if the current version is held only by the current slot and has no external readers or
  in-flight GPU use under a fence, encoding may continue on the same GPU target; otherwise create a new
  texture version, copy the old content or have the write pass produce the new content directly, then
  atomically replace `current`.
- **Old version holders**: `COPY/COPY2` snapshot handles, the version `SAVE` is currently reading, the `W0`
  version frozen by a screen snapshot, transition from/to/mask, commands that reference a source by sequence
  number, debug export, and asynchronous readback buffers. All of them reference versions, never mutable
  layer names.
- **Retirement timing**: after the last logical reference is released, the fence for the submission that
  carried the version must still complete; the Switch `LayerSurfaces` already recycles textures by
  `submitted/completed` and `pending` (`yu-render/src/wgpu/surfaces/layers.rs:21-84`). The migration should
  extend that pattern to every SurfaceVersion instead of destroying them as soon as the command returns.
- **Where COW is mandatory**: reading and writing the same texture must go through a new version or a strict
  read/write barrier. `copy_texture_to_texture` and `copy_texture_to_buffer` are already handled centrally in
  the deko3d encoder (`switch/src/deko3d/command/encoder.rs:237-295`); an image pass that uses the same
  texture as input and output must not rely on driver behavior for implicit self read/write.

### 3.3 Root canvas, groups, and external textures

- `W0` is a normal `LayerSlot` with its own `SurfaceVersion`. A group-ID `CGACT` (an `ID` ending in `/`,
  which is how `COPY2 :/W0/` addresses the root) composes the whole root tree at command entry, before the
  pixel op, in the official engine (`docs/reverse/07-cg-layer-operations.md:126`, `0x4270c7` / `0x426b13`), so
  the root version is built from the layer tree as it stands when the command runs: `freeze_frame` freezes the
  presentation frame by reference and the sink renders that frame's target pass on the GPU (the same passes
  and exact-draw parameters present uses), with the CPU `Composite` as the no-sink fallback. The upstream
  report's "previous update-stage canvas" reading
  (`/tmp/yuris-v2/docs/v2-rewrite-report-2026-12-20.md:168-172`) is not followed.
- Groups also have a `LayerSlot`. The group version materializes on demand when a command reads the group,
  writes the group, the screen presents, or debug export runs; the group's materialization input must be
  frozen into a `SceneEpoch` so that child-layer commands cannot change the input mid-materialization.
- Present draws only from currently visible normal layers, group versions, and transition from/to/mask
  versions. Group offscreen is not a semantically required standalone log pass but a cacheable version result.
- `Movie`, E-mote, and host-registered textures use `ExternalSurface { provider, epoch, size }`. A new
  version is published whenever the external epoch changes; any operation that would modify its pixels
  materializes into a normal GPU version first.

### 3.4 Command-time encoding strategy

1. **One encoding context per tick**: the engine tick creates a `SurfaceSession` and calls `apply(command)`
   in event order; each command publishes a version and records its pass into the same encoder.
2. **Flush before read points**: call `flush()` to end the current encoder, submit, and wait on the fence,
   then copy the target texture into a MAP_READ buffer; once the read completes, continue with a new
   encoder. A tick without read points submits exactly once, at the end.
3. **Asset timing**: resident assets are immutable bases directly; non-resident assets are decoded/uploaded
   synchronously at the command point before the version is published. Prefetching may only complete decoding
   and staging early; it must never let a half-finished asset change what a command sees. `TextureStore`
   already has preload/prefetch and tuning entry points (`yu-render/src/core/tuning.rs:2-18`) whose resource
   cache can be reused, but the publication point must be controlled by SurfaceSession.
4. **Same-texture read/write**: COW when old readers exist; even without old readers, resize/filter/merge
   should uniformly use a separate output texture to avoid Switch shader restrictions on overlapping
   read/write. In-place semantics are achieved by version replacement rather than by requiring in-place GPU
   writes.
5. **Hidden layers**: hiding affects only the present visibility set, not command execution, COPY, SAVE,
   ONMOUSE, or later reads. Once dead-write elimination is gone, every real operation on a hidden layer pays
   for CPU parameter resolution, a GPU pass/upload, and possibly a version allocation. A safe optimization
   may only exploit proof of "no later reader and full overwrite"; by default nothing is skipped.

### 3.5 Operation implementation matrix

| Operation class | Current GPU evidence | Current CPU evidence | New-model strategy |
| --- | --- | --- | --- |
| `RECTPAINT*`, `MERGE/MERGE2` | wgpu has paint/merge passes; the current CGACT CPU path also has `SurfaceEdit::Draw/Merge` (`state/cg.rs:64-81`) | Present on both sides | GPU pass first; CPU only as fallback/soft reference |
| `SIZE/SIZE2/SIZE4` | wgpu has a resample table (`frame/pixel_op/scale.rs:41-145`) | CPU `FrozenSurface::scaled` used by `update_surface` (`state/cgact/update.rs:240-280`) | Produce a new version; cross-check both sides to pin the sampling formula |
| `RESIZE` | wgpu has clear + blit (`frame/pixel_op/geometry.rs:44-92`) | CPU `SurfaceEdit::Resize` (`state/cg.rs:72-81`) | Produce a new-size version and update the display size |
| filters / rotate / blur / diffusion | The wgpu filter path already has several render/transform passes (`frame/pixel_op/filters.rs:83-180`) | `exact_cgact_filter_op` + CPU surface edit (`state/cgact/image.rs:326-387`) | Wire each action to the command sink; actions without a mapped shader go to CPU fallback or explicit unimplemented |
| transition | wgpu lerp/transition pass (`frame/pixel_op/transition.rs:41-167`) | Current `cgact_transition` only records a log (`state/cgact/transition.rs:141-175`) | GPU version pass; CPU reference stays |
| `TEXT`/auto text | Both GPU glyph rendering and a CPU rasterizer exist, but current text has an end-of-layer stage | `paint_command_text` can write directly, otherwise `TextDraw` (`state/cgact/text.rs:38-67`) | Unify as an ordered text command; GPU first, CPU fallback publishes a new version |
| `TRIM` | GPU only reads back alpha bands at frame time, then blits (`frame/pixel_op/geometry.rs:94-155`) | No complete standalone command-time TRIM path | Command-time flush + bbox readback/reduction; update the size |
| `COPY/COPY2` | GPU has copy/composite passes; currently recorded and executed at frame time | CPU `layer_surface`/`freeze_composite` can supply the source (`state/cgact/copy.rs:128-141`) | Create an independent version immediately |
| `SIZE3/SIZE5` | Not mapped | Not mapped | Stay `Unimplemented`; never fabricate a result |
| movie/E-mote/external | Texture identity can be used by present; the full external provider is not wired up | Movie metadata/frame state has a state machine | Versioned external provider; materialize on write |

## 4. Read Point Analysis

### 4.1 SAVE

**Fact.** `GfxCapture::capture` first tries `processed_layer_pixels`, then reads `layer_surface`, the snapshot
mirror, or the snapshot chain; when missing, it puts the CopyId into wanted and defers
(`crates/yu-engine/src/capture/layer_capture.rs:29-60`). This is exactly the compensation chain caused by
having no authoritative surface at command time.

**New path**: once the command has produced the target version, `SAVE[ID]` obtains
`(SurfaceKey, version)`; if the version is GPU-only, flush the current encoder and do a region copy into a
MAP_READ buffer; if a completed cache entry already exists for the same `(version, requested_size, region)`,
return it directly. PNG encoding stays at the save-format boundary; SoftRenderer must no longer replay the
whole frame.

**Cost components**: encoder end, queue submit/fence wait, texture-to-buffer copy, MAP_READ, CPU row
unpacking, PNG encode. The current wgpu exact readback is explicitly submit followed by `map_async`,
`poll(wait_indefinitely)`, and row-by-row de-padding (`yu-render/src/wgpu/readback.rs:129-162`). On Switch,
the MAP_READ barrier also issues a full barrier + L2 invalidate
(`switch/src/deko3d/command/encoder.rs:159-184,282-295`); the actual wait time is to be measured.

### 4.2 `CGINFO[ONMOUSE*/COLOR]`

**Fact.** The current query can take pixels directly from a `FrozenSurface` or call `TextureSampler::sample`;
the query flow resolves the display size first and then takes the pixel at the coordinate
(`state/query/info.rs:184-224`). When a layer goes through GPU replay, the raw sampler may see only the asset
rather than the processed pixels, the gap already noted in the background brief.

**New path**: query the CPU mirror first; if only a GPU version exists, encode a 1×1 or small-region copy,
flush, and read back. The cache key is `(SurfaceVersionId, tx, ty, flag)`; repeated hover queries against an
unchanged version do not repeat the readback. `COLOR` usually needs one pixel; `ONMOUSE` may read back a
small region around the pointer in one batch but must stay on the same version.

**Alternative path**: a dedicated pass may be added that samples on the GPU into a staging buffer, which
still needs a fence; the previous frame's `screen_surface` must not stand in for a layer version. If the
official engine has no single surface for a group query, return a defined `Unimplemented` rather than passing
off the screen composite as layer pixels.

### 4.3 TRIM

**Fact.** `TRIM` currently executes in the frame planner and calls `trim_bounds` when there is no asset cache;
that algorithm reads bands 64, 128, 256, or 512 pixels tall or wide by row/column and checks whether alpha is
all zero (`yu-render/src/wgpu/readback/trim.rs:22-138`). Once `apply_geometry_ops` has the bbox it creates
the target, blits, and sets the content, but this is still frame-time behavior
(`frame/pixel_op/geometry.rs:94-155`).

**Hard requirement of the new model**: the bbox must be complete before the `CGACT[TRIM]` command returns.
Two implementation routes are recommended; implement the verifiable one first:

1. Flush the current version and reuse the band readback; a failed readback returns a recoverable diag and
   keeps the old version.
2. Later, add an alpha reduction pass on Switch/desktop that reduces the four edges into a small buffer,
   then read that small buffer synchronously; this still needs a sync point but drops the bandwidth from
   whole bands to a constant.

**Cache**: the key is `(source_version, trim_mask)`; a hit may publish the same trimmed result directly or
reuse the trimmed texture. Caching only `(texture_id, set)` while ignoring the version is not allowed; the
current `(tex.id, hash, set)` form (`geometry.rs:109-121`) may serve as a transition, but the new version
number should become the primary key.

### 4.4 `COPY2` screen source

**Fact (pre-migration).** `cgact_copy` recognized the main group as the screen source and called
`capture_screen_snapshot` (`state/cgact/copy.rs:81-91,186-188`, deleted in phase 6). The upstream 0.495
semantic evidence report states that `COPY2 :/W0/` reads the root layer W0's update-stage canvas, not the back
buffer or the current present (`/tmp/yuris-v2/docs/v2-rewrite-report-2026-12-20.md:168-172`).

**Target (2026-12-20, retired 2027-01-01).** Freeze `W0`'s version at the end of the update stage and let
`COPY2 :/W0/` read that previous update-stage canvas.

**Landed (2027-01-01).** `freeze_composite` composes the root tree at command time (`state/cgact/freeze.rs`),
which is when the official engine recomposes the root for a group-ID `CGACT`
(`docs/reverse/07-cg-layer-operations.md:125-126`: the frame loop composes the whole root tree after the VM and
before present, and a group-ID `CGACT` composes it again at command entry before the pixel op). The composed
`Deferred::Composite` is an independent version that the copy reads: a `CG` on a child earlier in the same
tick is part of the frozen screen, and later writes do not reach it (`yu-gfx/tests/state/copy2.rs`,
`copy2_screen_source_freezes_the_tree_as_it_stands_at_the_command`). A subtitle overlay is composited over the
tree and a movie overlay takes the place of the tree; only a hidden main window still defers the copy.

**Evidence and confidence (2027-01-01).** Three independent lines agree on the command-time reading.
(i) The handler recomposes the whole root tree at the entry of a group-ID `CGACT`, before it resolves `ID2`
(`docs/reverse/07-cg-layer-operations.md:125-126`, `0x42708a..0x4270d8`). (ii) The Unicorn oracle
`reverse/scripts/run_screen_copy_timing.py` runs the same-tick scenes on `game/euphoriaHD.exe`: after
`CG[ID=FG E=0]` the copy is the composition without FG (`[0,0,255,255]`, not the frame-end `[128,0,128,255]`),
and after `CGACT[ID=FG RECTPAINT=1]` it is the repainted composition (`[0,128,128,255]`), with the SDK and game
binaries identical (`reverse/evidence/screen_copy_timing_vectors_game{,_diff}.json`). (iii) The corpus relies
on it. `reverse/scripts/run_w0_copy_sites.py` (labels resolved through `ysl.ybn`; evidence in
`reverse/evidence/w0_copy_sites{.tsv,.json}`) walks every `CGACT[COPY2=1 ID=":/W0/"]` site back to its tick
start and expands the called subroutines: five of the eight change visible layers in the same tick right
before the capture — `ES.SCENARIO.SS` in `es_scenario.yst` pc379–400 (`es.PRO.SMES.HIDE` is 11 × `CG E=0`,
then `es.SP.NAME.SHOW` is `CG E=1`, then the thumbnail capture), `ES.CSEL` and `ES.CSEL.BTN.SEL.ON` in
`es_select2.yst` (pc42–48, pc144–147: `es.BT.DRAW`, then the capture into `_TMP`) and `es_SP.STREFRESH` in
`es_sprite.yst` (pc6259–6283: `es.SP.DRAW`, two `CG E=0`, `es.BT.DRAW`, then the capture) — so each capture
is meant to include the changes it follows; the only frame-advancing commands inside those subroutine trees
are a fade wait in `es.SND` and the error `DIALOG` of `es._mes`, neither on the capture path. The other three
sites (`ES.DEBUGMODE.BTN.SCREENSHOT.ON` pc216–217, `ES.RPMODE.JUMP` pc792–796,
`ES.STAFFMODE.JUMP` pc34–38) only create the hidden target layer in the same tick, where both readings agree.
Confidence: high. The gate for the "previous update-stage canvas" target stays closed.

### 4.5 LOAD restore

`LOAD[ID]` should first establish a new layer epoch, then install the loaded surface version, clearing old
text, image-processing caches, glyph chains, snapshot metadata, and external provider references. Old
versions still referenced by historical COPY/SAVE stay under the normal reference rules. The current restore
flow goes through PNG overlay + `set_layer_asset` (`layer_capture.rs:140-170`); the new model may keep the
persistent format, but the runtime should no longer take a PNG re-decode detour.

### 4.6 Debug export

`WgpuRenderer::dump_layers` can already enumerate materialized layers and snapshot refs and read each one
back (`yu-render/src/wgpu/render/access.rs:36-79`); `WgpuSnapshotSource` also holds its own `GpuContext` and
reads snapshot/screen synchronously (`yu-render/src/wgpu.rs:79-114`). After the migration, the export target
becomes `SurfaceVersionId`, reporting the version number, layer epoch, size, and readback failure reason; it
no longer depends on whether frame replay can still rebuild historical passes.

## 5. Presentation, Platform Constraints, and Performance Model

### 5.1 Presentation

- Present input is the layer tree of current versions plus the needed group/transition versions, building
  the screen pass directly.
- Exact compose stays as the default precise path; `raster_simple_layers` applies only to proven simple
  layers, while screen reads and version generation keep using exact. Existing tests show the raster path
  differs from exact by at most about 2 in RGB, and screen reads keep exact dispatch
  (`yu-render/tests/wgpu/raster_simple.rs:135-183`).
- Group offscreen acts as a version cache and does not need rebuilding every frame. It is reused while the
  group subtree's versions are unchanged; any child-layer write, group attribute change, or mask/transition
  change invalidates the group version.
- `screen_prefix_reuse` may serve as a private present optimization, replacing the current pass signature
  with a layer version signature. It no longer carries COPY2/SAVE semantics. Existing tests only prove the
  reused result is pixel-identical to a full redraw (`yu-render/tests/wgpu/screen_prefix.rs:110-159`).
- The per-frame full-screen screen copy is gone: the whole-frame `ScreenSnapshot` was deleted in phase 6, the
  screen target persists across frames and `push_blit` only serves crops. Upstream's 2–3 screen-texture rotation
  serves its own `backbuffer` fallback for `COPY :/W0/`; this project's screen copy composes from the layer tree,
  so no rotation is needed (`/tmp/yuris-v2/docs/v2-rewrite-report-2026-12-20.md:329-333`).

### 5.2 Switch-specific constraints

**Verified facts**:

- The HAL reports NVIDIA Tegra X1 deko3d with device type integrated GPU
  (`switch/src/deko3d/adapter.rs:48-61`).
- The exposed `max_texture_dimension_2d` is 16384 and `max_buffer_size` is 1 GiB
  (`switch/src/deko3d/adapter.rs:71-89`). These are only HAL limits; the project's own CGACT resize cap
  remains `0x2000`, and `update_surface` has a `128 MiB/4` pixel budget per surface
  (`crates/yu-gfx/src/state/cgact/image.rs:269-280`; `state/cgact/update.rs:55-58`).
- The Horizon resource pool currently allows 32 MiB per surface, 192 MiB total for surfaces, and a 16 MiB
  pool (`crates/yu-render/src/wgpu/surfaces.rs:122-141`). These are project budgets, not the device's total
  available video memory.
- deko3d buffers with MAP_READ use CPU uncached + GPU cached memory; only MAP_WRITE-only buffers use CPU
  cached, because the HAL comment states explicitly that there is no CPU cache invalidate
  (`switch/src/deko3d/buffer.rs:42-65`).
- The texture-to-buffer copy before MAP_READ issues a full barrier/L2 invalidate
  (`switch/src/deko3d/command/encoder.rs:169-184,282-295`).
- Every queue submit signals a fence, retains the recording, signals a second fence, and flushes
  (`switch/src/deko3d/queue.rs:75-100`); fence wait without a timeout uses the deko3d fence wait, and
  device errors become Lost (`switch/src/deko3d/device.rs:349-374`).
- The HAL does not support query sets; `create_query_set` returns Unexpected
  (`switch/src/deko3d/device.rs:336-345`), so GPU timestamps cannot directly reuse the wgpu query approach.
- Horizon shaders load through a pre-generated DKSH pack; `ShaderStore::embedded` uses build-output includes
  (`switch/src/deko3d/store.rs:16-20`), and the runtime must not depend on shader compilation.

**Inference.** The 3 available cores can be used for asset decoding, PNG/format parsing, and tiled CPU
fallback work; ordered pixel commands on the same layer cannot be parallelized, and concurrently decoded
results must not be published early. Group CPU composition should be done by GPU versioned passes wherever
possible, with the CPU handling only actions that truly have no GPU shader.

**To be measured** on Switch:

1. Per-stage submit/fence/map/CPU-copy time for one 1×1, 64×64, 720p, and 1080p readback each.
2. Total time and frame jitter with 0, 1, 2, and 4 mid-tick flushes.
3. OOM point and fence latency at 32/64/128 MiB version pools; confirm the actual allocation behavior of
   "shared system/video memory", since the repository code itself gives no physical memory partition numbers.
4. Under the 16384 limit, the real usable maximum size for shaders/render targets; the project should still
   use a lower semantic budget.
5. Gains, thermal rise, and main-thread preemption cost of 1/2/3 decode threads on the A57.

### 5.3 Performance model

The table below separates **code-supported numbers** from **inferred/to-be-measured numbers**. Upstream
numbers come from logs pinned at `cc8a4d5` and cannot be used directly as a Switch baseline.

| Typical ERIS scene | Replay model CPU/GPU cost | Surface model CPU/GPU cost | Evidence level |
| --- | --- | --- | --- |
| Dialogue: auto text, few layer changes | CPU maintains text draws, frame-time planning, and end-of-layer text compositing; a text change may also copy the whole layer. The upstream report lists the current full per-frame text redraw as an O(N²) risk (`/tmp/yuris-v2/docs/v2-rewrite-report-2026-12-20.md:853-860`) | Command time writes only new glyphs/dirty regions; present draws versions directly. CPU is mostly layout and command dispatch; GPU is the glyph pass + local compositing | Direction is **inferred**; glyph ms **to be measured** |
| Menu: many layers, few changes | readers/active layers, frame tree, prefix, and the screen pass are scanned every frame; hidden layers are pruned by the reader closure, but log indexes are still maintained | Only modified layers and affected groups update; present can reuse by version prefix | **Inferred**; `screen_prefix` reuse correctness is tested, gains need Switch measurement |
| Full-screen transition | Replay plans image/transition passes and group/screen compositing; the existing GPU has a lerp/transition pass | Command time produces the target version and present draws only the final version; continuous transitions may keep the GPU pass | Shader capability is **fact**; reduced scanning from versions is **inferred** |
| CG switch / large image | Replay may trigger asset freezing, GPU upload, snapshot prepare, and frame readback; read points not executed at command time also incur catch-up | Decode/upload once at the CG command point; versions feed COPY/SAVE/query directly; the GPU uploads only dirty versions | Direction **inferred**; upload and readback ms **to be measured** |
| Upstream 800×600 steady state | R0 upstream log: root compose about 18 ms/frame; after R2 on-demand materialization, root freeze about 0.06 ms/frame with only 2 materializations, steady p50 about 1.34–1.52 ms (`/tmp/yuris-v2/PROGRESS.md:22084-22114`) | The same upstream machine shows "on-demand materialization" can greatly reduce CPU compositing when there are no read operations; its 762 KB/frame upload figure comes from the upstream desktop/reference implementation | **Fact** only for the upstream machine and implementation; Switch **to be measured** |
| Observable metrics in this repository | `RenderPhases` already records plan/encode/readback/upload bytes/draws, and `GpuStats` records upload/readback bytes (`yu-render/src/wgpu/render.rs:184-268`) | The new model should record `command_apply_us`, `versions_created`, `cow_bytes`, `flush_count`, `readback_bytes/us`, `retired_after_fence` | Existing metrics are **fact**; new metrics are **suggested** |

**A57 estimation boundary**: without a Switch trace, no pseudo-precise "X ms per tick" conclusion is given.
The usable first-round acceptance is an A/B on the same device, same scene, and same temperature band: tick
CPU, flush count, readback us, upload bytes, live version bytes, p95/p99, and dropped frames. The upstream
"steady-state per-command CPU about 0.5 ms/frame, about 760 KB/frame upload" is an observation about the
upstream implementation and must be re-measured in this project; it cannot be extrapolated.

## 6. Testing and No-Renderer Paths

### `--no-render`

`EngineOptions` has `render: bool` (`crates/yu-engine/src/engine/options.rs:46-60`). Under the new model,
`render=false` must still execute the SurfaceStore's command-time semantics, using a CPU reference sink or a
pure metadata sink:

- the CPU reference sink produces deterministic pixels that can be queried and SAVE'd;
- no-render creates no GPU encoder and needs no fence;
- `SurfaceVersion`, sizes, COPY, LOAD, SWAP, and failure diags stay consistent with the GPU path;
- hidden-layer commands must not be skipped just because nothing is presented.

### devtools probes

`WgpuSnapshotSource` already holds its own `GpuContext` and provides `read`/`read_screen`
(`crates/yu-render/src/wgpu.rs:79-114`), and `dump_layers` can already export materialized layers and
snapshots (`crates/yu-render/src/wgpu/render/access.rs:36-79`). After the migration, probes enumerate the
version table directly and add: layer epoch, version, base, external epoch, retired/pending, and last
readback. The tuning and report output of `wgpu_probe` may stay, but the `passes` count is no longer the sole
health metric (`crates/yu-devtools/src/bin/wgpu_probe.rs:42-120`).

### `yu-test-support` soft renderer

Project documentation states explicitly that `yu_test_support::soft` is a test/reverse-engineering oracle and
does not enter production binaries (`docs/DEVELOPMENT.md:104-112`). After the migration it stays as:

- the CPU pixel-formula reference;
- the SurfaceCommand ordering oracle;
- the expected-output generator for pixel-by-pixel GPU/CPU comparison.

Removing soft as the production replay must not remove official pixel evidence. Among the existing
`PrefixCheckpoint`, `ScreenCache`, and `texture_overrides` in soft
(`yu-test-support/src/soft/render/lifecycle/renderer.rs:32-76`), the fields bound only to replay/prefix
should become version/COW hazard tests.

### `CompositorFrame.passes` dependency scope

Tests that needed rewriting (done; the list records the scope):

- `crates/yu-gfx/tests/state/command_time_reads.rs`, `cginfo_color.rs`, `copy2.rs`, `load_image.rs`,
  `swap_bindings.rs`: assert SurfaceVersion and command-time readback.
- `crates/yu-gfx/tests/state/log_pruning.rs`, `catch_up.rs`: switch to version recycling/COW/fence
  semantics and stop asserting log compaction.
- `crates/yu-render/tests/wgpu/screen_prefix.rs`, `raster_simple.rs`: keep the present optimization and
  accuracy comparisons, but change inputs from hand-built `CompositorFrame` passes to versioned present
  fixtures.
- `crates/yu-render/tests/soft/*`: keep pixel references and delete tests that only verify replay prefix,
  deferred snapshots, or end-of-layer text.
- Golden/comparison scope: still keep final PNGs, `SAVE` bytes, `CGINFO` values, diags, and command order;
  only demote "number of `passes`, copy/image pass structure" from semantic golden to debug output.

## 7. Risk Register and Failure Modes

| Failure mode | Detection | Strategy |
| --- | --- | --- |
| Device loss | deko3d `dkQueueIsInErrorState` is already checked at submit/present (`switch/src/deko3d/queue.rs:50-65,121-135`); fence wait returns Lost (`switch/src/deko3d/device.rs:360-374`) | Mark the renderer lost and stop publishing half-finished versions; keep the CPU reference/last stable version; after the host rebuilds the GPU session, re-upload from the current logical SurfaceStore |
| Video/shared memory exhaustion | `create_texture`/buffer returns OutOfMemory; current targets/surfaces have per-item and total budgets (`switch/src/deko3d/adapter.rs:71-89`; `yu-render/src/wgpu/textures/targets.rs:145-165,209-216`) | Recycle the fence-complete pool first; then degrade to a CPU mirror/smaller readback; a failed command keeps the old current and emits a recoverable diag; never silently install an empty texture |
| Zero-size layers | Existing readback returns fatal for 0×0 (`yu-render/src/wgpu/readback.rs:87-89,137-139`), and TRIM returns None for zero size (`readback/trim.rs:31-35`) | The semantic layer allows zero-size metadata but creates no GPU texture; readback returns empty/a defined `-1`; drawing is skipped and the version state is recorded |
| Readback failure/timeout | Map callback errors, poll errors, and queue loss are all detectable (`yu-render/src/wgpu/readback.rs:149-162`) | The read command returns recoverable/fatal depending on the command contract; SAVE/CGINFO/TRIM never fake results from the previous frame. Keep the old version and log the error once with the command position |
| COW version leak | `live_bytes`, reference counts, pending fences, version creation count | Print the version watermark every frame or every N ticks; when over budget, block new writes to wait on fences rather than creating without bound |
| Stale version reused by mistake | Version id/epoch enters the cache key; record the source version in debug builds | For every COPY2/SAVE/TRIM/transition, test that modifying the source after the command does not affect old readers |
| Asset decode failure | loader/TextureStore returns an error or missing | Keep the officially defined missing-asset behavior; behavior without evidence returns an explicit diag and does not leave the previous asset as the new command's result |
| External texture epoch mismatch | Provider epoch disagrees with the version base | Re-materialize; write operations are forbidden from modifying external surfaces directly; if the provider is unavailable, keep the old version and emit a diag |
| Transition/group recursion loop | The version dependency graph detects cycles/depth | Reject the current command and keep the old target; never enter unbounded materialization |

## 8. Phased Migration Plan and Effort

**Must everything switch at once?** No, the whole codebase need not switch at once, but a layer must not spend
a long time with some commands on replay and others on the SurfaceStore without a clear boundary. The
suggested transition is `SurfaceAuthority::{Legacy, Resident}`: the first Resident command fully materializes
the Legacy current state into one version; after the switch, every later pixel command on that layer goes
through Resident. Legacy replay serves only layers that have not switched yet.

| Phase | Work | Verification and rollback | Rough estimate (inferred) |
| --- | --- | --- | --- |
| 0. Contracts and observability | Define SurfaceKey/Version/Sink/Readback; add `flush_count`, version bytes, and readback breakdowns; leave unrelated working-tree changes alone | Existing workspace tests; new read-only prototypes/fixtures; rollback is a no-op sink | 1–2 weeks |
| 1. CPU SurfaceStore | Wire `update_surface`, COPY, SIZE, RESIZE, filters, and TEXT to the command-time CPU reference; leave GPU present unchanged | Full `command_time_reads`, SAVE/CGINFO/TRIM/COPY2/LOAD/SWAP chains; compare against soft | 2–3 weeks |
| 2. wgpu command sink | One encoder per tick, flush/readback, GPU version pool, asset upload; support asset/paint/scale/copy/merge first | Desktop GPU comparison; fault injection at every read point; the old renderer is the feature-flag rollback | 2–3 weeks |
| 3. Groups/root/transitions/text | On-demand W0/group materialization, transition versions, GPU text, CPU fallback; remove screen-snapshot replay | Group source/hidden layer/same-tick COPY2→SAVE/transition tests; version watermark/reader assertions | 2–3 weeks |
| 4. Capture and test contracts | GfxCapture reads versions directly; LOAD installs directly; goldens move from passes to pixels/versions/bytes | `cargo test --workspace --tests --locked --no-fail-fast`; GPU comparison; on failure switch back to Legacy authority | 1–2 weeks |
| 5. Switch adaptation | deko3d fence/readback measurement, DKSH passes, budgets and pools; disable operations without shader support | devkitPro cross-check; on-device scene matrix; keep CPU fallback | 2–4 weeks, in parallel with hardware |
| 6. Remove old replay | Delete public logs/baked/retry/readers/screen snapshot; rename private present caches | Full lint/test, long-session OOM, SAVE/load loop, Switch smoke | 1–2 weeks |

Total: about **9–16 nominal engineering weeks**; on-device Switch measurement and shader variants are the
largest uncertainties. This is a planning estimate, not a committed schedule.

### Interlock with the in-progress catch-up freeze

The short-term catch-up freeze served as the pre-migration diagnostic and safety net inside a
`LegacySurfaceAdapter`: `SAVE`/`CGINFO` read from the SurfaceStore, and a layer without a version got one
bounded replay that installed a version. Phase 6 removed the adapter together with the replay log; the
SurfaceStore is the only pixel source of truth.

### Implementation status

- **Phase 0 (contracts and observability)**: landed in `yu-gfx`. `surface/{version,command,session,store}.rs`
  define `SurfaceKey`/`SurfaceVersion`/`SurfaceSource`, the per-tick `SurfaceCommand` journal, the
  `SurfaceSink` trait (`apply` on every publish, `flush` at `FrameEnd`) and `SurfaceStore` with
  `SurfaceAuthority::{Legacy, Resident}` and `SurfaceStats` (`commands`, `versions_created`,
  `resident_layers`, `installed_bytes`, `pinned_bytes`, `cow_bytes`, `flushes`). GPU flush and readback
  counters stay at zero until a GPU sink exists. Contracts: [RUST-API.md](RUST-API.md#yu-gfx).
- **Phase 1 (CPU SurfaceStore)**: landed as the `LegacySurfaceAdapter` above. The catch-up image cache moved
  into the store (one `Rc<FrozenSurface>` per version, copy-on-write through the shared storage); the first
  command-time read installs a version and switches the layer to `Resident`; a `Resident` edit on a layer with
  no outstanding log readers publishes a version, rebinds the layer texture and prunes the stale replay ops so
  the GPU uploads the version. CG reset, `LOAD`, CGEND and SWAP maintain the slots; `FrameEnd` retires unbound
  versions. Pinned by `yu-gfx/tests/state/surface_store.rs`. GPU present is unchanged (phases 2–6 pending).
- **Phase 2a (executable command contract and sink protocol)**: landed in `yu-gfx`. `SurfaceCommand` carries
  `SurfaceOp` with the owned parameters of every edit class; `SurfaceSink` is a two-phase decision point
  (`execute` before the CPU kernel answers `Cpu` or `Gpu(GpuSurface)`; `published` binds the version id;
  `flush` at `FrameEnd`). A GPU-handed version skips the CPU kernel and is represented by a `Deferred::Lazy`
  storage, so every CPU reader (reads, replay, queries, later CPU edits) goes through one memoized readback and
  present reuses the sink's texture by storage identity. `CGACT[TRIM]` now always executes at command time and
  materializes a `Legacy` target first, so the trimmed size is installed before the command returns.
- **Phase 2b (wgpu command sink)**: landed as `yu_render::wgpu::WgpuSurfaceSink`. The sink is
  self-contained (its own `PipelineCache`, `TextureCache`, `LayerSurfaces` and `ReadbackCache` on a cloned
  `GpuContext`), so the renderer's `GpuResources` stay owned by value; `FrameRenderer::install_surface_sink`
  wires it from `yu-engine`. It executes region `RECTPAINT*`/`Repaint`, `Copy` (crop), `SIZE`/`SIZE2`
  (resample with the frame path's map tables — the no-region case now yields a real resampled texture instead
  of a sampled alias) and `MERGE`/`MERGE2` at command time (source reuse by storage identity or one upload,
  copy-on-write outputs, one encoder per tick, vertex data appended per command), reads back lazily at read
  points after submitting the tick encoder, and the renderer adopts produced textures at frame start through
  `TextureCache::insert_frozen_gpu` so present uploads nothing for them. Desktop Metal tests pin GPU/CPU pixel
  and `alpha_aware` parity for every executed op and zero-upload adoption. `SurfaceOp::Text(TextDraw)` makes
  the text command carry the full style (including `vertical` and the punctuation nudge) for the GPU text
  stage; text itself still runs the CPU kernel (`paint_command_text`).
- **Phase 2c (filters)**: landed. Whole-surface `Program::Transform` filters (SEPIA, MONO, SAIDO, AKARUSA,
  MOSAIC, RASTER/2/3, BLUR/2/3) execute on the sink with the frame path's mode codes and match the CPU kernel
  byte for byte on Metal; `SurfaceSink::supports` selects the sink or the CPU kernel, and either way the
  filter executes at command time. BLUR4 (multi-scale) and region filters run on the CPU kernel because the
  GPU filter path is whole-surface.
- **Phase 2d (resize)**: landed. `Resize` runs on the sink as a gray-transparent clear plus the clipped base
  blit, with the new size as canvas and display; Metal pins parity with the CPU kernel for expand, crop and
  out-of-range-clipped cases.
- **Phase 2e (pixel transforms and rotation)**: landed for the exact cases. `HORIZONTAL`/`VERTICAL`/`REVERSE`
  run on the sink (Transform modes 1/2/0) with byte-for-byte parity; the negative-angle `Rotation` fill runs as a
  constant clear. A positive `Rotation` stays on the CPU kernel: the frame-time Transform mode-9 shader already
  disagrees with the CPU `rotated` kernel (14 of 16 pixels at 90° on the Metal test), so taking it would change
  pixels; matching the CPU kernel needs a new rotation shader (an integer-sampled quarter-turn path at least).
- **Phase 4 (capture and LOAD)**: landed for `LOAD[ID]`. `GfxState::install_captured` installs the captured
  pixels as the layer's version in a new epoch (`SurfaceOp::Load`) and drops the PNG overlay round trip;
  `SAVE[ID]` reads the layer's version (`processed_layer_pixels`, then `layer_surface`, then the frozen
  snapshot its texture points at) with no copy chain. The tests that asserted `CompositorFrame.passes`
  structure moved to version and pixel assertions in phase 6.
- **Phase 3 (transitions)**: landed on the GPU sink (2027-01-01; the CPU kernel stays as the fallback and the
  reference). `cgact_transition` publishes the output version at command time (`SurfaceOp::Transition`;
  unanchored lerp, anchored `transition_into`, `TRANSITION2` with the mask) whenever the sources resolve and
  the output has no pending text. The sink draws `Program::Lerp` or `Program::Transition` over the output
  canvas from `[base, from, to, (mask)]`, materializing `Fill` inputs (a `FILE=""` output layer) to pixels
  first; `lerp.wgsl` mirrors `blend_transition_images` exactly (the second buffer is read with the output
  stride, a row past its length is zero, the odd-width tail column always takes the low formula), which the
  pre-phase-6 shader did not. `yu-render/tests/wgpu/surface_sink.rs` pins byte parity for ten parameter sets
  and that the kernel did not run; `yu-gfx/tests/state/surface_store.rs` pins the kernels.
- **Phase 3 (text and MEIDO)**: landed on the GPU. The engine owns one `TextComposer` handle and shares it
  with the renderer through `FrameRenderer::adopt_text_composer`, so present-time text, the sink and the CPU
  rasterizer resolve glyphs from the same font stack (`FrameRenderer::text_composer` returns a
  `TextComposerRef` guard). `CGACT[TEXT]` freezes the glyphs and their positions at command time. Consecutive
  draws share a batch; the frame's quad encoder materializes each observed prefix on a read, as input to a
  later GPU command, or at frame end if still live. The CPU rasterizer and pending draws remain fallbacks.
  `yu-engine/tests/engine/surface_text.rs` pins that a `CGACT[TEXT]` issued inside a VM
  tick executes on the sink and matches the soft renderer byte for byte, before and after `restart()` (which
  reinstalls the sink). Per the project decision
  the GPU glyph pipeline is the authority for version pixels (byte parity with the CPU composer is not a gate;
  `text_gpu.rs` pins the two-step rounding difference). `MEIDO` runs as Transform mode 3.
- **Phase 3 (W0 and groups)**: landed. `freeze_composite` retries pending ops, materializes children with
  pending text through one read, skips children without a texture and composites the rest, so `COPY2 :/W0/`
  (with or without the trailing slash) freezes an independent version at command time and an empty screen
  freezes to its clear colour; the whole-frame `ScreenSnapshot` is deleted. Since 2027-01-01 the freeze
  composites what the frame presents: a subtitle overlay goes over the tree, a movie overlay takes the place
  of the tree (black clear, movie frame, subtitle). Only a hidden main window still defers the copy; the
  same-tick `CG` → `COPY2 :/W0/` order is pinned in `yu-gfx/tests/state/copy2.rs` (see §4.4 for the dated
  target/landed status). The frozen `Deferred::Composite` materializes on the GPU sink when the copy is
  taken: the sink owns an `ExactComposer`, draws the `GpuCompositePlan` over the cleared canvas (byte-identical
  to the CPU composite, no readback), submits mid-composite when its uniform ring fills and resets the ring
  after each submit; clipped or scaled layers, and a disabled exact composer, keep the CPU composite. The
  Since 2027-01-01 the planner-backed freeze is landed too: `freeze_frame` freezes the presentation
  frame by reference (`self.frame()`: `Rc<Layer>` snapshots, asset, movie and snapshot references rewritten to
  version snapshots under fresh `CopyId`s, pending leaf text materialized first) and hands it to the sink as
  `SurfaceInput::Frame` with the target pass (`Screen` for `:/W0/`, the group's `Offscreen` pass otherwise);
  the sink renders every offscreen pass in frame order and then the target pass with its own `ExactComposer`,
  mirroring the present planner's parameter derivation (`pick_filter`, `group_surface_size`,
  `ExactDrawParams` → `exact_gpu_params`) for `Op::Layer`/`Op::Group`/`Op::Transition` (`Op::Mask` is
  skipped, as present skips it). That lifts the CPU composite's acceptance set -- fractional positions, any
  `FBX`/`FBY` scale, masks and clips (ignored by present), nested non-group children -- because the frozen copy
  is whatever present would show; `yu-render/tests/wgpu/surface_sink.rs` pins `frozen == presented` (within
  the raster path's 2) for such a screen and that the copy never falls back to the CPU. The CPU composite
  stays as the fallback when no sink takes the frame; its refusals are counted only then.
- **Phase 2f (`SIZE4` and positive `ROTATION`)**: landed with new integer shaders. `Program::Size4` replicates
  the box kernels (ratio-2 modern average, general sum with `i16` wrapping, supersample) and `Program::Rotate`
  replicates the 16.16 fixed-point rotation with its per-row span clipping; both are in the `yu-shader`
  pipeline plan (validated on SPIR-V/MSL/HLSL/GLSL by `pipeline_plan`) and match the CPU kernels byte for byte
  on Metal across ratios, regions and angles (0/90/180/270/45/30/200/1). The host-side trig constants come from
  `yu_gfx::surface::rotation::fixed_point`, shared by both sides. The Switch DKSH pack must be regenerated for
  the two new programs (phase 5); until then a Switch sink falls back to the CPU kernel when the pipeline is
  missing.
- **Phase 5 (Switch adaptation)**: the HAL and DKSH side landed with phase 2f (every program in the
  pipeline plan compiles to DKSH through `build-switch.sh`; the Horizon cross-build passes). The
  on-device experiment matrix is the built-in `surface-check` self-check (`switch/src/scene/surface.rs`,
  documented in [BUILD.md](BUILD.md#gpu-rendering-and-presentation)): §10's readback latency
  (1×1/64×64/720p/1080p), the 0/1/2/4/8 read-point tick distribution, the 300-tick scene matrix at 720p and
  1080p with versions/COW/flush/encoder and read-point submit/upload/readback/retirement metrics plus the
  per-kind `kinds: name=calls/gpu-calls/sink-us/kernel-us`, per-op `ops: name=calls/gpu-calls`,
  `copy_sources: root/group/layer/snapshot/missing` and `refusals:` breakdowns of `SurfaceStats`, the pool
  watermark against the Horizon budgets (with an optional `gpu-budget` override for the 32/64/128 MiB
  experiments; the sink's command-time textures count against the same surface budget), a forced 4 MiB
  budget proving the CPU fallback, and a `CGACT[TEXT]` parity step that shares the host font composer
  between the sink and the CPU rasterizer. Device loss recovery (§7) stays a manual experiment. The same code runs
  on desktop through `switch/tests/surface_check.rs` (`--ignored --release`, Metal numbers only); it
  showed the CPU `TRANSITION` kernel cost about 6.5 ms per 720p blend on an Apple Silicon host; the
  kernel-time probe later measured it at about 12 ms per 720p and 24 ms per 1080p command, which removed it
  (see the transitions entry below).
- **Sink input uploads**: a CPU-pixel source is uploaded into the sink's own texture cache for the tick
  that used it; `flush()` keeps the tick's sources under an LRU byte budget (32 MiB on Horizon, 128 MiB
  elsewhere) and releases the rest, and an in-tick overflow submits before it evicts. Before this, uploads
  were never released (the cache held the strong reference while `inputs` only kept a `Weak`), which on
  Horizon exhausted nvmap and made deko3d abort with `DkResult_Fail` (`0x367`) in command-heavy scenes
  such as the settings page.
- **Readback failure policy (§7)**: landed. `GpuReadback` is fallible and a failed read is never memoized
  (`Deferred`, `SurfaceVersion::pixels`): the next read retries. CPU kernels that cannot read their GPU
  source keep the old version and report a recoverable diag (command edits, `TRANSITION`, `COPY`, catch-up
  text), `CGINFO` answers the diag, `SAVE` keeps the saved slot and a present-time read keeps the previous
  frame. `yu-gfx/tests/state/surface_store.rs`,
  `yu-render/tests/wgpu/surface_sink.rs` and `yu-engine/tests/capture/readback_failure.rs` pin it with an
  injected failure and a released sink.
- **Resource lifecycle (phase 2)**: landed. Two holders explained the long-session growth on Switch that the
  renderer's `gpu_memory()` could not see. (1) Every text command bound its base texture (the previous
  command's output) through a `wgpu::BindGroup`, and a bind group keeps its `TextureView`'s parent
  `Texture` alive until the group is dropped; the sink's `PipelineCache` groups were only evicted by
  capacity, so a dialogue burst pinned one texture per glyph and the HAL block count climbed toward the
  cache capacity while the `Rc<TexRef>` accounting fell back after `FrameEnd`. (2) Each command materialized
  its own texture at command time and the superseded versions stayed alive until `FrameEnd`, so a 160-draw
  dialogue frame held 160 dedicated deko3d blocks at once. Now bind groups are released by retirement: a
  texture that leaves `LayerSurfaces` (dropped, evicted from the pool, reset) or `TextureCache` (removed,
  evicted, asset or movie replacement) takes its cached groups with it in the same tick, in both the sink and
  the renderer; `WgpuRenderer::pinned_groups()` / `GpuMemory::unaccounted_groups` count the groups that still
  reference a non-live texture and the tests assert zero. `PipelineCache` indexes every cached group by the
  texture ids it names, so the drop is O(retired); the full audit sweep runs only through `pinned_groups()`,
  the debug build's 60-frame log and the tests, never on a frame submit (it cost 1–1.5 ms per CG-switching
  frame when it did). Consecutive text draws share one glyph batch and
  materialize only the observed prefixes (reads, inputs to other ops, and the versions still live at the
  `FrameEnd` flush), so a burst holds its base, its materialized prefix, the pool and the in-flight pair.
  `SurfaceSinkStats` reports `text_deferred`, `text_materialized` and `peak_live_textures`. An `acquire` over
  the surface budget submits the pending encoder and recycles the fence-complete textures once more before it
  refuses. On the Switch HAL `euphoria_switch::deko3d::memory_stats()` counts live MemBlocks by kind and the
  `deko3d_flow::memory` test reconciles it with the mock; with real game data through the mock the 1500-tick
  dialogue run (80-glyph bursts on two layers) peaks at 295 blocks instead of 1780 / 948 MiB, and the
  dialogue phase adds two readbacks. The frame-end flush hands the tick encoder to the renderer, which chains
  it in front of its first submit (one queue submit per rendered frame; `FrameRenderer::settle_surface_sink`
  submits it when the render is skipped), and `CGINFO[ONMOUSE*/COLOR]` reads a 32×32 block of a GPU version
  of at least 32 KiB through `FrozenSurface::read_pixel` instead of the whole texture (small layers keep one
  full read per version; a second distinct block of the same version falls back to one full read, so a
  multi-point query costs at most two sync points). The exact composer's own bind-group cache joins the same
  retirement drain, so every cache that names a texture releases its entry when the texture dies, and every
  renderer frame submit advances the sink's retirement queue, so a version dropped by CGEND in a quiet scene
  reaches the pool without waiting for the next sink command. The HAL shares dialogue-sized images (up to
  2 MiB) in 2 MiB blocks; the real-game mock dialogue peak dropped from 335 to 293 blocks. `GpuBudgets`
  (`WgpuRenderer::gpu_budgets` / `set_gpu_budgets`) makes the eight caps a runtime table, `SurfaceStats::
  cpu_pixels_bytes` counts the CPU pixel memory actually held, and the HAL accounts command memory blocks and
  descriptor slots beside the image, buffer and code blocks, and `block_histogram()` attributes the live
  blocks per kind, size and buffer use. `GpuBudgets::HORIZON` (targets 64 MiB, renderer surfaces 64, sink
  surfaces 96, sink inputs 32, text layers 32, glyph atlas 32, idle textures 8) is derived from the real game
  through the Switch mock on the host — each line is 1.4–3.5× the measured peak (settings page: sink 68.5 MiB,
  renderer surfaces 21.1, targets 18.1) and the whole title → settings → dialogue flow runs under it without a
  `gpu.surface.budget` refusal. `macos-soak --horizon-budgets` then ran every soak scenario on Metal under the
  same table: no refusal, sink peak 74.7 MiB against the 96 MiB line, zero script errors, so the console's
  `memblock probe` curve only confirms the numbers.
  The same attribution found the largest unaccounted holder: the sink's resample table (16 bytes per
  destination pixel, 14.75 MiB at 1280×720) was rebuilt and uploaded on every `SIZE`/`SCALE` and each one
  owned a 16 MiB buffer-pool slab. The mapping is separable, so the table is now per axis (`(w + h) × 8`
  bytes, 16 KiB at 720p, built from the same CPU `axis` kernel so the GPU result stays bit-identical), and a
  dedicated pool slab (one chunk, at least half the idle budget) is destroyed as soon as its chunk returns.
  The settings-page HAL peak went from 258 MiB to 168 MiB with no block above 4 MiB outside the swapchain.
  The same corpus settled the two remaining 🟡 items: 214 of 4600 commands (4.7%) ran the CPU kernel, every
  one a paint, transform or text over a flat-colour `Fill` or a copy of one; the fills now build their GPU
  base with a clear (and a one-pixel copy for the `FILE=""` canvas), which leaves 43 commands (0.9%) — fill
  copies, which the CPU kernel crops as a descriptor without touching pixels, and blank clears — so the CPU
  path's whole-image copy-on-write clone stays as it is, and the
  sink pool misses 1529 times only while the one-time title and settings layers are created — during the 1500
  dialogue ticks it reuses 23 textures and creates 2 — so size buckets would buy nothing.
  step creates dialogue-sized textures in batches on the console to measure the block curve. Deferring
  non-text chains was measured and rejected: across the title, settings and 1500
  dialogue ticks of the real game no layer receives two non-text commands in one tick except one settings
  tick with five `SIZE` commands (`switch/tests/deko3d_flow/chain_burst.rs`). Retiring superseded versions at
  publish time and a mid-tick submit over a live-texture count were measured and rejected as well: the ~1100
  sink textures of the boot tick are the current versions of ~1100 settings layers (the resident bytes stay
  at 14 MiB after the tick), not superseded copies, so neither lever would release them; they are bounded by
  the surface budget and share HAL blocks.

A COPY hands one `FrozenSurface` to both `frozen_pixels` and the destination slot, and its readback closure
owns the `Rc<TexRef>`, so neither `evict_installed` (which exempted snapshots) nor the pool could reclaim it;
on the real game the settings page kept about a thousand textures per open/close until a gfx rebuild. Snapshot
pixels cannot be rebuilt from the command log, so the ledger `SurfaceStats::gpu_snapshot_bytes` /
`gpu_snapshot_versions` (slot versions ∪ `frozen_pixels`, deduplicated by storage identity) is bounded by
`GfxState::set_gpu_snapshot_budget`: at every FrameEnd the coldest gpu-backed snapshots are read back to CPU
pixels and their closures released (`FrozenSurface::release_gpu`), eight per tick at most, so the steady state
keeps only hot snapshots on the GPU and cold ones on the CPU like any other asset. The ledger walks every
GPU leaf under a version — a `Patched` deferred counts its base, a `Composite` counts each input — so a
version never reports zero GPU bytes while holding textures through an inner storage. Reading a snapshot's
pixels alone keeps its GPU copy so the presenter still adopts text versions. The surface pool derives its cap
from the same runtime budget: `LayerSurfaces::acquire` checks the resident total (live, pending and pooled) and
trims the pool to fit, and `recycle` only pools a texture the budget still holds.
**Texture census.** The macOS soak judges `MTLDevice.currentAllocatedSize` and the live HAL counts against the
renderer, and both sides have to be real for that to mean anything. The workspace enables wgpu's `counters`
feature so `Device::get_internal_counters` reports live textures, views, buffers, bind groups and encoders
instead of compiled zeros (the deko3d HAL counts them in its own allocator), and
`WgpuRenderer::texture_census` sums the registries (`surfaces`, `targets`, texture caches, text uploads, glyph
atlas, the sink and both exact composers' scratch) into `registry`/`registry_bytes` beside the idle pools.
`hal_textures − registry − idle_pool` is the number of textures alive in wgpu that no registry explains; the
soak fails when it grows past the swapchain allowance. Two holders were found exactly this way after every
renderer ledger had gone flat on the settings page. First, `SinkShared::any_input_texture` uploaded a `Fill`
transition input without registering it in `fill_inputs` or `uploads`, so the sink's texture cache grew by
one texture per transition until a gfx rebuild; it now goes through the same `fill_inputs` bookkeeping as
`fill_texture` and is released at `flush` with the other cold inputs. Second, the `ExactComposer` bind-group
key stored the scratch id in its `dst_id` slot and the real destination in `scratch_id`, while
`forget_textures` and `audit_groups` only looked at `dst_id`/`src_id`/`mask_id`: a cached group kept its
destination texture and every superseded scratch alive with no audit able to see it. The key now names
`dst`/`scratch`/`src`/`mask`, `forget_textures` matches every slot (both scratch id spellings), replacing the
scratch forgets the groups that referenced the old one, and the audit treats a scratch id other than the
current one as stale. `tests/wgpu/exact_compose_cache.rs` composes into group targets of growing sizes and
fails on the old key. Every queue submission also goes through `GpuContext::submit`, which records
`on_submitted_work_done` flights, caps in-flight submissions at six (waiting for the oldest when the GPU
falls behind) and exposes `queue_flights()`; on Metal the dialogue and settings work never exceeded three in
flight or 4 ms of lag, so the cap is a backstop against a driver backlog pinning encoder trackers.
**Handle types (decision).** `SurfaceVersion` keeps no explicit GPU handle type: a GPU-backed version holds
its texture through the readback closure inside `Deferred::Lazy`, the cache identity stays the storage address
plus its `WeakStorageHandle`, and the audit (`WgpuRenderer::pinned_groups`) — not a generation counter or a
`ResourceRegistry` — guards against stale holders. This is deliberate: every holder the audit enumerates is
released by the retirement drain, the address cannot be reused while a weak handle exists, and the corpus shows
no workload that needs a resource table. The census is what makes the audit falsifiable: a holder it cannot
enumerate shows up as `hal_textures` growing over a flat registry, which is how the composer key defect was
found. Revisit when such a gap appears again or when a second GPU device is introduced.

- **Phase 6 (replay removal)**: landed. `image_log`, `copy_log`, `Op::Image`/`Op::Copy`,
  `PassTarget::Texture`, `ScreenSnapshot`/`screen_snapshots`, the `readers` closure, `baked_images`,
  `pending_baked`, `baked_copies`, `pending_copies`, `image_prefixes`, `snapshot_reads`/`snapshot_meta`,
  `layer_tail`, `CatchUpBudget` and the `SnapshotSource` plumbing are deleted. Every CGACT op executes at
  command time or waits on `GfxState`'s deferred list (`pending_op_count`) until its source pixels or target
  layer exist; the list is retried at `FrameStart` (before the frame is built) and before any later CGACT on
  the same layer, and an op that cannot execute reports an explicit `Unimplemented` diagnostic. Reads wait
  behind queued ops: an image op, `COPY`/`COPY2` or transition whose source (or target subtree) still has a
  queued op is deferred too, and `CGEND`, `LOAD[ID]` and `CG[FILE]` drop the ops queued on the layer they
  reset (`yu-gfx/tests/state/deferred_order.rs`). Edits on a
  layer with pending text run on the text-less version and the text stays pending for read time; a copy of a
  text-bearing source freezes the text-less base and moves the text draws to the target; `PageClear` clears
  the page's text draws. `CompositorFrame.passes` only carries screen/offscreen passes of
  `Op::{Layer, Group, Transition, Mask}`, the wgpu backend has no frame-time image/copy/pixel-op path
  (`prepare_frozen` uploads the frozen versions a frame references), the soft renderer has no `image_op`
  module, and `GfxCapture` reads versions only. Tests that asserted log structure were deleted or moved to
  version/pixel assertions (`yu-gfx/tests/state/{log_pruning,snapshot_index}.rs` pruned;
  `yu-render/tests/wgpu/{recycled_copy,warm_budget}.rs` deleted). `SIZE3`/`SIZE5` and E-mote stay explicit
  `Unimplemented` (zero corpus uses); DIFFUSION and WHIRLPOOL report `Unimplemented` at command time because
  the game corpus never issues them and no command-time kernel exists.

## 9. What to Borrow from Upstream

### Borrow

1. **Semantic documentation**: the upstream report concentrates evidence for the official per-layer current
   surface, W0, COPY2, SIZE, TRIM, LOAD, SWAP, text, and no-replay in §2.0/§12; it can serve as this
   project's semantic review index, but its addresses are only valid for the matching official build
   (`/tmp/yuris-v2/docs/v2-rewrite-report-2026-12-20.md:156-209,809-885`).
2. **On-demand materialization**: `FrozenScene` freezes only layer/snapshot/asset references and materializes
   only when the root/group is actually read or written
   (`/tmp/yuris-v2/crates/yu-gfx/src/surface_session.rs:161-175,300-359`); its R2 data shows only 2
   materializations in 300 frames (`/tmp/yuris-v2/PROGRESS.md:22050-22107`). Landed here as `freeze_composite`
   building a by-reference `Deferred::Composite` (lazy, memoized per group, GPU-executable through
   `gpu_plan()`); the upstream freeze point ("previous update-stage canvas") is superseded by
   `docs/reverse/07-cg-layer-operations.md:126`, and the movie/subtitle overlays join the frozen screen
   (phase 3 above).
3. **Input-version memoization**: the upstream `SurfaceStore` uses `SurfaceVersionId`, a size cache, a
   transition cache, dirty layers, and retired versions
   (`/tmp/yuris-v2/crates/yu-gfx/src/surface_store.rs:186-235`). This project should borrow its "versions are
   the cache key" principle.
4. **Invariants and test scenarios**: borrow the scenario list covering command-time reads, source modification
   not affecting old COPY, group source freezing, repeated text, LOAD cleanup, SWAP identity, TRIM size, etc.
   (`/tmp/yuris-v2/docs/v2-rewrite-report-2026-12-20.md:872-885`).
5. **Performance probe shape**: borrow the metric naming ideas of `commands`, `rewrite_cow_pixel_bytes`,
   `copy_bytes`, `materialize_us`, etc. (`/tmp/yuris-v2/crates/yu-gfx/src/surface_store.rs:52-95`), but
   redefine them around GPU submit/fence/readback.

### Do not borrow

- **Upstream CPU execution as the Switch product path**: the upstream `surface_store.rs` is a CPU pixel
  reference (the file header states it is a CPU reference implementation), and its numbers cannot prove the
  deko3d GPU path is viable (`/tmp/yuris-v2/crates/yu-gfx/src/surface_store.rs:1-8`).
- **Upstream 0.5 ms/frame, 760 KB/frame, 18 ms→60 fps as guarantees for this project or Switch**: they come
  from a specific upstream version, desktop, and scene (`/tmp/yuris-v2/PROGRESS.md:21799-21829,22084-22114`).
- **Copying the upstream `CompositorFrame`/software group materialization interface verbatim**: this
  repository's layering requires `yu-gfx` not to depend on `yu-render`, so GPU handles must cross through a
  sink/opaque id boundary.
- **The old replay's `screen_snapshots`, baked, retry, and prefix as semantics**: their test cases and
  private cache ideas may be borrowed.
- **Official addresses, cross-version behavior, or E-mote conclusions not verified in this project**: the
  address evidence in report §2.0 is only valid for the 0.495 build labeled by the upstream report.

## 10. Open Decisions and Hardware Experiment List

### Decisions needed

1. Whether GPU-only versions may keep a CPU mirror outside SAVE/ONMOUSE/TRIM; recommended: GPU-only by
   default with on-demand readback at read points.
2. Whether `SurfaceCommand` is issued by `yu-gfx` through a synchronously called trait, or the Engine holds a
   standalone SurfaceSession; recommended: a trait boundary, to avoid inverting crate layering.
3. Whether `SIZE3/SIZE5` use a recoverable diag or are disabled per game profile until official evidence is
   complete; recommended: explicit diag + old version kept.
4. Whether the soft renderer stays as a tests-only crate/module; recommended: keep the reference and delete
   the product CPU backend.
5. Whether the version-pool budget is tiered under a fixed 192 MiB cap or configured per Switch profile;
   recommended: profile-driven with a hard cap.

### Required Switch experiments

- Latency breakdown of `flush + fence + MAP_READ` at 1×1/64×64/720p/1080p.
- Frame time and queue ledger watermark with 0/1/2/4/8 read points in the same tick.
- Same-tick semantics and pixels for `COPY2 → SAVE`, `TEXT → CGINFO`, and `RECTPAINT → TRIM`.
- Versions created, COW bytes, upload bytes, readback bytes, and p95/p99 for 300/3000-tick runs each of
  720p/1080p dialogue, menu, full-screen transition, and CG switch.
- Version-pool recycling/re-decode/OOM behavior at 32/64/128 MiB per layer and 192 MiB total.
- Effect of 1/2/3 decode workers on main-thread tick, temperature, power, and frame jitter.
- Recoverability after device loss: rebuild the GPU session, re-upload logical versions, and continue
  LOAD/SAVE.

### Completion criteria

The migration may enter the remove-old-replay phase only when all of the following hold:

- every command-time read point reads either the current version or an explicitly named historical version;
- `SAVE` bytes, `CGINFO` values, TRIM size, COPY2 screen source, LOAD, and SWAP pass comparison against the
  reference;
- hidden-layer, group-source, transition, and movie/external-texture semantics are either tested or
  explicitly tracked;
- desktop GPU, soft reference, Switch cross-check, and the on-device matrix can all report
  version/readback/budget metrics;
- the long-session version watermark stays within budget, and device loss, OOM, zero size, and readback
  failure all follow defined policies.

## 11. Shader parity ledger

Every `yu_shader::plan::Program` (`crates/yu-shader/src/plan.rs`) is listed against the CPU kernel it must
reproduce. `exact` means a test compares GPU readback with CPU pixels on the same inputs with `assert_eq!` on
`rgba`; `bounded` means a test pins the per-channel bound and the reason is recorded here. Test names are
relative to `crates/yu-render/tests/wgpu/`. The command-time rows (`command_parity`, `gpu_sink_*`) also assert
the GPU path really ran: `SurfaceStats::kind_gpu[kind] == 1`, `op_gpu[class] == 1`,
`kind_kernel_ns[kind] == 0`, `SurfaceSinkStats::cpu_fallbacks` unchanged, no readback while the command
executes and exactly one when the pixels are compared, so a CPU fallback cannot pass as parity.
`ScalePsA`/`ScalePsB` were removed on 2027-01-01 together with `ScaleFilter`, `encode_scale` and the display-scale
target: `render_frame`/`render_frame_streaming` always passed `scale = None`, so neither pass had a caller.

| Program | WGSL | CPU reference (file:function) | Parity tests | Verdict | Bound / reason |
| --- | --- | --- | --- | --- | --- |
| `Quad` | `quad.wgsl` | `yu_test_support::soft::render::draw::draw_image` over the `yu_gfx::surface::engine_row` row kernels | `raster_simple::raster_simple_layers_match_exact_output_within_rounding`; `present_parity::raster_quad_layers_stay_within_two_rounding_steps_of_the_soft_reference` | bounded | RGB ≤ 2, alpha ≤ 1 per pixel: the hardware blend unit rounds each of the four stacked layers to nearest (`raster_simple_layers` is the fast path; `ExactCompose` is the byte-exact path). |
| `Paint` | `paint.wgsl` | `yu_gfx::surface::Paint::apply` (`crates/yu-gfx/src/surface.rs`) | `surface_sink::gpu_sink_paint_matches_the_cpu_kernel_and_present_adopts_the_texture`; `gpu_sink_alpha_paint_matches_the_cpu_kernel_and_its_alpha_flag`; `gpu_sink_whole_surface_repaint_matches_the_cpu_kernel`; `command_parity::command_time_programs_execute_on_the_gpu_and_match_the_cpu_kernels` (regioned `RECTPAINT3` alpha 0x80, whole `RECTPAINT3` colour, whole `RECTPAINT2` alpha) | exact | — |
| `Merge` | `merge.wgsl` | `yu_gfx::surface::merge::apply_merge_at_layers` (`merge2 = false`) | `surface_sink::gpu_sink_merge_matches_the_cpu_kernel` (`MERGE`, offsets 0 and (+1,+2)); `command_parity` (`MERGE` 4×2 upper at (−1,+1)) | exact | — |
| `Composite` | `composite.wgsl` | `apply_merge_at_layers` (`merge2 = true`, mode 0); `yu_gfx::surface::merge::apply_bitwise_at` (mode 1 XOR, mode 2 AND) | `gpu_sink_merge_matches_the_cpu_kernel` (`MERGE2`, offsets 0 and (−1,+1)); `command_parity` (`MERGE2` at (−2,−1) and without offset); `program_parity::composite_xor_and_and_match_the_bitwise_cpu_kernel` (modes 1/2 × offsets (−1,+1), (+2,−1), (0,0), (−3,−1)) | exact | XOR/AND have no `SurfaceOp` producer today (CGACT `XOR`/`AND` are `ImageAction::Other` with no surface edit), so their parity is a direct WGSL harness against the CPU kernel. |
| `Lerp` | `lerp.wgsl` | `yu_gfx::surface::blend_transition_images` (`crates/yu-gfx/src/surface/transition.rs`) | `surface_sink::gpu_sink_transitions_match_the_cpu_kernel` (unanchored: blend 0/128/200/255; 5×3 from, 4×3 to, output stride 5, alpha ≠ 255) | exact | — |
| `Transition` | `transition.wgsl` | `transition_into`, `transition2_into` (same file) | `gpu_sink_transitions_match_the_cpu_kernel` (anchored: (+1,+1), (−2,0), (+1,−1); masked with T/TA extremes) | exact | — |
| `Transform` | `transform.wgsl` | `yu_gfx::surface::PixelTransform::apply` (modes 0/1/2); `FrozenSurface::apply_cgact_filter` (`crates/yu-gfx/src/surface/cgact_filter.rs`, modes 3–8 and 16–20); `Meido` mode 3 | `gpu_sink_filters_match_the_cpu_kernel` (14 cases); `filter_exactness::wgpu_cgact_filters_match_soft_on_full_frame`; `filter_exactness::wgpu_wide_rows_and_pixel_alpha_carry_match_soft`; `command_parity` (`HORIZONTAL`/`VERTICAL`/`REVERSE` on 5×3 with alpha ≠ 255) | exact | Mode 9 (float rotation) was removed on 2027-01-01: it had no caller (`SurfaceOp::Transform` only carries `PixelTransform`, `transform_passes` never emits 9) and was 14/16 pixels off the `rotated` kernel at 90°; positive `ROTATION` runs `Program::Rotate`. |
| `Resample` | `resample.wgsl` | `yu_gfx::surface::scale::bilinear` and the nearest axis map (`crates/yu-gfx/src/surface/scale.rs`) | `gpu_sink_scale_matches_the_cpu_kernel` (6 `SIZE`/`SIZE2` cases); `filter_exactness::wgpu_size_scale_chain_matches_soft`; `command_parity` (`SIZE` 3×5 with region (−1,−1)–(6,4), `SIZE2` 7×2, `SIZE2` cropped 6×4) | exact | — |
| `Present` | `present.wgsl` | `yu_test_support::soft::render::sample` (`FilterMode::Linear`, 16.16 weights) | `program_parity::present_is_exact_at_1_to_1_and_within_gpu_filter_rounding_when_scaled` (13×3, 4×11, 2×) | bounded | exact at 1:1; ≤ 1 per channel when scaled because the hardware linear filter quantizes subtexel weights — the documented GPU-filter rounding for scaled screen pixels (`docs/reverse/18-remaining-commands-and-audit.md`, "wgpu scaled-layer screen pixels"). Drawn by the desktop `WindowPresenter` (`wgpu/presenter.rs`, linear sampler) into the swapchain; `PipelineCache::new` skips it because the presenter owns its pipeline. |
| `GlyphMask` | `glyph_mask.wgsl` | `yu_test_support::soft::render::text::apply_layer_text` | `text_gpu::gpu_glyph_atlas_matches_cpu_text_composition` | bounded | opaque base: RGB ≤ 2, alpha ≤ 2; translucent (alpha 128) base: RGB ≤ 24, alpha ≤ 64. The CPU composer rounds glyph coverage twice (glyph → layer, layer → screen) where the GPU composes once; the GPU is authoritative. Measured on Metal: 1 / 17 / 64. |
| `ExactCompose` | `exact_compose_head.wgsl`, `exact_compose_tail.wgsl`, `exact_qword_kernels.wgsl` | `yu_gfx::surface::engine_row` row kernels through `soft::render::draw`; scaled sampling: `soft::render::sample` (integer draws, 16.16) and `sample_subpixel` (f64) | `exact_composite_test::wgpu_exact_compositor_matches_soft_composited_frames` (228 mode × alpha × pixel-alpha cases); `wgpu_exact_compositor_matches_soft_on_carry_and_subpixel_stress`; `wgpu_exact_compositor_matches_soft_on_overlapping_multi_pass_sequences`; `exact_carry::masked_carry_survives_segments_rows_and_odd_tails`; `frozen_gpu_composite::gpu_composites_deferred_snapshot_with_paint_patches_without_cpu_bake`; `present_parity::exact_compose_integral_scaled_linear_sampling_matches_soft_for_both_carries` (2×, 3×, flipped −2×, clipped, both carries × Normal/Add/Screen); `present_parity::exact_compose_subpixel_scaled_linear_sampling_stays_within_one_step_of_soft_for_both_carries` (1.5×, 0.5×, 1.3×, 0.7×, ±2.25×, fractional positions) | exact (unscaled and integer-scaled); bounded (subpixel-scaled) | Integer scaled draws are byte-exact through the 16.16 `fixed_axis` map. Subpixel draws stay within 1 per channel: the shader evaluates the bilinear weights in f32 where `sample_subpixel` uses f64, the GPU-filter rounding documented for screen pixels in `docs/reverse/18`. 2027-01-01 fix: the subpixel sum used WGSL `round`, which naga lowers to MSL `rint` / GLSL `roundEven` (half-to-even), so exact `.5` ties landed one below the CPU's half-away-from-zero; it now uses `floor(v + 0.5)`. |
| `Size4` | `size4.wgsl` | `yu_gfx::surface::scale::size4` | `gpu_sink_size4_matches_the_cpu_kernel` (5 cases); `command_parity` (ratio-2 1×2, general 3×3 with region (−1,0)–(2,2), general 3×1) | exact | — |
| `Rotate` | `rotate.wgsl` | `yu_gfx::surface::rotation::rotated` | `gpu_sink_rotation_matches_the_cpu_kernel` (0/90/180/270/45/30/200/1°); `command_parity` (90/45/200/1° on 5×3) | exact | — |
