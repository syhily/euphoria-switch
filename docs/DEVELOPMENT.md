# Development

Host development happens inside `engine/` (the cargo workspace root). The pinned nightly applies
automatically through `engine/rust-toolchain.toml`; the workspace directory is configured to keep
cargo output in the repository-root `target/`.

## Checks

```bash
cd engine
cargo fmt --all --check
cargo check --workspace --all-targets --locked
cargo test --workspace --lib
```

`cargo test --workspace` runs the library and doc tests; a few `yu-save` tests are
`#[ignore]`d and require local sample corpora (`YURIS_*` environment variables).

For the desktop save/load smoke test, run from `engine/` with local game data and a Metal or GL adapter. It uses a temporary save directory under `target/`, checks the on-disk thumbnail against the full-resolution scene frozen when the menu opens, restarts the engine, loads the first player slot and checks scenario progress and text.

```bash
cargo run --locked -p yu-rt --example yu-aot -- ../game ../target/save-smoke.rs
YU_AOT_RS="$PWD/../target/save-smoke.rs" cargo test --profile fast --locked -p yu-host-switch --test save_roundtrip -- --ignored
```

After building a bundled NSP, use the staged RomFS to test the translation and resources selected for that package. `YU_SMOKE_GAME` accepts an absolute path or a path relative to the repository root. It defaults to `game/`; an explicit directory must contain `pac/bn.ypf`. Saves still go to temporary directories under `target/`.

```bash
YU_SMOKE_GAME=target/nsp/romfs/game YU_AOT_RS="$PWD/../target/yu-native.rs" \
  cargo test --profile fast --locked -p yu-host-switch --test save_roundtrip --test resource_lifecycle -- --ignored --test-threads=1
```

Enable the pre-commit hook once per clone: `git config core.hooksPath engine/hooks`. It blocks
commits with unformatted Rust.

## Translation tools

See the [translation CLI guide](../switch/assets/translate/README.md) for `validate`, `qa`,
`split`, `merge`, `normalize`, `scan` and the mapping from the Python scripts. The Python
entry points and their resources remain available for existing workflows.

From `engine/`, use the built-in `yu-translate` commands:

```bash
cargo run --locked -p yu-translate -- review
cargo run --locked -p yu-translate -- review --full --generate-only
cargo run --locked -p yu-translate -- pack
cargo test --locked -p yu-translate
```

The first command opens the local review page. `review --no-browser` prints its URL.
Paths passed to `review` are relative to the Git root. `--base REV` changes the comparison
base; `--pr NUMBER` uses `gh` and an isolated worktree and pushes reviewed commits to the
PR source branch. The Switch build uses the compatible `pack-translation` binary.

Use `--full` to open all scene files, including unchanged text. The default scene directory
supports switching between changes and the entire manuscript in the sidebar. Local review
sessions and notes live under `.translation-review/`; the tool imports legacy files from
`target/review/` on first use. Each record keeps up to 20 prior snapshots under its sibling
`backups/` directory. To restore one, stop the tool and copy the chosen snapshot over its
corresponding JSON file before restarting.

The `yu-translate` binary embeds the web assets and uses `yu_rt::TextState` directly for
glyph positions. It reads `game/pac/bn.ypf` for dynamic address slots when available.
Preview dimensions and font settings are adjustable. Static HTML uses the browser estimate.

## Layout

| Path | Contents |
| --- | --- |
| `engine/crates/yu-rt` | VM, scenario execution, value model. |
| `engine/crates/yu-gfx` | Compositor frame model and command semantics. |
| `engine/crates/yu-render` | Renderer contracts plus the soft and wgpu backends. |
| `engine/crates/yu-uam-glsl` | Pure-Rust GLSL generation for deko3d (`write_glsl`). |
| `engine/crates/yu-backend-deko3d` | First-party wgpu-hal backend on deko3d. |
| `engine/crates/yu-platform` | Horizon glue, disk query, input translation, movie decode. |
| `engine/crates/yu-host-switch` | Switch host: app loop, presenter, audio, save wiring. |

`switch/tools/dksh` is a standalone host build tool (not a workspace member): it compiles the WGSL
shaders to DKSH at build time.

## Performance suite

`euphoria-perf` drives the real game data through the main screens (title, dialogue, settings,
save/load, log, CG gallery, hover, idle) plus bottleneck probes: `s139-sprites` (sprite-switch
stretch via a debug jump), `log-scale` (opens LOG after ~1500 fast-forwarded frames), `save-storm`
(four quick saves in a row) and `movie` (the real `es.MOVIEPLAY.SET` call site).

```bash
cd engine && cargo build --profile fast -p yu-host-switch --bin euphoria-perf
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
