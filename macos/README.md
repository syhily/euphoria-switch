# euphoria-macos — Standalone macOS Module (AppKit + Metal + CoreAudio)

This directory is a **standalone Cargo workspace** for the macOS host of euphoria:

- It is a separate Cargo workspace with its own `Cargo.lock` and does not touch `yu-horizon`, SDL2, Switch `nwindow`, or
  touch-screen abstractions. `yu-host` is used only for shared platform-neutral cursor visibility rules.
- It reuses the platform-neutral core crates via `path` dependencies: `yu-engine` (engine boot, scheduler, preloads,
  lifecycle), `yu-render` (the wgpu renderer running on Apple Metal), `yu-sound` (sound state machine and mixer), and
  `yu-model` / `yu-format` / `yu-vm` / `yu-vfs` (codecs, input ABI, and data sources).
- The platform layer is modeled on native macOS concepts. Only desktop features are implemented; there is no
  touch-screen, Joy-Con mapping, or `nwindow` abstraction.

## Module Layout

| File | Responsibility |
| --- | --- |
| `src/main.rs` | Process entry point, CLI parsing, logging, and error file reporting |
| `src/window.rs` | AppKit `NSWindow`, main menu, yellow-button routing to script `_WINDOW_EXEC_MIN`, `NSWindowDelegate` callbacks, event pump, `NSStatusItem` menu-bar tray (with localized menus and submenus), Dock reopen handling, native `NSCursor`, and native `NSAlert` dialogs decoded with the game tunnel table |
| `src/present.rs` | Metal presenter: creates a wgpu surface on the window's native `CAMetalLayer` via wgpu's Metal backend and renders the engine GPU `screen_target` stretched to the window's drawable size, with Retina backing-size handling and occlusion handling |
| `src/input.rs` | Mapping from macOS hardware virtual keycodes to YU-RIS Win32 VK key names (`ENTER`, `ESC`, `UP`, etc.) and conversion of window points into stretched game coordinates |
| `src/audio.rs` | CoreAudio AudioUnit (`DefaultOutput`) explicitly configured for 48 kHz stereo interleaved float32 (`0x9`) matching the hardware default rate, with a lock-protected ring buffer, preroll priming (`120 ms` target, `150 ms` refill), and an external-clock asynchronous mixing thread driving `SoundState::render_and_advance` |
| `src/paths.rs` | Resolution of `.app` bundle `Resources`, `~/Library/Application Support/Euphoria HD` (saves and logs), and external `--data` game data directories |
| `src/app.rs` | Engine assembly (Metal `GpuContext`, fonts, translation/tunnel selection, host path overrides), 60 Hz main loop, input/cursor synchronization, restart lifecycle, and `--self-test` smoke verification |
| `tools/build/build-macos.sh` | Universal binary and `.app` packaging script (`lipo` + `codesign` + `iconutil`) |

## Building the Universal `.app`

Prerequisites: macOS, Xcode or Command Line Tools (Metal toolchain and C compiler), `cmake`, and `rustup`. The script
automatically installs the `x86_64-apple-darwin` and `aarch64-apple-darwin` Rust targets for `nightly-2026-11-25` if
missing.

```sh
# Build a Universal binary and package "Euphoria HD.app" with local game/pac embedded (default: ready to double-click)
./tools/build/build-macos.sh

# Build a smaller app bundle without embedded pac/ data (game data must then be supplied externally)
EUPHORIA_MACOS_BUNDLE_GAME=0 ./tools/build/build-macos.sh
```

Outputs:

- `dist/macos/Euphoria HD.app/Contents/MacOS/Euphoria HD` — Universal Mach-O containing both `x86_64` and `arm64` slices
- `dist/macos/Euphoria HD-<version>-macOS-universal.dmg` — distributable compressed disk image (drag `Euphoria HD.app`
  into `Applications` to install)

### How Universal Packaging Works

1. **Precompiled Metal shader libraries.** Unless `EUPHORIA_MACOS_PRECOMPILE_SHADERS=0` is set, the build runs
   `macos/tools/metallib-pack` to translate all WGSL renderer shaders into MSL, compile them offline into `.metallib`
   files with Apple's `metal`/`metallib` toolchain (including all `SRC_MODE`/`OPAQUE_TEX` override variants), and stage
   them under `Contents/Resources/metallib/`. At runtime `GpuContext.metallib_dir` loads these precompiled libraries
   through wgpu's `PASSTHROUGH_SHADERS` path, avoiding runtime WGSL/MSL compilation and pipeline warm-up stalls
   (individual missing entries fall back to WGSL automatically). `.metallib` files contain Metal IR and work identically
   on both `x86_64` and `arm64` Macs.
2. **Embedded localization and licenses.** Localization resources from the root `localization/` directory (fonts, packed
   translations, UI overlays, ASS subtitles, `sjis_ext.bin`) are zlib-compressed and embedded into the executable at
   build time by `macos/build.rs`; they are decompressed in memory and supplied to the engine via `overlay()`,
   `font_bytes`, `translate_bytes`, and `subtitle_store` without writing any files to disk or placing loose files in the
   bundle. Only the three bundled fonts are used (`host_fonts_only = true`); macOS system fonts are never enumerated.
   `Contents/Resources/licenses/` mirrors Switch's `romfs:/licenses/` contents (`LICENSE`, `NOTICE`, and all files from
   `licenses/`).
3. **Static FreeType per architecture.** `yu-font` locates FreeType via `freetype-sys` and `pkg-config`. On many macOS
   machines Homebrew's `/usr/local/lib/libfreetype.dylib` only ships an `x86_64` slice, so cross-linking `arm64` against
   it fails. `build-macos.sh` compiles the FreeType C sources shipped inside the cached `freetype-sys` crate with CMake
   for `arm64` and `x86_64` into standalone static `libfreetype.a` archives (with zlib, libpng, bzip2, harfbuzz, and
   brotli disabled), and passes each one to Cargo through target-specific `PKG_CONFIG_PATH_<target>` variables. As a
   result, both slices link only Apple system frameworks and system libraries, verified with `otool -L`.
4. **Optional script AOT.** When `EUPHORIA_MACOS_AOT=1` (`auto` by default: enabled when `game/pac/bn.ypf` exists),
   `build-macos.sh` runs `yu-aot` to generate Rust source (`yu-native.rs`) and compiles it into both architecture slices
   through `YU_AOT_RS`. Because AOT output is Rust source rather than precompiled machine code, one file serves both
   slices.
5. **Fat binary and bundle assembly.** `lipo -create` combines the two release binaries into
   `Contents/MacOS/Euphoria HD`. `Contents/Resources/` contains only `licenses/`, `metallib/`, `icon.icns`, and `game/`
   (the game data itself: `pac/*.ypf` when bundled plus `yscfg.dat`/`yssfs.dat`); no loose localization files are placed
   in the bundle. An `Info.plist` with `NSHighResolutionCapable` and `LSMinimumSystemVersion` is written, ad-hoc
   `codesign` is applied, and `hdiutil` packs the app bundle (plus an `/Applications` alias) into a compressed `.dmg`
   disk image (verified with `hdiutil verify`).

## Running and Game Data Discovery

The host searches for a game data directory (containing `pac/*.ypf` or unpacked directories such as `ysbin`/`cg`) in
this order:

1. `--data <dir>` on the command line or the `EUPHORIA_DATA_DIR` environment variable
2. `Contents/Resources/game` inside the app bundle (bundled by default; contains `pac/*.ypf` when `game/pac` was present
   at build time)
3. `~/Library/Application Support/Euphoria HD/game`
4. `~/Library/Application Support/Euphoria/game`
5. `game/` under the current working directory

By default the app bundle embeds the game's `pac/` files, so double-clicking `Euphoria HD.app` in `dist/macos/` launches
directly without extra setup. If game data is missing (for example when `EUPHORIA_MACOS_BUNDLE_GAME=0`), the app shows a
native `NSAlert` message and opens a folder picker (`NSOpenPanel`) where you can point to your local game directory (the
folder containing `pac/`, or `pac/` itself) instead of quitting silently.

Additional CLI options:

```text
--save <dir>       Override the save directory (default: ~/Library/Application Support/Euphoria HD/save)
--resources <dir>  Override bundle resource lookup directory (not needed for embedded localization)
--true-names       Show true character names
--self-test <n>    Run n deterministic frames on Metal, verify the GPU screen target is non-black, and exit
--screenshot <png> Save a readback of the GPU screen target at the end of --self-test
```

Diagnostic files are written under `~/Library/Application Support/Euphoria HD/` (and startup failures before directory
creation also fall back to `~/Library/Application Support/Euphoria HD/error.txt`):

- `boot.txt` — startup milestone marker (`99 clean exit` on clean shutdown)
- `error.txt` — startup/runtime error or Rust panic message (cleared on the next successful startup)

## Window Title

The window title is `Euphoria HD` (matching `CFBundleName` and `CFBundleDisplayName`), without any engine version or
`yuris-kernel` suffix. Only when the game script explicitly activates its Windows-compatible camouflage mode
(`CAMOUFLAGE` layer) does the title follow the script's caption.

## Keyboard and Mouse Controls (Windows Original Mapping)

Bindings are aligned with the original Windows game. The authoritative list is taken from the game's built-in shortcut
help image (`cgsys/shortcut/back.png`, opened in-game with `H` or `F12`) and verified against the game scripts
(`bn.ypf`).

Unlike the Switch port, the macOS host passes physical keys directly to the engine
(`engine.set_input("KEY_...", pressed)`) and lets the original game scripts handle them. There is no Joy-Con mapping, no
touch emulation, and no host-level interception that turns `Esc` into right-click.

### General

| Input | Action (original behavior) |
| --- | --- |
| `Esc` | Emergency exit to Dock (script `es.WindowMinimumTasktray`: mutes master volume, enables background execution, minimizes to the Dock, shows the original menu-bar status icon) |
| `Option + Enter` (or `Ctrl + Enter`) | Forwarded as `KEY_ALT` / `KEY_CTRL` + `KEY_ENTER` to the original scripts, which toggle `WINDOW FULLSCREEN` exactly like Windows |

### Story Screen

| Input | Action |
| --- | --- |
| Left click / `Enter` (or numpad Enter) / `Space` | Advance to the next message |
| Right click / `Delete` (forward-delete key) | Close the message window |
| `Backspace` (the main-keyboard `delete` key on Apple keyboards) | Open the message log (backlog) screen |
| Hold `Ctrl` (left or right) | Skip text while held |
| `2` / `1` (or numpad `9` / `6`) | Raise / lower master BGM & SE volume |
| `4` / `3` (or numpad `8` / `5`) | Raise / lower master voice volume |
| `Q` | Exit scene-viewing mode |
| `W` | Toggle virtual auto mode |
| `E` | Quit the game (via the game's own confirmation dialog) |
| `A` | Start / stop auto-read mode |
| `S` | Quick save |
| `L` | Quick load |
| `Shift + S` | Open the save screen |
| `Shift + L` | Open the load screen |
| `T` | Return to the title screen |
| `C` | Open the config (settings) screen |
| `V` | Repeat voice playback |
| `H` or `F12` | Open the shortcut list help screen |
| `N` | Start / stop skip mode |
| `M` | Toggle BGM mute |
| `P` | Return to the previous choice |
| `Home` | Reset the message window position to default |

### Choice Screen

| Input | Action |
| --- | --- |
| Left click / `Enter` | Confirm the selected choice |
| `Up` / `Down` | Move choice focus |

### Message Log (Backlog) Screen

| Input | Action |
| --- | --- |
| `Up` / `Down` or mouse wheel | Scroll messages |
| Right click / `Space` / `Backspace` | Return to the game screen |

### macOS System Controls

| Input | Action |
| --- | --- |
| `Cmd + Q` or red window close button | Request close via `_WINDOW_EXEC_CLOSE`, showing the game's own exit confirmation dialog |
| Click the Dock icon while minimized in tray mode | Restore the window, unmute master volume, and clear the status-bar icon via `es.WindowMinimumTasktray2` |
| Menu-bar status icon → `恢复初始窗口大小(&R)` (`1001`) | Run the game's original restore confirmation dialog and restore the window |
| Menu-bar status icon → `关闭(&C)` (`1003`) | Run the game's original quit confirmation dialog and exit cleanly |
| `Cmd + M` or the yellow window button | Trigger `_WINDOW_EXEC_MIN` (the same tray/Dock minimization path as `Esc`) |
| App menu → `Reset Window Size` | Restore the initial window size and re-center (equivalent to the Windows original title-bar right-click "ウインドウサイズを初期化") |
