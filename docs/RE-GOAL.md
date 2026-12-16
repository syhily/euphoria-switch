# Reverse-Engineering Coverage Goal · From Vector Evidence to Full-Run Differencing

Sole execution entry point for the reverse-engineering side. The goal is to give every command executed by Euphoria and every rendering result a closed loop of **binary execution → evidence file → mechanically read by Rust tests**, and to bring a complete real script run into automatic differencing so port correctness no longer depends on hand-copied vectors or manual review. Findings are shared with phase Ⅰ of [GOAL-2.0](GOAL-2.0.md); execution is independent, and performance belongs to GOAL-2.0.

Correctness sources follow [RENDER-2.0](RENDER-2.0.md): static control flow and integer formulas, Unicorn vectors, independent mathematical references, real game replay, and manually approved keyframes. No Windows runtime or GDI differencing is performed. Reverse-execution results are the only certainty; everything else is a hypothesis.

## Current status

- **Phase Ⅰ — evidence closure: completed.** All evidence stems have mechanical Rust consumers, hand-copied expectations were removed, and the source evidence is independent of production kernels.
- **Phase Ⅱ — full game-build execution: completed.** All command, rendering, kernel, VM, text, window, media, and save suites have `--game` runs on `game/euphoriaHD.exe`; addresses and structure layouts are generator-derived; §15.1b is fully `[U]`.
- **Phase Ⅲ — static-to-dynamic conversion: completed.** TRANSITION2, screen-copy timing, the remaining 21 commands, the full decoder table, §7.1 CG creation/update, §7.4 the image-op dispatcher, and §15.3 evaluator tags are closed on both builds.
- **Phase Ⅳ — real-script command differencing: in progress and the main remaining gap.** Command tracing, per-frame layer snapshots, the Unicorn replay oracle and the comparison loop exist; the 40-frame `title-config` trace has zero snapshot divergence on both builds, and traces can now be generated and replayed in parallel. A complete `boot-title` replay is zero-divergence, while other full scenarios still expose `CGACT`/`CG`/`CGEND` faults and layer divergences. The frame-pixel oracle and GDI-boundary extension below is pending and gated on Phase Ⅳ's fault-free, zero-layer-divergence state.
- **Phase Ⅴ — closeout and guards: pending.** Closeout also carries the results and explicit boundary notes of the pixel-oracle extension into final documentation and guard checks.

## Phase Ⅰ · Close existing evidence — Completed

### Mechanical evidence pipeline

- All 44 evidence stems are read by Rust tests (`check_evidence_links.py`), and `reverse/README.md` lists the corresponding suite for each evidence file. Changing a byte in `SHA256SUMS` is detected by the tests.
- Hand-copied expectations in `helpers.rs`, `value.rs`, and renderer/engine tests were replaced with reads from `reverse/evidence/` (including `p0_fpcw`, `p0_flow_let_ops`, `math3d`, `let_vectors`, `merge_golden_full.tsv`, `rotation_vectors.tsv`, and the game-build TSV/JSON counterparts).
- Evidence JSON files were flattened to mechanically readable TSV where needed, and Rust consumers assert the same vectors on SDK and game builds, including explicit `_game_diff` files for documented differences.

### Closed rendering and kernel evidence

- **CPU compositor blend kernels**: `run_cpu_blend_grid.py` produces `cpu_blend_grid/rows/capture` (24,316 engine pixels), matching the integer reference at zero deviation on both builds. This closed Lighten/Darken `lerp`, Subtract `max(src−dst,0)`, alpha-channel writes, MMX Normal `src_R` leakage, Screen full-effect residue, and separate MODE 4/8 kernels. `RowKernel` replaced per-pixel soft blending; GfxState group/screen composition and the matrix reference later migrated to native row jobs. Masked-job ±1 LSB arithmetic remains documented separately.
- **Compositor and command pixels**: `render_compositor_vectors`, `render_boundary_vectors`, `render_dirty_vectors`, `render_frame_timing_vectors`, `render_sampler_vectors`, `render_residual_vectors`, and `render_state_vectors` are consumed by Rust. Fixes included Z reinsertion at the tail of the target Z bucket, child-group opacity/`flag7e`, dirty-rect propagation, rerun-flag and frame-skip semantics, parameter clamping to `w−1/h−1`, 12 raw-region keywords, COPY2/compact copy behavior, RECTPAINT reverse/partial regions, and `FILE=''` extended-canvas rules.
- **CGACT and kernels**: `cgact_pixels.tsv` (97 cases) runs through the real CG/CGACT command pipeline on soft and wgpu; `cgact_matrix_vectors.json` (41 cases), `merge_copy_vectors`, `merge_overflow_vectors`, `rotation_vectors` (4,380 rows), `reachability_vectors`, `tone_kernels`, and `p0_transition_mask_vectors` (17,920-entry LUT) are mechanically consumed. RESIZE transparent-gray fill, SIZE2 fractional start and both rounding paths, SIZE4 integer box filtering, SAIDO high-gain behavior, MEIDO/MID channel rules, and ROTATION table parity are closed.
- **State and query semantics**: E/A lifecycle/sequence vectors, CGINFO basic/ONMOUSE/TRIM/COLOR, SAVE thumbnail serialization, and the screen COPY2 timing vector are consumed. Fixes include separate pending/live E/A, live-based relative A, COPY pending-E preservation, local-coordinate CGINFO[COLOR], and command-time frozen screen copies.

### Closed command, VM, and runtime evidence

- **VM/control/LET**: `p0_flow_let_ops`, `let_vectors`, `input_loop_vectors`, `flow_command_vectors`, `flow_sequence_vectors`, and `p0_fpcw` are consumed on both builds. Fixed LOOP limits (only `-1` is infinite; `≤-2` runs once), IFBREAK/IFCONTINUE loop-depth restoration, ELSE/IFBLEND behavior, guarded depth-0 IFEND, LET compound operators including zero division and float bitwise/modulo rules, x87 truncation, and the `0x027f` control word.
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

- **Offline**: decode all 595 scripts and expand control flow into a command stream, using the main path first and real branches from replay records.
- **Oracle**: Unicorn loads the SDK/game binary and calls real handlers for each command (generalizing `uc_cmd.CmdHarness.run_handler` with real allocator, variables, layer table, and file loader connected to port-decoded pixels), exporting a state snapshot after each command: layer properties and buffer summary, variables, scheduler, and text state.
- **System under test**: yu-rt/yu-engine executes the same command stream via `euphoria-perf` replay and exports the same snapshots.
- **Comparison**: compare per command and report the first divergence with command, pc, and both states. Start with the four performance scenario recordings, then extend to title → settings → save/load → long dialogue.
- **Branching and coverage**: when a path is not reached by static approximation, evaluate `IF` conditions on both sides; identical state guarantees the same branch so the full game can follow one path without manual branch traces.
- **Current progress**: an environment-gated command trace (`EUPHORIA_COMMAND_TRACE`, `EUPHORIA_COMMAND_TRACE_FRAMES`) and per-frame layer snapshot export are implemented. The first `title-config` pass recorded 1,120 frames, about 31.7 million logical commands, and about 540 thousand domain calls (CG ~447k, WINDOWINFO ~64k, CGACT 1,017). The Unicorn replay oracle now runs real engine lookup/creation/insertion and CG/CGACT/CGEND/CGINFO handlers over the root layer tree with its window roots, normalizes paths and `cg/`/`cgsys/` asset prefixes, routes compositor and image worker jobs synchronously, loads asset pixels from the corpus PNGs, and keeps the engine's 1×1 default for missing assets. Bounded per-address code hooks reduced a 40-frame replay from about 14 minutes to about 75 seconds. The 40-frame `title-config` trace now matches with zero layer divergence on both SDK and game builds (`run_p4_replay_oracle.py`, 40 frames compared, zero faults, eleven recorded missing assets). Port fixes along the way covered the `RECTPAINT3` alpha flag rule and the `SIZE` family's source-to-target transparency flag copy. A suspicious full-run snapshot value remains open: `CGS100` has `z = 4551686018427387903`, matching a double `2^-12` bit pattern while other layers have normal integers; the creating command still needs investigation.
- **Remaining**: replay the full 1,120-frame `title-config` trace and the other scenario traces (menu/settings, dialogue, effects, save/load) with zero divergence, keep per-command comparison diagnostics, and investigate `CGS100`'s Z value.

Acceptance: at least one complete replay covering title, settings, in-game dialogue, CG effects, and save/load has zero snapshot divergence on both sides; every divergence fix gets a vector suite; every `(command, keyword_set)` reported by `audit_corpus_coverage.py` is executed at least once in replay or documented as unreachable with reason.

## Phase Ⅳ extension · Real-render frame-pixel oracle and GDI boundary validation — Pending

This extension starts only after Phase Ⅳ has zero harness faults and zero layer-table divergence for the scenario frames it validates. A faulted replay is diagnostic evidence only and must never be used as pixel ground truth.

### Current basis and prerequisites

- Phase Ⅳ already has `EUPHORIA_COMMAND_TRACE`, `GfxState::trace_snapshot`, and `reverse/scripts/run_p4_replay_oracle.py`; the comparison currently checks the end-of-frame layer table, not the final screen pixels.
- Full-scenario traces can be generated and replayed in parallel. `boot-title` already has zero layer divergence, but other full scenarios still show `CGACT` faults (for example `TEXT` and fixed-rectangle `SIZE2`) followed by cascading `CG`/`CGEND` faults and layer divergences. Faults must be cleared before a frame can enter pixel validation.
- The oracle currently skips several query or non-layer commands such as `CGINFO`, `FONT`, and `FONTINFO`. `CGACT TEXT` must either use GDI API stubs or be marked explicitly as skipped/stubbed (with a recorded count or diagnostic); it must not rely on a caught exception and continued execution with hidden state pollution.

### Reachable scope: GDI API-level simulation

- GDI API stubs can be installed by replacing IAT entries in Unicorn. `reverse/scripts/uc_text.py` already provides stdcall-correct stubs for `GetDC`, `CreateCompatibleDC`, `CreateFontIndirectA`, `CreateDIBSection`, `SetBkMode`, `SetTextColor`, `TextOutA`, `DeleteObject`, `ReleaseDC`, and records calls, returned handles, and test pixel patterns.
- `docs/RE-EUPHORIA.md` records that the GDI object-preparation function `0x43d819` has been executed with these stubs for font metrics, cache hits, call order, and layout semantics.
- Wiring these stubs into the oracle's full-scenario replay should first eliminate the `CGACT TEXT` faults and the cascading faults in `CGACT`/`CGEND`, while producing explicit call/structural records for text frames.
- These API-level stubs validate calls, metrics, layout, caches, and structural behavior only. They do not provide Windows GDI glyph pixel truth.

### Boundary: Windows GDI glyph-level rasterization is unavailable

- Glyphs written by `TextOutA` into a 1-bpp DIB are generated by the Windows GDI font rasterizer, whose output depends on the Windows version, font files, and hinting/anti-aliasing rules. The current host is macOS, with no real Windows GDI; Unicorn loads the game executable only and does not run full Windows DLLs or the Windows kernel.
- FreeType or Pillow approximations can only produce similar glyphs, not guaranteed pixel-identical ones.
- `docs/RE-EUPHORIA.md` excludes Windows runtime, GDI differential, and Windows GDI glyph pixel equality from this verification plan. Maintain that boundary: exact GDI pixel matching requires reference frames captured on real Windows/Wine or approved manual screenshot anchors, and pure Unicorn stubs must not be presented as glyph pixel truth.

### Frame-pixel comparison stage

- **Goal**: after the real layer-tree state matches, compare rendered result frames rather than only layer-table fields.
- **Reference side**: in `uc_oracle.py` / `uc_compositor.py`, drive the real CPU compositor on the real layer tree through the genuine composition path (`Compositor.compose` / `0x421904`, frame-start cleanup/flush `0x426c70`, and related real paths) and emit the engine's screen BGRA pixels.
- **Port side**: render the same frame with the deterministic soft renderer. Do not use the GPU/wgpu backend as strict pixel truth at first because documented GPU/CPU contract differences exist (Lighten/Darken, Subtract, MMX/fixed-pipeline rounding, and so on).
- **Digest first, then localize**: compare a frame digest or hash by default; on mismatch, export full pixels and report the first differing coordinate and a local difference patch. Support selected frames and a development single-frame debug mode.
- **Explicit comparability scope**: strict pixel comparison is allowed only for non-GDI regions/frames whose layer states are fault-free and identical. GDI/font regions, video/movie layers, window-system paths, and unmodeled D3D9/GPU paths must be marked "not comparable / structural validation only" rather than silently passing. GPU paths use their documented contracts or a separate tolerance and are not part of soft strict-pixel acceptance.
- **Cost control**: do not export or compare full 1024×768 pixel buffers every frame by default; use frame digests, sampled frames, and on-demand single-frame exports.

### Deliverables and acceptance

1. The oracle integrates the GDI API stubs and the minimum required system-call stubs; complete scenario replays finish with zero harness faults on both SDK and game builds.
2. All complete scenario traces reach zero layer-table divergence on both SDK and game builds.
3. For non-GDI scenario frames, the soft renderer and the real CPU compositor match pixel-for-pixel, or every difference is recorded with an explicit explanation.
4. GDI/text frames record API calls and structural results, explicitly distinguishing "layout/state passed" from "GDI glyph pixels unverified".
5. For GDI text frames that require pixel truth, document the external Windows/Wine reference-frame or approved manual-anchor workflow; do not force those captures into the pure-Unicorn loop.

Acceptance for this extension requires the prerequisites above: no pixel comparison is reported as passed for a faulted frame or a frame with layer-table divergence, and every excluded region/category is listed explicitly.

### Wording and evidence discipline

- Zero layer-table divergence across scenarios does not mean the whole implementation is fully confirmed.
- GDI API stubs do not mean Windows GDI glyph pixels have been verified.
- A passing frame digest is not equivalent to every pixel passing; do not claim pixel-level replay comparison without oracle pixel output.
- Do not misclassify GPU-backend contract discrepancies as real engine errors, and do not use tolerances to hide real soft-path pixel errors.

## Phase Ⅴ · Closeout and continuous guards — Pending

- Maintain a CI-style local evidence-to-test link check listing both "evidence without consumer" and "hand-copied expectation" debt.
- Rewrite §15.5 remaining items: each is either closed or states the reason it cannot be verified (GPU/GDI/timing) and the manual approval method.
- Recompute documentation grades from actual evidence and remove every `pending` phrase not backed by current evidence.
- Carry the frame-pixel oracle results and the explicitly unverified GDI/GPU-scoped regions into final documentation and guard checks; do not replace or delete the existing closeout and continuous-guard duties.

Acceptance: the checks above produce empty output (including `check_doc_refs.py`: every referenced file and Rust/Python symbol exists); documentation grades match evidence files one-to-one; all Rust suites and 37+ Unicorn suites pass; documents state current facts only, without historical "previously wrong/corrected" narratives (history stays in RE-GOAL progress and git log), and every address/behavior has generator or execution evidence.

## Execution protocol

Process phases in order and take the next item each round. For each completed item: make evidence mechanically readable → add Rust consumer → fix the port first for any discovered deviation (and record it in GOAL-2.0 Ⅰ) → update documentation grades → update `SHA256SUMS` → commit. Never replace mechanical links with hand-copied values; never edit evidence to make tests pass; document every harness stub or approximation and its effect on results.
