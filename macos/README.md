# euphoria-macos

Native macOS host for euphoria (AppKit + Metal + CoreAudio), structured as a standalone Cargo workspace with its own
`Cargo.lock`. It reuses the shared crates (`yu-engine`, `yu-render`, `yu-sound`, `yu-font`, `yu-gfx`, `yu-vm`, `yu-format`,
`yu-vfs`, `yu-host`) and implements the platform layer natively with AppKit and Metal.

## Building

Run from the repository root on macOS:

```sh
./tools/build/build-macos.sh

# Smaller bundle without embedded pac/ data (requires external game data)
EUPHORIA_MACOS_BUNDLE_GAME=0 ./tools/build/build-macos.sh
```

Prerequisites: Xcode or Command Line Tools (Metal toolchain and C compiler), `cmake`, `python3`, and `rustup` (installs
`nightly-2026-11-25` and the `x86_64-apple-darwin` / `aarch64-apple-darwin` targets automatically). FreeType is built
statically per architecture so the universal binary links only Apple system libraries.

Outputs under `dist/macos/`:

- `Euphoria HD.app` — Universal (`x86_64` + `arm64`) application bundle with ad-hoc codesign
- `Euphoria HD-<version>-macOS-universal.dmg` — distributable disk image (disable with `EUPHORIA_MACOS_DMG=0`)

Optional environment variables:

- `EUPHORIA_MACOS_BUNDLE_GAME=0|1` — embed `game/pac` into the bundle (default `1`)
- `EUPHORIA_MACOS_AOT=0|1|auto` — script AOT compilation (default `auto`, enabled when `game/pac/bn.ypf` exists)
- `EUPHORIA_MACOS_PRECOMPILE_SHADERS=0|1` — precompile Metal `.metallib` libraries via `metallib-pack` (default `1`;
  missing shader entries fall back to runtime WGSL)
- `EUPHORIA_MACOS_DIST=<dir>` — output directory (default `dist/macos`)

Window presentation uses Metal via shared `WindowPresenter` with aspect-ratio-preserving letterboxing.

## Bundled Resources

Fonts, Chinese UI image overrides, movie subtitles, packed translations, and `sjis_ext.bin` are zlib-compressed and
embedded into the executable by `macos/build.rs`. Only the three bundled Chinese fonts are loaded (`host_fonts_only`);
system fonts are never enumerated. Precompiled `.metallib` libraries are placed in `Contents/Resources/metallib/`, and
licenses are placed in `Contents/Resources/licenses/`.

## Running

Place `Euphoria HD.app` in a directory or run it directly; by default `game/pac` is bundled so double-clicking works.
Game data lookup order:

1. `--data <dir>` or `EUPHORIA_DATA_DIR`
2. `Contents/Resources/game` inside the `.app` bundle
3. `~/Library/Application Support/Euphoria HD/game` (then `~/Library/Application Support/Euphoria/game`)
4. `game/` under the current working directory

If no game data is found, the app shows an `NSAlert` and opens a folder picker (`NSOpenPanel`). Saves are written to
`~/Library/Application Support/Euphoria HD/save`; diagnostics (`boot.txt`, `error.txt`) are written to
`~/Library/Application Support/Euphoria HD/`.

### CLI Options

```text
--data <dir>          Game data directory (containing pac/*.ypf)
--save <dir>          Save directory (default: ~/Library/Application Support/Euphoria HD/save)
--true-names          Show true character names
--self-test <n>       Run n deterministic frames on Metal and exit
--screenshot <p>      Save a PNG screenshot of the GPU screen target
--visual-audit <dir>  Run automated page visual audit and write screenshots/report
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
cargo test --manifest-path macos/Cargo.toml --lib

# Static checks (clippy with root lint policy)
bash tools/rust-lints.sh clippy-macos
```
