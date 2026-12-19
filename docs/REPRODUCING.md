# Reproducing and cross-oracle verification

This file is a quick entry index for reproducing the YU-RIS 0.474 reverse-engineering verification.
The **single authoritative, detailed reproduction guide** is
[`docs/reverse/08-reproducing-and-verification.md`](reverse/08-reproducing-and-verification.md#17-reproducing-and-verification-s-u-c-p)
(`§17`). Evidence grades and probe hygiene rules are defined in
[`§0.1`](reverse/01-binaries-and-layout.md#01-evidence-grades-and-discipline).

## Quick checks without the game executables (pure Python standard library)

```sh
python3 reverse/scripts/verify_doc_claims.py --fast
env -i PATH=/usr/bin:/bin HOME=/tmp /usr/bin/python3 reverse/scripts/verify_doc_claims.py --fast
```

When `reverse/.work/extracted/ysbin` has been populated by `bootstrap.py`, `--fast` also runs the
stdlib-only independent recompute; otherwise it prints
`corpus recompute: skipped (run bootstrap.py to enable)`.

## Extraction and Unicorn verification (needs the two PEs and a Python venv)

Install `reverse/scripts/requirements.txt` (`unicorn`, `capstone`, `pefile`) into `reverse/.venv/`:

```sh
python3 reverse/scripts/bootstrap.py --sdk-exe /path/to/yu-ris.exe --game-exe /path/to/euphoriaHD.exe
python3 reverse/scripts/verify_doc_claims.py --with-binaries --sdk-exe /path/to/yu-ris.exe --game-exe /path/to/euphoriaHD.exe
python3 reverse/scripts/verify_doc_claims.py --with-unicorn --sdk-exe /path/to/yu-ris.exe --game-exe /path/to/euphoriaHD.exe
python3 reverse/scripts/verify_doc_claims.py --recompute-corpus
python3 reverse/scripts/run_scriptpos_ctx_replay.py
python3 reverse/scripts/run_mm3_initial_replay.py
```

## SMT equivalence proofs (Z3, no executables needed)

Install `reverse/scripts/requirements-verify.txt` (`unicorn`, `capstone`, `pefile`, `z3-solver`):

```sh
python3 -m pip install -r reverse/scripts/requirements-verify.txt
python3 reverse/scripts/verify_smt_equivalence.py
python3 reverse/scripts/verify_doc_claims.py --with-smt
```

## Wine in Docker (mandatory environment for running the Windows executables)

On macOS, run Wine **only** inside a Linux Docker container via `reverse/wine/run-in-docker.sh`. See
[`Cross-oracle Wine verification in Docker`](reverse/08-reproducing-and-verification.md#cross-oracle-wine-verification-in-docker)
for build-context restrictions, multiarch Wine setup, smoke gates, and CPU execution labels:

```sh
bash reverse/wine/run-in-docker.sh --sdk-exe /path/to/yu-ris.exe --game-exe /path/to/euphoriaHD.exe --game-data game --task all --write-claims
bash reverse/wine/run-in-docker.sh --no-build --sdk-exe /path/to/yu-ris.exe --game-exe /path/to/euphoriaHD.exe --game-data game --task verify
python3 reverse/scripts/verify_doc_claims.py --with-wine --sdk-exe /path/to/yu-ris.exe --game-exe /path/to/euphoriaHD.exe
python3 reverse/scripts/compare_wine_unicorn.py --wine /path/to/wine_results.txt --unicorn /path/to/unicorn_cases.json
```

Wine execution class labels: `wine-x86-on-intel-vm` (Intel macOS inside Docker's `x86_64` Linux VM),
`wine-x86-via-rosetta` (Apple Silicon translated by Rosetta), and `wine-x86-via-qemu` (Apple Silicon
translated by QEMU). Wine evidence proves behavior on **Wine's** Windows API implementation in a Linux
VM, not on Microsoft Windows. Whole-exe startup in bare Wine reaches in-engine error dialogs rather than
a verified gameplay first screen.

## Mutation testing, dynamic coverage, and evidence-binding audits

Install `reverse/scripts/requirements-verify.txt` into a venv first (Unicorn and `z3-solver` required):

```sh
python3 reverse/scripts/mutation_audit.py --build both
python3 reverse/scripts/expand_corpus_coverage.py --check
python3 reverse/scripts/run_vm_fingerprint_diff.py
python3 reverse/scripts/independent_recompute.py
python3 reverse/scripts/audit_wine_image.py
python3 reverse/scripts/check_evidence_links.py
python3 reverse/scripts/plan_rust_evidence_bindings.py
```

Details: [`Z3 SMT proofs, mutation audit, and independent oracle`](reverse/08-reproducing-and-verification.md#z3-smt-proofs-mutation-audit-and-independent-oracle)
and [`Scope of Wine evidence and verification boundaries`](reverse/08-reproducing-and-verification.md#scope-of-wine-evidence-and-verification-boundaries).

## Evidence safety rules

- Default runs of migrated suites write only to gitignored `reverse/.work/results/`.
- `--check` is read-only and never modifies `reverse/evidence/`. It is supported by 7 migrated suites
  (`run_flow_vectors.py`, `run_flow_sequences.py`, `run_p3_eval_tags.py`,
  `run_p3_decoder_table.py`, `run_p0_arg_ranges.py`, `run_p2_remaining_commands.py`,
  `run_let_vectors.py`) plus the read-only replays `run_scriptpos_ctx_replay.py` and
  `run_mm3_initial_replay.py`. The other 56 `run_*.py` scripts (including `run_wine_suite.py` and
  `run_vm_fingerprint_diff.py`, which write only to `reverse/.work/`) are not part of the 7-suite
  `evidence_io` `--check` group.
- Only explicit `--write-evidence` (or `--update`) writes to `reverse/evidence/`. Regenerate
  `reverse/SHA256SUMS` after intentionally changing tracked evidence, claims, or scripts.
- Neither `.exe`, `.dll`, `.ypf`, `.ybn`, nor Wine helper binaries are committed to Git. The
  `docs/translate/` directory is never modified by reverse verification.
