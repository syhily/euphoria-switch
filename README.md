# Euphoria Switch

A native Nintendo Switch port of Euphoria HD, based on `NotFaceGUI/yuris-kernel` at commit `8b48cf1144b8d53d337f6a33f6401619007c1a8e`. The repository uses `main` and does not retain upstream Git history.

## Overview

- YU-RIS engine with wgpu 27 and deko3d rendering.
- Centered, aspect-preserving output in handheld and docked modes.
- Joy-Con and native Horizon touch input.
- Dedicated audio mixer thread, lock-free PCM ring buffer, and native S16 output.
- Horizon system SaveData.
- Optional GBK `ysbin/` scripts, `translate.json`, and bundled Chinese font.
- Errors are written to `sdmc:/switch/euphoria/error.txt`.

Boot and left-stick pointer movement have been confirmed on Switch hardware. Touch/A-button clicks, audio quality, docked output, and localization still require hardware validation.

## Requirements

- Docker.
- `prod.keys` dumped from your own Switch.
- A legally obtained Japanese copy of Euphoria HD.

The repository does not include the game or console keys. You must build the NSP yourself.

## Prepare game data

Place the required Japanese runtime files in `game/`:

```text
game/
├── pac/
├── yscfg.dat
└── yssfs.dat
```

Only localization content under `patch/` may be committed. Game data, saves, executables, NSPs, and keys must remain local.

## Build

```bash
SWITCH_KEYSET="$PWD/prod.keys" EUPHORIA_BUNDLE_GAME=1 ./switch/docker-build.sh
```

Output:

```text
dist/euphoria-switch.nsp
```

For a program-only NSP that reads game data from the SD card:

```bash
SWITCH_KEYSET="$PWD/prod.keys" EUPHORIA_BUNDLE_GAME=0 ./switch/docker-build.sh
```

## Install

Install the NSP with a homebrew installer and launch it from the HOME Menu.

For a program-only build, copy the contents of `game/` to:

```text
sdmc:/switch/euphoria/game/
```

Saves use the Switch system SaveData interface, not a directory under `sdmc:/switch/euphoria/`.

## User guide

| Input | Action |
| --- | --- |
| Left stick | Move the pointer. |
| Right stick up/down | Scroll. |
| A | Confirm/left-click at the current pointer position. |
| Touch | Move the pointer to the touched position and left-click. |
| B | Cancel, close dialogs, or go back (right-click). |
| X | Open the save menu through the game's SAVE button. |
| Y | Open the load menu through the game's LOAD button. |
| L (hold) | Fast-forward. |
| R | Quick-save through the game's QSAVE button. |
| Plus | Open settings through the game's CONFIG button. |
| Back | Escape. |
| D-pad, including the left Joy-Con in JoyDual mode | Directional input. |

X and R are different operations: X opens the save menu, while R activates quick-save immediately. Special buttons directly enter the corresponding action labels on the game's `es.IDBtnTask`; Plus opens CONFIG directly.

## Development checks

```bash
cargo check --workspace --all-targets --locked
cargo test -p yu-host-switch --lib --locked
```

## License

GPL-3.0-or-later, matching `yuris-kernel`. See `LICENSE` and `NOTICE`. Third-party components retain their original licenses. Game and localization assets are not relicensed by this project.
