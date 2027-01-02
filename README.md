<!-- markdownlint-disable -->
<p align="center">
  <img src="localization/icon.jpg" width="256" height="256" alt="Euphoria Switch icon">
</p>

<h1 align="center">Euphoria Switch</h1>

<p align="center">A native Nintendo Switch port of <strong>Euphoria HD</strong>, built on a self-maintained YU-RIS engine implementation
that lives entirely in this repository. Full Simplified Chinese localization, native controller and touch input,
and Horizon system saves.</p>

<p align="center">
  <img src="https://img.shields.io/badge/platform-Nintendo%20Switch-e60012?style=for-the-badge" alt="Platform: Nintendo Switch">
  <img src="https://img.shields.io/badge/engine-Rust-orange?style=for-the-badge&amp;logo=rust&amp;logoColor=white" alt="Engine: Rust">
  <img src="https://img.shields.io/github/license/syhily/euphoria-switch?style=for-the-badge" alt="License">
  <a href="https://github.com/syhily/euphoria-switch/releases">
    <img src="https://img.shields.io/github/v/release/syhily/euphoria-switch?include_prereleases&amp;style=for-the-badge&amp;label=release" alt="Release">
  </a>
</p>
<!-- markdownlint-restore -->

## Features

- **Native Switch output** — centered, aspect-preserving rendering in handheld and docked modes.
- **Multiple input methods** — Joy-Con, the native Horizon touch screen, and an on-screen pointer overlay.
- **System saves** — uses Horizon system SaveData; panics, hardware exceptions, and fatal/uncaptured errors go to `sdmc:/switch/euphoria/error.txt`.
- **Simplified Chinese localization** — bundled fonts with editable JSONL sources under `localization/translate/`.

## Requirements

- Docker, used by the build container that ships devkitPro and the pinned Rust nightly.
- `prod.keys`, dumped from your own console, for NSP packaging.
- A legally obtained Japanese copy of *Euphoria HD*. The repository contains neither game data nor keys.

## Quick Start

1. Copy the Japanese runtime files into `game/`: `pac/`, `yscfg.dat`, and `yssfs.dat`.
2. Build the NSP with Docker:

   ```bash
   SWITCH_KEYSET="$PWD/prod.keys" EUPHORIA_BUNDLE_GAME=1 ./tools/build/build-switch.sh
   ```

3. Grab `dist/switch/Euphoria.HD-2.2.0-Switch.nsp` (version comes from `[workspace.package] version` in `Cargo.toml`)
   and install it on your Switch with a homebrew installer, then launch it from the HOME Menu.

`EUPHORIA_BUNDLE_GAME=1` embeds the game data in the NSP (`Euphoria.HD-<version>-Switch.nsp`). Set it to `0` for a
smaller program-only NSP named `Euphoria.HD-<version>-Switch-headless.nsp`; in that case copy `game/` to
`sdmc:/switch/euphoria/game/` on your SD card.

> No prebuilt NSP is committed to this repository. See [Releases](https://github.com/syhily/euphoria-switch/releases)
for published builds and [docs/BUILD.md](docs/BUILD.md) for the full build and packaging flow.

## Controls

| Input | Action |
| --- | --- |
| Left stick | Move the on-screen pointer (speed follows deflection, no hold ramp). |
| Right stick up/down | Scroll. |
| A / Touch | Confirm / left-click at the pointer position. |
| B | Cancel, close dialogs, or go back. |
| X / Y | Save menu / load menu. |
| L (hold) / R | Fast-forward / quick-save. |
| Plus | Settings from the title screen; MENU in-game. |
| Minus | Emergency screen: switches the game to its built-in dummy screen (ESC mode); press again to return. |
| D-pad | Directional input (including the left Joy-Con in JoyDual mode). |

See [docs/CONTROLS.md](docs/CONTROLS.md) for the full controller, touch, and pointer manual.

## Engine and codebase

The YU-RIS runtime in this repository was originally derived from
[NotFaceGUI/yuris-kernel](https://github.com/NotFaceGUI/yuris-kernel), but it is now **independently maintained here**
and has diverged substantially from upstream. We do not track, merge, or sync with upstream `yuris-kernel`. Every
engine change is driven by the needs of this Switch port.

## Documentation

| Document | Contents |
| --- | --- |
| [docs/CONTROLS.md](docs/CONTROLS.md) | Controller, touch, and pointer manual. |
| [docs/CONFIGURATION.md](docs/CONFIGURATION.md) | Runtime paths, system saves, fonts, and the error log. |
| [docs/BUILD.md](docs/BUILD.md) | Build and packaging: Docker flow, release output. |
| [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) | Host development checks, tests, formatting, and the performance suite. |
| [docs/GPU.md](docs/GPU.md) | GPU design record: the command-time surface model, the shader pipeline plan, and the deko3d HAL. |
| [docs/DECRYPT.md](docs/DECRYPT.md) | Encryption layers of the Chinese localization patch and the offline decryptors. |
| [docs/translate](docs/translate/) | Localization editing rules, glossary, and review guidance. |
| [docs/PATCHES-libc.md](docs/PATCHES-libc.md) | The minimal libc patch for aarch64 Horizon. |

## Localization

The bundled Simplified Chinese localization is built from editable JSONL sources. See the [translation
guide](docs/translate/README.md) for editing, review commands, terminology, and style.

## Disclaimer

This project is an independent YU-RIS-compatible runtime implementation. It is not affiliated with, authorized by, or
endorsed by the developer or publisher of the YU-RIS engine; all related product names and trademarks belong to their
respective owners.

This repository does not contain official engine code, game data, save files, or game asset files. Screenshots in the
documentation are used only to demonstrate compatibility, and all rights remain with the original game's rights holders.
Users must lawfully obtain the game and related assets themselves.

The project is intended for personal study, research, and compatibility testing. Please comply with local laws and the
game's license agreement, and do not use it for piracy, unauthorized data distribution, or other infringing purposes.

The software is provided "as is", without warranties of any kind regarding compatibility, stability, or save/data
integrity. Use at your own risk.

## License

[![GPLv3 Logo](https://www.gnu.org/graphics/gplv3-127x51.png)](LICENSE)

GPL-3.0-or-later. This codebase originated from `yuris-kernel` (see [NOTICE](NOTICE) for the original upstream
  commit and third-party attributions) and is now maintained independently in this repository. See [LICENSE](LICENSE).

Third-party license texts are collected in [licenses/](licenses/) and packaged as `romfs:/licenses/`.

The bundled localization carries its own redistribution notice in [licenses/Euphoria-Localization-License.txt](licenses/Euphoria-Localization-License.txt).
