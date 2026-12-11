# DEKO3D port notes — wgpu fork reconstruction and migration plan

Reconstructed on 2026-12-11 by diffing the vendored trees in `third_party/wgpu-nx/` against the
crates.io release tarballs (`/tmp/wgpu-up-27`, wgpu 27.0.1, wgpu-core 27.0.3, wgpu-hal 27.0.4).
Origin: nx-mod/wotlk-nx, vendored from their tree at commit `d26e8a59d121cc1c065c043ee409fef94ee627ae`.

## Exact fork delta vs upstream

The vendored copies are registry extracts at **wgpu 27.0.1, wgpu-core 27.0.3, wgpu-hal 27.0.4**
(see the per-crate `WOTLK-NX.md` / `BENILLA.md`). Against those exact baselines the deliberate
changes are:

1. **deko3d backend** (`wgpu-hal/src/deko3d/`, ~7.5k lines: `mod.rs`, `buffer.rs`, `command.rs`,
   `conv.rs`, `pipeline.rs`, `ffi.rs`, `ffi_inline.c`) — a `hal::Api` implementation for the
   Switch's deko3d API. Shaders: naga IR → GLSL (`naga/back/glsl`) → uam (deko3d's GLSL→DKSH
   compiler, linked via `benilla-uam`) → DKSH loaded into deko3d. Compiled DKSH is cached on the
   SD card (`compile_cached`).
2. **GL-slot remap** (`wgpu-hal/src/lib.rs:254-260`): on `target_os = "horizon"` the `gles` module
   path is redirected to `deko3d/mod.rs`, so wgpu-core/wgpu see it as `Backend::Gl` and need no
   changes. Plus `From<wgt::Extent3d> for CopyExtent` conversions in `lib.rs` used by deko3d.
3. **Horizon `gles` alias enablement** (wgpu 27.0.1 `build.rs` +28 lines; wgpu-core 27.0.3
   `build.rs` + `Cargo.toml` gles feature wiring): the GL backend cfg-alias is made true on
   `target_os = "horizon"` so the remapped module compiles.
4. **Metal staging pool** (`wgpu-hal/src/metal/staging_pool.rs` + `device.rs`/`mod.rs`/`adapter.rs`,
   documented in `BENILLA.md`): recycled staging buffers in power-of-two size classes (4 KiB–16 MiB,
   ≤64 MiB) to avoid per-write `MTLBuffer` churn. This is an nx-mod (benilla) perf patch inherited
   with the vendored tree; it affects macOS host development builds.
5. **build.rs warning fix** (wgpu-hal): allow `semicolon_in_expressions_from_macros` raised by
   `cfg_aliases!` under path deps.

`dx12` and `vulkan` are stock upstream (the 27.0.1→27.0.4 diffs seen against 27.0.1 are upstream
evolution, including the Vulkan acquire-fence wait that upstream merged for #8310/#8354).

## Migration plan (implemented in Phase 5)

Status 2026-12-12: **done for the custom-backend path.** The vendored wgpu tree is deleted; the
workspace depends on crates.io wgpu 31. The deko3d backend lives in `engine/crates/yu-backend-deko3d`
(ported to the wgpu-hal 31 trait surface) and registers through the public
`wgpu::Instance::from_hal::<A: hal::Api>(hal_instance)` interop (see `yu-render/src/wgpu/device.rs`,
horizon branch), wrapped safely in `yu_backend_deko3d::into_wgpu_instance`. `yu-host-switch` was
ported to the wgpu 31 surface API (SurfaceColorSpace, CurrentSurfaceTexture, Queue::present,
multiview_mask, MipmapFilterMode, Option-wrapped layouts). `benilla-uam` is a workspace crate at
`engine/crates/benilla-uam` (naga 31); the uam C/C++ sources are not stored in the repo:
`engine/tools/uam-bootstrap.sh` fetches devkitPro/uam at the pinned commit, applies a 32KB patch,
and restores the nine generated parser sources from `engine/third_party/uam-generated/`.

Phase 5.4b (build-time DKSH) is implemented: `switch/tools/dksh` parses the static WGSL set with
naga, applies the finite override matrix (only `quad.wgsl` declares overrides), generates GLSL via
the same `benilla_uam::write_glsl` path the runtime uses, and compiles it to DKSH with uam's `host`
feature. `switch/build.sh` runs the tool before compiling the game and packs the output into
`romfs:/shaders/` (manifest + `.dksh`). The deko3d backend loads DKSH by SHA-256 of the GLSL and
fails loudly on a manifest miss; there is no silent runtime fallback. See `docs/SHADER-SMOKE.md`
for the hardware coverage checklist. Runtime coverage parity depends on the tool's reflection-
derived binding maps matching the runtime's layout-derived maps; a mismatch shows up as a loud
manifest miss in the smoke run, not as a silent wrong shader.

`benilla-uam` (and uam itself) is now a **build-time-only** dependency of `switch/tools/dksh`.
The pure-Rust `write_glsl` helpers live in `engine/crates/yu-uam-glsl`, which both the tool and the
deko3d backend use; no uam C++ is linked into the NRO.

Mechanism verified in the vendored 27.0.x sources (same mechanism maintained on trunk):

- `wgpu::Instance::from_custom<T: dispatch::InstanceInterface>(instance)` (`wgpu/src/api/instance.rs:421`)
- `ContextWgpuCore::from_hal_instance` / `wgpu_core::Global::from_hal_instance::<A: hal::Api>`
  (`wgpu/src/backend/wgpu_core.rs:58`, `wgpu-core/src/global.rs:46`)
- Blanket dyn wiring: `impl<I: Instance + DynResource> DynInstance for I`
  (`wgpu-hal/src/dynamic/instance.rs:45`), `From<ExposedAdapter<A>> for DynExposedAdapter` for any
  `A: Api`.

So the deko3d module moves into a first-party crate implementing `wgpu_hal::Api`, ported to the
wgpu 31 trait surface, and registers through the custom-backend path. The GL-slot remap and the
horizon gles-alias changes become unnecessary. uam leaves the runtime entirely: the shader set is
13 static WGSL files (only `quad.wgsl` has overrides), so DKSH is precompiled at build time by
`switch/tools/dksh/` (upstream devkitPro/uam fetched at pinned commit `5a5afc2` + the
SwitchWakerHD patch series kept in-repo) and loaded from `romfs:/shaders/`.

### Known losses / trade-offs

- The **Metal staging pool** patch is lost with the vendored tree. macOS host development runs the
  stock upstream Metal backend; `euphoria-perf` host numbers may shift. Upstream continues to work
  on staging-buffer behavior; re-adding an equivalent without vendoring would require an
  `as_hal`-level workaround in our renderer (not planned).
- wgpu 31 hal-trait churn the deko3d port must absorb: `SurfaceConfiguration::color_space`,
  `SurfaceCapabilities::formats` → `Vec<SurfaceFormatCapabilities>`, `Queue::submit` →
  `Option<SubmissionIndex>`, `TextureInterface::texture_binding_view_dimension`, `WriteOnly` mapped
  views, `parking_lot` removal (wgpu-sync), plus the wgpu-API level changes in `yu-render`
  (`DeviceDescriptor::default_queue`, `VertexState` buffers `Option` wrapping,
  `CurrentSurfaceTexture` enum, optional `DepthStencilState` fields).

### Fallbacks

- If the custom-backend path fails on hardware (surface/presentation gaps): restore the GL-slot
  vendored approach at wgpu 27.0.4 with the diff above as the re-apply checklist.
- If the precompiled-shader variant matrix proves incomplete on hardware: restore runtime uam
  compilation (current behavior) — uam then ships as a build artifact only, not in-repo.
