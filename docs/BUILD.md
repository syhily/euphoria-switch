# Build and packaging

## Entry points

| Command | Result |
| --- | --- |
| `./switch/docker-build.sh` | Builds inside the `euphoria-switch-devkit` Docker image and packages an NSP. |
| `./switch/build.sh` | Runs inside the container (or a devkitPro environment); the actual build and packaging steps. |
| `./switch/review.sh` | Builds `yu-translate` on first run and opens Review; forwards all arguments to `yu-translate review`. |

Environment variables:

| Variable | Meaning |
| --- | --- |
| `SWITCH_KEYSET` | Path to `prod.keys` (defaults to `$HOME/.switch/prod.keys`). |
| `EUPHORIA_BUNDLE_GAME` | `1` embeds `game/` in the NSP; `0` builds a program-only NSP; `auto` decides from `game/pac`. |
| `EUPHORIA_AOT` | `auto` generates native blocks if `game/pac/bn.ypf` is present. `1` requires local scripts; `0` builds the interpreter for comparison. |

Output: `dist/euphoria-switch.nsp`.

## Repository layout

All Rust code lives under `engine/` (the cargo workspace); `switch/` holds the NSP packaging entry
points, build container definition and assets.

```text
engine/                 cargo workspace: crates/, third_party/, env.sh, rust-toolchain.toml, targets/
switch/                 build.sh, review.sh, docker-build.sh, Dockerfile, assets/ (fonts, translate, licenses, resources)
switch/tools/dksh/      build-time shader compiler (naga -> GLSL -> uam -> DKSH)
switch/tools/decrypt/   analysis tools for the original localization patch
engine/crates/yu-translate/ localization QA and review tools
docs/                   manuals and design notes
```

## Build steps

`switch/build.sh` performs, in order:

1. **Environment** — `engine/env.sh` pins the Rust nightly (`engine/rust-toolchain.toml`), exports
   target-specific compiler variables, and prepares the `-Zbuild-std` source tree.
2. **libc bootstrap** — `engine/tools/libc-bootstrap.sh` fetches the pinned upstream rust-libc
   release from crates.io and applies `engine/third_party/libc-switch.patch`. No vendored libc
   source is stored in the repository; see [PATCHES-libc.md](PATCHES-libc.md).
3. **uam bootstrap** — `engine/tools/uam-bootstrap.sh` fetches devkitPro/uam at the pinned commit,
   applies the 32KB `engine/third_party/uam-switch.patch`, and restores the generated parser
   sources from `engine/third_party/uam-generated/`.
4. **Shader precompilation** — `switch/tools/dksh` compiles every `.wgsl` file under
   `engine/crates/yu-render/src/wgpu/shaders/` (with the declared override matrices) into
   `target/dksh/*.dksh` plus `manifest.tsv`. Any shader error fails the build.
5. **Script AOT and game build** — `yu-aot` emits `target/yu-native.yuir` (the execution plans for all
   available scripts) and `target/yu-native.rs` (native blocks and loops selected using the execution
   counts in `switch/tools/script-aot/hot.tsv`). `YU_AOT_RS` selects the pair at compile time. The VM
   checks the command ABI, script and plan digests before using the embedded plans. Incompatible
   scripts are lowered locally. Hot forward links are installed only when every reachable target
   validates. Regenerate the Rust/IR pair after changing the generator. Capped execution and command
   tracing bypass native blocks; `--native-profile` preserves direct and indirect dispatch. The target
   command is `cargo build -p yu-host-switch --bin euphoria-switch --release` for the custom
   `aarch64-nintendo-switch-newlib` target with `-Zbuild-std`.
6. **Packaging** — `hacbrewpack` assembles the NSP: the executable, NACP/NPDM metadata, licenses,
   the precompiled shaders under `romfs:/shaders/`, the localization assets (`resources/`,
   `subtitles/`, packed `translate.json`, `sjis_ext.bin`) under `romfs:/game/`, and, when bundling
   the game, `pac/` and `ys*.dat`.

The runtime loads DKSH by SHA-256 of the generated GLSL; a missing entry is reported in
`sdmc:/switch/euphoria/error.txt` rather than falling back to runtime compilation. See
[SHADER-SMOKE.md](SHADER-SMOKE.md).

## Container

`switch/Dockerfile` is based on `devkitpro/devkita64`, installs deko3d, `hacbrewpack` at a pinned
commit, and the Rust nightly with `rust-src`. `docker-build.sh` mounts the repository at `/work`,
keeps the cargo cache in `target/cargo-home`, and passes `prod.keys` read-only.

## Toolchain and target

- `engine/rust-toolchain.toml`: nightly with `rust-src` (needed for `-Zbuild-std`).
- `engine/targets/aarch64-nintendo-switch-newlib.json`: the custom target spec.
- `engine/env.sh`: `BUILD_STD` (`-Zbuild-std=std,panic_abort -Zjson-target-spec --target ...`) and
  target-suffixed `CC`/`CXX`/`AR`/`PKG_CONFIG` variables, so host-side build scripts keep using
  the native compiler.

## Third-party maintenance

- libc: `engine/tools/update-libc.sh <tag>` verifies the patch against a newer release.
- uam: pinned commit in `engine/tools/uam-bootstrap.sh`; the patch is applied on top.
- wgpu: an ordinary crates.io dependency; the deko3d backend is first-party. See
  [DEKO3D-PORT.md](DEKO3D-PORT.md).
