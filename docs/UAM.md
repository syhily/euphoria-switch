# Precompiled shaders and libuam

The NSP ships every shader the deko3d backend can request as a precompiled DKSH file. Files are
committed under `switch/shaders/` and packaged into `romfs:/shaders/`; building the NSP never runs a
shader compiler.

The compiler is [`syhily/libuam`](https://github.com/syhily/libuam): devkitPro/uam 1.1.0 (`5a5afc2`)
plus the SwitchWakerHD patch set from [nx-mod/wotlk-nx](https://github.com/nx-mod/wotlk-nx)
(`third_party/uam`, branch `switch`, `d26e8a59`) and the C API of
[averne/libuam](https://github.com/averne/libuam). The `libuam` repository's PATCHES document describes the patches; the pinned
commit is `LIBUAM_COMMIT` in `tools/uam/Dockerfile`.

## The committed set

`switch/shaders/manifest.tsv` has one line per stage mapping `SHA-256(generated GLSL)` to its `.dksh`
filename: 44 stages from the 15 `.wgsl` files in `crates/yu-render/src/wgpu/shaders/`, backed by 28
distinct `.dksh` files. The runtime hashes the GLSL it generates and reports a miss in
`sdmc:/switch/euphoria/error.txt`.

Before compiling the game, `tools/build/build.sh` runs `dksh-check` (`yu-shader`, `check` feature).
It regenerates every stage's GLSL with `naga` (no shader compiler needed) and fails if
`switch/shaders/` does not contain exactly that manifest and file set:

```text
Error: "switch/shaders is out of date: 1 changed shader source file(s) (crates/yu-render/src/wgpu/shaders/lerp.wgsl)
and 0 stale stage(s); run ./tools/uam/docker-build.sh"
```

A stage is one entry point of one variant of a `.wgsl` file, expanded over the override domains in
`crates/yu-shader/src/stages.rs`. An override declared without a domain there fails the check, so new
shaders cannot be omitted silently. Regenerate after editing a `.wgsl` file, the GLSL adaptation in
`crates/yu-shader/src/lib.rs`, `crates/yu-shader/src/stages.rs`, the `naga` version, or `LIBUAM_COMMIT`.

## Regenerating the set

```bash
./tools/uam/docker-build.sh
```

Requires only Docker. `tools/uam/docker-build.sh` builds `tools/uam/Dockerfile` as an untagged image
(BuildKit caches its layers), runs it as the invoking user with `target/cargo-home` as cargo cache, and
removes the container. Inside the container:

1. The base layer has Debian, meson, bison, flex, `python3-mako`, and the Rust nightly from
   `rust-toolchain.toml`.
2. `syhily/libuam` is cloned at `LIBUAM_COMMIT` (`LIBUAM_REPO` overrides the repository), built with
   meson into `/opt/libuam/dist` (`lib/libuam.a`, `include/libuam/libuam.h`), and its build tree is
   discarded.
3. `tools/uam/build.sh` runs `cargo run -p yu-shader --features compiler --bin dksh -- <tmpdir> <wgsl_dir>`
   with `LIBUAM_DIR=/opt/libuam/dist`. `dksh` compiles all stages in one process through the C API;
   the script then replaces `switch/shaders/*.dksh` and `manifest.tsv` with the fresh output.

`LIBUAM_REPO` and `LIBUAM_COMMIT` environment variables override the Dockerfile defaults. Repeated runs
produce byte-identical files. Commit regenerated files together with the change that required them.

## Changing the compiler

Edit the compiler in `syhily/libuam`, push a commit, and test it without editing `Dockerfile` first:

```bash
LIBUAM_REPO=<owner>/<repo> LIBUAM_COMMIT=<commit> ./tools/uam/docker-build.sh
```

Run the [hardware check](#hardware-check) on the resulting NSP before committing the new shaders,
because a compiler change can alter the scheduling words of every DKSH file. To adopt the commit
permanently, update `LIBUAM_COMMIT` in `tools/uam/Dockerfile` and regenerate once more without the
environment overrides.

`libuam.h` (C) and `uam_api.h` (C++) are single-threaded and need a large stack for deep parser and
`nv50_ir` recursion, so `dksh` runs compiles on an 8 MB worker thread. Unpatched upstream uam is not
usable here: without the SwitchWakerHD patches its scheduler reads uninitialized memory (non-deterministic
output) and compiling multiple shaders in one process corrupts the heap.

## Hardware check

Install the NSP on a Switch and exercise, in order:

1. Boot / title screen — quad blend variants (`SRC_MODE` 0..3, `OPAQUE_TEX` 0/1).
2. Dialogue advance with text — `text_glyph`.
3. CG / gallery and image scaling — `scale_psa`, `scale_psb`, `resample`.
4. Transition effects — `transition`, `transition_psc`, `transition_psd`, `lerp`.
5. Save / load (thumbnail capture) — `composite`, `merge`, `paint`, `transform`.
6. Settings / menu screens with overlays — quad group-opaque variants.

Then inspect `sdmc:/switch/euphoria/error.txt` for `precompiled DKSH ... missing`. An empty or absent
error log (and no crash) means every shader requested was precompiled. For a missing hash, use the
GLSL recorded in the error to find the override combination, add its domain in
`crates/yu-shader/src/stages.rs`, rerun `./tools/uam/docker-build.sh`, and rebuild the NSP.

## Without Docker

`dksh` links the static library under `LIBUAM_DIR` (a prefix holding `lib/libuam.a` and
`include/libuam/libuam.h`). With git, meson, ninja, bison, flex, `python3-mako`, and the pinned Rust
nightly installed:

```bash
git clone https://github.com/syhily/libuam /tmp/libuam
git -C /tmp/libuam checkout <commit>
meson setup /tmp/libuam-build /tmp/libuam --buildtype=release --prefix=/usr --libdir=lib
ninja -C /tmp/libuam-build
meson install -C /tmp/libuam-build --destdir=/tmp/libuam-dist --no-rebuild
LIBUAM_DIR=/tmp/libuam-dist/usr \
  cargo run --locked -p yu-shader --features compiler --bin dksh -- /tmp/dksh-out crates/yu-render/src/wgpu/shaders
```

Copy `/tmp/dksh-out/*.dksh` and `/tmp/dksh-out/manifest.tsv` into `switch/shaders/` after reviewing them.
