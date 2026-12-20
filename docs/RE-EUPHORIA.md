# YU-RIS 0.474 Engine Internals — Reverse-Engineering Reference

Authoritative semantic reference for the two YU-RIS 0.474 builds behind *Euphoria HD Remaster*:

- **SDK build (2012)** — `システム/yu-ris.exe` (`yu-ris.exe`)
- **Game build (2014)** — `game/euphoriaHD.exe` (`euphoriaHD.exe`)

Where the two builds differ — handler addresses or slots, struct offsets, keyword slots or range kinds,
kernels, or save headers — **both values are stated** (`A / B` means SDK `A` and game `B`). The game build
governs Euphoria gameplay behavior; the SDK build cross-checks formulas and structures.

## How to navigate this reference

The reference is organized into **23 topical volumes** under `docs/reverse/` (each about 150–500 lines):

- **Sequential reading:** every volume starts and ends with a `Previous · Index · Next` navigation bar
  forming one continuous chain from volume `01` to volume `23`. `Index` links back here.
- **Global section numbers (`§`):** section numbers (`§0`–`§17.10`, including `§x.y` and `§x.y.z`) are global
  and unique across all volumes, independent of which file holds them. Volume files are grouped by topic,
  so `§15.x` subsections appear in the volumes that own their subsystem (for example `§15.3` with the
  expression evaluator and `§15.4` with system-variable writes).
- **Local contents and cross-links:** each volume opens with a `Contents` list of direct `#anchor` links to
  its own numbered sections, and cross-volume references use direct `file.md#anchor` links.

## Evidence grades

Every engine-behavior claim carries one or more grades (full discipline rules in
[§0.1](reverse/01-evidence-and-address-map.md#01-evidence-grades-and-discipline); binary SHA-256 hashes and
timestamps in [§0.2](reverse/01-evidence-and-address-map.md#02-binary-and-schema-artifacts-s)):

- **`[S]` Static** — proven in disassembly, PE layout, or binary schema/script container parsing (addresses given).
- **`[U]` Unicorn** — real engine machine code executed under Unicorn with recorded outputs in
  `reverse/evidence/*.json` or reproduced by a read-only script in `reverse/scripts/` (default runs do not
  write `reverse/evidence/`). Labeled SDK-only when no game run backs it; stated for both builds when game
  evidence exists.
- **`[C]` Corpus** — observed statically in Euphoria’s 588 compiled YSTB script bodies (`ystNNNNN.ybn`),
  never promoted to runtime reachability by itself.
- **`[M]` Manual** — SDK Japanese HTML manual intent (`マニュアル/YU-RIS/html/`), cited for intent only
  and never overriding `[S]`/`[U]`.
- **`[P]` Port source / contract** — Switch port Rust source, configuration, tests, or deliberate port
  policy (`crates/`), kept distinct from original-engine behavior.

Cross-oracle reinforcement combines three independent oracles: Wine 9.0 running unmodified x86 code in a
`linux/amd64` container
([§17.8](reverse/22-wine-cross-oracle.md#178-wine-in-docker-w1-w2-real-dialogboxparama-and-image-audit-s-u)),
Z3 bit-vector proofs of integer formulas
([§17.9](reverse/23-smt-mutation-and-verification-bounds.md#179-smt-proofs-mutation-audit-independent-oracle-coverage-and-binding-audits-s-u)),
and a stdlib-only parser/formula re-implementation (`reverse/scripts/independent_recompute.py`).
Wine runs verify behavior on Wine's API implementation under the recorded execution class, not Microsoft's
official Windows kernel
([§17.10](reverse/23-smt-mutation-and-verification-bounds.md#1710-cross-oracle-verification-boundaries-and-unverified-items-s-u)).

## Reader routes by task

| Task | Sections |
| --- | --- |
| Look up a command's handler address on SDK vs game | [§3.1](reverse/03-command-schema.md#31-complete-dual-command-and-handler-table-slots-0103-s) |
| Resolve index spaces (`opcode`, `cmd_slot`, `kw_index`, `kw_pos`, `var_slot`) | [§1.1](reverse/01-evidence-and-address-map.md#11-vm-decoder-and-task-globals-s) |
| Check keyword `flag`/`kind` and `LINT2` slot shifts | [§3.2](reverse/03-command-schema.md#32-keyword-indices-flag-vs-kind-and-schema-differences-s-u-c), [§16.1](reverse/16-cross-build-and-error-semantics.md#161-sdk--game-differences-and-verified-invariants-s-u-c-p) |
| Trace decoder range failures vs expression errors and stop-byte behavior | [§4](reverse/04-argument-decoding.md#4-argument-decoding-s-u-c), [§16.2](reverse/16-cross-build-and-error-semantics.md#162-error-reporting-handler-return-values-and-scheduler-stop-semantics-s-u-c) |
| Trace `IF`/`LOOP`/`GOSUB`/`RETURN` rules and task scheduling order | [§6.1](reverse/05-main-loop-and-flow-vm.md#61-flow-commands-s-u-p), [§6.2](reverse/05-main-loop-and-flow-vm.md#62-task-scheduler-transitions-s-u) |
| Understand expression tags, integer wrap, or x87 `0.1+0.2` precision | [§15.3](reverse/06-expression-evaluator.md#153-expression-evaluator-and-tag-machine-s-u-c-p), [§15.7](reverse/06-expression-evaluator.md#157-x87-control-word-of-the-running-engine-s-u) |
| Port `CG`/`CGACT`/`SAVE`/`LOAD` behavior or E/A transitions | [§7.1](reverse/07-cg-layer-operations.md#71-cg-create--update-s-u), [§7.3](reverse/08-cgact-dispatch-and-blending.md#73-cgact--fixed-priority-and-one-pixel-operation-s-u-c-p), [§9](reverse/13-save-and-snapshots.md#9-save-and-thumbnails-s-u-c-p), [§9.1](reverse/13-save-and-snapshots.md#91-load-restores-one-variable-or-one-layer-image-s-u-c) |
| Match exact compositor blend pixels (`soft` / `wgpu` vs engine) | [§8.3.3](reverse/12-rendering-and-compositor.md#833-integer-cpu-blend-kernels-and-build-differences-u), [§8.3.4](reverse/12-rendering-and-compositor.md#834-explicit-port-contracts-vs-closed-items-s-u-p) |
| Port `SCRIPTPOS` snapshot (`SER`/`DESER`) or GOSUB depth bounds | [§15.6.2](reverse/19-scriptpos-serializer.md#1562-scriptpos-ctx-serializer-pair-taskinfo-write-task-read-and-exact-gosub-depth-bounds-s-u-c), [Byte format & GOSUB overlap](reverse/20-scriptpos-format-and-bounds.md#scriptpos-byte-format-malformed-input-bounds-and-gosub-overlap-geometry) |
| Compare engine `SAVE`/`LOAD` vs port full-game snapshot | [§9.2](reverse/13-save-and-snapshots.md#92-port-owned-full-game-snapshot-contract-p), [§15.6.2](reverse/19-scriptpos-serializer.md#1562-scriptpos-ctx-serializer-pair-taskinfo-write-task-read-and-exact-gosub-depth-bounds-s-u-c) |
| Bootstrap the environment and run read-only verification | [§17.3](reverse/21-reproduction-setup-and-evidence.md#173-bootstrap-and-automatic-extraction), [§17.4](reverse/21-reproduction-setup-and-evidence.md#174-verifying-the-documentation-against-the-engine), [§17.5](reverse/21-reproduction-setup-and-evidence.md#175-running-and-updating-evidence-suites-safely) |
| Run Wine cross-oracle or SMT/mutation audits | [§17.8](reverse/22-wine-cross-oracle.md#178-wine-in-docker-w1-w2-real-dialogboxparama-and-image-audit-s-u), [§17.9](reverse/23-smt-mutation-and-verification-bounds.md#179-smt-proofs-mutation-audit-independent-oracle-coverage-and-binding-audits-s-u) |

## Part I — Foundations, Schema, and Virtual Machine

| Volume | Sections | Scope |
| --- | --- | --- |
| [`01-evidence-and-address-map.md`](reverse/01-evidence-and-address-map.md#evidence-discipline-binary-artifacts-and-address-map-volume-01) — Evidence Discipline, Binary Artifacts, and Address Map | [§0](reverse/01-evidence-and-address-map.md#0-scope-evidence-grades-and-binaries-s) [§1](reverse/01-evidence-and-address-map.md#1-address-map-sdk--game-s) | Evidence grades `[S]`/`[U]`/`[C]`/`[M]`/`[P]`, binary SHA-256 fingerprints, and the SDK ↔ game global/function address map. |
| [`02-data-structures-and-containers.md`](reverse/02-data-structures-and-containers.md#runtime-data-structures-and-script-containers-volume-02) — Runtime Data Structures and Script Containers | [§2](reverse/02-data-structures-and-containers.md#2-data-structures-s-u-c) [§2.1](reverse/02-data-structures-and-containers.md#21-task-context-ctx-s-u-c) [§2.2](reverse/02-data-structures-and-containers.md#22-layer-node-and-image-object-s) [§2.3](reverse/02-data-structures-and-containers.md#23-variable-ysvr-and-label-yslb-records-s) [§3.3](reverse/02-data-structures-and-containers.md#33-script-variable-and-label-containers-s-c) | Task context (`ctx`), layer/image objects, `YSVR`/`YSLB` records, character case tables, and `YSTB`/`YSTL` containers and prebinding. |
| [`03-command-schema.md`](reverse/03-command-schema.md#command-slots-handler-tables-and-keyword-schema-volume-03) — Command Slots, Handler Tables, and Keyword Schema | [§3](reverse/03-command-schema.md#3-command-slots-handler-tables-and-containers-s-u-c) [§3.1](reverse/03-command-schema.md#31-complete-dual-command-and-handler-table-slots-0103-s) [§3.2](reverse/03-command-schema.md#32-keyword-indices-flag-vs-kind-and-schema-differences-s-u-c) | The five index spaces, startup handler-table initialization, the complete 104-row dual command/handler table, `YSCD` vs `ysc.ybn` layout, and keyword flags/kinds. |
| [`04-argument-decoding.md`](reverse/04-argument-decoding.md#argument-decoder-and-keyword-range-kinds-volume-04) — Argument Decoder and Keyword Range Kinds | [§4](reverse/04-argument-decoding.md#4-argument-decoding-s-u-c) [§4.1](reverse/04-argument-decoding.md#41-keyword-range-kinds-and-float-to-int-conversion-s-u-c) | Argument decoding (`0x41ff2c`/`0x41ff31` and game twins), A-type vs B-type error paths, `kind` range tables, and float-to-int truncation rules. |
| [`05-main-loop-and-flow-vm.md`](reverse/05-main-loop-and-flow-vm.md#main-loop-text-stream-and-flowtask-vm-volume-05) — Main Loop, Text Stream, and Flow/Task VM | [§5](reverse/05-main-loop-and-flow-vm.md#5-main-loop-wait-and-the-text-engine-s-u-c-p) [§6](reverse/05-main-loop-and-flow-vm.md#6-control-flow-and-task-scheduler-s-u-p) | The main tick, `WAIT` and text stream control codes, `SYSTEMINFO`, flow commands (`IF`/`LOOP`/`GOSUB`/`RETURN`/`GO`/`TASK`), and Z-order task scheduling. |
| [`06-expression-evaluator.md`](reverse/06-expression-evaluator.md#expression-evaluator-tag-machine-and-let-boundaries-volume-06) — Expression Evaluator, Tag Machine, and LET Boundaries | [§15.3](reverse/06-expression-evaluator.md#153-expression-evaluator-and-tag-machine-s-u-c-p) [§15.3.1](reverse/06-expression-evaluator.md#1531-aot-numeric-and-nesting-boundaries-s-u-c-p) [§15.7](reverse/06-expression-evaluator.md#157-x87-control-word-of-the-running-engine-s-u) | Expression tag machine (`0x41d780`/`0x41dc64`), all 31 tag handlers, x87 control word `0x027F`, integer wrap, and AOT numeric/nesting boundaries. |

## Part II — Graphics Commands, Kernels, and Compositor

| Volume | Sections | Scope |
| --- | --- | --- |
| [`07-cg-layer-operations.md`](reverse/07-cg-layer-operations.md#cg-cgend-and-layer-state-volume-07) — CG, CGEND, and Layer State | [§7](reverse/07-cg-layer-operations.md#7-graphics-commands-s-u-c-p) | `CG` creation/update, E/A pending-to-live state machine, ID path normalization, `CGEND`, verified 0.474 invariants, and game-build handler parity. |
| [`08-cgact-dispatch-and-blending.md`](reverse/08-cgact-dispatch-and-blending.md#cgact-dispatch-merge-and-transition-kernels-volume-08) — CGACT Dispatch, MERGE, and TRANSITION Kernels | [§7.3](reverse/08-cgact-dispatch-and-blending.md#73-cgact--fixed-priority-and-one-pixel-operation-s-u-c-p) [§7.4](reverse/08-cgact-dispatch-and-blending.md#74-image-op-dispatcher-0x429f19-sdk--0x4299a1-game-s-u) [§7.5](reverse/08-cgact-dispatch-and-blending.md#75-merge-and-merge2-kernels-s-u) [§7.6](reverse/08-cgact-dispatch-and-blending.md#76-transition-and-transition2-s-u-p) [§7.6.1](reverse/08-cgact-dispatch-and-blending.md#761-transition-0x436228-sdk--0x435d1c-game-s-u-p) [§7.6.2](reverse/08-cgact-dispatch-and-blending.md#762-transition2-0x4363f4-sdk--0x435eec-game-s-u-p) | `CGACT` fixed-priority dispatch, image-op dispatcher, `MERGE`/`MERGE2`, and `TRANSITION`/`TRANSITION2` kernels. |
| [`09-cgact-paint-and-tone-kernels.md`](reverse/09-cgact-paint-and-tone-kernels.md#cgact-rectpaint-and-tone-kernels-volume-09) — CGACT RECTPAINT and Tone Kernels | [§7.7](reverse/09-cgact-paint-and-tone-kernels.md#77-rectpaint-family-s-u) [§7.8](reverse/09-cgact-paint-and-tone-kernels.md#78-tone-kernels-meido-akarusa-reverse-saido-s-u-c-p) [§7.8.1](reverse/09-cgact-paint-and-tone-kernels.md#781-saido-kernel-formula-s-u) [§7.8.2](reverse/09-cgact-paint-and-tone-kernels.md#782-reachability-vectors-and-conclusion-u-c) | `RECTPAINT` family alpha/color packing and `flag7e` rules, plus `MEIDO`/`AKARUSA`/`REVERSE`/`SAIDO` tone kernels, `SAIDO` formula, and reachability. |
| [`10-cgact-scaling-and-rotation.md`](reverse/10-cgact-scaling-and-rotation.md#cgact-scaling-resize-and-rotation-volume-10) — CGACT Scaling, Resize, and Rotation | [§7.9](reverse/10-cgact-scaling-and-rotation.md#79-size-resize-and-rotation-kernels-s-u-c) [§7.9.1](reverse/10-cgact-scaling-and-rotation.md#791-resize-and-img0x99-remalloc-s-u) [§7.9.2](reverse/10-cgact-scaling-and-rotation.md#792-size-and-size2-allocation-and-sampling-s-u) [§7.9.3](reverse/10-cgact-scaling-and-rotation.md#793-size44-mode-44-integer-box-filter-s-u) [§7.9.4](reverse/10-cgact-scaling-and-rotation.md#794-size41-mode-41-partial-supersampler-s-u) [§7.9.5](reverse/10-cgact-scaling-and-rotation.md#795-rotation1-and-rz-data-flow-s-u-c) | `RESIZE`/`REMALLOC` reuse, `SIZE`/`SIZE2` bilinear kernels, `SIZE4` box and mode-41 supersamplers, and `ROTATION` fixed-point transform. |
| [`11-cgact-font-and-filters.md`](reverse/11-cgact-font-and-filters.md#cgact-font-pixel-queries-and-pixel-filters-volume-11) — CGACT Font, Pixel Queries, and Pixel Filters | [§7.10](reverse/11-cgact-font-and-filters.md#710-cgacttext-and-font-s-u-c) [§7.10.1](reverse/11-cgact-font-and-filters.md#7101-font-slots-glyph-metrics-and-cache-invalidation-s-u-c) [§7.10.2](reverse/11-cgact-font-and-filters.md#7102-cginfo-pixel-queries-color-and-trim-s-u) [§7.11](reverse/11-cgact-font-and-filters.md#711-other-cgact-pixel-filters-and-sub-region-rules-mono-mosaic-trim-blur-raster-flips-s-u-p) | `CGACT[TEXT]` and `FONT` glyph slots and cache invalidation, `CGINFO` pixel queries (`COLOR`/`TRIM`), and sub-region pixel filters (`MONO`/`MOSAIC`/`BLUR`/`RASTER`/flips). |
| [`12-rendering-and-compositor.md`](reverse/12-rendering-and-compositor.md#rendering-blend-modes-and-compositor-volume-12) — Rendering, Blend Modes, and Compositor | [§8](reverse/12-rendering-and-compositor.md#8-rendering-dirty-rectangles-compositor-and-presentation-s-u-p) | Dirty-rect propagation, D3D9 presenter modes, CPU scene compositor and integer blend kernels, masked transitions (`T`/`TID`/`TA`), and `CGINFO` hit testing. |

## Part III — Persistence, Corpus, Port Contracts, and Error Semantics

| Volume | Sections | Scope |
| --- | --- | --- |
| [`13-save-and-snapshots.md`](reverse/13-save-and-snapshots.md#save-load-and-snapshot-contracts-volume-13) — SAVE, LOAD, and Snapshot Contracts | [§9](reverse/13-save-and-snapshots.md#9-save-and-thumbnails-s-u-c-p) [§9.1](reverse/13-save-and-snapshots.md#91-load-restores-one-variable-or-one-layer-image-s-u-c) [§9.2](reverse/13-save-and-snapshots.md#92-port-owned-full-game-snapshot-contract-p) | Engine `.sd` `SAVE`/`LOAD` (variables, thumbnails, single layer images), variable array serialization, and the port-owned full-game snapshot contract. |
| [`14-corpus-and-sdk-manual.md`](reverse/14-corpus-and-sdk-manual.md#euphoria-corpus-statistics-and-sdk-manual-volume-14) — Euphoria Corpus Statistics and SDK Manual | [§11](reverse/14-corpus-and-sdk-manual.md#11-euphoria-corpus-statistics-s-u-c-p) [§12](reverse/14-corpus-and-sdk-manual.md#12-sdk-manual-essentials-m) | Corpus bytecode statistics over the 588 compiled scripts, settings-screen `es_config` behavior, and the 0.474 SDK manual essentials vs machine-code facts. |
| [`15-port-contracts-and-emergency-screen.md`](reverse/15-port-contracts-and-emergency-screen.md#port-contracts-and-emergency-screen-volume-15) — Port Contracts and Emergency Screen | [§10](reverse/15-port-contracts-and-emergency-screen.md#10-six-semantic-questions--final-answers-s-u-c) [§13](reverse/15-port-contracts-and-emergency-screen.md#13-implications-for-the-switch-port-including-the-emergency-screen-s-u-c-p) | Final answers to six pixel/allocation questions, Switch port implications, and the verified emergency (camouflage) screen script flow and port mapping. |
| [`16-cross-build-and-error-semantics.md`](reverse/16-cross-build-and-error-semantics.md#cross-build-differences-and-error-semantics-volume-16) — Cross-Build Differences and Error Semantics | [§16](reverse/16-cross-build-and-error-semantics.md#16-cross-build-differences-and-error-semantics-s-u-c-p) [§16.1](reverse/16-cross-build-and-error-semantics.md#161-sdk--game-differences-and-verified-invariants-s-u-c-p) [§16.2](reverse/16-cross-build-and-error-semantics.md#162-error-reporting-handler-return-values-and-scheduler-stop-semantics-s-u-c) | Cross-build difference and invariant summary, six-class error/return/stop table, four-reporter stop-byte matrix, and Wine cross-oracle confirmation. |

## Part IV — System Variables, Remaining Commands, and SCRIPTPOS

| Volume | Sections | Scope |
| --- | --- | --- |
| [`17-sysvars-dialog-window.md`](reverse/17-sysvars-dialog-window.md#sysvar-writes-dialog-and-window-commands-volume-17) — Sysvar Writes, Dialog, and Window Commands | [§15](reverse/17-sysvars-dialog-window.md#15-cross-build-semantics-boundaries-and-port-contracts-s-u-c-p) | System-variable root writes (24 dedicated stores, 51 generic input-counter roots), `LET` dispatch and input-counter event loop, `DIALOG`/`_`, and `WINDOW`/`WINDOWINFO`. |
| [`18-remaining-commands-and-audit.md`](reverse/18-remaining-commands-and-audit.md#remaining-command-audit-and-numericmedia-helpers-volume-18) — Remaining Command Audit and Numeric/Media Helpers | [§15.5](reverse/18-remaining-commands-and-audit.md#155-remaining-uncovered-items-and-explicit-boundaries-s-u-c-p) [§15.6](reverse/18-remaining-commands-and-audit.md#156-corpus-driven-command-audit-and-remaining-command-semantics-s-u-c-p) [§15.6.1](reverse/18-remaining-commands-and-audit.md#1561-the-remaining-command-suite-run_p2_remaining_commandspy-u-s) | Reachability and port policy boundaries, corpus-driven command audit, `VARACT`/`MATH`/`MATH3D`/`MOUSE`/media behavior, and the `run_p2_remaining_commands.py` suite. |
| [`19-scriptpos-serializer.md`](reverse/19-scriptpos-serializer.md#scriptpos-serializer-scope-and-handler-paths-volume-19) — SCRIPTPOS Serializer Scope and Handler Paths | [§15.6.2](reverse/19-scriptpos-serializer.md#1562-scriptpos-ctx-serializer-pair-taskinfo-write-task-read-and-exact-gosub-depth-bounds-s-u-c) | `TASKINFO[SCRIPTPOS]` (`SER`) and `TASK[SCRIPTPOS]` (`DESER`) snapshot scope, handler entry/return paths, and keyword metadata. |
| [`20-scriptpos-format-and-bounds.md`](reverse/20-scriptpos-format-and-bounds.md#scriptpos-byte-format-malformed-inputs-and-gosub-overlap-volume-20) — SCRIPTPOS Byte Format, Malformed Inputs, and GOSUB Overlap | [§15.6.2 (part 2)](reverse/20-scriptpos-format-and-bounds.md#scriptpos-byte-format-malformed-input-bounds-and-gosub-overlap-geometry) | Exact `SCRIPTPOS` byte layout, NUL/short/negative-`L` boundaries, minimal Unicorn recipe, `GOSUB` overlap geometry, downstream `pre_D` behavior, and corpus usage. |

## Part V — Methodology, Reproduction, and Cross-Oracle Verification

| Volume | Sections | Scope |
| --- | --- | --- |
| [`21-reproduction-setup-and-evidence.md`](reverse/21-reproduction-setup-and-evidence.md#methodology-reproduction-setup-and-evidence-safety-volume-21) — Methodology, Reproduction Setup, and Evidence Safety | [§14](reverse/21-reproduction-setup-and-evidence.md#14-method-and-reproduction-s) [§17](reverse/21-reproduction-setup-and-evidence.md#17-reproducing-and-verification-s-u-c-p) | Reverse-engineering tooling method, prerequisites, supplying the two executables, bootstrap extraction, doc-verification modes, evidence write policy, CI/pre-commit checks, and external boundaries. |
| [`22-wine-cross-oracle.md`](reverse/22-wine-cross-oracle.md#wine-in-docker-cross-oracle-execution-volume-22) — Wine in Docker Cross-Oracle Execution | [§17.8](reverse/22-wine-cross-oracle.md#178-wine-in-docker-w1-w2-real-dialogboxparama-and-image-audit-s-u) | Docker Wine W1/W2 execution of unmodified engine machine code, copyright isolation, real `DialogBoxParamA` runs, and `SER`/`DESER`/`GOSUB` Wine results. |
| [`23-smt-mutation-and-verification-bounds.md`](reverse/23-smt-mutation-and-verification-bounds.md#smt-proofs-mutation-testing-and-verification-bounds-volume-23) — SMT Proofs, Mutation Testing, and Verification Bounds | [§17.9](reverse/23-smt-mutation-and-verification-bounds.md#179-smt-proofs-mutation-audit-independent-oracle-coverage-and-binding-audits-s-u) [§17.10](reverse/23-smt-mutation-and-verification-bounds.md#1710-cross-oracle-verification-boundaries-and-unverified-items-s-u) | Z3 bit-vector proofs, mutation testing and probe augmentation results, independent recomputation oracle, Rust evidence bindings, and cross-oracle verification boundaries. |

## Updating this reference

- Keep global `§` numbers unique across `RE-EUPHORIA.md` and `docs/reverse/*.md`. Non-section headings in
  these files (including volume `H1` titles, `Contents`, and topic wrapper headings) must not start with
  a number, so they never register a spurious section number.
- Keep the `Previous · Index · Next` chain and this directory table in the same order.
- Run `python3 reverse/scripts/verify_doc_claims.py --fast` and `markdownlint-cli2` on
  `docs/RE-EUPHORIA.md`, `docs/reverse/*.md`, and `reverse/README.md`. Full verification modes, evidence
  write safety, CI rules, and end-to-end replay / VM differencing status are in
  [§17.4](reverse/21-reproduction-setup-and-evidence.md#174-verifying-the-documentation-against-the-engine)–[§17.6](reverse/21-reproduction-setup-and-evidence.md#176-what-runs-in-pre-commit-and-public-ci).
  Switch port execution priorities belong in [`GOAL-2.0.md`](GOAL-2.0.md).
