# GPU rendering

Design record for the three GPU subsystems this repository owns: the command-time **surface model** that gives
every layer an immutable pixel version (`yu-gfx`), the **shader pipeline plan** that single-sources every shader
program for four offline compilers and the runtime (`yu-shader`), and the **deko3d HAL** that runs the shared
`WgpuRenderer` on Switch. Public API contracts live in [RUST-API.md](RUST-API.md); build, packaging and the
on-device self-checks live in [BUILD.md](BUILD.md#gpu-rendering-and-presentation).

## Surface model

### Decision

Every CGACT pixel command executes when the command runs. `yu-gfx` publishes a new immutable `SurfaceVersion`
for the target layer before the command returns; an optional `SurfaceSink` (`WgpuSurfaceSink` on every GPU host)
records the work into one command encoder per tick, and only synchronous read points (`SAVE`,
`CGINFO[ONMOUSE*/COLOR]`, `TRIM`, screen copies, debug export) submit early and read back. This is route C of
the original three-way choice:

| Route | Prerequisites | Main risks |
| --- | --- | --- |
| A. Keep the replay log and keep patching | Maintain `image_log`/`copy_log`, reader closures and baked tables; replay at every command-time read | State scattered per layer name, so SWAP/CGEND/LOAD keep producing binding errors; unbounded long-term cost |
| B. Catch-up freeze | Bounded replay for layers on the GPU path plus the CPU frozen-surface cache | A second pixel source of truth; same-tick COPY→SAVE, TRIM and group sources still need compensation |
| C. Command-time GPU surface model (chosen) | Versioned surfaces, one encoder per tick, flush/readback at read points, COW version pool | COW/version-retirement and fence mistakes pollute snapshots or exhaust memory; mid-tick readback jitter |

Route C landed in phases 0–6: contracts, the CPU store, the wgpu sink, filters, resize, transitions, text,
W0/groups, `SIZE4`/rotation, Switch adaptation and replay removal. The replay log, baked tables, retry pass,
whole-frame screen snapshots and the `readers` closure are gone; `CompositorFrame.passes` carries only screen and
offscreen passes of `Op::{Layer, Group, Transition, Mask}`, and the renderer uploads every frozen version a frame
references. `SIZE3`/`SIZE5` and E-mote stay explicit `Unimplemented` (zero corpus uses); DIFFUSION and WHIRLPOOL
report `Unimplemented` at command time because no command-time kernel exists.

### Data model

```rust
pub struct SurfaceKey { pub layer: LayerId, pub epoch: u64 }
pub struct SurfaceVersionId(u64);
pub enum SurfaceSource { Version(SurfaceVersionId), Texture(TextureRef) }
pub struct SurfaceVersion {
    pub id: SurfaceVersionId, pub key: SurfaceKey, pub seq: u64, pub kind: SurfaceCommandKind,
    pub sources: SmallVec<[SurfaceSource; 2]>, pub snapshot: Option<CopyId>,
    pub content: Rc<FrozenSurface>,
}
pub struct SurfaceCommand { pub seq: u64, pub target: SurfaceKey, pub op: SurfaceOp, pub sources, pub result }
```

- `SurfaceStore` (one per `GfxState`, reached through `SurfaceRegistry`) holds a slot per layer: `epoch`,
  `SurfaceAuthority::{Legacy, Resident}`, the current version and an LRU stamp. A layer is `Legacy` until its
  first command-time read or edit installs a version; every publish makes it `Resident`. `LOAD[ID]`, CGEND and a
  CG file reset bump the epoch, `SWAP` exchanges slots, and `FrameEnd` retires published versions whose
  snapshot no longer backs the layer texture. Installed (catch-up) versions are evicted LRU beyond 32 MiB;
  published versions stay pinned by their layer.
- `content` is a `FrozenSurface` (`Fill` or `Asset`) over a `PixelStorage` that is either `Ready(Rc<Texture>)`
  (CPU pixels) or `Composite(Rc<Deferred>)`: a lazy GPU surface (`Deferred::Lazy`, whose readback closure is the
  sink's `GpuReadback`), a frozen screen/group composition (`Deferred::Composite`), or a composite with paint
  patches (`Deferred::Patched`). Storages are shared between versions and cloned on write, so a `COPY` result or
  a `SAVE` in flight keeps its pixels after the source is edited; `cow_bytes` counts the shared bytes a publish
  replaces.
- `PixelStorage::storage_identity()` (the `Rc` address) is a cache key only together with its
  `WeakStorageHandle`, which pins the allocation so no cache can observe the address again after the storage
  dies. `SurfaceVersion` deliberately carries no explicit GPU handle type; the bind-group audit
  (`WgpuRenderer::pinned_groups`) plus the texture census, not a generation counter, guard against stale
  holders. Revisit when a second GPU device is introduced.
- `SurfaceOp` carries the owned parameters of every edit class (`Repaint`, `Filter`, `Merge`, `Scale`,
  `ScaleHundredths`, `Size4`, `Rotation`, `Resize`, `Transform`, `Copy`, `Transition`, `Text(TextDraw)`,
  `Glyph`, `Meido`, `Mask`, `Load`, `PageClear`, `CatchUp`); `SurfaceCommandKind` (13) and `SurfaceOpClass` (18)
  index the per-kind counters. The `SurfaceCommand` journal is per tick with a 4096 cap (it drops its oldest
  half when full).
- Movies are not a separate version kind: a `TextureRef::Movie` layer resolves through
  `GfxState::set_movie_loader`, so `COPY`/`CGACT` on it decode the current frame at command time, and `YMV`
  frame changes reset the slot epoch.

### Command-time execution

1. **Sink protocol.** `SurfaceSink::execute(&command, &[SurfaceInput])` runs before the CPU kernel and answers
   `SurfaceOutcome::Cpu` (kernel runs) or `Gpu(GpuSurface)` (kernel skipped; the sink built the version's
   storage through `gpu_surface`). `published(&command)` binds the final version id and `flush()` runs at
   `FrameEnd`. `SurfaceInput::Frame(Rc<CompositorFrame>, PassTarget)` hands a frozen presentation frame to the
   sink for screen and group copies. `SurfaceSink::supports(&SurfaceOp)` selects sink or kernel for filters;
   either way the filter executes at command time.
2. **One encoder per tick.** The sink appends vertex data per command; a read point submits the tick encoder
   before `ReadbackCache::read_now`. The frame-end `flush()` does not submit: it materializes the live text
   prefixes and hands the encoder to the renderer, whose first submit chains it in front of its own command
   buffer (one queue submit per rendered frame); `FrameRenderer::settle_surface_sink` submits it when the
   render is skipped. Blocking reads wait on the `SubmissionIndex` with a 5 s timeout (`READBACK_WAIT_TIMEOUT`)
   and answer a recoverable `platform.gpu.readback` diag; a failed read is never memoized.
3. **Copy-on-write.** A GPU-handed version skips the CPU kernel; every CPU reader (reads, queries, later CPU
   edits) goes through one memoized readback, and present adopts the sink's texture by storage identity
   (`TextureCache::insert_frozen_gpu`) so nothing is uploaded twice. A CPU kernel that cannot read its GPU
   source keeps the old version and reports a recoverable diag.
4. **Ordering.** An op whose source or target has no pixels yet waits on `GfxState`'s deferred list, retried at
   `FrameStart` and before any later CGACT on the layer; reads wait behind queued ops, and `CGEND`,
   `LOAD[ID]` and `CG[FILE]` drop the ops queued on the layer they reset. Edits on a layer with pending text run
   on the text-less version and the text stays pending for read time.
5. **Text.** `CGACT[TEXT]` freezes glyph placements at command time. Consecutive draws share one glyph batch
   and each command publishes a prefix of the placements over its base; a prefix materializes on the GPU only
   when observed (a read, an input to a later op, or still live at `FrameEnd`), so a burst of N draws
   allocates one texture per observed prefix. The engine owns one `TextComposer` shared by present, the sink
   and the CPU rasterizer (`FrameRenderer::adopt_text_composer`). The GPU glyph pipeline is the authority for
   version pixels; byte parity with the CPU composer is not a gate.
6. **Hidden layers** are not skipped: hiding only changes the present set, and every real operation still
   resolves its parameters and publishes a version. Deferring non-text chains, retiring superseded versions at
   publish time and a mid-tick submit over a live-texture count were measured on the real game and rejected
   (`switch/tests/deko3d_flow/chain_burst.rs`).
7. **Budgets gate the sink.** An `acquire` over the surface budget first recycles fence-complete textures, then
   submits the pending encoder and recycles again before it refuses; a refusal runs the CPU kernel and counts
   a `budget_refusals`. CPU-pixel source uploads live in the sink's own texture cache under an LRU byte budget
   (32 MiB on Horizon, 128 MiB elsewhere); before that budget existed uploads were never released and
   command-heavy scenes exhausted nvmap on Switch (`diagAbortWithResult 0x367`).

### Op routing

| `SurfaceOp` | GPU sink | CPU kernel when |
| --- | --- | --- |
| `Repaint` (`RECTPAINT`/`2`/`3`), region `Filter { RectPaint* }` | base blit plus the paint quad (`Program::Paint`, `alpha_only` for `RECTPAINT2`) | zero-size canvas |
| whole-surface `Filter` (SEPIA, MONO, SAIDO, AKARUSA, MOSAIC, RASTER/2/3, BLUR/2/3), `Meido` | `Program::Transform` with the frame path's mode codes | BLUR4 (multi-scale) and region filters other than RectPaint |
| `Transform` (HORIZONTAL/VERTICAL/REVERSE) | `Program::Transform` modes 1/2/0 | — |
| `Merge` (`MERGE`/`MERGE2`) | `Program::Merge` / `Program::Composite` mode 0 | — |
| `Scale`, `ScaleHundredths` | `Program::Resample` with per-axis map tables | — |
| `Size4` | `Program::Size4` | — |
| `Rotation` | `Program::Rotate`; the negative-angle fill is a constant `0xcc` clear | — |
| `Resize` | gray-transparent clear plus the clipped base blit | — |
| `Copy` | clear plus region blit; `cgact_copy` asks the sink before freezing | — |
| `Transition` | `Program::Lerp` / `Program::Transition` over `[base, from, to, (mask)]` | source unresolved or output has pending text: recoverable diag, output keeps its pixels |
| `Text` | glyph batch over the base prefix | sink refusal, then the CPU rasterizer, then a pending draw |
| `Glyph`, `Mask`, `PageClear`, `Load`, `CatchUp` | — | always (no GPU work) |

A paint, transform or text over a `Fill` source runs on the GPU: `SinkShared::fill_texture` builds the base
from the fill alone (a uniform fill is one `clear(rgba)`; the `FILE=""` canvas is `clear(padding)` plus a
one-pixel copy), so nothing is materialized on the CPU or uploaded. On the real game the only CPU fallbacks
left are fill copies (the kernel crops a fill as a descriptor, no pixels) and blank clears that never reach
the sink.

### Read points

| Read point | Behavior |
| --- | --- |
| `SAVE[ID]` | `processed_layer_pixels` (pending text painted on top), then `layer_surface`, then the frozen snapshot the layer's `TextureRef::Snapshot` points at; a GPU-backed version reads back through its lazy storage. There is no copy chain. |
| `CGINFO[ONMOUSE*/COLOR]` | `FrozenSurface::read_pixel`: a GPU version of at least 32 KiB reads a 32×32 block through `GpuRegionRead` and memoizes it; a second distinct block of the same version falls back to one full read, so a multi-point query costs at most two sync points. `Some(Err)` answers the diag. |
| `TRIM` | Always command-time: materializes a `Legacy` target first so the crop is complete when the command returns. `readback/trim.rs` keeps the band-scanning `trim_bounds` helper. |
| `LOAD[ID]` | `GfxState::install_captured` installs the pixels as the version in a new epoch (`SurfaceOp::Load`) with text and glyph chains cleared; no PNG round trip. |
| Debug export | `WgpuRenderer::dump_layers` enumerates materialized layers and snapshot refs; `GfxState::surface_table()` lists every slot; `yu-devtools`' `wgpu_probe` prints the version table beside the pass counts. |

### Screen and group copies

The official engine recomposes the whole root tree at the entry of a group-ID `CGACT`, before the pixel op
(`docs/reverse/07-cg-layer-operations.md`, `0x42708a..0x4270d8`), so `COPY2 :/W0/` freezes the composition
as it stands at the command — neither the back buffer nor the previous update-stage canvas. `freeze_composite`
retries pending ops, materializes children with pending text through one read, skips children without a texture
and composes the rest (a subtitle overlay goes over the tree; a movie overlay takes the tree's place) into an
independent `Deferred::Composite`. With a sink, `GfxState::freeze_frame` first hands the presentation frame by
reference as `SurfaceInput::Frame` and the sink renders the offscreen passes and the target pass with its own
`ExactComposer`, so fractional positions, any `FBX`/`FBY` scale, masks, clips and nested children freeze exactly
as present shows them (`surface_sink/transition::frozen_screen_matches_the_presented_frame_with_fractional_scaled_and_nested_layers`).
Only a hidden main window still defers the copy. The structural refusals (`FreezeRefusal::permanent`) report
`Unimplemented` once and the copy is dropped; the rest are retried every `FrameStart`.

Evidence for the command-time reading (2027-01-01, high confidence): the handler entry above; the Unicorn oracle
`reverse/scripts/run_screen_copy_timing.py` on `game/euphoriaHD.exe` (after `CG[ID=FG E=0]` the copy is the
composition without FG, after `CGACT[ID=FG RECTPAINT=1]` it is the repainted composition —
`reverse/evidence/screen_copy_timing_vectors_game{,_diff}.json`); and the corpus: `reverse/scripts/run_w0_copy_sites.py`
(`reverse/evidence/w0_copy_sites{.tsv,.json}`) shows five of the eight `CGACT[COPY2=1 ID=":/W0/"]` sites change
visible layers in the same tick right before the capture and rely on those changes being included.

### Presentation

- Present input is the layer tree of current versions plus the group and transition from/to/mask versions.
  Exact compose is the default precise path (`RenderTuning.exact_compute` defaults to `true`).
- `raster_simple_layers` routes a layer draw to hardware blending when `blend == Normal && !transition_mask`;
  `pixel_alpha` is not part of the test. Without pixel alpha the constant-colour blend is the CPU alpha formula
  (`RenderKey::ConstantBlend`); with pixel alpha the hardware blend rounds differently (`RenderKey::Quad`). It
  defaults to off on every host, Switch included; only the `gpu-check`/`surface-check` self-checks and the
  `deko3d_flow` tests turn it on. Offscreen passes drop the fast path when a layer reads their target with
  `alpha_aware`. `raster_simple` pins at most 2 RGB steps over four stacked layers and 1 alpha step on pixels
  an alpha-aware layer leaves uncovered.
- `screen_prefix_reuse` keeps the persistent screen target and, when the frame's draw list starts with the
  whole previous draw list, redraws only the appended layers (`Load` instead of `Clear`). It is a present
  optimization only and carries no read semantics.
- Group offscreen is a cacheable version result: reused while the group subtree's versions are unchanged.
- Text always renders through the GPU glyph atlas; a plain-tint glyph (equal `COLOR`/`COLOR2`, no outline,
  shadow or rotation) is uploaded once as 8-bit coverage and tinted in `glyph_mask.wgsl`.

### Resource lifecycle

- Bind groups are released by retirement. A `wgpu::BindGroup` keeps its `TextureView`'s parent `Texture`
  alive, so a texture that leaves `LayerSurfaces` (dropped, evicted, reset) or `TextureCache` (removed,
  evicted, asset or movie replacement) takes every cached `PipelineCache` and `ExactComposer` bind group that
  named it in the same tick. Before this, a dialogue burst pinned one texture per glyph and a 160-draw frame
  held 160 dedicated deko3d blocks. `PipelineCache` indexes every cached group by texture id (`texture_refs`),
  so the drop is O(retired); the full audit sweep (`pinned_groups()`) runs only in the debug build's 60-frame
  log and the tests — it cost 1–1.5 ms per CG-switching frame when it ran on every submit. Every renderer frame
  submit advances the sink's retirement queue, so a version dropped by CGEND in a quiet scene reaches the pool
  without waiting for the next sink command.
- The texture census makes the audit falsifiable. The workspace enables wgpu's `counters` feature and
  `WgpuRenderer::texture_census` reads the `GpuPixels` registry into `registry`/`registry_bytes` (one entry per
  texture id, however many handles wrap it), the bare owners into `parked` (the screen and offscreen
  `RenderTarget`s, the glyph atlas pages and the exact composer scratch, which no handle holds) and the idle
  pools into `idle_pool` (the texture cache's and the sink's idle slabs plus the surface pool and its
  retirement queue); `hal_textures − registry − parked − idle_pool` is the number of live textures no ledger
  explains, and the macOS soak fails when it grows past the swapchain allowance. `owned_texture_ids()` is the
  union of the three and is what the bind-group audits and the asset-cache version retention treat as live.
  Two holders were found this way:
  `SinkShared::any_input_texture` uploaded a `Fill` transition input without registering it (now part of the
  `fill_inputs` bookkeeping), and the `ExactComposer` bind-group key stored the scratch id in its `dst_id` slot
  while `forget_textures`/`audit_groups` only looked at `dst_id` (the key now names `dst`/`scratch`/`src`/`mask`
  and `tests/wgpu/exact_compose_cache.rs` fails on the old key).
- Every queue submission goes through `GpuContext::submit`, which records `on_submitted_work_done` flights
  and waits for the oldest once six are pending (`queue_flights()`); on Metal the dialogue and settings work
  never exceeded three in flight.
- The sink's resample table is per axis (`(dst_w + dst_h) × 8` bytes, 16 KiB at 1280×720), built from the CPU
  `axis` kernel so the GPU result stays bit-identical; the earlier per-pixel table was 14.75 MiB at 720p and
  owned a 16 MiB buffer-pool slab per `SIZE`. `ReadbackCache` buffers only grow (256 KiB granularity) and the
  sink vertex buffer shrinks back to 64 KiB after 16 submits without a write.
- A `COPY` hands one `FrozenSurface` to both `frozen_pixels` and the destination slot, and its readback closure
  owns a `GpuPixels` share of the texture. The GPU snapshot ledger (`SurfaceStats::gpu_snapshot_bytes`/
  `gpu_snapshot_versions`, deduplicated by storage identity and walking every GPU leaf under a version) is bounded by
  `GfxState::set_gpu_snapshot_budget` (64 MiB on hosts, 16 MiB on Horizon): at every `FrameEnd` the coldest
  GPU-backed snapshots are read back to CPU pixels, at most eight per tick, so hot snapshots stay on the GPU and
  cold ones on the CPU.
- Every decoded `Texture` is held through `yu_gfx::Pixels`, the one type allowed to name `Rc<Texture>`
  (`crates/yu-gfx/src/surface/pixels.rs`; the style checker rejects the raw handle anywhere else). `Pixels`
  has no `Clone`: `share()` is the only copy and records `Location::caller()` in a thread-local registry, so
  `pixel_registry()` attributes every live decoded texture to the call sites holding it (count and bytes per
  `file:line`) without heap forensics, and `pixel_bytes_in(path)`/`pixel_textures_in(path)` select the
  textures held from one crate. Weak handles go through `WeakPixels`, whose `upgrade()` registers like a
  share; the macOS soak reports the registry totals and the ten largest holder sites. Holder sites are
  interned once into a thread-local table (`yu_gfx::pixels::Site`, a `u32`), so both registries keep a small
  `(Site, count)` array per texture and compare no strings on the hot path. `#[track_caller]` does not cross
  closures: a share taken inside a `map`/`filter` closure is attributed to that closure's line, so a helper that
  must attribute to its caller takes the share in its own body.
- GPU textures go through the same registry: `Rc<TexRef>`/`Weak<TexRef>` are named only in
  `crates/yu-render/src/wgpu/surfaces/pixels.rs`, every other module holds a texture through `GpuPixels`
  (`share()`, `weak()`, `take_exclusive()`, `Deref<Target = TexRef>`; the style checker rejects the raw handle),
  and `gpu_pixel_registry()`/`gpu_pixel_holders_by_id(id)` attribute every live texture to the call sites
  holding it. `WgpuRenderer::texture_registry()`/`texture_holders(id)` read it, `SurfaceSinkStats::
  held_textures`/`held_bytes` are the shares captured by the readback closures in
  `surface_sink/readback.rs`, and the per-subsystem `holds_texture`/`live_texture_ids`/`visit_textures`
  walks are gone. The macOS soak reports `gpu_pixel_textures`/`gpu_pixel_bytes` and the ten largest GPU
  holder sites.
- Every share states why it holds the texture: `share_as(HoldKind)` with `Cache` (asset, prefetch,
  text and movie caches, the catch-up entries), `Snapshot` (frozen versions, `frozen_pixels`,
  `FrozenSurface::shared`), `LiveSurface` (the current layer content and its memos, pool allocations,
  uploaded text targets), `Transient` (plan keepalive, bases, crops, command inputs) or `Readback`
  (readback closures, region results, CGINFO reads); `share()`/`new()` default to `Transient`. The
  holder entry is `(Site, HoldKind)`, so one `#[track_caller]` bridge may legitimately serve several
  kinds; `pixel_registry()`/`gpu_pixel_registry()` report textures and bytes per kind, the macOS
  soak writes `pixel_kind_*_bytes` and judges live malloc beyond the cache and snapshot kinds only,
  and the debug build asserts at every `FrameEnd` (and after every renderer submit) that no
  `Transient` handle survived the frame. Eviction follows the kinds: a `TextureStore` entry is
  evictable and a frozen version reloadable unless a `LiveSurface` holder pins the pixels, so two
  caches sharing one texture no longer pin each other. A memo stored inside a `#[track_caller]`
  function must take its share through a plain helper, or the holder is attributed to the caller.
- The CPU side has the same ledger as the GPU one: `SurfaceStats::cpu_pixels_bytes`/
  `cpu_pixel_storages` are the registry's bytes and count of textures held from `yu-gfx` as `Snapshot` or
  `LiveSurface` (a command-time `COPY` freezes the decoded asset itself, 5 MiB per 1280×1024 CG). The
  engine's auxiliary `TextureStore` (the gfx asset loader, the VM texture sampler and layer capture) runs
  `begin_frame()` at the start of every engine tick so its 16 MiB budget is enforced like the renderer's
  cache, and the prefetch pool publishes every decoded pixel to the shared `ResidentAssets` on insertion.
  Residency is tiered by the read clock
  (`FrozenAsset::read_at`, stamped by `pixels()`/`read_pixels()`, by `Deferred::read_region`, and by
  `FrozenSurface::note_read()`, which the presenter calls for every snapshot it uploads). L0 is every leaf read
  within the warm window (`DEFAULT_PIXEL_WARM_TICKS` = 2 ticks, because FrameEnd enforcement precedes the
  presenter's read within a tick, so a one-tick window would evict what the next frame presents); L0 is never
  evicted and `SurfaceRegistry::cpu_pixel_tiers` reports it as `cpu_hot_bytes`. Everything older is L2, and
  when the ledger exceeds the budget at most eight cold holders per tick become a lazy reload — but only leaves
  whose rebuild the registry can reproduce and whose memory the eviction actually frees: `FrozenAsset::decoded`
  pixels (set by `ResidentAssets::freeze` alone, cleared by every pixel edit) that no store holds any more
  (`ResidentAssets::held_addresses()`; the stores' own budgets govern the rest) and `Patched` chains over them.
  Painted, scaled, composited and captured results stay resident; a materialized `Deferred::Composite` drops its
  plan (`take()`), because retaining it pinned every input's GPU texture through the readback closures (4,029
  bind groups on retired textures and 1,402 HAL textures beyond the ledger in
  `target/macos-soak-evidence/l0-measure-3`); a `Deferred::Lazy` readback result is never CPU-evicted, because
  its rebuild is a synchronous GPU read (evicting the cold ones every tick cost 345 readbacks/s and +7 ms per
  tick in `l0-measure-6`). The GPU snapshot ledger governs those versions instead. Over the smoke tier nothing
  is evicted in practice: every decoded CG stays store-held and every readback result stays lazy, so the
  eviction path fires 0 times (`cpu_pixel_evictions`, `l0-final-host`).
- `GfxState::set_cpu_pixel_budget` pins the budget; otherwise it derives from a 600-tick sliding window of the
  bytes read per tick (`SurfaceRegistry::cpu_pixel_hot_peak`: every `read_pixels`/`pixels`/`read_region` read
  and every snapshot the presenter uploads is noted per leaf for the tick, so a composition that is retired at
  the next FrameEnd still counts): `max(peak × 1.5, 1 MiB)` clamped to `CPU_PIXEL_BUDGET_CAP_BYTES` (64 MiB on
  hosts, 16 MiB on Horizon). Over the smoke tier a quiet tick reads 0–1.3 MiB and the settings page reads
  31 MiB in one tick (11.9 MiB of it still resident when sampled, soak column `l0_resident_bytes`), so the
  derived budget sits at 47 MiB after that and at the 1 MiB floor in idle scenes; the live set peaks at 14 MiB.
  When the L0 set exceeds the derived budget and the platform cap cannot grow it further the tick reports
  `surface.pixels.l0_over_budget`.

### Residency tiers

Every cache is assigned to one tier by what reads it and what a rebuild costs. The hot sets were measured on
the native Metal host over the smoke tier (`macos-soak`, columns named below; `target/macos-soak-evidence/`):
the "Hot sets" and "Residency counters" tables in `report.md` reproduce them for every run.

| Cache | Tier | Read clock | Rebuild | Measured hot set | Live peak | Budget |
| --- | --- | --- | --- | --- | --- | --- |
| Frozen CPU pixels under versions | L0 read within two ticks, L2 the rest (nothing is L1: a leaf is either warm or evictable) | `read_at` within `DEFAULT_PIXEL_WARM_TICKS`, every read noted per tick | decode (store-released) or GPU read (never) | 0–1.3 MiB p50, 31 MiB read in the busiest tick, 11.9 MiB resident peak (`l0_resident_bytes`, `cpu_pixel_hot_peak`) | 14 MiB | derived (47 MiB after the peak), cap 64/16 MiB |
| GPU-backed snapshots | GPU ledger | — | readback | 36.6 MiB peak (`gfx_gpu_snapshot_bytes`) | 36.6 MiB | 64 MiB hosts, 16 MiB Horizon |
| Asset cache (`TextureStore`) | L0 keys resolved this frame, by the frame, or held by versions; L1 the rest; L2 evicted LRU | `touched_frame`, `used` | decode, 6.0 ms mean per CG (`aux_sync_decode_us`/`aux_sync_loads`) | 4–19 keys, 0.8–5.6 MiB per frame (`asset_frame_touches`, `asset_frame_touch_bytes`) | 34.6 MiB at 32 MiB, 69.3 MiB at 384 MiB (`texture_store_bytes`) | 32 MiB: the sweep 384/128/64/32 MiB evicted nothing above 32; at 32 MiB the whole smoke tier evicts 284 keys and remigrates 53 (0.09/s, `l0-final-host`) with tick p95 medians unchanged |
| Command-time store (`auxiliary_store`) | mirrors the asset cache through `ResidentAssets` | — | decode | 140 synchronous loads in skip (12.7 ms/s on the main thread, `aux_sync_loads`; the prefetch pool never holds the runtime-valued `CG[FILE]` keys the script loads, so `aux_adoptions` stays 0) | shared bytes only (`aux_exclusive_bytes`, 13 MiB peak) | 16 MiB cap, exclusive entries only |
| Prefetch pool | L2 (speculative) | insert order | worker decode | prewarm 0.5 MiB/s promoted; 57 hits over the smoke tier after the static scan, which only sees constant `CG[FILE]` keys (`prefetch_hits`, 538 LRU yields) | 30.8 MiB peak at 32 MiB, formerly 191 MiB of mostly unused decodes at 192 MiB | 32 MiB: the prewarm set needs 30.5 MiB at once |
| PCM cache | L2 | — | decode | 0 loads over the smoke tier (`pcm_hits`, `pcm_decodes`; all audio is Ogg-streamed) | 0 | 0 |
| Renderer/sink `TextureCache` idle pools | L2 | — | `create_texture` | 8 hits in 5,384 uploads at 26–71 MiB (`idle_pool_hits`, `idle_pool_misses`) | 64 MiB | 0 MiB |
| Sink `LayerSurfaces` pool | L1 | fence recycle | `create_texture` | 67–100% of acquires in dialogue/skip (`sink_pool_reused`) | within the sink surface budget | unchanged |
| Glyph sheet block cache | L1 | `last_use` | zlib block | 95–100% hits, 42 blocks (`glyph_sheet_hits`) | 2.6 MiB | unchanged |
| GPU glyph atlas | L1 | generation | rasterize + upload | 50–94% hits, 4,443 glyphs in skip (`atlas_hits`) | 13 MiB (`gpu_text`) | 32 MiB |

Two defects the measurements exposed and fixed: the prefetch pool stopped requesting once full (`break` on
the budget check, so 191 MiB of warm-up decodes sat unconsumed for 550 s; it now yields its coldest entry to a
nearer request), and the scan window was anchored at `pc = 0` instead of the task's `pc`. The pool still only
serves the constant-key prewarm because most `CG[FILE]` values are runtime expressions the scan cannot read.

### GPU budgets

`GpuBudgets` (`WgpuRenderer::gpu_budgets` / `set_gpu_budgets`) is a runtime table of eight caps;
`gpu_memory_cap()` is their sum plus the per-surface (`MAX_SURFACE_BYTES` × 4) and vertex
(`VERTEX_BUDGET_BYTES` = 16 MiB × 2) allowances. `GpuBudgets::HORIZON` is applied on Horizon in
`WgpuRenderer::new_with_context_and_tuning` and referenced by the `cfg(target_os = "horizon")` constants. The
host peaks are the smoke-tier maxima over dialogue, skip, config, save/load, cg mode, title and mixed
(`l0-measure-baseline`); the Horizon column is the peak under the table itself in `macos-soak --horizon-budgets`
(`l0-final-horizon`), which runs every scenario on Metal with zero `gpu.surface.budget` refusals.

| Cap | Horizon | Elsewhere | Host peak (MiB) | Peak under the table (MiB) |
| --- | --- | --- | ---: | ---: |
| targets (`TargetSet`) | 64 MiB total, 32 MiB per target | 2 GiB total, 128 MiB per target | 32.4 | 32.4 |
| renderer surfaces (`LayerSurfaces`) | 64 MiB total, 32 MiB per surface | 2 GiB total, 128 MiB per surface | 15.3 | 15.3 |
| sink surfaces | 96 MiB | 2 GiB | 93.1 | 91.0 (the cap binds: the pool recycles to stay under it) |
| texture store | 32 MiB | 32 MiB | 34.6 CPU / 26.4 GPU | 31.6 CPU |
| sink input uploads | 32 MiB | 128 MiB | 15.6 | 15.6 |
| text layers | 32 MiB | 128 MiB | 13.0 | 13.0 |
| glyph atlas | 32 MiB | 32 MiB | 13.0 | 13.0 |
| idle texture pools (renderer and sink, one each) | 0 MiB (2 per size kept by count) | 0 MiB (8 per size kept by count) | 0 | 0 |

The host peaks are the smoke-tier maxima in `l0-final-host` and the last column the maxima in
`l0-final-horizon` (`macos-soak --horizon-budgets`, every scenario on Metal under `GpuBudgets::HORIZON` with the
sink resident under its 96 MiB cap and every recycle checkpoint within 110% of its first sample). The targets,
renderer surfaces, sink surfaces, sink inputs, text layers and glyph atlas rows keep the console values the
Switch mock validated (settings page: sink 68.5 MiB, renderer surfaces 21.1 MiB, targets 18.1 MiB; 1.4–3.5× the
host peaks above); the two pool rows are stated as counts because the console's `memblock probe` curve is still
the missing evidence for them. The Horizon GPU snapshot cap (16 MiB) and the Horizon CPU pixel cap (16 MiB) are
`cfg(target_os = "horizon")` constants, so the Metal run exercises the derived budgets but not those two caps.

### Failure policy

| Failure | Detection | Policy |
| --- | --- | --- |
| Device loss | `dkQueueIsInErrorState` at submit/present; a `dkFenceWait` error answers `Lost`; wgpu `PollError` | The renderer is dropped and rebuilt on a new device (`surface_sink/lifecycle::a_destroyed_device_turns_the_next_frame_into_a_diag_and_a_new_device_recovers`); half-finished versions are never published and the last stable version stays |
| Memory exhaustion | `OutOfMemory` under the pipeline/creation error scopes; deko3d aborts on an nvmap failure (`0x367`) | Recycle the fence-complete pool first, then run the CPU kernel; a failed command keeps the old version and logs a recoverable diag; never install an empty texture |
| Zero-size layers | `GpuContext::check_dimensions` and the readback reject 0×0 | No GPU texture; readback returns empty or a defined `-1`; drawing is skipped and the version state is recorded |
| Readback failure or timeout | map/poll errors, `platform.gpu.readback` after 5 s, a released sink (`gpu.surface_sink.released`) | Never memoized; a kernel keeps the old version, `CGINFO` answers the diag, `SAVE` keeps the saved slot, a present-time read keeps the previous frame |
| COW version leak | `resident_bytes`, `pinned_bytes`, `cpu_pixels_bytes`, `gpu_snapshot_*` watermarks | Over budget the sink refuses and the CPU kernel runs; `surface-check` and the soak fail on growth |
| Stale version | version id and epoch in every cache key | Tests modify the source after COPY2/SAVE/transition and assert old readers are unchanged |
| Asset decode failure | loader error | The officially defined missing-asset behavior; otherwise an explicit diag, and the previous asset is never passed off as the new result |
| External epoch mismatch | movie loader | Re-materialize; the provider is never modified in place, and an unavailable provider keeps the old version |

### No-render, devtools and the soft reference

- `EngineOptions::render = false` still executes the store's command-time semantics through the CPU kernels:
  no encoder or fence is created, `SurfaceVersion`, sizes, COPY, LOAD, SWAP and diags match the GPU path, and
  hidden-layer commands are not skipped.
- `yu_test_support::soft` is the test/reverse oracle only ([DEVELOPMENT.md](DEVELOPMENT.md)); it stays as the
  CPU pixel reference, the `SurfaceCommand` ordering oracle and the expected-output generator for GPU/CPU
  comparison.
- Goldens are final PNGs, `SAVE` bytes, `CGINFO` values, diags and command order; pass counts are debug
  output.

### Shader parity ledger

Every `yu_shader::plan::Program` is listed against the CPU kernel it must reproduce. `exact` means a test
compares GPU readback with CPU pixels on the same inputs with `assert_eq!` on `rgba`; `bounded` means a test
pins the per-channel bound and the reason is recorded here. Test names are relative to
`crates/yu-render/tests/wgpu/`. The command-time rows (`command_parity`, `surface_sink/*`) also assert the GPU
path really ran (`kind_gpu`/`op_gpu`, `kind_kernel_ns == 0`, `cpu_fallbacks` unchanged, one readback only when
the pixels are compared), so a CPU fallback cannot pass as parity.

| Program | WGSL | CPU reference | Parity tests | Verdict | Bound / reason |
| --- | --- | --- | --- | --- | --- |
| `Quad` | `quad.wgsl` | `yu_test_support::soft::render::draw::draw_image` over the `yu_gfx::surface::engine_row` row kernels | `raster_simple::raster_simple_layers_match_exact_output_within_rounding`; `present_parity::raster_quad_layers_stay_within_two_rounding_steps_of_the_soft_reference` | bounded | RGB ≤ 2, alpha ≤ 1 per pixel: the hardware blend unit rounds each stacked layer to nearest (`raster_simple_layers` is the fast path; `ExactCompose` is the byte-exact path). |
| `Paint` | `paint.wgsl` | `yu_gfx::surface::Paint::apply` | `surface_sink/paint::gpu_sink_paint_matches_the_cpu_kernel_and_present_adopts_the_texture`; `gpu_sink_alpha_paint_matches_the_cpu_kernel_and_its_alpha_flag`; `gpu_sink_whole_surface_repaint_matches_the_cpu_kernel`; `command_parity::command_time_programs_execute_on_the_gpu_and_match_the_cpu_kernels` | exact | — |
| `Merge` | `merge.wgsl` | `yu_gfx::surface::merge::apply_merge_at_layers` (`merge2 = false`) | `surface_sink/filter::gpu_sink_merge_matches_the_cpu_kernel` (offsets 0 and (+1,+2)); `command_parity` | exact | — |
| `Composite` | `composite.wgsl` | `apply_merge_at_layers` (`merge2 = true`, mode 0); `merge::apply_bitwise_at` (mode 1 XOR, mode 2 AND) | `gpu_sink_merge_matches_the_cpu_kernel` (`MERGE2`); `program_parity::composite_xor_and_and_match_the_bitwise_cpu_kernel` | exact | XOR/AND have no `SurfaceOp` producer today (CGACT `XOR`/`AND` are `ImageAction::Other`), so their parity is a direct WGSL harness. |
| `Lerp` | `lerp.wgsl` | `yu_gfx::surface::blend_transition_images` | `surface_sink/transition::gpu_sink_transitions_match_the_cpu_kernel` (unanchored: blend 0/128/200/255, 5×3 from, 4×3 to, alpha ≠ 255) | exact | — |
| `Transition` | `transition.wgsl` | `transition_into`, `transition2_into` | `gpu_sink_transitions_match_the_cpu_kernel` (anchored: (+1,+1), (−2,0), (+1,−1); masked with T/TA extremes) | exact | — |
| `Transform` | `transform.wgsl` | `yu_gfx::surface::PixelTransform::apply` (modes 0/1/2); `FrozenSurface::apply_cgact_filter` (modes 3–8, 16–20); `Meido` mode 3 | `surface_sink/filter::gpu_sink_filters_match_the_cpu_kernel` (14 cases); `gpu_sink_transforms_and_rotation_match_the_cpu_kernel`; `filter_exactness::wgpu_cgact_filters_match_soft_on_full_frame`; `wgpu_wide_rows_and_pixel_alpha_carry_match_soft`; `command_parity` | exact | Mode 9 (float rotation) was removed on 2027-01-01: no `SurfaceOp` produced it and it was 14/16 pixels off the `rotated` kernel at 90°; positive `ROTATION` runs `Program::Rotate`. |
| `Resample` | `resample.wgsl` | `yu_gfx::surface::scale::bilinear` and the nearest axis map | `surface_sink/scale::gpu_sink_scale_matches_the_cpu_kernel` (6 `SIZE`/`SIZE2` cases); `filter_exactness::wgpu_size_scale_chain_matches_soft`; `command_parity` | exact | — |
| `Present` | `present.wgsl` | `yu_test_support::soft::render::sample` (`FilterMode::Linear`, 16.16 weights) | `program_parity::present_is_exact_at_1_to_1_and_within_gpu_filter_rounding_when_scaled` | bounded | Exact at 1:1; ≤ 1 per channel when scaled, the hardware linear filter quantizing subtexel weights ([18-remaining-commands-and-audit.md](reverse/18-remaining-commands-and-audit.md)). Drawn by the desktop `WindowPresenter` into the swapchain; `PipelineCache::new` skips it because the presenter owns its pipeline. |
| `GlyphMask` | `glyph_mask.wgsl` | `yu_test_support::soft::render::text::apply_layer_text` | `text_gpu::gpu_glyph_atlas_matches_cpu_text_composition` | bounded | Opaque base: RGB ≤ 2, alpha ≤ 2; translucent (alpha 128) base: RGB ≤ 24, alpha ≤ 64. The CPU composer rounds glyph coverage twice (glyph → layer, layer → screen) where the GPU composes once; the GPU is authoritative. |
| `ExactCompose` | `exact_compose_head.wgsl`, `exact_qword_kernels.wgsl`, `exact_compose_tail.wgsl` | `engine_row` row kernels through `soft::render::draw`; scaled sampling: `soft::render::sample` (integer draws, 16.16) and `sample_subpixel` (f64) | `exact_composite_test::wgpu_exact_compositor_matches_soft_composited_frames` (228 mode × alpha × pixel-alpha cases); `wgpu_exact_compositor_matches_soft_on_carry_and_subpixel_stress`; `wgpu_exact_compositor_matches_soft_on_overlapping_multi_pass_sequences`; `exact_carry::masked_carry_survives_segments_rows_and_odd_tails`; `frozen_gpu_composite::gpu_composites_deferred_snapshot_with_paint_patches_without_cpu_bake`; `present_parity::exact_compose_integral_scaled_linear_sampling_matches_soft_for_both_carries`; `exact_compose_subpixel_scaled_linear_sampling_stays_within_one_step_of_soft_for_both_carries` | exact (unscaled and integer-scaled); bounded (subpixel-scaled) | Integer scaled draws are byte-exact through the 16.16 `fixed_axis` map. Subpixel draws stay within 1 per channel: the shader evaluates bilinear weights in f32 where `sample_subpixel` uses f64. The subpixel sum uses `floor(v + 0.5)` because WGSL `round` lowers to half-to-even on MSL/GLSL. |
| `Size4` | `size4.wgsl` | `yu_gfx::surface::scale::size4` | `surface_sink/scale::gpu_sink_size4_matches_the_cpu_kernel`; `command_parity` | exact | — |
| `Rotate` | `rotate.wgsl` | `yu_gfx::surface::rotation::rotated` | `surface_sink/scale::gpu_sink_rotation_matches_the_cpu_kernel` (0/90/180/270/45/30/200/1°); `command_parity` | exact | Host-side trig constants come from `yu_gfx::surface::rotation::fixed_point`, shared by both sides. |

`ScalePsA`/`ScalePsB` were removed on 2027-01-01 together with `ScaleFilter`, `encode_scale` and the
display-scale target: `render_frame` had always passed `scale = None`, so neither pass had a caller.

## Shader pipeline plan

One declarative description of every shader program and stage variant the renderer can request, consumed by the
four offline compilers (Switch DKSH through devkitPro `uam`, macOS Metallib, Windows DXIL, Vulkan SPIR-V), by the
runtime `PipelineCache` and by a host validator that needs no GPU.

### Status

- `yu-shader` owns the 15 WGSL files, the layouts and the plan (`yu_shader::plan`): 13 programs, 56 stages,
  35 distinct deko3d GLSL keys (the 14 quad vertex stages share one key with the paint and glyph mask vertex
  stages, and the vertex stages of the seven programs without vertex buffers share another).
  `shader-plan --print` lists them; `crates/yu-render/tests/pipeline_plan.rs` and the `codegen` tests of
  `yu-shader` validate the plan on every host without a GPU.
- `PipelineCache::new` builds a `BTreeMap<Program, ProgramResources>` from `plan::programs()` (every program
  except `Present` and `ExactCompose`, which the window presenter and the exact composer own); every render
  pipeline is a `RenderKey` built by one `build_render` whose entry names and override constants come from
  `plan::render_stage`.
- MSL, HLSL and SPIR-V generation live in `yu_shader::backend` and are shared by `shader-plan --check` and the
  `shader-pack` bin, both behind the `codegen` feature, so `yu-render` holds runtime code only and the
  devkitPro image no longer builds wgpu to produce the DKSH pack.

### Why

Before the plan, the program inventory was hand-maintained in eight places that drifted independently:
`shader_specs.rs` (13 programs, only fed `shader-dksh`), the runtime `PipelineResources` builders with seven
near-identical `build_*` functions and a vertex layout written twice, string sniffing in `precompiled.rs`
(`fnv1a(wgsl)` stems, `label.contains("quad")`, the `"SRC_MODE"` literal), three per-platform pack tools with
their own layout and vertex copies and `for src_mode in 0u32..13` loops, and embedded Python in two build
scripts. Two defects shipped: both desktop packs emitted `_src` modes `0..=12` while the runtime requested
`QUAD_SRC_MODES = [0, 1, 3..=12, 13, 14]`, so constant blend and glyph variants fell back to runtime WGSL
compilation while `_src2` was compiled and never requested (the Python check used `range(13)` too, so it could
not see the gap); and `metallib-pack` omitted `present`. The two key schemes are unchanged — DKSH is
content-addressed on the generated GLSL (`sha256(glsl)`, recomputed by the deko3d HAL at pipeline creation) and
the desktop packs on the WGSL input (`fnv1a(wgsl)` plus a `_src{N}` suffix) — the plan makes the enumeration
that feeds them single-sourced and verifiable.

### Goals

- One plan is the only enumeration of programs, stage variants and override constants; nothing mirrors it.
- Host-side validation without a GPU: naga IR validity, every `@binding` used by an entry is declared in the
  program layout with a compatible type and stage visibility, every constant is a declared `override`, entry
  stages match, code generation for all four targets, pack coverage, and the Switch budget class per program.
- `plan_hash` is the single fingerprint of the shader set a build ships; it is written into every pack header
  and logged at startup, and a mismatch with an embedded pack is a warning.
- No hand-written serializer: the plan is typed Rust, and the only persisted artifacts are the `.entries` rows
  and one manifest header line.

### Model

```rust
pub enum Program { Quad, Paint, Merge, Composite, Lerp, Transition, Transform, Resample, Present,
                   GlyphMask, ExactCompose, Size4, Rotate }
pub enum Budget { General, ExactCompose }   // limits: code_bytes, gprs, scratch
pub struct StageVariant { program, stage: naga::ShaderStage, entry: &'static str,
                          constants: &'static [(&'static str, f64)], budget: Budget }
```

| Item | Value |
| --- | --- |
| `QUAD_SRC_MODES` / `QUAD_SRC_MODE_COUNT` | `[0, 1, 3..=12, 13, 14]` / 14 (`CONSTANT_SRC_MODE = 13`, `GLYPH_SRC_MODE = 14`); `quad_constants` and `QUAD_CONSTANTS` share the count |
| `stages()` | Quad over `QUAD_CONSTANTS` (VS + FS), then VS + FS for every other render program, then the six `EXACT_COMPOSE_ENTRIES` compute stages: deterministic, 56 rows |
| `EXACT_COMPOSE_ENTRIES` | `exact_compose_main`, `exact_mask_main`, `exact_tiles`, `exact_rows`, `exact_seeds`, `exact_resolve`, mirrored by `yu_render::core::exact::ExactKernel` and guarded by `exact_compose_entries_follow_the_kernel_table` |
| `Budget::General` | 255 GPRs, 65,536 scratch bytes/warp, code unbounded |
| `Budget::ExactCompose` | 64 GPRs, 4,096 scratch bytes/warp, 32 KiB code per stage |
| `plan_hash()` | sha256 over (program name, WGSL sha256, layouts, stage, entry, budget, constants); the naga version is deliberately excluded |
| `StageVariant::desktop_stem()` | `fnv1a_hex(wgsl)` plus `_src{N}` for a one-constant variant |
| `deko3d_pack()` / `deko3d_glsl()` | The DKSH stages in HAL order: every pipeline starts from a fresh `glsl::Sampling` and builds its vertex stage before its fragment stage with that one sampling; `quad_hal_order_keys_match_the_plan` pins the key set and `deko3d_keys_are_content_addresses` pins the keys |
| `validate(v, targets)` | naga IR validity, binding/type/visibility checks against the layout, constants declared and finite, entry stage match, then `backend::check_codegen` for each enabled target |

Fixed-function state (blend factors, write masks, primitive topology) never enters a compiled shader. The
`quad_mode()` table, `quad_blend_key`, the glyph and constant blend states stay in `yu-render`
(`wgpu/pipelines/blend.rs`) and `PipelineCache` joins the two; `tests/wgpu/pipelines.rs` guards that the table
routes exactly `QUAD_SRC_MODES` plus `CONSTANT_SRC_MODE` and `GLYPH_SRC_MODE`, and `exact_composite_test`
guards the kernels against the soft compositor. Modes outside `quad_blend_key`'s list collapse to
Normal/non-pixel-alpha (Exclusion shares Screen's src modes 6/7 with its own blend state).

### Layout

```text
crates/yu-shader/
  shaders/*.wgsl          15 files; exact compose = head + qword kernels + tail (concat! in shaders.rs)
  src/shaders.rs          the WGSL consts
  src/layouts.rs          BindGroupLayoutEntry builders and VERTEX_ATTRIBUTES / VERTEX_STRIDE (the one vertex layout)
  src/pack.rs             .entries and manifest.tsv parsing/formatting
  src/plan.rs             re-exports
  src/plan/program.rs     Program, ProgramSpec (PROGRAMS, 13), QUAD_SRC_MODES, EXACT_COMPOSE_ENTRIES, Budget
  src/plan/stage.rs       StageVariant, stages(), render_stage, plan_hash, desktop_stem, parse/specialize
  src/plan/deko3d.rs      deko3d_pack / deko3d_glsl
  src/plan/validate.rs    check_structure and validate
  src/backend.rs          Target { Glsl, Spirv, Msl, Hlsl }, Layout, check_codegen (GLSL always compiled; the
                          other three behind codegen-spirv/msl/hlsl)
  src/backend/glsl.rs     write() with glsl/{bindings,shadows}.rs (slots, binding map, deko3d text fixups)
  src/backend/            msl.rs + msl/constants.rs (hide_unused pass, entry-point resources, vertex mappings),
                          hlsl.rs (wgpu-hal DX12 binding map), spirv.rs (binding renumbering per set)
  src/bin/shader_plan.rs  --print / --check / --verify <dir> --target <dksh|metallib|dxil|spv|all> [--expect-binaries]
  src/bin/shader_pack/    main.rs (<dksh|msl|hlsl|spv> <out-dir>), dksh.rs (uam, DKSH header checks, budgets,
                          manifest.tsv), compile.rs (msl via xcrun, hlsl + build-list.txt, spv)
  tests/backend.rs        MSL hide_unused and quad SRC_MODE folding
  tests/pipeline.rs       GLSL binding map and shared-image split

crates/yu-render/
  src/precompiled.rs          load_program: desktop_stem -> .entries -> passthrough module per entry
  src/wgpu/device.rs          GpuContext/ProgramModules re-exports, Diag codes (ADAPTER_UNAVAILABLE, DEVICE,
                              LIMIT, TARGET, PIPELINE, BIND_GROUP, READBACK)
  src/wgpu/device/context.rs  device, adapter, error scopes, create_program_shader_module,
                              retry_without_precompiled, create_*_pipeline{,_fallback}
  src/wgpu/device/flights.rs  QueueFlights (in-flight submission cap)
  src/wgpu/pipelines.rs       PipelineCache, RenderKey, GroupRef, FilterKind
  src/wgpu/pipelines/         blend.rs (policy), build.rs (ProgramResources, prewarm, build_render),
                              cache.rs (render lookup, forget_textures, audit_groups), texture_groups.rs,
                              group_cache.rs, program_groups.rs (bind group caches and their reverse index)
  src/wgpu/exact_compose*.rs  the exact composer: sequence.rs (+ sequence/rect.rs), kernels.rs, scratch.rs,
                              bind_groups.rs
  src/wgpu/surface_sink*.rs   WgpuSurfaceSink: dispatch.rs, inputs.rs, lifecycle.rs, readback.rs, shared.rs,
                              text.rs, ops/{paint,scale,copy,transition,frame}.rs
  tests/pipeline_plan.rs      every host, no GPU
```

### Runtime consumption

- `GpuContext::create_program_shader_module(program)` creates the base WGSL module and, when the backend has a
  pack directory (`metallib_dir`, `dxil_dir`, `spv_dir`; `PASSTHROUGH_SHADERS` is requested only off Horizon),
  loads every precompiled stage of that program into `ProgramModules { base, stages }`. `precompiled.rs` groups
  the stages by `desktop_stem`, reads the `.entries` rows (skipping `#` lines) and creates one passthrough
  module per entry. Misses are listed in one `log::warn!` per program, and a header whose plan hash differs
  from `plan_hash()` is reported.
- `build_render` picks each stage's module by variant identity (`ProgramModules::precompiled` compares the
  `&'static StageVariant` from the single `stages()` enumeration). A precompiled pipeline failure disables
  precompiled modules for the cache and retries the WGSL base through `GpuContext::retry_without_precompiled`;
  on the deko3d HAL (`is_precompiled_only`) there is no WGSL fallback and the failure is logged.
- `.entries` files start with `# plan=<hash>` and list `entry wg_x wg_y wg_z` rows. `manifest.tsv` starts with
  `# plan=<hash> stages=<n>` and lists `key\tfile\tprogram\tentry`; `switch/build.rs` reads the first two
  columns itself because its build script has no `yu-shader` build-dependency (adding one would compile naga
  on the host during the Switch build).
- `shader-pack msl` runs `xcrun metal`/`metallib`; `hlsl` writes the HLSL sources and `build-list.txt` for the
  Docker `dxc` step; `spv` writes the SPIR-V modules with wgpu Vulkan binding remapping. The HLSL binding map
  follows wgpu-hal DX12: every bind group shares `space 0` with cbv/srv/uav counters continuing across groups,
  samplers live in `space 255` with per-group indices, and the sampler index buffer takes the next `srv`
  register.

### Verification

```bash
cargo test --locked -p yu-shader --features codegen
cargo test --locked -p yu-render --test pipeline_plan
cargo run -p yu-shader --features codegen --bin shader-plan -- --print
cargo run -p yu-shader --features codegen --bin shader-plan -- --check
cargo run -p yu-shader --features codegen --bin shader-plan -- --verify <pack> --target <t> --expect-binaries
UAM=/opt/devkitpro/tools/bin/uam cargo run -p yu-shader --features codegen --bin shader-pack -- dksh <dir>
```

Every packaging script finishes its shader step with `shader-plan --verify`: a stage the runtime can request but
the pack lacks fails the build instead of falling back to runtime compilation on desktops or failing on Switch
with `precompiled DKSH missing`. `tests/pipeline_plan.rs` pins that the enumeration is deterministic and free
of duplicate `(program, stage, entry, constants)`, that every entry binds only declared resources, that
`yu_shader::layouts::VERTEX_ATTRIBUTES`/`VERTEX_STRIDE` match the GPU `Vertex`, and that glyph mask uses two bind
groups.

### Decisions and organization review

- WGSL assets live in `yu-shader` (workspace layer 0); tools depending on `yu-render` was rejected for build
  weight. Everything that only needs `yu-shader` lives there, so `shader-plan` and `shader-pack` are its bins.
- A precompiled miss on desktop is a logged fallback to runtime compilation; the Switch path is
  precompiled-only.
- `plan_hash` covers content, not the naga version.
- `shader-plan --target` accepts `dksh` only (no `glsl` alias); `shader-pack` accepts both.
- Each item lives in the lowest crate and module that satisfies its imports, and each artifact has one home.
  The review that produced the layout above: GLSL generation was spread over `lib.rs`, a `pipeline` module and
  `shadows.rs` and became one `backend::glsl::write` that the HAL, `plan::deko3d_glsl` and `check_codegen` all
  call; the vertex layout was written three times and became `yu_shader::layouts`; `check_codegen` took seven
  arguments and now takes `&Layout` from `ProgramSpec::layout()`; `.entries`/`manifest.tsv` were parsed in three
  places and became `yu_shader::pack`; the quad `_src{N}` rule and mode count were duplicated and became
  `desktop_stem()` and `QUAD_SRC_MODE_COUNT`; three "plans" (`wgpu::plan`, `wgpu::passes`, `yu_shader::plan`)
  became `wgpu/frame/` builders with `frame/passes/` under them, so `yu_shader::plan` is the only `plan` module;
  `pipelines.rs` mixed blend policy with the cache and was split into `blend.rs`, the bind-group caches and
  per-program param groups; and the device error code `TARGET` was split into `PIPELINE`, `BIND_GROUP`,
  `TARGET` and `READBACK`.

## Switch GPU

### Porting history

Two independent requirements blocked the Switch GPU port: successful startup and correct scene pixels. The
maintainer's hardware reports on the earlier builds, and what the sources establish:

| Revision | Established |
| --- | --- |
| `7e16e46d^` | Adapter initialization wrote through the CPU pointer of a GPU-only placeholder — deko3d [preserves the image access flags][image-access] and [returns null for CPU-inaccessible memory][cpu-address] — and the monolithic compute stage needed 326 KiB/warp of scratch. |
| `7e16e46d` | Added CPU access and null checks, bounded scratch and disabled Horizon exact compute. |
| `df20a2ee` → `42307e5f` | Switched the libuam pin (scratch 333,824 → 6,656 B/warp, the compiler lowering small indirect arrays into registers) and restored exact compute, but the build could not start on hardware; the exact failing call was never located. The patched binary belongs to that failed configuration. |
| `e5b93cda` | Removed the exact DKSH, disabled GPU text and expanded fragment blending; it rendered with many visible errors, which forced the return to software composition (`deba458c`, tag 2.0.0) and then deko3d presentation over CPU composition (`ef3d7e7a`, tag 2.1.0). |

What still constrains the design: the same GLSL key produced two different binaries under two libuam pins, so
the compiler pin is part of a shader's identity and Switch is precompiled-only with budget checks at pack and
load time; presence in the pack differs from execution, so the on-device self-checks run the real pipelines;
and since `3d0ec2c6` the integrated build runs `WgpuRenderer` through the deko3d HAL for gameplay, confirmed by
`gpu-check` (`PASS wgpu scene vectors`) and gameplay, with the standalone `gpu-probe`/`soft` variants removed.

The exact compositor is split into six entries instead of one monolithic kernel because the carry state is
small: for any weight in 1–256, `floor((256 * source + c) * weight / 65536)` rises by at most one as the
incoming carry `c` goes from 0 to 255, so each channel's state is a base and a threshold; composing two such
functions keeps the first threshold or becomes constant, and an empty tile is the identity. This also covers the
B-channel recurrence in pixel-alpha and Screen draws (Screen keeps separate even and odd states and resets at
each row). The old eight-pixel replay returned the wrong value at pixel 16 of the `t=128`, `ta=2` masked
example; `exact_compose_tail.wgsl` implements the base/threshold form.

### Current architecture

macOS selects Metal, Windows DX12 and Linux Vulkan through `GpuContext`; Switch registers the deko3d HAL with
`wgpu::Instance::from_hal` in the `Backend::Gl` slot (`euphoria_switch::deko3d::Instance::into_wgpu`; wgpu has
no deko3d `Backend` variant). Every host runs the same `WgpuRenderer` scene planner, exact composition,
snapshots and `WindowPresenter`; `yu_host::create_engine_configured` gives Switch the same `RenderTuning` as the
desktops (every fast-path switch off, `exact_compute` on, `pipeline_prewarm` on) with `prefetch_mb` 24 and
`asset_cache_mb` 64. The GPU screen target is presented onto the default `nwindow` swapchain
(`Rgba8Unorm`, FIFO) with the cursor composited from that target as a premultiplied-alpha overlay; normal frames
do no CPU readback.

### deko3d HAL facts

| Aspect | Verified in `switch/src/deko3d/` |
| --- | --- |
| Adapter | `NVIDIA Tegra X1 (deko3d)`, `IntegratedGpu`, driver `deko3d`. Limits: 2D textures 16384, 3D 2048, 2048 array layers, 14 uniform buffers per stage (hardware slots 2–17), 16 storage buffers, 32 sampled textures, 32 samplers, 8 storage textures, 16 vertex buffers/attributes, 64 KiB uniform buffer binding, 1 GiB `max_buffer_size`, 256-byte uniform offset and copy offset/pitch alignment, 32-byte storage offset alignment. These are HAL limits; the project's own caps are lower (CGACT resize `0x2000`, `update_surface` 128 MiB/4 pixels per surface, `GpuBudgets::HORIZON`). |
| Queue | One queue with `Graphics \| Compute \| MediumPrio`. `submit` checks `dkQueueIsInErrorState` (→ `Lost`), waits for ring budget in 8 rounds of 2 ms and then `dkQueueWaitIdle`, submits each command list, signals a fence that retains the recordings, signals the flush fence and calls `dkQueueFlush`. `present` signals a fence ahead of `dkQueuePresentImage`, which flushes itself. Every `end_encoding` returns a `CommandBuffer` owning an independent `Recording` (never rewound), retained under its fence until `dkFenceWait` completes; `Shared::drop` waits for queue idle before destroying device blocks. |
| Memory | Only `MAP_WRITE`-only buffers are `CpuCached \| GpuCached` (flushed through `dkMemBlockFlushCpuCache`); everything the CPU reads, including `MAP_READ`, is `CpuUncached \| GpuCached` because deko3d exposes no CPU cache invalidate. Images up to 128 KiB (alignment at most 4 KiB) share 256 KiB blocks and images up to 1 MiB (the dialogue text layers) share 2 MiB blocks to cut nvmap handles, while larger images or coarser alignment get a dedicated block; the buffer pool keeps idle slabs up to 32 MiB. `memory_stats()` and `block_histogram()` account every MemBlock by kind, size and buffer use. |
| Barriers | Compute pass entry: `DkBarrier_Full` + L2 invalidate; after every dispatch and at pass boundaries: `DkBarrier_Primitives` + shader invalidate; before CPU-visible copies (`copy_texture_to_buffer`): `DkBarrier_Full` + L2 invalidate. `copy_texture_to_texture` and `copy_texture_to_buffer` are centralized in `command/encoder.rs`. |
| Shaders | Precompiled-only. `Device::compile` hashes the generated GLSL, looks the key up in `CodeMemory` and then in `ShaderStore` (embedded from `OUT_DIR/shader_pack.rs` on Horizon, `Instance::with_shaders` elsewhere) and fails with `precompiled DKSH <key> missing`; `dksh.rs` checks the 24-byte header (magic `0x48534b44`, one program, sections in bounds) and the `Budget` class at load. `CODE_MEMORY_SIZE` is 512 KiB with the 1024-byte unusable tail and 256-byte code alignment; `QUEUE_SCRATCH_BYTES` is 4096 per warp; 8192 image and 2048 sampler descriptor slots. |
| Query sets | `create_query_set` returns `Unexpected`, so GPU timestamps cannot reuse the wgpu query approach. |

[image-access]: https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_memblock.cpp#L17-L39
[cpu-address]: https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_memblock.h#L43

### Switch experiments

The on-device experiment matrix is the built-in `surface-check` self-check (`switch/src/scene/surface.rs`,
documented in [BUILD.md](BUILD.md#gpu-rendering-and-presentation)); the same code runs on desktop through
`switch/tests/surface_check.rs`. Its seven steps: `parity` (command-time ops on a GPU state and a CPU twin,
`max channel delta 0`, equal `CGINFO[ONMOUSE]`), `text parity`, `readback latency` (flush + fence + `MAP_READ`
for 1×1, 64×64, 720p and 1080p), `read points per tick` (p50/p95/p99 with 0–8 read points),
`300-tick scene matrix` (dialogue, menu, transition, cg-switch at 720p and 1080p: versions, COW bytes, flushes,
encoder and read-point submits, sink executions, resident bytes, upload and readback bytes, retirements),
`pool watermark` (live GPU total against the budget sum, bind groups referencing retired textures, the deko3d
MemBlocks by kind, a forced 4 MiB budget proving the CPU fallback) and `memblock probe` (the on-device image
block curve the Horizon budget table needs). Device loss recovery stays a manual experiment.

Without a Switch trace no per-tick millisecond figure is derived. First-round acceptance is an A/B on the same
device, scene and temperature band: tick CPU, flush count, readback µs, upload bytes, live version bytes,
p95/p99 and dropped frames. The metrics are exposed as `RenderPhases.surface` (`SurfacePhases`:
`command_apply_us`, `versions_created`, `cow_bytes`, `flush_count`, `encoder_submits`, `readpoint_submits`,
`readback_bytes`/`_us` and percentiles, `retired_after_fence`, `resident_bytes`, `cpu_pixels_bytes`,
`input_bytes`), `SurfaceStats` and `SurfaceSinkStats`. Upstream desktop figures (about 0.5 ms per frame of
steady-state command CPU, about 760 KB per frame of upload, root compose 18 ms → 0.06 ms with on-demand
materialization) are observations about another implementation and must be re-measured here.

### Upstream reference

Assessment date: 2026-12-29. All source links point to the commits inspected for this document.

| Project | Revision |
| --- | --- |
| deko3d | [`373bfd43d8b2d805fa2eb7d406dbb823032df958`](https://github.com/devkitPro/deko3d/tree/373bfd43d8b2d805fa2eb7d406dbb823032df958) |
| uam | [`5a5afc2bae8b55409ab36ba45be63fcb73f68993`](https://github.com/devkitPro/uam/tree/5a5afc2bae8b55409ab36ba45be63fcb73f68993) |
| wgpu (with naga) | [`2cbe919ce41d8ce7d82481485e553ed2ac84ec07`](https://github.com/gfx-rs/wgpu/tree/2cbe919ce41d8ce7d82481485e553ed2ac84ec07) |
| libnx | [`846b36ed45ee65afaafc683edc77cb115b58c689`](https://github.com/switchbrew/libnx/tree/846b36ed45ee65afaafc683edc77cb115b58c689) |
| libdrm_nouveau | [`137265185c95cf58ce94c7afecba14f895dac2a7`](https://github.com/devkitPro/libdrm_nouveau/tree/137265185c95cf58ce94c7afecba14f895dac2a7) |
| pacman-packages | [`03d0d7cc1d81b1a544f00b04fc748f0b8474d107`](https://github.com/devkitPro/pacman-packages/tree/03d0d7cc1d81b1a544f00b04fc748f0b8474d107) |
| Mesa | tag `mesa-24.0.0` ([`03ecd8b0a517e528d790a3d252194f7b898d0e8f`](https://gitlab.freedesktop.org/mesa/mesa/-/tree/03ecd8b0a517e528d790a3d252194f7b898d0e8f)) |
| SPIRV-Cross | [`41c2648c7d1d45b9c97922af2f6ad75e26802c29`](https://github.com/KhronosGroup/SPIRV-Cross/tree/41c2648c7d1d45b9c97922af2f6ad75e26802c29) |

#### Conclusions

- The Tegra X1 (GM20B, second-generation Maxwell) executes native **SM 5.3 SASS**; deko3d only accepts it
  packaged as **DKSH** and cannot run GLSL, SPIR-V or WGSL.
- Desktop/Switch shader reuse is realistic offline at the source or IR level: WGSL → Naga GLSL → `uam` →
  DKSH, which is what the pipeline plan does. Sharing SPIR-V binaries or wgpu pipelines at runtime is not an
  upstream path.
- Per-stage binding and scratch budgets differ from desktop defaults: 16 UBOs, 16 SSBOs, 32 samplers and 8
  images per stage; compute UBOs 6–15 are compiler-emulated; queue per-warp scratch defaults to 2048 bytes while
  every compute shader reports at least `crs_sz` 2048, so local memory or spills need a larger queue scratch.
- Stock `wgpu` has no Switch or deko3d backend; its Vulkan backend needs a loader/ICD that Horizon homebrew
  lacks and its GLES backend cannot create a Switch window surface. The alternatives to the project's `from_hal`
  adapter — a `switch-mesa` GL bridge or wgpu's out-of-tree `custom` dispatch traits — both still need a
  shader compiler or precompiled DKSH lookup.

#### DKSH format and code memory

| Constraint | Value | Source |
| --- | --- | --- |
| Native ISA | Only SM 5.3 SASS; no runtime compilation inside deko3d | [Primer.md:432-434](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/Primer.md#L432-L434) |
| Header | `magic = 0x48534B44`; 24-byte `DkshHeader` (`header_sz`, `control_sz`, `code_sz`, `programs_off`, `num_programs`); `control_sz` and `code_sz` multiples of 256 | [dksh.h:13-31](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/dksh.h#L13-L31), [dk_shader.cpp:57-60](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_shader.cpp#L57-L60) |
| Program header | 64 bytes (`type`, `entrypoint`, `num_gprs`, `constbuf1_off`/`_sz`, `per_warp_scratch_sz`); `programId < num_programs` is a debug-gated check; `uam` always emits one program | [dksh.h:35-85](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/dksh.h#L35-L85), [compiler_iface.cpp:633](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L633) |
| Code memory | `codeMem` needs `DkMemBlockFlags_Code`; `CodeSegMgr` reserves 4 GiB of GPU VA and its `freeSpace` is a stub, so freed code VA is never reused | [dk_shader.cpp:46](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_shader.cpp#L46), [codesegmgr.cpp:67-75](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/codesegmgr.cpp#L67-L75) |
| Alignment and tail | `DK_SHADER_CODE_ALIGNMENT = 0x100`; the last `DK_SHADER_CODE_UNUSABLE_SIZE = 0x400` of a block cannot hold code, so a block needs at least `code_sz + 1024` | [deko3d.h:153-154](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L153-L154), [dk_shader.cpp:67-69](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_shader.cpp#L67-L69) |
| Control section | May live in CPU memory (`DkShaderMaker.control`); header offsets are relative to the code section | [Primer.md:481-509](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/Primer.md#L481-L509) |
| `uam` padding | Instructions are 8 bytes; `uam` pads with NOPs and a `BRA $` self-loop to a multiple of 8 instructions | [compiler_iface.cpp:319-350](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L319-L350) |
| `uam` code layout | Non-compute stages start with a 0x80-byte area (pad string + 80-byte `NvShaderHeader`) and `entrypoint = 0x30`; compute code starts at 0; `constbuf1_off` is the 256-aligned `(0x80 or 0) + codeSize` | [compiler_iface.cpp:355-362](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L355-L362), [compiler_iface.cpp:642-650](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L642-L650) |
| Compiler constants | `constbuf1` is bound at hardware `c[0x1]` by `BindProgram` | [program.mme:48-58](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/maxwell/program.mme#L48-L58) |
| Debug-only checks | `DK_DEBUG_*` macros expand to `((void)0)` outside debug builds; hardware encodings and queue sizing still apply in release | [dk_private.h:84-90](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_private.h#L84-L90) |

#### uam pipeline and GLSL restrictions

`uam` accepts GLSL source text only (`CompileGlsl`), requires `--stage` (`vert`, `tess_ctrl`, `tess_eval`,
`geom`, `frag`, `comp`) and is built as a host desktop tool (`-DDESKTOP`) on Mesa 19.0.8 GLSL/TGSI and
nouveau's `nv50_ir` targeting `0x12b` (GM20B) with a desktop `API_OPENGL_CORE` context (`GLSLVersion = 460`,
`DEKO3D = 100`). Portable shared GLSL targets desktop `#version 430`/`450` core; GLSL ES acceptance is untested.

| Aspect | uam behavior | Source |
| --- | --- | --- |
| Explicit bindings | UBO, SSBO, sampler and image bindings need explicit `layout(binding = N)` matching deko3d indices | [README.md:21](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L21) |
| Blockless uniforms | Default uniforms outside UBO blocks are rejected (the error string names `c[0x1]`, but the driver constbuf is `c[0x0]` via `auxCBSlot = 17`) | [glsl_frontend.cpp:504-515](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L504-L515) |
| Linking | `SeparateShader = true` (no cross-stage linking); no transform feedback or subroutines | [glsl_frontend.cpp:360](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L360) |
| `gl_FragCoord` | `origin_upper_left` is forced with a warning (device flags control the Y convention); `pixel_center_integer` is an error | [glsl_frontend.cpp:444-453](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L444-L453) |
| Integer div/mod | Non-constant integer div/mod decays to floating-point division with a warning | [compiler_iface.cpp:310-311](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L310-L311) |
| FP64 div/sqrt | Hardware approximation only (~20-bit mantissa) | [compiler_iface.cpp:308-309](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L308-L309) |
| Removed checks | Bounds checks for SSBO, atomic and image accesses are removed | [README.md:34-36](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L34-L36) |
| Geometry | `invocations` clamped to 32, `max_vertices` to [1, 1024] | [compiler_iface.cpp:533-538](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L533-L538) |

#### Bindings, constant buffers and scratch

| Resource | Limit / layout | Source |
| --- | --- | --- |
| Uniform buffers | `DK_NUM_UNIFORM_BUFS = 16` per stage, 256-byte alignment, `DK_UNIFORM_BUF_MAX_SIZE = 0x10000` (64 KiB, debug-checked). User UBO `N` is bound at hardware constbuf `N + 2` (slots 2–17); `c[0x0]` is the driver constbuf and `c[0x1]` is `constbuf1` | [deko3d.h:146-151](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L146-L151), [cmd_bind_common.cpp:192-203](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/cmd_bind_common.cpp#L192-L203) |
| Compute UBOs | Bindings 0–5 go to hardware constbufs; all 16 addresses also land in `ComputeDriverCbuf.uniformBufs`, so 6–15 are emulated through memory-indirect loads | [queue_compute.cpp:7-12](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/queue_compute.cpp#L7-L12), [nv50_ir_lowering_nvc0.cpp:1825-1836](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/mesa-imported/codegen/nv50_ir_lowering_nvc0.cpp#L1825-L1836) |
| Storage buffers | `DK_NUM_STORAGE_BUFS = 16` per stage; compute control commands place them at `16 + firstId` internally | [cmd_bind_common.cpp:206-224](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/cmd_bind_common.cpp#L206-L224) |
| Samplers and images | `DK_NUM_TEXTURE_BINDINGS = 32`, `DK_NUM_IMAGE_BINDINGS = 8`; `PerStageData` lays out `textures[32]` then `images[8]`, so the bind range check allows 40 contiguous handles | [deko3d.h:148-149](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L148-L149), [cmd_bind_common.cpp:238-291](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/cmd_bind_common.cpp#L238-L291) |
| Atomics | `MaxAtomicCounters = 0`; SSBO/image atomics are separate | [glsl_frontend.cpp:257-258](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L257-L258) |
| Other counts | deko3d: 8 render targets, 16 viewports/scissors, 32 vertex attribs, 16 vertex buffers, MSAA up to 8x; uam vertex `MaxAttribs` is **16** (the practical input cap), fragment inputs 31 | [deko3d.h:157-161](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L157-L161), [glsl_frontend.cpp:247](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L247) |
| Descriptors | `DkResHandle` is 32-bit; image and sampler descriptors are 32-byte types with 32-byte set alignment | [deko3d.h:56-60](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L56-L60) |
| Queue scratch | Default `perWarpScratchMemorySize` = 4 × 512 = **2048 B/warp** (a configurable default, not a hardware maximum). Requested total is `perWarp × numWarpsPerSm × numSms` rounded to 128 KiB; the effective per-warp value is `(scratchMemSize / numSms) & ~0x7FFF` then `/ numWarpsPerSm` rounded down to 512 B | [deko3d.h:145](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L145), [queue_workbuf.cpp:21-30](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/queue_workbuf.cpp#L21-L30) |
| uam scratch | `per_warp_scratch_sz = (local_pos_sz + local_neg_sz) * 32 + crs_sz` with `crs_sz = 0x800` for **compute**, 0 for graphics | [compiler_iface.cpp:365-385](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L365-L385) |
| Scratch shortfall | Compute compares the effective queue scratch with the shader's requirement: it first **throttles** active SMs and raises `DkResult_OutOfMemory` only below one SM's minimum; graphics has no preflight check | [gpu_compute.cpp:83-108](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/maxwell/gpu_compute.cpp#L83-L108) |
| uam compute limits | 1024 invocations, 64 KiB shared memory, workgroup (1024, 1024, 64); textures 15 mip levels (3D 12), 16384 max rect/viewport, 2048 array layers, 16× anisotropy | [glsl_frontend.cpp:201-235](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L201-L235) |

Because `crs_sz` alone is 2048 B for compute, uam compute shaders always report at least 2048 B/warp before
local variables or spills, equal to deko3d's default; compute workloads using local arrays or spills should
budget `perWarpScratchMemorySize` above the default (the HAL requests 4096).

#### Texture and image constraints

| Layer | Constraint | Source |
| --- | --- | --- |
| Maker defaults | `type = 2D`, block-linear, `format = None` and `dimensions = {0, 0, 0}` must be set, `mipLevels = 1`; **no upper-bound check on `dimensions[]`** | [dk_image.cpp:252-260](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_image.cpp#L252-L260) |
| TIC field widths | `width_minus_one`/`height_minus_one` 16 bits (max 65536), `depth_minus_one` 14 bits (max 16384, also array layers), `view_layer_base` 11 bits (0–2047), mip levels 4 bits (max 16); oversized dims truncate silently | [tic_generate.cpp:150-184](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/maxwell/tic_generate.cpp#L150-L184) |
| Hardware caps (Mesa `nvc0` cross-check) | `MAX_TEXTURE_2D_SIZE = 16384`, 12 3D levels (2048 extent), 15 cube levels, 2048 array layers, 128M texel buffer elements | [nvc0_screen.c:123-140](https://gitlab.freedesktop.org/mesa/mesa/-/blob/03ecd8b0a517e528d790a3d252194f7b898d0e8f/src/gallium/drivers/nouveau/nvc0/nvc0_screen.c#L123-L140) |
| `DkImageView` | `layerOffset`/`layerCount` are `uint16_t`; `mipLevelOffset`/`mipLevelCount` are `uint8_t` | [deko3d.h:588-599](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L588-L599) |
| Usage rules | `UsageRender`/`UsageLoadStore`/`Usage2DEngine` need format traits; `UsagePresent` disallows pitch-linear and non-2D, layered or MSAA images | [dk_image.cpp:353-366](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_image.cpp#L353-L366) |
| Formats | Uncompressed, depth/stencil, BC1–BC7, ASTC and ETC2 (Tegra X1 decodes BC/ASTC/ETC2 in hardware); tiling and row stride follow block-linear rules | [deko3d.h:388-521](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L388-L521) |

Validate dimensions before creating an image layout; deko3d does not.

#### Other shader compilation routes

| Route | What exists | Constraint |
| --- | --- | --- |
| `uam` offline GLSL → DKSH | devkitPro's official precompiler: GLSL → Mesa GLSL → TGSI → `nv50_ir` → Maxwell SASS → `.dksh` (`-r` raw SASS, `-t` TGSI); `DekoCompiler` is a C++ class with no stable C SDK | Host CLI only; no SPIR-V or WGSL frontend ([README](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md)) |
| SPIR-V → GLSL → `uam` | `SPIRV-Cross` `CompilerGLSL` with binding remapping | Flatten `set` + `binding` into per-stage `0..N-1`; output must pass uam's Mesa 19.0.8 parser ([README:111-138](https://github.com/KhronosGroup/SPIRV-Cross/blob/41c2648c7d1d45b9c97922af2f6ad75e26802c29/README.md#L111-L138)) |
| WGSL / Naga IR → GLSL → `uam` | naga `glsl-out` with `Options { version, binding_map }` | Needs explicit `binding_map` entries and a desktop `Version`; Naga emits no DKSH or SASS ([writer.rs:702-715](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/naga/src/back/glsl/writer.rs#L702-L715)) |
| Custom SM 5.3 SASS in DKSH | The loader checks magic/offsets and binds machine code | Must honor slot conventions, GPR counts, SPH local-memory fields and compute block/barrier fields; no open SM 5.3 → DKSH compiler exists ([dk_shader.cpp:44-84](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_shader.cpp#L44-L84)) |
| Proprietary SDKs (NVN, official Vulkan) | Closed, NDA | Not DKSH drop-ins; no public source |
| On-device GLSL via `switch-mesa` | Mesa 20.1.0-rc3 static libs, Gallium nouveau on Horizon over `libdrm_nouveau` and libnx `nv` ioctls: compiles GLSL to Tegra X1 SASS **at runtime** | OpenGL contexts, not DKSH or deko3d; cannot share a `DkQueue`; no cross-API image sharing ([PKGBUILD](https://github.com/devkitPro/pacman-packages/blob/03d0d7cc1d81b1a544f00b04fc748f0b8474d107/switch/mesa/PKGBUILD#L1-L30)) |
| Vulkan on Horizon homebrew | The `switch-mesa` recipe sets `_vulkan_drivers = []` | No open-source Vulkan driver; no public loader/ICD ([patch:99-105](https://github.com/devkitPro/pacman-packages/blob/03d0d7cc1d81b1a544f00b04fc748f0b8474d107/switch/mesa/switch-mesa-20.1.0-5.patch#L99-L105)) |

On-device `uam` (JIT) is a porting hypothesis, not an upstream capability: `uam` is built only as a desktop tool.

#### Stock `wgpu` on Switch (upstream `2cbe919`)

- Built-in `Backend` variants are `Vulkan`, `Metal`, `Dx12`, `Gl`, `BrowserWebGpu`, `Noop`; there is no
  deko3d/NVN/Horizon backend and no `target_os = "horizon"` handling in `wgpu` or `wgpu-hal`
  ([backend.rs:25-101](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-types/src/backend.rs#L25-L101)).
  On Horizon, `wgpu-core`'s `vulkan`/`gles` features do not reach `wgpu-hal` through Cargo alone
  ([wgpu-core/Cargo.toml:135-186](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-core/Cargo.toml#L135-L186)).
- Stock Vulkan init loads the system loader through `ash::Entry::load()` and consumes SPIR-V; Horizon homebrew
  has no Vulkan loader/ICD and deko3d runs only SASS, so a Vulkan backend would mean writing a driver over
  libnx `nv` ioctls ([instance.rs:828-839](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-hal/src/vulkan/instance.rs#L828-L839)).
- Stock GLES init uses `khronos_egl::DynamicInstance::load_required()` (static only on Emscripten) while
  `switch-mesa` ships static libraries, and `create_surface` accepts only Xlib/Xcb/Win32/AppKit/OhosNdk/
  AndroidNdk/Wayland/Web handles, so there is no `wgpu::Surface` for a Switch `NWindow`
  ([egl.rs:772-791](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-hal/src/gles/egl.rs#L772-L791),
  [egl.rs:990-1050](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-hal/src/gles/egl.rs#L990-L1050)).
- Option A, a `switch-mesa` bridge: `gles::Adapter::new_external` wraps an already-current external GL context
  (`egl: None`), but `Instance::create_adapter_from_hal` requires the adapter to come from the instance's own
  handle and `gles::Instance` has no public constructor from an external EGL display, so this needs a
  `wgpu-hal` patch; presentation would be outside `wgpu`, and GL and deko3d queues cannot interop
  ([egl.rs:1117-1140](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-hal/src/gles/egl.rs#L1117-L1140),
  [instance.rs:425-446](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/src/api/instance.rs#L425-L446)).
- Option B, the out-of-tree `custom` feature: `Instance::from_custom` and `wgpu::backend::custom` dispatch
  traits (`InstanceInterface`, `AdapterInterface`, `DeviceInterface`, `QueueInterface`, …) let a backend run
  without a `Backend` value, but `wgpu_core` validation and pipeline compilation do not run for it, so the
  backend owns `ShaderSource` translation (an AOT DKSH lookup keyed on the source, or an on-device compiler)
  and every deko3d binding/barrier/render-pass mapping
  ([dispatch.rs:93-156](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/src/dispatch.rs#L93-L156),
  [architecture.rs:96-109](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/src/documentation/internals/architecture.rs#L96-L109)).

#### Explicitly unverified

- On-device `uam` build: not found or tested upstream.
- Public Vulkan driver/loader on Horizon homebrew: not found.
- Cross-API interop between `switch-mesa` and deko3d: not implemented or documented in the inspected sources.
- Effective runtime per-warp scratch after the 32 KiB per-SM and 512 B rounding: `numSms` and `numWarpsPerSm`
  are runtime values, so it was not computed for a specific SKU; the formulas and shortfall behavior above are
  confirmed.
