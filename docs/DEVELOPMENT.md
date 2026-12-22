# Development

Host development runs at the repository root (the Cargo workspace root) with the pinned nightly from
`rust-toolchain.toml` (`nightly-2026-11-25`).

`cargo fmt` needs the nightly rustfmt: a stable toolchain ignores the nightly-only options in
`rustfmt.toml` and warns about unstable features. `cargo`, `cargo-fmt`, and `rustfmt` must resolve to
the rustup proxies in `~/.cargo/bin` (a Homebrew Rust earlier in `PATH` shadows them). `rust-toolchain.toml`
lists `components = ["rust-src", "clippy"]` (without `rustfmt`), so if your local toolchain was installed
from that file without rustfmt, add it once with
`rustup component add rustfmt --toolchain nightly-2026-11-25` (CI's `host` job installs `rustfmt` explicitly
via `rustup toolchain install ... --component rustfmt,clippy,rust-src`). Project comment rules and file-write
rules (never run parallel writes to
one file or mix source edits with concurrent builds of that file) are in
`AGENTS.md` (code explains itself; comments only for external systems or
machine directives).

## Checks

```bash
cargo fmt --all --check
cargo check --workspace --all-targets --locked
cargo test --workspace --tests
tools/run-tests.sh         # default mode (fmt, clippy incl. yu-render feature matrix, tests on profile fast)
```

`tools/run-tests.sh` modes (`tools/run-tests.sh [default|quick|gpu|aot]`):
`default` runs `bash tools/rust-lints.sh all` (root workspace plus host-native `macos/` or `windows/`
clippy and feature matrix) and `cargo test --workspace --tests --profile fast --locked --no-fail-fast`;
`quick` runs workspace tests with
`YU_MATRIX_TIER=quick`; `gpu` runs `yu-render --test wgpu` and `yu-engine --test capture gpu_`;
`aot` builds a synthetic AOT game via `aot-fixture` into `target/aot-fixture-game`, generates native code
into `target/yu-native.rs`, and runs clippy (`yu-vm`, `yu-model`, `yu-engine`) and `yu-vm` tests with
`YU_AOT_RS` set.

`--tests` skips doctests and runs the package test targets, including every integration test under
`crates/<crate>/tests/` (plus the library test target, which is empty when `src/` has no `#[cfg(test)]`
modules). All tests live in `tests/`; do not write `#[cfg(test)]` unit tests in `src/`. Run package tests
without `--lib` so integration tests are included.

`clippy::unwrap_used = "deny"` applies in every workspace (`Cargo.toml` and the `macos/`, `windows/`,
and `switch/` manifests). Integration test crate roots (`tests/<name>.rs` and `tests/<name>/main.rs`,
applying to their child modules), `src/bin/` entry points, `build.rs`, and `yu-test-support` carry
`#[allow(clippy::unwrap_used)]`; production `src/` code must avoid
`.unwrap()` and instead propagate errors with `?`, handle `Option` via `let ... else`, or use a specific
`.expect("invariant")` only for provable invariants. Data, format, and codec parsers return `yu_diag::Diag`
or typed errors implementing `Display` and `std::error::Error` (never `Result<_, String>`), and public
API contracts are documented in [RUST-API.md](RUST-API.md) rather than `///` or `//!` doc comments.

Optional sample-dependent tests in `yu-engine` (`tests/movie/plm.rs`, in the `movie` test target) and
`yu-format` (`tests/movie/ymv.rs`, in the `movie` test target) read `YURIS_SAMPLE_SDK0495` /
`YURIS_SAMPLE_MOVIE_MP2` and skip when unset unless `YURIS_REQUIRE_SAMPLES=1`;
`YURIS_TEST_TMP` overrides the temp root used by several tests. AOT tests in `yu-vm` (and some
`yu-model` cases) are compiled only when `YU_AOT_RS` points at a `yu-aot` output `.rs` file (paired with
`.yuir` next to it), which enables `cfg(yu_aot)` in both `crates/yu-vm/build.rs` and
`crates/yu-model/build.rs`. Use either the synthetic fixture (no game data needed, as in CI's `aot` job) or
the real `game/` directory:

```bash
cargo run --locked -p yu-vm --bin aot-fixture -- target/aot-fixture-game
cargo run --locked -p yu-vm --bin yu-aot -- target/aot-fixture-game target/yu-native.rs
YU_AOT_RS="$PWD/target/yu-native.rs" cargo test --locked -p yu-vm --tests --no-fail-fast
```

`yu-render` backend tests are gated on features (`backend-soft`, `backend-wgpu`; CI runs clippy across all
four feature combinations of `backend-soft`/`backend-wgpu`):
`cargo test -p yu-render --features backend-soft,backend-wgpu`.

### Game-data smoke tests

Ignored smoke tests live in `crates/yu-devtools/tests/`. Their hardware prerequisites differ by target:
`normal_runtime_parity` (`tests/normal_runtime_parity/main.rs` grouping `controls.rs`, `emergency.rs`,
`navigation.rs`, `save_load.rs`) boots without a wgpu device and needs local game data only; `save_roundtrip`
needs local game data and a Metal or GL/Vulkan adapter (AOT optional); `resource_lifecycle` has both
GPU-only and AOT+GPU cases and reads RSS via `ps` in its cycle cases:

```bash
cargo run --locked -p yu-vm --bin yu-aot -- game target/yu-native.rs
export YU_AOT_RS="$PWD/target/yu-native.rs"
cargo test --profile fast --locked -p yu-devtools --test save_roundtrip -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-devtools --test resource_lifecycle -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-devtools --test normal_runtime_parity -- --ignored --test-threads=1
```

`save_roundtrip` checks thumbnail capture against the scene frozen when the save menu opens, restarts
the engine, and verifies loading the first player slot and resuming. After packaging a bundled NSP, pass
`YU_SMOKE_GAME=target/nsp/romfs/game` (absolute, or relative to the repository root;
`yu_test_support::game_root` also accepts `sdmc:`/`romfs:`-style absolute paths and asserts `pac/bn.ypf`
exists) to run these tests against the staged RomFS and packed translations. Without `YU_SMOKE_GAME`,
they use `game/`. Saves go to `target/normal-runtime-<case>-<pid>` or temp directories under `target/`;
tests sharing a scenario save directory must not run concurrently (`--test-threads=1`).

### Pre-commit hooks

All Rust packages in the repository (`crates/*` plus the `macos/`, `windows/`, and `switch/` desktop/console
crates and their shader packing tools) share one formatting and clippy policy:

- `rustfmt.toml` at the repository root formats every workspace via `tools/rust-lints.sh fmt`.
- `tools/euphoria_rust_style_check.py` (Python 3.9+ standard library only) runs via
  `bash tools/rust-lints.sh style` (also in `all`, CI, and pre-commit) and checks four rules:
  - No `*` in any `use` or `pub use` statement (all `.rs` files).
  - A blank line after each `use` block (all `src`/`tests`/tool source files under `crates/`, `macos/`,
    `windows/`, `switch/`, including local `use` inside functions unless immediately closed by `}`).
  - File-level `mod` (`mod foo;`, not inline `mod` or `#[cfg(test)]` mods) and `use`/`pub use` grouped in
    header order (`mod` then `use`, above `fn`/type/`impl`/`const` items) within non-barrier segments; `macro_rules!`,
    bare macro invocations, `#[macro_use]` mods, `#[cfg(test)]` mods, inline `mod` blocks, and standalone
    blank-separated comment blocks act as barriers that are never crossed. Fix scattered items manually
    on a clean branch with `python3 tools/euphoria_rust_style_check.py --fix-header-order`, then run
    `bash tools/rust-lints.sh fmt` to apply rustfmt import grouping.
  - `super` path hygiene on all `.rs` files: no `super::` paths outside `#[cfg(test)] mod` blocks or `tests/`,
    and no `super::super::` anywhere (`pub(super)` and Objective-C `super(...)` calls are exempt).
- Root `[workspace.lints]` is mirrored into `macos/Cargo.toml`, `windows/Cargo.toml`, and
  `switch/Cargo.toml` (`[lints] workspace = true` in each). These three packages keep their own Cargo
  workspaces and lockfiles because CI host runners cannot link all three target SDKs into one workspace
  build, but clippy always runs from the repository root so it uses the root `clippy.toml`.
- `bash tools/rust-lints.sh all` runs formatting checks, Rust style checks, root clippy +
  `yu-render` feature matrix, and the host platform's desktop crate clippy. Platform CI jobs run:
  `macos-check` (cross `clippy-macos-cross` on Linux, avoiding scarce `macos-latest` runners),
  `windows-check` (on `windows-latest`: workspace and `windows/` clippy with the
  `rustc-link-lib` override plus `cargo test` built with `--features bundled-freetype-test`),
  and `switch-cross-check` in devkit (Horizon clippy with synthetic `YU_AOT_RS`, release binary linking,
  `cargo test --no-run --tests` Horizon ELF linking, release binary linking, and `elf2nso` NSO0 magic
  verification, plus host Switch `clippy` and `cargo test` on Linux). On Windows, clippy uses Cargo's
  `target.*.freetype.rustc-link-lib` override (which skips `freetype-sys` build scripts), while
  `bundled-freetype-test` enables `freetype-sys`'s `bundled` build to statically compile and link
  FreeType for tests (CI passes the `libz-sys` source `zlib` header directory via `CFLAGS`).

Install pre-commit once (`brew install pre-commit` or `pipx install pre-commit`), then enable it once
per clone with `pre-commit install`. Hooks in `.pre-commit-config.yaml` run `tools/rust-lints.sh`
(rustfmt and clippy for the root workspace plus the host desktop crate),
`euphoria_rust_style_check.py` on staged `.rs` files, `markdownlint-cli2` on all Markdown files (rules
are configured in `.markdownlint-cli2.yaml`), reverse-doc consistency checks when reverse docs change,
and translation-contract checks when `docs/translate/contracts/*.md` files are staged. Hooks only see
staged content.

## Code and test layout

All tests live in `tests/` (`crates/<crate>/tests/`, and `switch/tests/`, `macos/tests/`, `windows/tests/`
for those packages), never in `src/` `#[cfg(test)]` modules. Private or `pub(crate)` internals are
exercised indirectly through public APIs from `tests/`, using shared helpers in the test tree or
test-only helpers behind an explicit feature (such as `yu-gfx`'s `capture-probe`); never widen a
private item to `pub` or use `#[doc(hidden)] pub` hooks just to expose them to integration tests.
Cargo integration-test targets are either a flat top-level
`tests/<name>.rs` file or a directory entry `tests/<name>/main.rs` producing one test crate named `<name>`
(Cargo also honors explicit `[[test]]` paths):

- A flat test target is `tests/<name>.rs`, e.g. `crates/yu-gfx/tests/path.rs` or
  `crates/yu-devtools/tests/save_roundtrip.rs`. Child modules declared with `mod child;` in
  `tests/<name>.rs` live in `tests/<name>/child.rs` (Rust module directory rules), never alongside it in
  top-level `tests/`.
- A grouped test target is `tests/<name>/main.rs` (Cargo target name = directory name), with child
  modules in sibling `.rs` files or subdirectories. For example `crates/yu-engine/tests/capture/main.rs`
  defines the `capture` target (`mod matrix;` in `tests/capture/main.rs` resolves to
  `tests/capture/matrix.rs`, which declares `mod explore;` resolving to `tests/capture/matrix/explore.rs`),
  so test paths are `matrix::explore::explore`, `matrix::combos::all_ordered_pairs_and_triples`,
  `matrix::soak::continuous`, `matrix::sequences::replay_seed`.
- Test files in the same target are submodules of `main.rs` (or of a child module such as `matrix.rs`),
  never standalone test targets. Shared fixtures and helpers live in a non-test submodule such as
  `support.rs`/`fixtures.rs` or in `main.rs` (`pub(crate) use` where needed).
- Subdirectories without a `main.rs` (such as `crates/yu-render/tests/soft/imageop/` reached through
  `tests/soft/imageop.rs` from `soft/main.rs`, or `tests/capture/matrix/` inside `tests/capture/matrix.rs`)
  are compiled as submodules of their parent module, not as separate Cargo targets.
- Every top-level entry file (`tests/<name>.rs` or `tests/<name>/main.rs`) is its own integration test
  crate, compiled against the library built without `cfg(test)`. Items under test are `pub` and test-only
  helpers live in the test tree (or behind an explicit feature like `yu-gfx`'s `capture-probe`, which
  `yu-devtools` enables as a dependency feature).

`yu-test-support` provides `evidence!("name.flat.tsv")` (reads `reverse/evidence/` via
`$crate::evidence::rows`), `evidence_json!`, `repo_str!`, `repo_bytes!`, `repo_json!`,
`yu_test_support::evidence` row/JSON decoders, `synthetic` AOT fixture generators, and
`game_root(repo)` (`YU_SMOKE_GAME` override). All macros resolve relative to `CARGO_MANIFEST_DIR`, so
moving a test never breaks paths. Crates that use it list it as a `dev-dependency` (including `yu-vm`,
whose `aot-fixture` binary is built by Cargo with dev-dependencies available).

All packages target Rust 2024 (`edition = "2024"`) with `resolver = "3"` (Cargo's 2024 default, declared
explicitly on each standalone workspace). Modules use `foo.rs` alongside a `foo/` directory for children,
never `foo/mod.rs`. Large modules are split by responsibility (`cg/apply.rs`, `frame/order.rs`,
`handlers/control/loops.rs`), not by type name (generic file names repeated everywhere) or `_group`
suffix. Namespace-only groupings (such as diagnostic error-code tables) live in a child file declared
with `pub mod code;` (e.g. `crates/yu-gfx/src/error.rs` + `error/code.rs`) rather than a multi-dozen-line
inline `mod` block. Per-format siblings sit under namespace modules (`crates/yu-format/src/script.rs`,
`image.rs`, `movie.rs`, `save.rs`). Soft `src`/`tests` size guidelines (~450/~500 lines) apply;
table-style FFI bindings are split by concern (`switch/src/deko3d/ffi.rs` re-exports from
`deko3d/ffi/` submodules) and every test target lives under `tests/`.

File-level `mod` declarations (`mod foo;`, excluding inline `mod` blocks and `#[cfg(test)]` mods) sit at
the top of the file, immediately followed by contiguous `use` and `pub use` imports above `fn`/type/`impl`/
`const` items, then a blank line after the `use` block. Because `macro_rules!` uses textual scope, keep
`pub use macro_name;` and dependent `mod` declarations below the macro definition rather than moving them
above it (`euphoria_rust_style_check.py --fix-header-order` respects these barriers and leaves macro/inline
regions in place). Child modules never use glob imports (`use ...::*`, `pub use ...::*`, or `::*` inside
`use` trees — write explicit item names, including `use Enum::Variant` instead of `use Enum::*`, and
explicit module paths instead of `pub use crate::core::text::*`). Avoid redundant `::{self}` imports.
Separate struct fields, enum variants, and adjacent `const` items by a single newline unless they form
genuinely distinct groups (convention only; not checked by the style script).

Non-test code never uses `super::` paths (`use super::...` or bare `super::...`): write `crate::...` paths
everywhere in `src/`, in `build.rs`, and in `src/bin/`. Child modules can reach private items of
ancestor modules through `crate::...` without widening visibility to `pub`.
`super` paths are permitted only inside child modules under `tests/` (to share parent-module test
helpers via `use super::helper;`). `super::super::` is forbidden even in tests; `pub(super)` visibility qualifiers
and Objective-C `super(...)` calls are unrelated and allowed. Since `3a600fbf`, cross-crate callers
import types from the crate that defines them (`yu_model`, `yu_format`, `yu_diag`) rather than through
re-exports on `yu-vm` or `yu-engine`; within a crate, module files still re-export child items where
that keeps call sites short (`pub use state::TextState` in `yu-model/src/text.rs`).

Normal and target dependencies between workspace `yu-*` crates form an acyclic layering (dev-dependencies
are exempt; target-specific Horizon dependencies are included below):

| Layer | Crate and direct `yu-*` normal dependencies (target- or feature-gated ones noted; dev-dependencies omitted here except where noted) |
| --- | --- |
| 0 | `yu-diag` (`Diag` records; none), `yu-shader` (GLSL generation and libuam bindings; none) |
| 1 | `yu-font` (`yu-diag`), `yu-format` (`yu-diag`) |
| 2 | `yu-model` (`yu-diag`, `yu-format`), `yu-vfs` (`yu-diag`, `yu-format`) |
| 3 | `yu-gfx` (`yu-diag`, `yu-format`, `yu-model`), `yu-save` (`yu-diag`, `yu-format`, `yu-model`; owns Horizon save mount/commit in `src/horizon.rs`), `yu-sound` (`yu-diag`, `yu-model`), `yu-test-support` (`yu-format`, `yu-model`, `yu-vfs`), `yu-translate` (`yu-format`, `yu-model`, `yu-vfs`) |
| 4 | `yu-render` (`yu-diag`, `yu-font`, `yu-format`, `yu-gfx`, `yu-vfs`, plus `yu-shader` via `backend-wgpu`; bins `shader-dksh`/`shader-dksh-check`), `yu-vm` (`yu-diag`, `yu-format`, `yu-model`, `yu-test-support`, `yu-vfs`; bins `yu-aot` and `aot-fixture`) |
| 5 | `yu-engine` (`yu-diag`, `yu-font`, `yu-format`, `yu-gfx`, `yu-model`, `yu-render` with `backend-soft,backend-wgpu`, `yu-save`, `yu-sound`, `yu-vfs`, `yu-vm`) |
| 6 | `yu-host` (`yu-engine`, `yu-model`, `yu-render` with `backend-wgpu`, `yu-sound`; pure platform-neutral helpers only) |
| 7 | `yu-devtools` (`yu-diag`, `yu-engine`, `yu-format`, `yu-host`, `yu-model`, `yu-render` with `backend-wgpu`, `yu-translate`, `yu-vfs`, `yu-vm`; offline scenario/unpack export lives in `yu_devtools::export` with `yu-export` and `yu-unpack` bins; `yu-gfx` with `capture-probe` and `yu-test-support` are dev-dependencies) |

The `shader-dksh` binary in `yu-render` (`shader-compiler` feature) compiles pipeline stages to DKSH via
libuam and is run by `switch/uam/docker-build.sh` into `switch/shaders/`. The Switch platform package
`euphoria-switch` lives in its own single-member workspace under `switch/` rather than `crates/`; its
deko3d `wgpu-hal` backend is the in-package module `switch/src/deko3d.rs` (`switch/src/deko3d/`), not a
separate crate. Its dependencies on `yu-engine`, `yu-format`, `yu-host`, `yu-model`, `yu-render`, `yu-save`, `yu-shader`,
and `yu-sound` mirror the shared crates above; libnx OS bindings live in `switch/src/horizon.rs`
(`switch/src/horizon/`) with pure logic compiled everywhere and libnx FFI behind `cfg(target_os = "horizon")`.
The NSP build runs `shader-dksh-check` (`backend-wgpu` feature) to verify that committed set ([UAM.md](UAM.md));
`switch/` links `yu-shader` (for GLSL generation) and loads the precompiled `.dksh` files.

## Performance suite

`euphoria-perf` (`crates/yu-devtools/src/bin/euphoria-perf.rs`, driving `yu_devtools::perf` in
`crates/yu-devtools/src/perf/`) runs 16 real-data scenarios (`--list` prints them):
`boot-title`, `title-config`, `dialogue`, `s139-sprites`, `log-scale`, `save-storm`, `movie`,
`menu-config`, `save-page`, `load-page`, `qsave-qload`, `log-page`, `cgmode`, `hover-buttons`,
`full-run`, and `idle`.

```bash
cargo build --profile fast -p yu-devtools --bin euphoria-perf
./target/fast/euphoria-perf game                                # default scenarios
./target/fast/euphoria-perf game --long                         # add a 3000-frame story scan
./target/fast/euphoria-perf game --scenario s139-sprites --shots
./target/fast/euphoria-perf game --vm-profile                   # per-command cost
./target/fast/euphoria-perf game --gpu --render-profile --scenario title-config,menu-config
./target/fast/euphoria-perf game --baseline target/perf/baseline.json
```

Other flags (`crates/yu-devtools/src/perf/options.rs`): `--unfused`, `--pump-cap <n>`, `--native-profile`,
`--aot-profile`, `--graphics-profile`, `--strict`, `--clock HH:MM:SS`, `--out <dir>`,
`--save-baseline <file>`, `--fail-on never|critical|warn`. `--native-profile` conflicts with
`--vm-profile` and `--aot-profile` because command tracing disables native dispatch.

`euphoria-perf` sets the script clock to `2026-11-12 12:34:20` for repeatable menu and save timestamp
formatting (`--clock` changes the time on that date). Frame timings use the host monotonic clock.

In each scenario's `report.json` entry (written under `--out`, default `target/perf`):

- `logical_commands = native + archived + runtime + generic + unbound` counts every executed command
  (`AotStats::logical_commands` in `crates/yu-vm/src/vm/frames.rs`); `scheduled_commands` sums per-step
  `commands` counts reported by the engine's frame report (`crates/yu-devtools/src/perf/report/scenario.rs`).
- `aot_commands` is `AotStats.native` (commands executed inside emitted native blocks, i.e. native-chain
  commands not lowered to inline Plan ops or inline runtime handlers); `archived_commands` is
  `AotStats.archived` (commands executed from a compiled/archive `Plan`, both inline inside native chains
  via `inline_planned_count` in `crates/yu-vm/src/vm/plan/aot/native.rs` and via `record_planned` in
  `crates/yu-vm/src/vm/step.rs` when `from_archive` is set). `aot_blocks` and `aot_chains` count native
  blocks and runs of consecutive blocks. Report `aot_commands + archived_commands` when measuring total
  lowered coverage, since most plan-inlined commands sit in `archived`.
- `generic_commands` (`step_generic`), `unbound_commands` (`Plan` ops counted by `record_planned` when
  `from_archive` is false), `runtime_commands` (unlowered commands dispatched through `bound_runtime`
  outside the inline native-chain list, `crates/yu-vm/src/vm/step.rs` `step_one_fast`), and `lowered_scripts`
  (scripts lowered locally instead of loaded from the AOT archive — when `cfg(yu_aot)` is off, or when
  `aot::load` returns `None` under `cfg(yu_aot)` because `data_loose` is set, the archive ABI mismatches,
  or script bytes/digests do not match; `crates/yu-vm/src/vm/plan/script/lower.rs` `compile_script`,
  `crates/yu-vm/src/vm/plan/aot/chain.rs` `load`) expose remaining non-native or non-archive execution.
  Run with `--unfused` to route commands through the unfused/interpreter path (`fast_mode` disabled in
  `crates/yu-vm/src/vm/task_executor.rs`) and compare `opcode_hits`, diagnostics, and screenshots.
- With `--gpu`, each step records `rendered_frames` plus `peak_render` (slowest `render_ms` among rendered
  frames with phase data) and `peak_submit` (largest `submit_us`, excluding readback, among samples with
  `submit_us > 0`) in `crates/yu-devtools/src/perf/stats.rs`. `mean_render_phases_ms` averages
  `[plan, encode, submit + readback, tail]` in ms over all ticks of the step (`n = frames`, so non-rendered
  ticks count as zero). `--render-profile` enables per-`COPY` timing (`apply_copy_us` alongside
  `image_and_copy_us` in `crates/yu-devtools/src/perf/report/step.rs`); submit and readback measure host
  time including waits.

## Switch smoke

Build the NSP ([BUILD.md](BUILD.md)) and run the [hardware check](UAM.md#hardware-check) on the console
to confirm that every shader requested at runtime was precompiled.

For translation review and contract tooling, see the [translation guide](translate/README.md).
