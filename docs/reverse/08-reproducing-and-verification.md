# 08 — Reproducing and Verification

YU-RIS 0.474 (`yu-ris.exe` 2012 SDK build and `euphoriaHD.exe` 2014 game build) reverse-engineering
reference — section §17 of the complete reference (environment setup, archive extraction, document
verification, and evidence write policy).

- **Index and full section directory:** [`docs/RE-EUPHORIA.md`](../RE-EUPHORIA.md)
- **This volume:** `08-reproducing-and-verification.md` (`§17.1`–`§17.7`)
- **Grades and binary artifacts:** [`§0.1`](01-binaries-and-layout.md#01-evidence-grades-and-discipline)
  and [`§0.2`](01-binaries-and-layout.md#02-binary-and-schema-artifacts-s) in `01-binaries-and-layout.md`

---

## 17. Reproducing and verification [S, U, C, P]

This volume is the single authoritative reproduction guide for the reverse-engineering reference in
[`docs/RE-EUPHORIA.md`](../RE-EUPHORIA.md) and the subsystem volumes under `docs/reverse/`. It replaces
ad-hoc local setup instructions in individual volumes.

### 17.1 Prerequisites

- **Python version:** Python **3.9 or newer** (tested with CPython 3.15). The `--fast` checks and
  `bootstrap.py` archive extraction use **only the Python standard library** and need no third-party
  packages and no `.exe` files.
- **Full verification environment** (required for `--with-binaries`, `--with-unicorn`, and the `run_*.py`
  Unicorn suites):

```sh
python3 -m venv reverse/.venv
. reverse/.venv/bin/activate
python3 -m pip install -r reverse/scripts/requirements.txt
```

`reverse/scripts/requirements.txt` pins `unicorn==2.1.4`, `capstone==5.0.9`, and `pefile==2024.8.26`.
`reverse/.venv/` is ignored by git. Checks that need only the standard library can also run with the
system interpreter, for example `/usr/bin/python3 reverse/scripts/verify_doc_claims.py --fast`.

### 17.2 Providing the two executables

The **only two binary executables** a user must supply are:

1. **SDK engine (2012, YU-RIS 0.474):** `yu-ris.exe` — expected SHA-256
   `828bdccc53981608c8c65181ed01af3e0b811db03c328c73ff384eedfd9262ad`, PE `TimeDateStamp` `1346601454`.
2. **Game engine (2014, Euphoria HD Remaster):** `euphoriaHD.exe` — expected SHA-256
   `e77a11486b6d94a42f9d7d39fd768b4e763f163b977d3eaed94cf9e13217f995`, PE `TimeDateStamp` `1395106985`.
   In a repository checkout that already keeps the game binary at `game/euphoriaHD.exe`, it is found
   automatically.

Neither `.exe` is committed to this repository. The conventional drop folder is
**`reverse/executables/`** (gitignored), which `paths.py` checks automatically before any other default
location. You can either drop both files there with no configuration at all, or provide them explicitly by
one of the three methods below (highest priority first):

**Method A — CLI flags** (supported by `bootstrap.py` and `verify_doc_claims.py`):

```sh
python3 reverse/scripts/bootstrap.py --sdk-exe /path/to/yu-ris.exe --game-exe game/euphoriaHD.exe
```

**Method B — Environment variables** (`YURIS_SDK_EXE` and `YURIS_GAME_EXE`):

```sh
export YURIS_SDK_EXE=/path/to/yu-ris.exe
export YURIS_GAME_EXE=/path/to/euphoriaHD.exe
python3 reverse/scripts/bootstrap.py
```

**Method C — Local config file `reverse/local.json`** (gitignored). Copy the committed template
`reverse/local.example.json` and edit its three fields (`sdk_exe`, `game_exe`, `game_data`):

```sh
cp reverse/local.example.json reverse/local.json
python3 - <<'PY'
import json, pathlib
p = pathlib.Path('reverse/local.json')
cfg = json.loads(p.read_text())
cfg['sdk_exe'] = '/path/to/yu-ris.exe'
p.write_text(json.dumps(cfg, indent=2) + '\n')
PY
python3 reverse/scripts/bootstrap.py
```

If none of those three is set, `paths.py` checks default candidates in order:
`reverse/executables/<name>` first, then `yu-ris.exe` at the repository root or
`システム/yu-ris.exe` (SDK) or `game/euphoriaHD.exe` (game), `reverse/` and current working directory
fallbacks, and `reverse/.work/<name>`.

- **SHA-256 identity check:** every script that resolves an executable through `paths.py` compares its
  full-file SHA-256 with the expected hashes above (also asserted against `§0.2` by
  `verify_doc_claims.py`). On mismatch it fails with both expected and actual hashes. Passing
  `--allow-unverified-binary` explicitly overrides this check for a deliberately different build (do not
  use it to make evidence claims for the reference build).
- **Game data path:** `--game-data PATH` (CLI) > `YURIS_GAME_DATA` (environment) > `game_data` in
  `reverse/local.json` > repository `game/`. `PATH` may point directly at `bn.ypf` or at a directory
  containing `bn.ypf` or `pac/bn.ypf`. `bootstrap.py` reads only that archive — it does not need the
  unpacked game directory.

### 17.3 Bootstrap and automatic extraction

Run from the repository root (or any working directory):

```sh
python3 reverse/scripts/bootstrap.py --sdk-exe /path/to/yu-ris.exe --game-exe game/euphoriaHD.exe
```

What `bootstrap.py` does (pure standard library, idempotent):

1. Locates both executables and verifies their SHA-256 identities (unless `--allow-unverified-binary` is
   passed).
2. Locates `bn.ypf` inside the game data directory (by default `game/pac/bn.ypf`). This archive is `YPF`
   version `474` (not password-encrypted; entries use name-byte obfuscation, index CRC-32, and per-entry
   `adler32` over the stored zlib stream). It extracts `ysbin/*.ybn` entries to
   **`reverse/.work/extracted/ysbin/`** — all 595 `.ybn` files: 588 standalone `ystNNNNN.ybn` script
   bodies plus `ysc.ybn`, `yse.ybn`, `yst_list.ybn`, `ysl.ybn`, `ysv.ybn`, `yscfg.ybn`, and `yst.ybn`.
3. Verifies extracted fingerprints:
   - `ysc.ybn`: magic `YSCM`, version `474`, **104** commands, SHA-256
     `522bbe2ba884dcd030456fb4e01c779cf31b8611f52e8f056aa78b7efb644834`.
   - `yst_list.ybn`: byte size **`58,438`** and SHA-256
     **`4812cbdeaa586dc28714a5a59c9c1f31add61c16bbde68b10f6ea4a0490583d8`** (both from `§0.2`); parses as
     **594** `New20` records ending at exact EOF; the 6 records with
     `var_count == label_count == 0xFFFFFFFF` have `index` values exactly **`30, 31, 66, 69, 70, 113`**;
     the 588 `ystNNNNN.ybn` file indices match the remaining 588 `index` values bijectively.
   - `yse.ybn`: magic `YSER`, version `474`, exactly **121** `{u32 code, CP932 NUL-terminated string}`
     error records starting at `0x10` and ending at exact EOF (`6,511` bytes).
4. Writes **`reverse/.work/manifest.json`** containing the source archive SHA-256, schema summaries, and
   the size and SHA-256 of every extracted fingerprint file. `reverse/.work/` is gitignored.
   `bootstrap.py --check-only` verifies already-extracted files without writing them; `--work PATH` (or
   `YURIS_RE_WORK`) overrides the `reverse/.work` root.

### 17.4 Verifying the documentation against the engine

All modes below are read-only with respect to `reverse/evidence/` and `docs/`:

**Mode A — Default (`--fast`, pure standard library, no exes needed):**

```sh
python3 reverse/scripts/verify_doc_claims.py --fast
```

Checks (printing `[FAIL] <file>:<line> <check_id>: ...` on each failure and exiting `1` on any failure):
binary SHA-256 and timestamp constants declared in `§0.2` against `paths.py`; `§3.1` all 104 rows against
`reverse/commands/TABLE-B-SDK.txt`, `TABLE-B-GAME.txt`, `YSC-GAME-0474.txt`, and `sdk_game_map.json`
pairings; `identical_cases` / `compared_cases` / `differing_leaves` claims in backticked/inline text
against the matching `reverse/evidence/*_game_diff.json`; corpus summary counts against
`corpus_coverage_audit.json` (and full YSTB recomputation when `reverse/.work/extracted/ysbin` exists);
`reverse/README.md` script-table registration (all listed scripts exist, all `run_*.py` scripts are
listed); `reverse/SHA256SUMS` hashes and completeness; frozen `§0`–`§15` 80 section numbers and exact
title/grade preservation (from `reverse/claims/original_sections.json`) plus new `§16` uniqueness and
heading-grade hierarchy; all relative Markdown links and `#anchor` slugs in the reference volumes,
`RE-EUPHORIA.md` (including `#` on every `reverse/` TOC link), and this volume
(`08-reproducing-and-verification.md`); and every
`python scripts/<name>.py ...` command in this volume (script exists and flags exist in its
source).

**Mode B — Binary parsing (`--with-binaries`, needs venv with `requirements.txt` and both exes):**

```sh
python3 reverse/scripts/verify_doc_claims.py --with-binaries --sdk-exe /path/to/yu-ris.exe --game-exe game/euphoriaHD.exe
```

Runs `--fast` plus: PE `TimeDateStamp` and SHA-256 on both exes; 96-byte range `min`/`max` tables at SDK
`0x5965a0`/`0x596600` and game `0x5975a0`/`0x597600` (equal across builds); static reconstruction of the
runtime handler tables from the startup prefill default plus explicit `mov [table+4*slot], handler`
stores (`0x454628`–`0x4549a2` SDK: 89 stores over `0x4514f0` defaults; `0x456006`–`0x456394` game: 91
stores over `0x452d28` defaults) compared against every slot of `§3.1`; reconstruction of the 31
`arg = 1` tag handler tables (`0x45af90` at `0x798e60` SDK / `0x45cfb0` at `0x79ac00` game) compared
against every row of the 31-tag table in `§15.3`; evaluator entry addresses from `§15.3` checked with
`capstone` as aligned instruction starts in both PEs; every `0x...` / decimal error-code pair in the
reference checked arithmetically and (when `yse.ybn` is extracted) for membership in the 121 `yse.ybn`
codes; `§16.1` `1.28` double bytes and all 6 `fmul [0x572570]` references in game `MATH3D` (`0x441a2c`–`0x442800`),
`ysc.ybn` `LINT2` indices (`39` on `CG`, `20` on `CGINFO`), and `TASK` `opcode` `78` in `yst00017.ybn`
`pc=440`.

**Mode C — Unicorn replay (`--with-unicorn`, needs both exes):**

```sh
python3 reverse/scripts/verify_doc_claims.py --with-unicorn --sdk-exe /path/to/yu-ris.exe --game-exe game/euphoriaHD.exe
```

Runs the read-only replay scripts and two `--check` suite pairs (SDK and game for `run_flow_vectors.py`
and `run_p3_eval_tags.py`), verifying live machine-code execution of the reporter stop-byte matrix,
`SCRIPTPOS` snapshot scope, `GOSUB` depth checks, and initial-`mm1` behavior.

**Read-only replay scripts (usable standalone, never write `reverse/evidence/`):**

```sh
python3 reverse/scripts/run_scriptpos_ctx_replay.py
python3 reverse/scripts/run_scriptpos_ctx_replay.py --build sdk
python3 reverse/scripts/run_scriptpos_ctx_replay.py --game
python3 reverse/scripts/run_mm3_initial_replay.py --sdk-exe /path/to/yu-ris.exe --game-exe game/euphoriaHD.exe
```

`run_scriptpos_ctx_replay.py` accepts `--build {both,sdk,game}`, `--game`, `--sdk-exe`, `--game-exe`,
`--check` (no-op read-only mode), `--no-output` (skip writing the summary JSON to
`reverse/.work/results/`), and `--allow-unverified-binary`. `run_mm3_initial_replay.py` accepts the same
flags.

### 17.5 Running and updating evidence suites safely

Evidence outputs are governed by `reverse/scripts/evidence_io.py`:

- **`--check` (read-only comparison):** computes the suite's result in memory, normalizes it through
  JSON serialization (tuples and non-string map keys become their on-disk JSON forms), and compares it
  leaf-by-leaf against the committed `reverse/evidence/<name>.json`. Prints `[OK] --check ...` and exits
  `0` when identical, or prints the differing paths and exits `1` on mismatch. Writes **nothing**.
- **Default run (no flags):** writes outputs to **`reverse/.work/results/`** (gitignored), never to
  `reverse/evidence/`.
- **`--write-evidence` or `--update`:** explicitly writes to `reverse/evidence/` (intentional evidence
  regeneration only; regenerate `reverse/SHA256SUMS` afterward and review `git diff`).

**Suites currently migrated to `evidence_io.py` and supporting `--check`** (verified on both SDK and
game, 7 suites): `run_flow_vectors.py`, `run_flow_sequences.py`, `run_p3_eval_tags.py`,
`run_p3_decoder_table.py`, `run_p0_arg_ranges.py`, `run_p2_remaining_commands.py`, and
`run_let_vectors.py`. `run_p3_decoder_table.py` additionally needs `bootstrap.py` to have extracted
`ysc.ybn` first.

```sh
python3 reverse/scripts/run_flow_vectors.py --check
python3 reverse/scripts/run_flow_vectors.py --game --check
python3 reverse/scripts/run_p3_decoder_table.py --check
python3 reverse/scripts/run_p3_eval_tags.py --game --check
```

All other older `run_*.py` suites (the remaining ~56 `run_*.py` scripts, plus `merge_overflow.py`,
`strict_review.py`, and `check_game_addresses.py`/`map_*.py` generator scripts) have **not** all been
migrated yet: several still write their `EVIDENCE_ROOT` outputs directly on invocation. Do not run an
unmigrated `run_*.py` just to read a value; read the committed JSON under `reverse/evidence/` instead.

### 17.6 What runs in pre-commit

Repository `.pre-commit-config.yaml` runs:

- **`markdownlint`** (`markdownlint-cli2` hook from the `DavidAnson/markdownlint-cli2` repository, with
  root `.markdownlint-cli2.jsonc`): checks Markdown formatting on Markdown files passed to the hook.
  Hooks are invoked on staged files matching their regex; `docs/translate/` is not touched by the
  reverse-doc-consistency hook.
- **`reverse-doc-consistency`** (local hook added by this project):
  `entry: python3 reverse/scripts/verify_doc_claims.py --fast`, `language: system`,
  `pass_filenames: false`. Its `files` regex matches only `docs/RE-EUPHORIA.md`,
  `docs/reverse/.*\.md$`, `reverse/claims/.*\.json$`, `reverse/README.md`, `reverse/SHA256SUMS`,
  `reverse/local.example.json`, and the reverse verification/extraction scripts and command tables —
  never `docs/translate/` subdirectories. It runs **only Python standard library** (via `python3`,
  verified with `/usr/bin/python3`) so committing works without activating a virtual environment and
  without the two `.exe` files present.
- Existing external hooks (`translation-contracts`, `rustfmt`, `clippy`) are preserved unchanged from
  `origin/main`.

### 17.7 Known external boundaries

Not every historical reverse-engineering input lives inside the two `.exe` files or `game/pac/bn.ypf`:

- **The two executables (`yu-ris.exe`, `euphoriaHD.exe`):** the only **required** external binaries,
  provided by the user via CLI, environment, `reverse/local.json`, or default locations and SHA-256
  checked.
- **Game data `bn.ypf`:** required only to extract `ysc.ybn` / `yse.ybn` / `yst_list.ybn` /
  `ystNNNNN.ybn` corpus bodies. In this repository checkout it sits under `game/pac/bn.ypf` (ignored by
  git as part of `/game/`). Pure engine static and Unicorn replay checks need only the two exes; `--fast`
  needs neither exes nor `bn.ypf` (except corpus recomputation, which runs automatically once `.work` is
  populated).
- **`YSCom.ycd` (SDK converter input, `YSCD` v474, 26,752 B):** not present in the game data archive and
  not read by `yu-ris.exe` at runtime (`yu-ris.exe` loads `ysc.ybn` via `YSCM`). It is **optional**:
  `§3.2` documents the `YSCD` ↔ `ysc.ybn` `flag`/`kind` and slot-shift comparison from static `[S]`
  schema parsing, and the engine-runtime schema (`ysc.ybn`) is fully extracted from `bn.ypf`.
  `--yscom-ycd` is therefore not a required flag of `bootstrap.py`.
- **SDK Japanese HTML manual (`マニュアル/YU-RIS/html/`):** an external SDK file tree, not embedded in the two
  `.exe` files or `bn.ypf`. It is **optional and non-blocking**: `§12` (`[M]`) already inlines the
  Japanese original quotes and exact page paths (`cg/cg.html`, `cgact/cgact.html`, `cginfo/cginfo.html`,
  `basic/basic.html`) so readers can verify intent without supplying the manual directory. If you have
  the manual locally, pass `python3 reverse/scripts/bootstrap.py --manual-dir /path/to/html` (or set
  `YURIS_MANUAL_DIR`) to confirm its HTML presence; manual claims never override `[S]`/`[U]` machine-code
  evidence.
- **Windows GDI glyph pixels and movie oracles:** `§0.1` and `§15.7` define these boundaries — Unicorn
  stubs GDI object calls and does not rasterize real Windows fonts; `common.new_uc()` sets FPCW `0x027F`
  to match the running engine.
