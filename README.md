# Euphoria Switch

A native Nintendo Switch port of Euphoria HD, based on `NotFaceGUI/yuris-kernel` at commit `8b48cf1144b8d53d337f6a33f6401619007c1a8e`. The repository uses `main` and does not retain upstream Git history.

## Overview

- YU-RIS engine with wgpu 27 and deko3d rendering.
- Centered, aspect-preserving output in handheld and docked modes.
- Joy-Con and native Horizon touch input.
- Dedicated audio mixer thread, lock-free PCM ring buffer, and native S16 output.
- Horizon system SaveData.
- Full Simplified Chinese localization with editable JSONL sources in `patch/translate/`, a build-time compact `translate.json`, a CP932/SJIS tunnel, and a bundled Chinese font. Optional GBK `ysbin/` overlays are also supported.
- Errors are written to `sdmc:/switch/euphoria/error.txt`.

Basic gameplay, controls, and save/load have been confirmed on Switch hardware. Headless startup and Chinese dialogue rendering have also been verified. A complete hardware playthrough and final docked-mode validation are still outstanding.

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
| B | Cancel, close dialogs, or go back; directly runs BACK in settings. |
| X | Open the save menu through the game's SAVE button. |
| Y | Open the load menu through the game's LOAD button. |
| L (hold) | Fast-forward. |
| R | Quick-save through the game's QSAVE button. |
| Plus | Open settings from the title screen; open MENU in-game. |
| Back | Escape. |
| D-pad, including the left Joy-Con in JoyDual mode | Directional input. |

X and R are different operations: X opens the save menu, while R activates quick-save immediately. Special buttons invoke their corresponding labels through the current title/game input task, preserving its call stack.

## Localization

The editable, uncompressed translation source lives in `patch/translate/`:

- `characters/characters.jsonl`: character display names and labels.
- `choices/choices.jsonl`: player choices.
- `literals/literals.jsonl`: UI literals and button labels.
- `scenes/s<sid>.jsonl`: dialogue entries split per scene (453 scenes,
  37,774 entries in total), packed in ascending scene order.
- Per group and per scene, `<name>.jp.jsonl` / `<name>.human.jsonl` files
  hold the reference corpora — the original Japanese line and the original
  human localization of the same key, row-for-row joinable (`characters`
  uses `display`/`name` slots; the human side falls back to the Japanese
  text for slots the old patch did not translate, and is empty where its
  scripts do not reach). The runtime packer ignores all reference files.
- `metadata.json`: schema and translation metadata.

`patch/translate/tools/split_scenes.py` rebuilds `scenes/` from merged
`text*.jsonl` dumps; the review workflow under
`patch/translate/tools/` (merge_decide/merge_apply/qa) edits the scene
files directly.

UI images whose text is baked into the artwork are not covered by the JSONL
files. Replacement art lives in `patch/resources/` (`cg/`, `cgsys/`): the
build copies it to `game/resources/` in the ROMFS, and the runtime mounts
that directory above every pack, so a file there overrides the same path
inside `cg.ypf`/`cgsys.ypf`. For analysis, the original art is extracted
from `cgsys.ypf` into `extracted/ui/` by the
`extract_ui` example; `extracted/ui/manifest.tsv` lists every image and
`extracted/ui/text-images.txt` lists the likely text-bearing ones. The
directory is local-only and is not committed.

Each JSONL line is one complete JSON object. Edit the `translation`, `display_translation`, or `name_translation` values without changing keys, coordinates, or entry order. Keep every entry on one line.

The build automatically packs these files into the compact runtime `translate.json`; the generated file is not stored in Git. The packer is a Rust binary:

```bash
cargo run -p yu-translate --bin pack-translation -- --output target/translate/translate.json
```

GLM-5.3 Flash produced the initial translation. A final consistency pass checked punctuation, terminology, character voice, quote nesting, and key-by-key alignment across the whole corpus. Semantic review is sampled rather than exhaustive, and hardware verification of the revised text is still pending.

See `patch/translation/glossary.md` and `patch/translation/style-guide.md` for the mandatory vocabulary and writing rules.

## Development checks

```bash
cargo check --workspace --all-targets --locked
cargo test -p yu-translate --lib --locked
cargo test -p yu-host-switch --lib --locked
```

## License

GPL-3.0-or-later, matching `yuris-kernel`. See `LICENSE` and `NOTICE`. Third-party components retain their original licenses. Game and localization assets are not relicensed by this project.
