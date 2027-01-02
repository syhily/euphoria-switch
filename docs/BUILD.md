# Build and packaging

## Entry points

| Command | Result |
| --- | --- |
| `./tools/build/build-switch.sh` | Builds the `euphoria-switch-devkit` Docker image and builds/packages the Switch NSP inside it. |
| `./tools/build/build-switch.sh --in-container` | Runs the Switch build and packaging directly in a devkitPro shell; extra args are forwarded to `cargo build`. |
| `./tools/build/build-windows.sh` | Cross-builds `windows/` and packages `dist/windows/` (`--arch x86_64` default, or `--arch arm64`; also `EUPHORIA_WINDOWS_ARCH`). |
| `./tools/build/build-macos.sh` | Builds the Universal (`x86_64` + `arm64`) binary from `macos/` and packages DMGs into `dist/macos/` (override dir with `EUPHORIA_MACOS_DIST`). |
| `./tools/build/build-linux.sh` | Builds `linux/` for three architectures (`--arch x64\|arm64\|loongarch64\|all`, default `all`; also `EUPHORIA_LINUX_ARCH`) via zig cc and packages game-free `tar.gz` into `dist/linux/` (override with `EUPHORIA_LINUX_DIST`). |
| `./tools/build/review.sh` | Builds `yu-translate` into `target/fast/` when stale and runs `yu-translate review`. |

All packages are named `Euphoria.HD-<version>-<platform>` (or `-headless` / `-<arch>` variants) from the
shared `[workspace.package] version` in root `Cargo.toml`, read by `tools/build/version.sh` (`APP_VERSION`)
and used for package names, NACP/PE/`Info.plist` versions, and `CARGO_PKG_VERSION`:

| Platform | Variant env (default) | Artifact in `dist/` | Contents |
| --- | --- | --- | --- |
| Switch | `EUPHORIA_BUNDLE_GAME` (`auto`) | `switch/Euphoria.HD-<version>-Switch.nsp` or `...-Switch-headless.nsp` | `euphoria-switch.nsp` + `dist/switch/euphoria-switch.nacp`. `1` embeds `game/pac` + `ys*.dat` (requires `game/pac`), `0` omits them (copy `game/` to `sdmc:/switch/euphoria/game/` on SD), `auto` bundles when `game/pac` exists. |
| Windows x86_64 / arm64 | `--arch` / `EUPHORIA_WINDOWS_ARCH` (`x86_64`) | `windows/Euphoria.HD-<version>-Windows-x86_64.zip` or `...-Windows-arm64.zip` (staged under `windows/Euphoria.HD-Windows-<arch>/`) | `Euphoria HD.exe` (PE version info: `CompanyName` `CLOCKUP`, `ProductName`/`FileDescription` `Euphoria HD`, versions `<version>`) + `licenses/` + ARM64 `dxcompiler.dll`/`dxil.dll` on arm64 (reuses x86_64 DXIL modules). x86_64 uses `x86_64-pc-windows-gnu`, arm64 uses `aarch64-pc-windows-gnullvm`, both zig/lld. |
| macOS Universal | `EUPHORIA_MACOS_BUNDLE_GAME` (`1`) | `macos/Euphoria.HD-<version>-macOS-universal.dmg` (full) and `...-macOS-universal-headless.dmg` (always built) | `Euphoria HD.app` (`Contents/MacOS/Euphoria HD`, `Info.plist` `CFBundleName`/`CFBundleDisplayName` `Euphoria HD`, `CFBundleShortVersionString`/`CFBundleVersion` `<version>`, `NSHumanReadableCopyright` `Copyright © CLOCKUP`). Full bundles `game/pac`, `yscfg.dat`, `yssfs.dat`. Headless has no `Contents/Resources/game`: first launch prompts (`NSAlert`/`NSOpenPanel`) for game folder and saves it to `~/Library/Application Support/Euphoria HD/game_dir.txt` (`--data <dir>` or `EUPHORIA_DATA_DIR` overrides). |
| Linux x86_64 / arm64 / loongarch64 | never bundles game data | `linux/Euphoria.HD-<version>-Linux-x86_64.tar.gz`, `...-Linux-arm64.tar.gz`, `...-Linux-loongarch64.tar.gz` (staged under `linux/Euphoria.HD-Linux-<arch>/`) | `Euphoria_HD` ELF + `licenses/` + `Euphoria_HD.desktop` + `icon.jpg` + `README-Linux.txt`. Never includes `game/` (script and tar verifier reject `.ypf` and `game/`/`pac/` directories). First launch without `--data` / `EUPHORIA_DATA_DIR` runs an in-app confirm dialog then a folder picker (`kdialog` on KDE Plasma, `zenity` on GNOME/Ubuntu, tried in order on binary-spawn failure only) and saves the chosen path to `$XDG_DATA_HOME/euphoria/game_dir.txt` (default `~/.local/share/euphoria/game_dir.txt`; `EUPHORIA_LINUX_SUPPORT_DIR` overrides the support dir). Saves default to `$XDG_DATA_HOME/euphoria/save` (`--save` overrides). |

Build variables:

- Switch: `SWITCH_KEYSET` (default `$PWD/prod.keys` in container, `$HOME/.switch/prod.keys` otherwise;
  mounted read-only at `/run/euphoria-switch/prod.keys`); `EUPHORIA_AOT` (`1` requires `game/pac/bn.ypf`,
  `0` interpreter-only, `auto` default when `bn.ypf` exists). On macOS `EUPHORIA_MACOS_BUNDLE_GAME` accepts
  `1`/`0`/`auto` (`auto` builds full DMG when `game/pac` exists); `EUPHORIA_MACOS_DMG=0` skips DMGs,
  `EUPHORIA_MACOS_AOT` (`0|1|auto`, default `auto`) and `EUPHORIA_MACOS_PRECOMPILE_SHADERS` (`0|1`, default
  `1`) control AOT and `.metallib` precompilation. Windows also uses `EUPHORIA_WINDOWS_AOT` (default `auto`),
  and `EUPHORIA_WINDOWS_DXIL` (default `auto`; non-`0` compiles DXIL via `shader-pack hlsl` and Docker `dxc` at
  packaging time).
  Linux uses `EUPHORIA_LINUX_AOT` (`0|1|auto`, default `auto`), `EUPHORIA_LINUX_ARCH` (default `all`),
  and `EUPHORIA_LINUX_DIST` (default `dist/linux`). Switch always compiles DKSH via `uam` during
  `build-switch.sh` packaging.
- Platforms embed precompiled `yusub` translation metadata only when it is available locally: with
  `game/pac/bn.ypf` present, packaging scripts / `build.rs` build `localization.yusub` from `game/` and
  `localization/translate/` via `yu-yusub` (or reuse the local `target/*/localization.yusub` cache).
  `yusub` is a build artifact and is never committed to git (to avoid binary history bloat on translation
  edits). Without `game/` and a local cache, hosts embed an empty/absent `yusub` (`None` or `&[]`).
  `yusub` packaging path: `YU_YUSUB` on Switch (`switch/build.rs` embeds bytes), `macos/build.rs` /
  `windows/build.rs` / `linux/build.rs` (zlib-compressed `YUSUB_Z` static). Hosts load no `translate.json`
  at runtime.
- All platforms also bundle localization assets and subtitles from the repo (independent of `game/`): every
  non-pointer `localization/assets/**/*.png` (`cg/`, `cgsys/`, `emergency/`) is embedded by `build.rs` and
  inserted into `project.overlay()` at startup (Switch also keeps its raw `HOST_ASSETS` emergency entries,
  bakes the remaining 367 non-pointer PNGs into `localization_pack.rs`, and loads `host_subtitles()` through
  `EngineFactoryConfig::subtitles`), and all `localization/subtitles/*.ASS` files are embedded into
  `SUBTITLES`/`SUBTITLES_Z` for `SubtitleStore`.
- Linux packages also embed fonts, UI overlays, cursors, local `yusub` (`YUSUB_Z` when built from `game/` or
  local cache, empty otherwise) and Vulkan SPIR-V (`target/linux-build/spv` → `SPV_FILES`)
  into `Euphoria_HD` via ordinary `static` slices (SPIR-V is built at packaging time by `build-linux.sh`
  running `shader-pack spv` into `target/linux-build/spv`); they never embed `game/`. At startup Linux extracts
  `SPV_FILES` to `$XDG_DATA_HOME/euphoria/spv` and sets `GpuContext::spv_dir` (skipped when `YU_SPV_DIR`
  is set), where `yu-render` loads `.spv` through Vulkan `create_shader_module_passthrough` with an
  automatic WGSL fallback if a pipeline fails. Linux cross builds link static `libfreetype.a` (compiled
  per target by `tools/build/static-freetype.sh` via zig cc from `freetype-sys` C sources, PNG disabled)
  and static zlib (`LIBZ_SYS_STATIC=1`); audio loads `libasound.so.2` at runtime via `libloading`, so cross builds
  need no target C sysroot. Cross glibc baselines: glibc 2.35 for x86_64/aarch64 and glibc 2.36 for LoongArch64
  (`loongarch64-unknown-linux-gnu` uses the new-world ABI and `ld-linux-loongarch-lp64d.so.1`). Runtime needs
  Vulkan (`vulkan` wgpu feature), Wayland or X11, and optionally `libasound.so.2` (PipeWire-ALSA or PulseAudio).
  Both Ubuntu (GNOME/Kubuntu) and AOSC OS (KDE Plasma X11 or Wayland) run the same binary; AOSC's rolling glibc
  runs binaries built against the older Ubuntu-compatible baseline.
- Host helper bins (`yu-aot`, `yu-yusub`) build from the root `Cargo.toml` workspace; the Switch executable
  builds from `switch/Cargo.toml` (`[patch.crates-io]` points `libc` to `syhily/rust-libc` branch `switch`).

## Build steps (`build-switch.sh --in-container`)

1. **Environment** (`tools/build/env-switch.sh`): pins `nightly-2026-11-25`, exports devkitA64 `CC`/`CXX`/`AR`/
   `PKG_CONFIG` and flags, prepares patched `libc` for `-Zbuild-std` ([PATCHES-libc.md](PATCHES-libc.md)),
   and sets `BUILD_STD` (`-Zbuild-std=std,panic_abort -Zjson-target-spec --target switch/aarch64-nintendo-switch-newlib.json`)
   plus target `RUSTFLAGS`.
2. **Script AOT** (when enabled): `cargo run -p yu-vm --bin yu-aot -- game target/yu-native.rs` (profile from
   `crates/yu-vm/src/bin/aot/hot.tsv` via `include_str!`) writes `target/yu-native.rs` and `target/yu-native.yuir`;
   `YU_AOT_RS` points to the `.rs` file enabling `cfg(yu_aot)` in `yu-vm` and `yu-model` build scripts.
3. **Compile**: `cargo build --manifest-path switch/Cargo.toml --locked -p euphoria-switch --bin euphoria-switch
   --release $BUILD_STD` (with `YU_AOT_RS` set when AOT ran, unset afterwards) →
   `target/aarch64-nintendo-switch-newlib/release/euphoria-switch.elf`.
4. **Package** (inside container):
   - Compute NPDM `Version` bitfield `(major << 26) | (minor << 20) | (patch << 16)` from `APP_VERSION` into
     staged `target/nsp/application.json` (repository `switch/application.json` is untouched).
   - `nacptool` writes `dist/switch/euphoria-switch.nacp` (title `Euphoria HD`, author `CLOCKUP`, version
     `APP_VERSION`, title ID `05E0F0A100000000`); `elf2nso` and `npdmtool` populate `exefs/`;
     `localization/icon.jpg` becomes the control icon.
   - RomFS staging: `LICENSE`/`NOTICE`/`licenses/` → `licenses/`; `localization/assets/` → `game/resources/`;
     `localization/subtitles/` → `game/subtitles/` (DKSH modules are embedded in the executable).
     With `EUPHORIA_BUNDLE_GAME=1`, `game/pac/` (excluding `.DS_Store`,
     `*.bak`) and `game/yscfg.dat`/`yssfs.dat` (if present) go to `game/`.
   - `hacbrewpack` builds under `target/nsp/out/`; moved to `dist/switch/Euphoria.HD-<version>[-headless]-Switch.nsp`.

`tools/build/Dockerfile` extends `devkitpro/devkita64:20260219`, installs host `libfreetype-dev`/`pkg-config`
(needed by host helpers like `yu-yusub` linking `freetype-sys`), builds `hacBrewPack` at `HACBREWPACK_COMMIT`,
and installs the pinned nightly with `rust-src`. `build-switch.sh` mounts the repo at `/work` and keeps the
cargo registry cache in `target/cargo-home`.

## GPU rendering and presentation

Switch always uses `WgpuRenderer` with the deko3d HAL (`switch/src/deko3d.rs`); there are no Cargo features or
renderer variants on the Switch package. Desktop (macOS Metal / Windows DX12) and Switch share the scene
planner, exact compute kernels, snapshots and `WindowPresenter`, and `yu_host::create_engine_configured` gives the
Switch the same `RenderTuning` as the desktop hosts (every fast-path switch off). The switches below stay
available as opt-in `RenderTuning` fields: `raster_simple_layers` draws Normal-blend layers without
a mask transition through hardware blending (the fast path covers every such layer, including those with pixel
alpha: without pixel alpha the constant-colour blend reproduces the CPU alpha formula; with pixel alpha the
hardware blend rounds differently, and the `raster_simple` tests measure at most 2 RGB steps over four stacked
layers and 1 alpha step on pixels an alpha-aware layer leaves uncovered),
`exact_carry_relaxed` runs the per-pixel exact kernel instead of
the carry scan for unmasked draws, `screen_prefix_reuse` keeps the persistent screen target and, when the frame's
draw list starts with the whole previous draw list, redraws only the appended layers (`Load` instead of `Clear`;
any other change redraws the whole screen). Text always renders through the GPU
glyph atlas (`text_gpu.rs`: glyphs are drawn as hardware-blended quads into a per-layer target; empty glyphs and
glyphs crossing the layer edge are skipped like the CPU painter, and glyphs over translucent destination pixels
differ from the CPU `over` by a few RGB steps); only screen snapshot content still composes text on the CPU.
A glyph whose style is a plain tint
(equal `COLOR`/`COLOR2`, no outline, shadow or rotation — what `FontRenderer::render_glyph_mask` reports) is
uploaded once as 8-bit coverage to an `R8Unorm` atlas page and tinted in `glyph_mask.wgsl` through a per-colour
uniform bind group, so the black-shadow/white-fill pairs of a message page share one atlas entry and every entry
is a quarter of the former `Rgba8Unorm` size; gradient, outlined, shadowed or rotated glyphs keep the composed
RGBA path. Atlas pages are budgeted by bytes (`ATLAS_BUDGET_BYTES`), evicting the least recently used page first.
`glyph_prefetch_workers` (0 by default, idle once a glyph sheet is attached) moves that first rasterization off
the main thread: `yu_font::GlyphPrefetch` workers own their own FreeType faces and publish into a shared
`yu_font::GlyphStore`; the engine submits the whole pending page (`prefetch_text_page`) as soon as a text page starts
and every constant `_`/`WORD` string in the VM prefetch window (`Vm::prefetch_scan`, including translated `WORD`
text) when the window refreshes, so typewriter reveals find their glyphs ready and a skip-mode page is rasterized by
the workers while the main thread claims the remainder and waits. Rasterized coverage is cached per glyph shape
(face, char, size, bold, italic, antialias), so colour and gradient variants never rerun FreeType. The cursor is
composited with premultiplied alpha directly from the GPU screen target (normal frames do no CPU readback).
`switch/build.rs` embeds the `shader-pack dksh` pack from `YU_DKSH_DIR`; `build-switch.sh` generates it with devkitPro
`uam` into `target/switch-gpu-shaders` before the Horizon build.

### Pre-rendered glyph sheet

`yu-font` serves glyphs from a build-time rasterized **glyph sheet** (`GlyphSheet`, blob magic `YUGS`) before
touching FreeType. `cargo run -p yu-translate --bin yu-glyph-sheet -- <GAME_ROOT> <OUT.yugs> [TRANSLATE_DIR]
--font PATH... [--styles LIST] [--styles-file LOG] [--subtitles DIR] [--watch PATH]...
[--subset-source FONT --subset-font OUT.ttf]` rasterizes every character of the game corpus (script window
payloads, variable string defaults, translation table entries, `.ass` subtitles and the ASCII/Latin-1/Japanese
punctuation/fullwidth/symbol set `BASE_CHARSET`) for every `(font, sx, sy, bold)` style. The blob holds each
family's `units_per_em`/`ascender`, a block table, one 24-byte entry per glyph (`ch`, box, bearings, advance,
`block`/`offset`) and the coverage split into ≈64 KiB blocks that are zlib-compressed independently (256-glyph
blocks compress within 2% of the whole-blob ratio, so random access costs nothing). `GlyphSheet::parse` indexes
the entries without copying; a block is inflated on first touch into an LRU block cache (`set_block_budget`,
6 MiB by default, one block over budget at most) and presence checks (`contains`) never decompress. A lookup costs
≈0.08 µs on a desktop core versus ≈25 µs for FreeType at `26×27` bold, and a 3600-tick message-window run touches
38 blocks (2.5 MiB) of a 3.7 MiB blob.

The sheet is the only carrier of `OPPO Sans 4.0` and `OPPO Serif SC`: every binary embeds exactly one TTF,
`MiSans.ttf`, and `yu_host::create_engine_configured` / `EmbeddedEngineSpec` hand the sheet to `EngineOptions`
so engine init registers the sheet families as catalog faces before `FONTINFO` is populated. Those proxy faces
resolve by family name (`FONT NAME`/`NO`, the in-game font selector lists all three families, the default stays
`DEFAULT_HOST_FONT_FAMILY` = `OPPO Sans 4.0`), keep their own ascent, and read glyph data through the MiSans face.
`FontRenderer::rasterize_base` checks the sheet first: a hit never calls FreeType; a miss (synthetic italic, a style
or character that was not baked, a kana in `OPPO Sans 4.0` text) rasterizes through the proxy, i.e. with the MiSans
TTF, exactly like the sheet's own cross-family borrow (`lookup_any_family`) does for baked kana. With a sheet
attached the renderer drops the redundancy that exists to hide FreeType latency: no per-shape coverage cache, no
`GlyphStore`, no prefetch workers, and `RenderTuning::glyph_cache_mp` (8 M pixels, the default on every host) caps
the composed-image cache because recomposing from the sheet is cheap. System fonts are never loaded: `FontSource`
only knows the embedded TTF plus sheet families.

- `build-switch.sh` writes `target/switch-translate/glyph-sheet.yugs` and `misans-subset.ttf` from the three
  repository TTFs, copies the sheet to `<romfs>/fonts/glyph-sheet.yugs` and points `YU_FONT_FILE` at the subset;
  `switch/src/lib.rs` reads `romfs:/fonts/glyph-sheet.yugs` at engine start, so neither the compressed blocks nor
  the sheet index live in the NSO and the resident cost is the 3.7 MiB file plus the decompressed working set.
  `EUPHORIA_GLYPH_SHEET=0` skips generation and `EUPHORIA_GLYPH_SHEET_STYLES="26x27b,24"` overrides the styles.
- `macos/`, `linux/` and `windows/` `build.rs` run the same tool into `target/<platform>-build/glyph-sheet.yugs`
  and `misans-subset.ttf` whenever `game/pac/bn.ypf` exists; the sheet is embedded byte-for-byte (its blocks are
  already compressed) next to the subset TTF. `EUPHORIA_{MACOS,LINUX,WINDOWS}_GLYPH_SHEET=0` disables generation
  and `..._GLYPH_SHEET_STYLES` overrides the styles. The tool skips regeneration when the output is newer than every
  `--watch` input (game data, translations, subtitles, fonts, a styles log) and bakes exactly the requested styles,
  so a smaller style list also triggers a rebuild; delete the files after changing the generator itself.
- `--subset-source`/`--subset-font` run `pyftsubset` (fonttools) on the fallback TTF, keeping the whole CP932
  repertoire plus the corpus and dropping the variation tables (`fvar`/`gvar`/`HVAR`/`MVAR`/`STAT`/`avar`/`cvar`):
  MiSans shrinks from 20.1 MB to 2.3 MB while rasterizing every covered glyph bit-identically to the full font.
  Without `pyftsubset` on `PATH` the tool copies the full font, so builds without fonttools still succeed.
- Runtime overrides for testing: `YU_GLYPH_SHEET=<path>` replaces the embedded sheet (the renderer logs
  `[glyph-sheet] attached: families [...], N groups, N glyphs, N bytes, styles [...]` once it is parsed), and
  `YU_GLYPH_STYLES_LOG=<file>` appends one line per `family  sx  sy  bold  char  U+XXXX` the sheet could not
  serve. Feed that file back through `--styles-file` (styles are `SIZE`, `SIZExSIZE`, with a trailing `b` for
  bold) to bake what the game really asks for.

Defaults and cost: `DEFAULT_STYLES` is `26x27b` (the message-window style the game requests at runtime; its
script sizes come from variables, so the static `FONT` scan finds nothing) across the three sheet families:
3 groups, 12.8k glyphs, 3.7 MB (0.3 MB index + 128 compressed blocks), roughly ten seconds to generate on an
Apple-silicon host. Each extra style costs ≈1.1 MB per family compressed. Synthetic italic, outlines and shadows
(composed from the base coverage) and glyphs outside the CP932 repertoire still rasterize on demand through the
subset MiSans.

```bash
EUPHORIA_BUNDLE_GAME=0 bash tools/build/build-switch.sh
```

Manual Horizon cross-builds run `shader-pack dksh` with `uam` (or `build-switch.sh --in-container`) and export
`YU_DKSH_DIR` pointing at that output directory. `libdeko3d.a` is linked statically with `libnx`
dynamically (`static=deko3d`, `dylib=nx`).
The GPU screen target is presented onto the default `nwindow` swapchain (`Rgba8Unorm`, FIFO, up to 3 backbuffers)
through `WindowPresenter::present_with_overlay`, scaling the game viewport into the letterbox rect.

`gpu-scene.log` starts with `pooled images` in the device line and records renderer memory when the config
screen opens or closes. For `diagAbortWithResult 0x367` (deko3d `DkResult_Fail`), keep the matching release
ELF. Mapping, submission and swapchain failures can all produce this code. To locate the call instruction,
add `error.txt`'s `raise_caller_off` to the ELF address of `_ZN2dk6detail10RaiseErrorE8DkResult`, subtract
4 and wrap to 64 bits. The offset is available when `raise_lr_off` matches the pinned library's call site.

Two optional built-in self-checks run through the HAL on device; each is triggered by an empty file on the SD
card and logs to `sdmc:/switch/euphoria/gpu-scene.log` (collect it with `sdmc:/switch/euphoria/error.txt`),
then remove the file.

- `gpu-check`: `WgpuRenderer` present path. The six reference scenes (`copy`, `lookup`, `mask`, `mask-carry`,
  `alpha-carry`, `screen`) run with the Switch tuning and their screen target readbacks are compared with the
  CPU reference: masked draws and non-Normal blend modes must match byte-for-byte, the other vectors may differ
  by at most two rounding steps per channel (the alpha channel under alpha-aware layers is skipped). Look for
  `PASS wgpu scene vectors` and the per-vector `max channel delta` lines.
- `surface-check`: the command-time surface model through `WgpuSurfaceSink`
  (`switch/src/scene/surface.rs`, the same code runs on desktop through `switch/tests/surface_check.rs`). The
  log carries the route C measurements from [GPU.md](GPU.md#switch-experiments):
  `parity` runs `RECTPAINT3+TRIM`, `MERGE+REVERSE`, `SIZE`, `RESIZE`, a region `COPY2`, `TRANSITION` and
  `COPY2 :/W0/` on a GPU state and a CPU twin and requires `max channel delta 0` for every op plus an equal
  `CGINFO[ONMOUSE]` value through the sink read point; `text parity` paints `CGACT[TEXT]` with the host font
  through one composer shared by the sink and the CPU rasterizer and requires exactly one sink execution plus
  `max channel delta 0`; `save read point WxH` gives the flush + fence +
  `MAP_READ` latency per size (1×1, 64×64, 720p, 1080p); `read points=N` gives tick p50/p95/p99 with 0–8
  read points per tick (the summary splits frame-end flushes from `encoder_submits` and
  `readpoint_submits`; a tick that reads must force at least one read-point submit); the 300-tick
  scene matrix (`dialogue`, `menu`, `transition`, `cg-switch` at 720p and 1080p) reports versions, COW bytes,
  flushes, encoder and read-point submits, sink executions, resident sink bytes, upload bytes, readback
  bytes, retirements, the live GPU total and draw calls per scene; `pool watermark` reports the live GPU
  total (`WgpuRenderer::gpu_memory()`: targets, surfaces, texture cache, sink, readback buffers, text
  atlas/layers, vertex buffers) against the budget sum (`gpu_memory_cap()`) with 24 live 720p versions and
  fails when the total exceeds it or when any bind group still references a retired texture
  (`GpuMemory::unaccounted_groups`, see the resource lifecycle note in
  [GPU.md](GPU.md#resource-lifecycle)), prints the live deko3d MemBlocks by kind
  (`deko3d::memory_stats()`), then reports live target/surface bytes before and after `CGEND`, then
  forces a 4 MiB target budget to prove the sink falls back to the CPU kernel with
  intact pixels. Put a byte count in `sdmc:/switch/euphoria/gpu-budget` to pin the total target budget for the
  watermark step (the report's 32/64/128 MiB pool experiments). `memblock probe` then creates 456×256
  textures (a dialogue text layer, one dedicated block each) in batches of 32 up to 256 and prints the image
  block and byte count after every batch, which is the on-device curve the Horizon budget table below needs;
  put a count in `sdmc:/switch/euphoria/gpu-probe` to probe further, and keep it below the block count the
  console has already survived because deko3d aborts on a failed `dkMemBlockCreate`. `PASS surface model`
  ends a clean run; `FAIL` names the failing step.

The budget sum on Horizon (the caps `gpu_memory_cap()` adds up) is the `GpuBudgets::HORIZON` table: targets
64 MiB, renderer surfaces 64 MiB, sink surfaces 96 MiB, asset textures up to the texture store budget (64 MiB
on Switch), sink input uploads 32 MiB, text layers 32 MiB, glyph atlas 32 MiB, idle texture pools 8 MiB each
(renderer and sink), plus four `MAX_SURFACE_BYTES` allowances (32 MiB each) and two 16 MiB vertex buffers. To
reduce nvmap handle and GPU mapping counts, the HAL packs images up to 128 KiB with at most 4 KiB alignment
into 256 KiB blocks and images up to 1 MiB (the dialogue text layers) into 2 MiB blocks, giving larger images
or coarser alignment a dedicated block; `memblock probe` prints the sharing ratio each batch
achieves on the console. The last retired image frees its block. `gpu_total` counts renderer resources,
excluding HAL padding and driver allocations. On the Metal
reference 24 live 720p versions hold about 176 MiB (one 3.5 MiB present target and one 3.5 MiB sink texture
per version); the Horizon numbers come from the on-device `gpu-scene.log`. `WgpuRenderer::gpu_budgets()`
returns these caps as a table and `set_gpu_budgets` pins all of them at once (the probe curve above is what a
lower Horizon table has to be derived from); `gpu_memory_cap()` follows the applied values.

The deko3d HAL orders compute with `DkBarrier_Primitives` after every dispatch and at compute pass boundaries
(`DkBarrier_Full` stays at compute pass entry and before CPU-visible copies), recycles retired command buffers with
their attached 256 KiB blocks after their fence completes, and maps CPU-written buffers from `CpuCached` memory
that is flushed through `dkMemBlockFlushCpuCache`; buffers the CPU reads stay `CpuUncached` because deko3d exposes
no CPU cache invalidate.

To audit shaders separately on a machine with `uam` available:

```bash
UAM=/opt/devkitpro/tools/bin/uam cargo run --locked -p yu-shader --features codegen --bin shader-pack -- dksh target/switch-gpu-shaders
cargo run --locked -p yu-shader --features codegen --bin shader-plan -- --verify target/switch-gpu-shaders --target dksh
```

Every packaging script finishes its shader step with `shader-plan --verify`, which checks the generated pack against
the pipeline plan ([GPU.md](GPU.md#shader-pipeline-plan)): `--target dksh|metallib|dxil|spv` (or `all`) selects the
pack format and `--expect-binaries` also requires every compiled module, not only its `.entries` row. `--print` lists
every planned stage with its deko3d key and desktop stem, and `--check` validates every stage on SPIR-V, MSL, HLSL and
GLSL without a GPU (the same checks as `cargo test -p yu-render --test pipeline_plan`). A stage that the runtime can
request but the pack does not contain fails the build instead of falling back to runtime compilation on desktops or
failing on Switch with `precompiled DKSH missing`.

### Real-game smoke

`cargo run -p yu-devtools --bin euphoria-smoke -- <game-root> <frames> <png> [click-interval] [clicks]` boots the
real game headlessly on the host GPU, ticks it for `<frames>`, writes a synchronous read of the screen texture
to `<png>` and prints the surface probes (`surface_kinds=...`, `surface_ops=...`, `copy_sources=...`).
`click-interval` clicks the centre every N frames; `clicks` is a scripted list `frame:x:y;frame:x:y` that presses
at those viewport coordinates. A run that reaches the scenario and the in-game menu, where the save thumbnail
capture (`ES.SCENARIO.SS`, `COPY2 :/W0/` into `SLTEMP_`) fires:

```bash
cargo run -p yu-devtools --bin euphoria-smoke -- game 3400 target/smoke.png 0 \
  "1200:820:408;1700:512:384;2100:512:384;2500:480:750"
```

`1200:820:408` is the title's "start from beginning" after the disclaimer, the centre clicks advance the
prologue dialogue, and `2500:480:750` is the dialogue toolbar's gear (SystemMenu). The probe line then reads
`copy_sources=root=11 ... snapshot=2 ... freeze_refusals=none`: eight root copies from the title flow, three
from the menu's thumbnail capture and its `SLTEMP_ → SLTEMP` crop.

## Switch host/libnx integration

- `switch/src/horizon.rs` (`switch/src/horizon/`) holds libnx OS bindings (`RomFs` in `romfs.rs`,
  `SystemSave`/`commit_save_device` over the bindgen-generated `yu-nx` libnx bindings, which also link `libnx` on
  Horizon — plus
  `install_exception_handler` and `InputDevices`). Horizon save commits call `fsdevCommitDevice("save")`
  directly via FFI in `crates/yu-save/src/horizon.rs` (safe wrapper `commit_save_device` used by
  `yu-save/src/fs.rs`); `yu-save` itself does not depend on `euphoria-switch`.
  `horizon::random` and `horizon::sysconf` provide `getrandom` 0.2/0.3 custom backends and `sysconf`.
  Pad/touch hardware polling is in `switch/src/horizon/pad.rs` (`pad/platform.rs` libnx init) and `touch.rs`,
  decoded in `switch/src/gamepad.rs`, polled via `InputDevices::poll()` in `switch/src/display.rs`. Audio
  (`switch/src/audio/output.rs`, `audio/queue.rs`) uses libnx `audout` FFI (`AudioOut` PCM16, 48 kHz, 2 channels);
  no SDL2 or C sources are built.
- `switch/build.rs` compresses `YU_FONT_FILE` (the `pyftsubset` MiSans subset from `build-switch.sh`, else
  `MiSans.ttf`) with zlib into `OUT_DIR`; `host_fonts` in `switch/src/lib.rs` decompresses it once into a cached
  `OnceLock` and passes it into `yu_host::create_engine_configured` next to the glyph sheet read from
  `romfs:/fonts/glyph-sheet.yugs`. `OPPO Sans`/`OPPO Serif` ship only as sheet families.
- `switch/src/app.rs` presents the embedded `localization/assets/cgsys/splash.png` before mounting saves/RomFS.
  `SplashGate` holds it while game frames are black. Startup checks rendered GPU screen textures for visible
  content, then presents the live GPU target through `ScenePresenter`.
- Horizon-only modules in `switch` (`app`, `display`, `dk_present::window`, libnx FFI in `horizon/`) are
  gated on `target_os = "horizon"`. Pure logic (`horizon::{focus,pad,touch,swkbd,swkbd_abi}` types,
  `display_flow`, `app_flow`, `dialogs`, `dk_present::{dksh,geometry}`) runs on host targets:
  `cargo test --manifest-path switch/Cargo.toml --tests --locked --no-fail-fast` (Linux needs
  `libfreetype-dev pkg-config`). `switch/tests/switch_real_game_input.rs` is `#[ignore]`d and needs
  `game/pac/bn.ypf`: run it with `-- --ignored --test-threads=1` to drive Plus/B/X and touch-click START into
  gameplay and System Menu.

## Crash and debug logs

Rust panics and fatal CPU exceptions (`switch/src/horizon/exception.rs`) write `sdmc:/switch/euphoria/error.txt`
in both profiles. Runtime `FileLogger` (`switch/src/logger.rs`) is debug-only: release builds never create or
append `switch.log` (`debug_logging_enabled()` is `false`, `log` built with `release_max_level_off`); debug
builds append to `sdmc:/switch/euphoria/switch.log` (override `EUPHORIA_SWITCH_LOG`). See
[CONFIGURATION.md](CONFIGURATION.md) for details.

## Packaging-time shader builds

Shader binaries are never committed to source. Each packaging script compiles its own platform shaders
into build outputs during packaging, enumerating the stages from the pipeline plan in `yu-shader` and verifying the
result with `shader-plan --verify`:

| Platform | Packaging step | Output used |
| --- | --- | --- |
| macOS | `build-macos.sh` (`EUPHORIA_MACOS_PRECOMPILE_SHADERS=1` default) runs `shader-pack msl` (`yu-shader`, feature `codegen`) via `xcrun metal`/`metallib` | `.metallib` + `.entries` copied to `Contents/Resources/metallib`, loaded via Metal `create_shader_module_passthrough`. Set `EUPHORIA_MACOS_PRECOMPILE_SHADERS=0` to skip precompiled shaders (WGSL runtime compilation). |
| Windows | `build-windows.sh` (`EUPHORIA_WINDOWS_DXIL` default `auto`) runs `shader-pack hlsl` then official `dxc` 1.8.2502 in Docker and verifies manifest coverage | `.dxil` + `.entries` in `target/windows-build/dxil`, embedded by `windows/build.rs` and loaded via DX12 passthrough. `EUPHORIA_WINDOWS_DXIL=0` falls back to runtime WGSL. |
| Switch | `build-switch.sh` runs `shader-pack dksh` with devkitPro `uam` into `target/switch-gpu-shaders` | `manifest.tsv` + `.dksh` modules embedded by `switch/build.rs` from `YU_DKSH_DIR`. |
| Linux | `build-linux.sh` runs `shader-pack spv` (naga `wgsl-in` + `spv-out` with wgpu Vulkan `binding_map` remapping, `lang_version (1,3)`, flags `LABEL_VARYINGS \| FORCE_POINT_SIZE`) | `target/linux-build/spv/*.spv` + `.entries`, embedded by `linux/build.rs` into `Euphoria_HD` and loaded via Vulkan passthrough with WGSL fallback. `GpuContext` also honors `YU_SPV_DIR` for tests. |

Every pack comes from one bin of `yu-shader`:
`cargo run -p yu-shader --features codegen --bin shader-pack -- <dksh|msl|hlsl|spv> <out-dir>`. The desktop targets
generate their sources through `yu_shader::backend` (the same writers `shader-plan --check` validates with):
`msl` runs `xcrun metal`/`metallib`, `hlsl` writes `build-list.txt` for the Docker `dxc` step, `spv` writes the
SPIR-V modules, and `dksh` runs devkitPro `uam` over `plan::deko3d_pack()` with the DKSH budget checks. No shader
outputs are committed; plain `cargo build` without the packaging scripts simply embeds no pack and compiles WGSL
at runtime.
