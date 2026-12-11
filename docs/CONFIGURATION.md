# Configuration and runtime files

## Paths

| Path | Purpose |
| --- | --- |
| `sdmc:/switch/euphoria/error.txt` | Crash and error diagnostics, including precompiled-shader misses. |
| `sdmc:/switch/euphoria/game/` | Game data for a program-only build (`EUPHORIA_BUNDLE_GAME=0`). |
| Horizon system SaveData | Saves are stored through the system SaveData interface, not as files under `sdmc:`. |

## Optional tuning files

Plain-text files read from `sdmc:/switch/euphoria/`. Missing or unparsable files keep the default
behavior.

| File | Effect |
| --- | --- |
| `pump_cap.txt` | Decimal VM-command cap per task per frame (e.g. `100000`). |
| `frame_budget_ms.txt` | Frame budget in milliseconds; `0` disables the cap, default `12`. |
| `true_names.txt` | `1` / `true` / `on` shows the true (right-segment) names on name plates and in the backlog; for replay and extras. Default off (official behavior). |

## Localization

The editable JSONL sources live in `switch/assets/translate/` and are packed into the NSP at build
time. Editing rules, the terminology glossary and the review rubric are in
`switch/assets/translate/docs/`.
