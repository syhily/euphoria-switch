# Assessment: Removing `std` and Building a Runtime on libnx / aarch64-switch-rs

Assessment date: 2026-12-16

## 1. Executive Summary

**Direct answer: no-std is technically feasible, but adopting it across the whole project is a medium-to-high-effort platform rewrite, not a low-risk small change.**

| Question | Conclusion |
| --- | --- |
| Can a pure `no_std` Rust program run on Switch? | **Yes.** `aarch64-switch-rs/nx` 0.6.0 is already a working `#![no_std]` + `alloc` userland runtime example with `rrt0` startup, heap allocator, threads, synchronization, HID input, filesystem access, and pure-Rust IPC. |
| Can we eliminate the `rust-libc` patch? | **Yes, provided the final binary does not link `std`.** Converting only some crates to `no_std` while the final binary still uses `std` leaves the patch necessary. |
| Can `aarch64-switch-rs/nx` replace the current runtime? | **Conditionally feasible, high risk.** The main obstacle is that the current rendering stack uses `wgpu` + a first-party deko3d HAL + libnx `nwindow` + SDL2 + FreeType/zlib. `nx` only provides a pure-Rust 2D framebuffer canvas, has no deko3d/wgpu backend, and does not provide ready-made upper layers for audio output or SaveData mounting. |
| How long would a full conversion take? | Roughly **10–18 person-weeks** (about 2–4 months) for a full-time engineer, starting with a 1–2 week proof of concept for the high-risk items. Spending that to remove a 300-line libc patch has a poor return on investment. |
| Recommended approach | If there is no hard "zero std" requirement: **keep the current std + libc patch**. If a pure-Rust direction is genuinely required: **run a 1–2 week proof of concept proving `nx` + `wgpu`/deko3d can coexist and present frames**, then migrate in phases. Do not attempt a big-bang rewrite. |

## 2. Current Baseline and `std` Footprint

Current Switch target setup:

- Custom target `aarch64-nintendo-switch-newlib`, linked against devkitA64 newlib and libnx.
- Rust nightly 2026-11-25 with `-Zbuild-std=std,panic_abort`.
- A roughly 300-line libc patch (the `switch` branch of the `syhily/rust-libc` fork) correcting the aarch64 Horizon newlib ABI.
- No first-party C: `sysconf`/`getrandom`, RomFS, save data, the pthread thread-pointer wrapper and the applet exit hook call libnx/newlib directly from `yu-platform`, and deko3d's header helpers are Rust in `yu-backend-deko3d`; SDL2 is reached through the `sdl2` crate (events, touch, game controllers, audio queue), plus zlib and deko3d static libraries.
- Rendering: `yu-backend-deko3d` implements the `wgpu-hal` traits; `wgpu 31` uses default features; `pollster` drives async calls.

The full workspace contains roughly 1,600 `std::` references, including tests and host tools; tests and host-only tools such as `yu-translate` can keep using `std`. The runtime capabilities actually needed from `std` are:

| Capability | Typical locations | Runtime use |
| --- | --- | --- |
| `std::thread` / `scope` | `yu-host/src/audio.rs`, `yu-engine/src/engine.rs`, `yu-render/src/core/texture.rs` | Audio mixer thread, sound prewarm thread, asset prefetch thread, parallel texture decoding |
| `std::sync` | All crates | `Arc`, `Mutex`, `OnceLock`, `LazyLock`, `mpsc`, atomics |
| `std::fs` / `std::path` | `yu-engine/project.rs`, `patch.rs`, `keys.rs`, `uif.rs`, `yu-vfs`, `yu-save` | Game directory scanning, patch loading, save files, asset reads, log/error output |
| `std::time` | `yu-engine/engine.rs`, `yu-render`, `yu-host`, `yu-sound` | `Instant` for frame timing/profiling; `SystemTime` mostly in tests |
| `std::env` / `std::io` | `yu-engine`, `host-switch` | Debug switches (`EUPHORIA_COMMAND_TRACE`, etc.), stderr/stdout |
| Floating-point math | `yu-render`, `yu-vm`, `yu-font`, `yu-gfx` | Around 230 calls to `.sqrt/.sin/.cos/.round/.floor/.abs`, etc.; requires `libm` |
| Hash collections | `yu-gfx`, `yu-vm`, `yu-render`, `yu-font`, `yu-format` | Can move to `alloc` + `hashbrown` |

Third-party dependency `std` status:

| Dependency | Current use | no-std status | Effort to address |
| --- | --- | --- | --- |
| `wgpu` 31 / `wgpu-hal` 31 / `naga` 31 | GPU abstraction and shaders | Source crates are already `#![no_std]`, but current default features enable `std`, dx12/metal/vulkan/gles, etc. | Disable default features and enable only what the custom HAL needs; verify the `wgpu-core` no-std combination |
| `pollster` | Blocks on wgpu futures | Uses std | Small; replace with a small hand-written `block_on` |
| `image` 0.25 | JPEG/GIF/WebP/BMP decode | Uses std | Larger; replace with pure-Rust no-std decoders (PNG decode and encode already go through the pure-Rust `rusty_png`) |
| `freetype-rs` + C FreeType | Glyph rasterization | Rust wrapper and C library rely on newlib | Larger; use a pure-Rust rasterizer or keep a C bridge |
| `fontdb` 0.24 | Font enumeration/matching | Source depends on std (`std`/`fs` features) | Medium; the project already uses `ttf-parser` (no-std), so replace with a lightweight font index |
| `ttf-parser` | Font parsing/metrics | Already supports no-std | No action |
| `hound`, `lewton`, `opus-pure` | WAV/Vorbis/Opus decoding | All currently depend on std (`Cursor`, `io::Read`, etc.) | Medium; WAV can be hand-written; Vorbis/Opus need forks for no-std or replacements |
| `flate2` / C zlib | YPF decompression (`yu-vfs`), save blocks and YCG (`yu-format`) | Can use C FFI or a no-std backend | Small to medium; both crates use `flate2` with the C `zlib` backend |
| `time` 0.3 | Local time in `host_clock::local_now` | `local-offset` feature requires std/libc | Small; use newlib `localtime_r` or nx RTC/settings services |
| `parking_lot` | Locks inside the first-party HAL | Depends on std | Small; replace with `nx::sync`, `spin`, or a `lock_api` implementation |
| `log`, `sha1`, `sha2`, `memchr`, `bytemuck`, `hashbrown`, `smallvec` | General-purpose libraries | All have no-std/alloc support | Small |

## 3. Evaluation of the aarch64-switch-rs Stack

This assessment fetched and inspected the actual sources of `nx` (tag `0.6.0`), `cargo-nx`, `examples`, and `setup-guide`.

### 3.1 What It Provides (Positives)

- **Runtime entry**: `nx::rrt0`, `mod0.s`, and `rrt0.s`, supporting NRO (HBL) and NSO startup, plus weak hooks for custom entry, version initialization, and module name.
- **Heap allocator**: Global `linked_list_allocator::LockedHeap`, acquiring memory through `svcSetHeapSize`, with a customizable `initialize_heap`.
- **Threads**: `thread::Builder`, `spawn`, `JoinHandle`, `scope`, `park/unpark`, `sleep/yield`, built on Horizon kernel threads and futexes.
- **Synchronization**: `Mutex`, `RwLock`, futex wait queues, built on `lock_api` and atomics.
- **Panic/diagnostics**: `simple_panic_handler`, leveled `abort`, and `LmLogger`/`SvcOutputLogger`/file logging.
- **Service IPC**: Pure-Rust CMIF/hipc implementation covering client definitions for `fsp-srv`, `hid`, `applet`, `nv`, `vi`, `audout:u`, and others.
- **Input**: `nx::input::Context` reads HID shared memory directly and exposes buttons, sticks, touch, and keyboard state, covering most of what the SDL2 Switch port does today for controllers and touch.
- **Filesystem**: `nx::fs` mounts the SD card over fsp IPC and provides open/read/write/directory traversal/create/delete/rename using an `embedded-io`-style API.
- **GPU base layer**: `nx::gpu` provides vi/nv services, binder, graphic buffers, `Surface`, and `CanvasManager`/`BufferedCanvas` (a CPU-written framebuffer 2D canvas).
- **Randomness**: `nx::rand` backed by the `spl` CSRNG service.

### 3.2 Gaps and Risks for This Project

| Gap | Impact | Details |
| --- | --- | --- |
| **No deko3d / wgpu backend** | Highest risk | The `nx` README TODO explicitly says "Actual hw-rendering? (maybe as a separate lib like deko3d)". `gpu::canvas` is 2D framebuffer drawing, not deko3d command queues, pipelines, or shader resources. The game renderer must stay on deko3d + wgpu-hal, otherwise the renderer has to be rewritten or downgraded to software rendering. |
| **Unproven coexistence with libnx/SDL2/deko3d** | High | deko3d and the current C dependencies are built around libnx/newlib. `nx` has its own `rrt0`, IPC service state, allocator, and thread implementation. Linking libnx and nx together may cause startup/service/symbol conflicts and needs a dedicated proof of concept. |
| **Audio is low-level IPC only** | Medium-high | `nx::service::audio` only defines raw `IAudioOutManagerClient`/`IAudioOut` traits and commands such as `append_buffer`, `register_buffer_event`, and `get_released_buffers`. There is no ring buffer, mixing thread, or event-wait wrapper. This must be implemented and tested for latency/underruns. |
| **Filesystem API is not `std::fs`** | Medium | Paths are `&str` with `mount:/path`; there is no `Path/PathBuf` and no `std::io::Read/Seek`. The 300+ path/file operations across `yu-engine`/`yu-vfs`/`yu-save` must move to a new `BytePath`/VFS trait. |
| **No ready-made SaveData mount wrapper** | Medium | System SaveData mount/create/commit must be implemented over fsp IPC, or kept behind a small C/libnx bridge. The `nx` README still lists unfinished fs services. |
| **Incomplete synchronization/communication primitives** | Medium | `nx::sync` has only Mutex/RwLock, with no `Condvar` or `mpsc` channels. The log writer thread, asset prefetch, and parallel texture decoding all rely on channels and need custom implementations or a different concurrency model. |
| **Time/local timezone** | Small to medium | Only `svc::get_system_tick` is provided; there is no `SystemTime`/`Instant`/local timezone wrapper. Tick, RTC, and timezone handling must be built separately. |
| **Nightly features and API churn** | Medium | `nx` uses unstable features such as `allocator_api`, `linkage`, `get_mut_unchecked`, and `try_blocks` (under applet/gpu features); the repo does not pin a nightly. Compatibility with the project's `nightly-2026-11-25` needs verification, and both the `nx` commit and nightly must be pinned long-term. |
| **Different packaging flow** | Low to medium | `cargo-nx` 0.2.0 supports NRO/NSP metadata and linkle packaging, while the project currently uses hacbrewpack to build a full NSP with a control NCA and romfs. Whether hacbrewpack can consume the nx-produced ELF or the packaging pipeline should move to cargo-nx needs separate validation. |
| **Maturity** | Medium | `nx` is about 143 source files and 1.3 MB of code, still 0.x with a smaller community. It is usable as a foundation library, but critical game-runtime paths need project-owned fallbacks. |

### 3.3 Conclusion on the Stack

`aarch64-switch-rs` **is sufficient as the skeleton of a pure-Rust no-std runtime**. For a small 2D framebuffer homebrew tool, migration would be fairly smooth. This project is different: it is a heavy game runtime built around **deko3d + wgpu-hal + FreeType/SDL2 + multi-threaded asset pipelines**, and `nx` does not currently cover the critical 3D rendering interop layer. "Adopting nx" is therefore not a simple replacement.

## 4. Three Viable Routes

### Route A: Keep the current `std` + libc patch (baseline)

- Effort: about 0; the patch is only 300 lines, rebased per the docs when upgrading rust-libc.
- Pros: Keeps the working renderer, audio, input, saves, and tests; performance and behavior are already tuned; mature SDK/toolchain.
- Cons: The rust-libc ABI patch must track nightly; depends on the newlib `std` runtime (TLS, threads, panic, filesystem path abstractions); larger binary and abstraction overhead.
- Best for: the default choice when there is no hard "zero std" requirement.

### Route B1: Full no-std + aarch64-switch-rs `nx` (pure-Rust runtime)

- Preconditions: Conversion of all runtime crates (`yu-host`, `yu-engine`, `yu-render`, `yu-sound`, `yu-font`, `yu-vfs`, `yu-save`, `yu-diag`, etc.), replacement or forking of all std-dependent third-party crates, and solving the deko3d integration problem.
- Biggest risk: coexisting with deko3d/libnx under `nx`, or porting deko3d onto `nx`'s nv/vi services. The latter is not a small project, since deko3d is a C library whose internals depend on libnx's NV service/window machinery.
- Audio, save data, time, and thread messaging all need to be filled in; there are no ready-made solutions in several places.
- Verdict: **Technically feasible and architecturally pure, but a 2–4 month refactor at the current code size; not suitable for a direct switch.**

### Route B2: Full no-std + keep the libnx/newlib C runtime stack (hybrid FFI route)

Idea: the final Rust binary is `#![no_std]` + `alloc`, without `std` or the `rust-libc` crate, but still starts through devkitA64 newlib + libnx and calls a small number of hand-written C ABI declarations or a small C shim:

- Allocator: implement `GlobalAlloc` on `malloc/free/memalign`, or manage a heap from `svcSetHeapSize`.
- Threads/sync: call pthread/newlib directly (reusing the existing TPIDR0 wrapper in `yu-platform::horizon`) or libnx `threadCreate`; use futex/atomics for Mutex.
- Files/time: call newlib POSIX `fopen/opendir/stat/clock_gettime`, or keep the existing C shim; no Rust `std::fs`/`std::path`.
- Rendering/fonts/images/audio: **keep** deko3d, the SDL2 layer, zlib, and FreeType without porting them to `nx`.
- Rust-side work: convert all crates to `no_std + alloc`, eliminate `std::thread/fs/path/time/env/io/sync`, and add small wrappers for threads, channels, time, and files.

Pros:

- Removes `std` and the rust-libc patch, satisfying the no-std goal.
- Avoids the biggest risks of B1: nx/deko3d incompatibility, replacing the entire C stack, and rewriting audio/save services.
- Keeps the already-validated rendering and input/audio paths; migration can proceed crate by crate with compile verification.

Cons:

- Still links the newlib C runtime. It is not "pure Rust with zero C"; it is "no std/libc crate on the Rust side".
- Still requires converting all std usage and third-party std crates (`image`, `fontdb`, `freetype-rs`, `hound`, `lewton`, `opus-pure`, etc.); most of this overlaps with B1.
- Requires hand-written POSIX/C FFI with some long-term maintenance cost, though bounded.

### Route Comparison

| Dimension | A: current std+patch | B1: nx pure-Rust no-std | B2: no-std + libnx/newlib FFI |
| --- | --- | --- | --- |
| Initial effort | 0 | 10–18 person-weeks | 8–14 person-weeks |
| Eliminates rust-libc patch | No | Yes | Yes |
| Eliminates newlib/libc C dependency | No | Yes | No (may keep C libraries) |
| Reuses current deko3d/wgpu renderer | Yes | High risk / needs bridge or rewrite | Yes |
| Reuses SDL2/FreeType | Yes | Mostly no; needs pure-Rust replacements | Yes |
| Platform API maturity | High | Low-medium (nx 0.6.0 gaps) | High (libnx/newlib mature) |
| Long-term pure-Rust direction | Poor | Best | Medium |
| Recommendation today | **Default recommendation** | Only with explicit long-term investment | First PoC choice if no-std is mandatory |

**Key judgment**: If the goal is "rewrite the runtime with aarch64-switch-rs for a pure-Rust architecture", accept up front that deko3d/wgpu will decide the project's fate. If the goal is simply "drop the std/libc patch and reduce ABI dependence", B2 is faster and safer; there is no need to give up the working C rendering stack just to remove std.

## 5. Recommended Phased Plan (Validate Feasibility First)

### Phase 0: 1–2 week technical PoC (mandatory gate)

The goal is not a full migration, but validating three decisive questions quickly:

1. **Build-chain PoC**: build and boot a minimal hello-world NSP with `aarch64-switch-rs/nx` + `cargo-nx` (or a custom target) on the project's pinned nightly, confirming rrt0/NSP installation and startup.
2. **Rendering interop PoC**:
   - B1: a minimal `no_std` program using both `nx` and deko3d, creating an `nwindowGetDefault` swapchain and clearing/drawing a triangle; verify there are no startup/service/link conflicts.
   - B2: a minimal `no_std` program using the existing libnx/newlib + deko3d, confirming `#![no_main]`/C `main`, `#[panic_handler]`, `GlobalAlloc`, and pthread wrapping work.
3. **Runtime capability PoC**: nx `input::Context` reading Joy-Con/touch; `audout:u` playing 100 ms of PCM; SD card mount read/write; System SaveData mount or libnx fallback; time from `svcGetSystemTick`/RTC.

Gate decision:
- If B1 cannot present frames reliably with nx + deko3d, drop the pure-nx plan and use B2 or stay on A.
- If B2 PoC passes, proceed in phases; if even B2 thread/TLS/panic stability cannot be proven, stay on A.

### Phase 1: Painless de-std of pure logic crates (~2–3 weeks)

Convert the easiest, highest-impact logic crates to `#![cfg_attr(no_std, no_std)]` + `alloc` style while keeping a host `std` feature to run all tests:

- `yu-vm`, `yu-gfx`, `yu-format`: replace `std::collections`/`OnceLock`/prelude imports with `alloc`/`hashbrown`/hand-written OnceLock or `spin`.
- `yu-vfs`/`yu-save`: abstract a `BytePath`/`FileSystem` trait independent of `std::fs` (`SaveFs` is already a good start), with std implementations for host and nx/newlib implementations for Switch.
- `yu-sound`: hand-write a WAV parser; evaluate forks or replacements for Vorbis/Opus.
- `yu-font`: replace `fontdb` with the existing `ttf-parser`; keep FreeType rasterization behind a C bridge or find a pure-Rust rasterizer.
- Route all floating-point math through `libm` or C libm FFI; define unified hooks for no-std panic and alloc errors.

Acceptance: all host `cargo test` suites stay green, and each crate compiles under `no_std + alloc` (not necessarily linked into the final binary yet).

### Phase 2: Platform layer and engine core adaptation (~3–5 weeks)

- Create/extend `yu-platform` as the single platform abstraction: threads, synchronization, time, files, randomness, log output, environment/config reads.
- Remove direct `std::fs`/`std::env`/`std::thread`/`std::time` dependencies from `yu-engine`/`yu-render`, switching to the platform layer.
- Convert the prefetch thread, parallel texture decode, sound prewarm, and audio mixer thread to platform threads/channels; decide on an equivalent of `std::thread::scope`.
- Clean up `OnceLock`/`LazyLock` initialization paths to avoid first-frame allocation races.
- Testing: keep host std tests and add no-std target compile checks (`cargo check --target ...`).

### Phase 3: Rendering stack and host runtime (~3–5 weeks)

- `wgpu`: switch to `default-features = false` with only the required features; verify the no-std `wgpu-core`/`wgpu-hal` combination with the first-party deko3d HAL; replace `pollster` with a small block_on.
- `yu-backend-deko3d`: move std containers to `alloc`, replace `parking_lot` with platform locks, move shader manifest/read to the platform file API; keep the deko3d FFI.
- `yu-host`: replace `main`/startup, the SDL2 layer, error reporting, audio/input, and save mounting; on B2 only a thin C bridge is needed for existing SDL/deko3d.
- Packaging: verify ELF→NSO/NSP, romfs/control, and save permissions match the current output.

### Phase 4: Integration, performance, and stability regression (~2–4 weeks)

- Full flow: boot, opening movie, audio latency, save migration, touch/pointer, long-run memory stability.
- Compare frame rate, memory use, startup time, and binary size against the current std build.
- Remove temporary bridges, pin the toolchain and `nx` version, and update docs/build scripts.

## 6. Main Risks and Mitigations

| Risk | Severity | Mitigation |
| --- | --- | --- |
| `nx` conflicts with deko3d/libnx startup or services | High | Validate with a minimal sample in Phase 0; if unsolvable, switch to B2 or stay on A |
| `wgpu 31` cannot use a custom HAL after disabling std features | Medium-high | PoC with standalone `cargo check` + on-device test; file wgpu issues/patches if needed, or evaluate a direct deko3d layer |
| FreeType/SDL2 blocked by the no-std toolchain | Medium-high | B2 keeps newlib C calls; B1 needs pure-Rust replacements and glyph parity checks |
| Behavior/performance regressions from replacing `image`/Vorbis/Opus | Medium | Keep decode regression fixtures; compare features first; fork minimal no-std support only when needed |
| Thread/TLS/panic/allocator crashes on Horizon | Medium-high | Reuse the proven TPIDR0 wrapper in `yu-platform::horizon` or nx threads; stress-test in Phase 0; keep `error.txt` diagnostics |
| Nightly/`nx` API churn | Medium | Pin toolchain and nx commit; validate inside CI/Docker; do not depend on "latest nightly" |
| Underestimated effort | Medium | Let the Phase 0 gate decide whether to continue; merge crate by crate instead of long-lived branches |

## 7. Final Recommendation

1. **It is not that "no-std is impossible"**: `aarch64-switch-rs` has already proven that a pure-Rust `no_std + alloc` runtime runs on Horizon; rrt0, heap, threads, sync, input, FS, and IPC all have existing foundations.
2. **For this project today, a full switch to nx no-std is neither cheap nor low-risk**: the core blocker is not Rust syntax conversion, but the **deko3d/wgpu rendering stack, the SDL2/FreeType C dependencies, and audio/save service wrappers**.
3. If proceeding toward no-std, the recommended order is:
   - Run the **Phase 0 PoC** to validate both B1 (nx + deko3d) and B2 (no-std + libnx/newlib FFI).
   - If the goal is to drop `std` quickly while keeping the existing rendering/audio assets, **B2 is more realistic**.
   - If the goal is a long-term pure-Rust ecosystem and you are willing to fill the gaps in `nx`'s GPU/audio/save support, then take **B1** and budget 10–18 person-weeks.
   - If the only motivation is avoiding libc patch maintenance, **A (current std + 300-line patch)** delivers the highest return.
