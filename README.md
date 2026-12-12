# Euphoria Switch

A native Nintendo Switch port of *Euphoria HD*, built on the YU-RIS engine reimplementation from
[NotFaceGUI/yuris-kernel](https://github.com/NotFaceGUI/yuris-kernel) (commit `44a0f459138a0f62c5bf8e5fcfa1dec1f3b760f4`).

## Features

- Centered, aspect-preserving output in handheld and docked modes.
- Joy-Con, native Horizon touch input, and an SD-card pointer overlay.
- Horizon system SaveData; errors and diagnostics in `sdmc:/switch/euphoria/error.txt`.
- Full Simplified Chinese localization with editable JSONL sources and bundled fonts.

## Requirements

- Docker (the build container ships devkitPro and the pinned Rust nightly).
- `prod.keys` dumped from your own console.
- A legally obtained Japanese copy of *Euphoria HD* (the repository includes neither game data nor keys).

## Build

Put the Japanese runtime files in `game/` (`pac/`, `yscfg.dat`, `yssfs.dat`), then:

```bash
SWITCH_KEYSET="$PWD/prod.keys" EUPHORIA_BUNDLE_GAME=1 ./switch/docker-build.sh
```

The result is `dist/euphoria-switch.nsp`. `EUPHORIA_BUNDLE_GAME=0` builds a program-only NSP that
reads game data from the SD card (`sdmc:/switch/euphoria/game/`).

Build mechanics — toolchain, the libc/uam bootstraps, the DKSH shader precompiler and packaging —
are covered in [docs/BUILD.md](docs/BUILD.md).

## Install

Install the NSP with a homebrew installer and launch it from the HOME Menu. Saves use the Switch
system SaveData interface, not a directory on the SD card. A program-only build needs `game/`
copied to `sdmc:/switch/euphoria/game/`.

## Documentation

| Document | Contents |
| --- | --- |
| [docs/CONTROLS.md](docs/CONTROLS.md) | Controller, touch and pointer manual. |
| [docs/CONFIGURATION.md](docs/CONFIGURATION.md) | Optional SD-card tuning files, paths and error log. |
| [docs/BUILD.md](docs/BUILD.md) | Build and packaging: Docker flow, bootstraps, shader precompilation, release output. |
| [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) | Host development checks, tests, formatting and the performance suite. |
| [docs/SHADER-SMOKE.md](docs/SHADER-SMOKE.md) | Hardware checklist for the precompiled shaders. |
| [docs/DEKO3D-PORT.md](docs/DEKO3D-PORT.md) | How the deko3d backend replaced the vendored wgpu fork. |
| [docs/PATCHES-libc.md](docs/PATCHES-libc.md) | The minimal libc patch for aarch64 Horizon. |
| [docs/translate](docs/translate/) | Localization editing rules, glossary and review guidance. |

## Localization

Editable JSONL sources live in [switch/assets/translate/](switch/assets/translate/); the build packs them into the NSP.
Terminology and style guidance are in [docs/translate/](docs/translate/).

Translation data uses schema `yuris-translate-2`.
See [NotFaceGUI/yuris-kernel](https://github.com/NotFaceGUI/yuris-kernel/blob/44a0f459138a0f62c5bf8e5fcfa1dec1f3b760f4/.agents/skills/yuris-translation/references/schema.md) for options.

## License

[![GPLv3 Logo](https://www.gnu.org/graphics/gplv3-127x51.png)](LICENSE)

GPL-3.0-or-later, matching `yuris-kernel`. See `LICENSE` and `NOTICE`. Third-party license texts
are collected in `switch/assets/licenses/` and packaged as `romfs:/licenses/`. The bundled
localization carries its own redistribution notice in
`switch/assets/licenses/Euphoria-Localization-License.txt`.
