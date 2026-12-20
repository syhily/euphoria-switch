# SMT Proofs, Mutation Testing, and Verification Bounds (Volume 23)

Z3 bit-vector proofs, mutation testing and probe augmentation results, independent recomputation oracle, Rust
evidence bindings, and cross-oracle verification boundaries.

← Previous: [22 — Wine Cross-Oracle](22-wine-cross-oracle.md)  
[Index](../RE-EUPHORIA.md) · Next: end of reference →

## Contents

- [§17.9 SMT proofs, mutation audit, independent oracle, coverage, and binding audits](#179-smt-proofs-mutation-audit-independent-oracle-coverage-and-binding-audits-s-u)
- [§17.10 Cross-oracle verification boundaries and unverified items](#1710-cross-oracle-verification-boundaries-and-unverified-items-s-u)

## Cross-oracle proofs, audits, and boundaries (part of §17)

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
  `1.28` bit patterns — the full proposition list and x87 scope notes are given immediately below and in `claims/smt_summary.json`.
- Exits `0` only when every proposition is `unsat` and every negative control is `sat`.
  `--only <substring>` runs a subset; `--fault val8_base` deliberately changes the reference `0x61`
  base to `0x62`, finds a `sat` counterexample (`main_check_counterexample_model`), and exits `1`.

Proved properties (`smt_propositions` = 16, all `unsat` with `sat` negative controls, `[U]`/`[S]` instruction models
vs closed formulas): `SCRIPTPOS` `val8` (`0x61` base), `u32` exact 8-char bit-vector model and big-endian
equivalence on `'a'..'p'` (and `k = 2..7` `movsx dl` vs `sub 0x61` per-position equivalence), `u16` `ret_script`
model and big-endian-on-legal-domain equivalence, `counter`/`limit` low-32-bit roundtrip `cdq` sign extension
(negative control `orig = 0x80000000` restores to `0xFFFFFFFF80000000`, proving the high dword is not preserved),
`GOSUB` `pre_D` properties and the four EA formulas, Normal opaque scalar blend head (`d + ((s - d) * a >> 8) &
0xff` on `0x4012d1`), and tag `94` 64-bit XOR. Naive overgeneralizations are also checked to have `sat`
counterexamples (e.g. plain big-endian equality on arbitrary 8-bit bytes outside `'a'..'p'`). The 65,536-input
`val8` space is also exhaustively enumerated in Python with 0 mismatches. Proposition details and bounds on x87
scope are in `claims/smt_summary.json` and §17.10.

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
  kill rates are reported from real runs (committed totals and per-target breakdown below).
- Flags: `--build {sdk,game,both}`, `--target`, `--sdk-exe`, `--game-exe`, `--out` (default
  `.work/mutation/`), `--workers`, `--limit`, `--budget`, `--kill-bps-floor` (default 9500),
  `--skip-baseline-mutants`, `--write-claims` (writes `claims/mutation_summary.json`), and
  `--dummy-suite` (assertion-free dummy suite must yield heavy `survived` and exit non-zero).
  Exit codes: `0` pass, `2` unmutated baseline failure, `3` threshold/survivor failure, `4` dummy
  suite showed survivors.

**Mutation audit results and augmentation comparison (`claims/mutation_summary.json`):**

Mutants are generated only at `capstone`-aligned instruction boundaries from verified function entries
in in-memory PE copies (never modifying the `.exe` files): Jcc polarity flips (`0x70..0x7f` low byte
XOR 1 and `0f 8x` second opcode byte XOR 1), displacement `±1` on decoded `disp` byte offsets, immediate
`xor 1` (and `+1` on threshold constants `0x40`, `0x106`, `0x61`, `0xa`, etc.), and store mutations
(unhooked `store_skip` via code hooks, `const0`/`const1` store-value hooks, `int3`, and ModRM source-bit
flip on the stop-byte stores). Each mutant runs in a fresh Unicorn instance (FPCW `0x027F`, instruction
cap `count = 2,000,000`, per-mutant wall timer budget 10 s). Unmutated baseline suites must pass 100%
before any mutant is counted (`baseline_ok = true`). Classification keeps `killed_assertion`,
`killed_loop_bound` (instruction cap exhausted), `killed_crash` (unexpected Unicorn fault/exception),
`killed_env` (harness setup failure, 0 here), and `timeout` (wall timer exceeded) separate;
`assertion_kill_bps` (`killed_assertion + killed_loop_bound`, basis points of non-equivalent mutants)
and `pure_assertion_kill_bps` (`killed_assertion` only) are reported alongside total detection
(`detection_bps`, including `killed_crash`).

Both the pre-augmentation (`baseline`) probe suites and the augmented (`augmented`) probe suites were run
against **the same 1,750 mutants** (875 per build). `mutation_mutants_total` = 1750 and
`mutation_assertion_kill_bps` = 10000 on the augmented suite (pure assertion kill rate also 10000 bps;
`survived_non_equivalent` = 0). The pre-augmentation suite's pure assertion kill rate was
`mutation_baseline_pure_assertion_kill_bps` = 5813 (5,813 bps = 58.13% pure assertion; including
its 12 loop-bound kills `mutation_baseline_total_detection_bps` = 5884 = 58.84% total detection).
694 non-equivalent mutants survived the pre-augmentation suites, and all 694 were killed by the
augmented probes: `survived_non_equivalent` went from **694** before augmentation to **0** after
augmentation. SDK and game counts are identical per target:

| Target suite | Function / range tested | SDK / game function or store EIPs | Mutants per build | Equivalent proven | Baseline `killed_assertion` / non-eq survivors | Augmented `killed_assertion` (pure) / non-eq survivors | Augmented pure assertion kill |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `deser` | `DESER` + return/paths | `0x448d80` / `0x449f20` | 206 | 0 | 190 / 13 (+3 loop-bound) | 206 / 0 | 100% |
| `ser` | `SER` + encoding loops | `0x44a77c` / `0x44bad0` | 266 | 5 | 212 / 46 (+3 loop-bound) | 261 / 0 | 100% |
| `gosub` | `GOSUB` handler | `0x43ddc8` / `0x43eaa4` | 132 | 11 | 32 / 89 | 121 / 0 | 100% |
| `flow_depth` | `IF`/`LOOP` depth `>= 64` checks, non-atomic slot-63 writes | handler bodies via flow suites | 128 | 8 | 25 / 95 | 120 / 0 | 100% |
| `decoder_range` | Decoder `0x41ff31` / `0x420415` range dispatch and `-1` error exit | body entries `0x41ff31` / `0x420415` | 114 | 8 | 12 / 94 | 106 / 0 | 100% |
| `reporter_stores` | 4 reporter stop-byte stores | `0x45cc60`/`0x45ccba` and `0x45f040`/`0x45f09a` | 10 | 0 | 8 / 2 | 10 / 0 | 100% |
| `tag_arith` | tag `94` XOR and tag `37` modulo-by-zero branch | `0x41f796`/`0x41fc7a` (`94` XOR) and `0x41f53b` region (`37` `%`) | 19 | 0 | 11 / 8 | 19 / 0 | 100% |
| **Total (both builds)** | 14 `(build, target)` pairs | — | **1,750** (875 each) | **64** (32 each) | **980** pure kills / **694** non-eq survivors | **1,686** (pure) / **0** non-eq survivors | **100%** (10000 bps) |

Representative mutants that **survived the pre-augmentation probes and were killed after adding probes**
(all verified on both builds, full list of 24 examples in `claims/mutation_summary.json`):

- **Decoder store displacement `disp_minus1` (SDK `0x41ffca`, `mov [ebx*4+0x65fda0], edi` -> `0x65fd9f`):**
  the pre-augmentation probe checked only one `arg_int` slot and `dlg_calls`, so corrupting the `len`
  array destination passed. The augmented decoder full-state checks in `suite_decoder_range` (inline in
  `reverse/scripts/mutation_probes.py` — the `dec full-state` block plus its `assert_undisturbed` and
  `assert_kw_table` helpers; there is no function named `assert_dec_state` in the script) check `kw_arr`,
  `type_arr`, `op_arr`, `len_arr`, `off_arr`, `arg_int`, `arg_str`, `lvalue_a`/`lvalue_b`/`lvalue_flag`,
  `arg_flt`, and `kw_table` (`assert_kw_table({3: 1, 0: 2}, "dec full-state")`) against non-zero distinct
  sentinels and kill `disp_minus1` on every array store.
- **Stop-byte store forced to constant `1` (`reporter_stores` `const1` at `0x45cc60`/`0x45ccba`):**
  the pre-augmentation reporter test only checked that a `flag = 1` call sets `stop = 1`. Adding the
  full `init ∈ {0, 7}` × `flag ∈ {0, 1, 2, 127}` bidirectional matrix killed both `const1` (because
  `flag = 0` must write `0`) and `const0` (because `flag = 1` must write `1`).
- **`GOSUB` tail argument-clear bound `cmp ebp, 0xa` (`0x43dfee` region):** the pre-augmentation probe
  checked `pos` slots `1..10` only, so clearing an extra `pos = 11` passed. The augmented suite adds a
  10-argument case with non-zero `PINT`/`PFLT`/`PSTR`/flag sentinels at `pos = 11` and kills the
  off-by-one immediate.
- **`GOSUB` parameter-source displacement `disp_minus1` (`0x43df6f` `0x37a0 -> 0x379f` PSTR base, etc.):**
  the baseline probe used `pos`-heavy cases where shifted slot indices often hit empty slots. The
  augmented matrix exercises distinct `PINT`/`PFLT`/`PSTR` positions (`kw_index != kw_pos != value !=
  slot`) and exact `ctx` depth/line overlap cases (`pre_D = 64` line store aliasing `+0x550`, `pre_D`
  `255` sentinel).
- **`SER` nibble-mask `and 0xf` (`0x44b136` etc.) and decoder `push 0x1000` malloc size (`0x420361`):**
  the baseline `SER` strings had even hex nibbles, masking `and 0xf` corruption; odd-byte string vectors
  and `L >= 256` long manifest paths kill it. For `push 0x1000`, fixing the heap stub's argument stack
  offset and asserting two-string allocation stride (`ptr2 - ptr1 == 0x1010`) killed the size mutation.
- **Tag `94` XOR high dword / tag `37` zero stores (`tag_arith`):** small positive operands left the high
  dword `0`, hiding `xor_hi`/`mod_store_hi` mutations. Negative and 64-bit asymmetric operands kill them.

**Equivalence justification examples (`equivalent_proven`, 64 total across both builds, all listed with
`reason` in `claims/mutation_summary.json`):** `push 8` packet-size immediates that feed equivalent
stack argument widths (changing the pushed size still yields the same downstream field reads under
the exercised domain), high-byte of `u16` character-pair encodings when both nibbles decode into the
same low byte value at the consuming store, redundant re-zeroing of `kw_table` slots that `memset`
already cleared and no reachable schema combination overwrites, and pre-scan `jmp` branches that
converge to the identical join point before any state divergence. Each equivalence entry carries the
exact EIP and instruction-level reason; mutants classified `equivalent` that later get killed are
flagged `equivalence_broken` and fail the audit.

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

---

← Previous: [22 — Wine Cross-Oracle](22-wine-cross-oracle.md)  
[Index](../RE-EUPHORIA.md) · Next: end of reference →
