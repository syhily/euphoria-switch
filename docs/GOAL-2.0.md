# Switch 2.0.0 Development Goal · 0.474 Architecture Baseline / G055

Sole execution entry point. The goal is a fixed-game Nintendo Switch 2.0.0 port: normal scripts 100% AOT, graphics commands with one authoritative execution path, long-lived resource reuse with stable reclamation, and conformance with [technical and release acceptance](RENDER-2.0.md). Unexplained regressions are zero; except for the release hard gates stated here, optimization targets do not justify cutting correctness work.

## Remaining and planned acceptance items

- **Release random replay**: re-run release-tier `[40510000,50510000)` (10,000,000 cases) on the current tree and record a passing result. The previous run on the G054q tree failed at seed 47118280 because scaling reuse keyed on a recycled buffer address; the fix is in the current tree and this range must be rerun.
- **Release build verification**: rebuild default and AOT ARM64/NSP artifacts on the current tree, record hashes, and verify same-package four-combination replay, default replay, and same-package save/load on the current tree.
- **Switch hardware acceptance**: complete the S1 hardware checklist in `RENDER-2.0.md` and collect device measurements.
- **Performance closure**: backfill initialization / first-exit / reopen `≤30/25/35 ms` evidence from local and hardware measurements; verify the initialization reduction `≥50%` versus `1.1.0` (`c145a33`) and native dynamic share `≥95%`. These final landing checks are still open even where intermediate measurements reached a target.
- **Reverse-side pending vector**: determine whether an implicit layer set with no `SX/SY` is drawn by the engine. The port currently treats it as a visible viewport-sized group, while the matrix excludes it from scope; add the game-build vector and align both.
- **Unresolved observation**: one `capped-unfused` replay exited 101 under triple concurrency (Docker build, release random replay, and replay); output was not captured and 15 subsequent replays did not reproduce it. Retain for investigation if it recurs.
- **Remaining single-path cleanup**: text-layer source `SIZE`/`RECTPAINT` and screen `COPY2` log readers still request composed pixels from the renderer; return them to GfxState as frozen versions and retire the remaining legacy readers without changing observable results.

## Fixed scope and evidence

1. The target semantics are the **YU-RIS 0.474 game build used by Euphoria HD Remaster**. `[S]/[U]` in `RE-EUPHORIA.md` are proven behavior, `[C]` determines actual priorities, `[M]` only explains intent, and `[?]` must not be written as proven fact.
2. Do not perform Windows runtime, micro-script, screenshot, or GDI differential verification, and do not list them as external release gaps. Reverse-engineered formulas are verified with independent mathematical references and Unicorn vectors; the actual game is accepted with fixed inputs, keyframes, CGINFO, save/load, and long-run replay.
3. RESIZE fill, BNO/FONT, both SIZE2 rounding paths, SIZE4, SAIDO, and ROTATION=1 are closed by static disassembly/Unicorn evidence; see `RE-EUPHORIA.md §7.7b–§7.9a`. Compiled corpus only provides evidence at SAIDO SET=32/128 and RZ=0, but SD/RZ saves are not clamped, and high gain/ROTATION are reachable-by-state and must remain. Absolute unreachability requires a complete official execution trace. ROTATION RZ can be written by effects and saved, so it cannot be proven unreachable. The original has no pre-baked bitmap atlas; this port's proportional/bitmap font layout and rasterization are an independent contract, verified by layout properties and manually approved keyframes rather than Windows GDI pixel equality.
4. Preserve existing general capabilities; TRANSITION2, RID, unused shader blends, and other functions absent from the corpus are not scheduled for new 2.0.0 adaptation. If real replay hits missing semantics, reopen the corresponding item immediately.
5. The normal Switch path uses only build-time AArch64 AOT: no JIT, dynamic executable memory, or runtime re-lowering. 2.0.0 is unreleased and does not preserve old archives, save files, or AOT ABIs; same-version save/load must restore recoverable state exactly.

## Fixed architecture

Four deep modules reuse existing crates, with small stable interfaces and complex semantics kept in implementations; do not move directories or add parallel production pipelines.

- **Script Compiler / Runtime**: build time performs decoding, parameter binding, control-flow validation, and portable IR generation; generates native control flow, variables, and host calls. Runtime maintains only 0.474 tasks, IF/LOOP/GOSUB, variables, scheduling, and graphics state. Native code updates the same observable state at the same command boundaries.
- **Asset Runtime**: provides immutable RGBA, dimensions, and load state keyed by content key and generation; measures read, decode, and upload separately. `CG[FILE]` always publishes a new layer version and performs the required reset, but fixed assets may reuse decoded pixels; do not decode repeatedly or cache results by writable layer identity.
- **Surface Runtime**: one current logical version per layer; command time freezes all inputs, parameters, and order and publishes results. Copy-on-write, immutable old versions, empty surfaces, text pixels, group dependencies, and synchronous reads share one ownership model. Separate physical allocation from logical publication; deferred results must be recoverable.
- **GPU Renderer**: consumes only frozen versions and ordered Composite work, owning local invalidation, batched encoding, final composition, readback, and post-completion reclamation. It does not reinterpret CG semantics, look up current sources by layer name, or expand history. The independent CPU reference is for tests only; the software production path is retired per H1–H4.

## Execution queue

### Ⅰ · 0.474 correctness closeout (remaining)

1. **Single-path cleanup**: complex children are evaluated independently, static subtrees cached, local versions propagate invalidation to ancestors; delete affected old logs, replay paths, duplicate state, and full-screen hashes. Return renderer-composed text/screen pixels as frozen GfxState versions. Exit the phase with X1/X6, H1–H4, C1–C4, E1–E8, and real settings/button/font/save replays.
2. **Pending correctness evidence**: close the implicit-layer-set `SX/SY` question with a game-build vector and align port/matrix behavior.

### Ⅱ · A4/A5/A8 script and initialization performance

Deepen AOT by measured corpus benefit rather than native block count alone:

1. **Button and path hotspots**: fuse `_inttostr`, integer-to-decimal conversion, string concatenation, and layer path normalization; intern stable strings/paths and prebind CG/CGACT parameters and source/target slots. Preserve script text edits, errors, and load recovery semantics; remove per-frame temporary strings and duplicate lookups.
2. **Initialization and resources**: build-time resource set and first-use order, pre-read/pre-decode before first use, budgeted upload; FILE rebinding reuses only immutable decode results and does not cache writable layers or skip commands. Lightweight empty/solid representations, batch CGEND, and local invalidation jointly reduce settings-toggle slow frames.
3. **Complete native control flow**: break/continue IF/LOOP depth restoration, nested backedges, static GOSUB/RETURN, GO label depth, and task yields; then induction variables, cross-fragment forwarding/CSE/DCE. LOOP=-2, over-deep break/continue, and 4 KiB string overflow must distinguish valid semantics from original memory corruption per `RE-EUPHORIA.md §15.3a`. Materialize before merges, aliases, exceptions, yields, saves, and host barriers.
4. **System variables and numeric boundaries**: the 75 root writes split into 24 dedicated stores and 51 generic input-counter writes. Dedicated stores clear/set empty strings through dedicated setters that clear window events, menu codes, keyboard/mouse latches, or text context without triggering window/menu commands, clearing layers, or rebuilding glyphs; generic writes preserve the `_INP` index limit, state-dependent positive write-back, and later event updates without injecting input or aliasing LAST latches. Verify integer wrap, `INT64_MIN/-1`, and NaN/Inf conversion per §15.3a; LOAD variable restore bypasses LET side-effect dispatch, and image LOAD rebuilds only w/h/pixels and default image properties.
5. **Cross-instruction and constants**: constant pool, string folding, borrowing, and path/number concatenation first; pure integer constant propagation and dead-write elimination reuse existing lowering. Delete dispatch and variable access replaced by native code; do not keep duplicate counters or shadow execution.

Exit: stepwise diff of unfused/capped four combinations for C4/X5, recovery, same-version save/load, fixed real scenarios, and fixed random all pass; report native dynamic share, direct/indirect dispatch, VM overhead, string/path allocation, decode/upload, frame distribution, code size, and generation cost. Enter phase Ⅲ after reaching hard gates and showing optimization did not merely move the bottleneck.

### Ⅲ · Resource, long-tail, and engineering closeout on the unified architecture

| Work item | Completion condition |
|---|---|
| R1/R4/R5 | Dynamic text styles, mask transitions, failure retry, same-name rebuild, and async ownership are verified in the unified version pipeline; remaining software production dependencies have explicit deletion evidence. |
| L0–L3 / Asset | Two 20-round groups plus long runs locate first-read, decode, upload, no-op, cache churn, and burst releases; generations are traceable end-to-end, GPU completes before pooling, and memory/physical resources stabilize. |
| A1/A2/A3/A6/A7 | Hot-edge direct linking, stable slots/arrays, versioned structured IR, pre-generated index/translation dependencies, and short static-call specialization are completed per real measured benefit; normal path has no generic/unbound/runtime lowering. |
| Q1–Q6 | Eliminate cross-crate configuration path coupling, Debug string checks, `shift_end` sentinel, LINT/LINT2 divergence, and count ambiguity; configure warm-up/upload budgets and test off/default/saturated/over-budget cases. |

### Ⅳ · E1–E8 / S1 release acceptance

Execute the full support matrix, conditional exhaustive search, property tests, fixed 10,000, new exploration, permanent cases, long sequences, and long resource stress; then manually approve real keyframes, default/AOT workspaces, ARM64 ELF/NSO/NPDM/NACP/NSP, and Nintendo Switch hardware. Windows differential verification is excluded. All technical-table hard gates and work items must pass before completion; reopen each gap individually.

## Per-round execution protocol

1. First verify this document, the technical table, `git status --short --branch`, the latest Goal commits and subsequent diffs, and `origin/main`. Select one verifiable slice along the current milestone; after locating it, implement rather than spending rounds on pure analysis/documentation.
2. Correctness migrations update targeted tests, independent models, generators, and reducers together; every commit runs fixed 10,000 cases and every migration round runs at least 50,000 new sequences. Rerun only affected expensive checks; real commands must actually execute the new path, and skipped/unsupported cases are counted separately as errors.
3. Commit each item independently and push `origin/main`, verify SHA, and protect parallel work and the index. Keys, game assets, raw traces, screenshots, archives, and NSPs stay local; releases and tags require separate authorization.
4. Documents retain only current design, gates, recent evidence, gaps, and the next entry point. Use `git log` / `git show <SHA>:docs/RENDER-2.0.md` for history; when new evidence overturns an old assumption, update this document before the code.
