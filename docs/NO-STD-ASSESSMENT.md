# Assessment: Removing `std` and Building a Runtime on libnx / aarch64-switch-rs

Assessment date: 2026-12-16 (baseline paths, platform responsibilities, and counts refreshed against the
current workspace on 2026-12-21; `no_std` recommendation unchanged).

## 1. Conclusion

**`no_std` on Switch is technically feasible, but removing `std` from this engine's Switch runtime is a
medium-to-high-effort platform rewrite, not a small cleanup.** Recommended default: keep the current
`std` + `libc` fork setup ([PATCHES-libc.md](PATCHES-libc.md)). If a zero-`std` requirement becomes
mandatory, start with a 1–2 week proof of concept for Route B2 (§4) before touching production crates.

| Question | Answer |
| --- | --- |
| Can a `#![no_std]` + `alloc` Rust program run on Switch? | Yes. `aarch64-switch-rs/nx` 0.6.0 provides a working pure-Rust userland runtime (`rrt0` startup, heap, threads, sync, HID input, filesystem, service IPC). |
| Does converting only some crates to `no_std` remove the `libc` patch? | No. The patch is required whenever the final binary links `std` (built via `-Zbuild-std` against devkitA64 newlib). It is only removable if the final binary links no `std`. |
| Can `nx` directly replace the current platform runtime? | Conditionally and at high risk. `nx` supplies a CPU framebuffer canvas (`nx::gpu` `CanvasManager`/`BufferedCanvas`) and raw service IPC, but no deko3d/wgpu backend, no high-level audio mixer wrapper, and no ready-made system SaveData mount wrapper. |
| Expected full-conversion cost | Roughly 10–18 person-weeks (2–4 months full-time) for Route B1 (pure `nx`), or 8–14 person-weeks for Route B2 (`no_std` over libnx/newlib FFI), after a 1–2 week PoC. Poor return if the only goal is dropping the small `libc` ABI patch. |

## 2. Current baseline and `std` footprint

The Switch target today is:

- Custom target `switch/aarch64-nintendo-switch-newlib.json`, linked against devkitA64 newlib, libnx,
  deko3d, zlib, and static `switch-sdl2`.
- `nightly-2026-11-25` with `-Zbuild-std=std,panic_abort` and the `syhily/rust-libc` `switch` branch.
- Platform glue lives in `switch/src/horizon/` and `crates/yu-save/src/horizon.rs` (`romfs.rs` `RomFs`, `crates/yu-save/src/horizon.rs` `SystemSave` and
  `commit_save_device`, `src/random.rs` `getrandom` custom backends, `src/sysconf.rs`,
  `src/exception.rs` `install_exception_handler` and fault/abort wrappers, `src/pad.rs` / `src/touch.rs`
  `InputDevices` controller/touch/`appletMainLoop` polling, and `src/thread.rs` the `__wrap_pthread_create`
  / `__real_pthread_create` wrapper, `tpidr_el0` thread-pointer trampoline, and applet exit hook via
  `libnx`/`libc` FFI). The `horizon` module is gated on `target_os = "horizon"` and uses only `getrandom`
  0.2/0.3 and `libc` (under `target_os = "horizon"`). SDL2 (`sdl2` 0.39, a dependency of the `switch/` package)
  is used for `AudioQueue` audio output only (`switch/src/audio/output.rs`), initialized in
  `switch/src/display.rs`; gamepad and touch input do not use SDL2. There are no project-owned `.c`
  sources in `crates/` or `switch/`.
- Rendering uses `wgpu` 31 and `naga` 31. On Horizon, `switch/` passes a deko3d `wgpu::Instance` (the
  first-party `wgpu-hal` 31 backend module `switch::deko3d` on deko3d, with `default-features = false`
  for `wgpu-hal`/`wgpu-types`) and constructs its `wgpu::Instance` via `deko3d::into_wgpu_instance` in
  `switch/src/gpu.rs`; `pollster` 0.4 blocks on wgpu futures. `yu-shader` builds
  GLSL with `naga` (`glsl-out` in `switch/Cargo.toml`), and runtime pipeline stages load precompiled DKSH
  from `romfs:/shaders/`. (`wgpu` itself currently uses workspace default features.)

Across `crates/*/src/` there are 1,685 literal `std::` occurrences (1,379 when excluding the host-only
`yu-translate` and `yu-devtools` crates, which can keep `std` on desktop; note the `aot.rs` and
`aot_fixture.rs` bin targets under `yu-vm/src/bin/` also use `std::env`/`std::fs`/`std::path`). Switch host
entry (`main.rs`), panic reporting (`lib.rs` `report_error` / `main.rs` panic hook), `app` loop, `display`,
`input`, `presenter`, and `deko3d` under `switch/src/` likewise use `std` (strings, `Arc`, `Mutex`,
`std::fs`, `std::time`, etc.). Runtime `std` capabilities that would need replacing on Switch:

| Capability | Typical locations | Runtime use |
| --- | --- | --- |
| `std::thread` / `scope` | `switch/src/audio.rs`, `switch/src/audio/output.rs`, `crates/yu-engine/src/engine.rs`, `crates/yu-render/src/core/texture/preload.rs` | Audio mixer/output thread, sound prewarm, parallel preload decode |
| `std::sync` | All runtime crates | `Arc`, `Mutex`, `OnceLock`, `LazyLock`, atomics, channels (`std::sync::mpsc` in `yu-shader/src/uam.rs` is compile-time only) |
| `std::fs` / `std::path` | `crates/yu-engine/src/project.rs`, `patch.rs`, `keys.rs`, `uif.rs`, `switch/src/lib.rs`, `switch/src/app.rs`, `crates/yu-render/src/wgpu/device.rs`, `yu-vfs`, `yu-save` | Directory scanning, patches, save I/O, asset reads, font and `error.txt` file output |
| `std::time` | `yu-engine`, `yu-render`, `yu-host`, `yu-sound` | `Instant` frame timing/profiling, audio pacing |
| `std::env` / `std::io` | `yu-engine` (`engine/options/trace.rs`, `host_paths.rs`, `engine/startup/renderer_init.rs`), `yu-gfx/src/host.rs`, `yu-vm/src/vm/hosts.rs` | Debug and trace switches (`EUPHORIA_COMMAND_TRACE`, `EUPHORIA_FIXED_HOST_PATHS`, `EUPHORIA_FONT_FAMILIES`, etc.), logging output |
| Floating-point math | `yu-gfx`, `yu-vm`, `yu-model`, `yu-engine`, `yu-render` | ~159 `.sqrt/.sin/.cos/.round/.floor(...)` calls across `crates/*/src` (some math uses inherent `f64` methods that need `libm` on `no_std`); needs `libm` or C libm FFI |
| Hash maps/sets | `yu-gfx`, `yu-vm`, `yu-render`, `yu-model`, `yu-format` | Uses `std` collections plus `rustc-hash` (`FxHashMap`/`FxHashSet`); move to `hashbrown` + `alloc` |

Third-party `std` dependencies on Switch:

| Dependency | Where used | `no_std` status | Work required |
| --- | --- | --- | --- |
| `wgpu` 31 / `wgpu-hal` 31 / `naga` 31 | GPU abstraction, GLSL generation, `switch::deko3d` HAL | Crates are `#![no_std]`-capable in upstream builds; `yu-render` enables `backend-wgpu` (pulling `wgpu`, `naga` `wgsl-in`, `pollster`, `bytemuck`) and `switch/` uses `naga` `glsl-out` | Disable default `std`/desktop features, verify `wgpu-core`/`wgpu-hal` `no_std` combination with the deko3d HAL and `yu-shader`'s `naga` GLSL output |
| `pollster` 0.4 | Blocking wgpu futures in `yu-render` (`device/context.rs`, `device.rs`, `exact_compose.rs`, `text_gpu.rs`) | Uses `std` | Small: write a small `block_on` |
| `image` 0.25 (`bmp`, `gif`, `jpeg`, `webp`) and `rusty_png` 0.3 | Image decoding in `yu-render`; `rusty_png` is also a `build-dependency` of `switch/` (`switch/build.rs` pointer baking) and a normal dependency of `yu-render` | Uses `std` (host `build-dependency` can keep `std`) | Medium–large: pure-Rust `no_std` decoders or keep behind an FFI boundary |
| `freetype-rs` 0.38 + C FreeType, `fontdb` 0.24 | Font loading and rasterization in `yu-font` (`fontdb` is a direct dependency of `yu-font` only (`yu-engine` reaches it via `yu-font`; the name only appears in `yu-engine` log strings)) | `fontdb` uses `std`/`fs`; FreeType is a C library | Medium–large: pure-Rust rasterizer or keep FreeType behind FFI; replace `fontdb` with `ttf-parser` index (`ttf-parser` already supports `no_std`) |
| `hound`, `lewton`, `opus-pure` | WAV / Vorbis / Opus decoding in `yu-sound` | Use `std::io` | Medium: hand-write WAV; fork or replace Vorbis/Opus for `no_std` |
| `southstar-codecs` (manifest `1.0.5`, locked `1.0.12` in root `Cargo.lock` and `1.0.13` in `switch/Cargo.lock`; `plmpeg`) | PLM video decoding in `crates/yu-engine/src/movie/plm.rs` and `crates/yu-engine/src/movie/plm/decode.rs` | Uses `std` | Medium: fork or FFI boundary |
| `flate2` (C zlib) | YPF decompression (`yu-vfs`), save blocks and YCG (`yu-format`) | Needs C FFI or `no_std` backend | Small–medium: C zlib FFI works in B2; `miniz_oxide` backend in B1 |
| `time` 0.3 (`local-offset`) | `crates/yu-engine/src/host_clock.rs` and `crates/yu-vm/src/sysvar/time.rs` local clock fields | Local offset feature needs `std`/libc | Small: newlib `localtime_r` or Horizon RTC/settings services |
| `parking_lot` | Locks inside `switch::deko3d` | Depends on `std` | Small: platform locks or `spin`/`lock_api` |
| `log`, `sha2` (replacing the removed `sha1`), `memchr`, `bytemuck`, `rustc-hash`, `arrayvec`, `smallvec` | General utilities | Mostly support `no_std`/`alloc` with feature flags (`rustc-hash` needs its `std` default disabled) | Small: feature selection (`sha2`/`sha2::Sha256` is also used for DKSH keys in `yu-shader`) |

## 3. `aarch64-switch-rs` (`nx` 0.6.0) assessment

Inspected sources: `nx` tag `0.6.0`, `cargo-nx` 0.2.0, `examples`, and `setup-guide`.

**What `nx` provides:**

- Startup (`nx::rrt0`, `mod0.s`, `rrt0.s`) for NRO/NSO, with hooks for custom entry and module name.
- Heap allocator over `svcSetHeapSize` (`linked_list_allocator::LockedHeap`, customizable init).
- Kernel-backed threads (`thread::Builder`, `spawn`, `JoinHandle`, `scope`, park/unpark, sleep/yield)
  and futex-based `Mutex`/`RwLock` on `lock_api`.
- Panic handler and loggers (`simple_panic_handler`, `LmLogger`, `SvcOutputLogger`, file logging).
- Pure-Rust CMIF/hipc clients for `fsp-srv`, `hid`, `applet`, `nv`, `vi`, `audout:u`, etc.
- `nx::input::Context` reading HID shared memory directly (buttons, sticks, touch).
- `nx::fs` SD-card filesystem over `fsp` IPC (`&str` `mount:/path` paths, `embedded-io` traits).
- `nx::gpu` vi/nv services, binder, graphic buffers, `Surface`, and CPU-written 2D canvas.
- `nx::rand` over the `spl` CSRNG service.

**Gaps for this engine:**

| Gap | Impact | Detail |
| --- | --- | --- |
| No deko3d / wgpu backend | Highest risk | `nx::gpu` is a CPU framebuffer 2D canvas, not deko3d command queues, pipelines, or shader resources. The game renderer must keep deko3d + our `wgpu-hal` backend or be rewritten. |
| Unproven coexistence with libnx / SDL2 / deko3d | High | `nx` has its own `rrt0`, service state, allocator, and threads, while deko3d and C libraries are built on libnx/newlib. Startup/service/symbol conflicts must be tested in a PoC. |
| Audio is low-level IPC only | Medium–high | `nx::service::audio` exposes raw `IAudioOutManagerClient`/`IAudioOut` calls (`append_buffer`, `get_released_buffers`, `register_buffer_event`) with no ring buffer, mixer thread, or event-wait wrapper. |
| Filesystem API is not `std::fs` | Medium | No `Path`/`PathBuf` or `std::io::{Read, Seek}`; hundreds of path/file call sites in `yu-engine`/`yu-vfs`/`yu-save` would move to a custom path/FS trait. |
| No ready-made SaveData wrapper | Medium | System SaveData mount/create/commit must be implemented over `fsp` IPC or kept via a libnx bridge. |
| Missing sync/channel primitives | Medium | `nx::sync` has `Mutex`/`RwLock` but no `Condvar` or `mpsc`; threads, prefetch, and log writing need custom channels. |
| Time / local timezone | Small–medium | Only `svc::get_system_tick` is provided; `Instant`/`SystemTime`/timezone must be built on tick, RTC, and settings services. |
| Nightly features and churn | Medium | Uses unstable features (`allocator_api`, `linkage`, `get_mut_unchecked`, `try_blocks`) and does not pin a nightly; `nx` commit and Rust nightly must both be pinned and verified together. |
| Packaging differences | Low–medium | `cargo-nx` uses its own NRO/NSP flow, whereas this project stages romfs/control and packages with `hacbrewpack`. Compatibility of `nx`-built ELF with `elf2nso`/`hacbrewpack` must be verified. |

## 4. Candidate routes

- **Route A — keep `std` + `libc` fork (baseline, recommended today)**
  - Cost: ~0. Keeps tuned rendering, audio, input, saves, threading, and tests; mature toolchain.
  - Cost of staying: must track the `libc` patch across nightly bumps (`PATCHES-libc.md`) and keep newlib
    `std` runtime linkage. Effort is one small patch rebase per libc bump, far smaller than a runtime rewrite.
- **Route B1 — full `no_std` + `nx` pure-Rust runtime**
  - Convert all Switch runtime crates (`yu-host`, `yu-engine`, `yu-render`, `yu-sound`, `yu-font`,
    `yu-vfs`, `yu-save`, `yu-diag`) to `no_std` + `alloc`, replace or fork all `std` dependencies, and
    solve either `nx`/libnx coexistence with deko3d or porting deko3d onto `nx` nv/vi services.
  - Eliminates both `std` and the `libc` crate. Est. 10–18 person-weeks. High risk from deko3d coupling.
- **Route B2 — full `no_std` Rust binary over libnx/newlib FFI (hybrid)**
  - Final Rust binary is `#![no_std]` + `alloc` with `#[no_main]`/C `main` (or libnx CRT entry) and its own
    `#[panic_handler]` and `GlobalAlloc`, **without linking Rust `std` or the `libc` crate**, while still
    linking devkitA64 newlib, libnx, deko3d, FreeType, zlib, and SDL2.
  - Bridges: allocator over `malloc`/`free`/`memalign` or `svcSetHeapSize`; threads via pthread/libnx
    (reusing the thread-pointer logic in `switch/src/horizon/thread.rs`) and futex/atomics for Mutex;
    files/time via narrow C ABI wrappers over newlib POSIX calls.
  - Eliminates Rust `std` and the `libc` crate, avoids the biggest B1 risks (nx/deko3d conflict, replacing
    C rendering/fonts/audio stack), and allows crate-by-crate migration. Est. 8–14 person-weeks.
  - Trade-off: still links C newlib/libnx (it is "no Rust std", not "zero C"); still needs most of the
    crate/`std`-dependency conversion shared with B1 plus maintained C ABI declarations.

| Dimension | A: `std` + patch | B1: pure `nx` `no_std` | B2: `no_std` + newlib FFI |
| --- | --- | --- | --- |
| Estimated effort | ~0 | 10–18 person-weeks | 8–14 person-weeks |
| Removes `libc` crate patch | No | Yes | Yes |
| Removes C newlib dependency | No | Yes | No |
| Reuses deko3d / wgpu renderer | Yes | High risk / needs bridge | Yes |
| Reuses SDL2 audio / FreeType | Yes | Mostly no (SDL2 audio only; input already via `switch/src/horizon`/libnx) | Yes |
| Platform API maturity | High | Low–medium (`nx` 0.6.0 gaps) | High (mature C SDK) |
| Recommendation | **Default** | Only for explicit pure-Rust investment | First choice if `no_std` is mandatory |

## 5. Phased plan if `no_std` is pursued

1. **Phase 0 — 1–2 week PoC (mandatory gate)**
   - Build and boot a minimal NSP from `no_std` code on the pinned nightly; verify ELF→NSO/NSP packaging
     and entry/exit hooks.
   - B1 PoC: link `nx` and deko3d in one binary, create the default `nwindow` surface, and present frames
     without startup/service conflicts.
   - B2 PoC: `#![no_std]` binary over newlib/libnx with `GlobalAlloc`, panic handler, and pthread TLS
     (thread pointer set via `msr tpidr_el0`) spawning and joining threads.
   - Platform primitives PoC: Joy-Con/touch input, 100 ms PCM playback via `audout:u`, SD read/write, and
     system SaveData mount/create/commit.
   - Gate: if B1 cannot present reliably, drop B1; if B2 thread/TLS/panic stability fails, stay on A.
2. **Phase 1 — `no_std` logic crates (2–3 weeks)**
   - Gate pure-logic crates with `#![cfg_attr(no_std, no_std)]` + `extern crate alloc`, keeping host `std`
     tests green: `yu-vm`, `yu-gfx`, `yu-format`, `yu-model`.
   - Abstract a `FileSystem`/byte-path trait for `yu-vfs` and `yu-save` (`yu-save`'s `SaveFs` is already a
     partial seam).
   - Abstract font/image/audio decoders; route float math through `libm`.
3. **Phase 2 — platform layer and engine core (3–5 weeks)**
   - Extend `switch/src/horizon` (currently Horizon OS/FFI bindings only, `#![cfg(target_os = "horizon")]`) to
     also own threads, channels, mutexes/condvars, time, and config/env switches (`random`/`sysconf` are
     already there); remove direct `std::thread`/`std::fs`/`std::time` from `yu-engine` and `yu-render`.
   - Migrate prefetch, parallel decode, prewarm, and audio mixer threads. Verify `no_std` target builds
     with `cargo check` in CI/container alongside host `std` tests.
4. **Phase 3 — rendering stack and host entry (3–5 weeks)**
   - Reconfigure `wgpu` without default `std` features; verify `wgpu-core`/`wgpu-hal` with the deko3d HAL;
     replace `pollster`. Replace `parking_lot` in `switch::deko3d`.
   - Replace Switch entry (`switch/src/main.rs`), panic/exception reporting (`switch/src/main.rs`,
     `switch/src/horizon/exception.rs`), SDL2 audio wiring (`switch/src/audio/`), and input/display
     (`switch/src/display.rs`, `switch/src/horizon/pad.rs`/`touch.rs`) with `no_std` equivalents, and adapt
     SaveData mounting (`crates/yu-save/src/horizon.rs`). Remaining shared host helpers in `yu-host` (`create.rs`,
     `cursor.rs`, `cursor_sync.rs`, `emergency.rs`, `input.rs`, `pointer.rs`, `viewport.rs`) also use `std`
     and must be ported or gated.
   - Verify ELF→NSO/NSP, RomFS, NPDM permissions, and system SaveData mount match current output.
5. **Phase 4 — integration and regression (2–4 weeks)**
   - Full-flow checks on Switch (boot, movie, audio underruns, save/load compatibility, pointer, sleep/wake,
     memory soak) and performance/binary-size comparison against the `std` build.
   - Pin `nx` commit (if used) and Rust nightly; remove temporary bridges; update `BUILD.md` and
     `PATCHES-libc.md`.

## 6. Main risks and mitigations

| Risk | Severity | Mitigation |
| --- | --- | --- |
| `nx` conflicts with deko3d/libnx startup or services | High | Phase 0 gate before any production migration; fall back to B2 or A |
| `wgpu` 31 with default features disabled breaks custom HAL integration | Medium–high | Standalone `cargo check` + on-device triangle PoC early; carry minimal patches or evaluate direct deko3d wrapper |
| Thread/TLS/panic/allocator crashes on Horizon | Medium–high | Reuse proven thread-pointer trampoline (`switch/src/horizon/thread.rs`); stress-test in Phase 0; preserve `error.txt` panic reporting |
| FreeType / SDL2 / audio decoder behavior or performance changes after replacement | Medium–high | Keep C libraries via FFI in B2; for B1 replacements, gate on decode/render fixture comparisons |
| Underestimated scope (`std::fs`/`Path` and channel blast radius) | Medium | `BytePath`/FS trait first, crate-by-crate merge, Phase 0 gate controls go/no-go |
| Nightly / `nx` API churn | Medium | Pin toolchain and `nx` commit in Docker/CI; never track floating `main` |
