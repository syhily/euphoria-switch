# Euphoria Switch

A native Nintendo Switch port of *Euphoria HD*, built on the YU-RIS engine reimplementation from
[NotFaceGUI/yuris-kernel](https://github.com/NotFaceGUI/yuris-kernel) (commit `44a0f459138a0f62c5bf8e5fcfa1dec1f3b760f4`).

The forked engine runs on Rust with wgpu 31 and a first-party deko3d backend for the Switch GPU; the
public `wgpu::Instance::from_hal` interop registers it, so no vendored wgpu is needed. Shaders are
precompiled to DKSH at build time, and the repository carries no vendored libc or uam sources —
both are fetched from upstream and patched during the build.

## Features

- Centered, aspect-preserving output in handheld and docked modes.
- Joy-Con, native Horizon touch input, and an SD-card pointer overlay.
- Horizon system SaveData; errors and diagnostics in `sdmc:/switch/euphoria/error.txt`.
- Full Simplified Chinese localization with editable JSONL sources and bundled fonts.

## Requirements

- Docker (the build container ships devkitPro and the pinned Rust nightly).
- `prod.keys` dumped from your own console.
- A legally obtained Japanese copy of *Euphoria HD* (the repository includes neither game data nor
  keys).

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

Editable JSONL sources live in `switch/assets/translate/`; the build packs them into the NSP.
Terminology and style guidance are in `docs/translate/`.

Translation data uses schema `yuris-translate-2`: character rows carry `match` / `name` source strings and `match_translation` / `name_translation`.
Per-game name, marker and codec conventions (`codec`, `script_codec`, `name_api`, `mark_api`, `arg_mapping`, `marks`, `ruby`, `two_part_separator`) live in `metadata.json` under `meta.text_pipeline` alongside `meta.character_marks`.
`yu-export --text-profile switch/assets/translate/euphoria-profile.json` emits profile-driven `characters`, `meta.character_marks`, and `meta.text_pipeline` (raw mode without a profile), and `yu-unpack` inspects or extracts merged game archives read-only.
Run `python3 switch/tools/translate/validate_translate.py` for profile-driven checks (with `--mark` / `--source-mark` / `--ruby-*` / `--two-part-separator` overrides),
or `python3 switch/tools/translate/qa.py` for the full review report.
To compare working-tree translations with Git and apply human picks, run
`python3 switch/tools/translate/git_review.py`. The page can apply picks, create a local checkpoint
commit, regenerate the review, and reload itself; add `--pr <number-or-URL>` to commit and push back
to a GitHub PR through an isolated worktree. See `switch/assets/translate/README.md` for options.

## License

[！[GPLv3 Logo](https://www.gnu.org/graphics/gplv3-127x51.png)](LICENSE)

GPL-3.0-or-later, matching `yuris-kernel`. See `LICENSE` and `NOTICE`. Third-party license texts
are collected in `switch/assets/licenses/` and packaged as `romfs:/licenses/`. The bundled
localization carries its own redistribution notice in
`switch/assets/licenses/Euphoria-Localization-License.txt`.
