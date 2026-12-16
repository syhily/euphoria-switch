# Reverse-Engineering Coverage Goal · From Vector Evidence to Full-Run Differencing

Sole execution entry point for the reverse-engineering side. The goal is to give every command executed by Euphoria and every rendering result a closed loop of **binary execution → evidence file → mechanically read by Rust tests**, and to bring a complete real script run into automatic differencing so port correctness no longer depends on hand-copied vectors or manual review. Findings are shared with phase Ⅰ of [GOAL-2.0](GOAL-2.0.md); execution is independent, and performance belongs to GOAL-2.0.

Correctness sources follow [RENDER-2.0](RENDER-2.0.md): static control flow and integer formulas, Unicorn vectors, independent mathematical references, real game replay, and manually approved keyframes. Pure-Unicorn replay and test harnesses do not execute a Windows runtime or perform GDI differential comparison. Approved external Windows/Wine reference frames and manually approved anchors are separate supplementary evidence with explicit provenance and approval, not part of the deterministic Unicorn loop. Reverse-execution results are the only certainty; everything else is a hypothesis.

## Current status

- **Phase Ⅰ — evidence closure: completed.** All evidence stems (155 evidence files at present, measured by `check_evidence_links.py`) have mechanical Rust consumers, hand-copied expectations were removed, and the source evidence is independent of production kernels. The loop-limit test formerly reported as hand-copied debt now reads `flow_command_vectors.flat.tsv` through the `include_str!` evidence path, and `check_evidence_links.py` reports zero debt.
- **Phase Ⅱ — full game-build execution: completed.** All command, rendering, kernel, VM, text, window, media, and save suites have `--game` runs on `game/euphoriaHD.exe`; addresses and structure layouts are generator-derived; §15.1b is fully `[U]`.
- **Phase Ⅲ — static-to-dynamic conversion: completed.** TRANSITION2, screen-copy timing, the remaining 21 commands, the full decoder table, §7.1 CG creation/update, §7.4 the image-op dispatcher, and §15.3 evaluator tags are closed on both builds.
- **Phase Ⅳ — real-script command differencing: in progress and the main remaining gap.** Command tracing, per-frame layer snapshots, the Unicorn replay oracle and the comparison loop exist; complete scenario traces can be generated and replayed in parallel. SDK + game zero-fault, zero-layer-table-divergence replays are confirmed for `boot-title` (780 frames), `title-config` (1120 frames), `s139-sprites` (1360 frames), `movie` (1720 frames), and `save-storm` (1480 frames). The other scenarios still expose harness/port faults or layer divergences. Per-command full state snapshots, query tracing/returns, offline branch equivalence, normal-runtime parity, and the frame-pixel/GDI extension below remain pending.
- **Phase Ⅴ — closeout and guards: pending.** Closeout also carries the results and explicit boundary notes of the pixel-oracle extension, harness stubs, and both-build scenario matrix into final documentation and guard checks.

## Phase Ⅰ · Close existing evidence — Completed

### Mechanical evidence pipeline

- All evidence stems — 155 evidence files at present, reported by `check_evidence_links.py` — are read by Rust tests, and `reverse/README.md` lists the corresponding suite for each evidence file. Changing a byte in `SHA256SUMS` is detected by the tests.
- Hand-copied expectations in `helpers.rs`, `value.rs`, and renderer/engine tests were replaced with reads from `reverse/evidence/` (including `p0_fpcw_vectors.json`, `p0_flow_let_ops_vectors.json`, `p1_math3d_and_blends_vectors.json`, `let_vectors`, `merge_golden_full.tsv`, `rotation_vectors.tsv`, and the game-build TSV/JSON counterparts).
- Evidence JSON files were flattened to mechanically readable TSV where needed, and Rust consumers assert the same vectors on SDK and game builds, including explicit `_game_diff` files for documented differences.

### Closed rendering and kernel evidence

- **CPU compositor blend kernels**: `run_cpu_blend_grid.py` produces `cpu_blend_grid/rows/capture` (24,316 engine pixels), matching the integer reference at zero deviation on both builds. This closed Lighten/Darken `lerp`, Subtract `max(src−dst,0)`, alpha-channel writes, MMX Normal `src_R` leakage, Screen full-effect residue, and separate MODE 4/8 kernels. `RowKernel` replaced per-pixel soft blending; GfxState group/screen composition and the matrix reference later migrated to native row jobs. Masked-job ±1 LSB arithmetic remains documented separately.
- **Compositor and command pixels**: `render_compositor_vectors`, `render_boundary_vectors`, `render_dirty_vectors`, `render_frame_timing_vectors`, `render_sampler_vectors`, `render_residual_vectors`, and `render_state_vectors` are consumed by Rust. Fixes included Z reinsertion at the tail of the target Z bucket, child-group opacity/`flag7e`, dirty-rect propagation, rerun-flag and frame-skip semantics, parameter clamping to `w−1/h−1`, 12 raw-region keywords, COPY2/compact copy behavior, RECTPAINT reverse/partial regions, and `FILE=''` extended-canvas rules.
- **CGACT and kernels**: `cgact_pixels.tsv` (97 cases) runs through the real CG/CGACT command pipeline on soft and wgpu; `cgact_matrix_vectors.json` (41 cases), `merge_copy_vectors`, `merge_overflow_vectors`, `rotation_vectors` (4,380 rows), `reachability_vectors`, `tone_kernels`, and `p0_transition_mask_vectors` (17,920-entry LUT) are mechanically consumed. RESIZE transparent-gray fill, SIZE2 fractional start and both rounding paths, SIZE4 integer box filtering, SAIDO high-gain behavior, MEIDO/MID channel rules, and ROTATION table parity are closed.
- **State and query semantics**: E/A lifecycle/sequence vectors, CGINFO basic/ONMOUSE/TRIM/COLOR, SAVE thumbnail serialization, and the screen COPY2 timing vector are consumed. Fixes include separate pending/live E/A, live-based relative A, COPY pending-E preservation, local-coordinate CGINFO[COLOR], and command-time frozen screen copies.

### Closed command, VM, and runtime evidence

- **VM/control/LET**: `p0_flow_let_ops_vectors.json`, `let_vectors`, `input_loop_vectors.json`, `flow_command_vectors.json`, `flow_sequence_vectors.json`, and `p0_fpcw_vectors.json` are consumed on both builds. Fixed LOOP limits (only `-1` is infinite; `≤-2` runs once), IFBREAK/IFCONTINUE loop-depth restoration, ELSE/IFBLEND behavior, guarded depth-0 IFEND, LET compound operators including zero division and float bitwise/modulo rules, x87 truncation, and the `0x027f` control word.
- **Script and text semantics**: `p1_var_save_vectors` (VARACT/VARINFO/SAVE arrays and strings), `p1_word_font_math_win_vectors` (WORD/FONTINFO/MATH/MATH3D/WINDOWINFO), `text_state_vectors`, `bno_command_vectors`, `load_command_vectors`, `p0_dialog_underscore_vectors`, `p0_window_vectors`, `p2_system_media_vectors`, and `p0_arg_range_vectors` are mechanically consumed. Fixes include VARACT CP932 character indexing, SAVE array layout, WORD raw-byte append and error threshold, MATH MT19937 `RND`, DIALOG return-code mapping, WINDOW caption/geometry behavior, scheduler/input event producers, and typed-argument rules.
- **Decoder and handler table**: `run_p0_arg_ranges.py` closed keyword range kinds on both builds; later `run_p3_decoder_table.py` extended this to all 104 commands and the complete 925-keyword table.

## Phase Ⅱ · Full execution on the game binary — Completed

### Mapping infrastructure and derived addresses

- `map_sdk_to_game.py` matches SDK function bodies with relocations wildcarded and pairs absolute operands instruction by instruction; `map_normalized.py` matches the remaining functions by normalized instruction shape; `map_calls.py` and `game_map.py` resolve calls, globals, structures, handler twins, and derived addresses at runtime for every `--game` suite.
- Address coverage is generator-backed: code 28/28, data 38/38, handlers 89/89, evaluators 16/16, CRT 5/5, error reporters 5/5, derived 12/12, paired 32/32, and nothing left unpaired. Two earlier hand-written address errors were corrected: wrapper lookup `0x423145` and image load `0x423650`; Z insertion is `0x459df4` and blend-table init is `0x454f2c`.
- The 2014 image structure shifts fields starting at `X`/`Y` by +8 (`+0x68/+0x70` onward); the command table shifts by +1 from command 77 after inserting the game-only SYSTEMINFO command, with an additional PRODUCT command at index 99. Handler keyword structures and command-specific argument tables are derived mechanically rather than assumed by slot number.

### Suites executed on `euphoriaHD.exe`

- **Rendering, compositor, and kernels**: `run_cpu_blend_grid.py --game`, `run_render_compositor.py --game` (10/10), `run_render_dirty.py --game` (8/8), `run_render_frame_timing.py --game` (4/4), `run_render_samplers.py --game` (4/4), `run_render_states.py --game` (10/10), `run_render_boundaries.py --game` (21/21), `run_render_residuals.py --game`, `run_p0_transition_mask.py --game` (2/2), `run_cgact_vectors.py --game` (8/8), `run_cgact_matrix.py --game` (41/41 including TEXT), `run_rectpaint_flag.py --game` (14/14), `run_merge_copy_vectors.py --game` (3/3), `run_default_paths.py --game` (5/5), `run_p0_tone_kernels.py --game` (5/5), `run_reachability_vectors.py --game` (10/10), `run_rotation_vectors.py --game` (4,380 rows), and `run_cgact_pixels.py` (97/97 on both builds).
- **Script, VM, save, text, window, media**: `run_let_vectors.py --game` (14/14), `run_input_loop.py --game` (5/5), `run_flow_vectors.py --game` (20/20), `run_flow_sequences.py --game` (11/11), `run_load_vectors.py --game` (2/2), `run_p1_var_and_save.py --game`, `run_p1_word_font_math_win.py --game`, `run_text_vectors.py --game` (6/6), `run_bno_vectors.py --game` (6/6), `run_p0_dialog_underscore.py --game`, `run_p0_window.py --game`, `run_p2_system_media.py --game` (4/4), `run_p0_arg_ranges.py --game`, `run_p0_redeclare.py --game` (2/2), `run_p0_transition2.py --game`, and `run_p2_remaining_commands.py --game`.
- **Game-build differences recorded and aligned**: CPU blend kernel differences (three MMX loops, including stale `mm3` entry state), MATH3D `1.28` positional scale, RNG state address, CGINFO keyword indices, VFS path/status convention, FILEACT call-site offsets, zlib thumbnail length difference, and event/CRT-site differences. Results identical to SDK are asserted directly; real differences have explicit diff files.

### Phase Ⅱ acceptance

- Every command-level suite in `reverse/README.md` runs with `--game` and writes `*_game` evidence plus diff files.
- All rows in §15.1b are `[U]` on the game build.
- §1, §2, and §8.2.4 address/structure tables are generated and checked by `check_game_addresses.py`.

## Phase Ⅲ · Static sections to dynamic — Completed

### Completed

- **TRANSITION2**: `run_p0_transition2.py` (both builds identical) settled `ID=A`, `ID2=B`, `ID3=mask`, `ID4=target`, `f = 256 − min(SET,255)`, and the LUT builder formula: only `SET2 == 256` is a hard-threshold table, otherwise 32-bit arithmetic with upper clamp; 8 table pairs, 3 sweeps, and a 1,440-case grid replay through `transition2_into`. Port clamping of SET2 to `0..=256` was corrected.
- **Screen-copy timing**: `run_screen_copy_timing.py` on both builds executed a layer-set `CGACT[ID=:/W0/ COPY2]` scenario and proved that the handler flushes the whole tree's pending E/A, marks the group dirty, synchronously composes it with `in_dl=1`, and only then resolves ID2 and copies. Command-time snapshot behavior in the port is consistent; see `RE-EUPHORIA.md §7.3e`.
- **Decoder table and decode behavior**: `run_p3_decoder_table.py` runs the real decoder `0x41ff31` / `0x420415` over the real `ysc.ybn`: all 104 commands decode with no arguments and with all keywords; the port `YscmTable` matches names/flags/kinds in order across 925 keywords; and for the 70 commands used by Euphoria, all 195 corpus range-checked keywords pass 360 below/above boundary cases with the expected error codes. The out-of-range matrix for unused commands is intentionally skipped under the correctness-first decision.
- **Remaining commands**: `run_p2_remaining_commands.py` covers the 21 commands that had no other dynamic evidence, including `PRODUCT` on the game build.
- **Unsized layer sets**: `run_unsized_set.py` (both builds identical, 10/10) proved that a set created without `SX/SY` owns no canvas and is never composed — its children included — with `CGINFO[SX/SY]` 0, COPY2 from it a no-op, and a child command under a missing set rejected. The port used to treat such a set as a visible viewport-sized group; it now gives it a 0×0 canvas (window root sets and implicitly created parent sets excepted).
- **§7.1 `CG` creation/update**: `run_p3_cg.py` (both builds identical, 6/6) executes the real handler for FILE/RID/Z creation rules, missing-Z error `0x18790`, no-FILE/no-RID no-op regardless of `A`, `FILE=''` 1×1 `(128,128,128,0)`, FILE rebind preserving pending E/A and flags, RID sharing one image object and buffer (`refcount=2`), the five `A=` operators with `/=0` leaving the property unchanged, int/float record type words, and `T/TID/TA` mask properties. The port now requires `Z` on creation (the missing-Z diagnostic replaces the old implicit layer creation). `run_empty_canvas_flag.py` (both builds) proves that a `FILE=''` canvas keeps `flag7e` clear and composites with job `0x65`; the port keeps the flag clear and its renderers preserve kernel-written alpha (`empty_canvas_flag_vectors.json`).
- **§7.4 image-op dispatcher**: `run_p3_dispatcher.py` (both builds identical, 27/27) executes the dispatcher for every supported op through `0x429f19`/`0x4299a1` and records allocation/free, buffer replacement, in-place behavior, dispatch op/flag/mode, and resulting pixels. It establishes the allocation formula `4*w*h + 4*w + 4` (`(4*h + 4) * w + 4`; the non-square cases 4×2 → 52 and 2×4 → 44 tell w from h apart), MONO and the three RECTPAINT variants (dispatcher op `0x16` with mode 1/2/3) as in-place without allocation, and COPY/COPY2 (`flag=1`, source `A`, target `B`, including 2×2 region copy). The port's dispatcher replay test consumes the vectors and checks the allocation formula and direct-path/copy pixels.
- **§15.3 evaluator tags**: `run_p3_eval_tags.py` (both builds identical, 4/4; 63 vectors) exercises all 31 tag handlers in `eval_tags.json`, covering nested parentheses, multi-dimensional indexes, out-of-bounds `0x1a202`, undeclared variables `0x1a5ea`, unknown tag `0xdbbbe`, int64 wrapping/division/remainder boundaries, x87 float-to-int boundaries, casts 105/115, string escapes, and the 4 KiB temporary-string boundary (4095 bytes fit; 4096 writes a NUL into the adjacent slot). `eval_tags_game.json` was corrected to the game startup table at `0x45cfb0`; the port's int-flavor float literal now uses x87 truncation (`2^63 → INT64_MIN`).

Acceptance: only naturally static sections remain `[S]` (§1, §2, §3, §3.1 table, §8.2.4, §14, §12 manual); everything behavioral is `[U]`.

## Phase Ⅳ · Real-script full-run command differencing — In progress (core remaining work)

Goal: give the whole game an automatic oracle instead of relying only on manually approved keyframes.

- **Offline script-stream expansion (pending, not replaced by traces)**: decode all 595 scripts and expand control flow into a command stream using the main path first and real branches from replay records. Until this exists, recorded `EUPHORIA_COMMAND_TRACE` streams are the provisional input; branch/coverage acceptance is then limited to the recorded trace branches and must be labeled as such. A full offline branch-equivalence claim is not made until both sides evaluate `IF` conditions over the same state.
- **Oracle**: Unicorn loads the SDK/game binary and calls real handlers for each command (generalizing `uc_cmd.CmdHarness.run_handler` with real allocator, variables, layer table, and file loader connected to port-decoded pixels). The current implementation exports an end-of-frame layer table; the planned per-command snapshot must also cover layer properties and buffer summaries, variables, scheduler state, and text state.
- **System under test**: yu-rt/yu-engine executes the same recorded trace via `euphoria-perf` and exports the same snapshots.
- **Comparison**: the current comparison is frame-end layer-table field comparison (`run_p4_replay_oracle.py`). Per-command comparison must report the first divergent command, pc, and both full states; until that exists, no per-command state equality is claimed.
- **Branching and coverage**: for offline execution both sides evaluate `IF` conditions on identical state so the full game follows one path without manual branch traces. For the current trace-driven phase, coverage is explicitly the executed-trace branch coverage plus query return-value parity; missing query recording is listed below.

### Phase Ⅳ acceptance gaps (pending)

- **Per-command full state snapshots**: export and compare, after every graphical command (and aligned VM state transitions), layer properties, buffer summaries/digests, variable store, scheduler/task queues, input/timer state, and text state. Frame-end layer tables alone are not equivalent to this requirement.
- **Query and host-call tracing**: record and compare `CGINFO`, `FONT`, `FONTINFO`, and `host.query` inputs and return values. For script branch parity, align variables, timers, scheduler state, and query inputs/returns; the current oracle skips those commands and only counts them in `unhandled`.
- **Corpus coverage**: run `audit_corpus_coverage.py`; every `(command, keyword_set)` must either execute at least once in a complete replay or have a documented unreachable reason with evidence.
- **End-to-end and both-build matrix**: complete one continuous replay covering title → settings → in-game dialogue → CG effects → save/load with zero fault and zero layer-table divergence, and complete the full scenario matrix on both the SDK and game builds. Separately passing scenarios do not by themselves satisfy this acceptance item.
- **Regression assets and reproducibility**: every divergence fix produces a minimal reproduction or vector test plus a full-scenario regression run. Record reproducible commands, environment variables (`EUPHORIA_COMMAND_TRACE`, `EUPHORIA_COMMAND_TRACE_FRAMES`, `EUPHORIA_PRELOAD_FILE`), seed, and commit hash. Large traces stay outside the repository or follow an explicit compressed-artifact retention policy with size limit and checksum; never commit multi-hundred-megabyte traces without a policy.
- **Normal-runtime parity**: fixes must hold on the normal non-trace runtime path, not only under trace + preload files. Missing-asset fallback, deferred image-operation ordering, preload timing, and resource lifetime must match engine semantics in ordinary execution and be covered by unit/integration tests and deterministic scenarios.
- **Randomized differential testing and minimization (supplemental/formal)**: randomized scenario/search tests must use a fixed recorded seed for reproducibility; any failing sequence is minimized and committed as a small deterministic vector/replay asset.
- **Open layer anomaly**: `CGS100` records `z = 4551686018427387903` (matching a double `2^-12` bit pattern) while other layers are normal integers; confirm the creating command/value against the engine and document the result.

### Current progress

- **Trace and oracle capabilities**: `EUPHORIA_COMMAND_TRACE`, `EUPHORIA_COMMAND_TRACE_FRAMES`, `GfxState::trace_snapshot`, and `reverse/scripts/run_p4_replay_oracle.py` exist. The Unicorn oracle now runs real engine lookup/creation/insertion and CG/CGACT/CGEND handlers over the root layer tree with window roots, normalizes paths and `cg/`/`cgsys/` asset prefixes, routes compositor and image worker jobs synchronously, loads asset pixels from the corpus PNGs, and keeps the engine 1×1 default for missing assets. Bounded per-address hooks replaced the global code hook; a 40-frame replay dropped from about 14 minutes to about 75 seconds. `boot-title` (780 frames), `title-config` (1120 frames), `s139-sprites` (1360 frames), `movie` (1720 frames), and `save-storm` (1480 frames) are zero-fault, zero-layer-table-divergence on both SDK and game builds. The remaining scenarios are not yet accepted: `cgmode`, `dialogue`, `hover-buttons`, `idle`, `load-page`, `log-page`, `log-scale`, `menu-config`, `qsave-qload`, and `save-page` still show faults or layer divergences, including screen-copy/CGS and fixed-region/SIZE4 faults that need root-cause fixes. Full traces can be generated and replayed in parallel; the large trace files are kept in the work directory, not committed.
- **Legacy 40-frame result**: the earlier 40-frame `title-config` replay was a warm-up slice and is superseded by the full-scenario results above.
- **Port corrections found through replay**: missing asset fallback to the engine 1×1 default, preloaded trace assets (`EUPHORIA_PRELOAD_FILE`), `RECTPAINT3` alpha-byte flag rule, and `SIZE` family source-to-target transparency-flag transfer.

### Oracle harness stubs and approximations (Execution protocol record)

- **Bounded code hooks**: only the image loader (decoded pixels), event/worker stubs, allocator hooks, and command error stubs are hooked per address; the ID classifier, the layer lookup/insertion and all other engine instructions execute natively in Unicorn. Image jobs are treated as synchronous, with the job index fixed to 0; worker jobs `0x0B`/`0x15`/`0x29` and compositor jobs `0x65`–`0x68` execute inline through the `SET_EVENT_STUB` trampoline with saved scratch registers and a stack index argument.
- **`CGACT TEXT` skip**: the pure-Unicorn oracle skips truthy `CGACT TEXT` commands and counts them in `skipped_text_commands`; no GDI calls or glyph pixels are produced. This avoids fault-corrupted state but means text commands are not validated until GDI API stubs are wired or explicitly marked structural-only.
- **ID classification and names**: the replay oracle runs the real classifier `0x40ccbc` (game `0x40d00c`). The harness enters the engine start-up at `0x458cd5`, past the three writes at `0x458cc1` that mark `.`, `:` and `/` in the path-special table (`0x665ac0`, game `0x667860`), so the oracle installs them first. Names are byte-exact end to end: the port's `trace_snapshot` writes every string byte as `\u00XX` (`yu_rt::json::push_json_bytes`), the oracle decodes engine strings as latin-1, re-encodes trace strings byte for byte, and indexes the corpus PNGs under their CP932 byte strings as well as their file names. `reverse/scripts/run_path_normalize_vectors.py` records the classifier on both builds over the 20508 distinct phase-Ⅳ trace IDs plus the edge list; `yu-gfx/src/path.rs` (`normalize_matches_the_real_id_classifier`) checks the port against all 41140 rows per build and records the two engine quirks it does not copy (`../` leaves the base's first byte `W`, `:/` writes nothing). This is not Windows VFS/case/encoding emulation: the classifier never rewrites case or backslashes.
- **Trace strings**: `EUPHORIA_COMMAND_TRACE` snapshot lines (`GfxState::trace_snapshot`) escape layer IDs, texture names and masks byte-exact as JSON; before this, every frame holding a CP932 layer name (510 of `cgmode`'s 1720 frames) was an unparseable line and silently skipped by the comparison.
- **Instruction budget**: `uc_kernels.Engine.run` caps one call at 10 million instructions for the kernel suites; the replay oracle lifts the cap (`max_instructions = 0`). A group `CGACT` composes every visible child of the set before its operation — hundreds of layers and tens of millions of row-loop instructions — and the cap used to stop the handler inside that compose: the replay then read the leftover `EAX` as the command's return and the `COPY2` itself never ran (`cgmode` from frame 1121: the snapshot layers stayed 1×1). A replay that returns without reaching the handler's own return is a harness fault, never engine evidence.
- **Preload file**: `EUPHORIA_PRELOAD_FILE` is a NUL-separated raw asset-key list preloaded synchronously at boot for trace generation. It is a trace-workflow aid (generated from a first pass over trace asset keys), not part of normal runtime; missing keys are marked in `ResidentAssets`.
- **Asset source**: `FILE=` resolves through `switch/assets/resources` first — the localized patch images the port ships and the real game reads from `UPDATE2.YPF` ahead of the original archives (282 `cgsys` PNGs and 2 new files differ from `cgsys.ypf`) — then the original corpus tree. An oracle that read only the original archives reported the localized buttons two pixels short (`hover-buttons`, 146 frames).
- **Missing assets**: failed preload/decode marks the key missing; `GfxState` falls back to the engine's 1×1 default surface `(128,128,128,0)` and 1×1 size reporting, and missing asset names are recorded in the replay result. Normal async-mode deferral/retry timing still needs separate acceptance coverage.
- **Deferred image ops**: executable image ops may be queued when a dependency is not yet available and retried at `FrameStart`; preload makes the trace path mostly eager, but normal-runtime ordering must not rely on this harness setup.
- **Snapshot timing**: `TraceHost` queues a frame-end snapshot and the engine writes it after render/bake (`pending_snapshot`), so asset sizes and alpha metadata loaded during the frame are present; this is later than the raw FrameEnd event and differs from per-command snapshots.
- **Allocator reuse**: malloc/realloc/free hooks share a Python bump allocator with exact-size free-list reuse for freed blocks, and `uc_cmd.run_handler` releases per-command `ARG_STR` string buffers before reuse; there is no coalescing, real Windows heap granularity, or cross-process layout. The harness heap must stay within its mapped range and below the 0x80000000 boundary, where observed pointer/behavior breakage is a heap-placement hazard of the harness rather than an engine rule. Allocation-layout-sensitive behavior remains an approximation.
- **Command coverage**: only CG/CGACT/CGEND run through real handlers; `CGINFO`, `FONT`, `FONTINFO`, and other non-layer calls are skipped or counted in `unhandled`; `host.query` inputs/returns are not traced yet. `TIME_STUB` returns 0, and heap mappings are harness-provided; all are approximations of the Windows environment.
- **Comparison tolerances**: layer fields are compared exactly except texture-name normalization (`asset:`/`canvas:`/`black`/`snapshot`) documented in `run_p4_replay_oracle.py`; the earlier black-canvas `alpha_aware` exception was removed. Faulted or layer-divergent frames are never accepted as regression evidence.

Acceptance: at least one complete replay covering title, settings, in-game dialogue, CG effects, and save/load has zero snapshot divergence on both sides; every divergence fix gets a vector suite; every `(command, keyword_set)` reported by `audit_corpus_coverage.py` is executed at least once in replay or documented as unreachable with reason.

## Phase Ⅳ extension · Real-render frame-pixel oracle and GDI boundary validation — Pending

This extension starts only after Phase Ⅳ has zero harness faults and zero layer-table divergence for the scenario frames it validates. A faulted replay is diagnostic evidence only and must never be used as pixel ground truth.

### Current basis and prerequisites

- Phase Ⅳ already has `EUPHORIA_COMMAND_TRACE`, `GfxState::trace_snapshot`, and `reverse/scripts/run_p4_replay_oracle.py`; the comparison currently checks the end-of-frame layer table, not the final screen pixels, and does not yet compare per-command state or query return values.
- Full-scenario traces can be generated and replayed in parallel. `boot-title`, `title-config`, `s139-sprites`, `movie`, and `save-storm` are zero-fault and zero-layer-divergence on both SDK and game builds. The remaining scenarios still show harness/port faults or layer divergences (for example screen-copy/CGS state and `SIZE4` divide-by-zero paths); faults must be cleared before a frame can enter pixel validation.
- The oracle currently skips several query or non-layer commands such as `CGINFO`, `FONT`, and `FONTINFO`, and increments `skipped_text_commands` for `CGACT TEXT`. `CGACT TEXT` must either use GDI API stubs or be marked explicitly as skipped/stubbed (with a recorded count or diagnostic); it must not rely on a caught exception and continued execution with hidden state pollution.

### Reachable scope: GDI API-level simulation

- GDI API stubs can be installed by replacing IAT entries in Unicorn. `reverse/scripts/uc_text.py` already provides stdcall-correct stubs for `GetDC`, `CreateCompatibleDC`, `CreateFontIndirectA`, `CreateDIBSection`, `SetBkMode`, `SetTextColor`, `TextOutA`, `DeleteObject`, `ReleaseDC`, and records calls, returned handles, and test pixel patterns.
- `docs/RE-EUPHORIA.md` records that the GDI object-preparation function `0x43d819` has been executed with these stubs for font metrics, cache hits, call order, and layout semantics.
- Wiring these stubs into the oracle's full-scenario replay should first eliminate the `CGACT TEXT` faults and the cascading faults in `CGACT`/`CGEND`, while producing explicit call/structural records for text frames.
- These API-level stubs validate calls, metrics, layout, caches, and structural behavior only. They do not provide Windows GDI glyph pixel truth.

### Boundary: Windows GDI glyph-level rasterization is unavailable

- Glyphs written by `TextOutA` into a 1-bpp DIB are generated by the Windows GDI font rasterizer, whose output depends on the Windows version, font files, and hinting/anti-aliasing rules. The current host is macOS, with no real Windows GDI; Unicorn loads the game executable only and does not run full Windows DLLs or the Windows kernel.
- FreeType or Pillow approximations can only produce similar glyphs, not guaranteed pixel-identical ones.
- `docs/RE-EUPHORIA.md` excludes Windows runtime, GDI differential, and Windows GDI glyph pixel equality from the pure-Unicorn validation plan. Maintain that boundary: exact GDI pixel matching requires reference frames captured on real Windows/Wine or approved manual screenshot anchors, and pure Unicorn stubs must not be presented as glyph pixel truth.

### External Windows/Wine reference frames (supplementary evidence)

- **Format**: lossless full-resolution PNG or raw BGRA frames with a sidecar metadata file recording scene/scenario, frame number, resolution, pixel format/color channel order, alpha convention, and the command-trace hash and commit under test. Partial-region captures are allowed only when the mask/region is explicitly recorded.
- **Provenance**: record Windows version/build or Wine version/build, locale/codepage, font file names and SHA-256 hashes, GPU/driver or software rasterizer, game executable SHA-256, game data/script hashes, and capture-tool version. Windows and Wine captures must be labeled separately.
- **Storage**: approved reference frames live in a dedicated anchor directory outside the large-trace working directory (with a metadata sidecar and `SHA256SUMS` entry when committed); large raw captures follow the same size/retention policy as traces and are not silently added to the repository.
- **Approval**: every anchor has an explicit approval record (reviewer, commit/PR reference, capture command, date, reviewed regions, and declared tolerance). Anchors are immutable once approved; replacing one requires a new record.
- **Comparison scope and tolerance**: non-GDI regions still use strict soft-renderer comparison; GDI/font, video/movie, window-system, and GPU regions use the class-specific structural policy below. Any tolerance applies only to the declared external-rasterizer-dependent regions and never to non-GDI soft-path pixels. External captures are supplementary evidence, not a substitute for the pure-Unicorn invariants and not a reason to skip deterministic vector tests.

### Non-comparable categories and structural-only coverage

- **GDI/font regions**: `run_text_vectors.py`, `run_bno_vectors.py`, `run_p1_word_font_math_win.py`, and `run_p0_dialog_underscore.py` validate font metrics, layout, cache/call behavior, glyph geometry inputs, and text command semantics; `CGACT TEXT` skipped commands are recorded by count. Glyph raster pixels from `TextOutA` are recorded as "GDI glyph pixels unverified" and are compared only against approved external Windows/Wine reference frames or approved manual anchors, never against a FreeType/Pillow approximation silently.
- **Video/movie layers**: `run_p2_system_media.py` and `run_p1_word_font_math_win.py` validate movie metadata/query and media command semantics; replay compares layer properties and presence. Decoded video frames are structural-only / recorded-not-compared until an explicit movie pixel oracle or approved reference exists.
- **Window-system paths**: `run_p0_window.py` validates `WINDOW`, `WINDOWEND`, `WINDOWINFO`, caption, geometry, and stacking semantics; OS window chrome and desktop compositor pixels are out of scope and marked not comparable.
- **D3D9/GPU paths**: `run_cpu_blend_grid.py` and the CPU compositor vectors define the engine's CPU software-composition contract. wgpu/GPU backend checks follow the documented port/GPU contracts (for example Lighten/Darken, Subtract, MMX/fixed-pipeline rounding differences) and use separate expected values or declared tolerances; GPU disagreements are not counted as real engine errors and are not accepted as soft strict-pixel truth.
- **Recording rule**: for every excluded frame or region, the comparison output must state `not-comparable` or `structural-only` with the responsible suite/reference; silent passes and omitted categories are forbidden.

### Frame-pixel comparison stage

- **Goal**: after the real layer-tree state matches, compare rendered result frames rather than only layer-table fields.
- **Reference side**: in `uc_oracle.py` / `uc_compositor.py`, drive the real CPU compositor on the real layer tree through the genuine composition path (`Compositor.compose` / `0x421904`, frame-start cleanup/flush `0x426c70`, and related real paths) and emit the engine's screen BGRA pixels.
- **Port side**: render the same frame with the deterministic soft renderer. Do not use the GPU/wgpu backend as strict pixel truth at first because documented GPU/CPU contract differences exist (Lighten/Darken, Subtract, MMX/fixed-pipeline rounding, and so on).
- **Digest first, then localize**: compare a frame digest or hash by default; on mismatch, export full pixels and report the first differing coordinate and a local difference patch. Support selected frames and a development single-frame debug mode.
- **Explicit comparability scope**: strict pixel comparison is allowed only for non-GDI regions/frames whose layer states are fault-free and identical. GDI/font regions, video/movie layers, window-system paths, and unmodeled D3D9/GPU paths must be marked "not comparable / structural validation only" using the policies above rather than silently passing. GPU paths use their documented contracts or a separate tolerance and are not part of soft strict-pixel acceptance.
- **Cost control**: do not export or compare full 1024×768 pixel buffers every frame by default; use frame digests, sampled frames, and on-demand single-frame exports.

### Deliverables and acceptance

1. The oracle integrates the GDI API stubs and the minimum required system-call stubs; complete scenario replays finish with zero harness faults on both SDK and game builds.
2. All complete scenario traces reach zero layer-table divergence on both SDK and game builds.
3. For non-GDI scenario frames, the soft renderer and the real CPU compositor match pixel-for-pixel, or every difference is recorded with an explicit explanation.
4. GDI/text frames record API calls and structural results, explicitly distinguishing "layout/state passed" from "GDI glyph pixels unverified".
5. For GDI text frames that require pixel truth, document and follow the external Windows/Wine reference-frame or approved manual-anchor workflow above (including format, provenance, storage, approval, and tolerance rules); do not force those captures into the pure-Unicorn loop.

Acceptance for this extension requires the prerequisites above: no pixel comparison is reported as passed for a faulted frame or a frame with layer-table divergence, and every excluded region/category is listed explicitly.

### Wording and evidence discipline

- Zero layer-table divergence across scenarios does not mean the whole implementation is fully confirmed.
- GDI API stubs do not mean Windows GDI glyph pixels have been verified.
- A passing frame digest is not equivalent to every pixel passing; do not claim pixel-level replay comparison without oracle pixel output.
- Do not misclassify GPU-backend contract discrepancies as real engine errors, and do not use tolerances to hide real soft-path pixel errors.

## Phase Ⅴ · Closeout and continuous guards — Pending

- Maintain a CI-style local evidence-to-test link check listing both "evidence without consumer" and "hand-copied expectation" debt. `check_evidence_links.py` must stay at zero output; the former hand-copied `loop_limit_below_minus_one_runs_once_like_the_0474_loopend` test now reads `flow_command_vectors.flat.tsv` directly.
- Extend and run `check_doc_refs.py` so every documentation file's referenced files and Rust/Python symbols resolve, including `docs/RE-GOAL.md`, `docs/RE-EUPHORIA.md`, and the other project documents; keep the archive-member handling documented.
- Rewrite §15.5 remaining items: each is either closed or states the reason it cannot be verified (GPU/GDI/timing) and the manual approval method.
- Recompute documentation grades from actual evidence and remove every `pending` phrase not backed by current evidence.
- Carry Phase Ⅳ and Phase Ⅳ extension results into final documentation and guard checks: per-frame/per-command status, pixel-oracle digests and outputs, the complete list of excluded/unverified GDI/font/video/window/GPU scopes, the harness stub/approximation inventory, missing-asset handling, and both SDK/game build matrix results. Do not replace or delete the existing closeout and continuous-guard duties.
- Keep all Rust suites and 37+ Unicorn suites passing on the latest code; verify both-build parity, deterministic seeds/replays, `SHA256SUMS`, and evidence/vector/test synchronization.

Acceptance: the checks above produce empty output (`check_evidence_links.py` has zero no-consumer and zero hand-copied debt; `check_doc_refs.py` resolves all documentation references); documentation grades match evidence files one-to-one; all Rust suites and 37+ Unicorn suites pass on the latest code with both-build parity; documents state current facts only, without historical "previously wrong/corrected" narratives (history stays in RE-GOAL progress and git log), and every address/behavior has generator or execution evidence. Closeout must not claim:

- that zero layer-table divergence across scenarios means the whole implementation is fully confirmed;
- that a passing frame digest equals every pixel passing;
- that pixel-level replay comparison was performed without actual oracle pixel output;
- that a faulted run, an exception-continue run, or a skipped/stubbed command is a valid pass;
- that GDI API stubs verify Windows GDI glyph pixels, or that GPU contract differences are real engine errors masked by tolerance.

## Implementation order and validation gates

- Update `docs/RE-GOAL.md`, `docs/RE-EUPHORIA.md`, and guard scripts first, then implement against the updated acceptance items. Every new rule or fix must synchronize evidence/vectors, Rust/Python consumers, `SHA256SUMS`, and tests.
- Continue the remaining scenario v3 parallel trace replays (`cgmode`, `dialogue`, `hover-buttons`, `idle`, `load-page`, `log-page`, `log-scale`, `menu-config`, `qsave-qload`, `save-page`) until they reach zero harness fault and zero layer-table divergence, and add SDK/game replays for the additional zero-divergence scenarios before claiming completion. Do not update progress as complete while faults remain.
- Code style and hygiene: Rust production code carries no comments; Python is 4-space formatted (`black --line-length 88` equivalent); Rust formatting uses nightly rustfmt (`--unstable-features` when needed). Run the full applicable tests, doc/evidence guards, and `SHA256SUMS` verification before commit.
- Commit only files belonging to this task. The worktree may contain concurrent-session edits (for example `engine/crates/yu-translate/assets/js/workbench.js`); do not include or overwrite them.

## Execution protocol

Process phases in order and take the next item each round. For each completed item: make evidence mechanically readable → add Rust consumer → fix the port first for any discovered deviation (and record it in GOAL-2.0 Ⅰ) → update documentation grades → update `SHA256SUMS` → commit. Never replace mechanical links with hand-copied values; never edit evidence to make tests pass; document every harness stub or approximation and its effect on results.
