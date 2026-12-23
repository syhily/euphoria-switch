# euphoria-windows

Standalone Windows host for euphoria (Win32 + wgpu + WinMM), structured as an independent Cargo workspace like `macos/`.
It reuses the platform-neutral crates (`yu-engine`, `yu-render`, `yu-sound`, `yu-font`, `yu-gfx`, `yu-vm`, `yu-format`,
`yu-vfs`) and implements the Windows platform layer natively with Win32.

## Building

Run from the repository root on macOS:

```sh
./tools/build/build-windows.sh                 # x86_64 (default)
./tools/build/build-windows.sh --arch arm64    # Windows on ARM (ARM64)
```

Prerequisites: `rustup` (installs `nightly-2026-11-25` and the `x86_64-pc-windows-gnu` or
`aarch64-pc-windows-gnullvm` target automatically), `zig`, `cmake`, `python3`, `sips`, and `docker`
(used to compile D3D12 shaders to DXIL offline with pinned `dxc`).

Outputs under `dist/windows/`:

- `Euphoria.HD-Windows-x86_64/Euphoria HD.exe` (x86_64) or `Euphoria.HD-Windows-arm64/Euphoria HD.exe` (arm64) — 64-bit
  Windows GUI executable
- `Euphoria.HD-Windows-x86_64/licenses/` or `Euphoria.HD-Windows-arm64/licenses/` — license files
- `Euphoria.HD-2.1.0-Windows-x86_64.zip` or `Euphoria.HD-2.1.0-Windows-arm64.zip` — distributable archive containing
  `Euphoria HD.exe` (PE version info: `CompanyName` `CLOCKUP`, `ProductName` `Euphoria HD`, version `2.1.0`) and `licenses/`

The arm64 build targets `aarch64-pc-windows-gnullvm` via `zig cc -target aarch64-windows-gnu`, embeds the
ARM64 `dxcompiler.dll` and `dxil.dll` from Microsoft's official DXC release (native ARM64 processes cannot
load the x64 DLLs), and reuses the same precompiled DXIL shaders because DXIL is CPU-architecture independent.
On ARM64 LLVM emits `sincos`/`sincosf` calls that the UCRT import libraries do not provide; tiny
`extern "C"` shims in `windows/src/lib.rs` provide them via the UCRT `sin`/`cos` and `sinf`/`cosf` functions.

Optional environment variables:

- `EUPHORIA_WINDOWS_AOT=0|1|auto` — script AOT compilation (default `auto`)
- `EUPHORIA_WINDOWS_DIST=<dir>` — output directory (default `dist/windows`)
Window presentation uses Direct3D 12. On a hardware D3D12 adapter the scene is rendered with wgpu on the GPU and
precompiled DXIL shader modules are used when available; on systems exposing only a software D3D12 adapter (such as a
VM with only `Microsoft Basic Render Driver`) or if GPU pipeline creation fails, pixels are composited on the CPU and
presented through the same Direct3D 12 swapchain (matching the original game's CPU compositor + single fullscreen quad).
`dxcompiler.dll` / `dxil.dll` matching the executable architecture are staged under
`%APPDATA%\Euphoria\d3d-x86_64\` or `%APPDATA%\Euphoria\d3d-aarch64\`.

## Bundled Resources

Fonts, Switch-standard translations, Chinese UI image overrides, movie subtitles,
and precompiled DX12 shaders are embedded into `Euphoria HD.exe` at build time.
Only the three bundled Chinese fonts are loaded (`host_fonts_only`); system fonts are never enumerated or used.
External `update*.ypf` packs from older Windows Chinese patches are ignored.

## Running on Windows

Extract the zip and either place `Euphoria HD.exe` in the game directory (containing `pac/*.ypf`) or pass the directory
explicitly:

```powershell
& ".\Euphoria HD.exe" --data D:\path\to\game
```

The original `euphoriaHD.exe` / `乐园.exe` executables are not needed. Saves are written to `<game>/save` like the
original Windows release (falling back to `%APPDATA%\Euphoria\save` if the game directory is read-only). Logs and crash
reports are written to `%APPDATA%\Euphoria\` (`euphoria.log`, `boot.txt`, `error.txt`, `crash.txt`).

### CLI Options

```text
--data <dir>      Game data directory (containing pac/*.ypf)
--save <dir>      Save directory (default: <game>/save, or %APPDATA%\Euphoria\save if read-only)
--no-audio        Disable audio output
--soft            Use CPU software rendering (GDI output, no GPU)
--self-test <n>   Run n deterministic frames and exit
--screenshot <p>  Save a PNG screenshot of the GPU screen target
--help            Show help dialog
```

## Controls

Physical keys and mouse buttons are passed directly to the engine and handled by the original game scripts. The window
title is `Euphoria HD` (script camouflage titles appear only while the camouflage screen is active).

- `Esc` — emergency evasion. By default (`ESCMODE = 0`), minimizes the window and hides it to the system tray. If
  `ESCMODE` is set to 1–3 in game settings, toggles the camouflage screen.
- Tray icon — uses the application icon. Clicking (left button) the tray icon restores the game window immediately.
  Right-click opens a menu with `恢复游戏窗口` at the top (direct restore, no confirmation dialog) followed by the
  script menu items.
- `Ctrl + Alt + E` — global hotkey to bring the game window back from the tray from any application.
- Title-bar minimize — enters the tray through `_WINDOW_EXEC_MIN` (same path as `Esc` in `ESCMODE = 0`).
- Title-bar close / `Alt+F4` — sets `_WINDOW_EXEC_CLOSE` and opens the game's exit confirmation dialog.
- `Alt + Enter` — toggle windowed / fullscreen (handled by the script).
- Window resizing — dragging any border or corner keeps the current aspect ratio (original `WM_SIZING` behavior).
- System menu → initialize window size — resets the window back to the current game viewport aspect and centers it.
- `Enter` / `Space` / left click — advance text; right click / `Delete` — close message window; `Backspace` — backlog;
  hold `Ctrl` — skip; `A` auto, `S` quick-save, `L` quick-load, `Shift+S`/`Shift+L` save/load screens, `C` config
  (right-click to close), `H`/`F12` shortcut help, `T` title, `V` repeat voice, `W` virtual auto, `N` skip mode, `E`
  quit, `M` BGM mute, `P` previous choice, `Home` reset message window position.

## Tests

```sh
# Unit tests (key mapping and viewport math; no game data needed)
cargo test --manifest-path windows/Cargo.toml --lib

# Runtime behavior tests against original scripts (requires local game data)
cargo test --manifest-path windows/Cargo.toml --test runtime_behavior -- --ignored
```
