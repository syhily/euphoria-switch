# Rust public API contracts

Single home for public API contracts of workspace crates; source files carry no `///`/`//!` doc comments
(comment rules in [AGENTS.md](../AGENTS.md)). Update the matching section here whenever a documented
signature, error type, `Diag` code, precondition, or fallback/panic behavior changes. Encode invariants in
types, `Result` types, and integration tests in `tests/` (never `#[cfg(test)]` in `src/`; never widen private
items to `pub` or add `#[doc(hidden)] pub` solely for tests).

## Error model

- Data, format, container, and configuration parsers return `Result<_, yu_diag::Diag>` or typed errors
  (`Display` + `std::error::Error`), never `Result<_, String>`. `anyhow::Result` is only for CLI/devtool bins
  and `yu-translate` offline tooling. Startup CLI `parse(&str)` validators and `yu_translate` offline helpers
  (`pack_value`, `open_game_source`) may return `Result<_, String>` printed verbatim to users.
- `Diag` carries a code from the owning crate's `code` module (`code::ALL_CODES`, `code::is_registered`), a
  `Boundary` (`Data`, `Format`, `Table`, `Script`, `Domain`, `Platform`), a `Severity`, and location/cause
  fields. Cross-crate `Diag` values must use codes registered in the owning domain's `code` module (callers
  classify without parsing `detail`). `Diag::new`/`fatal`/`recoverable`/`unimplemented` take `(code,
  Severity, Boundary)`; `with_detail`/`at_data`/`at_script`/`with_cause` return `Self` by value; `Clone` is
  deep (`Box<DiagFields>`); `Display` never panics.
- Typed errors implement `Display` + `std::error::Error` (`source()` on wrappers): `Diag`; `yu_format::json::
  JsonError` (`message: String` prefixed `json: ...`); `yu_engine::Failure` (`exit: i32`, `message: String`,
  `diag: Option<Box<Diag>>`; `CliResult<T> = Result<T, Failure>`); `yu_vm::vm::VmError` (`Fatal(Diag)`/
  `Diag(Diag)`); `yu_vm::dialog::DialogError`; `yu_format` `script::literal::RewriteError` and
  `script::scenario::RewriteError`.

## Unwrap and panic policy

`clippy::unwrap_used = "deny"` in every workspace (root, `macos/`, `windows/`, `switch/`). Production `src/`
never calls `.unwrap()`: use `?`, `let ... else`/let-chains, pattern bindings (`Some(cmd @ ("COPY" | ...))`),
`unwrap_or*`, or fixed arrays (`[b[0], b[1], b[2], b[3]]`)/`copy_from_slice` for length-checked slices.
`.expect("specific invariant")` is only for provable invariants and static regexes, never untrusted input,
file decoding, or I/O. `#[allow(clippy::unwrap_used)]` appears only on integration test crate roots
(`tests/<name>.rs`, `tests/<name>/main.rs` and their child modules), `src/bin/` roots, `build.rs`, and
`yu-test-support`.

## Core crate contracts

### `yu-vfs`

- `LookupKey::new(raw: &[u8]) -> Result<LookupKey, Diag>` normalizes to canonical backslash components
  without `.`/`..` or invalid bytes (`Err(Diag)` `code::vfs::PATH`); `LookupKey::root()` (`is_root()`)
  has `parent() == None`.
- `DataSource` (`Send + Sync`) methods never panic on missing paths: `open`/`list` return `Err(Diag)`
  `code::vfs::MISSING` and `exists` returns `false`; `open_prefix`/`open_range` clamp past EOF.
  `DataSource` is also implemented for `Arc<T: DataSource + ?Sized>` so shared mounts (`Arc<Mount>`) can
  be passed to VMs, sound loaders, and `TextureStore`s without rebuilding the mount list.
- `YpfSource` returns `Err(Diag)` (`vfs.ypf.*`, e.g. `YPF_CHECKSUM`, `YPF_BAD_ENTRY`) and never panics on
  malformed headers, unsupported versions/dialects, bad compression codes, hash mismatches, or truncation.
  Runtime `YPF_PROFILE` (`crates/yu-vfs/src/ypf/profile.rs`) is the one fixed `YpfProfile`
  (`ENTRY_META_LEN = 18`, 18-byte entry metadata with a `u32` data offset): CRC-32 name hash (XOR `0xff`
  `name_key`), Adler-32 data hash, zlib only, unconditional payload hash check (`verify_payload_hash`).

### `yu-format`

- `yu_format::codec` implements CP932 directly (`as_str`, `is_lead`, `is_trail`, `char_len_at`, `next_char`,
  `decode`, `decode_lossy`, `encode`, `encode_lossy`, `encode_char`), the only runtime text encoding.
  `TextCodec` wraps `tunnel: Option<&TunnelTable>`; `Yusub`, `BootConfig`, and `Vm` hold
  `tunnel: Option<TunnelTable>` (no `Codec` unit struct or `DisplayConfig`).
- `text::TunnelTable::from_pairs(pairs: impl IntoIterator<Item = ([u8; 2], char)>) -> Result<TunnelTable, Diag>`
  rejects pairs outside tunnel lead/trail space (tunnel trails exclude `09`/`0a`/`0d`/`20`/`2c`) and duplicate
  pairs with `Err(Diag)` (`code::CODEC_INVALID`, `Boundary::Format`); exposes `pairs()`, `encode_char(ch)`.
- `json::parse(text: &str) -> Result<Value, JsonError>` rejects trailing non-whitespace, unterminated
  strings/escapes, malformed `\u` escapes, raw control bytes in strings, and malformed numbers without
  panicking; lone UTF-16 surrogates in `\u` become `U+FFFD`.

### `yu-gfx`

- `CAMOUFLAGE_ASSETS` (`yu_gfx::CAMOUFLAGE_ASSETS`): three `(script_cp932_path, ascii_asset_key)` pairs
  mapping `CG FILE="緊急回避用ダミー画像/dummy{1,2,3}"` to `emergency/dummy{1,2,3}` in `take_file`.
- `CGACT[SWAP/SWAP2]` swaps layer identities, not just attributes: besides `Layer` fields and text draws, the
  name-keyed records of each layer's processing history are exchanged between the two names (glyph chains,
  `image_results`, the `SurfaceStore` slots and the deferred ops waiting for pixels). Pixels recorded before
  the swap therefore follow the layer object they belong to; the tree structure and the automatic text target
  stay with the name. `yu-gfx/tests/state/swap_bindings.rs` pins the rebinding and
  `yu-engine/tests/capture/swap_bindings.rs` pins the pixels on the soft and wgpu renderers.
- Command-time pixels (`yu_gfx::state::CatchUpStats`): every CGACT image op executes when the command runs.
  An op whose source or target has no pixels yet (asset undecoded, target layer not created) is kept on
  `GfxState`'s deferred list (`GfxState::pending_op_count()`) and retried at the next `FrameStart`, before
  the frame is built (`GfxState::retry_pending_ops()`), and before any later CGACT on the same layer, so ops
  on one layer keep their order. A read of a layer that still has a queued op (image op, `COPY`/`COPY2`,
  `TRANSITION`/`TRANSITION2`, or a group/screen copy whose subtree has one) waits behind it with a
  recoverable diagnostic instead of reading pre-op pixels; `CGEND`, `LOAD[ID]` and `CG[FILE]` drop the ops
  queued on the layer they reset. An op that reaches the end of `cgact_image` without executing reports an
  explicit `Unimplemented` diagnostic (`gfx.imageop.unsupported`, "no command-time kernel") instead of being
  replayed later; DIFFUSION and WHIRLPOOL take that path. `GfxState::processed_layer_pixels(&mut self, &LayerId)
  -> Option<Rc<Texture>>` retries pending ops, then returns the layer's current version pixels with its
  pending text painted on top (`text_rasterizer`), or `None` when the layer has neither a version nor pending
  text. `GfxState::catch_up_stats()` (`attempts`, `image_cache_hits`, `text_cache_hits`, `fallbacks[reason]`)
  is cumulative; `FrameReport::catch_up` and `Engine::catch_up_stats()` carry the per-frame delta.
  `yu-gfx/tests/catch_up_bench.rs` is an `#[ignore]`d calibration benchmark.
- Surface store (`yu_gfx::{SurfaceStore, SurfaceVersion, SurfaceVersionId, SurfaceKey, SurfaceSource,
  SurfaceCommand, SurfaceCommandKind, SurfaceAuthority, SurfaceStats, SurfaceSink}`; route C of
  [GPU.md](GPU.md#surface-model)): every normal layer owns one `SurfaceStore` slot
  holding its current immutable `SurfaceVersion` (`Rc`; `pixels()` memoizes `to_texture()`). `FrozenSurface`
  storages are shared between versions and cloned on write, so a `COPY` result or a `SAVE` in flight keeps its
  pixels after the source is edited. `PixelStorage::storage_identity()` is the storage address and is only a
  safe cache key together with the matching `WeakStorageHandle` (`FrozenAsset::weak_storage_handle`): the weak
  handle pins the allocation, so no cache can observe the address again after the storage dies
  (`yu-gfx/tests/state/surface_store.rs`). `FrozenSurface::read_pixel(x, y) -> Option<Result<[u8; 4], Diag>>`
  is the CGINFO[ONMOUSE*/COLOR] read point: a GPU-backed version of at least 32 KiB reads a 32×32 block
  around the pixel through its `GpuRegionRead` (`yu_gfx::surface::version::gpu_surface_with_region`) and
  memoizes that one block; `None` tells the caller to use `pixel()` (CPU pixels, small textures, a version
  already read in full, or a second distinct block of the same version, which falls back to one full read so a
  multi-point query never costs more than two sync points per version) and `Some(Err)` is a failed readback
  that `CGINFO` answers as the diag. `SurfaceAuthority::Legacy` layers have no
  version yet; the first
  command-time read (`processed_layer_pixels`) or the first command on the layer installs one version and
  switches the slot to `Resident`. Every `Resident` edit (`update_surface`) publishes a new version, rebinds
  the layer texture to the new snapshot and keeps the layer's pending text pending (text is painted at read
  time on top of the version). There is no replay log: `CompositorFrame.passes` only carries screen and
  offscreen passes of `Op::{Layer, Group, Transition, Mask}`; `Op::Image`, `Op::Copy` and
  `PassTarget::Texture` no longer exist, and the renderer uploads every `frame.frozen_pixels` version a layer
  or pass references.
  `layer_surface` returns the current version when it is fresh and no text is pending. A `TextureRef::Movie`
  layer resolves through `GfxState::set_movie_loader` (`connect_glyph_loader` installs the renderer store's
  `resolve_movie_shared`), so `COPY`/`CGACT` on a movie layer decode the current frame at command time and
  publish a version; `YMV` frame changes and `YMVEND` reset the layer's surface slot (new epoch) so no stale
  version is served. `freeze_composite`
  (group and `:/W0/` sources of `COPY`/`COPY2`; `:/W0/` with or without the trailing slash is the main
  set) retries pending ops, materializes each child that still has pending text through one read
  (`materialize_leaf`), skips children without a texture, and composes the rest into a `Deferred::Composite`, so
  a screen or group copy freezes into an independent version at command time; an empty screen freezes to its
  clear colour. With a sink installed the copy first goes through `GfxState::freeze_frame`, which freezes the
  presentation frame by reference (asset, movie and snapshot references rewritten to version snapshots,
  pending leaf text materialized) and passes it as `SurfaceInput::Frame(frame, PassTarget)` ahead of the CPU
  composite; the sink renders the frame's offscreen passes and then the target pass with its own
  `ExactComposer`, mirroring the present planner's draw parameters, so fractional positions, any affine
  scale, masks, clips and nested non-group children freeze exactly as present shows them
  (`yu-render/tests/wgpu/surface_sink.rs`: frozen == presented, no CPU fallback). Only the readiness
  refusals stay (`HiddenWindow`, `GroupCanvasEmpty`, `GroupPendingText`, `ChildNoPixels`,
  `ChildTextUnpaintable`, `NodeMissing`, `OverlayNotReady`). When no sink takes the frame but one takes the
  `COPY` of the CPU composite, it materializes that composite on the GPU: the sink owns
  an `ExactComposer` (the renderer's `exact_compute`/`exact_carry_relaxed` tuning, `None` without it), draws
  the `GpuCompositePlan` layer by layer over the cleared output canvas, resets its uniform ring after every
  submit and submits mid-composite when the ring fills, and joins the sink's retirement (`forget_textures`),
  audit (`sink.exact.bind_groups`) and memory accounting (`SinkMemory::exact`); `SurfaceSinkStats::composites`
  counts them and nothing is read back (`yu-render/tests/wgpu/surface_sink.rs`). A clipped or scaled layer, or a
  disabled exact composer, falls back to the CPU composite. Every refusal
  is a `FreezeRefusal` (`NodeMissing`, `HiddenWindow`, `RegionOutOfBounds`, `OverlayNotReady`,
  `CompositeRejected`, `TransitionUnsupported`, `NestedNonGroup`, `ChildNotExecutable`, `ChildOffsetOverflow`,
  `MainGroupNested`, `GroupPendingText`, `GroupCanvasEmpty`, `ChildTextUnpaintable`, `ChildNoPixels`; `ALL`,
  `COUNT`, `index()`, `name()`, `permanent()`), counted in `SurfaceStats::freeze_refusals` and named in the
  deferred copy's diagnostic ("copy source `X` was not frozen: child_text_unpaintable; the copy waits for the
  next tick"). The structural ones (`NodeMissing`, `RegionOutOfBounds`, `NestedNonGroup`, `ChildOffsetOverflow`,
  `MainGroupNested`, `GroupCanvasEmpty`) never change, so they report `Unimplemented` once and the copy is
  dropped with the target keeping its pixels; the rest are retried every `FrameStart`. A screen
  copy freezes what the frame presents: a subtitle overlay is composited over the tree, and a movie overlay
  takes the place of the tree (black clear, the movie frame, then the subtitle); only a hidden main window
  still defers the copy. A copy
  whose source has pending text freezes the text-less base and moves the text draws to the target so they are
  painted over the copy. `COPY`/`COPY2` crop once: the sink crops the full source on the GPU, the CPU kernel
  crops `copy_region` itself. CG file reset,
  `CGACT[TRANSITION]`/`[TRANSITION2]` produce the output version at command time when every source resolves
  (`layer_surface_without_text`, with each source's pending text painted in) and the output has no pending
  text: an unanchored `TRANSITION` is
  `blend_transition_images(from, to, blend)` over the output size, an anchored one is
  `transition_into(output, from, to, dx, dy, blend)`, and `TRANSITION2` is
  `transition2_into(output, from, to, mask, params)` (`SurfaceOp::Transition`); the sink takes the command
  first (`Program::Lerp` / `Program::Transition` over `[base, from, to, (mask)]`, byte-identical to the
  kernels on Metal, `Fill` inputs materialized to pixels) and the kernels run only as the fallback; otherwise
  the command reports a recoverable diagnostic and the output keeps its pixels.
  `LOAD[ID]` and CGEND bump the slot `epoch` (`forget_pixels`), `SWAP` exchanges slots, and `FrameEnd` retires
  published versions whose snapshot no longer backs the layer texture, then flushes the sink. Installed
  (catch-up) versions are evicted LRU beyond 32 MiB; published ones stay pinned by the layer. The
  `SurfaceCommand` journal (per tick, 4096 cap; `GfxState::surface_commands()`) records
  `(seq, key, op, sources → result)` for every publish or install (when the journal is full it drops its
  oldest half); `SurfaceOp` carries the owned
  parameters of every `SurfaceEdit` class (`Repaint { paint, region }`, `Filter { region, op }`, `Merge(Blend)`,
  `Scale`, `Copy`, `Text(TextDraw)` for a font run painted at command time — the draw keeps the full
  `TextStyle`, including `vertical` and the punctuation nudge, so a GPU sink can render vertical text —
  and `Glyph` for an opaque glyph-sheet blit) and `SurfaceCommandKind` is derived from it. An optional
  `SurfaceSink` (`GfxState::set_surface_sink`) is a two-phase decision point: `execute(&command,
  &[SurfaceInput])` runs before the CPU kernel and answers `SurfaceOutcome::Cpu` (kernel runs) or
  `SurfaceOutcome::Gpu(GpuSurface { surface, alpha_aware })` (kernel skipped; the sink builds `surface` with
  `yu_gfx::surface::version::gpu_surface`, a `Deferred::Lazy` storage whose `read_pixels()` invokes the sink's
  `GpuReadback` (`Result<Rc<Texture>, Diag>`) and memoizes success only; `pixels()`/`to_texture()` fall back
  to a transparent texture for that single call and record the failure, so the sink owns the storage identity
  present uses to adopt its texture and nothing caches a failed read; `alpha_aware` reproduces the kernel's
  `flag7e` when the op has one); `published(&command)` then binds the final version id for the sink and
  `flush()` runs at `FrameEnd`. A failed readback — a `read_now` error, or `gpu.surface_sink.released` once
  the sink that produced the surface is gone (a reinstall or restart) — logs one warning per attempt,
  counts `SurfaceSinkStats::readback_failures` and reaches the semantic layer as a recoverable diag: a CPU
  kernel that could not read its GPU source publishes nothing (`update_surface`, `TRANSITION` and `COPY`
  keep the old version), catch-up text over a failed read falls back with reason `readback` and caches
  nothing, `CGINFO` answers the diag, `GfxCapture::capture` (`SAVE`) answers `Err` so the saved slot keeps
  its image, and a present-time read fails the frame so the previous one stays.
  `WgpuRenderer::set_gpu_budget(bytes)` pins the total GPU budget for the `TargetSet`
  (screen/offscreen/snapshot targets) and for every `LayerSurfaces` without an explicit budget (`0` restores
  the platform default: 2 GiB elsewhere; on Horizon `with_horizon_budgets` applies `GpuBudgets::HORIZON`,
  whose explicit per-pool caps take precedence, 64 MiB targets and 96 MiB surfaces); an allocation over
  budget makes the sink refuse the op, the CPU kernel runs instead and a recoverable diag is logged.
  `WgpuRenderer::target_bytes()` reports `(allocated, cap)` for the budget watermark.
  GPU-backed versions feed every CPU reader
  (`layer_surface`, CGINFO, later CPU edits) through that readback and present reuses the
  sink's texture through `TextureCache::cached_frozen` when the renderer adopted its storage identity,
  otherwise it uploads the read-back pixels. `CGACT[TRIM]` always takes the command-time path and, as a read
  point, materializes a `Legacy` target first (`materialize_resident`) so the crop is complete when the
  command returns. `GfxState::surface_stats()` is cumulative for `commands`, `versions_created`, `cow_bytes`
  (bytes of shared storage replaced by a publish) and `flushes` (sink flushes that reported a submit), and a
  snapshot for `resident_layers`, `installed_bytes` and `pinned_bytes` (logical canvas bytes) and
  `cpu_pixels_bytes`/`cpu_pixel_storages` (the decoded pixel bytes and texture count the pixel registry
  attributes to `yu-gfx` holders: the layer versions, the `frozen_pixels` entries, their memos and readback
  blocks; `GfxState::cpu_pixel_ledger()` returns the same pair and `frozen_pixels` counts the entries).
  `GfxState::set_cpu_pixel_budget(bytes)` bounds it (128 MiB on hosts, 32 MiB on Horizon): at every FrameEnd
  the coldest holders that were not read during the tick are rewritten so their decoded assets become a lazy
  reload through the asset loader and their memos drop, at most eight per tick; the next read decodes the
  asset again, so a copy that the EA alpha sampling reads every tick keeps its pixels and never thrashes.
  `gpu_snapshot_bytes` and
  `gpu_snapshot_versions` are the GPU ledger of frozen snapshots: every slot version and `frozen_pixels`
  entry whose readback closure still owns a sink texture counts its canvas bytes once (`GfxState::
  gpu_snapshot_ledger()` returns the same pair). `GfxState::set_gpu_snapshot_budget(bytes)` bounds it (64 MiB
  on hosts, 16 MiB on Horizon by default); at every FrameEnd the coldest gpu-backed snapshots are read back
  to CPU pixels and their closures released, at most eight per tick, so a hidden page's copies leave the GPU
  without a gfx rebuild while a snapshot that is still read keeps its GPU copy (`FrozenSurface::
  release_gpu()` drops it explicitly). `kind_calls`, `kind_gpu` and `kind_us`
  (indexed by `SurfaceCommandKind::index()`) count every published version per kind, the commands the sink
  took and the time spent inside `SurfaceSink::execute`, so `kind_calls` sums to `versions_created` and
  `kind_us` sums to `apply_us`; `kernel_ns` and `kind_kernel_ns` time the CPU kernels (`update_surface`,
  `COPY` and `TRANSITION`) that run when the sink answers `Cpu`, so a kind with `kind_gpu == 0` shows its
  real cost there while `kind_us` stays at the sink's share; `op_calls` (indexed by
  `SurfaceOpClass::index()`, one class per `SurfaceOp` variant) splits the coarse kinds, so `Text`, `Glyph`
  and `Repaint` are told apart under `Paint`.
  `freeze_refusals` (indexed by `FreezeRefusal::index()`) counts every refused `freeze_composite`, and
  `op_gpu` counts, per `SurfaceOpClass`, the commands the sink took.
  `copy_sources` (indexed by `CopySource::index()`) counts every issued
  `COPY`/`COPY2`/`TEXCOPY` command by source kind (`Root` is the main set, `Group` another group, `Layer` a
  source still on its base texture, `Snapshot` a source whose texture is a published snapshot, `Missing` an
  absent source), and a deferred copy that retries is counted once. `yu-gfx/tests/state/surface_store.rs` and
  `yu-gfx/tests/state/copy2.rs` pin these contracts.

### `yu-engine`

- `Engine::new`/`restart`/`tick` return `CliResult` (`restart` preserves project/options; `tick` returns
  `CliResult<RenderedFrame>`, `Err(Failure)` on script fatal errors/I/O failures, never panics). Text/render
  getters borrowing active VM/graphics state return `Option` (`None` before boot/after shutdown).
- Realtime pacing contract: `Engine::tick_realtime[_at]` runs exactly one logic step and feeds the wall-clock
  `now_ms` (`RealtimeClock::advance`, microseconds accumulated then rounded) to the VM as the live clock; there
  is no per-call catch-up loop and no wall-time cap, so a stall is one tick and `_OS_TIME` never lags.
  `Engine::tick_realtime_skip_render[_at]` runs the same tick through `RenderSink::Skip`: VM, commands, state
  and the logic frame advance and missing assets are preloaded, but `renderer.render` is not called, the
  previous surface is reused, `FrameReport::rendered` is false and `last_frame` is left untouched so the frame
  stays dirty and renders on the next non-skip tick. `Engine::script_fps_skip() -> Option<(u32, bool)>`
  exposes `FPS[SET]`/`FPS[SKIP]` read-only for host pacing. Fixed `Engine::tick()` keeps a fixed 16 ms clock.
- `TASK[RESTART]` requests an extra logical frame (`Effect::RequestExtraFrame`, visible as
  `ChainReport::logical_frames == 2` for that tick) whenever the slot is present; the value is evaluated and
  ignored, so `RESTART=0` also requests it (`crates/yu-vm/tests/vm/handlers/task_restart.rs`).
- `GfxState::set_text_rasterizer` takes `FnMut(TextPaintRequest<'_>) -> Option<TextPaint>` where the request is
  `Draw(&TextDraw)` (manual `CGACT[TEXT]`) or `Layout(&TextLayoutFrame)` (auto text); `connect_command_text`
  answers both from the shared `TextComposer` (`collect_glyphs`, `paint_layout`).
- The ONMOUSE/COLOR `StoreSampler` and the `GfxCapture` used by `SAVE[ID]`/`LOAD[ID]` share one auxiliary
  `TextureStore` (`RenderTuning { prefetch: false, prefetch_mb: 0, asset_cache_mb: min(16, ..) }`) through
  `Rc<RefCell<TextureStore>>`; `GfxCapture::new(store)` wraps an owned store for callers that build one,
  `GfxCapture::with_store(handle)` takes the shared handle and `textures()`/`textures_mut()` return
  `Ref`/`RefMut` of it. The renderer keeps its own store. All stores sharing one `ResidentAssets` set
  read the same source alpha-channel flags; each cache entry remembers the flag it was published with,
  budget eviction releases only the evicted pixel copy and leaves the flags in place while another store
  still serves the asset, and `TextureStore::set_resident_assets` republishes every cached texture with its
  flag into the new set so an `Engine::restart()` keeps alpha for textures the renderer still holds.
  `GfxState::set_asset_loader` is paired with `GfxState::set_alpha_prober` (`TextureStore::probe_alpha_channel`):
  `CGACT` copies, swaps and freezes ask whether a layer's asset has an alpha channel, and the prober answers
  from the first 64 source bytes (PNG IHDR colour type, BMP bit depth) — the same flag a decode would record —
  without decoding; without a prober the question falls back to loading the asset.
  `SAVE[ID]` (`LayerCapture::capture(&mut self,
  &mut GfxState, ..)`) reads the layer through `processed_layer_pixels` (retrying pending ops, reading a
  GPU-backed version back through its lazy storage), then `layer_surface`, then the frozen snapshot a
  `TextureRef::Snapshot` points at; there is no copy chain. `LOAD[ID]` installs the `CapturedImage` through
  `GfxState::install_captured(id, size, rgba)`: the pixels become the layer's version in a new epoch
  (`SurfaceOp::Load`), bound as its texture, with text and glyph chains cleared.
- `Engine::ui_screen_state() -> Option<&ScreenState>` (`yu_vm::screen_state::ScreenState`) tracks `base`
  (`Title` on `ES.TITLE.LOOP`, `GameMain` on `ES.GAMEMAIN.LOOP`) and `overlay` (`Menu`/`Config`/`FontSelect`/
  `Save`/`Load`/`QuickSave`/`QuickLoad`/`PrevSelect`/`Log`/... on `*.LOOP`, cleared on `es.S.RETURN*`, expired
  after 180 frames without a matching label) by observing labels at AOT `note_screen_site`/block entry,
  `native_chain` entry, non-AOT `step_one_fast`, and `call_task_at_label` landings; never touches script
  variables or VM frames.
- `Vm::call_task_at_label(task, label)` returns `Ok(false)` without pushing a frame when `st.frames.len() >=
  GOSUB_MAX_CALLS - 4` (avoids `rt.nesting`); missing labels return `Err(VmError)`.
- Fixed boot/runtime policy (`EngineOptions::yusub: Option<Vec<u8>>` via `Yusub::from_bytes` is the only
  translation input; `tunnel: None` = plain CP932): script key is fixed `yu_format::key::SCRIPT_KEY` =
  `[0x78, 0x1b, 0x73, 0x30]`; `math3d_position_scale` fixed `1.28`; icons embedded; video only
  `mpeg::MpegMovieHost` via `crate::movie::build_movie_host()` on `yu-codec`
  (an in-tree MPEG-1 program stream player: ISO/IEC 11172-1 demux over a 512 KiB sliding window, ISO/IEC
  11172-2 video and ISO/IEC 11172-3 audio Layers I/II/III;
  `Decoder::with_reader` pulls 128 KiB chunks from any `Read + Seek`, so a movie never loads as a whole).
  `MovieHost::open_reader` is the primary entry: `yu-vm` obtains a `yu_format::source::ReadSeek` plus the
  length from `DataSource::open_reader`/`file_len` (`DirSource` and `Mount` stream loose files; `MemSource`
  and compressed YPF entries return no reader and fall back to `open_owned`), and the host keeps only the
  window, the video ring, the decoder reference frames and the last RGBA frame resident (about 9 MiB for a
  1024×768 movie instead of 45–186 MiB). `resident_bytes()` reports what is still held and the macOS soak
  subtracts it from the live malloc slope; the host drops the decoder once the video and audio streams have
  drained and keeps the last frame presentable. `audio_stream_layer` on `yu_format::movie::mpeg` still
  classifies the first audio frame for callers that need the layer without decoding; bundled assets
  via `Project::overlay()` `SharedMem` (mount order: pack, loose, resources, `overlay`; loose directory sources
  hide only files carrying the `YPF\0` magic, so non-YPF `.ypf` files such as the `pac/*.ypf` MPEG-PS movies
  stay readable as loose files); VM events emitted directly via `emit`
  (only `FrameStart`, `FrameEnd`, `Text`, `DomainCall` variants). Removed and absent:
  `translate.json` loading/script scans, `yu_engine::patch`/`PatchSelection`/`PatchKind`/hook.ini/`codecs.json`/
  `sjis_ext.bin`/UIF/`TextTransform` patch layer, `Project::patch_root`/`patch_root` args, `SourceOrder`,
  `update*.ypf` layering, `ProjectOverlaySource`/`extra_overlay`, `ChecksumPolicy` (Adler-32 check is
  unconditional), key-cracking (`yu_engine::keys`, `resolve_script_key`, `script_key` option), PE icon/`math3d`
  auto-detection, `MovieBackend`/`MovieHostFactory`/`MovieHostSelector`/`UnavailableMovieHost`/
  `EngineOptions::movie_backend`/`movie_external_factory`, `EngineOptions`/`BootConfig` fields
  `record_events`/`unfused`/`debug_mode`/`screen_color`/`dx_mode`/`os_sound`/`media_readonly`, VM profiling
  counters/`events` Vec/`VariableStore` fingerprint cache, `GlyphRun`/`TextStroke`/`TextStyle.stroke`/
  `line_spacing`, `font_summary`/`glyph_cache_stats`/`render_phases`/`CacheStats`/`TranslationStats`/
  `payload_bytes_read`/`take_decode_stats`/`DecodeStats`/`StreamCounters`/texture `decode_us`/`decode_bytes`/
  write-only timing fields. `Project` exposes `root()`/`aux_root()` (no `data_root`).

- `Engine::input_counter_after_next_tick(button: &str) -> Option<i64>`: non-mutating prediction of `button`'s
  input counter after the next `tick()` (`timeline.effective(self.frame + 1)` stepped through `Counter::step`,
  respecting enabled input sources and `repressed`); `None` when VM is absent or button name is unknown.

### `yu_format::translation` (`TranslationTable`, `yusub`)

Lives in `yu_format::translation` (`yu_vm::translation` removed). `TranslationTable` exposes read-only
`lookup_word`/`lookup_call_arg`/`literals_for` (callers match `Option<Value::Str>` at `GOSUB` via
`lookup_call_arg`). `Yusub { pub table: TranslationTable, pub tunnel: Option<TunnelTable> }` (magic `"YSUB"`,
version 1):

- `to_bytes()` writes `0` codec-id word, sorted word/call/literal/scenario sections, optional trailing
  speaker-name prefix section (`u32` count + `(match_off, match_len, display_off, display_len)` records into
  shared byte pool), and tunnel digest. `from_bytes` validates magic, version, zero codec id, ranges, UTF-8
  names, unit kinds, codepoints, and digest (`Err(Diag)` `fmt.magic` instead of panic; missing optional
  section skipped).
- `speaker_name_prefixes()` returns `(match_prefix, display_prefix)` pairs built by `compile` from two-part
  registrations (`match_translation` with `／` and non-spoiler `name_translation`, plus `mark_map` marks)
  when `true_names == false` (`display_prefix = name_translation`; `true_names == true` uses right segment),
  sorted longest `match_prefix` first. At page start (`text.bytes` empty) `op_word` rewrites a translated
  `WORD`'s leading `match_prefix` to `display_prefix` (`？？？／惠辅：“……”` → `？？？：“……”`); revealed lines pass.
- When `BootConfig::translation` has non-zero `word_count()`/`scenario_count()` or non-empty
  `speaker_name_prefixes()`, `GOSUB` to `es.TX.CHARNAME.CHK` (interpreter `op_gosub`, `Plan::Gosub`, AOT `call`)
  returns immediately without pushing a frame, keeping `speaker：“…”` inline instead of on `NAMEW`.
  Untranslated runs and literal-only tables skip nothing.

### `yu-translate` and offline tools

- `yu_translate::compile` exposes `open_game_source(root) -> Result<Box<dyn DataSource>, String>`,
  `compile_dir(input: &Path, source: &dyn DataSource, script_key: [u8; 4], true_names: bool) ->
  Result<LoadedTranslation, Diag>` (calls `pack_value`), `compile(document: &Value, label: &str, source: &dyn
  DataSource, script_key: [u8; 4], true_names: bool) -> Result<LoadedTranslation, Diag>` (schema
  `yuris-translate-1`/`yuris-translate-2`; CP932 + tunnel), plus `encode_text`/`allocate_tunnel`/`collect_pairs`.
  `LoadedTranslation { table, tunnel, report }` (`report.summary()`).
- `yu_translate::pack_value(input: &Path) -> Result<Value, String>` merges a translation directory
  (`metadata.json` `SCHEMA_V1`/`SCHEMA_V2`) into a root `Value` in memory (no `translate.json` written).
  Removed: `yu-translate pack` subcommand, `pack-translation` bin, `yu_devtools::export` CSV export.
  `yu-unpack` lives in `yu_devtools::unpack` (with `output` helper); `yu-devtools` does not depend on
  `yu-translate` or `yu-vm` (no `scenario_walk` in `yu_engine`).
- Bin `yu-yusub` (`yu-translate --bin yu-yusub -- <GAME_DATA_ROOT> <TRANSLATE_DIR> <OUTPUT.yusub>`) runs
  `open_game_source` → `compile_dir(..., SCRIPT_KEY, false)` → `Yusub { table, tunnel }.to_bytes()` →
  roundtrip check with `Yusub::from_bytes`. Switch embeds `YU_YUSUB` (`yusub_bytes()`) via
  `EngineFactoryConfig::yusub` when set to an existing file (otherwise empty). Windows/Linux embed compressed
  `YUSUB_Z` via `windows/build.rs`/`linux/build.rs` when `game/pac/bn.ypf` or local cache exists (otherwise
  `&[]`); macOS packs compressed `yusub` into `localization_pack.bin` inside section `__DATA_CONST,__yulocal`
  via `macos/build.rs` when present (linked only into `arm64` when `EUPHORIA_MACOS_UNIVERSAL=1`, with `x86_64`
  reading offsets from it via `euphoria_macos::embedded_pack::read_shared_pack_range`). `yusub` is never
  committed to git.
- Bin `yu-aot` takes only `<game-dir> <output.rs>` using built-in `src/bin/aot/hot.tsv` (`include_str!`).

### `yu-host` and `yu-render`

- `trigger_game_button(engine, button_name) -> bool` (`yu_host::button`) sets trigger/callback flags
  (`@0x512`/`@0x50b`) on the enabled slot named `button_name` so `SYSTEM` (`es.BT.GOSUB.EXEC`) runs `.ON` on
  its own GOSUB frame (not `call_task_at_label`); `false` if missing/unselectable or write fails.
- `yu-engine` and `yu-host` expose feature `wgpu-backend` (enabled by default; enables
  `yu-render/backend-wgpu`, `Engine::wgpu_renderer[_mut]` and `EngineOptions::gpu_context`). Switch enables
  `wgpu-backend` and `yu-render/backend-wgpu` unconditionally and has no Cargo features. `yu-render` has only the
  `backend-wgpu` GPU backend feature (plus the dev-test `test-support` feature) and no bins; its
  `backend-soft` feature was removed. `yu-shader` has no runtime features: `codegen-spirv`, `codegen-msl` and
  `codegen-hlsl` turn on the matching naga backend for host validation, `codegen` enables all three and the two
  offline bins `shader-plan` (`--print`, `--check`, `--verify <dir> --target <dksh|metallib|dxil|spv|all>`) and
  `shader-pack` (`<dksh|msl|hlsl|spv> <out-dir>`).
  `WgpuRenderer` is constructed only from an existing `GpuContext` via
  `new_with_context[_and_tuning]` (`GpuBackend` and `new_with_options*` constructors were removed).
- `yu_render::wgpu::WgpuSurfaceSink` is the `backend-wgpu` `SurfaceSink`. `FrameRenderer::install_surface_sink`
  (default `false`; `WgpuRenderer` creates the sink from a clone of its `GpuContext` and installs it into the
  `GfxState`; `yu-engine` calls it right after the renderer is built) returns whether a GPU command sink is
  active. The sink owns its own `PipelineCache`, `TextureCache`, `LayerSurfaces` and `ReadbackCache` on the
  shared device, keeps one command encoder per tick, and executes these ops at command time: region
  `Filter { RectPaint/RectPaint2/RectPaint3 }` and region `Repaint` (base blit plus the paint quad through the
  renderer's `encode_command_pass`), `Copy` (clear plus region blit; `cgact_copy` asks the sink before
  freezing), `Scale`/`ScaleHundredths` (`Program::Resample` with the frame path's per-pixel map tables, so the
  no-region case now produces a real resampled texture instead of a sampled alias) and `Merge`/`Merge2`
  (`Program::Merge` / `Program::Composite` mode 0 with the CPU blend's layer alphas and offset), `Resize`
  (clear to the engine's gray transparent plus the clipped base blit, new size as canvas and display) and
  whole-surface filters (`Program::Transform`: SEPIA, MONO, SAIDO, AKARUSA, MOSAIC, RASTER/2/3, BLUR/2/3 with
  the frame path's mode codes; BLUR4 and region filters answer `Cpu` because the GPU kernel is whole-surface).
  Source surfaces are reused through their storage identity or uploaded once, vertex data is appended per
  command within the tick, and a read point submits the tick encoder before `ReadbackCache::read_now`. Pixel
  transforms (`HORIZONTAL`/`VERTICAL`/`REVERSE`, Transform modes 1/2/0; mode 9, the float rotation branch, was
  removed on 2027-01-01 because no `SurfaceOp` ever produced it) and the official negative-angle
  `Size4` (`Program::Size4`: the ratio-2 modern average, the general box sum with `i16` wrapping and the
  supersample kernel) and `Rotation` (`Program::Rotate`: the 16.16 fixed-point kernel with the per-row span
  clipping, right angles and 180° as exact mappings; `yu_gfx::surface::rotation::fixed_point` computes the
  host-side constants so both sides share the same f64 trig) also execute and match the CPU kernels byte for
  byte, as does the negative-angle `Rotation` fill (`0xcc` on every channel when `degrees % 360 < 0` without
  reuse). Glyph blits answer `Cpu`, as do a `Fill` source and a zero-size canvas. `SurfaceSink::supports(&SurfaceOp)`
  (default `false`) decides whether a filter runs on the sink or through the CPU kernel; either way the
  filter executes at command time. The sink also executes `Text` and
  `Meido`: the engine owns one `Rc<RefCell<TextComposer>>` and hands it to the renderer through
  `FrameRenderer::adopt_text_composer` (the wgpu renderer takes it, custom renderers keep their own), so
  present-time text, the sink and the CPU rasterizer share one font stack and glyph cache
  (`FrameRenderer::text_composer` returns a `TextComposerRef` guard derefing to `TextComposer`);
  `CGACT[TEXT]` asks the sink first, the shared composer collects the glyphs, `TextGpuRenderer::build` places
  them and `encode_quad_draw_run` draws them. Each command freezes a prefix of the glyph placements over
  its base. Reading or sampling a prefix materializes that version; frame end materializes the remaining
  live versions. Consecutive draws can therefore share a batch without overwriting a saved version; a burst
  of N draws allocates one texture per observed prefix instead of N. `FrameEnd` retires the superseded
  versions before the flush, so only the layer's current version and the versions a reader still holds
  materialize there. A draw whose glyphs all fall outside the canvas publishes an alias of its source (no
  new storage, no readback). Only frame-time text reuses the per-layer output cache. A sink refusal falls
  back to the CPU rasterizer and then to a pending draw.
  `yu-engine/tests/engine/surface_text.rs` drives `CGACT[TEXT]` from inside a VM tick and pins one sink
  execution plus byte parity with the soft renderer, before and after `Engine::restart()` (which reinstalls
  the sink into the fresh `GfxState`). The GPU glyph pipeline is the authority for version pixels (byte parity
  with the CPU composer is not a gate; `text_gpu.rs` pins the two-step rounding difference). `MEIDO` runs as
  Transform mode 3. `WgpuRenderer` drains the sink's
  produced textures at frame start and registers them with `TextureCache::insert_frozen_gpu`, so
  `prepare_frozen` reuses the GPU texture (`cached_frozen`) instead of
  reading back and uploading. The frame-end `flush()` does not submit: it materializes the live text
  prefixes into the tick encoder and hands that encoder to the renderer, whose first submit of the frame
  (frozen surfaces, screen readback or screen pass) chains it in front of its own command buffer, so a
  rendered frame costs one queue submit instead of two and the text passes order before anything that
  samples them. When the engine skips the render it calls `FrameRenderer::settle_surface_sink()` and the
  sink submits the encoder itself before the next tick can overwrite the shared vertex range; a render
  that fails before its first submit submits the handed-over encoder on the way out.
  `WgpuRenderer::surface_sink_stats()` reports `executed`, `flushes` (frame-end
  flushes that handed a pending encoder to the next submit), `submits` (every encoder submit, including the
  frame submit that carries the sink encoder), `readpoint_submits` (the ones a read point
  forced), `readbacks`, `upload_bytes`, `readback_bytes`, `readback_us`, the p50/p95/p99 of the last 256
  readbacks, `retired` (textures recycled after their fence), `resident_bytes` (live plus pooled
  command-time textures), `input_bytes` (uploads of CPU-pixel sources), `text_deferred` and
  `text_materialized` (text versions published as prefixes without GPU work and prefix materializations)
  and `peak_live_textures` (the high-water mark of checked-out plus in-flight sink textures). An upload
  lives in the sink's
  own `TextureCache` for the tick that used it: `flush()` keeps the sources its tick used, trims them to
  an LRU byte budget (32 MiB on Horizon, 128 MiB elsewhere) and releases every other upload at once, and an
  upload past the budget inside a tick submits the pending encoder and evicts the least recently used
  entries first. Upload eviction uses queue ordering without a blocking device poll. Bind groups are
  released by retirement: when a texture leaves the `LayerSurfaces` registry (dropped, evicted from the pool,
  reset) or the `TextureCache` (`remove`, eviction, asset or movie replacement), every cached bind group
  that referenced it is dropped in the same tick, so a `wgpu::BindGroup` never keeps a retired texture
  alive through its `TextureView`. The same drain reaches the exact composer's own bind-group cache
  (`ExactComposer::forget_textures`; its keys name the destination, source and mask textures) and the
  renderer collects the ids the sink, `TargetSet` and `TextureCache` retire, so a texture produced by the
  sink and adopted for present stops pinning groups in either cache once it dies.
  `PipelineCache` keeps a reverse index (texture id → cached group), so retirement drops exactly the groups
  that name a retired texture in O(retired); the atlas is shared between the sink and the renderer, so
  `TextGpuRenderer::begin_frame` hands its retired page ids to the sink as well, and every renderer frame
  submit advances the sink's retirement queue, so a texture that lost its last reference in a quiet scene — a
  CGEND with no later command — still reaches the fence and the pool instead of waiting for the next sink
  submit. The full audit sweep stays out of the per-frame path (it cost 1–1.5 ms per CG-switching frame when
  it ran on every submit); it runs only through `pinned_groups()`, the debug build's 60-frame log and the
  tests.
  `WgpuRenderer::pinned_groups()` and `GpuMemory::unaccounted_groups` count the groups that still reference a
  non-live texture across all three caches after that sweep (zero in the tests; debug builds log offenders
  every 60 frames).
  An `acquire` over the surface budget first drops the pool and recycles fence-complete
  textures, then submits the pending encoder and recycles again before it refuses and the op falls back to
  the CPU kernel. Uploads distinguish
  different regions and canvases of the same pixel storage. The sink
  checks the weak pixel-storage handle before reusing an upload or a GPU result. Retiring a texture revokes
  weak references to its old contents before the pool makes the allocation available for another draw.
  deko3d aborts the process on an nvmap failure, so these budgets limit the memory held by command-heavy
  scenes. `WgpuRenderer::gpu_memory()` sums the live GPU
  bytes the renderer owns (targets, surfaces, texture cache, sink surfaces/uploads/readback, glyph atlas and
  text layers, vertex buffers, frame-time text uploads; the sink part covers its surfaces, input textures,
  readback and vertex buffers, exact composer scratch, its own target set, the produced textures awaiting
  handover and the upload/fill inputs), `gpu_budgets()` returns the eight caps as a
  `GpuBudgets` (targets, renderer surfaces, sink surfaces, texture store, sink inputs, text layers, glyph
  atlas, idle texture pool; `set_gpu_budgets(&GpuBudgets)` applies all of them at once, evicting sink uploads
  and text caches down to the new caps, trimming both idle texture pools (the renderer's and the sink's) to the
  new idle budget and releasing the readback and vertex buffers so they rebuild at the sizes the new budgets
  allow), `composer` and `uniform_buffers` count the exact composer's scratch, prefix and
  uniform storage and the cached bind groups' uniform buffers, and `gpu_memory_cap()` is the budget sum plus
  the fixed per-surface and vertex allowances; the swapchain images are the only GPU holder outside
  `gpu_memory()` (on the Switch HAL they are an image MemBlock and therefore inside `memory_stats()`);
  `WindowPresenter::swapchain_bytes()` estimates them as extent × format bytes × three drawables, which the
  macOS soak records beside `metal_bytes − gpu_total`. The sink's resample tables are per axis: the
  `SIZE`/`SCALE` mapping is separable, so `scale` evaluates the CPU `axis` kernel once per destination column
  and once per row (`(dst_w + dst_h) × 8` bytes, 16 KiB at 1280×720)
  and the resample shader reads `map_axes[x]` and `map_axes[dst_w + y]`; `SurfaceSinkStats::resample_map_bytes`
  reports the last table and `SurfaceSinkStats::cpu_fallbacks` counts the commands the sink handed back to the
  CPU kernel, split by `cpu_fallbacks_by` (`CpuFallback`: `InputShape`, `UnsupportedOp`, `FrameComposite`,
  `Budget`, `GpuFailure`) beside `budget_refusals`, the `acquire` calls that still failed after the recycle
  retry. A paint, transform or text over a `Fill` source runs on the GPU: `SinkShared::fill_texture` builds
  the base from the fill alone — a uniform fill is one `clear(rgba)`, the `FILE=""` canvas (one grey pixel on
  black padding) is `clear(padding)` plus a one-pixel copy from a cleared 1×1 texture — so nothing is
  materialized on the CPU or uploaded. Bases live in the sink's `TextureCache` under the input budget, keyed
  by the fill's canvas, covered size and colours (one base per distinct fill per tick, shared by every op on
  it), and are released at `flush` with the cold uploads; dropping an input texture (`drop_input_texture`)
  notifies both the sink's `PipelineCache` and its exact composer, which also cleared the stale
  `sink.exact.bind_groups` the audit reported on the real game. On the real game the only fallbacks left are
  the 18 copies of a `Fill` (the CPU kernel crops a fill as a descriptor, no pixels) and the 25 `blank`
  clears that never reach the sink; the painted fill layers that are never presented now hold GPU textures
  (+5–8 MiB of image blocks through the mock, 6–9 fewer blocks), CPU pixel bytes are unchanged.
  `SurfaceSinkStats::pool_created` / `pool_reused` accumulate the sink's `LayerSurfaces` pool hits across
  frames (`SurfaceStats::created` / `reused` themselves reset every `begin_frame`). The earlier
  per-pixel table (16 bytes per destination pixel, 14.75 MiB at 720p) was rebuilt and uploaded on every scale
  and owned a 16 MiB buffer-pool slab on the Switch HAL.
  `GpuBudgets::HORIZON` is the Horizon budget table, applied in `WgpuRenderer::new_with_context_and_tuning`
  on Horizon (the texture store cap stays whatever the host's `RenderTuning` asked for) and referenced by the
  `cfg(target_os = "horizon")` constants: targets 64 MiB, renderer surfaces 64 MiB, sink surfaces 96 MiB,
  sink inputs 32 MiB, text layers 32 MiB, glyph atlas 32 MiB, idle textures 8 MiB (the texture store line, 64 MiB,
  documents the Switch engine's setting). Each line is 1.4–3.5× the peak the real game reaches through the
  Switch mock on the host — settings page: sink 68.5 MiB, renderer surfaces 21.1, targets 18.1, text 5 MiB — and
  `title_settings_through_switch_hal` runs the whole title → settings → 1500-dialogue → choice flow under
  this table on the mock with no `gpu.surface.budget` refusal. The numbers are provisional until the console's
  `memblock probe` curve confirms them. The Switch self-check prints the table
  (see [BUILD.md](BUILD.md#gpu-rendering-and-presentation)). `WgpuRenderer::cpu_memory()` sums the renderer's
  CPU holders (decoded texture cache, prefetch queue, composed text, text bases, glyph sheet blocks, host font
  bytes); the prefetch queue charges every decode still running on a worker a reservation (a running average of
  finished decode sizes, 1 MiB at first) against `prefetch_mb`, so dispatch, insert and eviction all compare
  pooled plus reserved against the budget and a budget that cannot hold one reservation dispatches nothing.
  Decoded pixels are held through `yu_gfx::Pixels` everywhere: the struct is the only place that may name
  `Rc<Texture>`/`Weak<Texture>` (the style checker enforces it), it has no `Clone`, `share()` is the only
  copy and records the caller's `Location` in a thread-local registry, `get()` reads, `make_mut()` copies on
  write, `take_exclusive()` reclaims a sole owner's `Texture`, and `weak()`/`WeakPixels::upgrade()` keep
  weak handles from counting as holders. Every helper that shares on a caller's behalf is `#[track_caller]`
  (`read_pixels`, `resolve_shared`, the `Clone` impls of `FrozenSurface`, `FrozenAsset` and
  `ComposedLayer`), so `pixel_registry()` names the real holding line. `#[track_caller]` does not cross
  closures: a share taken inside a `map`/`filter` closure is attributed to that closure's line.
  `cache_counts()` also reports the live HAL counts from the device's internal counters (`hal_textures`,
  `hal_views`, `hal_buffers`, `hal_bind_groups`, `hal_encoders`; real because the workspace enables wgpu's
  `counters` feature, and on the Switch HAL counted in deko3d's own allocator). `texture_census()` reads the
  `GpuPixels` registry into `registry`/`registry_bytes` (one entry per texture id), the bare owners (screen
  and offscreen targets, glyph atlas pages, exact composer scratch) into `parked`/`parked_bytes` and the idle
  pools plus the surface pool and its retirement queue into `idle_pool`/`idle_pool_bytes`, so
  `hal_textures − registry − parked − idle_pool` is the number of live textures no ledger explains;
  `SurfaceSinkStats::held_textures`/`held_bytes` are the shares the sink's readback closures still own,
  `checked_out`/`checked_out_held` the pool's outstanding textures and `pooled_bytes` the idle surface pool,
  which the macOS soak subtracts, together with every other budgeted GPU cache, from the Metal and renderer
  totals before judging growth, since those caches are bounded by their own budget verdicts. `GpuMemory` breaks the
  sink total into
  `sink_textures`, `sink_targets`, `sink_exact`, `sink_inputs` and `sink_produced`. `texture_holders(id)` and
  `texture_registry()` read the `GpuPixels` registry and name the call sites (`file`, `line`, handles,
  bytes) holding each live texture, which is the "why is this still alive" diagnostic behind the audit.
  GPU textures follow the same rule as decoded pixels: `Rc<TexRef>`/`Weak<TexRef>` are named only in
  `crates/yu-render/src/wgpu/surfaces/pixels.rs`; `GpuPixels` has no `Clone`, `share()` is the only copy,
  `take_exclusive()` reclaims a sole owner's `TexRef`, `weak()`/`WeakGpuPixels::upgrade()` keep weak handles
  from counting, and `Deref` exposes the `TexRef` fields. `share_as(kind)`/`new_as(kind)`/
  `upgrade_as(kind)` take a `HoldKind` (`Cache`, `Snapshot`, `LiveSurface`, `Transient`, `Readback`);
  `PixelRegistry::by_kind`/`kind_bytes()` summarize per kind, `Pixels::is_evictable()` is true
  without a `LiveSurface` holder, and in debug builds `pixel_registry()`/`gpu_pixel_registry()`
  verify every strong handle against its registered holders. `queue_flights()` reports the
  which is the "why is this still alive" diagnostic behind the audit. `queue_flights()` reports the
  submissions still in flight, the peak, the longest completion lag and the throttling waits:
  every queue submission goes through `GpuContext::submit`, which waits for the oldest flight once six are
  pending.
  The sink vertex buffer shrinks back to 64 KiB after 16 submits without a write.
  `ReadbackCache` buffers only grow (256 KiB granularity) so alternating read sizes do not rebuild them, and
  the sink keeps `produced` textures only for the tick that made them. Every blocking read (`read_now`, the
  CGINFO block read, the public `ReadbackCache::read_blocking`) records the `SubmissionIndex` its copy was
  submitted under and waits for that submission with `PollType::Wait { submission_index, timeout }`
  (`set_wait_timeout`, 5 s by default) instead of `wait_indefinitely()`: a GPU that has not completed the copy
  in time answers a recoverable `platform.gpu.readback` diag, which flows through the failed-readback path
  above, and a device that rejects the submission answers a fatal one. wgpu 31 reports only
  `PollError::Timeout` and `WrongSubmissionIndex` from `Device::poll`; a HAL-level device error panics inside
  wgpu, so device-loss recovery is host-level — the renderer is dropped (its pending pool entries are released
  with it) and rebuilt on a new device, which
  `a_destroyed_device_turns_the_next_frame_into_a_diag_and_a_new_device_recovers` exercises.
  `yu-render/tests/wgpu/surface_sink.rs` pins GPU/CPU pixel and `alpha_aware`
  parity for every executed op, zero-upload adoption, the phase accounting, the budget watermark and the
  input upload budget.
  `RenderPhases.surface` (`SurfacePhases`) carries the per-frame deltas `command_apply_us`,
  `versions_created`, `cow_bytes`, `flush_count`, `encoder_submits`, `readpoint_submits`, `executed`,
  `readback_bytes`, `readback_us`, the readback percentiles, `retired_after_fence` and the `resident_bytes`
  gauge; the renderer reads them from the store and sink it was installed with. The sink's command-time
  textures count against the `LayerSurfaces` budget (`live + checked-out + pending`, de-duplicated): an
  `acquire` over the budget first drops the pool and recycles fence-complete textures, then refuses and the
  op falls back to the CPU kernel; `WgpuRenderer::set_surface_budget` pins that budget per renderer without
  touching the global `set_gpu_budget` override. `WgpuRenderer::reset` resets the sink with the renderer
  (submits the pending encoder, releases its pools, uploads and readback caches); `Engine::restart` resets
  before it reinstalls a fresh sink. `GfxState::surface_table()` lists every slot (layer, epoch, authority,
  current version) for probes;
  `yu-devtools`' `wgpu_probe` prints the surface phases and the version table beside the pass counts.
- `yu_host::create_engine(data_root, save_root)` and
  `yu_host::create_engine_configured(data_root, save_root, local_time, &EngineFactoryConfig)` build a
  `Project` engine backed by `WgpuRenderer` (`EngineFactoryConfig::gpu_context` required when `wgpu-backend`
  is enabled; `prefer_cpu`, `Backend`, `EngineOptions.backend`, `EngineFactoryConfig::host_fonts_only`,
  `EmbeddedEngineSpec::prefer_font_family` have been removed; `subtitles` supplies `(name, bytes)` `.ass` files
  parsed into `SubtitleStore` when non-empty). `EngineFactoryConfig::glyph_sheet: Option<yu_font::SheetBytes>`
  (or `YU_GLYPH_SHEET=<path>` when unset) goes through `EngineOptions::glyph_sheet` so the sheet is attached
  during engine init, before `FONTINFO` is populated; `load_glyph_sheet_env`/`log_sheet` load and summarize it.
- Fonts are embedded only: `yu_font::FaceOrigin`, `FontSource::load_system_fonts`,
  `FontSource::load_with_extra_bytes`, `find_family_prefer`, `FrameRenderer::set_host_fonts_only` and
  `TextComposer::load_ms`/`font_init` notes are gone (`from_bytes(bytes)` takes no origin,
  `embedded_families()` lists every catalog family). `FontSource::face_metrics(face)` returns
  `(units_per_em, ascender)`, and `FontRenderer::set_sheet` registers the sheet's families as catalog faces
  (`GlyphSheet::families() -> &[SheetFamily { name, units_per_em, ascender }]`, magic `YUGS`) that read glyph
  data through the default TTF face, so a glyph the sheet did not bake rasterizes from MiSans.
  `YUGS` stores coverage as independently zlib-compressed blocks: `GlyphSheet::parse`/`with_block_budget` index
  without copying, `lookup`/`lookup_any_family` inflate a block on first touch into an LRU cache
  (`set_block_budget`, `block_cache_bytes`, `block_decompressions`), `contains` answers presence without
  decompressing, and `peek` returns a `SheetSummary { families, groups, glyphs, byte_len, index_bytes, blocks,
  styles }`. With a sheet attached `TextComposer` spawns no glyph prefetch workers and uses no `GlyphStore`,
  `FontRenderer` skips its per-shape cache, and `RenderTuning::glyph_cache_mp` (8 on every host) caps
  the composed-image cache. `FontRenderer::render_glyph_mask(ch, style)` returns `(coverage, color)` when a
  style is a plain tint (equal `color`/`color2`, no outline/shadow/rotation, not `WholeRun` gradation), which
  `GlyphPlacement::mask` carries for the GPU text pass.
  `preferred_host_font_choice` falls back to `FontChoice::Family(DEFAULT_HOST_FONT_FAMILY)` when no font bytes
  carry that family. Switch keeps exact
  composition enabled with CPU-rasterized text; Switch `install_host_assets` inserts `HOST_ASSETS` (the three
  raw emergency PNGs) plus compressed non-pointer `localization/assets` PNGs from generated
  `localization_pack.rs` into `project.overlay()`; `host_subtitles()` decompresses embedded
  `localization/subtitles/*.ASS` into `EngineFactoryConfig::subtitles`. Desktop hosts share
  `EmbeddedEngineSpec` (overlay `assets`, decoded
  `fonts`, `subtitles`, `yusub`, `RenderTuning` knobs) and `yu_host::create::decompress_z`; startup mounts
  are shared via `Project::shared_mount()` (`Arc<Mount>`), and auxiliary `TextureStore`s disable prefetch
  threads. Engines run through the `yu_render::driver::FrameRenderer` trait (implemented by `WgpuRenderer`);
  `Engine::with_renderer(project, opts, make)` injects a renderer from a `TextureStore` factory. The CPU
  `SoftRenderer` implementation and its `imageop`/`imagefilters` helpers live only in the test-only crate
  `yu-test-support` (`yu_test_support::soft`, used via `dev-dependencies`) as the reverse-reference compositor
  oracle and implement `FrameRenderer` for `Engine::with_renderer`; `yu-render` has no `backend-soft` feature or
  `soft` module. `yu-render`'s `test-support` feature (`test_support` wrappers) exposes only the internal helpers
  needed by that reference oracle and implies `backend-wgpu`.
- `pointer_hand`/`pointer_hand_for` (`yu_host::cursor`): hand if `input_settings().cursor == 11`, or `== 0`
  and `pointer_is_hand` finds a visible `.BTN.` layer containing the cursor (`rect_contains`); else arrow.
  Hit testing uses `engine.cursor()`.
- `PointerVisibility::visible`/`cursor_frame` (`yu_host::{cursor,pointer}`): in `mouse_mode` `1` (default
  `mouse_time_ms = 2500`), wakes on keyboard (`counter(0) > 0`) and hides when `wake_ms.saturating_add(time_ms)
  < now_ms` while awake; mouse movement, move counter `7`, click counters `1`/`2`/`4`, or wheel counters
  `5`/`6` (gated by `*_reactive`; `key_flag` false on Switch) show it.
- `EmergencyEscape` (`yu_host::EmergencyEscape`, also `pub use` on `yu_host`): `new()`/`default()`,
  `sync(&mut Engine)` around `tick_realtime`, and `finish(&mut Engine)` on exit. Maps `(1140, [115, 17])` `0` → `1`
  only on a `KEY_ESC` press edge and restores saved `0` once `:/W0/CAMOUFLAGE` disappears or after `30` trigger ticks
  without camouflage starting (then 2-tick cooldown); modes `1`–`3` pass through unchanged. `tray_mode_replacement`
  returns `Some(1)` only for `Some(0)`.

### `euphoria-switch` (`switch/`)

- `HOST_ASSETS`, `install_host_assets(project) -> Result<(), String>`, and
  `host_subtitles() -> Vec<(Vec<u8>, Vec<u8>)>`:
  `HOST_ASSETS` is the three raw `emergency/dummy{1,2,3}.png` images (`localization/assets/emergency/`);
  `install_host_assets` inserts them plus all other non-pointer `localization/assets/**/*.png` (zlib-compressed
  in generated `localization_pack.rs`, decompressed on install) into `project.overlay()`, and
  `host_subtitles()` decompresses embedded `localization/subtitles/*.ASS`; both are called from
  `create_switch_engine` in `switch/src/app.rs`.

- `dk_present::geometry`: `QuadRect { x, y, w, h }` (`is_degenerate()` iff `w <= 0 || h <= 0`);
  `letterbox_rect(out_w, out_h, game_w, game_h)` → `yu_host::viewport::fit_viewport` (zero rect if any dim
  zero); `premultiply_rgba(rgba, width, height, src_row_bytes) -> Vec<u8>` converts straight-alpha rows
  (`src_row_bytes >= width * 4`) to packed premultiplied RGBA (stops if `rgba` shorter than
  `src_row_bytes * height`).
- `dk_present::dksh::parse_dksh_header(bytes) -> Result<DkshHeader, DkshError>` checks 24-byte header
  (`magic = 0x48534b44`, `control_sz`/`code_sz` multiples of 256, `num_programs >= 1`), program header table
  fitting inside `control_sz`, and `control_sz + code_sz <= bytes.len()`. `DkshError: Display + Error`.
- `deko3d::Instance::into_wgpu()` registers the deko3d HAL in a dedicated instance using the GL backend slot.
  Horizon embeds trusted DKSH from `YU_DKSH_DIR` (compiled and budget-checked by `shader-pack dksh` with devkitPro `uam`);
  runtime stages match generated GLSL keys. The deko3d adapter supports the project's WGSL pipelines and rejects
  missing or over-budget binaries. Buffer copy offset/pitch alignment is 256 bytes and `DkCopyBuf` strides are bytes.
  Command recording contract: every `end_encoding` returns a `CommandBuffer` owning an independent `Recording`
  (`DkCmdBuf` plus its command memblocks, never rewound or reused by the encoder). The queue retains `Arc<Recording>`
  under its submission fence until `dkFenceWait` completes or after `dkQueueWaitIdle`; discarded encodings and encoders
  dropped without submission release their unsubmitted recording directly. `Recording` holds `Weak<Shared>` and
  `Shared::drop` waits for queue idle and drops retained recordings before destroying device blocks.
  `euphoria_switch::deko3d::memory_stats()` returns the live deko3d MemBlocks by kind (image, buffer, code,
  command memory) with byte totals, the image and sampler descriptor slots in use, and the block and byte
  peaks; every block the HAL creates or destroys passes through this
  accounting and the `deko3d_flow::memory` test reconciles it with the mock's own `live_blocks`.
  `gpu_mappings` / `peak_gpu_mappings` count the live blocks that requested GPU access (one GPU address-space
  mapping per MemBlock; every block the HAL creates is GPU-mapped), and `block_histogram()` returns the live
  blocks per (kind, size) — buffers carry their use (`buffer.pool`, `readback`, `staging`, `vertex`,
  `uniform`, `storage`, `other`) — which is how the mock attributes the HAL total: at the settings-page peak the
  158 MiB of blocks are 127 MiB of images (18 full-screen layers, ten 2 MiB dialogue slabs, ninety 256 KiB
  slabs for the ~1100 small settings textures), 20 MiB of buffers, 0.5 MiB of code and 4.75 MiB of command
  memory, against 124.5 MiB the renderer accounts for itself; the difference is slab rounding, the swapchain
  block, descriptor and open-plan blocks and the wgpu staging buffers of `write_texture`. The buffer pool keeps
  idle slabs up to 32 MiB for reuse (eight 4 MiB readback slabs), but a dedicated slab — one chunk, and at
  least half the idle budget — is destroyed as soon as its chunk returns, because keeping it idle would crowd
  out the small-slab reuse the budget exists for.
  `scene::memblock_probe` (the `memblock probe` self-check step, deko3d contexts only) creates 456×256
  textures in batches of 32 up to 256 (or the count in `sdmc:/switch/euphoria/gpu-probe`), reports how
  many image blocks each batch needed (the sharing ratio on the console), and requires every block back after
  the drop. The HAL shares images up to 128 KiB (alignment at most 4 KiB) in 256 KiB blocks and images up to
  1 MiB (the dialogue text layers) in 2 MiB blocks — four 456 KiB layers per block on the mock — while larger
  images or coarser alignment get a dedicated block, so the text layer block count no longer scales with the
  number of live text versions. `scene::ScenePresenter`
  presents `WgpuRenderer::screen_target()` through `WindowPresenter::present_with_overlay` (premultiplied RGBA overlay)
  or, from the main loop, `present_in(.., viewport, ..)` → `WindowPresenter::present_with_overlay_in(ctx, screen,
  true, overlay, ViewportRect)`, which draws the screen quad into the pinch-zoomed rect instead of
  `fit_viewport_rect` on every call. `present` returns `false` on acquire timeout/occlusion, and the next tick
  presents again. `scene::verify_compositor` compares six pre-presentation readbacks with CPU row streams. The integrated
  Switch `WgpuRenderer` + deko3d HAL build has run on Switch hardware (verified via `gpu-scene.log` self-check and
  gameplay); the earlier standalone `DkPresenter`/`gpu-probe`/software build paths have been removed.
- Cursor (`cursor_baked` re-exports `OUT_DIR/pointer_meta.rs` `ARROW_SRC_W`/`ARROW_SRC_H`/`ARROW_ROW_BYTES`/
  `ARROW_HOTSPOT_X`/`ARROW_HOTSPOT_Y` and `HAND_*`; `dk_present::CursorArgs { kind, x: f32, y: f32 }` carries
  logical coordinates):
  - `SWITCH_ARROW_BASE_HEIGHT = 44.0`, `SWITCH_HAND_BASE_HEIGHT = 48.0`; `pointer_height(output_height,
    base_height)` scales by `output_height / 720` clamped to `[20.0, 56.0]`. `overlay_viewport` and
    `overlay_viewport_subpixel` use the `fit_viewport` letterbox origin (`origin - hotspot * scale`, origin
    clamped to `0..=output-1`, sprite rect unclamped) and agree for integer cursor positions.
- `display_flow::DisplayFlow` (`new(width, height)` centers pointer):
  - `apply_snapshot(snapshot, screen, engine)` applies `InputSnapshot` (`touch` = first finger, `touch2` =
    second finger, from `TouchScreen::poll_sample`/`extract_touch_sample`) against `engine.viewport()` and the
    `(width, height)` letterbox or its pinch zoom; `snapshot.quit` sets `quit_requested()`. On `suspended`: sets
    `suspended`, releases pointer/button controls, resets the pinch tracker, dispatches nothing.
  - `zoom() -> PinchZoom { scale, pan_x, pan_y }` and `scene_viewport(screen) -> Viewport` expose the pinch
    state and the rect the presenter draws. `viewport::zoomed_viewport(output, game, &mut zoom)` is the single
    source of the rect: fit rect × `scale` (clamped to `1.0..=MAX_SCENE_ZOOM = 4.0`), pan allowed only on axes
    where the rect overflows `output` (clamped in place, otherwise centered). `PinchTracker::update(zoom,
    output, game, a, b) -> bool` applies one two-finger frame (span ratio about the centroid-anchored game
    point; the same formula handles two-finger drags), `is_active()` stays true after one finger lifts until
    `reset()`. `TouchSession::step(touch, gesture, game, viewport)` takes the rect instead of rebuilding it and
    turns a gesture frame into a release with no cursor/click while latching `blocked` until all fingers lift.
    `cursor_overlay::overlay_viewport_in(geometry, output, viewport, game, cursor)` places the pointer through
    the same rect.
  - `gamepad::axis_events`: per-axis noise floor `|raw| < 900` → `0.0` else `raw/32768.0` (neg) or
    `raw/32767.0` (non-neg); kind `5` = left `x`, kind `6` = left `-y`, kind `7` = right `-y` (scroll), kind
    `8` = right `x` (`dispatch` handles `5..=7` via `apply_axis_event` into `pointer_stick`/`scroll_y`, and
    stores kind `8` directly in `stick_x`).
  - Pointer motion (`pointer::StickPointer` stepped with measured `dt` capped to `0..=0.05` s): 2D radial
    hysteresis (`ENTER_DEADZONE = 0.14`, `RELEASE_DEADZONE = 0.09`), non-finite stick resets to inactive;
    `t = (|s| - 0.09)/(0.95 - 0.09)` clamped to `[0, 1]`, speed `36 + 1314*(0.25*t + 0.75*t²)` px/s
    (`MAX_SPEED = 1350`, `OUTER_SATURATION = 0.95`); no time-based ramp. `advance_pointer_axis` keeps
    subpixel remainders for the integer engine cursor; `DisplayFlow::cursor_overlay_position() -> (f32, f32)`
    returns `integer + remainder` for drawing. `app_flow::FramePacer` (`HOST_FPS = 60`) is the official
    `0x41aa70` pacer in 16.16 fixed-point ms: `frame_target(fps) = 0x3e80000 / fps`,
    `decide(fps, skip_enabled, elapsed) -> PaceStep { skip_next, sleep, reset }` (ahead → `sleep` the remainder;
    `elapsed ≥ 4 × target` and `< 250 ms` → `skip_next = skip_enabled`; `≥ 250 ms` → `reset`), and
    `FramePacer::{take_skip, pending_skip, clear_pending, finish_frame}` latch `skip_next` for exactly one tick.
- Host-testable Horizon modules: `horizon::{focus,pad,touch,swkbd,swkbd_abi}` compile on non-Horizon; libnx FFI
  (`FocusMonitor`, `LibnxPadIo`, `LibnxTouchIo`, `LibnxSwkbdApi`, `show_text_keyboard`, `InputDevices::new`,
  `horizon/*/platform.rs`) is `#[cfg(target_os = "horizon")]`.
  - `focus::FocusStateMachine` (thread-safe) `apply_hook`: `HOOK_ON_RESUME` → focused; `HOOK_ON_FOCUS_STATE`
    → `state == FOCUS_STATE_IN_FOCUS` (`1`); other hooks unchanged; returns resulting flag.
  - `pad::InputDevices::with_parts(touch, pad, initial_focused, applet_main_loop)` injects IO on any target.
    `poll_with(quit)` while unfocused returns `suspended = true`, empty `buttons`/`axes`, `None` touch and
    syncs `buttons_old = buttons_cur`. `poll()` uses focus monitor (Horizon) and `applet_main_loop()`.
  - `touch::extract_first_touch(&HidTouchScreenState)` → `Some((x, y))` iff `count >= 1`; `TouchScreen::with_io`
    works on any target (`TouchScreen::default()` returns `None`).
  - `swkbd::run_keyboard(api, header, guide, initial, max_chars) -> Result<Option<String>, String>`: `create`
    error → `Err` without `close`/`show`; after `create` `close` runs exactly once. Calls `preset_default`,
    `set_header`, `set_guide`, `set_initial`, sets `stringLenMax` (`0 -> 64`, else `max_chars`) and
    `returnButtonFlag = 0` (`config.arg.arg.arg.*` fields), then `show`. `show == 0` → `Ok(Some(text))` up to
    first NUL in `out` (or full slice), else `Ok(None)`. NULs in `header`/`guide`/`initial` become spaces.
  - `swkbd_abi` re-exports the bindgen-generated `SwkbdConfig` and nested libnx types from `yu-nx` (see
    [FFI bindings](DEVELOPMENT.md#ffi-bindings)); the libnx calls (`swkbdCreate`,
    `swkbdConfigMakePresetDefault`, `swkbdConfigSetHeaderText`, `swkbdConfigSetGuideText`,
    `swkbdConfigSetInitialText`, `swkbdShow`, `swkbdClose`) are the generated `yu-nx` declarations; no C sources.
- `dialogs` (`src/dialogs.rs`):
  - Helpers: `non_input_answer(bc, db) = db.clamp(1, bc.max(1))`; `cancel_button(db, bc)` = `count` when
    `count = bc.max(1)` >= 2 else `db.clamp(1, count)`; `truncate_to_char_limit(s, n)` keeps first `n` chars
    (`0` = unlimited); `swkbd_max_chars(limit)` = `64` if `0` else `min(limit, 500)`; `build_answer(input,
    bc, db, text)` → `DialogPlan { button, text }` (`button = non_input_answer`, `text = None` when
    `!input`; otherwise `button = 1` and `text` encoded via `yu_format::codec::encode(value, b"dialog-answer")`
    with `encode_lossy` fallback on `Some`, or `button = cancel_button` with `text = Some(vec![])` on `None`).
  - `decide_dialog_answer(req: PendingDialogView, tunnel: Option<&TunnelTable>, keyboard: &mut dyn
    KeyboardProvider) -> (u8, Option<Vec<u8>>)`: `!req.input` → `(non_input_answer(req.buttons_count,
    req.default_button), None)` without `prompt_text`. Else decodes `default_input`/`caption`/`text` via
    `yu_host::dialog::decode_dialog_text(tunnel, ..., tag)` with tags `b"dialog-input"`/`b"dialog-caption"`/
    `b"dialog-text"`; `guide` = `header\nbody` (`body` if `header` empty, `header` if `body` empty or equal).
    `Some(v)` from `prompt_text` → `(1, encode(truncate_to_char_limit(v, input_limit)))`; `None` →
    `(cancel_button(...), Some(req.default_input.to_vec()))` (satisfies `DialogRequest::requires_text()`).
    `SwitchKeyboard` calls Horizon `show_text_keyboard` on Horizon, returns `None` elsewhere.
    `handle_engine_dialogs_with(engine, keyboard)` answers `engine.pending_dialogs()` via
    `engine.answer_dialog(id, button, text.as_deref())` (warn + break on `Err`) using `engine.text_tunnel()`,
    up to 16 non-input dialogs and stopping after the first input dialog.
- `app_flow::pre_tick(engine, display_suspended, quit_requested) -> LoopAction` (`Tick`, `Sleep(Duration)`,
  `Break`): breaks on quit/terminal lifecycle, sleeps `SUSPENDED_POLL_INTERVAL` while suspended (entering
  host suspend once), resumes host suspension on wake. `Engine::set_host_suspended` releases inputs,
  clears pulses, and calls `audio.set_suspended`.
- `logger`: `debug_logging_enabled() = cfg!(debug_assertions)`. `FileLogger` (`log::Log`, `Mutex<File>`)
  appends flushed `[LEVEL][target] message` lines and creates parent dirs on `create`. Release builds create
  no file, leave `log` at `LevelFilter::Off` (also `release_max_level_off`). Debug `init_default()` registers
  once (`sdmc:/switch/euphoria/switch.log` or `EUPHORIA_SWITCH_LOG`), setting `Off` on failure.
- `exception_kind_label(u32) -> &'static str`: `0x100` `"instruction_abort"`, `0x101` `"other"`, `0x102`
  `"misaligned_pc"`, `0x103` `"misaligned_sp"`, `0x104` `"trap"`, `0x106` `"serror"`, `0x301` `"bad_svc"`,
  else `"unknown"`.
