# Localization assets

This directory contains only redistributable Simplified Chinese localization content. It does not contain the Japanese game, console keys, Windows launchers, or other original game files.

## Included files

- `translate.json`: complete runtime translation table with 36,656 dialogue units, 1,621 UI literals, character labels, and choices.
- `sjis_ext.bin`: seed mapping for the CP932/SJIS tunnel. The engine extends it at startup so Chinese text can appear in the original CP932 scripts without changing their parsing rules.
- `translation/glossary.md`: mandatory names, terminology, UI labels, and speaker conventions.
- `translation/style-guide.md`: translation, polishing, formatting, and review rules.
- `fonts/NotoSansCJKsc-Regular.otf`: bundled Chinese font under SIL OFL-1.1; see `fonts/OFL.txt`.
- `ysbin/` (optional): converted GBK scripts supplied by another localization project. The current release uses `translate.json` instead.

The build overlays these files on a legally obtained Japanese Euphoria HD installation. No original game data is written to Git.

## Translation workflow

```bash
cargo run -p yu-engine --bin yu-export --locked -- game target/script-export
python3 tools/translation/prepare.py
python3 tools/translation/consistency.py
python3 tools/translation/validate.py
python3 tools/translation/merge.py --output patch/translate.json
```

GLM-5.3 Flash produced the current translation. Deterministic checks cover key coverage, GBK encoding, spoiler markers, duplicate coordinates, technical skips, and repeated system announcements. Independent DeepSeek review is configured but has not completed.

## Do not commit

- `euphoriaHD.exe`, `乐园.exe`, DLLs, or Windows injection components.
- `pac/`, YPF/YBN originals, CG, character art, voices, music, movies, saves, or E-mote data.
- Per-game encryption keys, `prod.keys`, or fonts without a clear redistribution license.
- Generated build directories, NSPs, source shards, or intermediate analysis files.

`patch/ysbin/` is the only allowed script-overlay exception. Do not submit `bn.ypf` as a localization patch: it also contains original Japanese data.
