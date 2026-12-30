# Switch GPU rendering with the desktop compositor

**Two independent requirements blocked the Switch GPU port: successful startup and correct scene pixels.**
The maintainer reported these outcomes from physical Switch testing on the earlier builds:

- `df20a2ee`: with the patched libuam and `exact_compute` enabled, the renderer could not load and render on Switch.
  The exact failing call is still unknown. The binary passed the project's host scratch check.
- `e5b93cda`: the fragment path rendered, but produced many visible errors. The loss of rendering fidelity forced
  the return to software composition.

At `3d0ec2c6`, keep the shipping path as the reference. Treat both earlier builds as regression cases.
The target is shared `yu_render::wgpu::WgpuRenderer` scene planning, exact composition, snapshots and streaming
output. Require a working on-device exact draw and pixel comparison before integrating the full backend.

## Implementation checkpoint

The historical measurements and design notes below refer to `3d0ec2c6`. The new compositor uses six entry
points and an additional storage buffer for tile prefixes. The shared [dispatch](../crates/yu-render/src/core/exact.rs)
selects an independent-pixel pass or a sequence of stateful passes. The integrated Switch build now runs
`WgpuRenderer` for gameplay (confirmed working on hardware); the standalone `gpu-probe` and `soft` build
variants were removed once the unified renderer was verified on console. Historical [scene validation](BUILD.md#gpu-rendering-and-presentation)
and probe notes below describe pre-integration baselines.
The historical observations in the remaining sections describe the pre-integration baseline.

| Entry | devkitPro uam code bytes | GPRs | Scratch bytes/warp |
| --- | ---: | ---: | ---: |
| `exact_compose_main` | 21,760 | 32 | 2,048 |
| `exact_mask_main` | 18,944 | 31 | 2,048 |
| `exact_tiles` | 19,968 | 47 | 2,048 |
| `exact_rows` | 1,536 | 36 | 2,048 |
| `exact_seeds` | 768 | 18 | 2,048 |
| `exact_resolve` | 28,416 | 52 | 2,048 |

In the `t=128`, `ta=2` masked example, a channel with source and destination 85 and mask 2 maps incoming
carry `c` to `85 + [c >= 86]`. Raising only the first destination byte to 87 makes the output state 86.
It persists for an arbitrary number of pairs. The old eight-pixel replay returned 85 at pixel index 16.
For any weight in 1–256, `floor((256 * source + c) * weight / 65536)` can rise by at most one as `c` varies
from 0 to 255. Store a base and a threshold per channel. Composing two such functions either keeps the first
threshold or becomes constant. An empty tile acts as the identity. This also covers the B-channel recurrence
in pixel-alpha and Screen draws; the G term supplies the next R input. Screen keeps separate even and odd
states and resets at each row. See [the implementation](../crates/yu-shader/shaders/exact_compose_tail.wgsl).

## Rollback evidence and open questions

| Revision | What the source establishes | What to test separately |
| --- | --- | --- |
| `7e16e46d^` | Adapter initialization allocated a GPU-only placeholder and wrote through its CPU pointer. The original compute stage also needed 326 KiB/warp. | Device initialization runs before any scene shader can dispatch. |
| `7e16e46d` | Added CPU access and null checks, bounded scratch and disabled Horizon exact compute. | The original binary remained in the pack. Presence in the pack differs from execution. |
| `df20a2ee` → `42307e5f` | Switched libuam, restored exact, documented a passing queue budget. | Locate the last successful startup step and first failed operation on hardware. |
| `e5b93cda` | Removed the exact DKSH, disabled GPU text, expanded fragment blending and added a mode audit. | Isolate loss of mask semantics and CPU materialization of deferred composites. |
| `deba458c` → tag `2.0.0` (`abf41408`) | Removed the HAL, used `SoftRenderer` and `FbPresenter`, added a software screen prefix cache and changed idle presentation. | Compare scene composition, transfer and fence costs independently. |
| `ef3d7e7a` → tag `2.1.0` | Restored deko3d scaling and pointer overlay with CPU scene composition. | Use this as the performance and image baseline. |

The placeholder defect is directly visible in `7e16e46d^:switch/src/deko3d/adapter.rs:184-188,309-310` and
`switch/src/deko3d.rs:120-124`. deko3d [preserves the image access flags][image-access] and
[returns null for CPU-inaccessible memory][cpu-address]. `7e16e46d` fixed that hazard before the later rollbacks.
The [compute descriptor][qmd] encodes the patched register count; actual occupancy needs measurement.

The [2.1.0 release notes][release] describe performance improvements after the rollback. The maintainer's
hardware report above identifies the reason for it. `e5b93cda:crates/yu-engine/tests/mode_audit.rs` contains a
host comparison protocol for real layers. [Issue 3][issue3] covers an earlier 1.1.0 partial sprite report.

### First gate: locate the startup failure on Switch

Use `df20a2ee` and its original pack for reproduction. Match `sdmc:/switch/euphoria/{error.txt,switch.log}` to
that build. Record a flushed before/after marker at each step and stop at the first failure:

1. Create the device and queue, finish graphics prewarming, then check text initialization. In
   `df20a2ee:crates/yu-render/src/wgpu/context.rs:61-83` these precede `ExactComposer::new`. Hold GPU text off
   for both sides of an exact on/off comparison; `e5b93cda` changed both flags and the shader set together.
2. Record the generated stage key, manifest lookup, DKSH header, scratch decision, code offset and
   `dkShaderInitialize` / `dkShaderIsValid` result (`switch/src/deko3d/pipeline/shader.rs:39-66`,
   `switch/src/deko3d/shared.rs:48-109`). Capture the wgpu validation scope result.
3. Only after pipeline creation succeeds, check the uniform ring, four LUT uploads and dummy mask
   (`crates/yu-render/src/wgpu/exact_compose.rs:98-191`). Then submit one draw, use a bounded fence wait,
   read back the target and check presentation separately. Record queue errors and the last completed step.

### Second gate: compare scene pixels before timing

Use the first differing pre-present target to separate scene errors from display scaling. Reproduce a masked
transition and a non-normal blend with identical inputs on the CPU, the desktop GPU and Switch. Compare RGBA
at each intermediate pass. Keep the fragment path as a negative control. After both gates pass, use the same
trace, clocks, output mode and cache state to measure these costs:

- **Idle display:** `e5b93cda:switch/src/presenter.rs:87` passes `true` on every tick. `deko3d/queue.rs:98-109`
  waits for the previous present fence. Compare idle, cursor-only and changed frames, logging acquire and wait
  durations. The submitted wait has no timeout; the source alone cannot tell how long it took.
- **Scene work:** replay the same passes offscreen and then with presentation. Count CPU snapshot bakes, uploads,
  readbacks and queue stalls. `e5b93cda:switch/src/deko3d/queue.rs:28-65` allows eight 2 ms fence waits and an
  idle wait under ring pressure. Record actual hits. Compare `e5b93cda` with exact disabled to isolate this path.
- **Compute:** use the same adapter and change just the shader/compute policy. First test a single dispatch,
  then chained writes and reads. The [upstream dispatch path][compute] also waits when its job slots wrap.
  Attribute time to this only if measured. Preserve the old binaries for reproduction, including the failing case.

[image-access]: https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_memblock.cpp#L17-L39
[cpu-address]: https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_memblock.h#L43
[qmd]: https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/maxwell/compute_qmd.h#L166-L175
[compute]: https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/maxwell/gpu_compute.cpp#L80-L148
[release]: https://github.com/syhily/euphoria-switch/releases/tag/2.1.0
[issue3]: https://github.com/syhily/euphoria-switch/issues/3

## What can be reused

- macOS selects [Metal](../macos/src/app.rs#L75-L80); Windows selects [DX12](../windows/src/dx12_init.rs#L108-L117).
  Both GPU paths inject a context through [EmbeddedEngineSpec](../crates/yu-host/src/create.rs#L31-L105),
  use [streaming rendering](../crates/yu-engine/src/engine/options/renderer.rs#L121-L134) and present the GPU
  screen target through [WindowPresenter](../crates/yu-render/src/wgpu/presenter.rs#L328-L367).
  [Exact compute defaults on](../crates/yu-render/src/core/tuning.rs#L16-L30). GPU text is separate:
  [macOS requests it](../macos/src/app.rs#L425-L432), [Windows disables it](../windows/src/app.rs#L77-L84).
  Start Switch with the Windows text policy.
- Switch builds [soft rendering only](../switch/Cargo.toml#L19-L23), explicitly
  [prefers CPU](../switch/src/app.rs#L34-L46) and [presents `last_surface`](../switch/src/app.rs#L125-L140).
  The build [invokes `uam` for two GLSL stages](../switch/build.rs#L19-L62). The presenter uploads the scene on
  [changes](../switch/src/dk_present/gpu.rs#L641-L668), scales it and draws the pointer. At 1024 x 768, RGBA8 is
  3 MiB per full upload, or 180 MiB/s at 60 changed frames/s before staging overhead.
- `e5b93cda:switch/src/deko3d.rs:152` uses `wgpu::Instance::from_hal` with `Backend::Gl` as its registration
  slot; `switch/src/gpu.rs` injects it into `GpuContext`. This option keeps wgpu-core and implements the HAL on
  deko3d. The old adapter and [current workspace](../Cargo.toml#L31-L37) both target wgpu 31. Audit the locked
  traits and FFI before reuse. `deba458c` removed this adapter; `ef3d7e7a` added today's presentation path.
  Inspect historical sources via `git show <revision>:<path>`.

## Replaying the shader budget failure

`uam` compiles shaders. [The four lookup textures](../crates/yu-render/src/wgpu/exact_compose.rs#L124-L174)
are uploaded separately: 4 x 256 x 256 x RGBA8Uint = 1 MiB. The
[exact layout](../crates/yu-shader/src/layouts.rs#L125-L173) needs seven sampled textures, one write-only
RGBA8Unorm storage image and one 96-byte dynamic uniform binding. The
[uniform ring](../crates/yu-render/src/wgpu/exact_compose.rs#L15-L16) uses a 256-byte stride. A 256 KiB ring
allocation and the 64 KiB limit on one bound range are compatible. Verify dynamic offsets on hardware.

The current [stage collector](../crates/yu-render/src/wgpu/shader_specs.rs#L150-L186) produced 28 unique GLSL keys.
All matched `e5b93cda:switch/shaders/manifest.tsv` (5 vertex, 22 fragment, 1 text compute).
The [program list](../crates/yu-render/src/wgpu/shader_specs.rs#L53-L146) omits exact compose. Adding the
`df20a2ee:crates/yu-render/src/wgpu/shader_specs.rs:228` entry in a temporary host probe, using the current
`exact_compose_wgsl()` and `exact_composite_entries()`, yielded 88,866 bytes of GLSL and this SHA-256 key:

```text
69c115bb51883af98f89dea3ca7a7c07507ca919edb88094c8d7398818e9a0d0
```

The same key has two different binaries. Replaying both with the historical `deko3d/{dksh,budget}.rs` functions
produced these results. The loader checks scratch separately from its 32 MiB code pool
(`df20a2ee:switch/src/deko3d/shared.rs:61-81`, `budget.rs:14-34,78` and `switch/src/deko3d.rs:113`).

| Revision | libuam pin | Code section, B | GPRs | Local bytes/thread | Scratch bytes/warp | Old queue check |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| `7e16e46d` | `fe80c4d6` | 1,185,536 | 152 | 10,368 | 333,824 | Rejected at 65,536 |
| `df20a2ee` | `4f83d77a` | 1,165,568 | 255 | 144 | 6,656 | Passed at 6,656 |

Both declare a 64 x 1 x 1 workgroup, 12,480 bytes of compiler constants and 2,048 bytes of control stack.
The difference follows `scratch = 32 * local + 2048` (section 4.2). `df20a2ee` changed the compiler pin and enabled
exact compute. `42307e5f:docs/BUILD.md` attributes the change to lowering small indirect arrays into registers.
The patched binary belongs to the failed startup configuration. `e5b93cda:crates/yu-host/src/create.rs:65-66`
then disabled both compute paths on Horizon. The 28+1 set below is a proposed probe, distinct from the original
27-stage `df20a2ee` pack.

To inspect the binaries directly, run this at the root of a clone with the history available:

```bash
python3 - <<'PY'
import struct, subprocess
key = '69c115bb51883af98f89dea3ca7a7c07507ca919edb88094c8d7398818e9a0d0'
for rev in ('7e16e46d', 'df20a2ee'):
    data = subprocess.check_output(['git', 'show', f'{rev}:switch/shaders/{key}.dksh'])
    magic, _, control, code, offset, count = struct.unpack_from('<6I', data)
    assert magic == 0x48534b44 and count == 1 and control + code == len(data)
    stage, _, gprs, _, constants, scratch, x, y, z, shared, pos, neg, crs = struct.unpack_from('<13I', data, offset)
    assert stage == 5 and scratch == (pos + neg) * 32 + crs
    print(rev, code, gprs, pos + neg, scratch, 'old budget:', scratch <= 65536)
PY
```

The 28 historical stages plus the patched exact stage total **1,224,448 bytes of code** or **1,231,872 bytes**
including controls. With embedded controls, the 1,024-byte tail and 4 KiB alignment, allocate at least 1,232,896
bytes for this set. Derive capacity from the actual pack. Today's
[64 KiB block](../switch/src/dk_present/gpu.rs#L997-L1011) and [2 KiB/warp queue](../switch/src/dk_present/gpu.rs#L409-L416)
serve just the presenter. The former 64 KiB/warp policy is a separate project limit. For the patched pack request
at least 6,656 B/warp and check effective allocation.

## Pixel comparison on Metal

```bash
cargo test --locked -p yu-render --features backend-wgpu --test shader_manifest
YU_REQUIRE_GPU=1 cargo test -p yu-render --features backend-wgpu --test wgpu --locked -- --test-threads=4
```

The manifest test and all 40 GPU suite tests passed on an AMD Radeon Pro Vega 56 (Metal). The reference `SoftRenderer`
now lives in `yu-test-support` (`yu_test_support::soft`); [the differential test](../crates/yu-render/tests/wgpu/exact_composite_test.rs#L1-L200)
uses that test oracle (`backend-wgpu` plus dev-dependencies). It compares
all RGBA bytes for 19 modes x 6 alpha levels x 2 pixel-alpha settings. A temporary replay of the same seeded
97 x 53 frames with `exact_compute`, `text_gpu` and `pipeline_prewarm` off counted each case's maximum absolute
RGB channel difference against soft rendering:

| Cases | Count | Any RGB difference | Maximum difference over 8 | Largest difference |
| --- | ---: | ---: | ---: | ---: |
| Without transition | 152 | 152 | 105 | 254 |
| With masked transition | 76 | 76 | 76 | 255 |

These counts describe synthetic coverage. The [quad path](../crates/yu-render/src/wgpu/pipelines.rs#L45-L56)
collapses 11 modes to normal. [Disabling exact](../crates/yu-render/src/wgpu/frame/passes/planner/draw.rs#L135-L141)
also drops the record that [receives the transition mask](../crates/yu-render/src/wgpu/frame/passes/planner.rs#L147-L162)
and [disables deferred GPU composites](../crates/yu-render/src/wgpu/frame/prepare_frozen.rs#L245-L259).
Use quad-only rendering to isolate graphics bring-up. Require exact output for the shared scene renderer.

## Implementation and acceptance order

1. **Test the DKSH independently.** Use the 28+1 set above as fixtures. On a debug deko3d queue run a simple
   compute copy, then `exact_compose_main` on deterministic source, mask, destination and LUT inputs. Read back
   a small target and compare against the existing CPU vectors. Exercise 1:1 normal, odd widths, cross-row carry,
   scaled and subpixel input, reversed mask, then overlapping ping-pong draws with changing uniform offsets.
   Log the first differing pixel, shader key, effective scratch and queue errors. Repeat via the old HAL to
   distinguish shader output from resource binding and synchronization issues. Compare before display scaling.
2. **Restore a reproducible offline build.** Recover `e5b93cda:crates/yu-render/src/bin/shader_dksh{,_check}.rs`
   and `switch/uam/Dockerfile` as references. Keep [Naga and reflection](../crates/yu-shader/src/pipeline.rs#L191-L296)
   (DKSH compilation itself runs through devkitPro's `uam` CLI from `yu-render`'s `shader-dksh` bin; the
   host-only libuam bindings were removed as dead code). Extend the manifest with entry, overrides, stage,
   binding map, compiler revision, binary digest, GPRs, code and scratch. Check missing/stale entries, determinism,
   alignment and budgets in CI. Verify runtime lookup keys. The identical GLSL key above cannot identify
   the compiler output. `gh` returned 404 for `syhily/libuam` at the historical pin; recover the source and patch
   provenance before relying on regeneration. This host lacked a working Docker daemon and `uam` installation.
3. **Integrate one device and one presenter.** Enable `wgpu-backend` on `yu-host` and `yu-engine`, `backend-wgpu`
   on `yu-render`. Supply a context and tuning to the Switch host factory: the
   [current factory](../crates/yu-host/src/create.rs#L136-L176) passes false for GPU availability. Preserve Switch's
   64/128 MiB prefetch/asset budgets. Use `screen_target()` plus a cursor overlay (historical
   `e5b93cda:switch/src/presenter.rs`); the shared overlay method is now crate-private. Redraw on cursor changes.
   Switch [splash gating](../switch/src/app_flow.rs#L51-L62) to a first-visible-frame signal:
   [streaming can return a stale or black CPU surface](../crates/yu-render/src/wgpu/render.rs#L155-L185).
   Use a bounded startup-only visibility probe if required. Keep explicit readback for thumbnails and required copies.
4. **Specialize only where measured.** If the monolithic kernel misses the budget, start with a shared 1:1 point
   normal kernel, then masked/carry and resampling variants selected from
   [existing draw parameters](../crates/yu-render/src/wgpu/exact_compose/sequence.rs#L23-L99). Reuse the layout,
   [ping-pong sequence](../crates/yu-render/src/wgpu/exact_compose/sequence.rs#L418-L493) and single-draw path.
   Keep draw order, prologue, tails and [carry warm-up](../crates/yu-shader/shaders/exact_compose_tail.wgsl#L203-L340).
   Measure scalar/vector replacement of the
   [indexed arrays](../crates/yu-shader/shaders/exact_compose_head.wgsl#L93-L125) independently.
   Test non-constant integer division in scaling against CPU vectors (section 3.2). Track total pack size and
   per-kernel code, GPRs, scratch and time; compare variants on Metal, DX12 and the console.
5. **Gate the default change on hardware.** Compare with today's soft path on title, dialogue, settings, transitions,
   gallery, save/load thumbnails, suspend/resume and dock changes. Require identical scene pixels on the exact
   vectors, zero queue errors and no full-screen CPU round trip on ordinary frames. Measure cold start, P50/P95/P99
   frame times, upload/readback bytes, peak live image memory and fence waits on matched traces. Retain soft mode
   for explicit recovery until the GPU path passes these checks. The console and DX12 runs are outstanding.

## Upstream reference

Assessment date: 2026-12-29. The following sections cover upstream deko3d, uam, libnx, Mesa and wgpu/Naga.

## 1. Conclusions

- **ISA and container boundary.** The Switch GPU (Tegra X1 / GM20B, second-generation Maxwell) executes native **SM 5.3
  SASS**. deko3d only accepts SASS packaged with metadata in **DKSH**; it cannot run GLSL, SPIR-V, or WGSL directly.
- **Desktop/Switch shader reuse is realistic offline at source or IR level.** Upstream's standard path is GLSL compiled
  by `uam` to `.dksh`. SPIR-V or WGSL can serve as a desktop intermediate if cross-compiled offline to explicit-binding
  desktop GLSL and then to DKSH. Sharing SPIR-V binaries or wgpu pipelines directly at runtime is not an upstream path.
- **Per-stage binding and scratch budgets differ from desktop defaults.** `uam` requires explicit bindings and forbids
  blockless default uniforms; limits are 16 UBOs, 16 SSBOs, 32 sampler bindings, and 8 image bindings per stage. Compute
  UBOs 6–15 are compiler-emulated. Queue per-warp scratch defaults to 2048 bytes while every compute shader reports at
  least `crs_sz` 2048 bytes of per-warp scratch, so local memory or spills require enlarging queue scratch to avoid
  compute throttling.
- **Stock `wgpu` has no Switch or deko3d backend.** Its Vulkan backend needs a Vulkan loader/ICD that Horizon homebrew
  lacks (and produces SPIR-V, unusable on deko3d). Its GLES backend cannot create a Switch window surface and loads EGL
  dynamically on non-Emscripten targets, whereas `switch-mesa` ships static libraries.
- **Two alternatives to the project's historical `from_hal` adapter** are a `switch-mesa` GL bridge via the
  GLES backend (EGL integration and external presentation), or `wgpu`'s out-of-tree `custom` dispatch traits over
  deko3d. The latter still needs a shader compiler or precompiled DKSH lookup.

## 2. Pinned source revisions

All source links below point to commits inspected for this document (or the dereferenced `mesa-24.0.0` tag commit).

| Project | Revision | Repository link |
| --- | --- | --- |
| deko3d | `373bfd43d8b2d805fa2eb7d406dbb823032df958` | [devkitPro/deko3d](https://github.com/devkitPro/deko3d/tree/373bfd43d8b2d805fa2eb7d406dbb823032df958) |
| uam | `5a5afc2bae8b55409ab36ba45be63fcb73f68993` | [devkitPro/uam](https://github.com/devkitPro/uam/tree/5a5afc2bae8b55409ab36ba45be63fcb73f68993) |
| wgpu (with naga) | `2cbe919ce41d8ce7d82481485e553ed2ac84ec07` | [gfx-rs/wgpu](https://github.com/gfx-rs/wgpu/tree/2cbe919ce41d8ce7d82481485e553ed2ac84ec07) |
| libnx | `846b36ed45ee65afaafc683edc77cb115b58c689` | [switchbrew/libnx](https://github.com/switchbrew/libnx/tree/846b36ed45ee65afaafc683edc77cb115b58c689) |
| libdrm_nouveau | `137265185c95cf58ce94c7afecba14f895dac2a7` | [devkitPro/libdrm_nouveau](https://github.com/devkitPro/libdrm_nouveau/tree/137265185c95cf58ce94c7afecba14f895dac2a7) |
| pacman-packages | `03d0d7cc1d81b1a544f00b04fc748f0b8474d107` | [devkitPro/pacman-packages](https://github.com/devkitPro/pacman-packages/tree/03d0d7cc1d81b1a544f00b04fc748f0b8474d107) |
| Mesa | tag `mesa-24.0.0` (`03ecd8b0a517e528d790a3d252194f7b898d0e8f`) | [mesa/mesa](https://gitlab.freedesktop.org/mesa/mesa/-/tree/03ecd8b0a517e528d790a3d252194f7b898d0e8f) |
| SPIRV-Cross | `41c2648c7d1d45b9c97922af2f6ad75e26802c29` | [KhronosGroup/SPIRV-Cross](https://github.com/KhronosGroup/SPIRV-Cross/tree/41c2648c7d1d45b9c97922af2f6ad75e26802c29) |

| Cross-cutting deko3d check behavior | Detail | Source |
| --- | --- | --- |
| Debug-only parameter checks | `DK_DEBUG_BAD_INPUT`, `DK_DEBUG_SIZE_ALIGN`, `DK_DEBUG_BAD_FLAGS`, and `DK_DEBUG_CHECK` expand to `((void)0)` outside debug builds. Hardware encodings, ISA rules, and queue work-buffer sizing still apply in release builds even when deko3d does not reject bad values | [dk_private.h:84-90](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_private.h#L84-L90) |

## 3. deko3d DKSH, code memory, and uam language constraints

### 3.1 DKSH format and code memory

| Constraint | Verified value / behavior | Nature (hard limit vs default) | Source |
| --- | --- | --- | --- |
| Native ISA | Only native SASS for Shader Model 5.3 (second-gen Maxwell). deko3d docs explicitly rule out runtime GLSL/SPIR-V compilation inside deko3d | Hard hardware/API boundary | [Primer.md:432-434](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/Primer.md#L432-L434) |
| DKSH header | `magic = 0x48534B44` (`"DKSH"`); 24-byte `DkshHeader` (`magic`, `header_sz`, `control_sz`, `code_sz`, `programs_off`, `num_programs`); `control_sz` and `code_sz` multiples of 256 | File format + loader alignment check | [dksh.h:13-31](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/dksh.h#L13-L31), [dk_shader.cpp:57-60](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_shader.cpp#L57-L60) |
| Program header | `DkshProgramHeader` is 64 bytes (stage `type`, `entrypoint`, `num_gprs`, `constbuf1_off`/`constbuf1_sz`, `per_warp_scratch_sz`, plus per-stage unions). Loader checks `programId < num_programs` | File format + index check (debug-gated) | [dksh.h:35-85](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/dksh.h#L35-L85), [dk_shader.cpp:60](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_shader.cpp#L60) |
| Multi-program DKSH | Container/loader support multiple entrypoints (`programId` selects one), but `uam` emits `num_programs = 1` and deko3d docs advise `programId = 0` | Toolchain limitation (not container limit) | [compiler_iface.cpp:633](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L633), [Primer.md:445](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/Primer.md#L445) |
| Code memory block flag | `codeMem` must have `DkMemBlockFlags_Code`; those blocks are mapped in a special GPU code segment (generic mapping) | Hard mapping requirement | [dk_shader.cpp:46](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_shader.cpp#L46), [dk_memblock.cpp:65-91](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_memblock.cpp#L65-L91) |
| Code segment capacity / reuse | `CodeSegMgr` reserves 4 GiB (`0x100000000`) of GPU virtual address space; `CodeSegMgr::freeSpace` is an unimplemented `TODO` stub, so freed code VA ranges are not reused | Structural VA reservation + implementation gap (not physical RAM size) | [codesegmgr.h:16](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/codesegmgr.h#L16), [codesegmgr.cpp:67-75](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/codesegmgr.cpp#L67-L75), [Primer.md:287](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/Primer.md#L287) |
| Code offset alignment | `DK_SHADER_CODE_ALIGNMENT = 0x100` (256 B): `DkShaderMaker.codeOffset` must be a multiple of 256 | Hard alignment contract | [deko3d.h:153](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L153), [Primer.md:440](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/Primer.md#L440) |
| Unusable code tail | Last `DK_SHADER_CODE_UNUSABLE_SIZE = 0x400` (1024 B) of a `DkMemBlock` cannot hold shader code (documented hardware bug). Loader requires `codeBaseOffset + code_sz <= blkSize - 1024` | Hard hardware erratum; usable code capacity of a block is `blkSize - 1024` | [deko3d.h:154](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L154), [dk_shader.cpp:67-69](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_shader.cpp#L67-L69), [Primer.md:285](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/Primer.md#L285) |
| Separate control section | Control section can live in CPU memory via `DkShaderMaker.control` while `codeMem`/`codeOffset` hold just the code section. Offsets in `DkshProgramHeader` are relative to start of code section (loader adds code base offset and code-segment offset to `entrypoint`/`constbuf1_off`) | Supported loading mode (saves mapping control metadata) | [Primer.md:481-509](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/Primer.md#L481-L509), [dk_shader.cpp:49-84](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_shader.cpp#L49-L84) |
| Instruction width and uam padding | Instructions are 8 bytes; `uam` pads SASS with NOPs and a `BRA $` self-loop to a multiple of 8 instructions (64 B) | Instruction encoding + uam convention | [compiler_iface.cpp:319-350](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L319-L350) |
| uam code-section header area | Non-compute stages start with a 0x80-byte area (48-byte pad string + 80-byte `NvShaderHeader` SPH) and `entrypoint = 0x30`; compute code starts at 0. `constbuf1_off` = 256-aligned `(0x80 or 0) + codeSize` | uam emitter convention; custom DKSH writers must satisfy SPH/entrypoint expectations | [compiler_iface.cpp:5-11](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L5-L11), [compiler_iface.cpp:355-362](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L355-L362), [compiler_iface.cpp:642-650](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L642-L650), [nv_shader_header.h:250](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/nv_shader_header.h#L250) |
| Compiler constant buffer | `constbuf1` is bound at hardware `c[0x1]` via `BindProgram` (`constbuf1_sz` rounded up to 256, IOVA shifted by 8); unbound when size is 0 | Fixed hardware slot convention | [program.mme:48-58](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/maxwell/program.mme#L48-L58), [cmd_bind_common.cpp:115-121](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/cmd_bind_common.cpp#L115-L121) |

Consequence of the 1024-byte tail rule: a dedicated code block holding a code section of `code_sz` bytes needs a backing
block size of at least `code_sz + 1024` bytes (with `codeOffset` 256-byte-aligned).

### 3.2 uam pipeline and GLSL restrictions

`uam` accepts **GLSL source text** (`CompileGlsl` -> `glsl_program_create`), not SPIR-V or WGSL. Its CLI requires
`--stage` (`vert`, `tess_ctrl`, `tess_eval`, `geom`, `frag`, `comp`) and one input file, and can also output raw SASS
(`-r`) or TGSI (`-t`). It compiles as a host desktop tool (`-DDESKTOP` in Meson) using Mesa 19.0.8 GLSL/TGSI sources and
nouveau's `nv50_ir` codegen targeted at `0x12b` (GM20B).

| Aspect | uam behavior / constraint | Source |
| --- | --- | --- |
| CLI and host build | Options `-o` (DKSH), `-r` (raw SASS), `-t` (TGSI), `-s` stage; `-DDESKTOP` in Meson; input is a C string of GLSL (`compiler.CompileGlsl(glsl_source)`) | [README.md:3-16](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L3-L16), [main.cpp:80-104](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/main.cpp#L80-L104), [meson.build:27](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/meson.build#L27) |
| Backend and version | Mesa 19.0.8 base + nouveau `nv50_ir` (`m_info.target = 0x12b`); frontend context is desktop `API_OPENGL_CORE` with `GLSLVersion = 460` and `DEKO3D = 100` macro | [README.md:16-31](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L16-L31), [compiler_iface.cpp:257](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L257), [glsl_frontend.cpp:182](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L182), [glsl_frontend.cpp:334](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L334), [README.md:20](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L20) |
| Explicit bindings | UBO, SSBO, sampler, image bindings must use explicit `layout(binding = N)` matching deko3d indices; missing explicit bindings error | [README.md:21](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L21), [link_uniform_initializers.cpp:283-293](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/mesa-imported/glsl/link_uniform_initializers.cpp#L283-L293) |
| Blockless uniforms | Default uniforms outside UBO blocks are rejected. uam's hardcoded error string prints `c[0x1]`, although its internal driver constbuf `auxCBSlot = 17` maps to hardware `c[0x0]` via the `(fileIndex + 1) % 18` rule (see §4.1) | [glsl_frontend.cpp:504-515](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L504-L515), [README.md:23](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L23) |
| Linking / model | `prg->SeparateShader = true` (no cross-stage linking); transform feedback and shader subroutines unsupported | [glsl_frontend.cpp:360](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L360), [README.md:28-30](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L28-L30) |
| `gl_FragCoord` qualifiers | `origin_upper_left` is forced with a warning that the qualifier has no effect (README states device creation flags control Y axis convention); `pixel_center_integer` is a hard error | [glsl_frontend.cpp:444-453](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L444-L453), [README.md:25](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L25) |
| Integer div/mod | Non-constant integer div/mod decays to floating-point division with a warning (precision loss vs exact integer semantics; software routine removed) | [compiler_iface.cpp:310-311](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L310-L311), [README.md:26](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L26) |
| FP64 div/sqrt | Only hardware approximation (~20-bit mantissa accuracy) with a warning | [compiler_iface.cpp:308-309](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L308-L309), [README.md:27](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L27) |
| Removed bounds checks | Bounds checks removed for SSBO, atomic, and image accesses | [README.md:34-36](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L34-L36) |
| Geometry clamps | Geometry `invocations` clamped to 32; `max_vertices` clamped to [1, 1024] | [compiler_iface.cpp:533-538](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L533-L538) |

GLSL ES (`#version 300 es` / `310 es`) acceptance under uam's `API_OPENGL_CORE` context was not tested here; portable
shared GLSL should target desktop `#version 430`/`450` core.

## 4. deko3d bindings, constant buffers, and scratch memory

### 4.1 Bindings and hardware constant-buffer mapping

| Resource | Limit / layout | Hard limit vs default / check | Source |
| --- | --- | --- | --- |
| Uniform buffers | `DK_NUM_UNIFORM_BUFS = 16` per stage (`firstId + numBuffers <= 16`); uam limit 16 UBOs per stage (bindings 0–15) | API capacity + binding range check (debug-gated); uam compile limit | [deko3d.h:146](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L146), [cmd_bind_common.cpp:169-175](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/cmd_bind_common.cpp#L169-L175), [glsl_frontend.cpp:254](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L254) |
| UBO size / alignment | `DK_UNIFORM_BUF_ALIGNMENT = 0x100` (256 B), `DK_UNIFORM_BUF_MAX_SIZE = 0x10000` (64 KiB). Enforced by `checkBuffers` via `DK_DEBUG_CHECK` (debug builds); `ConstbufSelectorSize` writes 256-aligned size | 64 KiB / 256 B ABI constraints; deko3d size check debug-only. UBOs act like push constants (all update GPU-visible constbuf memory) | [deko3d.h:150-151](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L150-L151), [cmd_bind_common.cpp:26-37](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/cmd_bind_common.cpp#L26-L37), [cmd_bind_common.cpp:174-199](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/cmd_bind_common.cpp#L174-L199), [Primer.md:561](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/Primer.md#L561) |
| Hardware constbuf slot map | User UBOs bound at hardware constbuf index `2 + firstId + i` (slots 2–17). `c[0x1]` = `constbuf1`; uam `auxCBSlot = 17` -> `(17+1)%18 = 0` = `c[0x0]` driver constbuf; user UBO `N` raw fileIndex `N+1` -> `(N+2)%18 = N+2`. Hardware constbuf field is 5 bits | Fixed slot convention shared by deko3d and uam; custom DKSH producers must match | [cmd_bind_common.cpp:192-203](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/cmd_bind_common.cpp#L192-L203), [compiler_iface.cpp:262-268](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L262-L268), [nv50_ir_emit_gm107.cpp:314-321](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/mesa-imported/codegen/nv50_ir_emit_gm107.cpp#L314-L321) |
| Compute UBO native vs emulated | Compute UBO bindings 0–5 are bound to hardware constbufs (`if (id < 6) bindConstbuf(id+2)`). All 16 UBO addresses also go into `ComputeDriverCbuf.uniformBufs`, and uam loads UBO addresses through `uboInfoBase` from the driver constbuf — so bindings 6–15 are emulated via memory-indirect loads | Hard hardware constbuf count on compute; 6–15 uam emulation (extra indirection cost) | [queue_compute.cpp:7-12](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/queue_compute.cpp#L7-L12), [driver_constbuf.h:29-36](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/driver_constbuf.h#L29-L36), [nv50_ir_lowering_nvc0.cpp:1825-1836](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/mesa-imported/codegen/nv50_ir_lowering_nvc0.cpp#L1825-L1836), [README.md:22](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L22) |
| Storage buffers (SSBOs) | `DK_NUM_STORAGE_BUFS = 16` per stage (compute control commands place them at `DK_NUM_UNIFORM_BUFS + firstId` internally); uam `MaxShaderStorageBlocks = 16` | API capacity + uam compile limit | [deko3d.h:147](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L147), [cmd_bind_common.cpp:206-224](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/cmd_bind_common.cpp#L206-L224), [glsl_frontend.cpp:256](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L256) |
| Sampler (combined texture) bindings | `DK_NUM_TEXTURE_BINDINGS = 32` (uam sampler bindings 0–31). `PerStageData` lays out `textures[32]` then `images[8]`; `dkCmdBufBindTextures` range check allows up to `32 + 8 = 40` handles into that contiguous array, while writes to `images[]` via `BindImages` land in slots 32–39 | API binding count (32 samplers + 8 images = 40 contiguous handles); range check debug-only | [deko3d.h:148-149](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L148-L149), [driver_constbuf.h:13-18](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/driver_constbuf.h#L13-L18), [cmd_bind_common.cpp:238-263](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/cmd_bind_common.cpp#L238-L263) |
| Storage image bindings | `DK_NUM_IMAGE_BINDINGS = 8` per stage (uam image bindings 0–7). `dkCmdBufBindImages` writes `images[firstId]`; compute control commands add `DK_NUM_TEXTURE_BINDINGS` (32) so compute handles occupy 32–39 | API / uam binding count | [deko3d.h:149](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L149), [cmd_bind_common.cpp:266-291](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/cmd_bind_common.cpp#L266-L291), [queue_compute.cpp:59-65](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/queue_compute.cpp#L59-L65) |
| Atomic counters | `MaxAtomicCounters = 0`, `MaxAtomicBuffers = 0` in uam (GL `atomic_uint` counters unsupported). SSBO/image atomics are separate | uam compile limit | [glsl_frontend.cpp:257-258](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L257-L258) |
| Other stage/pipeline counts | deko3d headers: `DK_MAX_RENDER_TARGETS = 8`, `DK_NUM_VIEWPORTS = 16`, `DK_NUM_SCISSORS = 16`, `DK_MAX_VERTEX_ATTRIBS = 32`, `DK_MAX_VERTEX_BUFFERS = 16`. uam vertex `MaxAttribs` is **16** (fragment inputs `0x1f0/16` = 31). MSAA up to `DkMsMode_8x` (8x; uam `MaxSamples = 8`) | deko3d macros vs tighter uam frontend limits (16 vertex attribs is the practical shader input cap) | [deko3d.h:157-161](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L157-L161), [deko3d.h:534-540](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L534-L540), [glsl_frontend.cpp:247](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L247) |

| Handle and descriptor object sizes / alignment | Detail | Source |
| --- | --- | --- |
| `DkResHandle` | 32-bit (`typedef uint32_t DkResHandle`) handle value for texture/sampler bindings | [deko3d.h:108](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L108) |
| Descriptor storage vs set alignment | `DkImageDescriptor` and `DkSamplerDescriptor` are 32-byte opaque C storage types (`DK_DECL_OPAQUE(..., 4, 32)` = C alignment 4, size 32). Descriptor-set memory uses 32-byte (`0x20`) `DK_IMAGE_DESCRIPTOR_ALIGNMENT` and `DK_SAMPLER_DESCRIPTOR_ALIGNMENT` macros | [deko3d.h:56-60](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L56-L60), [deko3d.h:83-84](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L83-L84), [deko3d.h:155-156](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L155-L156) |

### 4.2 Scratch (local) memory and compute limits

| Item | Value / formula | Default vs hard limit / behavior | Source |
| --- | --- | --- | --- |
| Queue per-warp scratch default | `perWarpScratchMemorySize` default = `4 * DK_PER_WARP_SCRATCH_MEM_ALIGNMENT` = `4 * 0x200` = **2048 B/warp**; must be a multiple of 512 B (`DK_DEBUG_SIZE_ALIGN`, debug builds). Primer notes 0 is allowed if scratch is unused | **Configurable default**, not a hardware maximum | [deko3d.h:145](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L145), [deko3d.h:283-293](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L283-L293), [dk_queue.cpp:376](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_queue.cpp#L376), [Primer.md:387](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/Primer.md#L387) |
| Queue work-buffer scratch sizing | Requested total = `perWarpScratchMemorySize * numWarpsPerSm * numSms`, rounded up to 128 KiB. Effective per-warp size = `(scratchMemSize / numSms) & ~0x7FFF` (32 KiB per-SM mask), then `/ numWarpsPerSm` rounded down to 512 B | Derived internal sizing; effective per-warp value can round down below the requested value | [queue_workbuf.cpp:21-30](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/queue_workbuf.cpp#L21-L30) |
| uam shader scratch requirement | `per_warp_scratch_sz = (local_pos_sz + local_neg_sz) * 32 + crs_sz` with `local_pos_sz` 16-B aligned and `crs_sz = 0x800` (2048 B) for **compute**, 0 for graphics. `shared_mem_sz` 256-B aligned. Graphics local sizes also stored in 24-bit SPH fields (`sh_local_mem_lo/hi/crs_sz`) | Compiler-computed per-shader requirement; no fixed TLS size cap in uam's DKSH writer | [compiler_iface.cpp:365-385](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L365-L385), [nv_shader_header.h:102-110](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/nv_shader_header.h#L102-L110) |
| Compute scratch shortfall | Compute compares effective queue per-warp scratch against `cmd->perWarpScratchSize`. Shortfall first logs a warning and **throttles** active SMs (`maxSms`); `DkResult_OutOfMemory` is raised only when total scratch cannot fit one SM's minimum requirement | Hard error only at 1-SM floor; otherwise occupancy throttling | [gpu_compute.cpp:83-108](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/maxwell/gpu_compute.cpp#L83-L108) |
| Graphics scratch window | Graphics sets `SetShaderLocalMemoryWindow` (`0x01000000`) and `SetShaderLocalMemory` to queue scratch. No compute-style preflight `per_warp_scratch_sz` check in graphics path | Queue-shared local memory window; graphics over-subscription is not preflight-checked like compute | [gpu_3d_base.cpp:101-102](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/maxwell/gpu_3d_base.cpp#L101-L102) |
| uam compute frontend limits | `MaxComputeWorkGroupInvocations = 1024`, `MaxComputeSharedMemorySize = 65536` (64 KiB), `MaxComputeWorkGroupSize = (1024, 1024, 64)`, `MaxComputeWorkGroupCount = (0x7fffffff, 65535, 65535)` | Frontend configured limits (not deko3d bind-time checks; deko3d copies dims/sizes into QMD) | [glsl_frontend.cpp:201-211](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L201-L211), [cmd_bind_common.cpp:64-73](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/cmd_bind_common.cpp#L64-L73) |
| uam texture/mip frontend limits | `MaxTextureLevels = 15`, `Max3DTextureLevels = 12`, `MaxCubeTextureLevels = 15`, `MaxTextureRectSize` / `MaxRenderbufferSize` / viewport max `16384`, `MaxArrayTextureLayers = 2048`, `MaxTextureMaxAnisotropy = 16.0` | Frontend configured limits (not deko3d validation) | [glsl_frontend.cpp:216-235](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/glsl_frontend.cpp#L216-L235) |

Because `crs_sz` alone is 2048 B for compute, uam compute shaders always report `per_warp_scratch_sz >= 2048 B` before
local variables or spills. That equals deko3d's default `perWarpScratchMemorySize` (2048 B) before per-SM rounding, so
compute workloads using local arrays or register spills should explicitly budget `perWarpScratchMemorySize` above the
default.

## 5. deko3d texture and image size constraints

Three distinct layers apply: deko3d maker defaults/checks, hardware TIC descriptor bitfield widths, and GPU driver caps.

| Layer | Constraint / value | Hard limit vs default | Source |
| --- | --- | --- | --- |
| Maker defaults | `type = 2D`, `flags = 0` (block-linear default), `format = None` (must set), `msMode = 1x`, `dimensions = {0, 0, 0}` (must set), `mipLevels = 1` | Defaults; zero dims and `None` format are placeholders | [deko3d.h:574-586](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L574-L586) |
| deko3d layout checks | `mipLevels >= 1` and non-zero dims checked (debug). `mipLevels` forced to 1 for 2DMS, 2DMSArray, Rectangle, Buffer. Cubemap sets layer dim to 6; CubemapArray multiplies by 6. **No upper-bound check on `dimensions[]`** in `dkImageLayoutInitialize` | Shape rules; upper bounds are caller's responsibility | [dk_image.cpp:252-260](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_image.cpp#L252-L260), [dk_image.cpp:305-345](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_image.cpp#L305-L345) |
| TIC field widths (non-buffer) | `width_minus_one` 16 bits (encoded max 65536), `height_minus_one` 16 bits, `depth_minus_one` 14 bits (max 16384; also holds array layer count). `view_layer_base` is 11 bits total (0–2047). `mip_max_levels` and view min/max mip levels are 4 bits; `mip_max_levels` clamped to 15 (16 levels) | Hard descriptor encoding widths; oversized dims truncate bitfields silently | [texture_image_control_block.h:136-151](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/maxwell/texture_image_control_block.h#L136-L151), [tic_generate.cpp:150-174](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/maxwell/tic_generate.cpp#L150-L174), [tic_generate.cpp:182-184](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/maxwell/tic_generate.cpp#L182-L184) |
| Buffer texture width | Buffer textures also write `width_minus_one_16_31` (upper 16 bits of 32-bit `width - 1`), unlike 2D/3D textures | Hard descriptor encoding difference | [tic_generate.cpp:123-127](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/maxwell/tic_generate.cpp#L123-L127) |
| GPU hardware caps (Mesa nouveau `nvc0` cross-check) | `MAX_TEXTURE_2D_SIZE = 16384`, `MAX_TEXTURE_3D_LEVELS = 12` (=> max 3D extent 2048), `MAX_TEXTURE_CUBE_LEVELS = 15` (=> max cube face 16384), `MAX_TEXTURE_ARRAY_LAYERS = 2048`, `MAX_TEXEL_BUFFER_ELEMENTS_UINT = 128M` (`128 * 1024 * 1024` texels) | Driver-reported GM20x hardware caps (cross-check reference, not queried by deko3d) | [nvc0_screen.c:123-140](https://gitlab.freedesktop.org/mesa/mesa/-/blob/03ecd8b0a517e528d790a3d252194f7b898d0e8f/src/gallium/drivers/nouveau/nvc0/nvc0_screen.c#L123-L140) |
| `DkImageView` field widths | `layerOffset`/`layerCount` are `uint16_t`; `mipLevelOffset`/`mipLevelCount` are `uint8_t` (0 = no override for counts) | Public struct field widths | [deko3d.h:588-599](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L588-L599) |
| Usage / format restrictions | `UsageRender`, `UsageLoadStore`, `Usage2DEngine` require format traits; `Usage2DEngine` disallowed on 3D. `UsagePresent` disallows `PitchLinear` and requires 2D, non-layered, non-MSAA images | Format/usage rules (debug-checked in deko3d) | [dk_image.cpp:353-366](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_image.cpp#L353-L366) |
| Texture byte footprint | `m_storageSize` computed from block bytes, dims, MSAA factors, block-linear tile heights, and mips (`storageSize = dimensions[2] * layerSize`). No fixed byte-size cap constant in deko3d; must fit the backing `DkMemBlock` | Derived footprint bounded by GPU memory allocation | [dk_image.cpp:398-468](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_image.cpp#L398-L468) |
| Formats | `DkImageFormat` enumerates uncompressed, depth/stencil, BC1–BC7, ASTC, and ETC2 formats (Tegra X1 supports BC/ASTC/ETC2 in hardware). Desktop BC assets can be reused in content, but tiling/row-stride and block-linear layout rules differ from desktop linear uploads | Hardware format set in deko3d header + trait tables | [deko3d.h:388-521](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/include/deko3d.h#L388-L521) |

Use the lower of the actual device limits and the driver figures above, and check available memory separately.
An 11-bit view layer base permits indices 0–2047. Validate dimensions before creating the image layout.

## 6. Other shader compilation routes on Switch

| Route | What exists upstream | Confirmed constraints / gaps | Source |
| --- | --- | --- | --- |
| `uam` offline GLSL -> DKSH (standard) | devkitPro's official precompiler; GLSL -> Mesa GLSL -> TGSI -> nouveau `nv50_ir` -> Maxwell SASS -> `.dksh`; also `-r` raw SASS and `-t` TGSI outputs | Host PC CLI. `DekoCompiler` is a C++ class in `compiler_iface.h` (no upstream stable C library SDK). No SPIR-V or WGSL frontend. Not found in `devkitPro/pacman-packages` repo tree (uam ships via devkitPro's own releases/installer rather than a recipe in that repo) | [README.md](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/README.md#L1-L31), [compiler_iface.h](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.h) |
| SPIR-V -> GLSL -> `uam` (offline) | Khronos `SPIRV-Cross` converts SPIR-V to GLSL (`CompilerGLSL`) and exposes reflection / `DecorationBinding` remapping APIs | Flatten SPIR-V `set` + `binding` to uam's single per-stage `binding = 0..N-1` indices within §4.1 limits; avoid unsupported features (blockless uniforms, transform feedback, subroutines). Output GLSL version/options must match uam's `API_OPENGL_CORE` frontend — requires validation per shader | [README:15-27](https://github.com/KhronosGroup/SPIRV-Cross/blob/41c2648c7d1d45b9c97922af2f6ad75e26802c29/README.md#L15-L27), [README:111-138](https://github.com/KhronosGroup/SPIRV-Cross/blob/41c2648c7d1d45b9c97922af2f6ad75e26802c29/README.md#L111-L138) |
| WGSL / Naga IR -> GLSL -> `uam` (offline) | `naga` has `glsl-out` feature and `Options { version, binding_map, ... }`; writer emits `binding = N` from `binding_map` when `version.supports_explicit_locations()` holds | Naga does not emit DKSH or SASS. Requires explicit `binding_map` entries and a desktop `Version` compatible with uam; Naga GLSL output must still pass uam's Mesa 19.0.8 parser and restrictions. Offline bridge only, not an upstream turnkey DKSH pipeline | [naga/Cargo.toml:25](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/naga/Cargo.toml#L25), [mod.rs:180-191](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/naga/src/back/glsl/mod.rs#L180-L191), [writer.rs:702-715](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/naga/src/back/glsl/writer.rs#L702-L715) |
| Custom SM 5.3 SASS wrapped into DKSH | deko3d loader checks DKSH magic/offsets (debug-gated) and binds machine code; `OutputDksh` is a simple fixed-layout writer. Any producer of valid SM 5.3 SASS plus correct SPH/`DkshProgramHeader`/`constbuf1` metadata can produce DKSH | Must honor hardware slot conventions (`c[0x0]` driver cbuf, `c[0x1]` constbuf1, user UBOs at 2..17), GPR counts, SPH local-memory fields, and compute block/barrier/shared-mem fields. No other ready-made open-source SM 5.3 -> DKSH compiler found upstream; CUDA `nvcc` produces CUDA ELF/cubin, not DKSH (no verified CUDA-to-DKSH wrapper found) | [dk_shader.cpp:44-84](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/dk_shader.cpp#L44-L84), [compiler_iface.cpp:625-660](https://github.com/devkitPro/uam/blob/5a5afc2bae8b55409ab36ba45be63fcb73f68993/source/compiler_iface.cpp#L625-L660) |
| Proprietary NVIDIA/Nintendo SDK compilers (NVN, official Vulkan SDK) | Closed-source/NDA Switch graphics APIs exist commercially, but their toolchains and runtime SDKs are proprietary | Not open upstream; no public source links to cite. Their shader objects are not DKSH drop-ins for deko3d | Stated limitation (proprietary software; no open source to link) |
| On-device GLSL compilation via `switch-mesa` (OpenGL API) | Official devkitPro recipe `switch/mesa` builds Mesa **20.1.0-rc3** static libraries (`staticlibs`), Gallium `nouveau` on Horizon (`gallium_drivers = ['nouveau']`), platform `switch`, EGL using `switch-libdrm_nouveau`. `libdrm_nouveau` bridges nouveau to libnx `nv` GPU ioctls (`nvInitialize`, `nvGpuGetCharacteristics`). This compiles GLSL to Tegra X1 SASS **at runtime on Switch** inside an OpenGL context | Uses OpenGL API/contexts, **not** DKSH or deko3d. Cannot directly share a deko3d `DkQueue`/`DkCmdBuf`; cross-API image/context sharing is not provided by these sources. Recipe version pinned here is 20.1.0 (rc3 tarball); verify locally installed package version separately | [PKGBUILD:1-30](https://github.com/devkitPro/pacman-packages/blob/03d0d7cc1d81b1a544f00b04fc748f0b8474d107/switch/mesa/PKGBUILD#L1-L30), [patch:94](https://github.com/devkitPro/pacman-packages/blob/03d0d7cc1d81b1a544f00b04fc748f0b8474d107/switch/mesa/switch-mesa-20.1.0-5.patch#L94), [patch:112](https://github.com/devkitPro/pacman-packages/blob/03d0d7cc1d81b1a544f00b04fc748f0b8474d107/switch/mesa/switch-mesa-20.1.0-5.patch#L112), [nouveau.c:178-195](https://github.com/devkitPro/libdrm_nouveau/blob/137265185c95cf58ce94c7afecba14f895dac2a7/source/nouveau.c#L178-L195), [libnx nv.c:28-45](https://github.com/switchbrew/libnx/blob/846b36ed45ee65afaafc683edc77cb115b58c689/nx/source/services/nv.c#L28-L45) |
| Vulkan runtime compiler on Horizon homebrew | devkitPro's `switch-mesa` recipe explicitly sets `_vulkan_drivers = []` for `host_machine.system() == 'horizon'` | No open-source Vulkan driver in devkitPro's Switch homebrew package set; homebrew native GPU access is via libnx `nv` services (used by both deko3d and libdrm_nouveau) | [patch:99-105](https://github.com/devkitPro/pacman-packages/blob/03d0d7cc1d81b1a544f00b04fc748f0b8474d107/switch/mesa/switch-mesa-20.1.0-5.patch#L99-L105), [libnx nv.c:15-38](https://github.com/switchbrew/libnx/blob/846b36ed45ee65afaafc683edc77cb115b58c689/nx/source/services/nv.c#L15-L38) |

On-device `uam` (JIT) note: deko3d itself performs no runtime shader compilation. `uam`'s own `main.cpp` and
`DekoCompiler` logic use C++/stdio/malloc rather than OS-specific GPU ioctls, so porting `uam` to run on Switch is
plausible in principle — but upstream only builds it with `-DDESKTOP` as a host tool and we found no upstream Switch
runtime build or package. Treat on-device `uam` JIT as unverified porting work, whereas `switch-mesa` is a confirmed
on-device GLSL->SASS path.

## 7. `wgpu` native backend realism on Switch

All findings below refer to upstream `wgpu` commit `2cbe919ce41d8ce7d82481485e553ed2ac84ec07`.

### 7.1 Backend set, features, and platform cfg

| Aspect | Verified upstream state | Source |
| --- | --- | --- |
| Built-in `Backend` variants | `Vulkan`, `Metal`, `Dx12`, `Gl`, `BrowserWebGpu`, `Noop`. No deko3d/NVN/Horizon backend; no `target_os = "horizon"` handling in `wgpu` or `wgpu-hal` source | [backend.rs:25-101](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-types/src/backend.rs#L25-L101) |
| `std` / `no_std` and default features | `wgpu` declares `#![no_std]` with a default `std` feature, but default features are `["std", "dx12", "metal", "gles", "vulkan", "wgsl", "webgpu"]`. On non-wasm targets `wgpu-core` and `wgpu-hal` are non-optional deps; `wgpu-core` default feature is `["std"]` only | [lib.rs:41](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/src/lib.rs#L41), [wgpu/Cargo.toml:36-44](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/Cargo.toml#L36-L44), [wgpu/Cargo.toml:225-234](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/Cargo.toml#L225-L234), [wgpu-core/Cargo.toml:46](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-core/Cargo.toml#L46) |
| Target dependency and backend feature gating | `wgpu-hal` `vulkan` cfg = `all(not(target_family = "wasm"), feature = "vulkan")` and `gles` cfg = `all(feature = "gles")`, but `wgpu-core`'s `vulkan` and `gles` features only forward to platform crates `wgpu-core-deps-linux-android-bsd`, `wgpu-core-deps-windows`, `wgpu-core-deps-emscripten` (and those deps are declared only for Apple, Emscripten, wasm, Linux/Android/BSD, and Windows target cfgs). On `target_os = "horizon"`, `wgpu-core` backend features do not enable `wgpu-hal` backends via Cargo alone without editing `wgpu-core/Cargo.toml` | [wgpu-hal/build.rs:11-26](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-hal/build.rs#L11-L26), [wgpu-core/Cargo.toml:135-148](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-core/Cargo.toml#L135-L148), [wgpu-core/Cargo.toml:172-186](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-core/Cargo.toml#L172-L186) |

### 7.2 Stock Vulkan and stock GLES blockers

| Path | Confirmed blockers | Source |
| --- | --- | --- |
| Stock Vulkan backend | `wgpu-hal` Vulkan init loads the Vulkan library dynamically via `ash::Entry::load()` (`libloading` of system Vulkan loader). Horizon homebrew has no public Vulkan loader/ICD in devkitPro's stack. Also `wgpu` Vulkan consumes **SPIR-V** (Naga `spv-out`), which Tegra X1 cannot execute without a Vulkan driver; deko3d only runs SM 5.3 SASS. A Vulkan backend would mean writing an entire Vulkan driver over `libnx nv` ioctls, not porting glue | [instance.rs:828-839](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-hal/src/vulkan/instance.rs#L828-L839), [patch:99-105](https://github.com/devkitPro/pacman-packages/blob/03d0d7cc1d81b1a544f00b04fc748f0b8474d107/switch/mesa/switch-mesa-20.1.0-5.patch#L99-L105), [Primer.md:434](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/Primer.md#L434) |
| Stock GLES EGL init | Non-Emscripten `wgpu_hal::gles::Instance` init uses `khronos_egl::DynamicInstance::<...>::load_required()` (`khronos-egl` `dynamic` feature via `libloading`); only Emscripten uses `Static`. `switch-mesa` builds static libraries, so stock EGL instance init fails to find a shared `libEGL` without patching wgpu-hal to use `Static` or bypassing `Instance` init | [wgpu-hal/Cargo.toml:254](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-hal/Cargo.toml#L254), [egl.rs:772-791](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-hal/src/gles/egl.rs#L772-L791), [PKGBUILD:11](https://github.com/devkitPro/pacman-packages/blob/03d0d7cc1d81b1a544f00b04fc748f0b8474d107/switch/mesa/PKGBUILD#L11) |
| Stock GLES surface creation | `create_surface` only accepts Xlib, Xcb, Win32, AppKit, OhosNdk, AndroidNdk, Wayland, and Web (Emscripten) handles; anything else returns `InstanceError("unsupported window")`. It also uses `inner.egl` unconditionally and calls `inner.egl.unmake_current()`. `switch-mesa` sets `EGLNativeWindowType` to `void*` on `__SWITCH__` (Switch `NWindow*`), which matches none of those handle types — no `wgpu::Surface` for a Switch window | [egl.rs:990-1050](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-hal/src/gles/egl.rs#L990-L1050), [patch:9-13](https://github.com/devkitPro/pacman-packages/blob/03d0d7cc1d81b1a544f00b04fc748f0b8474d107/switch/mesa/switch-mesa-20.1.0-5.patch#L9-L13) |
| GLES version / compute floor and shader path | GLES backend requires GLES **3.0+** (or desktop GL 3.3+); compute requires GLES **3.1+** or `GL_ARB_compute_shader`. Shaders are translated WGSL -> GLSL by Naga and compiled by the GL driver's runtime GLSL compiler (on `switch-mesa`, Mesa's GLSL->nouveau compiler on CPU), bypassing `uam`/DKSH | [adapter.rs:255-276](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-hal/src/gles/adapter.rs#L255-L276), [adapter.rs:316-317](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-hal/src/gles/adapter.rs#L316-L317) |

### 7.3 Option A: wrap `switch-mesa` GLES via wgpu's GLES backend

Relevant upstream hooks exist, but safe `wgpu` integration has specific constraints:

| Hook / constraint | Verified behavior and implication | Source |
| --- | --- | --- |
| `wgpu_hal::gles::Adapter::new_external` | `pub unsafe fn` builds an `ExposedAdapter` from a user function loader over an **already-current external GL context**, setting `AdapterContext { glow, egl: None }`. Safety docs require context current for all use of the adapter and its objects and at drop. Bypasses `gles::Instance` and dynamic EGL loading | [egl.rs:1117-1140](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-hal/src/gles/egl.rs#L1117-L1140) |
| Wrapping HAL adapter in safe `wgpu` | `wgpu::Instance::from_hal` (`#[cfg(wgpu_core)]`) and `Instance::create_adapter_from_hal` wrap a `wgpu_hal` instance/adapter. Safety doc of `create_adapter_from_hal` requires `hal_adapter` to be created **from this instance's internal handle**. `new_external` produces a standalone adapter (`egl: None`), while `gles::Instance` has no public constructor from an external EGL display (its public `init` uses dynamic `khronos-egl`). Clean integration therefore needs a small `wgpu-hal` patch/fork (e.g., constructing `gles::Instance` from an existing EGL display, or wiring a matching `Instance` for an external context) rather than blindly pairing `new_external` with a separately initialized instance | [instance.rs:362-388](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/src/api/instance.rs#L362-L388), [instance.rs:425-446](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/src/api/instance.rs#L425-L446), [egl.rs:744-791](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu-hal/src/gles/egl.rs#L744-L791) |
| Presentation | With `AdapterContext.egl = None` and no Switch surface support in `create_surface`, `wgpu::Surface` presentation to a Switch window is unavailable. App must render offscreen into `wgpu` textures and present outside `wgpu` with raw GL (blit to Mesa default framebuffer + `eglSwapBuffers` on external context), or bridge to a deko3d swapchain if cross-API sync/interop is separately implemented | Derived from `egl.rs` links above (`egl: None`, `create_surface` handle whitelist) |
| Threading and separate graphics stacks | Every `wgpu` operation touching the external context requires that context current on the calling thread (conflicts with multi-threaded `wgpu` usage unless serialized). Also `switch-mesa` rendering uses its own libdrm_nouveau context/queues, not deko3d queues; combining GL rendering with a deko3d presenter requires explicit cross-stack image/sync interop that upstream does not supply | Derived from `new_external` safety docs and §6 `switch-mesa` architecture |

### 7.4 Option B: out-of-tree custom `wgpu` backend over deko3d

Upstream `wgpu` explicitly supports user-supplied backends via dynamic dispatch without a `Backend` enum value:

| Mechanism / work item | Verified upstream detail | Source |
| --- | --- | --- |
| `custom` feature and dispatch module | `custom = []` feature maps to `cfg(custom)` (`wgpu/build.rs`), enabling `pub use backend::custom` and `pub mod backend::custom`. Architecture doc states it "uses dynamic dispatch to let the user supply their own implementation" and "doesn't use any `Backend` value" | [Cargo.toml:104](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/Cargo.toml#L104), [build.rs:53](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/build.rs#L53), [lib.rs:93-94](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/src/lib.rs#L93-L94), [architecture.rs:104-109](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/src/documentation/internals/architecture.rs#L104-L109) |
| Entry constructors and traits | `Instance::from_custom` inside `#[cfg(custom)] impl Instance` (plus `Adapter::from_custom`, `Device::from_custom`, `Queue::from_custom` and `as_custom` accessors). Must implement `InstanceInterface`, `AdapterInterface`, `DeviceInterface`, `QueueInterface` and resource/pipeline/pass/encoder/surface interfaces in `wgpu/src/dispatch.rs`. `InstanceInterface` includes `create_surface`, `request_adapter`, `poll_all_devices`, `enumerate_adapters` | [instance.rs:473-481](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/src/api/instance.rs#L473-L481), [dispatch.rs:93-115](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/src/dispatch.rs#L93-L115) |
| Shader module inputs | `create_shader_module` receives `ShaderModuleDescriptor` with `ShaderSource` = `Wgsl` string (`wgsl` feature), `SpirV` (`spirv`), `Glsl` (`glsl`), or `Naga` IR (`naga-ir` feature). deko3d needs SM 5.3 SASS DKSH, so a deko3d custom backend must bridge this itself | [dispatch.rs:152-156](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/src/dispatch.rs#L152-L156), [shader_module.rs:68-94](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/src/api/shader_module.rs#L68-L94) |
| Shader bridge choices | (1) **AOT DKSH lookup**: hash incoming `ShaderModuleDescriptor.source` (plus entry point) to offline-compiled `.dksh` blobs embedded in the binary and resolve them in `create_shader_module`. Works with precompiled shaders only, no runtime compilation needed, bypasses `wgpu_core` compilation. (2) **On-device compile**: Naga `glsl-out` (or Naga IR lowering) -> GLSL -> SASS via ported `uam` or Mesa compiler internals on-device, emitting/wrapping DKSH. Neither bridge exists upstream today | Derived from `ShaderSource` variants and deko3d SM 5.3 constraint |
| Remaining backend semantics to implement | `wgpu` bind groups -> deko3d per-stage bindings (`dkCmdBufBindUniformBuffers`/`StorageBuffers`/`Textures`/`Images`); push constants vs 64 KiB UBO semantics; `DkBarrier` and `DkInvalidateFlags` for image/uniform transitions; render pass attachments/load-store/clear behavior over `DkRenderTargetSet` and state calls; pipelines without cross-stage linking (deko3d separable stages bound via `dkCmdBufBindShaders`). Custom dispatch instances bypass `ContextWgpuCore` (`wgpu_core` validation/pipeline compilation does not run for them, so the custom backend owns correctness and shader translation) | [cmd_bind_common.cpp:169-292](https://github.com/devkitPro/deko3d/blob/373bfd43d8b2d805fa2eb7d406dbb823032df958/source/cmd_bind_common.cpp#L169-L292), [architecture.rs:96-109](https://github.com/gfx-rs/wgpu/blob/2cbe919ce41d8ce7d82481485e553ed2ac84ec07/wgpu/src/documentation/internals/architecture.rs#L96-L109) |

## 8. Explicitly unverified / not found

- **On-device `uam` build:** not found or tested upstream. `uam` is documented and built as a desktop host tool; JIT via
  `uam` on Switch is a porting hypothesis, not an existing upstream capability.
- **Public Vulkan driver/loader on Horizon homebrew:** not found; devkitPro's own `switch-mesa` recipe disables Vulkan
  drivers on Horizon. Proprietary Nintendo SDK Vulkan/NVN support is closed and outside open upstream.
- **Cross-API interop between `switch-mesa` and deko3d:** sharing GL/EGL textures or framebuffers with deko3d `DkImage`
  or `DkQueue` objects is not implemented or documented in the inspected upstream sources; we do not claim it works.
- **Exact hardware per-thread local-memory byte ceilings and effective runtime per-warp scratch:** `numSms` and
  `numWarpsPerSm` come from runtime GPU info, so effective queue per-warp scratch after 32 KiB per-SM and 512 B rounding
  was not computed numerically for a specific SKU here; the formulas and shortfall behavior above are confirmed.
