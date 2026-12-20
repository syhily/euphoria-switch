# Development

Host development runs at the repository root (the Cargo workspace root) with the pinned nightly from
`rust-toolchain.toml` (`nightly-2026-11-25`).

`cargo fmt` needs the nightly rustfmt: a stable toolchain ignores the nightly-only options in
`rustfmt.toml` and warns about unstable features. `cargo`, `cargo-fmt`, and `rustfmt` must resolve to
the rustup proxies in `~/.cargo/bin` (a Homebrew Rust earlier in `PATH` shadows them). `rust-toolchain.toml`
lists `components = ["rust-src", "clippy"]` (without `rustfmt`), so if your local toolchain was installed
from that file without rustfmt, add it once with
`rustup component add rustfmt --toolchain nightly-2026-11-25` (CI's `host` job installs `rustfmt` explicitly
via `rustup toolchain install ... --component rustfmt,clippy,rust-src`). Project comment rules are in
`AGENTS.md` (code explains itself; comments only for external systems or machine directives).

## Checks

```bash
cargo fmt --all --check
cargo check --workspace --all-targets --locked
cargo test --workspace --tests
tools/run-tests.sh         # default mode (fmt, clippy incl. yu-render feature matrix, tests on profile fast)
```

`tools/run-tests.sh` modes (`tools/run-tests.sh [default|quick|gpu|aot]`):
`default` runs fmt, clippy, the `yu-render` `--no-default-features --features` matrix, and
`cargo test --workspace --tests --profile fast --locked --no-fail-fast`; `quick` runs workspace tests with
`YU_MATRIX_TIER=quick`; `gpu` runs `yu-render --test wgpu` and `yu-engine --test capture gpu_`;
`aot` builds a synthetic AOT game via `aot-fixture` into `target/aot-fixture-game`, generates native code
into `target/yu-native.rs`, and runs clippy (`yu-vm`, `yu-model`, `yu-engine`) and `yu-vm` tests with
`YU_AOT_RS` set.

`--tests` skips doctests. Tests are integration tests under `crates/<crate>/tests/`, never `src/` unit
tests (`#[test]` and `mod tests` are kept out of `src/`), so run package tests without `--lib` unless you
specifically intend to filter to the library target.

Optional sample-dependent tests in `yu-engine` (`tests/movie/plm.rs`) and `yu-format` (`tests/movie/ymv.rs`)
read `YURIS_SAMPLE_SDK0495` / `YURIS_SAMPLE_MOVIE_MP2` and skip when unset unless `YURIS_REQUIRE_SAMPLES=1`;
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
`normal_runtime_parity` boots with `create_engine_at(..., None, ...)` (no wgpu device) and needs local
game data only; `save_roundtrip` needs local game data and a Metal or GL/Vulkan adapter (AOT optional);
`resource_lifecycle` has both GPU-only and AOT+GPU cases and reads RSS via `ps` in its cycle cases:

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

Install pre-commit once (`brew install pre-commit` or `pipx install pre-commit`), then enable it once
per clone with `pre-commit install`. Hooks in `.pre-commit-config.yaml` run `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets --locked --quiet -- -D warnings`, `tools/check_use_blank.awk`,
`markdownlint-cli2` on all Markdown files (rules are configured in `.markdownlint-cli2.yaml`), reverse-doc
consistency checks when reverse docs change, and translation-contract checks when
`docs/translate/contracts/*.md` files are staged. Hooks only see staged content.

## Code and test layout

Tests live in `crates/<crate>/tests/`, never under `src/`. Cargo integration-test targets are laid out
either as flat `<name>.rs` files (which get automatic `#[path]` submodules or `mod` children in matching
subdirectories, e.g. `tests/save_roundtrip.rs`) or as `<name>/main.rs` directories that produce one test
crate named `<name>`:

- A flat test target is `tests/<name>.rs`, e.g. `yu-gfx/tests/path.rs` or `yu-devtools/tests/save_roundtrip.rs`.
- A grouped test target is `tests/<name>/main.rs` (Cargo target name = directory name), with child
  modules in sibling `.rs` files or subdirectories. For example `yu-engine/tests/capture/main.rs` defines
  the `capture` target (`mod matrix;` in `tests/capture/matrix.rs` declares `mod explore;`, etc.), so
  matrix test paths are `matrix::explore::explore`, `matrix::combos::all_ordered_pairs_and_triples`,
  `matrix::soak::continuous`, `matrix::sequences::replay_seed`.
- Test files in the same target are submodules of `main.rs` (or of a subdirectory's module file), never
  standalone test targets. Shared fixtures and helpers live in a non-test submodule such as
  `support.rs`/`fixtures.rs` or in `main.rs` (`pub(crate) use` where needed).
- Subdirectories without a `main.rs` (such as `tests/soft/imageop/` inside `tests/soft/main.rs`, or
  `tests/capture/matrix/` inside `tests/capture/matrix.rs`) are compiled as submodules of their parent
  module, not as separate Cargo targets.
- Every top-level entry file (`tests/foo.rs` or `tests/foo/main.rs`) is its own integration test crate,
  compiled against the library built without `cfg(test)`. Items under test are `pub` and test-only
  helpers live in the test tree (or behind an explicit feature like `yu-gfx`'s `capture-probe`, which
  `yu-devtools` enables as a dependency feature).

`yu-test-support` provides `evidence!("name.flat.tsv")` (reads `reverse/evidence/` via
`$crate::evidence::rows`), `evidence_json!`, `repo_str!`, `repo_bytes!`, `repo_json!`,
`yu_test_support::evidence` row/JSON decoders, `synthetic` AOT fixture generators, and
`game_root(repo)` (`YU_SMOKE_GAME` override). All macros resolve relative to `CARGO_MANIFEST_DIR`, so
moving a test never breaks paths. Most crates use it as a `dev-dependency`; `yu-vm` also lists it under
normal `[dependencies]` because the `aot-fixture` binary (`src/bin/aot_fixture.rs`) calls
`yu_test_support::synthetic::write_aot_fixture`.

Modules use `foo.rs` alongside a `foo/` directory for children (not `foo/mod.rs`). Large modules are
split by responsibility (`cg/apply.rs`, `frame/order.rs`, `handlers/control/loops.rs`), not by type name
(generic file names repeated everywhere) or `_group` suffix. Since `3a600fbf`, cross-crate callers import
types from the crate that defines them (`yu_model`, `yu_format`, `yu_diag`) rather than through
re-exports on `yu-vm` or `yu-engine`; within a crate, module files still re-export child items where that
keeps call sites short (`pub use state::TextState` in `yu-model/src/text.rs`). Child modules avoid
`use super::*` (only one occurrence remains in `src/`, prefer explicit or `super::name` imports). Per-format
siblings sit under namespace modules (`crates/yu-format/src/script.rs`, `image.rs`, `movie.rs`,
`save.rs`). Soft `src`/`tests` size guidelines (~450/~500 lines) exist but generated files such as
`yu-backend-deko3d/src/ffi.rs` exceed them.

Keep `#[test]` code and `mod tests` out of `src/`. Normal and target dependencies between workspace
`yu-*` crates form an acyclic layering (dev-dependencies are exempt; target-specific Horizon dependencies
are included below):

| Layer | Crates |
| --- | --- |
| 0 | `yu-diag` (`Diag` records), `yu-horizon` (Horizon / libnx OS bindings; `getrandom`/`libc` external deps only), `yu-shader` (GLSL generation and libuam bindings) |
| 1 | `yu-backend-deko3d` (first-party wgpu-hal on deko3d; depends on `yu-shader`), `yu-font` (font loading/rasterization), `yu-format` (YU-RIS formats, text codecs, JSON) |
| 2 | `yu-model` (value, expr, event, table, text, input, scriptpos, clock types; depends on `yu-diag` and `yu-format`), `yu-vfs` (archives, path lookup, encodings; depends on `yu-diag` and `yu-format`) |
| 3 | `yu-gfx` (layer model and command semantics), `yu-save` (save data; depends on `yu-horizon` on Horizon), `yu-sound` (audio decode and mixing), `yu-test-support` (evidence readers and synthetic fixtures; depends on `yu-format`, `yu-model`, `yu-vfs`), `yu-translate` (translation tools; depends on `yu-format`, `yu-model`, `yu-vfs`) |
| 4 | `yu-render` (soft and wgpu backends; depends on `yu-backend-deko3d` on Horizon, plus `yu-shader` with `backend-wgpu`), `yu-vm` (script VM and AOT, including the `yu-aot` and `aot-fixture` binaries; normal dependency on `yu-test-support`) |
| 5 | `yu-engine` (boot, frame scheduling, scenario flow; depends on `yu-vm`, `yu-gfx`, `yu-render` with `backend-soft,backend-wgpu`, `yu-save`, `yu-sound`, `yu-font`, `yu-format`, `yu-vfs`, `yu-model`, `yu-diag`) |
| 6 | `yu-export` (offline text/translation exporter; bins `yu-export` and `yu-unpack`; depends on `yu-engine`, `yu-vm`, `yu-vfs`, `yu-format`, `yu-model`), `yu-host` (Switch host: SDL window/events, presenter, audio, save wiring; depends on `yu-engine`, `yu-model`, `yu-render` with `backend-wgpu`, `yu-sound`, and `yu-horizon` on Horizon; bin `euphoria-switch` at `src/main.rs`) |
| 7 | `yu-devtools` (host devtools and perf/smoke harnesses; depends on `yu-engine`, `yu-host`, `yu-render` with `backend-wgpu`, `yu-vm`, `yu-gfx` with `capture-probe`, `yu-format`, `yu-model`, `yu-vfs`) |

The `shader-dksh` binary in `yu-render` (`shader-compiler` feature) compiles pipeline stages to DKSH via
libuam and is run by `tools/uam/docker-build.sh` into `switch/shaders/`. The NSP build runs
`shader-dksh-check` (`backend-wgpu` feature) to verify that committed set ([UAM.md](UAM.md)); the game
itself links `yu-shader` for GLSL generation and `yu-backend-deko3d` loads the precompiled `.dksh` files.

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
`--aot-profile`, `--graphics-profile`, `--strict`, `--true-names`, `--clock HH:MM:SS`, `--out <dir>`,
`--save-baseline <file>`, `--fail-on never|critical|warn`. `--native-profile` conflicts with
`--vm-profile` and `--aot-profile` because command tracing disables native dispatch.

`euphoria-perf` sets the script clock to `2026-11-12 12:34:20` for repeatable menu and save timestamp
formatting (`--clock` changes the time on that date). Frame timings use the host monotonic clock.

In each scenario's `report.json` entry (written under `--out`, default `target/perf`):

- `logical_commands = native + archived + runtime + generic + unbound` counts every executed command
  (including fused-loop iterations); `scheduled_commands` sums scheduler step counts.
- `aot_commands` is `AotStats.native` (commands executed inside emitted native blocks, i.e. native-chain
  commands not lowered to inline Plan steps or inline runtime handlers); `archived_commands` is
  `AotStats.archived` (commands lowered to `Plan` ops and executed from the compiled/archive plan table,
  both inline inside native chains via `inline_planned_count` and via `step_plan` / `record_planned`
  when `from_archive` is set). `aot_blocks` and `aot_chains` count native blocks and runs of consecutive
  blocks. Keep the project-wide `sum(aot_commands) / sum(logical_commands)` definition in mind when
  comparing with `RENDER-2.0.md` gates, and also report `aot_commands + archived_commands` when measuring
  total lowered coverage, since most plan-inlined commands sit in `archived`.
- `generic_commands` (`step_generic`), `unbound_commands` (`Plan` execution when `from_archive` is
  false), `runtime_commands` (unlowered commands dispatched through `bound_runtime` outside the inline
  native-chain list), and `lowered_scripts` (scripts falling back to local lowering because `aot::load`
  rejected the archive or `data_loose` is set) expose remaining non-native or non-archive execution.
  Run with `--unfused` to route commands through the unfused/interpreter path (`fast_mode` disabled in
  `crates/yu-vm/src/vm/task_executor.rs`) and compare `opcode_hits`, diagnostics, and screenshots.
- With `--gpu`, each step records `rendered_frames` plus `peak_render` and `peak_submit` (slowest render
  and longest submission without readback). `mean_render_phases_ms` averages plan, encode, submit or
  readback, and tail over ticks (reused frames count as zero). `--render-profile` enables per-`COPY`
  timing (`apply_copy_us` inside `image_and_copy_us`); submit and readback measure host time including
  waits.

## Switch smoke

Build the NSP ([BUILD.md](BUILD.md)) and run the [hardware check](UAM.md#hardware-check) on the console
to confirm that every shader requested at runtime was precompiled.

For translation review and contract tooling, see the [translation guide](translate/README.md).
