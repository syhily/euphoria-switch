# Build and packaging

## Entry points

| Command | Result |
| --- | --- |
| `./tools/build/build-switch.sh` | Builds the `euphoria-switch-devkit` Docker image and runs the Switch build and NSP packaging inside it. |
| `./tools/build/build-switch.sh --in-container` | Runs the build and packaging directly in a devkitPro shell (skips the Docker wrapper). Extra args after this are forwarded to `cargo build`. |
| `./tools/build/build-windows.sh` | Cross-builds the Windows host from `windows/` and packages `dist/windows/` (x86_64 by default; pass `--arch arm64` for Windows on ARM). |
| `./tools/build/build-macos.sh` | Builds the Universal macOS binary from `macos/` and packages both headless and full `.dmg` images. |
| `./tools/build/review.sh` | Builds `yu-translate` into `target/fast/` when stale and runs `yu-translate review` (localization review). |

`build-windows.sh` accepts `--arch x86_64` (default, `x86_64-pc-windows-gnu` with zig/lld) or `--arch arm64`
(`aarch64-pc-windows-gnullvm` with zig/lld). The arm64 package is written to
`dist/windows/Euphoria-arm64/` and `dist/windows/Euphoria-<version>-Windows-arm64.zip`, bundles the
ARM64 `dxcompiler.dll` / `dxil.dll` from the official Microsoft DirectXShaderCompiler release, and reuses
the same precompiled DXIL shader modules as x86_64.

| Variable | Default | Meaning |
| --- | --- | --- |
| `SWITCH_KEYSET` | `$PWD/prod.keys`, then `$HOME/.switch/prod.keys` | Path to `prod.keys`; mounted read-only into Docker. |
| `EUPHORIA_BUNDLE_GAME` | `auto` | `1` embeds `game/pac` and `ys*.dat` in the NSP, `0` omits them, `auto` bundles when `game/pac` exists. |
| `EUPHORIA_AOT` | `auto` | `1` builds native script plans (requires `game/pac/bn.ypf`), `0` builds the interpreter-only binary, `auto` enables AOT when `game/pac/bn.ypf` exists. |
| `EUPHORIA_YUSUB` | `auto` | `1` precompiles `translate.json` into `yusub` (`.yusub` file, embedded via `YU_YUSUB` in `switch/build.rs`) so the Switch loads pre-encoded translation tables and tunnel mapping at startup instead of parsing JSON and scanning all scripts on console; `auto` enables it when `game/pac/bn.ypf` exists. macOS and Windows builds (`build-macos.sh`, `build-windows.sh`) likewise precompile `.yusub` with `yu-yusub` and embed it compressed (`YUSUB_Z`) via `macos/build.rs` / `windows/build.rs` whenever `game/pac/bn.ypf` exists (falling back to embedded `translate.json` otherwise). |

Output: `dist/switch/euphoria-switch-<version>.nsp` (for example
`dist/switch/euphoria-switch-2.0.0.nsp`) and `dist/switch/euphoria-switch.nacp`. The shared release
version lives in `tools/build/version.sh` (`APP_VERSION`), sourced by all three platform build scripts
(`build-switch.sh`, `build-macos.sh`, `build-windows.sh`).

For a program-only Switch build (`EUPHORIA_BUNDLE_GAME=0`), copy `game/` to
`sdmc:/switch/euphoria/game/` on the SD card.

### macOS packages

`./tools/build/build-macos.sh` compiles the Universal (`x86_64` + `arm64`) binary once and writes under `dist/macos/`:

- `Euphoria HD-<version>-macOS-universal-headless.dmg`: program-only image with no `Contents/Resources/game` directory.
  On first launch it prompts with an `NSAlert` and opens `NSOpenPanel` for the original game folder, then remembers the
  validated path in `~/Library/Application Support/Euphoria HD/game_dir.txt` (override anytime with `--data <dir>` or
  `EUPHORIA_DATA_DIR`).
- `Euphoria HD-<version>-macOS-universal.dmg`: full image bundling `game/pac` plus `game/yscfg.dat` and `game/yssfs.dat`.

`EUPHORIA_MACOS_BUNDLE_GAME` defaults to `1` (`0` skips the full image, `auto` builds it when `game/pac` exists); the
headless image is built in every case. `EUPHORIA_MACOS_DMG=0` skips DMG creation, `EUPHORIA_MACOS_AOT=0|1|auto` controls
script AOT (default `auto`), and `EUPHORIA_MACOS_PRECOMPILE_SHADERS=0|1` controls Metal `.metallib` precompilation.

## Repository layout

The repository separates platform-neutral core crates from per-platform host code and packaging:

```text
crates/                  Platform-neutral shared Cargo workspace (`yu-*` crates only: engine, VM,
                         renderer core, sound, save, font, format, gfx, etc., plus the pure host
                         helpers in `yu-host`; no SDL2, deko3d, libnx, or desktop window code)
licenses/                Shared third-party license texts packaged by Switch, Windows, and macOS
localization/            Shared Simplified Chinese localization resources used by Switch, Windows,
                         and macOS packages: translate/ (JSONL sources), fonts/ (TTFs), subtitles/
                         (.ASS), assets/ (localization UI images and assets/pointers/ cursor PNGs),
                         icon.jpg (app icon)
switch/                  Nintendo Switch platform package `euphoria-switch` (own single-member Cargo
                         workspace with Cargo.toml and Cargo.lock): src/ (main.rs, lib.rs, app.rs,
                         display.rs, input.rs, gpu.rs, presenter.rs, audio.rs, viewport.rs),
                         src/deko3d.rs and src/deko3d/ (the deko3d wgpu-hal backend module inside the
                         package, with deko3d/ffi.rs bindings and host-runnable tests under
                         tests/ for ffi, deko3d, input, gamepad, viewport, audio pump, and DKSH logic), build.rs
                         (cursor overlay baking and Horizon deko3d link flags), shaders/,
                         application.json, aarch64-nintendo-switch-newlib.json, uam/ (Switch-only
                         libuam image and shader regeneration scripts, see UAM.md)
windows/                 Windows platform module (own Cargo workspace and packaging inputs)
macos/                   macOS platform module (own Cargo workspace; built by tools/build/build-macos.sh)
tools/build/             Build scripts (build-switch.sh, build-windows.sh, build-macos.sh, review.sh,
                         env-switch.sh, version.sh, Dockerfile)
tools/decrypt/           Offline localization-patch decryption helpers (see DECRYPT.md)
```

`switch/Cargo.lock` is generated/kept for the `switch/` workspace (`[patch.crates-io]` in
`switch/Cargo.toml` points `libc` to the `switch` branch of `syhily/rust-libc`). Host helper binaries
invoked during packaging (`shader-dksh-check`, `yu-aot`, `pack-translation`) build from the root
`Cargo.toml` workspace; the Switch executable builds from `switch/Cargo.toml` with `-Zbuild-std`.
The `switch/` package's Horizon-only modules (`app`, `display`, `gpu`, `presenter`) and libnx FFI
implementations inside `switch/src/horizon/` (`FocusMonitor`, `LibnxPadIo`, `LibnxTouchIo`,
`LibnxSwkbdApi`, `InputDevices::new()`) are gated on `target_os = "horizon"`. The pure logic in
`horizon::{focus,pad,touch,swkbd,swkbd_abi}`, `display_flow::DisplayFlow`, `dialogs`, and the in-package
`switch::deko3d` backend compile and run on a host target:

- `cargo test --manifest-path switch/Cargo.toml --tests --locked --no-fail-fast` runs all host-runnable
  Switch tests (Linux needs `libsdl2-dev libfreetype-dev pkg-config` because `sdl2` uses
  `static-link` + `use-pkgconfig`). This includes `tests/deko3d_flow/` (host-only `suite.rs`), which drives the real
  `hal::Instance` / `Adapter` / `Device` / `CommandEncoder` / `Queue` production code against a mock
  deko3d C ABI (all 72 `dk*` entry points) for end-to-end command-stream recording, command-list
  splitting, discard/submit, and allocation/address/queue fault injection, plus
  `tests/horizon_flow.rs` and `tests/switch_real_game_input.rs` driving `InputDevices` +
  `DisplayFlow` into real `Engine` scripts.
- The real-game-data test is `#[ignore = "requires local game data"]` and runs explicitly with
  `cargo test --manifest-path switch/Cargo.toml --test switch_real_game_input --locked -- --ignored --test-threads=1`
  from a checkout containing `game/pac/bn.ypf`. It uses Switch input distribution (`InputDevices` ->
  `DisplayFlow`) to press Plus/B/X and touch-click title START into gameplay and open the System Menu.
- At runtime `EUPHORIA_SWITCH_SHADER_DIR` overrides the precompiled shader directory (default
  `romfs:/shaders`). `ShaderStore::shared()` and `default_romfs_open_plan()` read it on first use, so
  tests and hosts must set it before the first pipeline open/compile.

Horizon cross builds also link every integration test executable with
`cargo test --manifest-path switch/Cargo.toml --target "$TARGET_SPEC" $BUILD_STD --no-run --tests`
(in CI's `switch-cross-check` job). The target JSON `pre-link-args` carry `-Wl,-u,<symbol>` for
`__wrap_pthread_create`, `__wrap_svcBreak`, `getrandom`, and `sysconf` so the linker extracts those
object files from `libeuphoria_switch.rlib` whenever the rlib participates in the link (`-u` only adds
undefined references; a test binary must still reference `euphoria_switch` so rustc keeps the rlib on
the linker command line — `tests/deko3d_flow/main.rs` therefore keeps a small Horizon smoke test).

## Build steps

`tools/build/build-switch.sh` (in `--in-container` mode) runs in this order:

1. **Environment** (`tools/build/env-switch.sh`): pins `nightly-2026-11-25`, exports devkitA64 `CC`/`CXX`/
   `AR`/`PKG_CONFIG` and `CFLAGS`/`CXXFLAGS`, prepares the patched `libc` copy of the toolchain's
   `library/` for `-Zbuild-std` ([PATCHES-libc.md](PATCHES-libc.md)), and sets `BUILD_STD` to
   `-Zbuild-std=std,panic_abort -Zjson-target-spec --target switch/aarch64-nintendo-switch-newlib.json`
   plus target `RUSTFLAGS`.
2. **Shader check**: runs `shader-dksh-check` (`yu-render`, `backend-wgpu` feature) to regenerate the
   GLSL of every stage and override variant and verify that `switch/shaders/` matches it
   ([UAM.md](UAM.md)).
3. **Script AOT** (when enabled): runs `yu-aot` from the `yu-vm` crate
   (`cargo run -p yu-vm --bin yu-aot -- game target/yu-native.rs`), which reads the built-in
   `crates/yu-vm/src/bin/aot/hot.tsv` profile. This writes `target/yu-native.rs` and
   `target/yu-native.yuir`; `YU_AOT_RS` points at the `.rs` file and enables the `yu_aot` cfg in
   `crates/yu-vm/build.rs` and `crates/yu-model/build.rs`.
4. **Compile**: runs `cargo build` against `switch/Cargo.toml` with `--locked -p euphoria-switch
   --bin euphoria-switch --release $BUILD_STD` (unsetting `YU_AOT_RS` afterwards). Output ELF:
   `target/aarch64-nintendo-switch-newlib/release/euphoria-switch.elf`.
5. **Package**:
   - Inside the container, `build-switch.sh` computes the Switch NPDM `Version` bitfield
     `(major << 26) | (minor << 20) | patch << 16` from `APP_VERSION` and writes a staged copy to
     `target/nsp/application.json` without modifying `switch/application.json` in the repository.
   - `nacptool` writes `dist/switch/euphoria-switch.nacp` (title `euphoria HD`, author `CLOCKUP`,
     version `APP_VERSION` such as `2.0.0`, title ID `05E0F0A100000000`).
   - `elf2nso` and `npdmtool` populate `exefs/`; `localization/icon.jpg` becomes the control icon.
   - RomFS staging: `switch/shaders/` (`manifest.tsv` and `*.dksh`) → `shaders/`,
     `LICENSE`/`NOTICE`/`licenses/` → `licenses/`,
     `localization/assets/` → `game/resources/`, `localization/subtitles/` → `game/subtitles/`,
     and, when `EUPHORIA_YUSUB=0`, packed `localization/translate/` → `game/translate.json` (via
     `pack-translation`, used as fallback when no precompiled `.yusub` is embedded).
     With `EUPHORIA_BUNDLE_GAME=1`, `game/pac/` (excluding `.DS_Store` and `*.bak`) and
     `game/yscfg.dat`/`game/yssfs.dat` (if present) go to `game/`. Bundling requires `game/pac/` to exist.
   - `hacbrewpack` assembles the NSP under `target/nsp/out/` and `build-switch.sh` moves it to
     `dist/switch/euphoria-switch-${APP_VERSION}.nsp`.

At runtime the renderer looks up each shader by the SHA-256 of its generated GLSL in
`romfs:/shaders/manifest.tsv` (or `EUPHORIA_SWITCH_SHADER_DIR` when set; `switch/src/deko3d/store.rs` caches
the manifest index and parsed DKSH bytes, and `switch/src/deko3d/shared.rs` caches loaded `DkShader`
objects). There is no
runtime shader compiler fallback: a missing or invalid DKSH entry fails pipeline linkage, which wgpu
reports as a validation/pipeline creation error. Compute shaders are also checked against the queue's
configured `perWarpScratchMemorySize` (selected by `open_plan.rs` from the max compute
`per_warp_scratch_sz` in the shipped DKSH manifest, clamped to `MAX_PER_WARP_SCRATCH_BYTES` = 64 KiB in
`budget.rs`) and enforced by `CodeMemory::load` via `scratch_within_budget`, so an over-budget compute
shader fails pipeline linkage instead of aborting inside deko3d `ComputeQueue::bindShader` (deko3d's
`SetShaderLocalMemoryWindow` is fixed at 16 MiB). On Horizon, `yu_host::create_engine_configured` sets
`RenderTuning::exact_compute = false` so scene layers use the fragment quad compositor (the path verified
on hardware in 1.0.0) rather than the stack-heavy `exact_compose` kernel; `text_glyph` (2 KiB/warp) remains
within the queue budget.

Pipeline-creation and uncaptured wgpu errors, Rust panics, and fatal CPU exceptions
(`switch/src/horizon/exception.rs`) are written to `sdmc:/switch/euphoria/error.txt` on Horizon
([UAM.md](UAM.md#hardware-check)). A `log` logger (`switch/src/logger.rs`, `FileLogger`) is registered at
process start and appends formatted records (including deko3d `cbDebug` errors and input/queue warnings)
to `sdmc:/switch/euphoria/switch.log` (override with `EUPHORIA_SWITCH_LOG`); the panic hook flushes it
before writing `error.txt` and exiting.

### History: 1.0.0 dynamic compilation vs 2.0.0 precompiled DKSH

Tag `1.0.0` ran on real Switch hardware using the `benilla-uam` runtime shader compiler embedded from
`third_party/wgpu-nx` (compiling naga GLSL to DKSH on console, cached on SD card) and wgpu 27 with only
fragment/vertex graphics compositing (`composite.wgsl` etc.). It had neither a `placeholder_mem` image
block (descriptor slot `0` came from the regular descriptor pool) nor the compute `exact compose`
shader (whose `per_warp_scratch_sz` of ~326 KiB/warp far exceeds deko3d's default 2 KiB/warp queue
scratch budget). Version `2.0.0` replaced runtime compilation with precompiled `switch/shaders/*.dksh`
loaded by the in-package `switch/src/deko3d` backend (wgpu 31) and added `exact_compose` plus reserved
descriptor slot `0`. Precompiled shaders keep runtime startup fast and avoid console-side compilation
cost, but require the queue scratch budget and descriptor memory flags configured explicitly as above.

## Container

`tools/build/Dockerfile` extends `devkitpro/devkita64:20260219`, installs `deko3d`, host
`libfreetype-dev`/`pkg-config` (needed when host-side build helpers such as `pack-translation` link
`freetype-sys`), builds `hacBrewPack` at `HACBREWPACK_COMMIT`, and installs the pinned nightly with
`rust-src`. `build-switch.sh` mounts the repository at `/work`, keeps the cargo registry cache in
`target/cargo-home`, and passes `SWITCH_KEYSET` read-only at `/run/euphoria-switch/prod.keys`. The build
image contains no shader compiler; shader regeneration uses the separate `switch/uam/Dockerfile`
image via `./switch/uam/docker-build.sh`.

## Platform integration between `crates/` and `switch/`

Platform-specific pieces inside shared crates use Rust target cfg gating (the same pattern `yu-vfs` uses for Windows):

- `switch/src/horizon/` holds the libnx OS bindings (analogous to `windows-sys` on Windows;
  `#![cfg(target_os = "horizon")]`),
  exporting `SystemSave`/`commit_save_device`, `RomFs`, `install_exception_handler`, and `InputDevices`
  (pad + touch + `appletMainLoop` polling). `crates/yu-save` and `switch/` declare it under
  `[target.'cfg(target_os = "horizon")'.dependencies]`; `yu-save` calls
  `yu_save::commit_save_device()` from a `#[cfg(target_os = "horizon")]` helper so `SAVE`/`FILEACT`
  writes flush Horizon SaveData via `fsdevCommitDevice("save")` without unsafe code in `yu-save` and
  without runtime hooks. Switch pad/touch hardware polling lives in `switch/src/horizon/pad.rs`
  and `touch.rs` (button and stick decoding in `switch/src/gamepad.rs`), driven from
  `switch/src/display.rs` via `InputDevices::poll()`.
- `crates/yu-render` `DeviceOptions` accepts an optional `instance: Option<wgpu::Instance>` and
  `error_file: Option<PathBuf>`. `switch/src/gpu.rs` passes
  `crate::deko3d::into_wgpu_instance(crate::deko3d::Instance)` as the wgpu `Instance` and
  `sdmc:/switch/euphoria/error.txt` as `error_file` (used by uncaptured wgpu errors and `checked`/`checked_oom`).
- `switch/src/app.rs` passes embedded fonts (`host_fonts` in `switch/src/lib.rs`, `localization/fonts/*.ttf`
  via `include_bytes!`, ~79 MiB uncompressed in total) and prefetch/cache budgets (`64` / `128` MiB)
  into `yu_host::create_engine_configured`.

## Third-party dependencies

- **libc**: `switch` branch of `syhily/rust-libc`, patched via `[patch.crates-io]` in both
  `Cargo.toml` and `switch/Cargo.toml`. See [PATCHES-libc.md](PATCHES-libc.md).
- **uam (shaders)**: `syhily/libuam` at `LIBUAM_COMMIT` in `switch/uam/Dockerfile`; DKSH outputs are
  committed under `switch/shaders/`. See [UAM.md](UAM.md).
- **wgpu / deko3d**: `wgpu` 31 and `wgpu-hal` 31 are crates.io dependencies. The `deko3d` module of
  `euphoria-switch` (`switch/src/deko3d.rs`, `switch/src/deko3d/`) is the first-party `wgpu-hal` backend
  on deko3d and uses `yu-shader` for GLSL-to-DKSH stage keys and sampling metadata.
- **SDL2**: `sdl2` 0.39 (`static-link`, `use-pkgconfig`, dependency of the `switch/` package) links
  devkitPro's `switch-sdl2` through `PKG_CONFIG_aarch64_nintendo_switch_newlib` from
  `tools/build/env-switch.sh`. The Switch host creates no SDL window (switch-sdl2 binds every SDL
  window to an EGL surface on `nwindowGetDefault()`, conflicting with the deko3d presentation surface).
  SDL is used for audio only; gamepad input (`switch/src/horizon/pad.rs` polling,
  `switch/src/gamepad.rs` mapping) and touch input (`switch/src/horizon/touch.rs`) use libnx directly.
  Fonts are embedded via `include_bytes!` on Horizon
  (and are not duplicated into `romfs/fonts/`) so startup does not read ~79 MiB of TTFs from RomFS into heap memory.
