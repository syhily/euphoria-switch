# Assessment: Removing `std` and Building a Runtime on libnx / aarch64-switch-rs

Assessment date: 2026-12-16, refreshed 2026-12-24. Scope and estimates below used the then-existing Switch
software variant as baseline (that variant and `DkPresenter` were removed on 2026-12-29 once unified GPU
rendering was verified on hardware). Current Switch builds only the GPU path with wgpu, Naga, pollster,
`yu-shader`, `WindowPresenter` and the `switch/src/deko3d/` HAL. See [BUILD.md](BUILD.md#gpu-rendering-and-presentation).

## 1. Conclusion

**`no_std` on Switch is technically feasible, but removing `std` from this engine's Switch runtime is a
medium-to-high-effort platform rewrite, not a small cleanup.** Keep the current `std` + `libc` fork setup
([PATCHES-libc.md](PATCHES-libc.md)) by default. If `no_std` becomes mandatory, run a 1–2 week Route B2
PoC (§4) before touching production crates.

| Question | Answer |
| --- | --- |
| Can `#![no_std]` + `alloc` Rust run on Switch? | Yes. `aarch64-switch-rs/nx` 0.6.0 provides a pure-Rust userland runtime (`rrt0` startup, heap, threads, sync, HID input, filesystem, service IPC). |
| Does partial `no_std` conversion remove the `libc` patch? | No. The patch is required whenever the final binary links `std` (`-Zbuild-std` on devkitA64 newlib); it is removable only if the final binary links no Rust `std`. |
| Can `nx` directly replace the platform runtime? | Only at high risk. `nx` gives a CPU framebuffer (`nx::gpu` `CanvasManager`/`BufferedCanvas`) and raw service IPC, but no deko3d/wgpu backend, no high-level audio mixer wrapper, and no ready-made SaveData wrapper. |
| Full-conversion cost estimate | ~10–18 person-weeks for Route B1 (pure `nx`), or 8–14 person-weeks for Route B2 (`no_std` over libnx/newlib FFI), after a 1–2 week PoC. Poor return if the goal is only dropping the `libc` patch. |

## 2. Software baseline and `std` footprint

The historical software-only Switch variant used for this estimate (no longer a build target):

- Custom target `switch/aarch64-nintendo-switch-newlib.json` linked against devkitA64 newlib, libnx, deko3d,
  and zlib; `nightly-2026-11-25` with `-Zbuild-std=std,panic_abort` and `syhily/rust-libc` branch `switch`.
- Rendering uses CPU `SoftRenderer` in this variant. Presentation goes through
  `switch/src/dk_present/` (`libdeko3d.a` FFI, `uam`-compiled DKSH present shaders
  embedded via `include_bytes!`). Audio uses libnx `audout` directly (`switch/src/audio/output.rs`,
  `audio/queue.rs`); input uses libnx directly. There are no project-owned `.c` sources in `crates/` or `switch/`.
- Platform glue in `switch/src/horizon/` (`romfs.rs` `RomFs`; `random.rs` custom `getrandom` 0.2/0.3 and
  `getrandom` libc symbol; `sysconf.rs`; `exception.rs` panic/exception wrappers; `pad.rs`/`touch.rs`
  `InputDevices`; `thread.rs` `__wrap_pthread_create`/`__real_pthread_create` wrapper, `tpidr_el0`
  trampoline, applet exit hook; `focus/`, `swkbd.rs`, `swkbd_abi.rs`), plus `crates/yu-save/src/horizon.rs`
  (`SystemSave`, `commit_save_device`, `#[link(name = "nx")]`, `fsdevMountSaveData`/`fsdevCommitDevice`) and
  `switch/src/dk_present/{gpu,ffi}.rs`. Horizon modules use only `libc` and `getrandom` under
  `target_os = "horizon"` (plus pure logic compiling on host).

`crates/*/src/` contains ~1,433 literal `std::` occurrences (~1,111 excluding `yu-translate`, `yu-devtools`,
and `src/bin/` host tools). Runtime `std` capabilities to replace on Switch (host-only `yu-translate` and
`yu-devtools` and `src/bin/` tools can keep `std`):

| Capability | Typical locations | Runtime use |
| --- | --- | --- |
| `std::thread` / `scope` | `switch/src/audio.rs`, `switch/src/audio/output.rs`, `crates/yu-engine/src/engine.rs` + `engine/sound.rs` (`sound_prewarm`), `crates/yu-render/src/core/texture/{prefetch,preload}.rs` | Audio output thread, sound prewarm, parallel texture prefetch/preload decode |
| `std::sync` | All runtime crates | `Arc`, `Mutex`, `OnceLock`, `LazyLock`, atomics, channels (`yu-shader` `mpsc` is host-only) |
| `std::fs` / `std::path` | `crates/yu-engine/src/project{,/assemble,/sources}.rs`, `engine/boot{,/run}.rs`, `engine/screen.rs`, `subtitles.rs`; `yu-render` `core/png.rs`, `core/texture*`; `yu-vfs`, `yu-save/src/fs.rs` | Directory scanning, save I/O, asset reads, font and `error.txt` output (engine no longer has `patch.rs`/`keys.rs`/`uif.rs`) |
| `std::time` | `yu-engine`, `yu-render`, `yu-host/src/create.rs`, `yu-sound`, `switch/src/app.rs` | `Instant` frame pacing/timing, audio pacing |
| `std::env` / `std::io` | `yu-engine/src/host_paths.rs`, `switch/src/logger.rs` (`EUPHORIA_SWITCH_LOG`), `yu-gfx`/`yu-vm` host paths | Env overrides (`host_paths.rs` helpers) and stderr/file output |
| Float math | `yu-gfx`, `yu-vm`, `yu-model`, `yu-engine`, `yu-render` | `.sqrt/.sin/.cos/.round/.floor(...)` (`core::` lacks them on `no_std`); route through `libm` |
| Hash maps/sets | `yu-gfx`, `yu-vm`, `yu-render`, `yu-model`, `yu-format` | `std` collections plus `rustc-hash` (`FxHashMap`/`FxHashSet`); move to `hashbrown` + `alloc` (`rustc-hash` with `default-features = false`) |

Third-party `std` dependencies on Switch (`switch/` runtime graph only):

| Dependency | Where used | `no_std` status / work required |
| --- | --- | --- |
| `image` 0.25 (`bmp`,`gif`,`jpeg`,`webp`, no default features) and `rusty_png` 0.3 | Image decoding in `yu-render` (`switch/build.rs` also uses `rusty_png` as a host build-dep, which can keep `std`) | Uses `std`. Medium–large: pure-Rust `no_std` decoders or FFI boundary. Current Switch GPU builds also link `wgpu`/`naga`/`pollster`. |
| `freetype-rs` 0.38 + C FreeType, `fontdb` 0.24 (`std`,`fs`), `ttf-parser` 0.25 (`std`) | Font loading/rasterization in `yu-font` | `fontdb` uses `std`/`fs` (replace with `no_std` `ttf-parser` index — `ttf-parser` already a dep); FreeType is C (keep via FFI or pure-Rust rasterizer). Medium–large. |
| `hound` 3, `lewton` 0.10, `opus-pure` 0.2.5 (`default-features = false`) | WAV / Vorbis / Opus in `yu-sound` | Use `std::io`. Medium: hand-write WAV; fork/replace Vorbis/Opus. |
| `southstar-codecs` (`1.0.5` manifest, `default-features = false`; PLM video in `yu-engine/src/movie/plm*.rs`) | PLM video decoding | Check locked features (`std` use in locked version); fork or FFI boundary. Medium. |
| `flate2` (`zlib` feature → C zlib) | YPF decompression (`yu-vfs`), save blocks/YCG (`yu-format`) | Small–medium: C zlib FFI works in B2; `miniz_oxide` backend in B1. |
| `time` 0.3 (`local-offset` feature on `yu-engine`) | Only `yu-engine/src/host_clock.rs` (`OffsetDateTime::now_local` → `HostLocalTime`); `yu-vm` formats time arithmetically in `sysvar/time.rs` without `time` | Small: newlib `localtime_r` or Horizon RTC/settings services. |
| `parking_lot` | Declared in `switch/Cargo.toml` `[dependencies]` and present in `switch/Cargo.lock` (workspace lock; host code / transitive use) | Small: remove unused dep or replace with platform locks / `spin` / `lock_api`. |
| `log` (`std`, `release_max_level_off`), `sha2`, `memchr`, `bytemuck`, `rustc-hash`, `arrayvec` (Switch), `smallvec` | General utilities | Mostly `no_std`/`alloc` with feature flags (`log` `default-features = false`, `rustc-hash` `default-features = false`). Small. |

## 3. `aarch64-switch-rs` (`nx` 0.6.0) assessment

Inspected: `nx` tag `0.6.0`, `cargo-nx` 0.2.0, `examples`, `setup-guide`.

What `nx` provides: NRO/NSO startup (`nx::rrt0`, `mod0.s`, `rrt0.s`); `svcSetHeapSize` allocator
(`linked_list_allocator::LockedHeap`); kernel threads (`thread::{Builder, spawn, JoinHandle, scope}`) and
futex `Mutex`/`RwLock` on `lock_api`; panic handler and loggers (`simple_panic_handler`, `LmLogger`,
`SvcOutputLogger`, file logging); CMIF/hipc clients for `fsp-srv`, `hid`, `applet`, `nv`, `vi`, `audout:u`;
`nx::input::Context` (direct HID shared memory); `nx::fs` SD-card FS over `fsp` IPC (`&str` `mount:/path`,
`embedded-io`); `nx::gpu` vi/nv, binder, graphic buffers, `Surface`, CPU 2D canvas; `nx::rand` (`spl` CSRNG).

Gaps for this engine:

| Gap | Impact | Detail |
| --- | --- | --- |
| No deko3d integration | Highest risk | `nx::gpu` is a CPU canvas, not deko3d command queues/pipelines/shader resources. Switch rendering uses `libdeko3d.a` via the wgpu HAL (`switch/src/deko3d/`), which links libnx/newlib — must bridge or port presentation onto `nx` nv/vi. |
| Unproven libnx/newlib coexistence | High | `nx` has its own `rrt0`, service state, allocator, and threads; deko3d and C libraries sit on libnx/newlib. Startup/service/symbol conflicts need a PoC. |
| Low-level audio IPC only | Medium–high | `nx::service::audio` exposes raw `IAudioOut` calls (`append_buffer`, `get_released_buffers`, `register_buffer_event`) with no queue wrapper or event-wait loop like `switch/src/audio/queue.rs`. |
| Filesystem API is not `std::fs` | Medium | No `Path`/`PathBuf` or `std::io::{Read, Seek}`; `yu-engine`/`yu-vfs`/`yu-save` file call sites must move to a custom FS trait. |
| No ready-made SaveData wrapper | Medium | System SaveData mount/create/commit must be built over `fsp` IPC or kept via libnx FFI. |
| Missing `Condvar` / `mpsc` | Medium | `nx::sync` has `Mutex`/`RwLock` only; prefetch threads and queues need custom channels. |
| Time / timezone | Small–medium | `svc::get_system_tick` only; `Instant` and local time need tick, RTC, and settings services. |
| Nightly features and churn | Medium | Uses unstable features (`allocator_api`, `linkage`, `get_mut_unchecked`, `try_blocks`) without pinning a nightly; pin both `nx` commit and Rust nightly. |
| Packaging flow | Low–medium | `cargo-nx` has its own NRO/NSP flow; compatibility of `nx`-built ELF with this repo's `elf2nso`/`hacbrewpack` staging must be verified. |

## 4. Candidate routes

- **Route A — keep `std` + `libc` fork (baseline, recommended)**
  - Cost ~0 for porting: keeps tuned rendering, audio, input, saves, threading, and tests on mature toolchain.
    Ongoing cost is rebasing one small `libc` patch per nightly/libc bump ([PATCHES-libc.md](PATCHES-libc.md)).
- **Route B1 — full `no_std` + `nx` pure-Rust runtime**
  - Convert all Switch runtime crates (`yu-host`, `yu-engine`, `yu-render`, `yu-sound`, `yu-font`, `yu-vfs`,
    `yu-save`, `yu-diag`, `yu-model`, `yu-format`, `yu-gfx`) to `no_std` + `alloc`, replace/fork `std`
    dependencies, and either solve `nx`/libnx coexistence with deko3d or port presentation off libnx deko3d.
  - Eliminates Rust `std` and the `libc` crate (and potentially C newlib). Est. 10–18 person-weeks, high risk
    from deko3d/libnx coupling.
- **Route B2 — full `no_std` Rust binary over libnx/newlib FFI (hybrid)**
  - Final Rust binary is `#![no_std]` + `alloc` (`#[no_main]` or libnx CRT entry, own `#[panic_handler]` and
    `GlobalAlloc`) **without linking Rust `std` or the `libc` crate**, while still linking newlib, libnx,
    deko3d, FreeType, and zlib.
  - Bridges: `GlobalAlloc` over `malloc`/`free`/`memalign` (or `svcSetHeapSize`); threads over pthread/libnx
    (reusing `switch/src/horizon/thread.rs` thread-pointer logic) and futex/atomics for locks; files/time via
    narrow C ABI wrappers over newlib POSIX calls.
  - Eliminates Rust `std` and `libc` crate while reusing the entire libnx/deko3d/FreeType C stack; supports
    crate-by-crate migration. Est. 8–14 person-weeks. Trade-off: still links C newlib/libnx ("no Rust std",
    not "zero C") and shares most crate/`std`-dependency conversion work with B1.

| Dimension | A: `std` + patch | B1: pure `nx` `no_std` | B2: `no_std` + newlib FFI |
| --- | --- | --- | --- |
| Estimated effort | ~0 | 10–18 person-weeks | 8–14 person-weeks |
| Removes `libc` crate patch | No | Yes | Yes |
| Removes C newlib dependency | No | Yes | No |
| Reuses current `std` runtime, deko3d HAL and libnx `audout`/FreeType | Yes | Requires bridging/porting libnx pieces | Yes (via FFI) |
| Platform API maturity | High | Low–medium (`nx` 0.6.0 gaps) | High (mature C SDK) |
| Recommendation | **Default** | Only for explicit pure-Rust investment | First choice if `no_std` is mandatory |

## 5. Phased plan if `no_std` is pursued

1. **Phase 0 — 1–2 week PoC (mandatory gate)**
   - Boot a minimal `no_std` NSP on the pinned nightly; verify ELF→NSO/NSP packaging and entry/exit hooks.
   - B1 PoC: link `nx` and deko3d in one binary, create default `nwindow` surface, present frames without
     startup/service conflicts.
   - B2 PoC: `#![no_std]` binary over newlib/libnx with `GlobalAlloc`, panic handler, pthread TLS (`msr
     tpidr_el0`) spawning/joining threads.
   - Verify Joy-Con/touch input, 100 ms PCM playback via `audout` (port `switch/src/audio/queue.rs`), SD
     read/write, and system SaveData mount/create/commit.
   - Gate: if B1 cannot present reliably, drop B1; if B2 thread/TLS/panic stability fails, stay on A.
2. **Phase 1 — `no_std` logic crates (2–3 weeks)**
   - Gate pure-logic crates with `#![cfg_attr(not(feature = "std"), no_std)]` + `extern crate alloc`, keeping
     host `std` tests green: `yu-vm`, `yu-gfx`, `yu-format`, `yu-model`, `yu-diag`.
   - Abstract a `FileSystem`/byte-path trait for `yu-vfs` and `yu-save` (`SaveFs` in `yu-save/src/fs.rs` is an
     existing partial seam); abstract image/font/sound decoders; route float math through `libm`.
3. **Phase 2 — platform layer and engine core (3–5 weeks)**
   - Extend platform services (Horizon `switch/src/horizon` or a new `no_std` platform crate) to own threads,
     channels, mutexes/condvars, time, and env/config switches; remove direct `std::thread`/`std::fs`/
     `std::time` from `yu-engine`, `yu-render` (`preload`/`prefetch`), and `yu-host`.
   - Migrate prefetch, parallel decode, `sound_prewarm`, and audio threads; add `cargo check` for the
     `no_std` target in CI/container alongside host `std` tests.
4. **Phase 3 — platform host and entry (3–5 weeks)**
   - Port `yu-host` helpers (`create.rs`, `cursor.rs`, `cursor_sync.rs`, `emergency.rs`, `input.rs`,
     `pointer.rs`, `viewport.rs`, `button.rs`) and `yu-engine` boot/subtitle/capture paths to the FS/thread
     traits (GPU builds also need the wgpu runtime and deko3d HAL).
   - Replace Switch entry (`switch/src/main.rs`), panic/exception reporting (`switch/src/lib.rs`,
     `horizon/exception.rs`), `audout` audio wiring (`switch/src/audio/`), input/display (`display.rs`,
     `display_flow.rs`, `horizon/pad.rs`/`touch.rs`), and the `switch/src/deko3d/` HAL with `no_std`
     equivalents; adapt `crates/yu-save/src/horizon.rs`.
   - Verify ELF→NSO/NSP, RomFS, NPDM permissions, and system SaveData mount match current output.
5. **Phase 4 — integration and regression (2–4 weeks)**
   - On-console full-flow checks (boot, PLM movie, audio underruns, save/load compatibility, pointer,
     sleep/wake, memory soak) and performance/binary-size comparison against `std` build.
   - Pin `nx` commit (if used) and Rust nightly; remove temporary bridges; update `BUILD.md` and
     `PATCHES-libc.md`.

## 6. Main risks and mitigations

| Risk | Severity | Mitigation |
| --- | --- | --- |
| `nx` conflicts with libnx/deko3d startup or services | High | Phase 0 gate before production migration; fall back to B2 or A |
| Thread/TLS/panic/allocator crashes on Horizon | Medium–high | Reuse `switch/src/horizon/thread.rs` thread-pointer trampoline; stress-test in Phase 0; preserve `error.txt` reporting |
| FreeType / `audout` / sound decoder behavior or perf changes after replacement | Medium–high | Keep C libraries via FFI in B2; gate B1 replacements on decode/render fixture comparisons |
| Underestimated `std::fs`/`Path` and channel blast radius | Medium | FS/byte-path trait first, crate-by-crate merge, Phase 0 go/no-go |
| Nightly / `nx` API churn | Medium | Pin toolchain and `nx` commit in Docker/CI; never track floating `main` |
