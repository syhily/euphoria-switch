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
(`aarch64-pc-windows-gnullvm` with zig/lld). The arm64 package is staged in `dist/windows/Euphoria.HD-Windows-arm64/`
and archived as `dist/windows/Euphoria.HD-<version>-Windows-arm64.zip` (`x86_64` uses `Euphoria.HD-Windows-x86_64/` and
`Euphoria.HD-<version>-Windows-x86_64.zip`). Each zip contains `Euphoria HD.exe` (with PE version info: `CompanyName`
`CLOCKUP`, `ProductName`/`FileDescription` `Euphoria HD`, `FileVersion`/`ProductVersion` `<version>`) and `licenses/`.
It bundles the ARM64 `dxcompiler.dll` / `dxil.dll` from the official Microsoft DirectXShaderCompiler release, and
reuses the same precompiled DXIL shader modules as x86_64.

Final packages follow `Euphoria.HD-<version>-<platform>` (game-bundled where supported) and
`Euphoria.HD-<version>-<platform>-headless` (game data not bundled):

| Platform | Variant | Artifact (`dist/<platform>/`) | Notes |
| --- | --- | --- | --- |
| Switch | full | `switch/Euphoria.HD-<version>-Switch.nsp` | `EUPHORIA_BUNDLE_GAME=1` |
| Switch | headless | `switch/Euphoria.HD-<version>-Switch-headless.nsp` | `EUPHORIA_BUNDLE_GAME=0` |
| Windows x86_64 | runtime zip | `windows/Euphoria.HD-<version>-Windows-x86_64.zip` | Contains `Euphoria HD.exe` + `licenses/` |
| Windows arm64 | runtime zip | `windows/Euphoria.HD-<version>-Windows-arm64.zip` | Contains `Euphoria HD.exe` + `licenses/` |
| macOS Universal | full | `macos/Euphoria.HD-<version>-macOS-universal.dmg` | Contains `Euphoria HD.app` with `game/` |
| macOS Universal | headless | `macos/Euphoria.HD-<version>-macOS-universal-headless.dmg` | Contains `Euphoria HD.app` without `game/` |

| Variable | Default | Meaning |
| --- | --- | --- |
| `SWITCH_KEYSET` | `$PWD/prod.keys`, then `$HOME/.switch/prod.keys` | Path to `prod.keys`; mounted read-only into Docker. |
| `EUPHORIA_BUNDLE_GAME` | `auto` | `1` embeds `game/pac` and `ys*.dat` in the NSP, `0` omits them, `auto` bundles when `game/pac` exists. |
| `EUPHORIA_AOT` | `auto` | `1` builds native script plans (requires `game/pac/bn.ypf`), `0` builds the interpreter-only binary, `auto` enables AOT when `game/pac/bn.ypf` exists. |

All platforms embed precompiled translations (`yusub`): when `game/pac/bn.ypf` exists at build time, `yu-yusub`
compiles `localization/translate/` directly to `.yusub` (embedded via `YU_YUSUB` on Switch, or compressed as
`YUSUB_Z` by `macos/build.rs` and `windows/build.rs`). Switch and desktop hosts load no `translate.json` from
RomFS, SD card, or embedded bytes.

Switch output: `dist/switch/Euphoria.HD-<version>-Switch.nsp` with `EUPHORIA_BUNDLE_GAME=1` or
`dist/switch/Euphoria.HD-<version>-Switch-headless.nsp` with `EUPHORIA_BUNDLE_GAME=0` (for example
`dist/switch/Euphoria.HD-2.1.0-Switch-headless.nsp`), plus `dist/switch/euphoria-switch.nacp`. The shared release
version is `[workspace.package] version` in the root `Cargo.toml`, read by `tools/build/version.sh` (`APP_VERSION`)
and sourced by all three platform build scripts (`build-switch.sh`, `build-macos.sh`, `build-windows.sh`), so package
names, NACP/PE/plist versions, and the Rust `CARGO_PKG_VERSION` all stay in sync.

For a program-only Switch build (`EUPHORIA_BUNDLE_GAME=0`), copy `game/` to
`sdmc:/switch/euphoria/game/` on the SD card.

### macOS packages

`./tools/build/build-macos.sh` compiles the Universal (`x86_64` + `arm64`) binary once and writes under `dist/macos/`:

- `Euphoria.HD-<version>-macOS-universal-headless.dmg`: program-only image with no `Contents/Resources/game` directory.
  On first launch it prompts with an `NSAlert` and opens `NSOpenPanel` for the original game folder, then remembers the
  validated path in `~/Library/Application Support/Euphoria HD/game_dir.txt` (override anytime with `--data <dir>` or
  `EUPHORIA_DATA_DIR`).
- `Euphoria.HD-<version>-macOS-universal.dmg`: full image bundling `game/pac` plus `game/yscfg.dat` and
  `game/yssfs.dat`.

Both images contain `Euphoria HD.app` with executable `Contents/MacOS/Euphoria HD` and `Info.plist` `CFBundleName` /
`CFBundleDisplayName` `Euphoria HD`, `CFBundleShortVersionString` / `CFBundleVersion` `<version>`, and
`NSHumanReadableCopyright` `Copyright © CLOCKUP`. Windows packages likewise contain `Euphoria HD.exe` (staging
directories `dist/windows/Euphoria.HD-Windows-x86_64/` and `dist/windows/Euphoria.HD-Windows-arm64/`).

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
                         display.rs, input.rs, dk_present.rs + dk_present/ deko3d presenter, audio.rs,
                         viewport.rs), shaders/present.vert and present.frag (GLSL compiled to DKSH by
                         uam at build time), libnx horizon bindings under src/horizon/, host-runnable
                         tests under tests/ for input, gamepad, viewport, audio pump, and DKSH/present
                         geometry, build.rs (cursor baking, uam DKSH compilation, libnx/deko3d link
                         flags), application.json, aarch64-nintendo-switch-newlib.json
windows/                 Windows platform module (own Cargo workspace and packaging inputs)
macos/                   macOS platform module (own Cargo workspace; built by tools/build/build-macos.sh)
tools/build/             Build scripts (build-switch.sh, build-windows.sh, build-macos.sh, review.sh,
                         env-switch.sh, version.sh, Dockerfile)
tools/decrypt/           Offline localization-patch decryption helpers (see DECRYPT.md)
```

`switch/Cargo.lock` is generated/kept for the `switch/` workspace (`[patch.crates-io]` in
`switch/Cargo.toml` points `libc` to the `switch` branch of `syhily/rust-libc`). Host helper binaries
invoked during packaging (`yu-aot`, `yu-yusub`) build from the root
`Cargo.toml` workspace; the Switch executable builds from `switch/Cargo.toml` with `-Zbuild-std`.
The `switch/` package's Horizon-only modules (`app`, `display`, `dk_present::{gpu,ffi}`) and libnx FFI
implementations inside `switch/src/horizon/` (`FocusMonitor`, `LibnxPadIo`, `LibnxTouchIo`,
`LibnxSwkbdApi`, `InputDevices::new()`) are gated on `target_os = "horizon"`. The pure logic in
`horizon::{focus,pad,touch,swkbd,swkbd_abi}`, `display_flow::DisplayFlow`, `dialogs`, and the pure
`dk_present::{dksh,geometry}` helpers compile and run on a host target:

- `cargo test --manifest-path switch/Cargo.toml --tests --locked --no-fail-fast` runs all host-runnable
  Switch tests (Linux needs `libfreetype-dev pkg-config`), covering input mapping, gamepad decoding,
  viewport/pointer geometry, audio pump, dialog flows, and DKSH header parsing/letterbox/premultiply helpers, plus
  `tests/horizon_flow.rs` and `tests/switch_real_game_input.rs` driving `InputDevices` +
  `DisplayFlow` into real `Engine` scripts.
- The real-game-data test is `#[ignore = "requires local game data"]` and runs explicitly with
  `cargo test --manifest-path switch/Cargo.toml --test switch_real_game_input --locked -- --ignored --test-threads=1`
  from a checkout containing `game/pac/bn.ypf`. It uses Switch input distribution (`InputDevices` ->
  `DisplayFlow`) to press Plus/B/X and touch-click title START into gameplay and open the System Menu.
Horizon cross builds also link every integration test executable with
`cargo test --manifest-path switch/Cargo.toml --target "$TARGET_SPEC" $BUILD_STD --no-run --tests`
(in CI's `switch-cross-check` job). The target JSON `pre-link-args` carry `-Wl,-u,<symbol>` for
`__wrap_pthread_create`, `__wrap_svcBreak`, `getrandom`, and `sysconf` so the linker extracts those
object files from `libeuphoria_switch.rlib` whenever the rlib participates in the link (`-u` only adds
undefined references; a test binary must still reference `euphoria_switch` so rustc keeps the rlib on
the linker command line — integration tests reference `euphoria_switch` symbols).

## Build steps

`tools/build/build-switch.sh` (in `--in-container` mode) runs in this order:

1. **Environment** (`tools/build/env-switch.sh`): pins `nightly-2026-11-25`, exports devkitA64 `CC`/`CXX`/
   `AR`/`PKG_CONFIG` and `CFLAGS`/`CXXFLAGS`, prepares the patched `libc` copy of the toolchain's
   `library/` for `-Zbuild-std` ([PATCHES-libc.md](PATCHES-libc.md)), and sets `BUILD_STD` to
   `-Zbuild-std=std,panic_abort -Zjson-target-spec --target switch/aarch64-nintendo-switch-newlib.json`
   plus target `RUSTFLAGS`.
2. **Script AOT** (when enabled): runs `yu-aot` from the `yu-vm` crate
   (`cargo run -p yu-vm --bin yu-aot -- game target/yu-native.rs`), which reads the built-in
   hotspot profile in `crates/yu-vm/src/bin/aot/hot.tsv` (embedded with `include_str!`). It writes
   `target/yu-native.rs` and
   `target/yu-native.yuir`; `YU_AOT_RS` points at the `.rs` file and enables the `yu_aot` cfg in
   `crates/yu-vm/build.rs` and `crates/yu-model/build.rs`.
3. **Compile**: runs `cargo build` against `switch/Cargo.toml` with `--locked -p euphoria-switch
   --bin euphoria-switch --release $BUILD_STD` (unsetting `YU_AOT_RS` afterwards). Output ELF:
   `target/aarch64-nintendo-switch-newlib/release/euphoria-switch.elf`.
4. **Package**:
   - Inside the container, `build-switch.sh` computes the Switch NPDM `Version` bitfield
     `(major << 26) | (minor << 20) | patch << 16` from `APP_VERSION` and writes a staged copy to
     `target/nsp/application.json` without modifying `switch/application.json` in the repository.
   - `nacptool` writes `dist/switch/euphoria-switch.nacp` (title `Euphoria HD`, author `CLOCKUP`,
     version `APP_VERSION` such as `2.1.0`, title ID `05E0F0A100000000`).
   - `elf2nso` and `npdmtool` populate `exefs/`; `localization/icon.jpg` becomes the control icon.
   - RomFS staging: `LICENSE`/`NOTICE`/`licenses/` → `licenses/` (the two `.dksh` present modules are
     embedded into the executable via `include_bytes!`, not staged in RomFS),
     `localization/assets/` → `game/resources/`, `localization/subtitles/` → `game/subtitles/`.
     With `EUPHORIA_BUNDLE_GAME=1`, `game/pac/` (excluding `.DS_Store` and `*.bak`) and
     `game/yscfg.dat`/`game/yssfs.dat` (if present) go to `game/`. Bundling requires `game/pac/` to exist.
   - `hacbrewpack` assembles the NSP under `target/nsp/out/` and `build-switch.sh` moves it to
     `dist/switch/Euphoria.HD-${APP_VERSION}-Switch.nsp` (`EUPHORIA_BUNDLE_GAME=1`) or
     `dist/switch/Euphoria.HD-${APP_VERSION}-Switch-headless.nsp` (`EUPHORIA_BUNDLE_GAME=0`).

## Software rendering and presentation (CPU Soft + deko3d presenter)

Switch composites scenes on the CPU using `SoftRenderer` (`EngineFactoryConfig::prefer_cpu = true`
in `switch/src/app.rs`, so `yu_host::create_engine_configured` selects `Backend::Soft` and constructs no
`WgpuRenderer`). Presentation goes through deko3d (`switch/src/dk_present.rs`, `switch/src/dk_present/`),
which acts purely as the display frontend:

- `switch/build.rs` invokes devkitPro's `uam` tool on `switch/shaders/present.vert` and
  `switch/shaders/present.frag` at build time (override the binary path with `UAM`) and embeds the two
  `.dksh` modules with `include_bytes!`. The device and graphics queue (`DkQueueFlags_Graphics`) are
  created through `libdeko3d.a` (`dkDeviceCreate` / `dkQueueCreate`), linked alongside `libnx`.
- The composited `engine.last_surface` (`RGBA8_Unorm`) is uploaded via a linear staging `DkMemBlock`
  and `dkCmdBufCopyBufferToImage` into a per-slot `DkImage` texture. A linear-filtered sampler
  (`DkFilter_Linear` min/mag, `DkMipFilter_None`, `ClampToEdge`) samples that texture with
  `textureLod` in `present.frag`.
- The swapchain is created on the default `nwindow` (`DkImageFormat_RGBA8_Unorm`, 3 backbuffers,
  `DkImageFlags_UsageRender | DkImageFlags_UsagePresent | DkImageFlags_HwCompression`, swap interval 1).
  Each frame clears the backbuffer to opaque black and draws the scene quad into `fit_viewport`'s 4:3
  letterbox rectangle (for example 960×720 centered on a 1280×720 NWindow). The vertex shader derives
  clip-space positions and UVs from `gl_VertexID` (triangle strip, 3 vertices) with no vertex buffers.
- The baked arrow/hand cursor textures are premultiplied on the CPU once at startup and drawn as a second
  quad using premultiplied alpha blending (`One` / `InvSrcAlpha` color and alpha factors) so linear
  filtering never introduces dark fringes.
- Three frame slots each own a `DkCmdBuf` (backed by a 1 MiB `CpuUncached | GpuCached` command memblock),
  a scene texture, a staging memblock, and a `DkFence`. Reusing a slot first waits on its previous fence
  (`dkFenceWait`), then calls `dkCmdBufClear`, preventing CPU/GPU overlap on staging memory or command
  lists. Window dimensions are re-checked with `window_size()` (`nwindowGetDimensions`) every tick and
  the swapchain is rebuilt on size changes.

Rust panics and fatal CPU exceptions (`switch/src/horizon/exception.rs`) are written to
`sdmc:/switch/euphoria/error.txt` on Horizon. Runtime logging (`switch/src/logger.rs`, `FileLogger`)
is debug-only: in `--release` builds `debug_logging_enabled()` is `false`, no logger is registered and
no `switch.log` file is ever created or appended, and `log` is built with the `release_max_level_off`
feature so all `log::*` macros compile to no-ops (no formatting or string evaluation). Debug builds
append records to `sdmc:/switch/euphoria/switch.log` (override path with `EUPHORIA_SWITCH_LOG`). The
panic hook writes `error.txt` in both profiles and only logs/flushes a logger in debug builds.

## Container

`tools/build/Dockerfile` extends `devkitpro/devkita64:20260219`, installs host
`libfreetype-dev`/`pkg-config` (needed when host-side build helpers such as `yu-yusub` link
`freetype-sys`), builds `hacBrewPack` at `HACBREWPACK_COMMIT`, and installs the pinned nightly with
`rust-src`. `build-switch.sh` mounts the repository at `/work`, keeps the cargo registry cache in
`target/cargo-home`, and passes `SWITCH_KEYSET` read-only at `/run/euphoria-switch/prod.keys`.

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
  (`pad/platform.rs` for libnx initialization) and `touch.rs` (button and stick decoding in
  `switch/src/gamepad.rs`), driven from
  `switch/src/display.rs` via `InputDevices::poll()`.
- `switch/src/app.rs` passes embedded fonts (`host_fonts` in `switch/src/lib.rs`, `localization/fonts/*.ttf`
  via `include_bytes!`, ~79 MiB uncompressed in total) and prefetch/cache budgets (`64` / `128` MiB)
  into `yu_host::create_engine_configured`.

## Third-party dependencies

- **libc**: `switch` branch of `syhily/rust-libc`, patched via `[patch.crates-io]` in both
  `Cargo.toml` and `switch/Cargo.toml`. See [PATCHES-libc.md](PATCHES-libc.md).
- **deko3d output**: `switch/src/dk_present/` calls deko3d's C API directly through FFI and links
  `static=deko3d` plus `dylib=nx` on Horizon; `uam` runs only on the build host in `switch/build.rs`
  to compile the two GLSL present shaders to DKSH. Neither wgpu nor a Rust HAL is linked.
- **Audio and input (libnx)**: audio output (`switch/src/audio/output.rs`, `switch/src/audio/queue.rs`)
  uses libnx's native `audout` service (`AudioOut` PCM16 at 48 kHz, 2 channels) directly through FFI; no SDL2
  or external audio library is linked. Gamepad input (`switch/src/horizon/pad.rs` polling,
  `switch/src/gamepad.rs` mapping) and touch input (`switch/src/horizon/touch.rs`) also use libnx directly.
  Fonts are embedded via `include_bytes!` on Horizon
  (and are not duplicated into `romfs/fonts/`) so startup does not read ~79 MiB of TTFs from RomFS into heap memory.
