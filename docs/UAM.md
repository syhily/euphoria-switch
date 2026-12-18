# Precompiled shaders and libuam

The NSP carries every shader the deko3d backend can ask for as a precompiled DKSH file. The files are
committed under `switch/shaders/` and packaged as `romfs:/shaders/`; an NSP build never runs a shader
compiler.

The compiler is [`syhily/libuam`](https://github.com/syhily/libuam): devkitPro/uam 1.1.0 (`5a5afc2`)
with the SwitchWakerHD patch set from [nx-mod/wotlk-nx](https://github.com/nx-mod/wotlk-nx)
(`third_party/uam`, branch `switch`, `d26e8a59`) and the C API of
[averne/libuam](https://github.com/averne/libuam) on top. The repository's `PATCHES.md` lists what the
patches change and why. The commit in use is `LIBUAM_COMMIT` in `tools/uam/Dockerfile`.

## The committed set

`switch/shaders/manifest.tsv` maps the SHA-256 of a stage's generated GLSL to its `.dksh` file, one
line per stage: 44 stages from the 15 `.wgsl` files in `crates/yu-render/src/wgpu/shaders/`, 28 of
them distinct. The backend computes the same hash at run time and reports a miss in
`sdmc:/switch/euphoria/error.txt`; the [hardware check](#hardware-check) exercises every shader.

`tools/build/build.sh` runs `dksh-check` (`yu-shader`, `check` feature) before compiling the game. It
regenerates the GLSL of every stage with naga, which needs no shader compiler, and fails when
`switch/shaders/` does not hold exactly that set:

```text
Error: "switch/shaders is out of date: 1 changed shader source file(s) (crates/yu-render/src/wgpu/shaders/lerp.wgsl)
and 0 stale stage(s); run ./tools/uam/docker-build.sh"
```

A stage is one entry point of one variant of a shader: every `.wgsl` file, every entry point in it
and every combination of the override values in `crates/yu-shader/src/stages.rs`. A shader that
declares an override with no value domain there fails the check, so adding a shader cannot be
silently omitted. Regenerate after changing a `.wgsl` file, the GLSL adaptation in
`crates/yu-shader/src/lib.rs`, the override table, or the `naga` version, and after bumping the libuam
commit.

## Regenerating the set

```bash
./tools/uam/docker-build.sh
```

One command, Docker only. `tools/uam/Dockerfile` is built as an untagged image, run, and removed;
BuildKit keeps its layers, so a second run takes seconds and only the libuam layer is rebuilt when
the commit changes. The image holds the whole toolchain, and the compiler never touches the project
tree:

1. Debian with meson, bison, flex, python3-mako and the Rust nightly from `rust-toolchain.toml`.
2. `syhily/libuam` is cloned at `LIBUAM_COMMIT` (`LIBUAM_REPO` names the repository) and built with
   meson into the image (`/opt/libuam/dist`: `lib/libuam.a`, `include/libuam/libuam.h`); the clone and
   the build directory are dropped from the layer.
3. The container runs `tools/uam/build.sh`: `cargo run -p yu-shader --features compiler --bin dksh`
   with `LIBUAM_DIR` pointing at that install. `dksh` compiles every stage in one process through the
   C API into a temporary directory and then replaces the files in `switch/shaders/`.

`LIBUAM_REPO` and `LIBUAM_COMMIT` in the environment override the `Dockerfile` defaults. The output
is reproducible: repeated runs, and runs against another commit with the same compiler code, produce
byte-identical files. Commit the result together with the change that required it. The container runs
as the invoking user and caches the cargo registry in `target/cargo-home`; the devkit image is not
needed.

## Changing the compiler

The compiler is edited in the `syhily/libuam` repository, not here. Push the change to a branch or a
fork, run `LIBUAM_REPO=<owner>/<repo> LIBUAM_COMMIT=<commit> ./tools/uam/docker-build.sh`, and run
the [hardware check](#hardware-check) on the new set before committing it: a compiler change alters
the scheduling words of every DKSH file. To adopt the commit for good, set `LIBUAM_COMMIT` in
`tools/uam/Dockerfile` and regenerate once more without the override.

`uam_api.h` (C++) and `libuam.h` (C) are single-threaded and need a large stack (Mesa's parser and
nv50_ir recurse deeply); `dksh` runs each compile on an 8 MB worker thread. The unpatched upstream
compiler is not usable here: without the SwitchWakerHD patches the output changes from run to run
(the scheduler reads uninitialised memory) and compiling several shaders in one process corrupts the
heap.

## Hardware check

Which shaders the game really requests can only be confirmed on the console. Install the NSP and
exercise, in order:

1. Boot / title screen — quad blend variants (`SRC_MODE` 0..3, `OPAQUE_TEX` 0/1).
2. Dialogue advance with text rendering — text_glyph shader.
3. CG/gallery and image scaling — scale_psa/scale_psb, resample.
4. Transition effects — transition, transition_psc, transition_psd, lerp.
5. Save/load (thumbnail capture path) — composite, merge, paint, transform.
6. Any settings/menu screen with overlays — quad group-opaque variants.

After the run, check `sdmc:/switch/euphoria/error.txt` for `precompiled DKSH ... missing`. An empty
error file (and no crash) means every shader the runtime requested was present in the manifest. If a
hash is missing, record the GLSL from the error and add the corresponding override values to
`crates/yu-shader/src/stages.rs`, then run `./tools/uam/docker-build.sh` and rebuild.

## Without Docker

`dksh` links the prebuilt library named by `LIBUAM_DIR` (a prefix holding `lib/libuam.a`). On a
machine with git, meson, ninja, bison, flex, python3-mako and the pinned Rust nightly:

```bash
git clone https://github.com/syhily/libuam /tmp/libuam && git -C /tmp/libuam checkout <commit>
meson setup /tmp/libuam-build /tmp/libuam --buildtype=release --prefix=/usr --libdir=lib
ninja -C /tmp/libuam-build
meson install -C /tmp/libuam-build --destdir=/tmp/libuam-dist --no-rebuild
LIBUAM_DIR=/tmp/libuam-dist/usr \
  cargo run --locked -p yu-shader --features compiler --bin dksh -- switch/shaders crates/yu-render/src/wgpu/shaders
```
