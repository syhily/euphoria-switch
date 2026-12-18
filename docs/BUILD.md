# Build and packaging

## Entry points

| Command | Result |
| --- | --- |
| `./tools/build/docker-build.sh` | Builds inside the `euphoria-switch-devkit` Docker image and packages an NSP. |
| `./tools/build/build.sh` | Runs inside the container (or a devkitPro environment); the actual build and packaging steps. |
| `./tools/build/review.sh` | Builds `yu-translate` on first run and opens Review; forwards all arguments to `yu-translate review`. |

Environment variables:

| Variable | Meaning |
| --- | --- |
| `SWITCH_KEYSET` | Path to `prod.keys` (defaults to `$HOME/.switch/prod.keys`). |
| `EUPHORIA_BUNDLE_GAME` | `1` embeds `game/` in the NSP; `0` builds a program-only NSP; `auto` decides from `game/pac`. |
| `EUPHORIA_AOT` | `auto` generates native blocks if `game/pac/bn.ypf` is present. `1` requires local scripts; `0` builds the interpreter for comparison. |

Output: `dist/euphoria-switch.nsp`.

## Repository layout

The repository root is the cargo workspace; `tools/build/` holds the Switch build and packaging entry
points with their container definition, and `switch/` holds the inputs they package.

```text
crates/                 cargo workspace members, one yu-* crate per concern
docs/                   manuals and design notes
.pre-commit-config.yaml pre-commit hook definitions
switch/                 application.json, icon.jpg, assets/ (localized cg/cgsys), fonts/, translate/, licenses/, subtitles/,
                        shaders/ (the committed DKSH set)
third_party/            the libc Switch patch and the bootstrapped libc source
tools/                  build/ (env.sh, build.sh, docker-build.sh, Dockerfile, review.sh), uam/ (libuam
                        image and shader regeneration), decrypt/, libc bootstrap script, license generator,
                        layout check
```

## Build steps

`tools/build/build.sh` performs, in order:

1. **Environment** — `tools/build/env.sh` pins the Rust nightly (`rust-toolchain.toml`), exports
   target-specific compiler variables, and prepares the `-Zbuild-std` source tree.
2. **libc bootstrap** — `tools/libc-bootstrap.sh` fetches the pinned upstream rust-libc
   release from crates.io and applies `third_party/libc-switch.patch`. No vendored libc
   source is stored in the repository; see [PATCHES-libc.md](PATCHES-libc.md).
3. **Shader check** — `dksh-check` (`yu-shader`, `check` feature) regenerates the GLSL of every
   `.wgsl` shader and override variant, hashes it, and verifies that `switch/shaders/` holds
   exactly that set of DKSH files. A missing or stale entry fails the build; the set is
   regenerated with `./tools/uam/docker-build.sh` (see [UAM.md](UAM.md)).
4. **Shader precompilation** — the `dksh` binary in `yu-shader` compiles every `.wgsl` file under
   `crates/yu-render/src/wgpu/shaders/` (with the declared override matrices) into
   `target/dksh/*.dksh` plus `manifest.tsv`. Any shader error fails the build.
5. **Script AOT and game build** — `yu-aot` emits `target/yu-native.yuir` (the execution plans for all
   available scripts) and `target/yu-native.rs` (native blocks and loops selected using the execution
   counts in `crates/yu-aot/src/hot.tsv`). `YU_AOT_RS` selects the pair at compile time. The VM
   checks the command ABI, script and plan digests before using the embedded plans. Incompatible
   scripts are lowered locally. Hot forward links are installed only when every reachable target
   validates. Regenerate the Rust/IR pair after changing the generator. Capped execution and command
   tracing bypass native blocks; `--native-profile` preserves direct and indirect dispatch. The target
   command is `cargo build -p yu-host --bin euphoria-switch --release` for the custom
   `aarch64-nintendo-switch-newlib` target with `-Zbuild-std`.
6. **Packaging** — `hacbrewpack` assembles the NSP: the executable, NACP/NPDM metadata, licenses,
   the precompiled shaders from `switch/shaders/` under `romfs:/shaders/`, the localization assets (`resources/`,
   `subtitles/`, packed `translate.json`, `sjis_ext.bin`) under `romfs:/game/`, and, when bundling
   the game, `pac/` and `ys*.dat`.

The runtime loads DKSH by SHA-256 of the generated GLSL; a missing entry is reported in
`sdmc:/switch/euphoria/error.txt` rather than falling back to runtime compilation. See
[UAM.md](UAM.md#hardware-check).

## Container

`tools/build/Dockerfile` is based on `devkitpro/devkita64`, installs deko3d, `hacbrewpack` at a pinned
commit, and the Rust nightly with `rust-src`. `docker-build.sh` mounts the repository at `/work`,
keeps the cargo cache in `target/cargo-home`, and passes `prod.keys` read-only. This image
has no shader compiler: it only verifies and packages `switch/shaders/`. Regenerating the
shaders uses the separate `tools/uam/Dockerfile` image; see [UAM.md](UAM.md).

## Toolchain and target

- `rust-toolchain.toml`: nightly with `rust-src` (needed for `-Zbuild-std`).
- `switch/aarch64-nintendo-switch-newlib.json`: the custom target spec; `--target` takes its path and the
  file name fixes the target name used for `target/aarch64-nintendo-switch-newlib/` and the
  `CARGO_TARGET_AARCH64_NINTENDO_SWITCH_NEWLIB_*` variables.
- `tools/build/env.sh`: `BUILD_STD` (`-Zbuild-std=std,panic_abort -Zjson-target-spec --target ...`) and
  target-suffixed `CC`/`CXX`/`AR`/`PKG_CONFIG` variables, so host-side build scripts keep using
  the native compiler.

## Third-party maintenance

- libc: `tools/update-libc.sh <tag>` verifies the patch against a newer release.
- uam: `syhily/libuam` at the commit pinned in `tools/uam/Dockerfile`; its DKSH output is
  committed under `switch/shaders/`. [UAM.md](UAM.md) covers regeneration and bumps.
- wgpu: an ordinary crates.io dependency; the deko3d backend is first-party. See
  [DEKO3D-PORT.md](DEKO3D-PORT.md).
- SDL2: the `sdl2` crate (features `static-link` and `use-pkgconfig`) links devkitPro's `switch-sdl2`
  static library; its build script is the consumer of the `PKG_CONFIG_aarch64_nintendo_switch_newlib`
  variable exported by `tools/build/env.sh`.
  The port only delivers touch events while an SDL window exists, so `yu-host` opens a 1280x720
  window next to its deko3d surface.
