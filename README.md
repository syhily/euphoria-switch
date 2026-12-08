# euphoria-switch

A native Nintendo Switch port of Euphoria HD, based on a source snapshot of `NotFaceGUI/yuris-kernel`. The upstream baseline is commit `8b48cf1144b8d53d337f6a33f6401619007c1a8e`. This repository does not retain the original project's Git history and uses `main` as its default branch.

## Current status

The first end-to-end porting milestone is working:

- Rust/newlib + devkitA64 cross-compilation produces an installable Application at `dist/euphoria-switch.nsp`, with `dist/euphoria-switch.nro` retained as an auxiliary artifact.
- The NSP launches directly from the Switch HOME Menu. Game data can be bundled into RomFS or read from the SD card.
- The soft backend runs the original YU-RIS 0.474 scripts, with integer optimizations for direct Normal blending.
- SDL2 prefers an accelerated renderer and falls back to software rendering, presenting the 1024×768 game image as 1280×720 widescreen.
- Joy-Con, keyboard, and touch input are supported, while pointer coordinates remain in the game's original logical resolution.
- Game data is read from `sdmc:/switch/euphoria/game`, and save data is written to `sdmc:/switch/euphoria/save`.
- An OFL-licensed Noto CJK font is bundled.
- An animated loading screen shows a transparent keyhole icon, a breathing effect, and the Chinese text “游戏加载中” at the lower-right corner during engine initialization.
- The desktop smoke test has executed 900 frames using real HD data and produced the expected screenshot.

**Booting on Switch hardware has been confirmed.** Audio is still unavailable, performance work is ongoing, and extraction of the localization data embedded in the launcher is incomplete; the port is not yet fully playable. Every 300 frames, `sdmc:/switch/euphoria/runtime.txt` is updated with the active SDL renderer and average tick/render timings for hardware performance testing.

## Preparing game data

The repository does not include the game. You must provide a legally obtained Japanese copy of Euphoria HD. Place its `pac/`, `yscfg.dat`, and `yssfs.dat` files in the local `game/` directory:

```text
game/
├── pac/
│   ├── bn.ypf
│   ├── cg.ypf
│   └── ...
├── yscfg.dat
└── yssfs.dat
```

Both `game/` and `patch-source/` are ignored by Git. The build scripts copy only runtime data; Windows EXE/DLL files, old saves, `.bak` files, and `.DS_Store` files are not included in the NSP. If present, `patch/ysbin/` and `patch/translate.json` are overlaid onto the game data in RomFS.

## Building the NSP

Building an NSP requires `prod.keys` dumped from **your own Switch**. The key file is mounted read-only into the local build container and is never included in the image, Git, or the remote repository. By default, the build reads `~/.switch/prod.keys`; you can also specify it explicitly:

```bash
export SWITCH_KEYSET=/path/to/prod.keys
./switch/docker-build.sh
```

Outputs:

```text
dist/euphoria-switch.nsp
dist/euphoria-switch.nro
```

When `game/pac/` exists, the default build produces a single-file NSP containing the game data. Without game data, it produces a program-only NSP, and the runtime data must be copied to the SD card as described below. The following environment variables adjust this behavior:

```bash
# Require bundled game data; fail if game/pac is missing
EUPHORIA_BUNDLE_GAME=1 ./switch/docker-build.sh

# Do not bundle game data; read it from the SD card
EUPHORIA_BUNDLE_GAME=0 ./switch/docker-build.sh

# Build only the NRO; prod.keys is not required
EUPHORIA_NSP=0 ./switch/docker-build.sh
```

You can also run the build directly in an `/opt/devkitpro` environment with devkitA64, libnx, switch-tools, switch-sdl2, switch-freetype, hacBrewPack, rsync, and Rust nightly-2026-11-25 installed:

```bash
./switch/build.sh
```

Before the first build, or after cleaning the dependency directories, fetch the third-party sources. The Switch build script performs this step automatically:

```bash
./switch/prepare-third-party.sh
```

Desktop builds require FreeType development files discoverable through `pkg-config`.

Run the standard Rust workspace checks with:

```bash
cargo check --workspace --all-targets --locked
```

Run the desktop smoke test with real game data:

```bash
cargo run --profile fast -p yu-host-switch --bin euphoria-smoke -- \
  game 900 target/euphoria-smoke.png
```

## Installation and data paths

In a Switch environment that supports homebrew NSP packages, install `euphoria-switch.nsp` with an installer such as DBI, then launch it from the HOME Menu. Save data is always written to `sdmc:/switch/euphoria/save/`; RomFS is read-only.

If the game was not bundled at build time, copy the **runtime contents** of your local `game/` directory to:

```text
sdmc:/switch/euphoria/game/
```

The NRO is an auxiliary debugging artifact. It can be placed in `sdmc:/switch/euphoria/` and launched from the Homebrew Menu; it reads game data from the SD card. `patch-source/` is used only for offline localization analysis and is not a runtime dependency.

Basic controls: right stick = move the visible pointer with variable speed, A/touch = left-click at the pointer position, B = right-click, Start/Back = Esc, D-pad = directional input, shoulder buttons = scroll.

## Source layout

```text
crates/yu-engine/              Shared engine assembly
crates/yu-platform/host-switch SDL2 host, display, input, and C shim
crates/yu-platform/horizon    Horizon getrandom backend
switch/                       newlib target, dependency setup, and NRO/NSP build scripts
third_party/libc/             Maintained Rust libc crate with Switch Horizon fixes
third_party/                  Other build-time source downloads and required licenses
patch/                        Localized content and fonts that may be committed
game/                         User-supplied game (local, Git-ignored)
patch-source/                 Localization source programs (local, Git-ignored)
```

Only localization content under `patch/` may be committed: GBK `ysbin/` scripts, `translate.json`, and Chinese patch fonts whose licenses explicitly permit redistribution. Do not commit EXE/DLL files, Japanese scripts, original or replacement CGs, voices, music, videos, saves, PSB/MDF files, NSPs, or console keys. See [`patch/README.md`](patch/README.md) for the complete rules.

## License

The main project remains under **GPL-3.0-or-later**, matching `yuris-kernel`; see [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE). Third-party components retain their respective licenses, and vendored or downloaded third-party sources retain their original license texts. The game and localization assets remain the property of their respective rights holders and are not relicensed by this project's open-source license.
