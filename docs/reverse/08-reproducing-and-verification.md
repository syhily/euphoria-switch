# 08 — Reproducing and Verification

YU-RIS 0.474 (`yu-ris.exe` 2012 SDK build and `euphoriaHD.exe` 2014 game build) reverse-engineering
reference — section §17 of the complete reference: environment setup, archive extraction, document
verification, Wine-in-Docker cross-oracle runs, Z3 SMT proofs, mutation testing, and evidence policy.

- **Index and full section directory:** [`docs/RE-EUPHORIA.md`](../RE-EUPHORIA.md)
- **This volume:** `08-reproducing-and-verification.md` (`§17.1`–`§17.10`)
- **Grades and binary artifacts:** [`§0.1`](01-binaries-and-layout.md#01-evidence-grades-and-discipline)
  and [`§0.2`](01-binaries-and-layout.md#02-binary-and-schema-artifacts-s) in `01-binaries-and-layout.md`

---

## 17. Reproducing and verification [S, U, C, P]

This volume is the single authoritative reproduction guide for the reverse-engineering reference in
[`docs/RE-EUPHORIA.md`](../RE-EUPHORIA.md) and the subsystem volumes under `docs/reverse/`. Quick
commands, full procedures, cross-oracle rules, and evidence safety policy all live here.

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
env -i PATH=/usr/bin:/bin HOME=/tmp /usr/bin/python3 reverse/scripts/verify_doc_claims.py --fast
```

Checks (printing `[FAIL] <file>:<line> <check_id>: ...` on each failure and exiting `1` on any failure):
binary SHA-256 and timestamp constants declared in `§0.2` against `paths.py`; `§3.1` all 104 rows
against `reverse/commands/TABLE-B-SDK.txt`, `TABLE-B-GAME.txt`, `YSC-GAME-0474.txt`, and
`sdk_game_map.json`; `identical_cases` / `compared_cases` / `differing_leaves` claims against nearby
`reverse/evidence/*_game_diff.json`; corpus counts against `corpus_coverage_audit.json`; script
registration in `reverse/README.md` (every listed `.py` exists, every `run_*.py` is listed);
`reverse/SHA256SUMS` hashes plus completeness over all `scripts/*.py` and `claims/*.json`; frozen
80 original `§0`–`§15` titles/grades (`claims/original_sections.json`) and section uniqueness/grade
hierarchy; all relative links and `#anchor` slugs in `RE-EUPHORIA.md` and `docs/reverse/*.md` (every
`reverse/` TOC link in `RE-EUPHORIA.md` must contain `#`); every `python3 reverse/scripts/*.py` command
and flag written in this volume; Wine asset existence (`Dockerfile`, `smoke.c`, C sources, scripts)
and absence of deprecated external temp root paths in reference prose; probe-hygiene source scan (no unallowlisted all-zero
target prefills); internal consistency of every committed `claims/*.json` summary and agreement of
document markers with those summaries; and — when `reverse/.work/extracted/ysbin` is populated — the
stdlib-only independent recompute (`independent_recompute.py`). When extracted data is absent,
`--fast` prints `corpus recompute: skipped (run bootstrap.py to enable)` instead of claiming to have
run it.

Additional explicit modes that extend the checks (not enabled by `--fast` unless passed):

```sh
python3 reverse/scripts/verify_doc_claims.py --recompute-corpus
python3 reverse/scripts/verify_doc_claims.py --with-smt
python3 reverse/scripts/verify_doc_claims.py --with-wine
```

`--recompute-corpus` runs `independent_recompute.py` and compares its live `build_claims_summary` with
committed `claims/recompute_summary.json` (fails if `bootstrap.py` has not populated `ysbin`).
`--with-smt` runs `verify_smt_equivalence.py` with `sys.executable` and verifies all propositions in
`claims/smt_summary.json` are `unsat` with `sat` negative controls. `--with-wine` runs the Wine Docker
suite (or `run_wine_suite.py --write-claims` when already inside the container) and requires
`mismatched_fields = 0` and `all_nonzero_completed = true`.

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
`capstone` as aligned instruction starts in both PEs; every `0x...` / decimal error-code pair checked
arithmetically and (when `yse.ybn` is extracted) for membership in the 121 `yse.ybn` codes; `§16.1`
`1.28` double bytes and all 6 `fmul [0x572570]` references in game `MATH3D` (`0x441a2c`–`0x442800`),
`ysc.ybn` `LINT2` indices (`39` on `CG`, `20` on `CGINFO`), and `TASK` `opcode` `78` in `yst00017.ybn`
`pc=440`.

**Mode C — Unicorn replay (`--with-unicorn`, needs both exes):**

```sh
python3 reverse/scripts/verify_doc_claims.py --with-unicorn --sdk-exe /path/to/yu-ris.exe --game-exe game/euphoriaHD.exe
```

Runs `run_scriptpos_ctx_replay.py --no-output` (which also runs the 7 augmented mutation-probe suites
on both builds), `run_mm3_initial_replay.py --no-output`, and `--check` runs of
`run_flow_vectors.py`, `run_p3_eval_tags.py`, `run_flow_sequences.py`, and `run_p3_decoder_table.py`
on SDK and game.

**Read-only replay scripts (usable standalone, never write `reverse/evidence/`):**

```sh
python3 reverse/scripts/run_scriptpos_ctx_replay.py
python3 reverse/scripts/run_scriptpos_ctx_replay.py --build sdk
python3 reverse/scripts/run_scriptpos_ctx_replay.py --game
python3 reverse/scripts/run_mm3_initial_replay.py --sdk-exe /path/to/yu-ris.exe --game-exe game/euphoriaHD.exe
```

`run_scriptpos_ctx_replay.py` accepts `--build {both,sdk,game}`, `--game`, `--sdk-exe`, `--game-exe`,
`--check` (read-only), `--no-output` (skip writing the summary JSON to `reverse/.work/results/`), and
`--allow-unverified-binary`. `run_mm3_initial_replay.py` accepts the same flags.

### 17.5 Running and updating evidence suites safely

Evidence outputs are governed by `reverse/scripts/evidence_io.py`:

- **`--check` (read-only comparison):** computes the suite's result in memory and compares it through
  `evidence_io.py` (`emit_json` / `emit_text` with `check_mode_enabled`) against
  `reverse/evidence/<name>.json` (`emit_json`: JSON round-trip canonicalisation then leaf-by-leaf diff
  with `1e-12` float tolerance; `emit_text`: full text equality) — or exits `1` immediately when the
  reference file is missing. Prints `[OK] --check ...` and exits `0` on match, exits `1` on mismatch,
  and writes no file under `reverse/evidence/`.
- **Default run (no flags):** writes outputs to `reverse/.work/results/` (gitignored), never to
  `reverse/evidence/`.
- **`--write-evidence` or `--update`:** explicitly writes to `reverse/evidence/` (intentional evidence
  regeneration only; regenerate `reverse/SHA256SUMS` afterward and review `git diff`).

**The 7 migrated `evidence_io.py` suites supporting `--check`** (both SDK and game):
`run_flow_vectors.py`, `run_flow_sequences.py`, `run_p3_eval_tags.py`, `run_p3_decoder_table.py`,
`run_p0_arg_ranges.py`, `run_p2_remaining_commands.py`, and `run_let_vectors.py`.
`run_p3_decoder_table.py` needs `bootstrap.py` to have extracted `ysc.ybn` first. The read-only replay
scripts `run_scriptpos_ctx_replay.py` and `run_mm3_initial_replay.py` also support `--check`.

```sh
python3 reverse/scripts/run_flow_vectors.py --check
python3 reverse/scripts/run_flow_vectors.py --game --check
python3 reverse/scripts/run_p3_decoder_table.py --check
python3 reverse/scripts/run_p3_eval_tags.py --game --check
```

The other **64** `run_*.py` scripts (there are **71** `run_*.py` files in `reverse/scripts/`, minus the 7
`evidence_io` suites) are not part of the 7-suite `evidence_io` group, and they differ sharply in
safety — do not assume `--check` or a script name means read-only:

- **Never trust `--check` to mean read-only on unmigrated suites:**
  `python3 reverse/scripts/run_cpu_blend_grid.py --check N` uses `--check N` only to set an internal
  re-check sample count (`int(sys.argv[2])`) and then **overwrites** `cpu_blend_grid*.json` and
  `cpu_blend_grid*.tsv` directly in `reverse/evidence/` (`EVIDENCE_ROOT`) — never pass it as a read-only
  check. `run_cgact_full_filter_vectors.py` and `run_cpu_blend_mode_tables.py` use `evidence_io` and
  write directly to `EVIDENCE_ROOT` by default, writing read-only only when `--check` is passed
  (whereas `run_cgact_subregion_survey.py` and `run_row_kernel_vectors.py` use `evidence_io` and default
  to `.work/results/`). All other older unmigrated suites that reference `common.EVIDENCE_ROOT` also
  write straight into `reverse/evidence/` on every run — never run them just to read a value.
- **Scripts in the 64 that default to `.work` or explicit output paths (do not touch `evidence/` by
  default):** `run_cgact_subregion_survey.py`, `run_row_kernel_vectors.py` (both via `evidence_io`);
  `run_scriptpos_ctx_replay.py` and `run_mm3_initial_replay.py` (read-only replay, summary in
  `.work/results/` unless `--no-output`); `run_vm_fingerprint_diff.py` (reads `EVIDENCE_ROOT` reference
  vectors, writes traces and `vm_fingerprint_diff.json` to `.work/results/`, `claims/` only with
  `--write-claims`); `run_wine_suite.py` (writes under `YURIS_RE_WORK` default
  `reverse/.work/wine-work/`, `claims/` only with `--write-claims`); `run_p4_replay_oracle.py` (writes to
  `WORK_ROOT` unless `--evidence` is passed, which switches its target to `EVIDENCE_ROOT`); the VM oracle
  and task-loop harnesses (`run_vm_boot_task_loop_oracle.py`, `run_vm_timeline_oracle.py`,
  `run_vm_timeline_task_loop.py`, `run_vm_scenario_task_loop.py`, `run_vm_scenario_task_loop_oracle.py`,
  and `run_vm_scenario_prefix_oracle.py` which requires and writes only to its `--port`/`--unicorn` inputs
  and `--out`/`--flat` output paths); `run_reference_frame_validator.py` (self-test of
  `check_reference_frames.validate` using a temporary directory only — never writes to `reverse/`). Always
  inspect a script's `open`/`write_text`/`emit_*` target before running it on a clean checkout.

Cross-oracle scripts `mutation_audit.py`, `verify_smt_equivalence.py`, `independent_recompute.py`,
`audit_wine_image.py`, and `plan_rust_evidence_bindings.py` write full results under gitignored
`reverse/.work/` by default (`plan_rust_evidence_bindings.py` writes its preview test to
`--preview-dir`, default `reverse/.work/rust_binding_preview/evidence_plan_bindings.rs`, and creates that
directory even in `--check` mode — so `--check` is read-only with respect to `claims/`, `crates/`, and
`reverse/evidence/`, not with respect to `reverse/.work/`). `plan_rust_evidence_bindings.py` writes
`reverse/claims/` with `--write-claims` or `--apply`, and **only** `--apply` additionally writes
`crates/yu-gfx/tests/surface/evidence_plan_bindings.rs` and registers its `mod` line in
`crates/yu-gfx/tests/surface/main.rs`. Note that on the current checkout
`plan_rust_evidence_bindings.py --check` exits `1` (`stale`): `5a141520` added the
`exact_compose_wgsl_parses_and_validates` consumer of `cpu_blend_mode_tables` in
`crates/yu-render/tests/wgpu/engine_row_wgsl.rs` after the committed
`claims/rust_test_binding_plan.json` was generated, so the plan item's consumer/test lists and
`engine_row_wgsl.rs` hash differ from the committed snapshot even though the summary counts
(`191`, `123`, `68`, `7`, `0` hand-copied/no-consumer) are unchanged (CI's `--fast` and `check_evidence_links.py`
do not run `plan_rust_evidence_bindings.py --check`). Run `--apply` only when intentionally regenerating
claims and the generated test file, then update `reverse/SHA256SUMS`.
`expand_corpus_coverage.py` writes a new evidence file only with explicit `--write-evidence`.
Among the newer evidence generators, `run_cgact_subregion_survey.py` writes to `.work/results/` by default
and to `reverse/evidence/` only with `--write-evidence` (`--check` is read-only on `reverse/evidence/`);
`run_cgact_full_filter_vectors.py` writes to `reverse/evidence/` by default (`--check` read-only, `--game`
selects build); `run_cpu_blend_mode_tables.py` writes `cpu_blend_mode_tables.{bin,json}` by default unless
`--check` is given (`--write-evidence` forces write); `run_row_kernel_vectors.py` writes
`row_kernel_vectors[_game].json` via `emit_text` (so by default to `.work/results/` unless `--write-evidence`
or `--update` is passed, and `--game` selects the game build).

### 17.6 What runs in pre-commit and public CI

Repository `.pre-commit-config.yaml` runs:

- **`markdownlint`** (`markdownlint-cli2` hook `DavidAnson/markdownlint-cli2` v0.25.0, with root
  `.markdownlint-cli2.yaml`): checks Markdown files passed by pre-commit. Never run markdownlint
  with `--all-files` in this repository; `docs/translate/` must not be linted or edited by this
  verification layer.
- **`reverse-doc-consistency`** (local hook):
  `entry: python3 reverse/scripts/verify_doc_claims.py --fast`, `language: system`,
  `pass_filenames: false`. Its `files` regex covers `docs/RE-EUPHORIA.md`, `docs/reverse/.*\.md`,
  `reverse/README.md`, `reverse/SHA256SUMS`, `reverse/local.example.json`, `reverse/claims/.*\.json`,
  `reverse/scripts/.*\.py`, and `reverse/commands/.*` — never `docs/translate/`. It uses only Python
  standard library (compatible with Python 3.9 `/usr/bin/python3` under `env -i`), so pre-commit
  passes without a venv and without the two `.exe` files.
- Existing hooks (`translation-contracts`, `rustfmt`, `rust-use-blank-line`, `clippy`) are preserved.
  They report `Skipped` for commits touching only Python/Markdown/JSON. Commits run with GPG signing
  and pre-commit enabled (never `--no-verify`).

Public GitHub Actions (`.github/workflows/reverse-doc-checks.yml`):

- **`public-checks`** runs on push/PR touching reverse docs, claims, or scripts: `/usr/bin/python3` and
  `python3` `--fast` with no third-party packages, `sha256sum -c reverse/SHA256SUMS`,
  `requirements-verify.txt` install, `verify_smt_equivalence.py` (no `.exe` needed), and
  `markdownlint-cli2` on explicit reverse doc paths only (`docs/translate/**` never matched).
- **`wine-unicorn-binary`** is gated by
  `if: ${{ github.event_name == 'workflow_dispatch' && vars.REVERSE_BINARY_RUNNER == 'true' }}`
  on self-hosted runner label `wine-reverse`, so GitHub-hosted public runners never seek copyrighted
  executables. Public CI uploads no trace text or game assets.

### 17.7 Known external boundaries

Not every historical reverse-engineering input lives inside the two `.exe` files or `game/pac/bn.ypf`:

- **The two executables (`yu-ris.exe`, `euphoriaHD.exe`):** required for `--with-binaries`,
  `--with-unicorn`, Wine runs, and mutation testing; supplied per `§17.2` and SHA-256 checked.
- **Game data `bn.ypf`:** required for extracting `ysc.ybn` / `yse.ybn` / `yst_list.ybn` / script bodies
  via `bootstrap.py` (and therefore for `independent_recompute.py` and `--recompute-corpus`). It lives
  in gitignored `game/pac/bn.ypf`.
- **`YSCom.ycd` (SDK converter input, `YSCD` v474, 26,752 B):** not in the game data archive and not
  read by `yu-ris.exe` at runtime (`yu-ris.exe` reads `ysc.ybn` `YSCM`). Optional for `§3.2` static
  `YSCD` ↔ `ysc.ybn` comparison; not a flag of `bootstrap.py`.
- **SDK Japanese HTML manual (`マニュアル/YU-RIS/html/`):** external SDK file tree, optional and
  non-blocking. `§12` (`[M]`) inlines Japanese quotes and exact page paths. If available, pass
  `python3 reverse/scripts/bootstrap.py --manual-dir /path/to/html` (or set `YURIS_MANUAL_DIR`) to
  confirm presence; manual claims never override `[S]`/`[U]` machine-code evidence.
- **Windows GDI glyph pixels and movie oracles:** `§0.1` and `§15.7` boundaries — Unicorn stubs GDI
  object calls and does not rasterize real Windows fonts; `common.new_uc()` sets FPCW `0x027F`.
- **`check_doc_refs.py` Rust path and symbol reference check:** earlier revisions of `01`, `03`, `05`,
  `06`, and `08` cited renamed test files (formerly named with a `_tests.rs` suffix for frame skip,
  snapshot index, reachability, emergency, matrix, extent, transition2, and blend transition) and a
  non-existent `helpers/math3d.rs` path; those citations have been corrected to the current files
  (`crates/yu-engine/tests/engine/frame_skip.rs`, `crates/yu-gfx/tests/state/snapshot_index.rs`,
  `crates/yu-render/tests/soft/imageop/{matrix,extent,blend_transition,transition2,reachability}.rs`,
  `crates/yu-devtools/tests/normal_runtime_parity/emergency.rs`, and
  `crates/yu-vm/src/vm/handlers/media_info/math3d.rs`), and `math3d_project` now points to
  `media_info/math3d.rs`. Historical non-existent filenames are intentionally kept in plain text (not
  backticked `` `*.rs` `` spans) here because `check_doc_refs.py` treats every backticked filename with
  an extension in its file regex as a live file lookup. Current caveats of `check_doc_refs.py`
  (`reverse/scripts/check_doc_refs.py`):
  - It is **not** run by pre-commit or `verify_doc_claims.py` (`reverse/SHA256SUMS` tracks its hash, but
    `--fast` does not invoke it). When `import pefile` fails (no `pefile` installed), `check_documents` raises
    `UnboundLocalError: local variable 'work_root' referenced before assignment` because
    `from paths import ... work_root ...` sits inside the `try` block that failed while
    `work = work_root()` runs after the `except`.
  - Each unique filename and symbol spawns `find`/`grep` subprocesses, so full runs are slow.
  - Without `--strict-paths` it falls back to basename search (`find <basename>`), so any `.rs` path
    string containing `/` that does not exist verbatim under the repo root, `reverse/`, `docs/`,
    `crates/`, or `switch/` still fails unless its basename exists elsewhere; `--strict-paths` checks
    exact `.rs` repo-relative paths (no `/` basenames fail strict mode) and `yu_*::...` symbols via
    `strict_rust_symbol_ok` (which looks in `<pkg>/src/<mods>.rs`, `<pkg>/src/<mods>/mod.rs`, or
    `<pkg>/src/lib.rs` for the leaf identifier — it does not follow `#[path]` re-export chains across
    crates). Top-level `docs/*.md` without `--reverse` also scans `BUILD.md`, `GOAL-2.0.md`, etc. (the
    removed `docs/REFACTOR-2.0.md` no longer exists in the repository).
- **Cross-oracle method boundaries:** Wine is not Microsoft Windows, whole-exe startup in bare Wine
  stops at in-engine error dialogs rather than first screen, and SMT proves integer/bit-vector models
  rather than x87 80-bit stack semantics — full details in `§17.10`.

### 17.8 Wine in Docker (W1, W2, real DialogBoxParamA, and image audit) [S, U]

On macOS, the **only** sanctioned environment for executing the two 32-bit Windows executables is Wine
inside a Linux Docker container (`linux/amd64` by default), launched through
`reverse/wine/run-in-docker.sh`. Never install or run Wine, CrossOver, Parallels, or VMware on the
macOS host for verification, and never use a macOS-native `wine` result as acceptance.

```sh
bash reverse/wine/run-in-docker.sh \
  --sdk-exe /path/to/yu-ris.exe \
  --game-exe /path/to/euphoriaHD.exe \
  --game-data game \
  --task all --write-claims

bash reverse/wine/run-in-docker.sh --no-build \
  --sdk-exe /path/to/yu-ris.exe \
  --game-exe /path/to/euphoriaHD.exe \
  --task verify
```

`reverse/wine/run-in-docker.sh` options:

| Option | Default / behavior |
| --- | --- |
| `--sdk-exe PATH` | SDK exe (`$YURIS_SDK_EXE` or `reverse/local.json` `sdk_exe` fallback) |
| `--game-exe PATH` | Game exe (`$YURIS_GAME_EXE` or `game/euphoriaHD.exe`) |
| `--game-data PATH` | Game data directory containing `pac/bn.ypf` (default `game/`) |
| `--platform` | `linux/amd64` |
| `--task` | `all` / `w1-w2-suite` (Wine W1/W2 suite + startup observation), `verify` (bootstrap + `verify_doc_claims.py` default/`--with-binaries`/`--with-unicorn` + SMT + replays + 4 dual-build `--check` suites), `smt`, `fast` (`/usr/bin/python3` `--fast`) |
| `--image NAME` | `yuris-re-wine:24.04` |
| `--apt-mirror URL` | `http://mirrors.ustc.edu.cn/ubuntu` (pass `http://archive.ubuntu.com/ubuntu` for Ubuntu's default archive) |
| `--no-build` | Reuse existing local image (skip `docker build`) |
| `--keep-stage` | Keep host staging directory for debugging |
| `--skip-boot-smoke` | Skip the whole-exe startup observation in the `all` task |
| `--write-claims` | Copy deterministic `wine_trace_summary.json` back into `reverse/claims/` on host |

**Copyright and container isolation rules:**

- The Docker build context is a fresh temporary staging directory containing only `reverse/wine/`
  sources (`Dockerfile`, `smoke.c`, `build-runner.sh`, `run-in-docker.sh`, `src/`) and
  `reverse/scripts/requirements-verify.txt`. `run-in-docker.sh` aborts before `docker build` if that
  context contains any `.exe`, `.dll`, `.ypf`, or `.ybn` file. Never run `docker build` with the
  repository root or `game/` as context.
- `reverse/wine/Dockerfile` pins `ubuntu:24.04@sha256:b70dd3c4c01054b2d52f59986b17a9b070612a0a8eee1bc8a8dde885bd120e18`,
  enables `i386` multiarch, and installs `wine` + `wine32:i386` + `wine64` + `libwine:i386` (Ubuntu
  multiarch Wine 9.0 verified to execute 32-bit PEs in a pure 32-bit `WINEARCH=win32` prefix using
  `WINELOADER=/usr/lib/wine/wine` and `WINESERVER=/usr/lib/wine/wineserver32`), `xvfb`, `xauth`,
  Mesa `llvmpipe` libraries, `gcc-mingw-w64-i686`, `gcc`, `make`, `binutils`, and Python
  (`python3-venv`, `python3-pip`). Its `/opt/venv` installs `requirements-verify.txt`
  (`unicorn==2.1.4`, `capstone==5.0.9`, `pefile==2024.8.26`, `z3-solver==4.13.4.0`), and `PATH` puts
  `/opt/venv/bin` first.
- Build-time 32-bit PE smoke gate: `reverse/wine/smoke.c` (`fputs("SMOKE_OK", stdout)` and
  `return 42;`) is compiled with `i686-w64-mingw32-gcc` and run under `xvfb-run` + Wine on a fresh
  `WINEPREFIX`; `docker build` fails unless stdout is exactly `SMOKE_OK` and exit code is `42`.
  **`smoke.c` source is kept in Git and required** — only the compiled `.exe` binaries are forbidden;
  `Dockerfile` deletes `/opt/build/smoke32.exe` and `/opt/build/smoke.c` from the image layer after
  the gate passes.
- Code staging for `/work` is a clean copy without `.git` and without pre-existing `reverse/.work`,
  and `run-in-docker.sh` strips any `.exe`/`.dll`/`.ypf`/`.ybn` from that staging before mounting.
  Copyrighted inputs are injected **only** via read-only `docker run` bind mounts:
  `-v <sdk>:/inputs/sdk.exe:ro`, `-v <game>:/inputs/game_exe.exe:ro`,
  `-v <game_data>:/inputs/game_data:ro`. Container environment sets `YURIS_SDK_EXE=/inputs/sdk.exe`,
  `YURIS_GAME_EXE=/inputs/game_exe.exe`, `YURIS_GAME_DATA=/inputs/game_data`, `YURIS_RE_WORK` into
  `/work/work_repo/reverse/.work/wine-work`, `WINEPREFIX` into that work directory, `WINEARCH=win32`,
  `WINELOADER`, and `WINESERVER`.
- Helper binaries compiled by `reverse/wine/build-runner.sh` inside the container (`wine_launcher.exe`,
  `wine_worker.dll`, `smoke32.exe`) live only under `.work` inside the container or host `.work`
  (`reverse/.work/wine-bin/`, gitignored). They are never committed. Docker outputs copied back to
  `reverse/.work/wine-results/` exclude prefixes and extracted game data.
- Zero-copyright image audit: `python3 reverse/scripts/audit_wine_image.py` checks `docker history`
  text, a live container filesystem scan (names, `.ypf` suffixes, SHA-256 blacklist of SDK exe, game
  exe, and `bn.ypf`), and every tar layer blob from `docker save`. Any hit exits `1`; results go to
  `reverse/.work/results/wine_image_copyright_audit.json`, with deterministic summary in
  `claims/wine_image_audit.json`.

**CPU execution class labels (`execution_class`):** each Wine summary records `macos_arch` (host
`uname -m`), `container_uname_m`, `rosetta_detected` (`/run/rosetta` or `/proc/sys/abi/rosetta`),
`qemu_detected` (process maps), `docker_backend`, `wine_version`, and `wine_build_arch` (`win32`):

- `wine-x86-on-intel-vm`: Intel macOS (`x86_64` host) running an `x86_64` Linux VM (Docker Desktop /
  OrbStack / Colima) where Wine executes x86 instructions directly on the VM's x86 CPU. It is native
  x86 machine-code execution inside a Linux VM, **not** bare-metal Windows and **not** macOS.
- `wine-x86-via-rosetta`: Apple Silicon (`arm64` host) container with x86 code translated by Rosetta.
- `wine-x86-via-qemu`: Apple Silicon container with x86 code translated by QEMU. Neither Rosetta nor
  QEMU labels may be described as bare-metal native Intel execution.

**W1 (native caller with suspended game main thread) vs W2 (debugger + hardware execution breakpoints):**

- W1 (`launcher --mode w1`) calls `CreateProcessA(..., CREATE_SUSPENDED)` and **never resumes the
  game's main thread** (game `WinMain` initialization never runs, avoiding startup dialogs and CRT
  state races). Wine's loader maps the PE at its preferred base (`0x00400000`; both PEs have
  `BASERELOC` size 0 and must load at their linked image base) and resolves IAT imports against Wine's
  real DLL exports. The worker DLL is loaded on a separate thread via `CreateRemoteThread(LoadLibraryA)`,
  then calls target functions with exact disassembly calling conventions (`src/abi.S`: loads
  `eax`/`edx`/`ecx` and stack arguments, sets FPCW `0x027F` before each call, saves `eax`/`edx`/`ecx`,
  `stack_delta`, `st0`, and post-call FPCW; restores caller FPCW). VEH + `setjmp`/`longjmp` captures
  per-case `0xC0000005` faults (EIP, fault address, FPCW, registers) without losing the batch. Only
  two IAT slots are replaced (no `.text` byte is patched): `DialogBoxParamA` (`0x56d334` SDK /
  `0x57033c` game, stdcall `ret 0x14`) and `ShowCursor` (`0x56d314` / `0x57031c`, stdcall `ret 4`),
  both returning `1` and incrementing counters at `0x10f00000`. Unicorn (`wine_unicorn_oracle.py`)
  runs identical memory patches and IAT stub return/cleanup conventions with FPCW `0x027F` and a
  non-`fs:` NULL-page (`< 0x1000`) read guard so harness page-0 mappings cannot mask NULL dereferences.
  Unhandled case exceptions are reported by `compare_wine_unicorn.py`, which exits non-zero on any
  mismatched field, missing/empty Wine trace, or `completed_cases == 0`.
- W2 (`launcher --mode w2`) uses `CreateProcessA(DEBUG_ONLY_THIS_PROCESS)` and `DR0`–`DR3` hardware
  execution breakpoints (`Dr7 = 0x55`) armed on every debuggee thread, sets `EFLAGS.RF` (`0x10000`)
  after each hit to prevent infinite re-triggering, logs `ret` and stack arguments via
  `ReadProcessMemory`, and forwards non-breakpoint exceptions to the target's SEH/VEH
  (`DBG_EXCEPTION_NOT_HANDLED`). It writes **zero** `.text` code bytes into the target.
  `launcher --mode observe` (used for whole-exe startup observation) uses the same hardware
  breakpoints and periodic window-class/control snapshots without injecting any DLL or patching any
  target byte.

### 17.9 SMT proofs, mutation audit, independent oracle, coverage, and binding audits [S, U]

Install `reverse/scripts/requirements-verify.txt` in a host venv (or run inside the Wine container,
where `/opt/venv` is already active) to run these tools:

```sh
python3 -m pip install -r reverse/scripts/requirements-verify.txt
python3 reverse/scripts/verify_smt_equivalence.py
python3 reverse/scripts/verify_smt_equivalence.py --with-binaries --sdk-exe /path/to/yu-ris.exe
python3 reverse/scripts/independent_recompute.py
python3 reverse/scripts/audit_wine_image.py
python3 reverse/scripts/mutation_audit.py --build both
python3 reverse/scripts/run_vm_fingerprint_diff.py
python3 reverse/scripts/check_evidence_links.py
```

The commands above all keep generated outputs under `reverse/.work/` and do not modify
`reverse/evidence/` (nor `reverse/claims/` without `--write-claims`), though `audit_wine_image.py` needs
Docker/Wine access and `mutation_audit.py` is long-running. Other tools in this section write to
`reverse/claims/` or execute Unicorn evidence runs and must be run deliberately:

- `python3 reverse/scripts/expand_corpus_coverage.py --check`: despite the flag, `expand_corpus_coverage.py`
  parses `args.check` into `argparse` but never reads `args.check` — its `emit_json` call only sees
  `--check` via `sys.argv`, so it **does** run `emit_json` in check mode (comparing against
  `corpus_coverage_expansion.json` read-only) **after** running the full Unicorn pair execution for both
  builds (and writes the intermediate selection plan into `reverse/.work/results/`). Running it without
  `--check` or `--write-evidence` also writes `corpus_coverage_expansion.json` only to
  `.work/results/` via `emit_json`.
- `python3 reverse/scripts/plan_rust_evidence_bindings.py --write-claims` (or `--apply`): refreshes
  `claims/evidence_links_audit.json` and `claims/rust_test_binding_plan.json` (`--apply` also regenerates
  `evidence_plan_bindings.rs` and its `mod` registration). After any of those flags, regenerate
  `reverse/SHA256SUMS` and run `verify_doc_claims.py --fast`. For a read-only check of
  `check_evidence_links.py` without touching `claims/`, run
  `python3 reverse/scripts/check_evidence_links.py` (no `--write-claims`).

**Z3 SMT equivalence proofs (`verify_smt_equivalence.py`):**

- Needs `z3-solver` and `capstone`; no `.exe` is needed unless `--with-binaries` is passed to byte-check
  the modeled instruction spans against the PEs. Writes full results to
  `reverse/.work/results/smt_summary.json` by default and `reverse/claims/smt_summary.json` only with
  `--write-claims`.
- Covers `scriptpos` `val8`/`u32`/`u16` decoders (exact 8-bit/character-domain models vs closed forms,
  plus Python enumeration of all 65,536 `val8` inputs), `LOOP` `counter`/`limit` `cdq` sign-extension
  roundtrip (with concrete non-sign-extended counterexample), `GOSUB` `pre_D` depth uniqueness and the
  four slot effective-address formulas, Normal opaque blend scalar head, tag `94` XOR, and IEEE-754
  `1.28` bit patterns — see the proposition list in `§15.6.2` and `claims/smt_summary.json`.
- Exits `0` only when every proposition is `unsat` and every negative control is `sat`.
  `--only <substring>` runs a subset; `--fault val8_base` deliberately changes the reference `0x61`
  base to `0x62`, finds a `sat` counterexample (`main_check_counterexample_model`), and exits `1`.

**Independent recomputation Oracle (`independent_recompute.py`):**

- Standard-library-only re-implementation of `YSCM`, `YSTB` (four sections each restarting XOR key
  `78 1b 73 30` at key byte 0), and `YSTL` (`New20`) plus pure Python reference formulas; imports no
  Unicorn harness, `bootstrap.py`, or `audit_corpus_coverage.py`.
- Checks `ysc`/`yse`/`yst_list` and 588 script bodies (182,233 commands, 454,106 windows, `CGACT`
  keyword counts/sets, `CG` keyword counts and 80 `A`-without-`FILE`/`RID` sites, `LINT2` = 4,
  `es_config` 1,633 commands / 12 literal `CG`, and 62 `es.BT.END.SET` GOSUB label string references
  under exact-basename label match), runs 16 kernel formula models over 4,402 vectors on both builds,
  and performs 113 three-way checks (doc value, `corpus_coverage_audit.json` value, recomputed value)
  with 0 mismatches. `--out` writes the full JSON to `.work/results/` by default; `--write-claims`
  refreshes `claims/recompute_summary.json`.

**Mutation audit (`mutation_audit.py` and `mutation_probes.py`):**

- Generates byte-level mutants only at `capstone`-verified instruction boundaries from function
  entries of in-memory PE copies: Jcc flips, `disp` `±1`, immediate `xor 1`/`+1`, store skipping hooks,
  `const0`/`const1` store-value hooks, `int3`, and ModRM flips. `baseline` (pre-augmentation) and
  `augmented` probe suites live in `mutation_probes.py` and also run through
  `run_scriptpos_ctx_replay.py` (`run_augmented_probes`).
- Runs each mutant in a fresh Unicorn instance with instruction-count cap `count = 2,000,000` and
  per-mutant wall budget (`--budget`, default 10 s). Classification separates `killed_assertion`,
  `killed_loop_bound`, `killed_crash`, `killed_env`, `timeout`, `survived`, and proven equivalents;
  it runs both `baseline` and `augmented` suites on the same mutant set so pre-/post-augmentation
  kill rates are reported from real runs. Committed totals: `mutation_mutants_total` = 1750,
  `mutation_assertion_kill_bps` = 10000 (pure assertion also 10000), baseline
  `mutation_baseline_pure_assertion_kill_bps` = 5813 and `mutation_baseline_total_detection_bps` =
  5884 (non-equivalent survivors 694 → 0). Per-target tables and examples are in `§15.6.2`.
- Flags: `--build {sdk,game,both}`, `--target`, `--sdk-exe`, `--game-exe`, `--out` (default
  `.work/mutation/`), `--workers`, `--limit`, `--budget`, `--kill-bps-floor` (default 9500),
  `--skip-baseline-mutants`, `--write-claims` (writes `claims/mutation_summary.json`), and
  `--dummy-suite` (assertion-free dummy suite must yield heavy `survived` and exit non-zero).
  Exit codes: `0` pass, `2` unmutated baseline failure, `3` threshold/survivor failure, `4` dummy
  suite showed survivors.

**Dynamic corpus coverage, VM fingerprints, and Rust binding audits:**

- `expand_corpus_coverage.py` executes 40 extra `(command, keyword_set)` pairs via the real decoder
  on both builds: 37 clean (`executed` raised in the expansion metric from 212 to
  `expanded_executed_pairs` = 249, `expanded_new_pairs` = 37), 3 `VARACT` pairs with engine error
  `108010` (excluded from clean count), 1 `TASKINFO` external-dependency fault. Writes
  `reverse/evidence/corpus_coverage_expansion.json` only with `--write-evidence`; `--check` is
  read-only. That JSON is now directly consumed and verified by Rust VM tests in
  `crates/yu-vm/tests/vm/corpus_expansion.rs` (not listed in `SKIP_EVIDENCE`), so `check_evidence_links.py`
  reports `no-consumer` = `0` for all evidence files including this one.
- `run_vm_fingerprint_diff.py` traces 5 multi-instruction/multi-frame scenarios on SDK and game in
  separate subprocesses (per-handler `pc`, `script_id`, depths, `pc`/`script`, return byte, stop byte,
  variable-store SHA-256), compares against committed `vm_task_loop_vectors` evidence and Wine
  W1/W2 cross-checks (including `uc_task_loop.step_frame`'s reporter-stub zeroing of the stop byte
  explained in `§4`/`§16.2`), and writes traces only to `.work/results/`.
- `check_evidence_links.py` (supports `--json-out`, `--write-claims`, `--exit-zero-audit`; exits `1` by
  default when `no-consumer > 0` or `hand-copied > 0`) and `plan_rust_evidence_bindings.py` audit
  `reverse/evidence/` consumers in `crates/`. `plan_rust_evidence_bindings.py` options:
  - `--write-claims`: writes `claims/evidence_links_audit.json` and `claims/rust_test_binding_plan.json`.
  - `--apply`: writes the generated golden assertions into
    `crates/yu-gfx/tests/surface/evidence_plan_bindings.rs` (and registers `mod evidence_plan_bindings;`
    in `crates/yu-gfx/tests/surface/main.rs`), and also refreshes the two claims files. Without `--apply`,
    the generated test source is written only to `--preview-dir` (default
    `reverse/.work/rust_binding_preview/evidence_plan_bindings.rs`), leaving `crates/` untouched.
  - `--check`: read-only check that the claims files and `evidence_plan_bindings.rs` match freshly
    generated content (exit `0` on match, `1` on stale output).
  - Current measured audit result (`claims/evidence_links_audit.json`): **191** evidence files,
    **191** read by Rust (`read_by_rust_count = 191`), `no-consumer` = **0**, `hand-copied` = **0**,
    `SKIP_EVIDENCE` untouched (13 skip-listed entries), and `check_evidence_links.py` exits **`0`**.
    `claims/rust_test_binding_plan.json` has `total_evidence = 191` (`engine_bound_count = 123`,
    `cross_file_only_count = 68`, `unbound_count = 0`, `high = 123`, `medium = 68`, `low = 0`,
    `unmatched = 0`), `generated_test_functions = 7` generated Rust test functions in
    `evidence_plan_bindings.rs` (all passing under `cargo test -p yu-gfx --test surface`), and
    `hand_copied_debt_count = 0` (`hand_copied_total` is a historical schema field equal to the total
    audited evidence-stem count `191` and is cross-checked against `len(items)` by `verify_doc_claims.py`,
    whereas the real hand-copied debt is `hand_copied_debt_count` and `evidence_links_audit.json`'s
    `hand_copied_count`, both `0`).

### 17.10 Cross-oracle verification boundaries and unverified items [S, U]

- **Wine ≠ Microsoft Windows:** Wine is a clean-room open-source Windows API implementation running
  inside a Linux VM (and possibly under Rosetta/QEMU on Apple Silicon). Wine traces prove behavior of
  these exact machine-code paths on **Wine 9.0's** `user32`/`kernel32`/`gdi32` and the container CPU.
  Pure CPU/instruction and API-contract behavior combined with static instruction pairing supports
  inference about Microsoft Windows, but Wine-specific behaviors (dialog resource handling, D3D/audio/
  media init, CRT quirks) must be labeled **observed on Wine, not observed on Microsoft Windows**.
- **Modal dialogs on Xvfb:** bulk W1/W2 cases stub `DialogBoxParamA` and `ShowCursor` at the IAT only to
  avoid modal UI waits. The real unstubbed `DialogBoxParamA` path is verified in
  `real_wine_dialogboxparama_sdk` and `real_wine_dialogboxparama_game` (6 cases per build) by sending
  the dialog's native `WM_COMMAND 0x40a` close command (its `dlgproc` ignores `IDOK`/`WM_CLOSE` and
  calls `EndDialog` only for `0x40a`), yielding `eax = 0x40a` and `stop_after == flag` identically to
  Unicorn. Without any close message the real modal loop blocks until timeout.
- **Whole-exe startup in Wine (not closed to first screen):** running `euphoriaHD.exe` and `yu-ris.exe`
  end-to-end under `xvfb-run` in a Wine 9.0 `win32` prefix (with read-only symlinks to mounted game
  data files, no code patches) stops at in-engine modal error dialogs rather than verified first-screen
  gameplay VM execution: game reaches reporter 0 `0x45eef0` with code `0x18786` (`100230`, missing
  layer set) from `0x4232de` in layer-set lookup `0x423145` (after creating its main window), and SDK
  reaches reporter 3 `0x45cb9c` with code `0xdbfa6` (`901030`, internal diagnostic slot) from
  `0x454f33` in the script-list loader `0x454e08`. Both set stop byte `1` and leave a modal `IDD_YSE`
  `#32770` dialog open at 20 s (`reached_first_screen_gameplay_vm = false` in
  `claims/wine_trace_summary.json`; Wine also logs ALSA sound and common-controls manifest warnings).
  `verify_doc_claims.py --fast` checks that Wine summary scenarios have `mismatched_fields == 0` and
  `all_nonzero_completed == true` and verifies the documented scenario counts against the JSON.
- **Anti-debugging and process injection:** neither PE imports `IsDebuggerPresent`,
  `CheckRemoteDebuggerPresent`, `NtQueryInformationProcess`, `NtSetInformationThread`, or `DebugBreak`,
  nor contains those ASCII strings; W2 launches and runs both exes under `DEBUG_ONLY_THIS_PROCESS` with
  identical results to W1.
- **SMT scope:** Z3 `FloatingPoint` is IEEE-754 whereas the engine runs x87 with FPCW `0x027F` (53-bit
  significand precision on an 80-bit extended stack). Proofs in `claims/smt_summary.json` cover only
  integer/bit-vector formulas and exact `double` bit patterns, not full x87 floating-point semantics.
- **Independent cold-context blind reviews:** three reviewers ran in separate cold subagent contexts
  given only PE paths, `common.new_uc()`, function addresses, and neutral questions — forbidden to read
  docs, evidence, claims, or existing harness scripts — and wrote their own Unicorn probes under
  `/tmp/blind_*` before answering. At run time the configured default subagent model alias and DeepSeek
  review alias were not configured in the local harness, so all three cold-context reviewers ran on
  `kimi-code/k3-256k` subagents (independent context, same model family as orchestration). Results are
  reconciled item-by-item in `claims/blind_review_reconciliation.json` (17 items, `open_disagreements = 0`),
  and their findings produced the B-type failing-window `arg_int` precision and the full-`CG` body
  NULL-fault boundary documented in `§4` and `§16.2`.
