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
- **`check_doc_refs.py` pre-existing baseline debt from external `crates/` refactors:** with `pefile` and
  both executables available (`YURIS_SDK_EXE`, `YURIS_GAME_EXE`, so `address check skipped` never
  appears), `python3 reverse/scripts/check_doc_refs.py --reverse` and
  `python3 reverse/scripts/check_doc_refs.py --reverse --strict-paths` currently report the same set
  of pre-existing dangling Rust test paths and `frame_skip_tests` symbol on clean `origin/main`
  (`50018179`) and on this worktree — `crates/yu-engine/tests/engine/frame_skip_tests.rs`,
  `blend_transition_tests.rs`, `crates/yu-gfx/tests/state/snapshot_index_tests.rs`,
  `crates/yu-render/tests/soft/imageop/reachability_tests.rs`, `extent_tests.rs`, `matrix_tests.rs`,
  `transition2_tests.rs`, `crates/yu-devtools/tests/normal_runtime_parity/emergency_tests.rs`,
  `emergency_tests.rs`, and symbol `frame_skip_tests` (10 entries across `01`, `03`, `05`, `06`). This
  verification layer adds zero new dangling references (`ALLOW_CRATES_CHANGES=false` leaves those
  external doc strings untouched). Full-tree default scans (`docs/*.md` without `--reverse`) also
  include external top-level documents such as `docs/REFACTOR-2.0.md` that carry pre-existing
  external ref chains.
- **Public GitHub Actions (`reverse-doc-checks.yml`):** `.github/workflows/reverse-doc-checks.yml` runs
  `public-checks` on every push/PR touching reverse docs, claims, or scripts: `/usr/bin/python3` and
  `python3` `--fast` with no third-party packages, `sha256sum -c reverse/SHA256SUMS`,
  `requirements-verify.txt` install, `verify_smt_equivalence.py` (no `.exe` needed), and
  `markdownlint-cli2` on explicit reverse doc paths only (`docs/translate/**` never matched). The
  `wine-unicorn-binary` job is gated by
  `if: ${{ github.event_name == 'workflow_dispatch' && vars.REVERSE_BINARY_RUNNER == 'true' }}`
  and targets a self-hosted `wine-reverse` runner label, so GitHub-hosted public runners never attempt
  to read copyrighted executables. Public CI uploads no trace text or game assets.

#### Cross-oracle Wine verification in Docker

`reverse/wine/` provides the only sanctioned environment for running the two Windows executables in
this verification layer: **Wine inside a Linux Docker container** on macOS (or on Linux Docker).
Never run Wine, CrossOver, Parallels, or a macOS-native `wine` binary on the macOS host as verification,
and never pass the repository root or `game/` as a `docker build` context.

Build and run on macOS from the repository root:

```sh
bash reverse/wine/run-in-docker.sh \
  --sdk-exe /path/to/yu-ris.exe \
  --game-exe /path/to/euphoriaHD.exe \
  --game-data game \
  --task all --write-claims
```

`reverse/wine/run-in-docker.sh` accepts `--sdk-exe`, `--game-exe`, `--game-data`, `--platform` (default
`linux/amd64`), `--task` (`all`, `w1-w2-suite`, `smt`, `fast`, `verify`), `--image`, `--apt-mirror`
(default `http://mirrors.ustc.edu.cn/ubuntu`; pass `--apt-mirror http://archive.ubuntu.com/ubuntu`
to use Ubuntu's default archive), `--no-build`, `--keep-stage`, `--skip-boot-smoke` (skips the
whole-exe startup observation), and `--write-claims`.

How `reverse/wine/run-in-docker.sh` enforces copyright and isolation rules:

- Docker build context is a temporary directory containing only `reverse/wine/` source files and
  `reverse/scripts/requirements-verify.txt`. The script refuses to build if that context contains any
  `.exe`, `.dll`, `.ypf`, or `.ybn` file.
- `reverse/wine/Dockerfile` pins `ubuntu:24.04` by digest, enables `i386` multiarch, installs Ubuntu's
  `wine` + `wine32:i386` + `wine64` + `libwine:i386` packages (verified to run 32-bit PEs with a pure
  32-bit `WINEARCH=win32` prefix via `WINELOADER=/usr/lib/wine/wine` and
  `WINESERVER=/usr/lib/wine/wineserver32`), `xvfb`, Mesa `llvmpipe` libraries, `gcc-mingw-w64-i686`,
  and Python venv dependencies from `requirements-verify.txt` (`unicorn==2.1.4`, `capstone==5.0.9`,
  `pefile==2024.8.26`, `z3-solver==4.13.4.0`). During `docker build` a 32-bit PE smoke gate compiles
  `smoke.c` (`fputs("SMOKE_OK", stdout)` and exit code `42`) and fails the build unless `wine`
  execution yields exact stdout `SMOKE_OK` and exit status `42`.
- The container gets the staging code copy at `/work` (no `.git`, no pre-existing `reverse/.work`) and
  read-only bind mounts only: `-v <sdk>:/inputs/sdk.exe:ro`, `-v <game>:/inputs/game_exe.exe:ro`,
  `-v <game_data>:/inputs/game_data:ro`. Inside the container `YURIS_SDK_EXE=/inputs/sdk.exe`,
  `YURIS_GAME_EXE=/inputs/game_exe.exe`, `YURIS_GAME_DATA=/inputs/game_data`, and `YURIS_RE_WORK` points
  into the staging work directory. Results copied back land in gitignored `reverse/.work/wine-results/`
  (except deterministic `reverse/claims/wine_trace_summary.json` when `--write-claims` is passed).
- All `.exe`/`.dll` helpers compiled by `reverse/wine/build-runner.sh` (`wine_launcher.exe`,
  `wine_worker.dll`, and `smoke32.exe`) are produced inside the container under `.work` and are
  gitignored/untracked build outputs, never committed.

**CPU execution class labels (`execution_class`).** Each Wine summary records `macos_arch` (host
`uname -m`), `container_uname_m`, `rosetta_detected` (`/run/rosetta` or `/proc/sys/abi/rosetta`),
`qemu_detected` (process maps), `docker_backend`, `wine_version`, and `wine_build_arch` (`win32`):

- `wine-x86-on-intel-vm`: Intel macOS (`x86_64` host) running an `x86_64` Linux VM (Docker Desktop /
  OrbStack / Colima VM) where Wine executes x86 instructions directly on the VM's x86 CPU. It is native
  x86 machine-code execution inside a Linux VM, **not** bare-metal Windows and **not** macOS.
- `wine-x86-via-rosetta`: Apple Silicon (`arm64` host) container running x86 code translated by Rosetta.
  Results from this label are never described as bare-metal Intel execution.
- `wine-x86-via-qemu`: Apple Silicon container running x86 code translated by QEMU. Likewise not
  native x86 execution.

**W1 (mapped-PE native caller, Wine loader) vs W2 (full process + hardware execution breakpoints):**

- W1 uses `CreateProcessA(..., CREATE_SUSPENDED)` without ever resuming the game's main thread (so game
  `WinMain` startup dialogs and initialization never interfere). Wine's loader maps the PE at its
  preferred image base `0x00400000` (both exes have `BASERELOC` size 0 and load at 0x400000)
  and
  resolves every IAT import against Wine's real DLL exports. The helper DLL is loaded on a separate
  thread via `CreateRemoteThread(LoadLibraryA)` and calls target functions with the exact register and
  stack conventions from disassembly (`abi.S`: `eax`/`edx`/`ecx` inputs, stack arguments, FPCW forced to
  `0x027F` before every call and saved `st0`/`fpcw`/`stack_delta` after). VEH + `setjmp`/`longjmp`
  catches faults per case so one fault never discards the batch. Only two IAT slots are replaced:
  `DialogBoxParamA` (`0x56d334` SDK / `0x57033c` game, stdcall `ret 0x14`) and `ShowCursor` (`0x56d314` /
  `0x57031c`, stdcall `ret 4`), returning `1` and incrementing counters at `0x10f00000`. Their behavior
  is identical in Unicorn (`wine_unicorn_oracle.py`), which also enforces FPCW `0x027F` and a
  non-`fs:` NULL-page (`< 0x1000`) read guard.
- W2 (`launcher --mode w2`) uses `CreateProcessA(DEBUG_ONLY_THIS_PROCESS)` plus `DR0`–`DR3` hardware
  execution breakpoints (`Dr7 = 0x55`) armed on every debuggee thread, sets `EFLAGS.RF` (`0x10000`) on
  each breakpoint hit to avoid re-hit loops, and passes non-breakpoint exceptions to the target's own
  SEH/VEH (`DBG_EXCEPTION_NOT_HANDLED`). It writes zero code bytes into the target (memory patches in
  W1/W2 cases are data/initial-context patches, never `.text` patches).

#### Z3 SMT proofs, mutation audit, and independent oracle

Commands (host venv with `requirements-verify.txt`, or inside the Wine container):

```sh
python3 reverse/scripts/verify_smt_equivalence.py
python3 reverse/scripts/verify_smt_equivalence.py --with-binaries --sdk-exe /path/to/yu-ris.exe
python3 reverse/scripts/verify_smt_equivalence.py --fault val8_base
python3 reverse/scripts/independent_recompute.py
python3 reverse/scripts/audit_wine_image.py
python3 reverse/scripts/independent_recompute.py --write-claims
python3 reverse/scripts/verify_doc_claims.py --recompute-corpus
python3 reverse/scripts/verify_doc_claims.py --with-smt
python3 reverse/scripts/verify_doc_claims.py --with-wine
python3 reverse/scripts/mutation_audit.py --build both
python3 reverse/scripts/mutation_audit.py --build sdk --target reporter_stores --dummy-suite
python3 reverse/scripts/expand_corpus_coverage.py --check
python3 reverse/scripts/run_vm_fingerprint_diff.py
python3 reverse/scripts/plan_rust_evidence_bindings.py --write-claims
python3 reverse/scripts/check_evidence_links.py
```

- `verify_smt_equivalence.py` needs only `z3-solver` (and never needs either `.exe` unless
  `--with-binaries` byte-checks the modeled instruction spans). It exits `0` only when every
  proposition is `unsat` and every negative control is `sat`. `--fault val8_base` is an intentional
  fault-injection mode that changes the reference `0x61` base to `0x62`, finds a `sat` counterexample,
  and exits `1`.
- `audit_wine_image.py` scans the built Wine image's `docker history` command strings, a live container's
  file system (names, `.ypf` suffixes, and SHA-256 against the SDK exe, game exe, and `bn.ypf`
  blacklist), and every tar layer blob in `docker save` output; any hit exits `1` and writes a JSON
  report only under `reverse/.work/results/`.
- `independent_recompute.py` is standard-library-only and imports neither Unicorn harnesses nor
  `bootstrap.py`; `--out` writes the full per-keyword result JSON (default
  `reverse/.work/results/independent_recompute.json`) and `--write-claims` refreshes
  `reverse/claims/recompute_summary.json`.
- `mutation_audit.py` mutates only a memory copy of the PE image at `capstone`-decoded instruction
  boundaries (`jcc_flip`, immediate `imm_xor1`/`imm_plus1`, displacement `disp_plus1`/`disp_minus1`,
  and store `store_skip` hooks / `int3` / operand-byte flips, reported separately). Each mutant runs
  in a fresh Unicorn instance with instruction-count caps and timeout classification. Default and
  `--write-claims` write only `.work/mutation/` and (with `--write-claims`)
  `reverse/claims/mutation_summary.json`. `--dummy-suite` runs a deliberately assertion-free dummy
  suite, which must produce a low kill rate and exit non-zero. The committed summary records
  `mutation_mutants_total` = 1750 mutants across both builds with `mutation_assertion_kill_bps` = 10000
  (every non-equivalent mutant killed by a probe assertion; 32 mutants per build are classified
  equivalent with per-EIP justifications in the claims file). The pre-augmentation probe suites on the
  same mutants achieved only `mutation_baseline_pure_assertion_kill_bps` = 5813 (58.13% pure assertion
  kill) and `mutation_baseline_total_detection_bps` = 5884 (58.84% detection including loop-bounds,
  with 694 non-equivalent survivors), and augmentation raised non-equivalent survivors from 694 to 0. The
  full per-target baseline-vs-augmented table and representative kills are in
  [`§15.6.2`](06-semantics-and-boundaries.md#1562-scriptpos-ctx-serializer-pair-taskinfo-write-task-read-and-exact-gosub-depth-bounds-s-u-c).
  Each mutant records `mutation_id`, `build`, `function`, `operator`, `eip`, `original_bytes_hex`,
  `mutated_bytes_hex`, and classification in `.work/mutation/mutation_results_{sdk,game}.jsonl`.
  `--sdk-exe`/`--game-exe` pass explicit PE paths (default `paths.py` resolution); `--budget` sets the
  per-mutant wall-time budget in seconds.
- `expand_corpus_coverage.py` defaults to writing `reverse/.work/results/`; it writes
  `reverse/evidence/corpus_coverage_expansion.json` only when `--write-evidence` is explicitly passed,
  and `--check` compares read-only against the committed file. `run_vm_fingerprint_diff.py` writes
  per-step traces only under `reverse/.work/results/`.
- `check_evidence_links.py` and `plan_rust_evidence_bindings.py` audit `crates/` read-only. When
  `ALLOW_CRATES_CHANGES` is false (default), `crates/` and `Cargo.toml` are never modified; unified-diff
  previews go only to `reverse/.work/rust_binding_preview/`.

#### Scope of Wine evidence and verification boundaries

- Wine is a clean-room open-source implementation of the Windows API, **not** Microsoft Windows. A Wine
  trace proves what these exact machine-code paths do on Wine 9.0's `user32`, `kernel32`, `gdi32`,
  and x87/CPU environment (itself running inside a Linux VM and, on Apple Silicon, possibly under
  Rosetta/QEMU). Combining Wine traces with exact static instruction pairing supports inference about
  Microsoft Windows for pure CPU/instruction and API-contract behavior, but Wine-specific behavior
  (modal dialog resource quirks, D3D/audio/media initialization, CRT corner cases) must be labeled
  **observed on Wine, not observed on Microsoft Windows**.
- Bulk W1/W2 cases stub `DialogBoxParamA` and `ShowCursor` at the IAT only. The unstubbed real
  `DialogBoxParamA` path is verified separately in `real_wine_dialogboxparama_sdk` and
  `real_wine_dialogboxparama_game` by driving the dialog's native `WM_COMMAND 0x40a` close command; an
  unassisted modal dialog on headless Xvfb blocks until timeout.
- Whole-exe startup under Wine stops at in-engine modal error dialogs (game error `100230` from
  `0x4232de`, SDK diagnostic `901030` from `0x454f33`) before verified first-screen gameplay VM
  execution. This boundary is reported as measured and is not counted as a full-game pass.
- SMT proofs cover only integer/bit-vector formulas and exact `double` bit patterns listed in
  `claims/smt_summary.json`; they do not prove x87 80-bit extended-stack floating-point semantics.
- Independent cold-context blind reviews (`claims/blind_review_reconciliation.json`) used separate
  subagent contexts restricted from reading the documentation or existing evidence/harness scripts,
  given only the PE paths, `common.new_uc()`, function addresses, and neutral questions, and running
  their own Unicorn probes before answering. At execution time the configured default subagent model
  alias and DeepSeek review alias were unavailable in the local harness configuration, so the three
  cold-context reviewers ran on `kimi-code/k3-256k` subagents; their context isolation (no document
  text or expected answers supplied) was enforced by prompt and their scripts were written
  independently under `/tmp/blind_*`.
