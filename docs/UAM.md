# Precompiled shaders and libuam

The NSP ships every shader the deko3d backend can request as a precompiled DKSH file. Files are
committed under `switch/shaders/` and packaged into `romfs:/shaders/`; building the NSP never runs a
shader compiler.

The compiler is [`syhily/libuam`](https://github.com/syhily/libuam): devkitPro/uam 1.1.0 (`5a5afc2`)
plus the SwitchWakerHD patch set from [nx-mod/wotlk-nx](https://github.com/nx-mod/wotlk-nx)
(`third_party/uam`, branch `switch`, `d26e8a59`) and the C API of
[averne/libuam](https://github.com/averne/libuam). The `libuam` repository's PATCHES document describes the patches; the
pinned
commit is `LIBUAM_COMMIT` in `switch/uam/Dockerfile`.

## The committed set

`switch/shaders/manifest.tsv` has one line per stage mapping `SHA-256(generated GLSL)` (the stage `key`)
to `<key>.dksh`. Horizon composites with fragment quad pipelines (`RenderTuning::exact_compute = false`
and `text_gpu = false` in `yu_host::create_engine_configured`), so the manifest contains only the quad
graphics stages, their helper fragment shaders, and the small `text_glyph` compute stage (kept for deko3d
compute pipeline coverage); the 1.1 MiB `exact_compose` compute kernel and unused transition compute-era
shaders are not shipped. At runtime on Horizon, the `deko3d`
module of `euphoria-switch` (`switch/src/deko3d.rs`, `switch/src/deko3d/`) builds the GLSL for each
pipeline stage (`yu_shader::pipeline::build_stage`), hashes it,
looks the hash up in `romfs:/shaders/manifest.tsv`, and loads the `.dksh` file; on a miss it returns a
wgpu `Linkage` error naming `precompiled DKSH <key> missing (romfs:/shaders/manifest.tsv)`, which reaches
`sdmc:/switch/euphoria/error.txt` through wgpu's pipeline-creation error reporting
(`switch/src/deko3d/pipeline/shader.rs`).

Before compiling the game, `tools/build/build-switch.sh` runs `shader-dksh-check` (`yu-render`, `backend-wgpu`
feature). It regenerates every stage's GLSL with `naga` (no shader compiler needed) and fails if any
generated stage is missing from `switch/shaders/manifest.tsv` or any listed `.dksh` file is stale (it also
rejects duplicate keys, duplicate filenames, and manifest rows whose `.dksh` file is absent):

```text
Error: "switch/shaders is out of date: 1 missing stage(s) (<key>) and 1 stale stage(s); run ./switch/uam/docker-build.sh"
```

A stage is one entry point of one pipeline variant. `pipeline_programs()` in
`crates/yu-render/src/wgpu/shader_specs.rs` enumerates the precompiled variants and their override
constants (`SRC_MODE` in `crates/yu-render/src/wgpu/pipelines.rs` `QUAD_SRC_MODES` for `quad`), and
`collect_program_stages()` deduplicates them by GLSL hash. Per-stage GLSL generation lives in
`crates/yu-shader/src/pipeline.rs` (`build_stage`).

Shader sources sit in `crates/yu-render/src/wgpu/shaders/`: ten standalone WGSL files included by
`shaders.rs` (`quad`, `scale_psb`, `scale_psa`, `paint`, `lerp`, `transition`, `merge`, `composite`,
`transform`, `resample`) plus `present.wgsl` (`PRESENT_WGSL`) and `text_glyph.wgsl` (`TEXT_GLYPH_WGSL`)
in `shader_specs.rs`. `quad.wgsl` expands to its `QUAD_SRC_MODES` entries; its vertex stage has no
override-dependent code, so naga override processing folds all vertex variants to one GLSL hash.
`pipeline_programs()` therefore yields 28 unique stages (`quad` vertex and fragment stages for the 12
`QUAD_SRC_MODES` entries, the helper graphics stages, and the 1 `text_glyph` compute stage), totaling
about 144 KiB of DKSH files. The `exact_compose` compute WGSL is still concatenated by
`crates/yu-render/build.rs` for desktop (`exact_compute = true`), but is not part of the Switch DKSH set.
`engine_row_lib.wgsl` and `engine_row_dispatch.wgsl` are separate row-kernel reference fragments used by
`crates/yu-render/tests/wgpu/engine_row_wgsl.rs` for GPU row-kernel vector tests. Regenerate after editing
any shipped `.wgsl` file, `shader_specs.rs`, `pipelines.rs` (`src_mode`/`QUAD_SRC_MODES`),
`crates/yu-shader/src/lib.rs` or `pipeline.rs`, the `naga` version, or `LIBUAM_COMMIT`.

## Regenerating the set

```bash
./switch/uam/docker-build.sh
```

Requires only Docker. `switch/uam/docker-build.sh` builds `switch/uam/Dockerfile` as an untagged image
(BuildKit caches its layers), runs it as the invoking user with `target/cargo-home` as cargo cache, and
removes the container. Inside the container:

1. The base layer is `ubuntu:latest` with meson, ninja, bison, flex, `python3-mako`, FreeType dev
   headers (`libfreetype-dev`), and the Rust `nightly-2026-11-25` toolchain from `rust-toolchain.toml`
   (with `rust-src`).
2. `$LIBUAM_REPO` (default `syhily/libuam`) is cloned at `LIBUAM_COMMIT` and built with meson
   (`--prefix=/usr --libdir=lib`) and installed with `DESTDIR=/opt/libuam/dist` (`usr/lib/libuam.a`,
   `usr/include/libuam/libuam.h`), and its source and build trees are discarded. The image sets
   `LIBUAM_DIR=/opt/libuam/dist/usr`.
3. `switch/uam/build.sh` runs
   `cargo run --locked --release --quiet -p yu-render --features shader-compiler --bin shader-dksh -- <tmpdir>`
   with `LIBUAM_DIR` pointing at the libuam install prefix. `shader-dksh` compiles all stages in one
   process through the C API and writes `<key>.dksh` plus `manifest.tsv` (`<key>\t<key>.dksh`); the script
   deletes old `switch/shaders/*.dksh` and `manifest.tsv` and copies in the fresh files. `LIBUAM_REPO` and
   `LIBUAM_COMMIT` environment variables are forwarded as `--build-arg` to `docker build`.

`LIBUAM_REPO` and `LIBUAM_COMMIT` environment variables override the Dockerfile defaults. Repeated runs
produce byte-identical files. Commit regenerated files together with the change that required them.

## Changing the compiler

Edit the compiler in `syhily/libuam`, push a commit, and test it without editing `Dockerfile` first:

```bash
LIBUAM_REPO=<owner>/<repo> LIBUAM_COMMIT=<commit> ./switch/uam/docker-build.sh
```

Run the [hardware check](#hardware-check) on the resulting NSP before committing the new shaders,
because a compiler change can alter the scheduling words of every DKSH file. To adopt the commit
permanently, update `LIBUAM_COMMIT` in `switch/uam/Dockerfile` and regenerate once more without the
environment overrides.

`libuam.h` (C) and `uam_api.h` (C++) are single-threaded and need a large stack for deep parser and
`nv50_ir` recursion, so `yu_shader::uam` runs compiles on an 8 MB worker thread. Unpatched upstream uam
is not usable here: without the SwitchWakerHD patches its scheduler reads uninitialized memory
(non-deterministic output) and compiling multiple shaders in one process corrupts the heap.

## Hardware check

Install the NSP on a Switch and exercise, in order:

1. Boot / title screen — `quad` (`vs_main`/`fs_main`) blend variants (`QUAD_SRC_MODES` `SRC_MODE`
   variants) and `present` (`present.wgsl`).
2. Settings font dropdown hover — `quad` `Subtract` `SRC_MODE` (`3` or `4`, normal alpha blend of
   `max(src - (1 - w), 0)`) plus text preview passes.
3. Dialogue advance with text — `quad` overlay passes (CPU text composition on Horizon; `text_glyph`
   compute stage is shipped for deko3d compute compatibility but not used by default).
4. CG / gallery and image scaling — `scale_psa`, `scale_psb`, `resample`, and `quad` `Multiply`/`Screen`/
   `Exclusion` variants over multi-layer screens.
5. Transition effects — `transition` (`fs_main`) and `lerp`.
6. Save / load (thumbnail capture) and CGACT filters — `composite`, `merge` (layer merge), `paint`,
   `transform`.

Afterward inspect `sdmc:/switch/euphoria/error.txt` for `precompiled DKSH ... missing` (the message
contains the 64-hex-character stage hash key, not the GLSL text). An absent `error.txt` and no crash mean
every pipeline built during the run found its precompiled shader. For a missing hash, reproduce the same
path by running `cargo run --locked -p yu-render --features backend-wgpu --bin shader-dksh-check -- switch/shaders`
(builds `target/debug/shader-dksh-check`; `tools/build/build-switch.sh` runs the same command with `--release`,
which builds into `target/release/`) to identify the missing stage, check its
`PipelineProgram` / `StageProgram` entry and override constants in
`crates/yu-render/src/wgpu/shader_specs.rs`, rerun `./switch/uam/docker-build.sh`, and rebuild the NSP.

## Without Docker

`shader-dksh` links the libuam prefix in `LIBUAM_DIR` (holding `lib/libuam.a` and `include/libuam/libuam.h`).
With git, meson, ninja, bison, flex, FreeType dev headers (`libfreetype-dev`), `python3-mako`, and the pinned
Rust nightly installed:

```bash
git clone https://github.com/syhily/libuam /tmp/libuam
git -C /tmp/libuam checkout 4f83d77a5459a0d68c9d2a3bb704ee0d4ea7d0b5  # or another LIBUAM_COMMIT
meson setup /tmp/libuam-build /tmp/libuam --buildtype=release --prefix=/usr --libdir=lib
ninja -C /tmp/libuam-build
meson install -C /tmp/libuam-build --destdir=/tmp/libuam-dist --no-rebuild
LIBUAM_DIR=/tmp/libuam-dist/usr \
  cargo run --locked --release -p yu-render --features shader-compiler --bin shader-dksh -- /tmp/dksh-out
```

Copy `/tmp/dksh-out/*.dksh` and `/tmp/dksh-out/manifest.tsv` into `switch/shaders/` after reviewing them.
