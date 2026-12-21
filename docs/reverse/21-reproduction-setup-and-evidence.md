# Methodology, Reproduction Setup, and Evidence Safety (Volume 21)

Reverse-engineering tooling method, prerequisites, supplying the two executables, bootstrap extraction,
doc-verification modes, evidence write policy, CI/pre-commit checks, and external boundaries.

← Previous: [20 — SCRIPTPOS Format & Bounds](20-scriptpos-format-and-bounds.md)  
[Index](../RE-EUPHORIA.md) · Next: [22 — Wine Cross-Oracle](22-wine-cross-oracle.md) →

## Contents

- [§14 Method and reproduction](#14-method-and-reproduction-s)
- [§17 Reproducing and verification](#17-reproducing-and-verification-s-u-c-p)
- [§17.1 Prerequisites](#171-prerequisites)
- [§17.2 Providing the two executables](#172-providing-the-two-executables)
- [§17.3 Bootstrap and automatic extraction](#173-bootstrap-and-automatic-extraction)
- [§17.4 Verifying the documentation against the engine](#174-verifying-the-documentation-against-the-engine)
- [§17.5 Running and updating evidence suites safely](#175-running-and-updating-evidence-suites-safely)
- [§17.6 What runs in pre-commit and public CI](#176-what-runs-in-pre-commit-and-public-ci)
- [§17.7 Known external boundaries](#177-known-external-boundaries)

## 14. Method and reproduction [S]

- **Tooling:** Ghidra 11.4.2 headless (`reverse/ghidra/` scripts `FuncList.java`, `DumpDecomp.java`,
  `MakeFuncs.java`, `Q.java` — see `reverse/ghidra/`), disassembly with `capstone` (use `skipdata=True` and
  exact instruction-start scanning from call/jump targets when scanning whole `.text`: plain linear
  disassembly without `skipdata` stops early on embedded data such as `0x45dbe1` and misses later instructions
  and `kw_table` references), `pefile` for PE/IAT layout, and Unicorn executing real machine code. Python
  dependencies in `reverse/scripts/requirements.txt`. `reverse/scripts/paths.py` resolves executables (CLI flags, `YURIS_SDK_EXE`/`YURIS_GAME_EXE`,
  `reverse/local.json`, default candidates with SHA-256 verification) and `reverse/.work/` paths.
- **Reproduction entry points:** environment prerequisites, executable paths and hashes, and archive extraction
  are in `§17.1`–`§17.3`; documentation-vs-engine verification modes are in `§17.4`; evidence write safety,
  CI checks, and external boundaries are in `§17.5`–`§17.7`. Use `python3 reverse/scripts/verify_doc_claims.py`
  or suite `--check` runs to verify values without writing to `reverse/evidence/`.

## 17. Reproducing and verification [S, U, C, P]

This section (`§17`) and `§14` (above) form the authoritative reproduction and verification guide for
the reverse-engineering reference in [`docs/RE-EUPHORIA.md`](../RE-EUPHORIA.md) and the volumes under
`docs/reverse/`. Setup, bootstrap, verification modes, evidence write safety, and CI/external boundaries
(`§17.1`–`§17.7`) are in this volume; Docker Wine cross-oracle execution (`§17.8`) is in
`22-wine-cross-oracle.md`; SMT proofs, mutation audit, independent recomputation, and cross-oracle
boundaries (`§17.9`–`§17.10`) are in `23-smt-mutation-and-verification-bounds.md`.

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
80 original `§0`–`§15` titles/grades (`claims/original_sections.json`), global section uniqueness,
grade hierarchy, and section-reference existence for backticked `` `§x.y` `` spans; single H1 per
volume, `Previous`/`Next`/`Index` navigation chain matching the volume order, and `Contents` covering
every numbered section on the volume; all relative links and `#anchor` slugs in `RE-EUPHORIA.md` and
`docs/reverse/*.md` (every `reverse/` TOC link in `RE-EUPHORIA.md` must contain `#`); every
`python3 reverse/scripts/*.py` command and flag written in any reference volume; Wine asset existence
(`Dockerfile`, `smoke.c`, C sources, scripts) and absence of deprecated external temp root paths in
reference prose; probe-hygiene source scan (no unallowlisted all-zero target prefills); internal
consistency of every committed `claims/*.json` summary and agreement of document markers with those
summaries; and — when `reverse/.work/extracted/ysbin` is populated — the stdlib-only independent
recompute (`independent_recompute.py`, which locates `§11` and `§3.2` across all volumes rather than
hard-coded volume filenames). When extracted data is absent, `--fast` prints
`corpus recompute: skipped (run bootstrap.py to enable)` instead of claiming to have run it.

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

Runs `run_scriptpos_ctx_replay.py --no-output` (which also runs the augmented mutation-probe suites
on both builds), `run_mm3_initial_replay.py --no-output`, and `--check` runs of `run_flow_vectors.py`
and `run_p3_eval_tags.py` on both SDK and game, plus `run_flow_sequences.py` and
`run_p3_decoder_table.py` on SDK (`--check`) and game (`--game --check`).

**Replay scripts (never write `reverse/evidence/`, write `.work/results/` by default):**

```sh
python3 reverse/scripts/run_scriptpos_ctx_replay.py
python3 reverse/scripts/run_scriptpos_ctx_replay.py --build sdk
python3 reverse/scripts/run_scriptpos_ctx_replay.py --game
python3 reverse/scripts/run_scriptpos_ctx_replay.py --no-output
python3 reverse/scripts/run_mm3_initial_replay.py --no-output --sdk-exe /path/to/yu-ris.exe --game-exe game/euphoriaHD.exe
```

`run_scriptpos_ctx_replay.py` accepts `--build {both,sdk,game}`, `--game`, `--sdk-exe`, `--game-exe`,
`--check` (compatibility flag only — does not suppress writing its summary JSON), `--no-output` (skips
writing the summary JSON to `reverse/.work/results/`), and `--allow-unverified-binary`.
`run_mm3_initial_replay.py` accepts the same flags (`--check` likewise still writes `.work/results/`
unless `--no-output` is given).

### 17.5 Running and updating evidence suites safely

Evidence outputs of migrated suites are governed by `reverse/scripts/evidence_io.py`:

- **`--check` (read-only comparison):** computes the suite's result in memory and compares it through
  `evidence_io.py` against `reverse/evidence/<name>` (`emit_json`: JSON round-trip canonicalisation then
  leaf-by-leaf diff with `1e-12` float tolerance; `emit_text`: full text equality; `check_mode_enabled`
  disables check mode if `--write-evidence` or `--update` is also passed) — or exits `1` when the
  reference file is missing or differs. Prints `[OK] --check ...` and exits `0` on match, and writes no
  file when `emit_json`/`emit_text` is used (the two custom `--check` scripts also only compare).
- **Default run (no flags) on the 9 default-routed `evidence_io` suites:** writes outputs to
  `reverse/.work/results/` (gitignored), never to `reverse/evidence/`.
- **`--write-evidence` or `--update`:** explicitly writes to `reverse/evidence/` (intentional evidence
  regeneration only; regenerate `reverse/SHA256SUMS` afterward and review `git diff`).

There are **71** `run_*.py` scripts in `reverse/scripts/`. Group them by actual write behavior, never
by script name or by assuming `--check` means read-only:

1. **9 `evidence_io` suites with default `.work/results/` output and read-only `--check`:**
   `run_flow_vectors.py`, `run_flow_sequences.py`, `run_p3_eval_tags.py`, `run_p3_decoder_table.py`,
   `run_p0_arg_ranges.py`, `run_p2_remaining_commands.py`, `run_let_vectors.py`,
   `run_cgact_subregion_survey.py`, and `run_row_kernel_vectors.py`. (For these, bare `emit_json`/`emit_text`
   calls also check `sys.argv` via `check_mode_enabled`, so `--check` works even without an explicit
   `check=` argument.) `run_p3_decoder_table.py` needs `bootstrap.py` to have extracted `ysc.ybn` first.

   ```sh
   python3 reverse/scripts/run_flow_vectors.py --check
   python3 reverse/scripts/run_flow_vectors.py --game --check
   python3 reverse/scripts/run_p3_decoder_table.py --check
   python3 reverse/scripts/run_p3_eval_tags.py --game --check
   ```

   Non-`run_*` script `expand_corpus_coverage.py` also ends with `emit_json(EVIDENCE_NAME, doc,
   write_evidence=args.write_evidence)`: its final evidence write goes to `.work/results/` by default
   and only to `reverse/evidence/` with `--write-evidence`, and `--check` is read-only on evidence
   (`args.check` itself is unread in the script, but `sys.argv` carries `--check` to `emit_json`).
   However, `expand_corpus_coverage.py` still writes corpus_coverage_expansion_plan.json to
   `.work/results/` and runs full Unicorn executions on both builds.
2. **2 `evidence_io` users that write `reverse/evidence/` by default (`--check` is read-only):**
   `run_cgact_full_filter_vectors.py` and `run_cpu_blend_mode_tables.py` both branch on
   `check_mode_enabled(sys.argv)`; without `--check` they write directly into `EVIDENCE_ROOT`
   (`run_cpu_blend_mode_tables.py` writes `cpu_blend_mode_tables.{bin,json}`; `--write-evidence` forces
   writing). `run_cgact_full_filter_vectors.py` also ignores `--update`/`--write-evidence` as a *switch
   off* default evidence writes because its non-check path always writes `EVIDENCE_ROOT`.
3. **2 replay scripts (`run_scriptpos_ctx_replay.py` and `run_mm3_initial_replay.py`):** never write
   `reverse/evidence/`, but write summary JSON to `.work/results/` by default. Their `--check` flag is
   accepted for compatibility and is not acted upon — only `--no-output` suppresses the `.work/results/`
   summary file.
4. **The remaining 58 `run_*.py` scripts are neither the 11 `evidence_io` users nor the 2 replay scripts**
   (`9 + 2 + 2 + 58 = 71` in total):
   - **48** write directly to `reverse/evidence/` (`EVIDENCE_ROOT`) on normal runs (inspect before running;
     running them rewrites tracked `evidence/` files and requires regenerating `reverse/SHA256SUMS` if
     anything changes). `run_cpu_blend_grid.py --check N` is especially misleading: it parses
     `sys.argv[2]` as an internal sample-recheck count and still overwrites `cpu_blend_grid*.json`/`*.tsv`
     in `reverse/evidence/`.
   - **10** default to outputs outside `reverse/evidence/`: `run_vm_fingerprint_diff.py` and
     `run_wine_suite.py` (write to `.work/results/` / `YURIS_RE_WORK` respectively, and to `reverse/claims/`
     only with `--write-claims`), `run_p4_replay_oracle.py` (writes under `WORK_ROOT` unless `--evidence`
     is passed, which switches its target to `EVIDENCE_ROOT`), `run_reference_frame_validator.py`
     (temporary directory only), and the six VM oracle/task-loop scripts (`run_vm_boot_task_loop_oracle.py`,
     `run_vm_timeline_oracle.py`, `run_vm_timeline_task_loop.py`, `run_vm_scenario_task_loop.py`,
     `run_vm_scenario_task_loop_oracle.py`, `run_vm_scenario_prefix_oracle.py`) which write to their
     `.work`/explicit output paths.

Cross-oracle scripts `mutation_audit.py`, `verify_smt_equivalence.py`, `independent_recompute.py`, and
`audit_wine_image.py` write results under gitignored `reverse/.work/` by default and write
`reverse/claims/` only with `--write-claims`. `plan_rust_evidence_bindings.py` writes its preview test to
`--preview-dir` (default `reverse/.work/rust_binding_preview/evidence_plan_bindings.rs`) even in `--check`
mode — so `--check` leaves `claims/`, `crates/`, and `reverse/evidence/` untouched, while creating that
preview directory under `.work/`. `plan_rust_evidence_bindings.py` writes `reverse/claims/` with
`--write-claims` or `--apply`, and **only** `--apply` additionally writes
`crates/yu-gfx/tests/surface/evidence_plan_bindings.rs` and registers its `mod` line in
`crates/yu-gfx/tests/surface/main.rs`. `--check` exits `0` when `claims/evidence_links_audit.json`,
`claims/rust_test_binding_plan.json`, and `evidence_plan_bindings.rs` all match freshly generated content
(currently passing with 191 evidence stems and 7 generated tests), and exits `1` (`[FAIL] ... stale`)
when any consumer/test reference list has drifted; refresh with `--write-claims` (claims only, when
`evidence_plan_bindings.rs` is unchanged) or `--apply`, then regenerate `reverse/SHA256SUMS`. CI's
`verify_doc_claims.py --fast` checks summary counts and SHA256SUMS, not `plan_rust_evidence_bindings.py
--check`, so run that `--check` after changing evidence consumer tests.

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

**Additional standalone helpers (not run by pre-commit or `--fast`):**

```sh
python3 reverse/scripts/check_evidence_links.py
(cd reverse && shasum -a 256 -c SHA256SUMS)
```

- `python3 reverse/scripts/check_doc_refs.py --reverse` (add `--strict-paths` for strict `.rs` repo
  paths): checks backticked file and Rust symbol references; exact behavior and caveats are listed in
  [`§17.7`](#177-known-external-boundaries).
- `python3 reverse/scripts/check_game_addresses.py` (requires `pefile` via `uc_cgact_game` and
  `unicorn`): **writes** `reverse/evidence/sdk_game_address_check.json` (tracked by `SHA256SUMS`), so
  running it modifies `reverse/evidence/` and requires regenerating `SHA256SUMS` afterward if its output
  changed. It is not a read-only documentation guard.
- For semantic changes to the Rust port, also run (Rust tests read evidence through `yu-test-support` and
  do not write `reverse/evidence/`):

  ```sh
  cargo check --profile fast --locked --tests --workspace
  cargo test --profile fast --locked --workspace --tests
  ```

**End-to-end replay and VM differencing status (`[P]` port vs `[U]` engine):**

- Rust tests read committed evidence through `yu-test-support`; production sources do not read direct
  `reverse/evidence` paths or use hand-copied expected numbers. When SDK and game outputs agree, tests
  assert exact parity against base evidence; build-specific differences use explicit `*_game` and
  `*_game_diff.*` files.
- Replay oracle (`run_p4_replay_oracle.py`, 16 recorded scenarios): zero harness faults and zero
  layer/row divergence on both builds. Game-build strict pre-GDI RGB frames match on all 16; SDK differs
  only on the documented 127 kernel-build frames in 13 scenarios. Faulted, exception-continued, skipped,
  or stubbed commands are never valid passes.
- Full `SYSTEM_START` boot through `SYSTEM` `s9@121 WAIT` is identical across port, SDK, and game for
  1,920,692 commands (chain SHA-256
  `4517df8b4f309ecd71e2d73f7bfad6885a02cbff125f8565314bf4a17e5e7a1f`, `vm_boot_task_loop.json`). The
  8-frame input/timer timeline and 5-task graph are identical across 3,000,000 command rows (chain
  SHA-256 `21d6edab430a56018e40fbf8bc516d47a7c40bce1a82fae23f8bd063aaf64a58`, `vm_timeline_multitask.json`).
- The declared `MATH POW` cache boundary is user array slot `1146`; only indices `15..18` differ because
  native Borland x87 `pow` and host `f64::powf` round differently. All other 1,691 store slots and
  task/flow fields are compared bit-for-bit. Integer `CGINFO`/`WINDOWINFO` values and
  `WINDOWINFO[CAPTION]` match exactly; `FONTINFO` environment fields, window focus, and string results
  remain classified environment-dependent.
- Strict pixel comparison applies only to fault-free frames with identical layer tables and rows before
  Windows GDI text pixels make the frame non-comparable. GDI glyph rasterization, decoded movie pixels,
  and OS window chrome remain `pixel_not_comparable` / `structural-only` (see [`§15.5`](18-remaining-commands-and-audit.md#155-remaining-uncovered-items-and-explicit-boundaries-s-u-c-p)
  and [`§17.10`](23-smt-mutation-and-verification-bounds.md#1710-cross-oracle-verification-boundaries-and-unverified-items-s-u)).

**Change order for semantic claims:** for each semantic change, update the relevant volume with evidence
grades and addresses, add or update both-build Unicorn evidence where supported, add the Rust consumer
through `yu-test-support`, fix the port when behavior differs, update `reverse/SHA256SUMS` if a tracked
file changed, and run the doc-consistency checks above
(`verify_doc_claims.py --fast` and `check_evidence_links.py`). Coverage of engine decoding is
closed (all 104 commands decode on the game decoder, all 31 evaluator tags are exercised, and all corpus
`(command, keyword_set)` pairs are classified with `corpus_unreachable.json` = `{}`); task-loop
differencing compares per-command task/wait/depth/store fingerprints at scheduler and scenario level.
Large raw traces and memory dumps remain outside version control.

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
  `crates/yu-render/tests/soft/imageop/matrix.rs` and sibling `extent.rs`/`blend_transition.rs`/
  `transition2.rs`/`reachability.rs` files under `crates/yu-render/tests/soft/imageop/`,
  `crates/yu-devtools/tests/normal_runtime_parity/emergency.rs`, and
  `crates/yu-vm/src/vm/handlers/media_info/math3d.rs`), and `math3d_project` now points to
  `media_info/math3d.rs`. Historical non-existent filenames are intentionally kept in plain text (not
  backticked `` `*.rs` `` spans) here because `check_doc_refs.py` treats every backticked filename with
  an extension in its file regex as a live file lookup. Current caveats of `check_doc_refs.py`
  (`reverse/scripts/check_doc_refs.py`):
  - It is **not** run by pre-commit or `verify_doc_claims.py` (`reverse/SHA256SUMS` tracks its hash, but
    `--fast` does not invoke it). Without `pefile` installed (or without the two `.exe` files), it prints
    `address check skipped` and skips the PE address-span check while still checking file and symbol
    references (`work_root`/`extracted_root` are imported from stdlib-only `paths.py` outside the
    `try` block).
  - Each unique filename and symbol spawns `find`/`grep` subprocesses, so full runs are slow.
  - Without `--strict-paths` it falls back to basename search (`find <basename>`, which also finds files
    under `game/` or `reverse/.work/` unless `git check-ignore` matches), so any `.rs` path string
    containing `/` that does not exist verbatim under the repo root, `reverse/`, `docs/`, `crates/`, or
    `switch/` still passes if its basename exists somewhere non-ignored in the repo; `--strict-paths`
    requires any `.rs` path containing `/` to exist at that exact repo-relative path (paths without `/`,
    like `foo.rs`, skip that strict check and use basename search) and checks `yu_*::...` symbols via
    `strict_rust_symbol_ok` (which looks for the leaf identifier word in `<pkg>/src/<mods>.rs`,
    `<pkg>/src/<mods>/mod.rs`, or, for `<crate>::<sym>` without module segments, `<pkg>/src/lib.rs` plus all
    `<pkg>/src/**/*.rs` files — so it works for `pub use` re-exports on `lib.rs` or `mod.rs` only when the
    module path matches a file or `mod.rs`, does not treat `Type::method` as an associated function, and
    does not resolve `.wgsl` module paths). Non-strict symbol matching searches `*.rs` and `*.py` files
    plus `crates/**/*.wgsl` shader sources (so `qw_body_step` and other production WGSL function names
    resolve). Top-level `docs/*.md` without `--reverse` scans every top-level Markdown file under `docs/`
    (such as `BUILD.md` and `DEVELOPMENT.md`).
- **Cross-oracle method boundaries:** Wine is not Microsoft Windows, whole-exe startup in bare Wine
  stops at in-engine error dialogs rather than first screen, and SMT proves integer/bit-vector models
  rather than x87 80-bit stack semantics — full details in `§17.10`.

---

← Previous: [20 — SCRIPTPOS Format & Bounds](20-scriptpos-format-and-bounds.md)  
[Index](../RE-EUPHORIA.md) · Next: [22 — Wine Cross-Oracle](22-wine-cross-oracle.md) →
