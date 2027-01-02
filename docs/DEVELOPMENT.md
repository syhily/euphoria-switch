# Development

Host development runs at the repository root on the pinned `nightly-2026-11-25` from
`rust-toolchain.toml`. Use nightly `cargo fmt` (`cargo`, `cargo-fmt`, `rustfmt` must resolve to rustup
proxies in `~/.cargo/bin`; a Homebrew Rust earlier in `PATH` shadows them and ignores nightly-only
`rustfmt.toml` options). `rust-toolchain.toml` omits `rustfmt` from `components`, so install it once with
`rustup component add rustfmt --toolchain nightly-2026-11-25` if missing. Comment and file-write rules
are in [AGENTS.md](../AGENTS.md); public API contracts are in [RUST-API.md](RUST-API.md).

## Checks

```bash
bash tools/rust-lints.sh all
cargo test --workspace --tests --locked --no-fail-fast
tools/run-tests.sh           # [default|gpu|aot]
```

- `tools/run-tests.sh` `default` runs `bash tools/rust-lints.sh all` plus `cargo test --workspace --tests
  --profile fast --locked --no-fail-fast`; `gpu` runs `cargo test -p yu-render --features backend-wgpu
  --test wgpu --locked -- --test-threads=4`; `aot` builds `target/aot-fixture-game` via `yu-test-support`'s
  `aot-fixture` bin, generates `target/yu-native.rs` via `yu-vm`'s `yu-aot` bin, runs clippy on
  `yu-vm`/`yu-model`/`yu-engine` and `yu-vm` tests with `YU_AOT_RS` set.
- `bash tools/rust-lints.sh all` runs `fmt` (root plus `macos/`, `windows/`, `linux/`, `switch/`,
  `tools/bindings/`), `style` (`tools/euphoria_rust_style_check.py`), root clippy
  (`--workspace --all-targets --locked -- -D warnings`), `yu-shader` with `codegen` (the only configuration
  that compiles its two bins), the `backend-wgpu` off/on feature combinations of `yu-render` (the off case
  runs `--lib`: its dev-dependencies enable the feature for test targets, so `--all-targets` would never see
  the feature-less build), and host desktop
  clippy (`macos/` on macOS, `linux/` on Linux,
  `windows/` with the `freetype` link override on Windows). Other modes: `fmt`, `style`, `clippy-root`,
  `clippy-local`, `clippy-macos`, `clippy-macos-cross` (Linux→macOS cross via zig), `clippy-windows`,
  `clippy-linux`, `clippy-linux-cross` (cross-clippy for `x86_64`, `aarch64`, and `loongarch64`
  `-unknown-linux-gnu` via zig cc static freetype, using `linux/tools/cross-env.sh`).

Sample-, AOT-, and backend-gated tests:

- `YU_REQUIRE_GPU=1 bash tools/run-tests.sh gpu` requires an adapter for CPU/GPU differential tests.
  `YU_TEST_METALLIB_DIR` points the macOS carry regression at the offline `shader-pack msl` output.
  Switch embeds the `shader-pack dksh` pack enumerated by the shader pipeline plan
  ([GPU.md](GPU.md#shader-pipeline-plan)); see [GPU rendering](BUILD.md#gpu-rendering-and-presentation).
  `cargo test -p yu-render --test pipeline_plan` runs on every host without a GPU: it validates every planned
  stage on SPIR-V, MSL, HLSL and GLSL, checks that each entry only binds declared resources with compatible
  types, and pins the deko3d key of each stage.

- `yu-engine` (`tests/movie/mpeg.rs`) and `yu-format` (`tests/movie/ymv.rs`) read `YURIS_SAMPLE_SDK0495` /
  `YURIS_SAMPLE_MOVIE_MP2` and skip unless set or `YURIS_REQUIRE_SAMPLES=1`; `YURIS_TEST_TMP` overrides the
  temp root; `yu-test-support::game_root` honors `YU_SMOKE_GAME`. MPEG-PS playback runs on the checked-in
  `crates/yu-codec/tests/fixtures/` clips (`mp2_track.bin`: MPEG-1 video with B-frames plus MP2, generated
  with ffmpeg `testsrc`/`sine`; `mp3_track.bin`: Layer III audio). `yu-codec` `tests/golden.rs` pins every
  video frame bit-exactly and the Layer III PCM, checks the Layer II PCM against ffmpeg's sample count and
  RMS, and replays every clip through readers that hand out 1/7/64/4096/64K-byte chunks; `yu-engine`
  replays the same clips in memory and through a reader, and the real `pac/*.ypf` movies are exercised when
  `game/pac/true_end.ypf` is present.
- `tools/run-tests.sh soak` (macOS only) builds `macos-soak` and drives the real game on the native Metal host
  through dialogue, skip, config, save/load, backlog, cg mode, movie, return-to-title, mixed and lifecycle
  scenarios (engine restart, suspend/resume, window resize; `macos/tests/soak/`), sampling RSS/footprint,
  `MTLDevice.currentAllocatedSize`, renderer GPU and cache counts, surface-sink statistics, CPU pixel memory,
  frame-time percentiles, threads and file descriptors into `soak.csv`; `report.md` and `verdict.txt` fail when a
  scenario was never entered, on steady-state growth after warm-up, missing recycling after return-to-title,
  second-half latency growth, any validation, readback or script error, a bind group pinning a retired texture,
  sink resident textures over the surface budget or live HAL textures beyond the `texture_census()` registries;
  the GPU and live-malloc slopes are judged beyond the budgeted GPU caches and the attributed CPU caches.
  `--baseline <dir>` compares a run with a previous output directory per scenario (`compare.md`). The
  residency columns (`l0_resident_bytes`, `asset_frame_touch_bytes`, `aux_sync_loads`, `prefetch_hits`, the
  `*_remig_gap_*` histograms, pool hit rates) feed the "Hot sets" and "Residency counters" tables that every
  cache default in [GPU.md](GPU.md#residency-tiers) cites, and the L0 verdict fails when the pixels read in a
  tick exceed the derived pixel budget; `--asset-cache-mb`, `--prefetch-mb`, `--cpu-pixel-budget-mb` and
  `--cpu-pixel-warm-ticks` override the defaults for sweeps. `SOAK_TIER=smoke|soak|overnight` selects the tier
  (~10 min, ~2 h, ~8 h); see [macos/README.md](../macos/README.md).
- AOT tests in `yu-vm` (and some `yu-model`) compile only when `YU_AOT_RS` points to a `yu-aot` `.rs` output
  with a sibling `.yuir`, enabling `cfg(yu_aot)` in `crates/yu-vm/build.rs` and `crates/yu-model/build.rs`:

  ```bash
  cargo run --locked -p yu-test-support --bin aot-fixture -- target/aot-fixture-game
  cargo run --locked -p yu-vm --bin yu-aot -- target/aot-fixture-game target/yu-native.rs
  YU_AOT_RS="$PWD/target/yu-native.rs" cargo test --locked -p yu-vm --tests --no-fail-fast
  ```

  Use `game/` in place of `target/aot-fixture-game` to build from real game data.

### Pre-commit hooks

Install once per clone (`brew install pre-commit` or `pipx install pre-commit`, then `pre-commit install`).
Hooks in `.pre-commit-config.yaml` run on staged content only: `markdownlint-cli2` (config in
`.markdownlint-cli2.yaml`), `bash tools/rust-lints.sh fmt` and `clippy-local` when `.rs`/manifest files
change, `python3 tools/euphoria_rust_style_check.py --check` on staged `.rs` files, reverse-doc consistency
(`verify_doc_claims.py --fast`) on reverse files, and translation contract checks on
`docs/translate/contracts/*.md`.

`tools/euphoria_rust_style_check.py` (Python 3.9+ stdlib only) checks five rules on all `.rs` files
(in `bash tools/rust-lints.sh style`, `all`, CI, and pre-commit):

1. No `*` in any `use` or `pub use` (including `use Enum::*` and `::{bar::*}`).
2. A blank line after each `use` block (including local `use` inside functions unless immediately closed
   by `}`).
3. Header order: file-level `mod foo;` (not inline `mod` or `#[cfg(test)]` mods) then contiguous `use`/`pub
   use` above `fn`/type/`impl`/`const` items. Barriers never crossed or reordered across: `macro_rules!`,
   bare macro calls, `#[macro_use]` mods, `#[cfg(test)]` mods, inline `mod` blocks, and standalone
   blank-separated comments. Keep `pub use macro_name;` and `mod` items depending on a macro below the
   `macro_rules!` definition (textual scope). Fix header order on a clean tree with
   `python3 tools/euphoria_rust_style_check.py --fix-header-order`, then `bash tools/rust-lints.sh fmt`.
4. `super` hygiene: no `super::` paths anywhere — `tests/` child modules included; write `crate::...` to the
   defining module instead (`pub(super)` and Objective-C `super(...)` calls are exempt).
5. Layering imports: no `use yu_vm::X` / `use yu_engine::X` and no fully-qualified `yu_vm::X` / `yu_engine::X`
   path where `X` is a re-export. The re-export list is
   derived on every run from the `pub use yu_<other>::...` items under `crates/yu-vm/src` and
   `crates/yu-engine/src` (today `HostClock`, `HostLocalTime`, `SCRIPT_KEY`); the message names the defining
   path to import instead. Files inside the re-exporting crate's own directory are exempt.

Root `[workspace.lints]` is mirrored into `macos/Cargo.toml`, `windows/Cargo.toml`, `linux/Cargo.toml`, and
`switch/Cargo.toml` (`[lints] workspace = true`); those packages keep separate workspaces/lockfiles because
CI runners cannot link all target SDKs in one build, but clippy always runs from the root so it uses
the root `clippy.toml`. CI jobs: `host`, `aot`, `gpu-lavapipe` (`YU_REQUIRE_GPU=1` `yu-render` wgpu tests on
the Lavapipe software driver), `bindings-check` (ALSA bindings, [FFI bindings](#ffi-bindings)),
`macos-check` (`clippy-macos-cross` on Linux), `linux-check` (host clippy and headless tests on Ubuntu plus
`clippy-linux-cross` for x86_64, aarch64, and loongarch64), `linux-cross-build` (matrix
`x64`/`arm64`/`loongarch64` running `build-linux.sh` and uploading game-free `tar.gz` artifacts),
`windows-check` (clippy with `target.x86_64-pc-windows-msvc.freetype.rustc-link-lib=["freetype"]` plus
`cargo test --features bundled-freetype-test` with `CFLAGS` pointing at libz-sys zlib headers),
`supply-chain` (`cargo audit` on `Cargo.lock`), `switch-cross-check` (deko3d/libnx bindings regenerated in the
devkitPro image, devkitPro Horizon clippy with synthetic `YU_AOT_RS`, test ELF `--no-run` link, release link,
`elf2nso` NSO0 check, plus host Switch clippy/tests on Linux).

## Code and test layout

All tests live in `tests/` — never `#[cfg(test)]` or `#[test]` in `src/`. Each integration test target is
either flat `tests/<name>.rs` (child modules in `tests/<name>/child.rs`, not loose in `tests/`) or grouped
`tests/<name>/main.rs` (target name `<name>`, child modules in sibling `.rs` files/subdirectories; files in
subdirectories without `main.rs` are submodules of their parent, not separate targets). Cargo also honors
explicit `[[test]]` paths. Never run package tests with `--lib` alone (it skips integration tests).

Every test target compiles against the library without `cfg(test)`. Exercise private/`pub(crate)` internals
through public APIs, shared test-tree fixtures (`support.rs`/`fixtures.rs` submodules or `pub(crate) use`
in `main.rs`), or `yu-test-support` — never widen visibility to `pub` or add `#[doc(hidden)] pub` solely for
tests. `yu-test-support` (used as a `dev-dependency`, and owner of the `aot-fixture` bin) also hosts
`yu_test_support::soft`, the reference CPU compositor used only as a test/reverse oracle (not linked into
production binaries). It provides
`evidence!`, `evidence_json!`, `repo_str!`, `repo_bytes!`, `repo_json!`, row/JSON decoders under
`yu_test_support::evidence`, `synthetic` AOT fixtures, and `game_root(repo)`; all macros resolve from
`CARGO_MANIFEST_DIR`.

Module and path conventions (`mod`/`use` header order, no-glob, and `super` rules are in Pre-commit hooks):

- Modules use `foo.rs` beside `foo/` for children, never `foo/mod.rs`. Split large modules by
  responsibility (`state/cg/apply.rs`, `frame/order.rs`), not generic names or `_group` suffixes. Move
  multi-dozen-line constant/code tables out of inline `mod` blocks into child files (`error.rs` declaring
  `pub mod code;` with `error/code.rs`). Per-format siblings sit under namespace modules
  (`yu-format/src/{script,image,movie,save}.rs`). Soft size guideline: ~450 lines in `src`, ~500 in `tests`.
  FFI declarations are generated by rust-bindgen into committed `bindings.rs` files (see
  [FFI bindings](#ffi-bindings)) and exposed through dedicated wrapper modules (e.g. `switch/src/deko3d/ffi.rs`).
- Import explicit items (`use crate::state::GfxState;`, `use Enum::Variant;`); write `use crate::error;`
  (not `::{self}`); re-export modules with `pub use crate::core::png;` rather than glob re-exports.
  All code (`src/`, `build.rs`, `src/bin/`, `tests/`) writes `crate::...` paths to the defining module and
  never `super::`; descendants can reach private ancestor items via `crate::...` without widening
  visibility. Keep struct fields, enum variants, and adjacent `const` items separated by one newline unless
  they form genuinely distinct groups (convention only).
- Cross-crate callers import types from the defining crate (`yu_model`, `yu_format`, `yu_diag`) rather than
  re-exports on `yu-vm` or `yu-engine`. Within a crate, re-export child items where that keeps call sites
  short (`pub use state::TextState`).

Normal and target dependencies between workspace `yu-*` crates are acyclic (dev-dependencies exempt):

| Layer | Crate and direct `yu-*` normal dependencies |
| --- | --- |
| 0 | `yu-diag` (`Diag` records; none), `yu-nx` (bindgen-generated libnx bindings, linked on Horizon; none), `yu-codec` (MPEG-1 program stream demux, MPEG-1 video, MPEG audio Layers I/II/III; none), `yu-shader` (WGSL assets, pipeline plan, bind group layouts, GLSL/MSL/HLSL/SPIR-V generation, offline shader tools `shader-plan` and `shader-pack`; none) |
| 1 | `yu-font` (`yu-diag`), `yu-format` (`yu-diag`) |
| 2 | `yu-model` (`yu-diag`, `yu-format`), `yu-vfs` (`yu-diag`, `yu-format`) |
| 3 | `yu-gfx` (`yu-diag`, `yu-format`, `yu-model`), `yu-save` (`yu-diag`, `yu-format`, `yu-model`, plus `yu-nx` on Horizon; `save` commit in `src/horizon.rs`), `yu-sound` (`yu-diag`, `yu-format`, `yu-model`), `yu-translate` (`yu-diag`, `yu-font`, `yu-format`, `yu-model`, `yu-vfs`; bins `yu-translate`, `yu-yusub`, `yu-glyph-sheet`) |
| 4 | `yu-render` (`yu-diag`, `yu-font`, `yu-format`, `yu-gfx`, `yu-vfs`, plus `yu-shader` via `backend-wgpu`), `yu-vm` (`yu-diag`, `yu-format`, `yu-model`, `yu-vfs`; bin `yu-aot`) |
| 5 | `yu-engine` (`yu-codec`, `yu-diag`, `yu-font`, `yu-format`, `yu-gfx`, `yu-model`, `yu-render` with `backend-wgpu` (also via feature `wgpu-backend`), `yu-save`, `yu-sound`, `yu-vfs`, `yu-vm`), `yu-test-support` (`yu-diag`, `yu-format`, `yu-gfx`, `yu-model`, `yu-render` with `test-support`, `yu-vfs`; dev-dependency-only test fixtures and reference compositor, owns `aot-fixture` bin) |
| 6 | `yu-host` (`yu-engine`, `yu-font`, `yu-format`, `yu-gfx`, `yu-model`, `yu-render` with `backend-wgpu` via feature `wgpu-backend`, `yu-vfs`; platform-neutral helpers) |
| 7 | `yu-devtools` (`yu-engine`, `yu-format`, `yu-gfx`, `yu-host`, `yu-model`, `yu-render` with `backend-wgpu`, `yu-vfs`; `yu-unpack` in `yu_devtools::unpack`) |

The Linux package `euphoria-linux` lives in its own single-member workspace in `linux/` (like `macos/` and
`windows/`). It depends on `yu-engine`, `yu-host`, `yu-render` (`backend-wgpu`), `yu-sound`, `yu-format`,
`yu-gfx`, `yu-vm`, `yu-font` via `yu-font` raster helpers, `wgpu` with `vulkan`, and `winit` with Wayland and X11.
`winit` handles both X11 and Wayland sessions (covering KDE Plasma X11/Wayland, GNOME/Ubuntu, and AOSC OS).
Engine dialogs and text input use an in-process modal winit window rendered through `WindowPresenter` with
embedded fonts and winit `Ime` events, so no Qt, GTK, or external `zenity` is required during gameplay.
Folder selection shells out to `kdialog` then `zenity` only when the previous binary fails to spawn (a
non-zero exit code from a spawned picker is treated as user cancel and never opens a second picker).

The Switch package `euphoria-switch` is its own single-member workspace in `switch/` (own `Cargo.lock`;
`[patch.crates-io]` points `libc` to `syhily/rust-libc` branch `switch`). It depends on `yu-engine` and
`yu-host` with `wgpu-backend`, `yu-format`, `yu-font`, `yu-gfx`, `yu-model`, `yu-render` with `backend-wgpu`,
`yu-save`, `yu-sound`, `yu-vm`, `yu-vfs` and `yu-nx`, plus `yu-shader` and wgpu 31 (`wgpu`, `wgpu-hal`,
`wgpu-types`) with `switch/src/deko3d.rs` as its HAL. The package has no Cargo features. Pure logic
(`display_flow`, `pointer`, `dialogs`, `app_flow`, `gamepad`,
`dk_present::{dksh,geometry,vectors}`, `scene::verify_compositor` and
`horizon::{focus,pad,touch,swkbd,swkbd_abi}` types) compiles on hosts; libnx FFI (`horizon` `platform`
modules, `InputDevices::new`, `dk_present::window`) is gated on `cfg(target_os = "horizon")`.

## FFI bindings

C library declarations come from [rust-bindgen](https://github.com/rust-lang/rust-bindgen); the output is
committed as `bindings.rs` and never edited by hand. `tools/bindings` is a separate workspace that pins the
bindgen version and the allowlists. Each target is generated against the headers it actually ships with:

```bash
docker build -t euphoria-switch-devkit tools/build                      # devkitPro + libclang + rustfmt
docker run --rm -v "$PWD:$PWD" -w "$PWD" euphoria-switch-devkit \
  cargo run --locked --manifest-path tools/bindings/Cargo.toml -- deko3d # or: libnx
cargo run --locked --manifest-path tools/bindings/Cargo.toml -- fetch    # clone alsa-lib v1.2.16.1 (needs libclang)
cargo run --locked --manifest-path tools/bindings/Cargo.toml -- alsa
cargo run --locked --manifest-path tools/bindings/Cargo.toml -- apple    # needs Xcode
```

| Output | Headers clang sees | Notes |
| --- | --- | --- |
| `switch/src/deko3d/ffi/bindings.rs` | `$DEVKITPRO/libnx/include/deko3d.h` inside the devkitPro image | Whole public API; C bitfields become `set_*`/`*()` accessors. `ffi/defaults.rs` translates the `DK_CONSTEXPR` helpers. |
| `crates/yu-nx/src/bindings.rs` | `$DEVKITPRO/libnx/include` inside the devkitPro image | Allowlisted functions and types shared by `euphoria-switch` and `yu-save`. |
| `macos/src/bindings.rs` | Xcode SDK `AudioUnit` and `CoreGraphics` | `macos/build.rs` links the three frameworks. |
| `linux/src/bindings.rs` | alsa-lib `v1.2.16.1` `include` on the host | bindgen dynamic loading: `Alsa::new("libasound.so.2")` resolves `snd_pcm_*` at runtime. |

The Switch bindings are generated with the real Horizon toolchain headers: `--target=aarch64-none-elf`,
`-nostdinc` and `-D__SWITCH__` (the flag `switchvars.sh` exports), with `-isystem` entries in the search
order `aarch64-none-elf-gcc -E -Wp,-v` reports — the devkitA64 GCC internal `include` (its `stddef.h`,
`stdalign.h` and `stdbool.h`; libclang adds no compiler headers of its own for a bare-metal target), then
newlib under `devkitA64/aarch64-none-elf/include`, then `libnx/include`, where the `deko3d` package also
installs `deko3d.h`. Clang therefore never sees the host libc, and the header revisions are whatever
`devkitpro/devkita64` and the `deko3d` package pinned in `tools/build/Dockerfile` provide. Bump that image,
regenerate, and commit the result. CI enforces byte-identical output: `switch-cross-check` regenerates
`deko3d` and `libnx` inside the devkitPro image and `bindings-check` regenerates `alsa` on Ubuntu; both fail
on a diff. The Apple output
needs the Xcode SDK and is regenerated locally. Declarations that no public header provides stay
hand-written: libnx internals (`__libnx_exit`, `__nx_applet_exit_mode`, `__aarch64_read_tp`), linker
`--wrap` pairs and exported callbacks. Win32 ACM calls use `windows-sys`.

## Switch smoke

Build the NSP ([BUILD.md](BUILD.md)) and verify on console: boot, exact GPU scenes, pointer, audio and save/load.
`deko3d_flow` runs the wgpu HAL with mock C calls. Set `YU_DKSH_DIR` for real stage files; otherwise the mock
uses synthetic headers matching the current GLSL keys. `scene_gpu` checks real GPU pixels on a desktop adapter.
Switch host-runnable tests:

```bash
cargo test --manifest-path switch/Cargo.toml --tests --locked --no-fail-fast
cargo test --manifest-path switch/Cargo.toml --test switch_real_game_input --locked -- --ignored --test-threads=1
```

The second command is `#[ignore]`d and needs `game/pac/bn.ypf`. Switch Horizon integration tests link on
Linux via CI's `switch-cross-check`; target JSON `pre-link-args` add `-Wl,-u,<symbol>` for
`__wrap_pthread_create`, `__wrap_svcBreak`, `getrandom`, and `sysconf` (test binaries must also reference
`euphoria_switch` symbols so rustc keeps the rlib on the link line).

Translation review and contract tooling: [translate/README.md](translate/README.md).
