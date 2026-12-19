# Development

Host development happens at the repository root (the cargo workspace root). The pinned nightly
applies automatically through `rust-toolchain.toml`.

`cargo fmt` needs the nightly rustfmt: a stable one ignores the nightly-only options in
`rustfmt.toml` (`group_imports`, `imports_granularity`, `comment_width`, `wrap_comments`,
`format_code_in_doc_comments`) and prints `unstable features are only available in nightly channel`
warnings. `cargo`, `cargo-fmt` and `rustfmt` must resolve to the rustup proxies in `~/.cargo/bin`
(a Homebrew `rust` earlier in `PATH` shadows them), and the pinned toolchain needs its `rustfmt`
component (`rustup component add rustfmt --toolchain nightly-2026-11-25`).

## Checks

```bash
cargo fmt --all --check
cargo check --workspace --all-targets --locked
cargo test --workspace --tests
```

`--tests` skips doctests: there are no doc comments to test. In `yu-backend-deko3d` the AArch64
register read and the libnx import are compiled only for the targets that provide them, so its unit
tests also run on an x86 host.

A few `yu-save` tests are `#[ignore]`d and require local sample corpora (`YURIS_*`
environment variables). The AOT tests in `yu-vm` compile only when `YU_AOT_RS` points at a
`yu-aot` build, which sets the `yu_aot` cfg they are gated on:

```bash
cargo run --locked -p yu-aot -- game target/yu-native.rs
YU_AOT_RS="$PWD/target/yu-native.rs" cargo test -p yu-vm
```

`yu-render`'s backend tests are gated on their features: `cargo test -p yu-render --features
backend-soft,backend-wgpu`.

## Test layout

Tests live in `crates/<crate>/tests/`, never under `src/`. The tree mirrors `src/`: the tests
for `src/foo.rs` are in `tests/foo.rs`, the tests for `src/foo/bar.rs` are in `tests/foo/bar.rs`
with the test crate root at `tests/foo/main.rs`, and tests of the crate root go to
`tests/<crate>.rs`. Every entry file is one integration test crate; the lib is built without
`cfg(test)`, so items under test are `pub` and test-only helpers live in the test files. The one
exception is the `euphoria-perf` binary under `yu-devtools/src/bin/perf/`: a binary target cannot
be imported by an integration test, so its unit tests stay in the files they cover.

`yu-test-support` is the shared dev-dependency. `evidence!("name.flat.tsv")` reads
`reverse/evidence/` rows, `repo_str!`/`repo_bytes!` include a repository-relative file, and
`yu_test_support::evidence::{get, ints, floats, ...}` decode the rows. All of them anchor at the
crate's `CARGO_MANIFEST_DIR`, so moving a test file never breaks a path.

Large modules are split by responsibility into submodules (`yu-gfx/src/state/`, `yu-vm/src/vm/`,
`yu-render/src/wgpu/plan/`, ...). The parent re-exports the public items, so existing paths keep
working; members that only sibling modules need are `pub(super)` or `pub(crate)`. Name a split
file after what it holds (`cg/apply.rs`, `frame/order.rs`, `handlers/control/loops.rs`), never
after the type it implements (`vm.rs`, `gfx_state.rs`) or with a `_group` suffix; when a module
only forwards to children, fold it into its parent instead of keeping an empty `impl` shell.
Format-heavy sibling files (`ystb.rs`, `ycg.rs`, ...) are grouped under a namespace module that
only declares them (`yu-format/src/script.rs`, `image.rs`, `movie.rs`, `save.rs`); a type that
several sibling modules depend on (`FaceId`, `Clear`, `Entry`) lives in its own module so the
dependents do not cycle. Files that are one generated table (`sysvar_abi/decls.rs`,
`perf/scenario_defs.rs`), one bindgen dump (`yu-backend-deko3d/src/ffi.rs`) or one `hal` trait
implementation stay whole and are listed with a reason in `tools/check_rust_layout.py`. Test
crates follow the same rule: a large `tests/foo.rs` becomes `tests/foo/main.rs` plus themed
`tests/foo/<topic>_tests.rs` files, and shared helpers stay in the crate root as `pub` items.

`python3 tools/check_rust_layout.py` (also run by the pre-commit hook) enforces the layout: no
test code under `src/`, no direct `reverse/evidence` path outside `yu-test-support`, and a
300-line limit for handwritten `.rs` files in `src/` and `tests/`. Files that still exceed the
limit are listed explicitly in the script's exemption lists; split one, then remove its entry.
Generated files and FFI bindings are listed individually in `tools/check_rust_layout.py`.

For the desktop save/load smoke test, run from the repository root with local game data and a Metal or GL adapter. It uses a temporary save directory under `target/`, checks the on-disk thumbnail against the full-resolution scene frozen when the menu opens, restarts the engine, loads the first player slot and checks scenario progress and text.

```bash
cargo run --locked -p yu-aot -- game target/save-smoke.rs
YU_AOT_RS="$PWD/../target/save-smoke.rs" cargo test --profile fast --locked -p yu-devtools --test save_roundtrip -- --ignored
```

After building a bundled NSP, use the staged RomFS to test the translation and resources selected for that package. `YU_SMOKE_GAME` accepts an absolute path or a path relative to the repository root. It defaults to `game/`; an explicit directory must contain `pac/bn.ypf`. Saves still go to temporary directories under `target/`.

```bash
YU_SMOKE_GAME=target/nsp/romfs/game YU_AOT_RS="$PWD/../target/yu-native.rs" \
  cargo test --profile fast --locked -p yu-devtools --test save_roundtrip --test resource_lifecycle -- --ignored --test-threads=1
```

Install [pre-commit](https://pre-commit.com) once per machine (`brew install pre-commit` or `pipx install pre-commit`), then enable the hook once per clone: `pre-commit install`. The hooks are defined in `.pre-commit-config.yaml`. They block commits with unformatted Rust or a broken Rust layout, and check staged [translation contracts](translate/maintenance.md#提交前校验) when a Markdown file under `docs/translate/contracts/` changes. Hooks see only the staged content. The editable guides live directly in `docs/translate/`.

## Translation tools

See the [translation guide](translate/README.md) for building and testing `yu-translate`, reviewing translations, restoring sessions and maintaining contracts.

## Layout

| Path | Contents |
| --- | --- |
| `crates/yu-diag` | Layer 0: `Diag` error records with severity, boundary and location. |
| `crates/yu-format` | Layer 1: YU-RIS file formats, text codecs and JSON. |
| `crates/yu-font` | Layer 1: font loading and rasterization. |
| `crates/yu-shader` | Layer 1: GLSL generation for deko3d; the host tools `dksh` (`compiler` feature) and `dksh-check` (`check` feature) live here. |
| `crates/yu-model` | Layer 2: shared value, event, table, text, input and clock types. |
| `crates/yu-vfs` | Layer 2: archive mounting, path lookup and encoding detection. |
| `crates/yu-platform` | Layer 3: Horizon glue, disk query, input translation, movie decode. |
| `crates/yu-sound` | Layer 3: audio decoding and mixing. |
| `crates/yu-backend-deko3d` | Layer 3: first-party wgpu-hal backend on deko3d. |
| `crates/yu-vm` | Layer 4: script VM and scenario execution. |
| `crates/yu-gfx` | Layer 4: compositor frame model and command semantics. |
| `crates/yu-save` | Layer 5: save data. |
| `crates/yu-render` | Layer 5: renderer contracts plus the soft and wgpu backends. |
| `crates/yu-engine` | Layer 6: boot, frame scheduling and scenario flow. |
| `crates/yu-host` | Layer 7: Switch host: app loop, presenter, audio, save wiring. |
| `crates/yu-translate` | Tool: translation review and packing. |
| `crates/yu-aot` | Tool: script ahead-of-time compiler. |
| `crates/yu-devtools` | Tool: developer binaries such as `euphoria-perf`, `disasm` and `ypf-unpack`. |
| `crates/yu-test-support` | Shared test readers for `reverse/evidence/` and repository files. |

Every crate may only depend on a lower layer. `tools/check_crate_layers.py` checks the
dependency sections of each manifest against the layer table at the top of that script.

The `dksh` binary in `yu-shader` is a host build tool gated behind the `compiler` feature: it compiles
the WGSL shaders to DKSH through libuam and is only built by `tools/uam/docker-build.sh`, which stores
the result in `switch/shaders/`. The NSP build runs `dksh-check` instead: it regenerates and hashes the
GLSL of every shader stage and fails when the committed set does not match (see [UAM.md](UAM.md)). The
library part, which the game binary links, only generates GLSL.

## Performance suite

`euphoria-perf` drives the real game data through the main screens (title, dialogue, settings,
save/load, log, CG gallery, hover, idle) plus bottleneck probes: `s139-sprites` (sprite-switch
stretch via a debug jump), `log-scale` (opens LOG after ~1500 fast-forwarded frames), `save-storm`
(four quick saves in a row) and `movie` (the real `es.MOVIEPLAY.SET` call site).

```bash
cargo build --profile fast -p yu-devtools --bin euphoria-perf
cd .. && ./target/fast/euphoria-perf game            # regular scenarios
./target/fast/euphoria-perf game --long              # add a 3000-frame story scan
./target/fast/euphoria-perf game --scenario s139-sprites --shots
./target/fast/euphoria-perf game --vm-profile        # per-command cost for page entries
./target/fast/euphoria-perf game --gpu --render-profile --scenario title-config,menu-config
./target/fast/euphoria-perf game --baseline target/perf/baseline.json
```

`euphoria-perf` starts the script clock at 2026-11-12 12:34:20 for repeatable menu and save timestamp formatting. Use `--clock HH:MM:SS` to exercise other times on that date. Frame timings still use the host monotonic clock.

In each scenario, `aot_blocks` counts executed native blocks and `aot_chains` counts runs of consecutive blocks. Their ratio measures the average number of blocks per VM dispatch into native code. Compute native coverage as `aot_commands / logical_commands` (sum both fields across scenarios before dividing). `logical_commands` counts each executed opcode, including iterations inside fused loops. `scheduled_commands` sums the scheduler's step counts. Run the same scenarios with `--unfused` to dispatch each command through the interpreter and compare `opcode_hits` by opcode, audits and screenshots. Keep reference timings separate from performance measurements.

With `--gpu`, each step in `report.json` includes `rendered_frames` and `peak_render` and `peak_submit` samples for the slowest render and the longest submission without screen readback, respectively. `mean_render_phases_ms` averages plan, encode, submit or readback, and tail over all ticks, counting reused frames as zero. `--render-profile` enables per-COPY timing. `apply_copy_us` is part of `image_and_copy_us`; asset upload and decode can overlap these measurements. Submit and readback measure host time, including any waits.

## Switch smoke

Build the NSP and run the [hardware check](UAM.md#hardware-check) on it; it verifies
that every shader the runtime requests was precompiled.
