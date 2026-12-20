# YU-RIS 0.474 Engine Internals — Reverse-Engineering Reference for the Switch Port

Authoritative semantic reference for the two YU-RIS 0.474 builds behind *Euphoria HD Remaster*:

- **SDK build (2012)** — `システム/yu-ris.exe` (`yu-ris.exe`)
- **Game build (2014)** — `game/euphoriaHD.exe` (`euphoriaHD.exe`)

Wherever the two builds differ — handler addresses or slots, struct offsets, keyword slots or range
kinds, kernels, or save headers — **both values are stated** (in an `SDK / game` pair `A / B` means SDK
`A` and game `B`). The game build governs Euphoria gameplay behavior; the SDK build cross-checks formulas
and structures.

## How this reference is organized

The reference is organized into eight volumes under `docs/reverse/` (seven subsystem
volumes plus the reproduction and verification guide).
**Section numbers (`§0`–`§17`, including `§x.y` and `§x.y.z`) are global and unique across the volumes**,
so a cross-reference like `§7.6.1` unambiguously identifies one section in one volume.

| Volume file (under `docs/reverse/`) | Global sections | Contents |
| --- | --- | --- |
| [`reverse/01-binaries-and-layout.md`](reverse/01-binaries-and-layout.md#0-scope-evidence-grades-and-binaries-s) | §0–§2 | Binaries, Evidence Grades, Address Maps, and Data Layouts |
| [`reverse/02-commands-and-vm.md`](reverse/02-commands-and-vm.md#3-command-slots-handler-tables-and-containers-s-u-c) | §3–§6 | Command Schema, Argument Decoder, Main Loop, and Flow/Task VM |
| [`reverse/03-graphics-commands.md`](reverse/03-graphics-commands.md#7-graphics-commands-s-u-c-p) | §7 | Graphics Commands (`CG`, `CGACT`, `CGEND`, `CGINFO`, Pixel Kernels, `FONT`) |
| [`reverse/04-rendering-and-compositor.md`](reverse/04-rendering-and-compositor.md#8-rendering-dirty-rectangles-compositor-and-presentation-s-u-p) | §8 | Rendering, Dirty Rectangles, Blend Modes, and Compositors |
| [`reverse/05-save-corpus-and-port.md`](reverse/05-save-corpus-and-port.md#9-save-and-thumbnails-s-u-c-p) | §9–§14 | `SAVE`/`LOAD`, Corpus Statistics, SDK Manual, Port Mapping, and Method |
| [`reverse/06-semantics-and-boundaries.md`](reverse/06-semantics-and-boundaries.md#15-cross-build-semantics-boundaries-and-port-contracts-s-u-c-p) | §15 | Cross-Build Semantics, Expression/LET Boundaries, Sysvars, and Remaining Commands |
| [`reverse/07-cross-build-and-error-reference.md`](reverse/07-cross-build-and-error-reference.md#16-cross-build-differences-and-error-semantics-s-u-c-p) | §16 | Cross-Build Differences, Error/Return/Stop Semantics Summary Tables |
| [`reverse/08-reproducing-and-verification.md`](reverse/08-reproducing-and-verification.md#17-reproducing-and-verification-s-u-c-p) | §17 | Reproducing, Bootstrap, Verification Modes, Wine in Docker, SMT, Mutation Audit, and Evidence Policy |

## Reader routes by task

Jump straight to the reference section for common porting and verification tasks:

- **Cross-build differences vs verified invariants** (`SDK` vs `game` schema, slots, `LINT2`, `1.28`
  `MATH3D` scale, MMX blend differences, and tested identical behavior): [`§16.1`](reverse/07-cross-build-and-error-reference.md#161-sdk--game-differences-and-verified-invariants-s-u-c-p)
- **Whether the current command runs after an error and when scheduling stops** (B-type vs A-type decoder
  paths, six-class error table, four-reporter stop-byte matrix): [`§16.2`](reverse/07-cross-build-and-error-reference.md#162-error-reporting-handler-return-values-and-scheduler-stop-semantics-s-u-c)
- **Index-space conversions** (`opcode`, `cmd_slot`, `kw_index`, `kw_pos`, `var_slot` — including `TASK`
  `77`/`78` vs YSTB `opcode` `78`): [`§1.1` index-space
  vocabulary](reverse/01-binaries-and-layout.md#11-vm-decoder-and-task-globals-s)
- **Bootstrap the environment and verify the documentation yourself** (venv, exes, extraction,
  verification modes, Docker Wine, SMT, mutation audit, evidence policy):
  [`§17`](reverse/08-reproducing-and-verification.md#17-reproducing-and-verification-s-u-c-p)
- **Port contract and layering boundaries** (`SAVE` vs port full-game snapshot vs `SCRIPTPOS` snapshot,
  port policy boundaries): [`§13`](reverse/05-save-corpus-and-port.md#13-implications-for-the-switch-port-including-the-emergency-screen-s-u-c-p),
  [`§15.5`](reverse/06-semantics-and-boundaries.md#155-remaining-uncovered-items-and-explicit-boundaries-s-u-c-p),
  and [`§9.2`](reverse/05-save-corpus-and-port.md#92-port-owned-full-game-snapshot-contract-p)

## Evidence grades (summary)

Full rules and binary artifact hashes are in [`docs/reverse/01-binaries-and-layout.md`](reverse/01-binaries-and-layout.md#0-scope-evidence-grades-and-binaries-s)
(§0.1–§0.2). Every engine-behavior claim carries one or more grades:

- **`[S]` Static** — proven in disassembly, PE layout, or binary schema/script container parsing
  (instruction addresses given for the build(s) named).
- **`[U]` Unicorn** — real engine machine code executed under Unicorn with recorded state, pixel, or
  error outputs in `reverse/evidence/*.json` or reproduced by a read-only script in `reverse/scripts/`
  (default run never writes `reverse/evidence/`). Stated for both builds only when game-run evidence
  exists; otherwise labeled SDK.
- **`[C]` Corpus** — observed in Euphoria’s 588 compiled YSTB script bodies (`ystNNNNN.ybn`, `pc`/line
  and/or counts). Static bytecode observation, never by itself promoted to runtime reachability.
- **`[M]` Manual** — SDK Japanese HTML manual intent (`マニュアル/YU-RIS/html/`), cited for intent only and
  never overriding `[S]`/`[U]`.
- **`[P]` Port source / contract** — Switch port Rust source, configuration, tests, or deliberate port
  policy (`crates/`), kept distinct from original-engine behavior.

Cross-oracle reinforcement evidence (`[U]` machine-code execution and `[S]` instruction models) uses
three complementary sources described in
[`§0.1`](reverse/01-binaries-and-layout.md#01-evidence-grades-and-discipline): Wine execution of the
unmodified x86 machine code inside a `linux/amd64` container (`reverse/wine/`, cross-checked against
Unicorn on identical memory inputs), Z3 bit-vector proofs of integer formulas translated from the
instruction stream, and a standard-library-only parser/formula re-implementation
(`reverse/scripts/independent_recompute.py`). Wine runs verify behavior on Wine's Windows API
implementation, not on Microsoft's official Windows kernel.

## Section directory

Every numbered section and subsection in its containing volume (all links carry `#` anchors):

### §0–§2 — [`01-binaries-and-layout.md`](reverse/01-binaries-and-layout.md#0-scope-evidence-grades-and-binaries-s)

- **[`§0`](reverse/01-binaries-and-layout.md#0-scope-evidence-grades-and-binaries-s)** — . Scope,
  evidence grades, and binaries
  - [`§0.1`](reverse/01-binaries-and-layout.md#01-evidence-grades-and-discipline) — Evidence grades and
    discipline
  - [`§0.2`](reverse/01-binaries-and-layout.md#02-binary-and-schema-artifacts-s) — Binary and schema
    artifacts
- **[`§1`](reverse/01-binaries-and-layout.md#1-address-map-sdk--game-s)** — . Address map (SDK ↔ game)
  - [`§1.1`](reverse/01-binaries-and-layout.md#11-vm-decoder-and-task-globals-s) — VM, decoder, and task
    globals
  - [`§1.2`](reverse/01-binaries-and-layout.md#12-graphics-text-save-and-worker-globalsfunctions-s) —
    Graphics, text, save, and worker globals/functions
- **[`§2`](reverse/01-binaries-and-layout.md#2-data-structures-s-u-c)** — . Data structures
  - [`§2.1`](reverse/01-binaries-and-layout.md#21-task-context-ctx-s-u-c) — Task context (ctx)
  - [`§2.2`](reverse/01-binaries-and-layout.md#22-layer-node-and-image-object-s) — Layer node and image
    object [S]
  - [`§2.3`](reverse/01-binaries-and-layout.md#23-variable-ysvr-and-label-yslb-records-s) — Variable
    (YSVR) and label (YSLB) records [S]

### §3–§6 — [`02-commands-and-vm.md`](reverse/02-commands-and-vm.md#3-command-slots-handler-tables-and-containers-s-u-c)

- **[`§3`](reverse/02-commands-and-vm.md#3-command-slots-handler-tables-and-containers-s-u-c)** — .
  Command slots, handler tables, and containers
  - [`§3.1`](reverse/02-commands-and-vm.md#31-complete-dual-command-and-handler-table-slots-0103-s) —
    Complete dual command and handler table (slots 0–103) [S]
  - [`§3.2`](reverse/02-commands-and-vm.md#32-keyword-indices-flag-vs-kind-and-schema-differences-s-u-c)
    — Keyword indices, flag vs kind, and schema differences [S, U, C]
  - [`§3.3`](reverse/02-commands-and-vm.md#33-script-variable-and-label-containers-s-c) — Script,
    variable, and label containers [S, C]
- **[`§4`](reverse/02-commands-and-vm.md#4-argument-decoding-s-u-c)** — . Argument decoding
  - [`§4.1`](reverse/02-commands-and-vm.md#41-keyword-range-kinds-and-float-to-int-conversion-s-u-c) —
    Keyword range kinds and float-to-int conversion
- **[`§5`](reverse/02-commands-and-vm.md#5-main-loop-wait-and-the-text-engine-s-u-c-p)** — . Main loop,
  WAIT, and the text engine
- **[`§6`](reverse/02-commands-and-vm.md#6-control-flow-and-task-scheduler-s-u-p)** — . Control flow and
  task scheduler
  - [`§6.1`](reverse/02-commands-and-vm.md#61-flow-commands-s-u-p) — Flow commands
  - [`§6.2`](reverse/02-commands-and-vm.md#62-task-scheduler-transitions-s-u) — Task scheduler
    transitions

### §7 — [`03-graphics-commands.md`](reverse/03-graphics-commands.md#7-graphics-commands-s-u-c-p)

- **[`§7`](reverse/03-graphics-commands.md#7-graphics-commands-s-u-c-p)** — . Graphics commands
  - [`§7.1`](reverse/03-graphics-commands.md#71-cg-create--update-s-u) — CG (create / update)
    - [`§7.1.1`](reverse/03-graphics-commands.md#711-ea-pending-to-live-state-machine-s-u) — E/A
      pending-to-live state machine
    - [`§7.1.2`](reverse/03-graphics-commands.md#712-id-path-normalization-s-u) — ID path normalization
  - [`§7.2`](reverse/03-graphics-commands.md#72-cgend-s-u) — CGEND
  - [`§7.3`](reverse/03-graphics-commands.md#73-cgact--fixed-priority-and-one-pixel-operation-s-u-c-p) —
    CGACT — fixed priority and one pixel operation
  - [`§7.4`](reverse/03-graphics-commands.md#74-image-op-dispatcher-0x429f19-sdk--0x4299a1-game-s-u) —
    Image-op dispatcher 0x429f19 (SDK) / 0x4299a1 (game)
  - [`§7.5`](reverse/03-graphics-commands.md#75-merge-and-merge2-kernels-s-u) — MERGE and MERGE2 kernels
  - [`§7.6`](reverse/03-graphics-commands.md#76-transition-and-transition2-s-u-p) — TRANSITION and
    TRANSITION2
    - [`§7.6.1`](reverse/03-graphics-commands.md#761-transition-0x436228-sdk--0x435d1c-game-s-u-p) —
      TRANSITION (0x436228 SDK / 0x435d1c game)
    - [`§7.6.2`](reverse/03-graphics-commands.md#762-transition2-0x4363f4-sdk--0x435eec-game-s-u-p) —
      TRANSITION2 (0x4363f4 SDK / 0x435eec game)
  - [`§7.7`](reverse/03-graphics-commands.md#77-rectpaint-family-s-u) — RECTPAINT family
  - [`§7.8`](reverse/03-graphics-commands.md#78-tone-kernels-meido-akarusa-reverse-saido-s-u-c-p) — Tone
    kernels (MEIDO, AKARUSA, REVERSE, SAIDO)
    - [`§7.8.1`](reverse/03-graphics-commands.md#781-saido-kernel-formula-s-u) — SAIDO kernel formula
    - [`§7.8.2`](reverse/03-graphics-commands.md#782-reachability-vectors-and-conclusion-u-c) —
      Reachability vectors and conclusion
  - [`§7.9`](reverse/03-graphics-commands.md#79-size-resize-and-rotation-kernels-s-u-c) — Size, resize,
    and rotation kernels
    - [`§7.9.1`](reverse/03-graphics-commands.md#791-resize-and-img0x99-remalloc-s-u) — RESIZE and
      img+0x99 (REMALLOC)
    - [`§7.9.2`](reverse/03-graphics-commands.md#792-size-and-size2-allocation-and-sampling-s-u) — SIZE
      and SIZE2 allocation and sampling
    - [`§7.9.3`](reverse/03-graphics-commands.md#793-size44-mode-44-integer-box-filter-s-u) — SIZE4=4
      (mode 44) integer box filter
    - [`§7.9.4`](reverse/03-graphics-commands.md#794-size41-mode-41-partial-supersampler-s-u) — SIZE4=1
      (mode 41) partial supersampler
    - [`§7.9.5`](reverse/03-graphics-commands.md#795-rotation1-and-rz-data-flow-s-u-c) — ROTATION=1 and
      RZ data flow
  - [`§7.10`](reverse/03-graphics-commands.md#710-cgacttext-and-font-s-u-c) — CGACT[TEXT] and FONT
    - [`§7.10.1`](reverse/03-graphics-commands.md#7101-font-slots-glyph-metrics-and-cache-invalidation-s-u-c)
      — FONT slots, glyph metrics, and cache invalidation
    - [`§7.10.2`](reverse/03-graphics-commands.md#7102-cginfo-pixel-queries-color-and-trim-s-u) — CGINFO
      pixel queries (COLOR and TRIM)
  - [`§7.11`](reverse/03-graphics-commands.md#711-other-cgact-pixel-filters-and-sub-region-rules-mono-mosaic-trim-blur-raster-flips-s-u-p)
    — Other CGACT pixel filters and sub-region rules

### §8 — [`04-rendering-and-compositor.md`](reverse/04-rendering-and-compositor.md#8-rendering-dirty-rectangles-compositor-and-presentation-s-u-p)

- **[`§8`](reverse/04-rendering-and-compositor.md#8-rendering-dirty-rectangles-compositor-and-presentation-s-u-p)**
  — . Rendering: dirty rectangles, compositor, and presentation
  - [`§8.1`](reverse/04-rendering-and-compositor.md#81-dirty-rect-propagation-u) — Dirty-rect propagation
  - [`§8.2`](reverse/04-rendering-and-compositor.md#82-d3d9-presenter-blend-modes-mode-s-u) — D3D9
    presenter blend modes (MODE)
  - [`§8.3`](reverse/04-rendering-and-compositor.md#83-cpu-scene-compositor-frame-timing-and-sampler-states-s-u-p)
    — CPU scene compositor, frame timing, and sampler states
    - [`§8.3.1`](reverse/04-rendering-and-compositor.md#831-real-pipeline-s-u) — Real pipeline
    - [`§8.3.2`](reverse/04-rendering-and-compositor.md#832-composition-rules-group-canvases-and-z-order-u)
      — Composition rules, group canvases, and Z order
    - [`§8.3.3`](reverse/04-rendering-and-compositor.md#833-integer-cpu-blend-kernels-and-build-differences-u)
      — Integer CPU blend kernels and build differences
    - [`§8.3.4`](reverse/04-rendering-and-compositor.md#834-explicit-port-contracts-vs-closed-items-s-u-p)
      — Explicit port contracts vs closed items
  - [`§8.4`](reverse/04-rendering-and-compositor.md#84-mask-transitions-cgttidta-in-cpu-compositor-s-u-p)
    — Mask transitions CG[T/TID/TA] in CPU compositor
  - [`§8.5`](reverse/04-rendering-and-compositor.md#85-cginfo-hit-testing-and-keyword-slots-u) — CGINFO
    hit testing and keyword slots

### §9–§14 — [`05-save-corpus-and-port.md`](reverse/05-save-corpus-and-port.md#9-save-and-thumbnails-s-u-c-p)

- **[`§9`](reverse/05-save-corpus-and-port.md#9-save-and-thumbnails-s-u-c-p)** — . SAVE and thumbnails
  - [`§9.1`](reverse/05-save-corpus-and-port.md#91-load-restores-one-variable-or-one-layer-image-s-u-c) —
    LOAD restores one variable or one layer image
  - [`§9.2`](reverse/05-save-corpus-and-port.md#92-port-owned-full-game-snapshot-contract-p) — Port-owned
    full-game snapshot contract
- **[`§10`](reverse/05-save-corpus-and-port.md#10-six-semantic-questions--final-answers-s-u-c)** — . Six
  semantic questions — final answers
- **[`§11`](reverse/05-save-corpus-and-port.md#11-euphoria-corpus-statistics-s-u-c-p)** — . Euphoria
  corpus statistics
  - [`§11.1`](reverse/05-save-corpus-and-port.md#111-why-the-settings-screen-produces-many-empty-renders-c-s-p)
    — Why the settings screen produces many "empty renders"
- **[`§12`](reverse/05-save-corpus-and-port.md#12-sdk-manual-essentials-m)** — . SDK manual essentials
- **[`§13`](reverse/05-save-corpus-and-port.md#13-implications-for-the-switch-port-including-the-emergency-screen-s-u-c-p)**
  — . Implications for the Switch port, including the emergency screen
  - [`§13.1`](reverse/05-save-corpus-and-port.md#131-emergency-camouflage-screen-verified-script-flow-and-port-mapping-c-p)
    — Emergency (camouflage) screen: verified script flow and port mapping
- **[`§14`](reverse/05-save-corpus-and-port.md#14-method-and-reproduction-s)** — . Method and
  reproduction

### §15 — [`06-semantics-and-boundaries.md`](reverse/06-semantics-and-boundaries.md#15-cross-build-semantics-boundaries-and-port-contracts-s-u-c-p)

- **[`§15`](reverse/06-semantics-and-boundaries.md#15-cross-build-semantics-boundaries-and-port-contracts-s-u-c-p)**
  — . Cross-build semantics, boundaries, and port contracts
  - [`§15.1`](reverse/06-semantics-and-boundaries.md#151-verified-0474-invariants-against-common-engine-assumptions-s-u-c-p)
    — Verified 0.474 invariants against common engine assumptions
  - [`§15.2`](reverse/06-semantics-and-boundaries.md#152-game-build-verification-of-remaining-handlers-s-u-p)
    — Game-build verification of remaining handlers
  - [`§15.3`](reverse/06-semantics-and-boundaries.md#153-expression-evaluator-and-tag-machine-s-u-c-p) —
    Expression evaluator and tag machine
    - [`§15.3.1`](reverse/06-semantics-and-boundaries.md#1531-aot-numeric-and-nesting-boundaries-s-u-c-p)
      — AOT numeric and nesting boundaries
  - [`§15.4`](reverse/06-semantics-and-boundaries.md#154-system-variable-root-writes-24-dedicated-stores-s-u-c)
    — System-variable root writes (24 dedicated stores)
    - [`§15.4.1`](reverse/06-semantics-and-boundaries.md#1541-generic-input-counter-writes-51-roots-s-u-c)
      — Generic input-counter writes (51 roots)
    - [`§15.4.2`](reverse/06-semantics-and-boundaries.md#1542-complete-let-dispatch-and-read-back-u) —
      Complete LET dispatch and read-back
    - [`§15.4.3`](reverse/06-semantics-and-boundaries.md#1543-input-counter-event-loop-u) — Input-counter
      event loop
  - [`§15.5`](reverse/06-semantics-and-boundaries.md#155-remaining-uncovered-items-and-explicit-boundaries-s-u-c-p)
    — Remaining uncovered items and explicit boundaries
  - [`§15.6`](reverse/06-semantics-and-boundaries.md#156-corpus-driven-command-audit-and-remaining-command-semantics-s-u-c-p)
    — Corpus-driven command audit and remaining command semantics
    - [`§15.6.1`](reverse/06-semantics-and-boundaries.md#1561-the-remaining-command-suite-run_p2_remaining_commandspy-u-s)
      — The remaining-command suite (run_p2_remaining_commands.py)
    - [`§15.6.2`](reverse/06-semantics-and-boundaries.md#1562-scriptpos-ctx-serializer-pair-taskinfo-write-task-read-and-exact-gosub-depth-bounds-s-u-c)
      — SCRIPTPOS ctx serializer pair (TASKINFO write, TASK read) and exact GOSUB depth bounds
  - [`§15.7`](reverse/06-semantics-and-boundaries.md#157-x87-control-word-of-the-running-engine-s-u) —
    x87 control word of the running engine
  - [`§15.8`](reverse/06-semantics-and-boundaries.md#158-dialog-and-_-text-out-s-u-c-p) — DIALOG and _
    text-out
  - [`§15.9`](reverse/06-semantics-and-boundaries.md#159-window-and-windowinfo-s-u-c-p) — WINDOW and
    WINDOWINFO

### §16 — [`07-cross-build-and-error-reference.md`](reverse/07-cross-build-and-error-reference.md#16-cross-build-differences-and-error-semantics-s-u-c-p)

- **[`§16`](reverse/07-cross-build-and-error-reference.md#16-cross-build-differences-and-error-semantics-s-u-c-p)**
  — . Cross-build differences and error semantics
  - [`§16.1`](reverse/07-cross-build-and-error-reference.md#161-sdk--game-differences-and-verified-invariants-s-u-c-p)
    — SDK / game differences and verified invariants
  - [`§16.2`](reverse/07-cross-build-and-error-reference.md#162-error-reporting-handler-return-values-and-scheduler-stop-semantics-s-u-c)
    — Error reporting, handler return values, and scheduler stop semantics

### §17 — [`08-reproducing-and-verification.md`](reverse/08-reproducing-and-verification.md#17-reproducing-and-verification-s-u-c-p)

- **[`§17`](reverse/08-reproducing-and-verification.md#17-reproducing-and-verification-s-u-c-p)**
    — Reproducing and verification
  - [`§17.1`](reverse/08-reproducing-and-verification.md#171-prerequisites)
    — Prerequisites
  - [`§17.2`](reverse/08-reproducing-and-verification.md#172-providing-the-two-executables)
    — Providing the two executables
  - [`§17.3`](reverse/08-reproducing-and-verification.md#173-bootstrap-and-automatic-extraction)
    — Bootstrap and automatic extraction
  - [`§17.4`](reverse/08-reproducing-and-verification.md#174-verifying-the-documentation-against-the-engine)
    — Verifying the documentation against the engine
  - [`§17.5`](reverse/08-reproducing-and-verification.md#175-running-and-updating-evidence-suites-safely)
    — Running and updating evidence suites safely
  - [`§17.6`](reverse/08-reproducing-and-verification.md#176-what-runs-in-pre-commit-and-public-ci)
    — What runs in pre-commit and public CI
  - [`§17.7`](reverse/08-reproducing-and-verification.md#177-known-external-boundaries)
    — Known external boundaries
  - [`§17.8`](reverse/08-reproducing-and-verification.md#178-wine-in-docker-w1-w2-real-dialogboxparama-and-image-audit-s-u)
    — Wine in Docker (W1, W2, real DialogBoxParamA, and image audit)
  - [`§17.9`](reverse/08-reproducing-and-verification.md#179-smt-proofs-mutation-audit-independent-oracle-coverage-and-binding-audits-s-u)
    — SMT proofs, mutation audit, independent oracle, coverage, and binding audits
  - [`§17.10`](reverse/08-reproducing-and-verification.md#1710-cross-oracle-verification-boundaries-and-unverified-items-s-u)
    — Cross-oracle verification boundaries and unverified items

## Current verification status and boundaries

This section records the maintained closeout status for the reverse-engineering reference. It does not
introduce another section-numbering scheme; semantic claims belong in the numbered volumes above, while
Switch execution priorities belong in [`GOAL-2.0.md`](GOAL-2.0.md).

### Status

| Area | Status | Current fact |
| --- | --- | --- |
| Evidence closure and game-build execution | Established | Command, rendering, kernel, VM, text, window, media, and save suites run on the SDK build and, where supported, `--game` on `euphoriaHD.exe`. Game addresses and structure offsets come from `map_sdk_to_game.py`, `map_normalized.py`, and `game_map.py`. Evidence files and Rust consumers are listed in [`reverse/README.md`](../reverse/README.md); `check_evidence_links.py` audits current consumers. |
| Command, kernel, and compositor coverage | Closed | The volumes above carry explicit evidence grades (`[S]`/`[U]`/`[C]`/`[M]`/`[P]`). All 104 commands decode on the game decoder, 31 evaluator tags are exercised, and all corpus `(command, keyword_set)` pairs are classified (`corpus_unreachable.json` is empty). |
| Replay oracle: layer state, queries, strict pixels | Closed on 16 scenarios | The 16 recorded scenarios have zero harness faults and zero layer/row divergence on both builds. Game-build strict pre-GDI RGB frames match on all 16; SDK differs only on the documented 127 kernel-build frames in 13 scenarios. |
| VM task-loop differencing | Established | Scheduler-level and scenario-level harnesses compare per-command task/wait/depth/store fingerprints. The first `SYSTEM_START` frame through its first real `WAIT` is verified across port, SDK, and game for 1,920,692 commands; the input/timer timeline and later multi-task graph are verified for the first 3,000,000 commands. |

### Verification rules

- Rust tests read committed evidence through `yu-test-support`; production sources do not read direct
  `reverse/evidence` paths or use hand-copied expected numbers.
- When SDK and game outputs agree, tests assert exact parity against the base evidence. Legitimate
  build-specific differences use explicit `*_game` and `*_game_diff.*` files.
- `reverse/SHA256SUMS` tracks curated reverse-engineering sources and evidence. Update it whenever
  intentionally changing tracked files under `reverse/`, then run `cd reverse && shasum -a 256 -c SHA256SUMS`.
- New traces or input paths must first establish zero harness faults and zero layer/row divergence before
  strict pixel comparisons are added.
- Faulted runs, exception-continued runs, skipped commands, and stubbed commands are never valid passes.

### Verified closeout details

- Full `SYSTEM_START` boot through `SYSTEM` `s9@121 WAIT` is identical across port, SDK, and game for
  1,920,692 commands. The chain SHA-256 is
  `4517df8b4f309ecd71e2d73f7bfad6885a02cbff125f8565314bf4a17e5e7a1f`.
- The eight-frame input/timer timeline and five-task graph are identical across all 3,000,000 command
  rows. The chain SHA-256 is
  `21d6edab430a56018e40fbf8bc516d47a7c40bce1a82fae23f8bd063aaf64a58`.
- The declared `MATH POW` cache boundary is user array slot `1146`; only indices `15..18` differ because
  the native Borland x87 `pow` and host `f64::powf` round differently. All other 1,691 store slots and
  task/flow fields are compared bit-for-bit.
- Query parity is exact for integer `CGINFO`/`WINDOWINFO` values and `WINDOWINFO[CAPTION]`; `FONTINFO`
  environment fields, window focus, and string results remain explicitly classified environment-dependent.
- Fixed-seed kernel, scheduler, navigation/input differential tests and delta-debugging minimization are
  committed as deterministic regression vectors.

### Remaining closeout work

- Add new recorded traces or input paths only after establishing the same zero-fault, zero-layer/row-
  divergence baseline, then add strict pixel comparisons for the newly covered frames.

### Reachable scope and non-comparable categories

Strict pixel comparison applies only to fault-free frames with identical layer tables and rows, before
Windows GDI text pixels make the frame non-comparable. Categories outside strict pixel acceptance remain
explicitly classified as `pixel_not_comparable` or `structural-only`:

- GDI text and font pixels: real handlers, metrics, cache, layout, call order, and glyph blit rules run
  with declared GDI stubs; Windows GDI glyph rasterization is not compared.
- Video and movie pixels: `MOVIE`, `YMV`, metadata, queries, and layer structure are covered; decoded
  video frames are structural-only.
- Window-system chrome: window commands and queries are verified; OS desktop/compositor chrome pixels
  are not compared.
- GPU output: `wgpu` runs the exact integer row kernels (`exact compose` compute pass in
  `crates/yu-render/src/wgpu/exact_compose.rs` with `engine_row_lib.wgsl` / `engine_row_dispatch.wgsl`)
  and is checked against `soft` (`SoftRenderer`) with **0 pixel tolerance** on scene layer composition
  (`wgpu_exact_compositor_matches_soft_composited_frames`,
  `wgpu_exact_compositor_matches_soft_on_carry_and_subpixel_stress`), plus recorded game capture evidence
  (`gpu_screen_blend_pixels`, `gpu_normal_mmx_matches_game_capture_within_fixed_pipeline_rounding` — the
  latter's test name is historical, its comparison tolerance is `0` as well).

External Windows/Wine GDI reference frames and decoded movie pixel oracles are outside acceptance
criteria. The port contract, independent formulas, Unicorn vectors, and real game replay define the
maintained verification boundary.

### Validation and change order

After changing evidence, harness scripts, or documentation, run the standard checks from the repository
root or from `reverse/` as indicated by each command:

```sh
python3 reverse/scripts/verify_doc_claims.py --fast
python3 reverse/scripts/check_evidence_links.py
(cd reverse && shasum -a 256 -c SHA256SUMS)  # on Linux: (cd reverse && sha256sum -c SHA256SUMS)
```

The two older helpers below are hash-tracked in `reverse/SHA256SUMS` but are **not** run by pre-commit or
CI `--fast`, and have extra prerequisites or side effects — inspect before running:

- `python3 reverse/scripts/check_doc_refs.py --reverse` (add `--strict-paths` for strict `.rs` repo
  paths): requires `pefile` in practice — without `pefile` it crashes with `UnboundLocalError` on
  `work_root` (`reverse/scripts/check_doc_refs.py` line 198) because `from paths import work_root` is
  inside the `try` block guarded by `import pefile`. Even with `pefile`, it spawns one `find` and one
  `grep` per referenced name and treats backticked historical filenames (e.g. `helpers/math3d.rs`, which
  now points to `crates/yu-vm/src/vm/handlers/media_info/math3d.rs`) as live lookups; see `§17.7` for
  its exact path-resolution rules.
- `python3 reverse/scripts/check_game_addresses.py` (requires `pefile` via `uc_cgact_game` and
  `unicorn`): **writes** `reverse/evidence/sdk_game_address_check.json` (tracked by `SHA256SUMS`), so
  running it modifies `reverse/evidence/` and requires regenerating `SHA256SUMS` afterward if its output
  changed. It is not a read-only documentation guard.

For code changes, also run (Rust checks read evidence through `yu-test-support` and do not write
`reverse/evidence/`):

```sh
cargo check --profile fast --locked --tests --workspace
cargo test --profile fast --locked --workspace --tests
```

For each semantic change, update the relevant volume with evidence grades and addresses, add or update
both-build Unicorn evidence where supported, add the Rust consumer through `yu-test-support`, fix the port
when behavior differs, record any 2.0 impact in [`GOAL-2.0.md`](GOAL-2.0.md) §Ⅰ, update `reverse/SHA256SUMS`,
and run the guards above. Large traces and raw dumps remain outside version control.
