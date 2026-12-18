# Development

Host development happens at the repository root (the cargo workspace root). The pinned nightly
applies automatically through `rust-toolchain.toml`.

## Checks

```bash
cargo fmt --all --check
cargo check --workspace --all-targets --locked
cargo test --workspace --tests
```

`--tests` skips doctests: `yu-backend-deko3d` embeds AArch64 inline assembly that an x86 host
cannot assemble when cargo builds the lib for doctests. There are no doc comments to test.

A few `yu-save` tests are `#[ignore]`d and require local sample corpora (`YURIS_*`
environment variables). The AOT tests in `yu-rt` compile only when `YU_AOT_RS` points at a
`yu-aot` build, which sets the `yu_aot` cfg they are gated on:

```bash
cargo run --locked -p yu-rt --example yu-aot -- game target/yu-native.rs
YU_AOT_RS="$PWD/target/yu-native.rs" cargo test -p yu-rt
```

`yu-render`'s backend tests are gated on their features: `cargo test -p yu-render --features
backend-soft,backend-wgpu`.

## Test layout

Tests live in `crates/<crate>/tests/`, never under `src/`. The tree mirrors `src/`: the tests
for `src/foo.rs` are in `tests/foo.rs`, the tests for `src/foo/bar.rs` are in `tests/foo/bar.rs`
with the test crate root at `tests/foo/main.rs`, and tests of the crate root go to
`tests/<crate>.rs`. Every entry file is one integration test crate; the lib is built without
`cfg(test)`, so items under test are `pub` and test-only helpers live in the test files. The one
exception is `yu-host-switch/src/bin/perf.rs`: a binary target cannot be imported by an
integration test, so its unit tests stay in the file.

`yu-test-support` is the shared dev-dependency. `evidence!("name.flat.tsv")` reads
`reverse/evidence/` rows, `repo_str!`/`repo_bytes!` include a repository-relative file, and
`yu_test_support::evidence::{get, ints, floats, ...}` decode the rows. All of them anchor at the
crate's `CARGO_MANIFEST_DIR`, so moving a test file never breaks a path.

Large modules are split by responsibility into submodules (`yu-gfx/src/state/`, `yu-rt/src/vm/`,
`yu-render/src/wgpu/plan/`, ...). The parent re-exports the public items, so existing paths keep
working; members that only sibling modules need are `pub(super)` or `pub(crate)`.

`python3 tools/check_rust_layout.py` (also run by the pre-commit hook) enforces the layout: no
test code under `src/`, no direct `reverse/evidence` path outside `yu-test-support`, and a
300-line limit for handwritten `.rs` files in `src/` and `tests/`. Files that still exceed the
limit are listed explicitly in the script's exemption lists; split one, then remove its entry.
Generated tables (`codec/table_*.rs`) and the deko3d bindings are exempt by prefix.

For the desktop save/load smoke test, run from the repository root with local game data and a Metal or GL adapter. It uses a temporary save directory under `target/`, checks the on-disk thumbnail against the full-resolution scene frozen when the menu opens, restarts the engine, loads the first player slot and checks scenario progress and text.

```bash
cargo run --locked -p yu-rt --example yu-aot -- game target/save-smoke.rs
YU_AOT_RS="$PWD/../target/save-smoke.rs" cargo test --profile fast --locked -p yu-host-switch --test save_roundtrip -- --ignored
```

After building a bundled NSP, use the staged RomFS to test the translation and resources selected for that package. `YU_SMOKE_GAME` accepts an absolute path or a path relative to the repository root. It defaults to `game/`; an explicit directory must contain `pac/bn.ypf`. Saves still go to temporary directories under `target/`.

```bash
YU_SMOKE_GAME=target/nsp/romfs/game YU_AOT_RS="$PWD/../target/yu-native.rs" \
  cargo test --profile fast --locked -p yu-host-switch --test save_roundtrip --test resource_lifecycle -- --ignored --test-threads=1
```

Install [pre-commit](https://pre-commit.com) once per machine (`brew install pre-commit` or `pipx install pre-commit`), then enable the hook once per clone: `pre-commit install`. The hooks are defined in `.pre-commit-config.yaml`. They block commits with unformatted Rust or a broken Rust layout, and check staged [translation contracts](translate/maintenance.md#提交前校验) when a Markdown file under `docs/translate/contracts/` changes. Hooks see only the staged content. The editable guides live directly in `docs/translate/`.

## Translation tools

See the [translation guide](translate/README.md) for building and testing `yu-translate`, reviewing translations, restoring sessions and maintaining contracts.

## Layout

| Path | Contents |
| --- | --- |
| `crates/yu-rt` | VM, scenario execution, value model. |
| `crates/yu-gfx` | Compositor frame model and command semantics. |
| `crates/yu-render` | Renderer contracts plus the soft and wgpu backends. |
| `crates/yu-uam-glsl` | Pure-Rust GLSL generation for deko3d (`write_glsl`). |
| `crates/yu-backend-deko3d` | First-party wgpu-hal backend on deko3d. |
| `crates/yu-platform` | Horizon glue, disk query, input translation, movie decode. |
| `crates/yu-host-switch` | Switch host: app loop, presenter, audio, save wiring. |
| `crates/yu-test-support` | Shared test readers for `reverse/evidence/` and repository files. |

`tools/dksh` is a standalone host build tool (not a workspace member): it compiles the WGSL
shaders to DKSH at build time.

## Performance suite

`euphoria-perf` drives the real game data through the main screens (title, dialogue, settings,
save/load, log, CG gallery, hover, idle) plus bottleneck probes: `s139-sprites` (sprite-switch
stretch via a debug jump), `log-scale` (opens LOG after ~1500 fast-forwarded frames), `save-storm`
(four quick saves in a row) and `movie` (the real `es.MOVIEPLAY.SET` call site).

```bash
cargo build --profile fast -p yu-host-switch --bin euphoria-perf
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

Build the NSP and run the checklist in [SHADER-SMOKE.md](SHADER-SMOKE.md) on hardware; it verifies
that every shader the runtime requests was precompiled.
