# Euphoria Switch

A native Nintendo Switch port of Euphoria HD, based on `NotFaceGUI/yuris-kernel` at commit `8b48cf1144b8d53d337f6a33f6401619007c1a8e`.

## Overview

- YU-RIS engine with wgpu 27 and deko3d rendering.
- Centered, aspect-preserving output in handheld and docked modes.
- Joy-Con and native Horizon touch input.
- Horizon system SaveData.
- Full Simplified Chinese localization with editable JSONL sources and bundled fonts.
- Errors are written to `sdmc:/switch/euphoria/error.txt`.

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

Game data, saves, executables, NSPs, and keys must remain local.

## Repository layout

```text
engine/                       all Rust sources: the cargo workspace, crates, and third_party
├── crates/                   the yu-* engine crates
├── third_party/libc/         rust-libc submodule with the Switch patch branch
├── env.sh                    Switch build environment (toolchain, devkitA64, std injection)
├── rust-toolchain.toml       pinned nightly toolchain
└── Cargo.toml                workspace root
switch/
├── assets/
│   ├── fonts/                bundled display fonts
│   ├── licenses/             license texts copied into the NSP
│   ├── resources/            replacement artwork
│   ├── subtitles/            external subtitles
│   ├── translate/            editable localization sources
│   └── sjis_ext.bin          CP932 tunnel extension table
├── tools/
│   ├── decrypt/              analysis tools for the original localization patch
│   └── translate/            localization QA and review tools
├── build.sh                  native build entry
├── docker-build.sh           Docker build entry
└── Dockerfile                build container definition
```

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

## Optional config files

Tuning files are read from `sdmc:/switch/euphoria/` (create them as plain text;
missing or unparsable files keep the default behavior).

| File | Effect |
| --- | --- |
| `pump_cap.txt` | Decimal VM-command cap per task per frame (e.g. `100000`). |
| `frame_budget_ms.txt` | Frame budget in ms; `0` disables, default `12`. |
| `true_names.txt` | `1`/`true`/`on` shows true names (right segment of two-part name tags) on name plates and the backlog — for replay/extras mode. Default off (official behavior: display names only). |

## Localization

The editable JSONL sources live in `switch/assets/translate/`; the build packs them into `translate.json`. Review tools live in `switch/tools/translate/`.

Editing rules, terminology, and style guidance are in `switch/assets/translate/docs/`.

## Development checks

Cargo commands run inside `engine/` (the workspace root); the pinned toolchain applies automatically.

```bash
cd engine
cargo fmt --all --check
cargo check --workspace --all-targets --locked
cargo test -p yu-translate --lib --locked
cargo test -p yu-host-switch --lib --locked
```

Enable the pre-commit hook (blocks commits with unformatted Rust) once per clone: `git config core.hooksPath engine/hooks`.

## Performance smoke suite

`euphoria-perf` drives the real data through the main screens (title, dialogue,
settings, save/load, log, CG gallery, hover, idle) plus three bottleneck
probes: `s139-sprites` replays the scene-s139 sprite-switch stretch through a
debug jump, `log-scale` fast-forwards ~1500 frames before opening the LOG page
to expose history-size scaling, `save-storm` quick-saves four times in a row
to show per-save cost as state grows, and `movie` jumps into the real
`es.MOVIEPLAY.SET` call site (decoding itself needs the hardware movie
backend).

```bash
cd engine && cargo build --profile fast -p yu-host-switch --bin euphoria-perf
cd .. && ./target/fast/euphoria-perf game            # all regular scenarios
./target/fast/euphoria-perf game --long              # add a 3000-frame story scan
./target/fast/euphoria-perf game --scenario menu-config --shots
./target/fast/euphoria-perf game --scenario s139-sprites --shots
./target/fast/euphoria-perf game --vm-profile        # per-command cost for page entries
./target/fast/euphoria-perf game --frame-budget-ms 12
./target/fast/euphoria-perf game --baseline target/perf/baseline.json
```

## License

GPL-3.0-or-later, matching `yuris-kernel`. See `LICENSE` and `NOTICE`. Third-party license texts are collected in `switch/assets/licenses/` and packaged into the NSP as `romfs:/licenses/`. Game and localization assets are not relicensed by this project; the bundled localization redistribution notice is in `switch/assets/licenses/Euphoria-Localization-License.txt`.
