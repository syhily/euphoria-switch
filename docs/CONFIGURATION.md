# Configuration and runtime files

## Paths

| Path | Purpose |
| --- | --- |
| `sdmc:/switch/euphoria/error.txt` | Crash and error diagnostics, including precompiled-shader misses. |
| `sdmc:/switch/euphoria/game/` | Game data root for a program-only build (`EUPHORIA_BUNDLE_GAME=0`). Bundled builds read `romfs:/game` instead. |
| `save:/` (Horizon system SaveData) | Save files, mounted through the system SaveData interface. Legacy saves under `sdmc:/switch/euphoria/save` are migrated on startup when system SaveData is empty. |

## Optional tuning files

Plain-text files in `sdmc:/switch/euphoria/`. Missing or invalid files keep the default behavior.

| File | Effect |
| --- | --- |
| `pump_cap.txt` | Positive decimal VM-command cap per task per tick (for example `200000`). Zero or non-numeric values are ignored. |
| `true_names.txt` | `1`, `true`, `on`, or `yes` (case-insensitive) shows true (right-segment) names on name plates and in the backlog. Default off. |

## Localization

Source editing, review, and packaging are described in the [translation guide](translate/README.md).
