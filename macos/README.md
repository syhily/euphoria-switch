# euphoria-macos

Native macOS host for euphoria (AppKit + Metal + CoreAudio), structured as a standalone Cargo workspace with its own
`Cargo.lock`. It reuses the shared crates (`yu-engine`, `yu-render`, `yu-sound`, `yu-font`, `yu-gfx`, `yu-vm`, `yu-format`,
`yu-vfs`, `yu-host`) and implements the platform layer natively with AppKit and Metal.

## Building

Run from the repository root on macOS:

```sh
./tools/build/build-macos.sh

# Only the bundle without embedded game/ data (skip full DMG)
EUPHORIA_MACOS_BUNDLE_GAME=0 ./tools/build/build-macos.sh
```

Prerequisites: Xcode or Command Line Tools (Metal toolchain and C compiler), `cmake`, `python3`, and `rustup` (installs
`nightly-2026-11-25` and the `x86_64-apple-darwin` / `aarch64-apple-darwin` targets automatically). FreeType is built
statically per architecture so the universal binary links only Apple system libraries.

Outputs under `dist/macos/` (one Universal binary build produces both disk images by default):

- `Euphoria.HD-<version>-macOS-universal-headless.dmg` — program-only disk image without `game/` (users pick their
  original game folder on first launch)
- `Euphoria.HD-<version>-macOS-universal.dmg` — full disk image with `game/pac`, `yscfg.dat`, and `yssfs.dat` embedded
- `Euphoria HD.app` — Universal (`x86_64` + `arm64`) application bundle with ad-hoc codesign; left in the bundled layout
  when `game/` is present locally, otherwise in the headless layout

Both DMGs are disabled with `EUPHORIA_MACOS_DMG=0`.

Optional environment variables:

- `EUPHORIA_MACOS_BUNDLE_GAME=0|1|auto` — also build the full DMG with embedded `game/` data (default `1`; `auto` bundles
  when `game/pac` exists). The headless DMG is always produced.
- `EUPHORIA_MACOS_AOT=0|1|auto` — script AOT compilation (default `auto`, enabled when `game/pac/bn.ypf` exists)
- `EUPHORIA_MACOS_PRECOMPILE_SHADERS=0|1` — precompile Metal `.metallib` libraries via `shader-pack msl` (default `1`;
  missing shader entries fall back to runtime WGSL)
- `EUPHORIA_MACOS_DIST=<dir>` — output directory (default `dist/macos`)

Window presentation uses Metal via shared `WindowPresenter` with aspect-ratio-preserving letterboxing.

## Bundled Resources

Fonts, Chinese UI image overrides, movie subtitles, cursors, and precompiled translations (`yusub`) are
zlib-compressed into a single `localization_pack.bin` by `macos/build.rs` and embedded into the executable in
Mach-O section `__DATA_CONST,__yulocal`. In `build-macos.sh` Universal builds (`EUPHORIA_MACOS_UNIVERSAL=1`), the
pack is linked **only into the `arm64` slice**; the `x86_64` slice carries just `(offset, len)` table entries and
reads slices of that same in-binary section from its own universal executable at runtime
(`src/embedded_pack.rs`), so both architectures share one embedded copy. Plain `cargo build` (without
`EUPHORIA_MACOS_UNIVERSAL=1`) embeds the pack directly in whichever single architecture is being built. Only the
three bundled Chinese fonts are loaded (`host_fonts_only`); system fonts are never enumerated. Precompiled
`.metallib` libraries are placed in `Contents/Resources/metallib/`, and licenses in `Contents/Resources/licenses/`.

## Running

Place `Euphoria HD.app` in a directory or run it directly. In the headless DMG `Contents/Resources/game` is omitted, so
on first launch the app shows an alert reminding you to select the original game folder, then opens a folder picker
(`NSOpenPanel`). Both prompts and the system folder picker follow the macOS preferred language (Simplified Chinese,
Traditional Chinese, Japanese, or English fallback). You can pick the folder containing `pac/` (or `game/`), or `pac/`
itself; the choice is validated and saved to `~/Library/Application Support/Euphoria HD/game_dir.txt` so subsequent launches
find it automatically. Game data lookup order:

1. `--data <dir>` or `EUPHORIA_DATA_DIR`
2. `Contents/Resources/game` inside the `.app` bundle
3. The directory saved in `~/Library/Application Support/Euphoria HD/game_dir.txt`
4. `~/Library/Application Support/Euphoria HD/game` (then `~/Library/Application Support/Euphoria/game`)
5. `game/` under the current working directory

Saves are written to `~/Library/Application Support/Euphoria HD/save`; diagnostics (`boot.txt`, `error.txt`) are written
to `~/Library/Application Support/Euphoria HD/`.

### CLI Options

```text
--data <dir>          Game data directory (containing pac/*.ypf)
--save <dir>          Save directory (default: ~/Library/Application Support/Euphoria HD/save)
--help                Show usage
```

## Controls

Physical keys and mouse buttons are passed directly to the engine and handled by the original game scripts (see
[CONTROLS.md](../docs/CONTROLS.md) and the in-game `H` / `F12` shortcut screen). The window title is `Euphoria HD` (script
camouflage titles appear only while the camouflage screen is active).

- `Esc` or yellow window button / `Cmd + M` — script `_WINDOW_EXEC_MIN` / emergency evasion: minimizes to the Dock in tray
  mode (shows the menu-bar status item) or toggles the camouflage screen per `ESCMODE`.
- Click Dock icon / menu-bar status item — restores the window from tray/minimized state via `es.WindowMinimumTasktray2`.
- `Cmd + Q` or red close button — sets `_WINDOW_EXEC_CLOSE` and opens the game's exit confirmation dialog.
- `Option + Enter` — toggle windowed / fullscreen (handled by the script).
- App menu → `Reset Window Size` — restores the default window size and re-centers.
- `Enter` / `Space` / left click — advance text; right click / `Delete` — close message window; `Backspace` — backlog;
  hold `Ctrl` — skip; `A` auto, `S` quick-save, `L` quick-load, `Shift+S`/`Shift+L` save/load screens, `C` config, `H`/`F12`
  shortcut help, `T` title, `V` repeat voice, `W` virtual auto, `N` skip mode, `E` quit, `M` BGM mute, `P` previous choice,
  `Home` reset message window position.

## Tests

```sh
cargo test --manifest-path macos/Cargo.toml --tests --locked

# Static checks (clippy with root lint policy)
bash tools/rust-lints.sh clippy-macos
```

GPU smoke and visual-audit checks live under `tests/self_test/` and run as a separate `macos-self-test` binary on the
main thread (not part of the packaged app):

```sh
cargo build --release --manifest-path macos/Cargo.toml --bin macos-self-test --locked
./macos/target/release/macos-self-test --data game --self-test 120 --screenshot target/macos-self-test.png
./macos/target/release/macos-self-test --data game --visual-audit target/macos-visual-audit
```

The long-running resource soak test (`tests/soak/`, binary `macos-soak`) drives the real game on the Metal host
with automated input through ten scenarios (dialogue, skip, config, save/load, backlog, cg mode, movie,
return-to-title, mixed, lifecycle) after a warm-up that enters the story and touches the settings page and
backlog. The lifecycle scenario cycles through an engine restart, host suspend and resume, and a window resize,
taking a settled checkpoint after each cycle. Once per second it samples RSS and physical footprint
(`mach_task_self` VM info), `MTLDevice.currentAllocatedSize`, the live HAL resource counts and the
`texture_census()` registries behind them, the renderer's `gpu_memory()`/`cache_counts()` (the sink part broken
down by holder), surface-sink statistics (including the textures its closures and pool still hold), every decoded
`Texture` through the `yu_gfx::Pixels` registry (live textures, bytes and the ten largest holder call sites) and
the host-side caches (asset cache, prefetch queue, text bases, glyph sheets, fonts), the in-flight queue
submissions and their completion lag, frame-time percentiles, thread
and file-descriptor counts into `soak.csv`. `report.md` and `verdict.txt` apply the pass criteria: every
scenario was actually entered (its samples show the expected `ScreenKind` base and overlay), steady-state GPU growth
beyond the budgeted caches (Metal bytes and the renderer total minus the targets, surface pools, texture
caches, sink, text layers and uploads, each of which is judged by its own ceiling or the census gap) and the
growth of live malloc bytes (`mstats`) beyond the
attributed CPU memory (every decoded pixel from the `Pixels` registry, asset cache, prefetch queue, text bases,
glyph sheets, fonts, movie decoder, sound PCM) at most 1 MiB/min after
warm-up (a single-pass scenario is fitted on the 8 s window minima of its last quarter, after the one-time
caches have filled, a cyclic scenario on the second half of its last iteration since its per-iteration settled
checkpoints already compare the iterations, and the whole-run live-memory verdict groups the samples after the
warm-up cut by scenario, fits each group the same way and judges the worst slope, so a floor change between
scenarios is not growth; physical footprint is reported beside the live bytes because it also counts the
freed-but-dirty pages the allocator keeps),
per-iteration settled checkpoints of the cyclic scenarios and the return-to-title cycle within 110% of the first
checkpoint (Metal and the renderer total beyond those caches), second-half dialogue latency growth at most 20%,
zero validation, readback and script errors, no bind group pinning a retired texture, sink resident textures
within the surface budget, frozen CPU pixels
within the pixel budget, live HAL textures
beyond the census (`registry + idle_pool`) growing by no more than the swapchain allowance, stable
file-descriptor and thread counts. The exit code is non-zero when any criterion fails.

The residency columns feed two more tables in `report.md`. "Hot sets" lists, per scenario, what each cache
actually read against what it holds: frozen CPU pixels read within the warm window (`l0_resident_bytes`, the
L0 set the derived pixel budget follows, with `cpu_pixel_hot_peak` the 600-tick window peak) against the live ledger,
the distinct asset keys resolved per frame and their bytes (`asset_frame_touches`, `asset_frame_touch_bytes`)
against the store, the command-time store's adoptions versus synchronous decodes (`aux_adoptions`,
`aux_sync_loads`, `aux_sync_decode_us`), prefetch promotions against the pool, PCM loads, the idle and sink
pools, and glyph sheet/atlas hits. "Residency counters" gives the per-scenario eviction and remigration counts
with their idle-gap histograms (`pixel_reload_gap_*`, `asset_remig_gap_*`: under 1 s, 2 s, 5 s, 10 s, 30 s,
60 s and never), the decode time prefetch saves, the composite replay time and the pool hit rates; the
counters are summed from per-sample increases, so an engine restart that zeroes them does not go negative.
The L0 verdict fails when the frozen CPU pixels read in a tick exceed the largest derived pixel budget of the
run, and the cpu pixel verdict fails when the live pixel ledger grows after warm-up.
`--asset-cache-mb`, `--prefetch-mb`, `--cpu-pixel-budget-mb` (pins the otherwise derived budget) and
`--cpu-pixel-warm-ticks` override the defaults for budget sweeps; the overrides are re-applied after every
engine restart.

```sh
bash tools/run-tests.sh soak                         # smoke tier (~10 min) into target/macos-soak
SOAK_TIER=soak bash tools/run-tests.sh soak          # ~2 h; overnight runs ~8 h
./macos/target/release/macos-soak --data game --save target/soak-save --tier smoke --duration 300 \
  --scenarios dialogue,title --fast --out target/macos-soak-quick
```

`--duration` rescales a tier to a wall-clock budget, `--scenarios` selects a subset, `--fast` removes the 60 fps
pacing, `--validate` enables the Metal validation layer, and the thresholds accept overrides (`--max-gpu-growth`,
`--max-footprint-growth`, `--recycle-ratio`, `--latency-ratio`, `--warmup`). Always pass `--save` so quick saves
never touch the real save directory. Pass `--baseline <dir>` with a previous output directory to compare the two
builds: every scenario's steady-state (last third) median Metal, footprint, RSS and renderer GPU memory and its
p95 tick and frame time are listed against the baseline in `compare.md`, and a scenario whose worst ratio exceeds
`--compare-ratio` (default 1.15) fails the run, so a build-to-build regression is caught before a long soak.
`--horizon-budgets` applies the Horizon GPU budget table (`GpuBudgets::HORIZON`, keeping the host asset-cache cap)
to every scenario on Metal, which is how the Switch budgets are validated off the console; `swapchain_bytes` is
the presenter's estimated drawable memory (extent × format × three drawables), the part of
`metal_bytes − gpu_total` that the renderer does not own.

When a verdict fails, attribute it before changing budgets or caches:

1. Re-run the same scenarios with `--validate` and read `verdict.txt`: the failing criterion names the resource.
2. For GPU growth, compare `gpu_total` with `metal_bytes` and `swapchain_bytes` per scenario: growth in both is a
   renderer holder (`gpu_memory()` lists targets, surfaces, textures, sink, text, readback), growth only in
   `metal_bytes` is wgpu/Metal internal (staging, pipeline heaps). `WgpuRenderer::texture_holders(id)` and
   `texture_registry()` name the holder of every live texture.
3. For CPU growth, compare `malloc_live_bytes` with `footprint_bytes` and `rss_bytes`: live bytes growing is
   data (subtract `texture_store_bytes`, the bounded asset cache; `cpu_memory()` lists the renderer's other CPU
   holders), footprint or RSS growing while live bytes stay flat is allocator retention and fragmentation
   (`vmmap --summary <pid>` shows it as `FRAG SIZE` inside the malloc zones).
4. For CPU-side attribution run `sample <pid> 15 -file sample.txt` during the scenario; for a leak that only
   shows after an hour take an Instruments Allocations/VM Tracker snapshot at the start and end of the same
   scenario, and a Metal System Trace to see per-frame submits and readbacks.
5. For block counts and sizes the way the Switch sees them, run the real game through the Switch mock
   (`cargo test --manifest-path switch/Cargo.toml --test deko3d_flow -- --ignored --nocapture
   title_settings_through_switch_hal`): it prints `block_histogram()` output, the GPU mapping count and the
   renderer's memory and budgets per stage.
