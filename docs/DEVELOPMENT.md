# Development

Host development runs at the repository root (the Cargo workspace root) with the pinned nightly from
`rust-toolchain.toml` (`nightly-2026-11-25`).

`cargo fmt` needs the nightly rustfmt: a stable toolchain ignores the nightly-only options in
`rustfmt.toml` and warns about unstable features. `cargo`, `cargo-fmt`, and `rustfmt` must resolve to
the rustup proxies in `~/.cargo/bin` (a Homebrew Rust earlier in `PATH` shadows them), and the pinned
toolchain needs its `rustfmt` component (`rustup component add rustfmt --toolchain nightly-2026-11-25`).

## Checks

```bash
cargo fmt --all --check
cargo check --workspace --all-targets --locked
cargo test --workspace --tests
python3 tools/check_rust_layout.py
python3 tools/check_crate_layers.py
```

`--tests` skips doctests. Tests are integration tests under `crates/<crate>/tests/` (not `src/` unit
tests), so run package tests without `--lib` unless you specifically intend to filter to the library
target.

A few `yu-save` tests are `#[ignore]`d and need local corpora (`YURIS_OFFICIAL_SAVE`, `YURIS_*`). The
AOT tests in `yu-vm` are compiled only when `YU_AOT_RS` points at a `yu-aot` output pair, which enables
the `yu_aot` cfg in `crates/yu-vm/build.rs`:

```bash
cargo run --locked -p yu-aot -- game target/yu-native.rs
YU_AOT_RS="$PWD/target/yu-native.rs" cargo test -p yu-vm
```

`yu-render` backend tests are gated on features:
`cargo test -p yu-render --features backend-soft,backend-wgpu`.

### Game-data smoke tests

Desktop save/load smoke tests need local game data, a Metal or GL adapter, and (for AOT / resource
lifecycle cases) native AOT outputs and `ps`. They run from the repository root; the binaries live in
`crates/yu-devtools/tests/`:

```bash
cargo run --locked -p yu-aot -- game target/yu-native.rs
export YU_AOT_RS="$PWD/target/yu-native.rs"
cargo test --profile fast --locked -p yu-devtools --test save_roundtrip -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-devtools --test resource_lifecycle -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-devtools --test normal_runtime_parity -- --ignored --test-threads=1
```

`save_roundtrip` checks thumbnail capture against the scene frozen when the save menu opens, restarts
the engine, and verifies loading the first player slot and resuming. After packaging a bundled NSP, pass
`YU_SMOKE_GAME=target/nsp/romfs/game` (absolute, or relative to the repository root) to run these tests
against the staged RomFS and packed translations. Without `YU_SMOKE_GAME`, they use `game/`. Saves go to
temporary directories under `target/`; tests sharing a scenario save directory must not run
concurrently (`--test-threads=1`).

### Pre-commit hooks

Install pre-commit once (`brew install pre-commit` or `pipx install pre-commit`), then enable it once
per clone with `pre-commit install`. Hooks in `.pre-commit-config.yaml` run `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets --locked --quiet -- -D warnings`, `markdownlint-cli2` on all Markdown files
(rules and custom rules are configured in `.markdownlint-cli2.jsonc`), and translation-contract checks when
`docs/translate/contracts/*.md` files are staged. Hooks only see staged content.

## Code and test layout

Tests live in `crates/<crate>/tests/`, never under `src/`. The tree mirrors `src/`:

- A module at `src/<name>.rs` is tested in `tests/<name>` (a flat test file or a directory with test crate root
  `main.rs`); for example the tests for `src/state.rs` live in `tests/state/` rooted at `main.rs`.
- A nested module `src/` subdirectory maps to a `tests/` subdirectory with the same name, whose test crate root is
  `main.rs` (Cargo target name = directory name). For example `tests/capture/main.rs` defines the `capture` target and
  its matrix suites are `matrix::<module>::<test>` (real Rust module paths).
- Tests of the crate root live in a top-level integration test file named after the crate (for example `tests/perf.rs`
  in `yu-devtools`).
- Every entry file is its own integration test crate, compiled against the library built without
  `cfg(test)`, so items under test are `pub` and test-only helpers live in the test tree.

`yu-test-support` is the shared dev-dependency: `evidence!("name.flat.tsv")` reads `reverse/evidence/`,
`repo_str!` / `repo_bytes!` include repository files, and `yu_test_support::evidence` decodes rows. All
of them resolve relative to `CARGO_MANIFEST_DIR`, so moving a test never breaks paths.

Modules use `foo.rs` alongside a `foo/` directory for children (not `foo/mod.rs`). Large modules are
split by responsibility (`cg/apply.rs`, `frame/order.rs`, `handlers/control/loops.rs`), not by type name
(generic file names like `vm` or `state` repeated everywhere) or `_group` suffix. Parents declare their
own types or re-export child items; child modules import explicitly instead of `use super::*`. A module
that only forwards to children is folded into its parent. Per-format siblings sit under namespace
modules (`crates/yu-format/src/script.rs`, `image.rs`, `movie.rs`, `save.rs`), and types shared by
siblings get their own module to avoid cycles. Large top-level integration test files likewise become
`tests/foo/main.rs` plus themed `tests/foo/<topic>_tests.rs` files. Test files never import from each
other (`*_tests`); shared fixtures and helpers live in a non-test support module (such as
`tests/foo/support.rs` or `tests/foo/fixtures.rs`) or in `main.rs`.

`python3 tools/check_rust_layout.py` enforces: no `#[test]`/`#[cfg(test)]` or `mod tests` code under `src/`,
no direct `reverse/evidence` string in non-`yu-test-support` `src/` files, and a 300-line limit for every
`.rs` file in `src/` and `tests/`. The only exemptions are the exact paths in `LINE_EXEMPT` (external
constraints such as generated bindings and single trait implementations that cannot be split); keep the
list unchanged unless an external constraint requires it.

Every crate may depend only on strictly lower layers in `tools/check_crate_layers.py` (normal and
target dependencies; dev-dependencies are exempt). `tools/check_crate_layers.py` is the source of
truth for the layer table.

| Layer | Crates |
| --- | --- |
| 0 | `yu-diag` (`Diag` records), `yu-test-support` (evidence readers) |
| 1 | `yu-format` (YU-RIS formats, text codecs, JSON), `yu-font` (font loading/rasterization), `yu-shader` (GLSL and DKSH tools) |
| 2 | `yu-model` (value, event, table, text, input, clock types), `yu-vfs` (archives, path lookup, encodings) |
| 3 | `yu-platform` (Horizon glue, input translation, movie decode), `yu-sound` (audio decode and mixing), `yu-backend-deko3d` (first-party wgpu-hal on deko3d) |
| 4 | `yu-vm` (script VM and AOT), `yu-gfx` (layer model and command semantics) |
| 5 | `yu-save` (save data), `yu-render` (soft and wgpu backends) |
| 6 | `yu-engine` (boot, frame scheduling, scenario flow) |
| 7 | `yu-host` (Switch host: SDL window/events, presenter, audio, save wiring) |
| 8 | `yu-translate`, `yu-aot`, `yu-devtools` (tools) |

The `dksh` binary in `yu-shader` (`compiler` feature) compiles WGSL to DKSH via libuam and is run by
`tools/uam/docker-build.sh` into `switch/shaders/`. The NSP build runs `dksh-check` (`check` feature)
to verify that committed set ([UAM.md](UAM.md)); the game links only the GLSL generator library.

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
- `aot_commands` is the `native` counter (commands executed through native code); `aot_blocks` and
  `aot_chains` count native blocks and runs of consecutive blocks. Native dynamic share is
  `aot_commands / logical_commands` (sum both fields over scenarios before dividing).
- `generic_commands` / `unbound_commands` / `runtime_commands` and `lowered_scripts` expose non-AOT or
  non-bound execution. Run with `--unfused` to route commands through the unfused/interpreter path and
  compare `opcode_hits`, diagnostics, and screenshots.
- With `--gpu`, each step records `rendered_frames` plus `peak_render` and `peak_submit` (slowest render
  and longest submission without readback). `mean_render_phases_ms` averages plan, encode, submit or
  readback, and tail over ticks (reused frames count as zero). `--render-profile` enables per-`COPY`
  timing (`apply_copy_us` inside `image_and_copy_us`); submit and readback measure host time including
  waits.

## Switch smoke

Build the NSP ([BUILD.md](BUILD.md)) and run the [hardware check](UAM.md#hardware-check) on the console
to confirm that every shader requested at runtime was precompiled.

For translation review and contract tooling, see the [translation guide](translate/README.md).
