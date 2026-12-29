# Build and packaging

## Entry points

| Command | Result |
| --- | --- |
| `./tools/build/build-switch.sh` | Builds the `euphoria-switch-devkit` Docker image and builds/packages the Switch NSP inside it. |
| `./tools/build/build-switch.sh --in-container` | Runs the Switch build and packaging directly in a devkitPro shell; extra args are forwarded to `cargo build`. |
| `./tools/build/build-windows.sh` | Cross-builds `windows/` and packages `dist/windows/` (`--arch x86_64` default, or `--arch arm64`; also `EUPHORIA_WINDOWS_ARCH`). |
| `./tools/build/build-macos.sh` | Builds the Universal (`x86_64` + `arm64`) binary from `macos/` and packages DMGs into `dist/macos/` (override dir with `EUPHORIA_MACOS_DIST`). |
| `./tools/build/review.sh` | Builds `yu-translate` into `target/fast/` when stale and runs `yu-translate review`. |

All packages are named `Euphoria.HD-<version>-<platform>` (or `-headless` / `-<arch>` variants) from the
shared `[workspace.package] version` in root `Cargo.toml`, read by `tools/build/version.sh` (`APP_VERSION`)
and used for package names, NACP/PE/`Info.plist` versions, and `CARGO_PKG_VERSION`:

| Platform | Variant env (default) | Artifact in `dist/` | Contents |
| --- | --- | --- | --- |
| Switch | `EUPHORIA_BUNDLE_GAME` (`auto`) | `switch/Euphoria.HD-<version>-Switch.nsp` or `...-Switch-headless.nsp` | `euphoria-switch.nsp` + `dist/switch/euphoria-switch.nacp`. `1` embeds `game/pac` + `ys*.dat` (requires `game/pac`), `0` omits them (copy `game/` to `sdmc:/switch/euphoria/game/` on SD), `auto` bundles when `game/pac` exists. |
| Windows x86_64 / arm64 | `--arch` / `EUPHORIA_WINDOWS_ARCH` (`x86_64`) | `windows/Euphoria.HD-<version>-Windows-x86_64.zip` or `...-Windows-arm64.zip` (staged under `windows/Euphoria.HD-Windows-<arch>/`) | `Euphoria HD.exe` (PE version info: `CompanyName` `CLOCKUP`, `ProductName`/`FileDescription` `Euphoria HD`, versions `<version>`) + `licenses/` + ARM64 `dxcompiler.dll`/`dxil.dll` on arm64 (reuses x86_64 DXIL modules). x86_64 uses `x86_64-pc-windows-gnu`, arm64 uses `aarch64-pc-windows-gnullvm`, both zig/lld. |
| macOS Universal | `EUPHORIA_MACOS_BUNDLE_GAME` (`1`) | `macos/Euphoria.HD-<version>-macOS-universal.dmg` (full) and `...-macOS-universal-headless.dmg` (always built) | `Euphoria HD.app` (`Contents/MacOS/Euphoria HD`, `Info.plist` `CFBundleName`/`CFBundleDisplayName` `Euphoria HD`, `CFBundleShortVersionString`/`CFBundleVersion` `<version>`, `NSHumanReadableCopyright` `Copyright © CLOCKUP`). Full bundles `game/pac`, `yscfg.dat`, `yssfs.dat`. Headless has no `Contents/Resources/game`: first launch prompts (`NSAlert`/`NSOpenPanel`) for game folder and saves it to `~/Library/Application Support/Euphoria HD/game_dir.txt` (`--data <dir>` or `EUPHORIA_DATA_DIR` overrides). |

Build variables:

- Switch: `SWITCH_KEYSET` (default `$PWD/prod.keys` in container, `$HOME/.switch/prod.keys` otherwise;
  mounted read-only at `/run/euphoria-switch/prod.keys`); `EUPHORIA_AOT` (`1` requires `game/pac/bn.ypf`,
  `0` interpreter-only, `auto` default when `bn.ypf` exists). On macOS `EUPHORIA_MACOS_BUNDLE_GAME` accepts
  `1`/`0`/`auto` (`auto` builds full DMG when `game/pac` exists); `EUPHORIA_MACOS_DMG=0` skips DMGs,
  `EUPHORIA_MACOS_AOT` (`0|1|auto`, default `auto`) and `EUPHORIA_MACOS_PRECOMPILE_SHADERS` (`0|1`, default
  `1`) control AOT and `.metallib` precompilation. Windows also uses `EUPHORIA_WINDOWS_AOT` (default `auto`)
  and `EUPHORIA_WINDOWS_DXIL` (default `auto`; non-`0` requires Docker to precompile D3D12 DXIL).
- All platforms embed precompiled translations (`yusub`) built from `localization/translate/` when
  `game/pac/bn.ypf` exists at build time: `yu-yusub` via `YU_YUSUB` on Switch, or `yu-yusub` + compression via
  `macos/build.rs` (bundled with fonts, UI overlays, cursors, and subtitles into `__DATA_CONST,__yulocal`; on
  Universal builds `EUPHORIA_MACOS_UNIVERSAL=1` links that section only into the `arm64` slice and `x86_64` reads
  from it inside the shared executable) and `windows/build.rs` (`YUSUB_Z` on Windows). Hosts load no
  `translate.json` at runtime.
- Host helper bins (`yu-aot`, `yu-yusub`) build from the root `Cargo.toml` workspace; the Switch executable
  builds from `switch/Cargo.toml` (`[patch.crates-io]` points `libc` to `syhily/rust-libc` branch `switch`).

## Build steps (`build-switch.sh --in-container`)

1. **Environment** (`tools/build/env-switch.sh`): pins `nightly-2026-11-25`, exports devkitA64 `CC`/`CXX`/`AR`/
   `PKG_CONFIG` and flags, prepares patched `libc` for `-Zbuild-std` ([PATCHES-libc.md](PATCHES-libc.md)),
   and sets `BUILD_STD` (`-Zbuild-std=std,panic_abort -Zjson-target-spec --target switch/aarch64-nintendo-switch-newlib.json`)
   plus target `RUSTFLAGS`.
2. **Script AOT** (when enabled): `cargo run -p yu-vm --bin yu-aot -- game target/yu-native.rs` (profile from
   `crates/yu-vm/src/bin/aot/hot.tsv` via `include_str!`) writes `target/yu-native.rs` and `target/yu-native.yuir`;
   `YU_AOT_RS` points to the `.rs` file enabling `cfg(yu_aot)` in `yu-vm` and `yu-model` build scripts.
3. **Compile**: `cargo build --manifest-path switch/Cargo.toml --locked -p euphoria-switch --bin euphoria-switch
   --release $BUILD_STD` (with `YU_AOT_RS` set when AOT ran, unset afterwards) →
   `target/aarch64-nintendo-switch-newlib/release/euphoria-switch.elf`.
4. **Package** (inside container):
   - Compute NPDM `Version` bitfield `(major << 26) | (minor << 20) | (patch << 16)` from `APP_VERSION` into
     staged `target/nsp/application.json` (repository `switch/application.json` is untouched).
   - `nacptool` writes `dist/switch/euphoria-switch.nacp` (title `Euphoria HD`, author `CLOCKUP`, version
     `APP_VERSION`, title ID `05E0F0A100000000`); `elf2nso` and `npdmtool` populate `exefs/`;
     `localization/icon.jpg` becomes the control icon.
   - RomFS staging: `LICENSE`/`NOTICE`/`licenses/` → `licenses/`; `localization/assets/` → `game/resources/`;
     `localization/subtitles/` → `game/subtitles/` (DKSH modules are embedded in the executable).
     With `EUPHORIA_BUNDLE_GAME=1`, `game/pac/` (excluding `.DS_Store`,
     `*.bak`) and `game/yscfg.dat`/`yssfs.dat` (if present) go to `game/`.
   - `hacbrewpack` builds under `target/nsp/out/`; moved to `dist/switch/Euphoria.HD-<version>[-headless]-Switch.nsp`.

`tools/build/Dockerfile` extends `devkitpro/devkita64:20260219`, installs host `libfreetype-dev`/`pkg-config`
(needed by host helpers like `yu-yusub` linking `freetype-sys`), builds `hacBrewPack` at `HACBREWPACK_COMMIT`,
and installs the pinned nightly with `rust-src`. `build-switch.sh` mounts the repo at `/work` and keeps the
cargo registry cache in `target/cargo-home`.

## GPU rendering and presentation

The default Switch build uses `WgpuRenderer` with the deko3d HAL. The desktop and Switch hosts share the
scene planner, exact compute kernels, snapshots and `WindowPresenter`. Switch rasterizes text on the CPU
and uploads it for composition. The `gpu` feature embeds the `shader-dksh` manifest and stages from
`YU_DKSH_DIR` at build time. `build-switch.sh` generates this directory with devkitPro `uam` before building
for Horizon. Manual cross-builds must generate the pack as described below and export `YU_DKSH_DIR`.

```bash
EUPHORIA_BUNDLE_GAME=0 bash tools/build/build-switch.sh
EUPHORIA_SWITCH_RENDERER=soft EUPHORIA_BUNDLE_GAME=0 bash tools/build/build-switch.sh
EUPHORIA_SWITCH_RENDERER=gpu-probe EUPHORIA_BUNDLE_GAME=0 bash tools/build/build-switch.sh
```

The second command builds a separate `-soft.nsp` with `--no-default-features`. The third builds `-gpu-probe.nsp`,
which runs the native offscreen exact-kernel probe that already passed on hardware. All renderer variants share a
single title ID. To verify the full GPU path on hardware, create an empty `sdmc:/switch/euphoria/gpu-check`
file before launching the **default** package. The six reference scenes (`copy`, `lookup`, `mask`, `mask-carry`,
`alpha-carry`, `screen`) then go through `WgpuRenderer` and its normal texture bindings, dispatch, synchronization
and readback, compared byte-for-byte with the CPU reference. Check `sdmc:/switch/euphoria/gpu-scene.log` for
`PASS wgpu scene vectors`, `engine ready: wgpu exact` and `first game frame submitted`. Remove `gpu-check`
after testing. On failure the log records `FAIL ...` (or the name of the last vector reached) alongside any deko3d
debug callback messages; keep it together with `sdmc:/switch/euphoria/error.txt` and fall back with the `-soft.nsp`
above. Once the self-check passes, verify title, settings, dialogue, transitions, CG gallery, thumbnails, load,
dock/undock resolution changes and suspend/resume on the same build.

### Software and native probe variants

The software variants use `SoftRenderer` and the direct deko3d `DkPresenter` (`switch/src/dk_present/`):

- `switch/build.rs` runs devkitPro `uam` (override path with `UAM`) on `switch/shaders/present.vert` and
  `present.frag` and embeds the `.dksh` modules via `include_bytes!`. `libdeko3d.a` is linked with `libnx`
  (`static=deko3d`, `dylib=nx` on Horizon); no wgpu or Rust HAL is linked on Switch.
- The `RGBA8_Unorm` `engine.last_surface` uploads through a linear staging `DkMemBlock` and
  `dkCmdBufCopyBufferToImage` into a per-slot `DkImage` sampled with `DkFilter_Linear` (mip none,
  `ClampToEdge`) via `textureLod` in `present.frag`.
- Swapchain on default `nwindow`: `DkImageFormat_RGBA8_Unorm`, 3 backbuffers, `DkImageFlags_UsageRender |
  DkImageFlags_UsagePresent | DkImageFlags_HwCompression`, swap interval 1. Each frame clears to opaque black
  and draws the scene quad into `fit_viewport`'s 4:3 letterbox rect (e.g. 960×720 centered on 1280×720).
  Vertex shader derives clip positions/UVs from `gl_VertexID` (3-vertex triangle strip, no vertex buffers).
- Baked arrow/hand cursor textures are premultiplied once on CPU at startup and drawn as a second quad with
  premultiplied blending (`One` / `InvSrcAlpha`).
- Three frame slots each own a `DkCmdBuf` (1 MiB `CpuUncached | GpuCached` memblock), scene texture, staging
  memblock, and `DkFence`. Slot reuse waits on its fence (`dkFenceWait`) then calls `dkCmdBufClear`. Window
  size is checked via `window_size()` (`nwindowGetDimensions`) each tick and rebuilds the swapchain on change.

## Exact GPU probe

Build an instrumented Switch package using the usual local packaging prerequisites:

```bash
EUPHORIA_GPU_PROBE=1 bash tools/build/build-switch.sh
```

The package name ends in `-gpu-probe.nsp` and uses the same title ID as the regular build.
The container runs `shader-dksh` with devkitPro `uam` before the Horizon build. To audit shaders separately:

```bash
UAM=/opt/devkitpro/tools/bin/uam cargo run --locked -p yu-render --features backend-wgpu \
    --bin shader-dksh -- target/switch-probe-shaders
cargo test --locked --manifest-path switch/Cargo.toml --features gpu-probe --test dk_present
```

For a manual Horizon cross-build, export `YU_DKSH_DIR` pointing at that output and pass `--features gpu-probe`.
The six exact stages have project budgets of 32 KiB code, 64 GPRs and 4 KiB scratch per warp each. The probe
uses the desktop WGSL, parameter layout and dispatch order with native deko3d bindings. Before the splash,
it compares six offscreen RGBA8 results against CPU row streams: copy, lookup, mask, mask carry, pixel-alpha
carry and Screen. Each dispatch sequence has a two-second fence wait. Inspect
`sdmc:/switch/euphoria/gpu-probe.log` for `PASS all exact kernels`; on failure collect the last marker and
`error.txt`. After a pass, gameplay uses the software scene compositor described above.

## Switch host/libnx integration

- `switch/src/horizon.rs` (`switch/src/horizon/`) holds libnx OS bindings (`RomFs` in `romfs.rs`,
  `SystemSave`/`commit_save_device` — see `crates/yu-save/src/horizon.rs` `#[link(name = "nx")]` — plus
  `install_exception_handler` and `InputDevices`). Horizon save commits call `fsdevCommitDevice("save")`
  directly via FFI in `crates/yu-save/src/horizon.rs` (safe wrapper `commit_save_device` used by
  `yu-save/src/fs.rs`); `yu-save` itself does not depend on `euphoria-switch`.
  `horizon::random` and `horizon::sysconf` provide `getrandom` 0.2/0.3 custom backends and `sysconf`.
  Pad/touch hardware polling is in `switch/src/horizon/pad.rs` (`pad/platform.rs` libnx init) and `touch.rs`,
  decoded in `switch/src/gamepad.rs`, polled via `InputDevices::poll()` in `switch/src/display.rs`. Audio
  (`switch/src/audio/output.rs`, `audio/queue.rs`) uses libnx `audout` FFI (`AudioOut` PCM16, 48 kHz, 2 channels);
  no SDL2 or C sources are built.
- `switch/build.rs` compresses `OPPOSans.ttf`, `MiSans.ttf`, and `OPPOSerif.ttf` with zlib into `OUT_DIR`;
  `host_fonts` in `switch/src/lib.rs` decompresses them once into a cached `OnceLock` of `Arc<Vec<u8>>` and
  passes them (`host_fonts_only: true`) into `yu_host::create_engine_configured`. Compressing shrinks the
  NSO `.rodata` section loaded by the system loader, and caching avoids re-copying ~79 MiB per engine build.
- `switch/src/app.rs` presents the embedded `localization/assets/cgsys/splash.png` before mounting saves/RomFS.
  `SplashGate` holds it while game frames are black. GPU mode checks rendered screen textures during startup,
  then presents the live GPU target. Software mode checks and presents `engine.last_surface`.
- Horizon-only modules in `switch` (`app`, `display`, `dk_present::{gpu,ffi}`, libnx FFI in `horizon/`) are
  gated on `target_os = "horizon"`. Pure logic (`horizon::{focus,pad,touch,swkbd,swkbd_abi}` types,
  `display_flow`, `app_flow`, `dialogs`, `dk_present::{dksh,geometry}`) runs on host targets:
  `cargo test --manifest-path switch/Cargo.toml --tests --locked --no-fail-fast` (Linux needs
  `libfreetype-dev pkg-config`). `switch/tests/switch_real_game_input.rs` is `#[ignore]`d and needs
  `game/pac/bn.ypf`: run it with `-- --ignored --test-threads=1` to drive Plus/B/X and touch-click START into
  gameplay and System Menu.

## Crash and debug logs

Rust panics and fatal CPU exceptions (`switch/src/horizon/exception.rs`) write `sdmc:/switch/euphoria/error.txt`
in both profiles. Runtime `FileLogger` (`switch/src/logger.rs`) is debug-only: release builds never create or
append `switch.log` (`debug_logging_enabled()` is `false`, `log` built with `release_max_level_off`); debug
builds append to `sdmc:/switch/euphoria/switch.log` (override `EUPHORIA_SWITCH_LOG`). See
[CONFIGURATION.md](CONFIGURATION.md) for details.
