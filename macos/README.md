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
