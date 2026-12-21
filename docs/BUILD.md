# Build and packaging

## Entry points

| Command | Result |
| --- | --- |
| `./tools/build/docker-build.sh` | Builds the `euphoria-switch-devkit` image and runs `tools/build/build.sh` inside it. |
| `./tools/build/build.sh` | Actual build and packaging steps, run inside the container or a devkitPro shell. |
| `./tools/build/review.sh` | Builds `yu-translate` into `target/fast/` when stale and runs `yu-translate review`. |

| Variable | Default | Meaning |
| --- | --- | --- |
| `SWITCH_KEYSET` | `$HOME/.switch/prod.keys` | Path to `prod.keys`; mounted read-only into Docker. |
| `EUPHORIA_BUNDLE_GAME` | `auto` | `1` embeds `game/pac` and `ys*.dat` in the NSP, `0` omits them, `auto` bundles when `game/pac` exists. |
| `EUPHORIA_AOT` | `auto` | `1` builds native script plans (requires `game/pac/bn.ypf`), `0` builds the interpreter-only binary, `auto` enables AOT when `game/pac/bn.ypf` exists. |

Output: `dist/euphoria-switch.nsp` and `dist/euphoria-switch.nacp`.

For a program-only build (`EUPHORIA_BUNDLE_GAME=0`), copy `game/` to
`sdmc:/switch/euphoria/game/` on the SD card.

## Repository layout

The repository root is the Cargo workspace. `tools/build/` holds the container definition and build
scripts; `switch/` holds the inputs they package:

```text
crates/                  Cargo workspace members (`yu-*` crates)
switch/                  application.json, icon.jpg, assets/, fonts/, licenses/, subtitles/,
                         translate/, sjis_ext.bin, aarch64-nintendo-switch-newlib.json,
                         shaders/ (committed DKSH set and manifest.tsv)
tools/build/             Dockerfile, env.sh, build.sh, docker-build.sh, review.sh
tools/uam/               libuam image and shader regeneration (see UAM.md)
tools/decrypt/           Offline localization-patch decryption helpers (see DECRYPT.md)
```

`tools/build/build.sh` passes extra command-line arguments (`"$@"`) to `cargo build`; `docker-build.sh`
forwards its arguments to `build.sh`. `docker-build.sh` requires a readable `SWITCH_KEYSET` before starting
Docker.

## Build steps

`tools/build/build.sh` runs in this order:

1. **Environment** (`tools/build/env.sh`): pins `nightly-2026-11-25`, exports devkitA64 `CC`/`CXX`/`AR`/
   `PKG_CONFIG` and `CFLAGS`/`CXXFLAGS`, prepares the patched `libc` copy of the toolchain's `library/`
   for `-Zbuild-std` ([PATCHES-libc.md](PATCHES-libc.md)), and sets `BUILD_STD` to
   `-Zbuild-std=std,panic_abort -Zjson-target-spec --target switch/aarch64-nintendo-switch-newlib.json`
   plus target `RUSTFLAGS`.
2. **Shader check**: runs `shader-dksh-check` (`yu-render`, `backend-wgpu` feature) to regenerate the
   GLSL of every stage and override variant and verify that `switch/shaders/` matches it
   ([UAM.md](UAM.md)).
3. **Script AOT** (when enabled): runs `yu-aot` from the `yu-vm` crate
   (`cargo run --locked -p yu-vm --bin yu-aot -- game target/yu-native.rs`), which reads the built-in
   `crates/yu-vm/src/bin/aot/hot.tsv` profile (an optional third argument overrides the profile path). This writes
   `target/yu-native.rs` and `target/yu-native.yuir`; `YU_AOT_RS` points at the `.rs` file and enables the
   `yu_aot` cfg in both `crates/yu-vm/build.rs` and `crates/yu-model/build.rs`, which embed and digest-check
   the archive and native code. At runtime each script's archive is checked against its fingerprint, SHA-256,
   window count, and ABI before use; scripts that fail validation or are marked `data_loose` are lowered at
   runtime through the portable IR plan path instead.
4. **Compile**: `cargo build -p yu-host --bin euphoria-switch --release --no-default-features $BUILD_STD`
   (unsetting `YU_AOT_RS` afterwards).
5. **Package**:
   - `nacptool` writes `dist/euphoria-switch.nacp` (title `euphoria HDリマスター`, author `CLOCKUP`,
     version `2.0.0`, title ID `05E0F0A100000000`).
   - `elf2nso` and `npdmtool` populate `exefs/`; `switch/icon.jpg` becomes the control icon.
   - RomFS staging: `switch/shaders/` (`manifest.tsv` and `*.dksh`) → `shaders/`,
     `LICENSE`/`NOTICE`/`switch/licenses/` → `licenses/`, `switch/fonts/*.ttf` → `fonts/`,
     `switch/assets/` (if present) → `game/resources/`, `switch/subtitles/` (if present) →
     `game/subtitles/`, `switch/ysbin/` (if present) → `game/ysbin/`, `switch/sjis_ext.bin` →
     `game/sjis_ext.bin`, and packed `switch/translate/` → `game/translate.json` (via `pack-translation`).
     With `EUPHORIA_BUNDLE_GAME=1`, `game/pac/` (excluding `.DS_Store` and `*.bak`) and
     `game/yscfg.dat`/`game/yssfs.dat` (if present) go to `game/`. Bundling requires `game/pac/` to exist.
   - `hacbrewpack` assembles the NSP and moves it to `dist/euphoria-switch.nsp`.

At runtime the renderer looks up each shader by the SHA-256 of its generated GLSL in
`romfs:/shaders/manifest.tsv` (`crates/yu-backend-deko3d/src/pipeline/shader.rs`). There is no runtime shader
compiler fallback: a missing DKSH entry fails pipeline linkage, which wgpu reports as a validation/pipeline
creation error; pipeline-creation and uncaptured wgpu errors, Rust panics, and fatal CPU
exceptions (`crates/yu-horizon/src/exception.rs`) are written to
`sdmc:/switch/euphoria/error.txt` on Horizon ([UAM.md](UAM.md#hardware-check)).

## Container

`tools/build/Dockerfile` extends `devkitpro/devkita64:20260219`, installs
`deko3d`, host `libfreetype-dev`/`pkg-config` (needed when host-side build helpers such as
`pack-translation` link `freetype-sys` during `build.sh`), builds `hacBrewPack` at `HACBREWPACK_COMMIT`, and
installs the pinned nightly with `rust-src`.
`docker-build.sh` mounts the repository at `/work`, keeps the cargo registry cache in
`target/cargo-home`, and passes `SWITCH_KEYSET` read-only at `/run/euphoria-switch/prod.keys`. The build
image contains no shader compiler; shader regeneration uses the separate `tools/uam/Dockerfile` image.

## Third-party dependencies

- **libc**: `switch` branch of `syhily/rust-libc`, pinned in `Cargo.lock` and patched via
  `[patch.crates-io]`. See [PATCHES-libc.md](PATCHES-libc.md).
- **uam (shaders)**: `syhily/libuam` at `LIBUAM_COMMIT` in `tools/uam/Dockerfile`; DKSH outputs are
  committed under `switch/shaders/`. See [UAM.md](UAM.md).
- **wgpu / deko3d**: `wgpu` 31 and `wgpu-hal` 31 are crates.io dependencies. `wgpu` is pulled by
  `yu-render`'s `backend-wgpu` feature (and by `yu-host`/`yu-engine`) with default features on;
  `yu-backend-deko3d` uses `wgpu-hal` and `wgpu-types` with `default-features = false` (and `wgpu` with
  default features under target Horizon dependency); the workspace member `yu-backend-deko3d` is the first-party
  `wgpu-hal` backend on deko3d. On Horizon, `yu-render` depends on `yu-backend-deko3d` and
  `crates/yu-render/src/wgpu/device/context.rs` builds its wgpu `Instance` from
  `yu_backend_deko3d::into_wgpu_instance`. `yu-backend-deko3d` itself depends on `yu-shader` for GLSL-to-DKSH
  stage keys and sampling metadata.
- **SDL2**: `sdl2` 0.39 (`static-link`, `use-pkgconfig`, Horizon-only target dependency of `yu-host`) links
  devkitPro's `switch-sdl2` through `PKG_CONFIG_aarch64_nintendo_switch_newlib` from `env.sh`. SDL2 only
  delivers touch events while an SDL window exists, so `yu-host` creates a 1280×720 `opengl` SDL window
  (`crates/yu-host/src/sdl/display.rs:69`) alongside its deko3d surface; `run()` passes 1024×768 as the
game viewport size to `Display::new` (`crates/yu-host/src/run.rs:61`) for aspect-fit viewport mapping.
