# YU-RIS 0.474 reverse engineering

Core reverse-engineering material for the Euphoria Switch port.

## Layout

| Path | Contents |
| --- | --- |
| `../docs/RE-EUPHORIA.md` and `../docs/reverse/*.md` | Semantic reference and SDK↔game address map: 23 topical volumes in `../docs/reverse/` (global `§` section numbering), indexed by `../docs/RE-EUPHORIA.md`. Evidence grades: static `[S]`, Unicorn `[U]`, corpus `[C]`, manual `[M]`, port source/contract `[P]`. |
| `../docs/reverse/` (volumes `21`–`23` for `§14` and `§17`) | **Reproduction and verification guide**: methodology and environment setup in `21-reproduction-setup-and-evidence.md` (`§14`, `§17.1`–`§17.7`), Docker Wine execution in `22-wine-cross-oracle.md` (`§17.8`), SMT/mutation/recompute audits and cross-oracle boundaries in `23-smt-mutation-and-verification-bounds.md` (`§17.9`–`§17.10`), all indexed by `../docs/RE-EUPHORIA.md`. |
| `commands/` | 1-based/labelled command text tables used by guard checks (`TABLE-B-SDK.txt`, `TABLE-B-GAME.txt`, `YSC-GAME-0474.txt`, etc.); runtime schemas come from extracted `ysc.ybn`. |
| `evidence/` | Committed validated pixel/state vectors, address maps (`sdk_game_map.json`), and corpus audits. Never modified by default suite runs or `--check`. |
| `claims/` | Machine-checkable documentation-consistency baselines and deterministic cross-oracle summaries: `original_sections.json` (freezes the 80 original `§0`–`§15` section numbers, titles, and heading grades), `smt_summary.json`, `wine_trace_summary.json`, `mutation_summary.json`, `recompute_summary.json`, `blind_review_reconciliation.json`, `evidence_links_audit.json`, `rust_test_binding_plan.json`, `coverage_and_vm_trace.json`. All `claims/*.json` are listed in `SHA256SUMS` and checked by `verify_doc_claims.py --fast`. |
| `wine/` | Docker-contained Wine 9.0 (`linux/amd64`, multiarch `win32` prefix) verification environment: `Dockerfile` (pinned `ubuntu:24.04` digest, build-time 32-bit PE exit-42 smoke gate), `smoke.c`, `run-in-docker.sh` (macOS host entry; build context limited to `reverse/wine` + `requirements-verify.txt`, read-only input mounts, staging `/work` without `.git`), `build-runner.sh`, and C/ASM sources in `src/` (`launcher.c` W1/W2/observe modes, `runner_lib.c`, `worker.c`, `worker.h`, `abi.S`). Built helper `.exe`/`.dll` binaries stay inside containers or gitignored `.work/` and are never committed. |
| `scripts/` | Executable analysis tools, `bootstrap.py` extractor, `verify_doc_claims.py` verifier, `paths.py` path/SHA-256 resolver, and Unicorn harness snapshots. |
| `ghidra/` | Ghidra scripts for function creation, listing, vtable inspection, and decompilation. |
| `local.example.json` | Committed template for `local.json` (`sdk_exe`, `game_exe`, `game_data`). |
| `local.json` (gitignored) | Optional per-machine executable and game-data paths; never committed. |
| `.work/` (gitignored) | Generated runtime data: `extracted/ysbin/*.ybn` (from `bootstrap.py`), `manifest.json`, `results/`, `harness_kw_coverage/`. |
| `.venv/` (gitignored) | Optional per-user Python virtual environment inside `reverse/` for `scripts/requirements.txt`. |

Game assets remain in project-level `game/` (including `game/pac/bn.ypf`); `.exe` binaries and unpacked `.ybn` files
are never committed under `reverse/`.

## Reproduction

Reproduction and verification guides (indexed by `../docs/RE-EUPHORIA.md`):

- Setup, bootstrap, `verify_doc_claims.py` modes, evidence write policy, and boundaries (`§14`,
  `§17.1`–`§17.7`): [`21-reproduction-setup-and-evidence.md`](../docs/reverse/21-reproduction-setup-and-evidence.md),
  especially [`§17.4`](../docs/reverse/21-reproduction-setup-and-evidence.md#174-verifying-the-documentation-against-the-engine)
  and [`§17.5`](../docs/reverse/21-reproduction-setup-and-evidence.md#175-running-and-updating-evidence-suites-safely).
- Docker Wine cross-oracle execution (`§17.8`):
  [`22-wine-cross-oracle.md`](../docs/reverse/22-wine-cross-oracle.md#178-wine-in-docker-w1-w2-real-dialogboxparama-and-image-audit-s-u).
- Z3 SMT proofs, mutation audit, independent oracle, and cross-oracle boundaries (`§17.9`–`§17.10`):
  [`23-smt-mutation-and-verification-bounds.md`](../docs/reverse/23-smt-mutation-and-verification-bounds.md).

```sh
python3 reverse/scripts/verify_doc_claims.py --fast
python3 reverse/scripts/bootstrap.py --sdk-exe /path/to/yu-ris.exe --game-exe game/euphoriaHD.exe
python3 reverse/scripts/verify_doc_claims.py --with-binaries --with-unicorn --sdk-exe /path/to/yu-ris.exe --game-exe game/euphoriaHD.exe
bash reverse/wine/run-in-docker.sh --sdk-exe /path/to/yu-ris.exe --game-exe game/euphoriaHD.exe --task all
python3 reverse/scripts/verify_smt_equivalence.py   # venv with scripts/requirements-verify.txt
```

Evidence output rules (for the **71** `run_*.py` scripts in `reverse/scripts/`):

- **9 `evidence_io.py` suites route through `emit_json`/`emit_text` defaults** and therefore write to
  gitignored `reverse/.work/results/` (never `reverse/evidence/`) by default, support read-only `--check`
  comparison against `reverse/evidence/`, and write `reverse/evidence/` only with `--write-evidence` or
  `--update`: `run_flow_vectors.py`, `run_flow_sequences.py`, `run_p3_eval_tags.py`,
  `run_p3_decoder_table.py`, `run_p0_arg_ranges.py`, `run_p2_remaining_commands.py`, `run_let_vectors.py`,
  `run_cgact_subregion_survey.py`, and `run_row_kernel_vectors.py`. `expand_corpus_coverage.py` (not a
  `run_*.py`) also routes its final output through `emit_json` (`--check` is read-only on evidence, though it
  still writes its intermediate plan into `.work/results/`).
- **2 `evidence_io` users handle `--check` themselves and write `reverse/evidence/` by default:**
  `run_cgact_full_filter_vectors.py` and `run_cpu_blend_mode_tables.py` (`--check` is read-only;
  `--write-evidence`/`--update` writes committed files).
- **`--write-evidence` or `--update`** on `evidence_io` suites explicitly writes to `reverse/evidence/`
  (regenerate `SHA256SUMS` afterward).
- **Of the other 60 `run_*.py` scripts** (none of which imports `evidence_io`): **48** write directly to
  `reverse/evidence/` (`EVIDENCE_ROOT`) on a normal run — including `run_cpu_blend_grid.py`, where
  `--check N` only sets an internal recheck sample count (`sys.argv[2]`) and **still overwrites**
  `evidence/` files. The remaining **12** default to paths outside `reverse/evidence/`:
  - `run_scriptpos_ctx_replay.py` and `run_mm3_initial_replay.py` never write `reverse/evidence/`; they
    accept `--check` for CLI compatibility, but **still write their summary JSON to
    `reverse/.work/results/` unless `--no-output` is passed** (`--check` is not a no-output switch).
  - `run_p4_replay_oracle.py` (writes under `WORK_ROOT` unless `--evidence` is passed, which switches
    its output to `EVIDENCE_ROOT`), `run_vm_fingerprint_diff.py` and `run_wine_suite.py` (write under
    `.work/results/` / `YURIS_RE_WORK`; touch `reverse/claims/` only with `--write-claims`),
    `run_reference_frame_validator.py` (uses a temp directory only), and the six VM oracle/task-loop
    scripts `run_vm_boot_task_loop_oracle.py`, `run_vm_timeline_oracle.py`,
    `run_vm_timeline_task_loop.py`, `run_vm_scenario_task_loop.py`,
    `run_vm_scenario_task_loop_oracle.py`, and `run_vm_scenario_prefix_oracle.py` (write to their
    `.work`/explicit output paths, not `reverse/evidence/`).
  Always inspect a script's `open`/`write_text`/`emit_*` target before running it on a clean checkout.
  `common.py` and `paths.py` locate exes via `YURIS_SDK_EXE` / `YURIS_GAME_EXE` / `reverse/local.json` / defaults;
  `bootstrap.py` extracts `ysbin` from `game/pac/bn.ypf` into `reverse/.work/extracted/ysbin/`.

### Rendering, compositor, and pixel suites

| Script | Checks | Evidence output |
| --- | --- | --- |
| `run_cgact_pixels.py` | Command-level pixels for every CGACT operation; **both builds**, rows must be identical | `cgact_pixels.tsv`, `cgact_pixels_game.tsv` |
| `run_cgact_matrix.py` | Complete CGACT command matrix (TEXT/BNO included) | `cgact_matrix_vectors.json` |
| `run_cgact_vectors.py` | CGACT clamp, COPY2, SIZE/MEIDO terminal behavior, RECTPAINT3 | `cgact_command_vectors.json` |
| `run_merge_copy_vectors.py` | MERGE2 opaque region, dual-alpha dispatch, COPY2 frozen copy | `merge_copy_vectors.json` |
| `merge_overflow.py` | MERGE overflow probes | `merge_overflow_vectors.json` |
| `run_rotation_vectors.py` | Full integer-angle rotation kernel table | `rotation_vectors.tsv` |
| `run_reachability_vectors.py` | SAIDO/ROTATION disputed-boundary outputs | `reachability_vectors.json` |
| `run_rectpaint_flag.py` | Transparency flag after each RECTPAINT variant | `rectpaint_flag_vectors.json` |
| `run_default_paths.py` | Startup CPU levels, SIZE2 setup selection, SIZE4 kernel selection | `default_paths.json` |
| `run_render_compositor.py` | Z order/reinsertion, visibility/occluder, nested groups, clipping, FILE+SX+SY, blend modes, masked jobs, odd surfaces, CGACT masks | `render_compositor_vectors.json` |
| `run_render_dirty.py` | Dirty-rect propagation and touch worker | `render_dirty_vectors.json` |
| `run_group_canvas_history.py` | Group canvas reset/reuse across frames: dirty rect, canvas/root pixels and job trace for hide/move/shrink/show/empty/sibling/alpha cases; both builds | `group_canvas_history_vectors.json`, `group_canvas_history_vectors_game.json`, `group_canvas_history_vectors_game_diff.json` |
| `run_render_states.py` | DXDRAW presenter render/sampler/texture-stage states per MODE | `render_state_vectors.json`, `render_state_table.tsv` |
| `run_render_boundaries.py` | RESIZE/ROTATION/SIZE2/RECTPAINT/COPY2 boundary cases | `render_boundary_vectors.json` |
| `run_render_samplers.py` | D3D device sampler/present states | `render_sampler_vectors.json` |
| `run_render_residuals.py` | CGINFO COLOR packing/bounds and SAVE thumbnail serializer branch | `render_residual_vectors.json` |
| `run_render_frame_timing.py` | Frame-loop stage order, rerun flag, E/A flush, blit pixel, dirty clear, frame skip, group SX early compose | `render_frame_timing_vectors.json` |
| `run_p0_transition_mask.py` | CG[T/TID/TA] mask transition LUT, masked job channel reads, odd-softness kernel edges (TA=65, one opaque alpha-write case, per-pixel alpha), CG[MID], image constructor defaults | `p0_transition_mask_vectors.json` |
| `run_p0_cginfo.py` | CGINFO basic, ONMOUSE*, TRIM | `p0_cginfo_vectors.json` |
| `run_p0_tone_kernels.py` | MEIDO/AKARUSA/REVERSE/SAIDO kernel differential (1,000 cases) | `p0_tone_kernel_vectors.json` |
| `run_cpu_blend_grid.py` | CPU blend grid/rows/capture; **tool usage** `--check 60` or `--game`; game run also records first-row `mm3` state | `cpu_blend_{grid,rows,capture,transition}.*`, `cpu_blend_mm3_game.json` |
| `run_cpu_blend_mode_tables.py` | Extracts all 16 64K integer blend lookup tables for CPU `MODE` 3–18 (`(src << 8) \| dst` byte index, 1,048,576 bytes total), verifies SDK == game and probes real `0x65` lookup wrappers (`--check` read-only; `--write-evidence` or default writes `.bin` and `.json`) | `cpu_blend_mode_tables.bin`, `cpu_blend_mode_tables.json` |
| `run_row_kernel_vectors.py` | Records real machine-code unmasked (`0x65`/`0x67`) and masked (`0x66`/`0x68`) row-kernel vectors: 6,840 + 6,840 = 13,680 cases × 2 rows per build (`--game` selects game; writes via `emit_text` to `.work/results/` unless `--write-evidence` or `--update` is passed) | `row_kernel_vectors.json` (and `_game` with `--game`) |
| `run_cgact_subregion_survey.py` | CGACT 23-filter full/sub-region and `ID2` survey through real handler `0x426fd4` on 5×4 source (`region_sub = [1,1,2,2]`), dual `malloc` fill `0x00`/`0xAB` per-byte `pixel_mask`, 86 accepted + 6 rejected per build (`--game` selects game; default `.work/results/` via `emit_text`, `--write-evidence` or `--update` writes evidence, `--check` read-only) | `cgact_subregion_survey.json`, `cgact_subregion_survey_game.json` |
| `run_cgact_full_filter_vectors.py` | CGACT 24-filter full-region matrix (`f7e` 0/1, multiple `SET`/`SET2`, `ID2` on/off) on real handler: 744 cases per build (736 accepted + 8 rejected with `0x18bb2`), dual `malloc` fill `pixel_mask`, zero harness faults (`--game` selects game; `--check` read-only, otherwise writes `evidence/`) | `cgact_full_filter_vectors.json`, `cgact_full_filter_vectors_game.json` |
| `blend_reference.py` | Integer reference for every 0.474 blend kernel; exits non-zero on mismatch (**tool**) | — |
| `run_unsized_set.py` | CG layer-set creation needs `Z`+`SX`+`SY`; zero-dimension sets are never composed; sized sets compose and clip children; CGINFO SX/SY, COPY2, missing-parent rejection | `unsized_set_vectors.json` |
| `run_empty_canvas_flag.py` | A `FILE=''` canvas keeps the transparency flag clear: job 0x65 blends all four bytes by the layer alpha (the grey `(128,128,128,0)` pixel lands opaque); flag set -> job 0x67 | `empty_canvas_flag_vectors.json` |
| `uc_oracle.py` / `run_p4_replay_oracle.py` | Phase-IV replay oracle: the real engine code keeps the layer tree (real ID classifier `0x40ccbc` with the start-up's path-special table, byte-exact latin-1 names and CP932 asset keys, real lookup/creation, insertion, CG/CGACT/CGEND, E/A flush, corpus PNGs for `FILE=`, 1×1 missing-asset fallback); replay runs synchronously with bounded hooks, skips and counts `CGACT TEXT`, uses `EUPHORIA_PRELOAD_FILE` for trace asset keys and can select `--game`; replays a recorded `EUPHORIA_COMMAND_TRACE` stream and compares the layer table with the port's per-frame `gfx_snapshot` line by line, plus per-command `gfx_rows` and optional `gfx_state` (full layers, numeric text style, image-buffer digests; `EUPHORIA_COMMAND_TRACE_STATE=1`, optionally filtered by `EUPHORIA_COMMAND_TRACE_STATE_FRAMES`), `FONTINFO` numeric style queries, integer `CGINFO`/`WINDOWINFO` queries and RGB frame digests (`--trace`, `--scenario`, `--max-frames`, `--stop-on-divergence`, `--evidence` writes into `reverse/evidence`) | development runs: `p4_oracle_<scenario>.json` in the work directory |
| `uc_task_loop.py` / `run_vm_task_loop_vectors.py` | Phase-IV real VM task-loop harness: real scheduler loop `0x404208`, pre-bound synthetic script tables, real LET/WAIT/CG/CGINFO handlers, variable store, task ordering and wait gating, timer/cursor stubs; SDK/game task-loop vectors | `vm_task_loop_vectors.json`, `vm_task_loop_vectors_game.json`, `vm_task_loop_vectors_game_diff.json` |
| `run_vm_scenario_task_loop.py` / `run_vm_scenario_task_loop_oracle.py` / `compare_vm_scenario_task_loop.py` | Real `SYSTEM_START` scenario boot/task graph with on-demand scripts/labels/variables and per-command VM state fingerprints; port/SDK/game prefix parity | `vm_scenario_boot_title_1000.json`, `vm_scenario_boot_title_1000_port.flat.tsv`, `vm_scenario_boot_title_1000_unicorn.flat.tsv`, `vm_scenario_boot_title_1000_game.flat.tsv` |
| `run_vm_scenario_prefix_oracle.py` | Bounded port/Unicorn command-identity comparison with final variable capture; locks the real `cgsys/wide_left` size/color branch and the nested-asset `FILEINFO` branch | `vm_scenario_boot_title_55435.json`, `vm_scenario_boot_title_55435.flat.tsv`, `vm_scenario_boot_title_450000.json`, `vm_scenario_boot_title_450000.flat.tsv` |
| `run_vm_boot_task_loop_oracle.py` | Complete `SYSTEM_START` boot through its first real `WAIT` (`s9@121`, `wait_frames=1`, `wait_deadline=0`): compares per-command task/wait/IF/LOOP/GOSUB state, task order, and store fingerprints via the full-trace SHA-256 chain (all 1,920,692 rows), plus first/last per-command sample rows and the full frame-end store snapshot; declared exclusion `1146` (`MATH POW` Borland x87 `pow` approximation vs host `powf` on `10^15..10^18`, recorded separately with SDK==game and all other 1,691 slots equal) | `vm_boot_task_loop.json`, `vm_boot_task_loop_port.flat.tsv`, `vm_boot_task_loop_unicorn.flat.tsv`, `vm_boot_task_loop_game.flat.tsv` |
| `run_vm_timeline_task_loop.py` / `run_vm_timeline_oracle.py` | Scenario input/timer timeline and later multi-task graph: 8 logical frames (`now_ms = frame*16`), deterministic `timeline.tsv` cursor/mouse/key `down`/`up`/`pulse` events driven through the binary's own producer callbacks (`0x451814`/`0x4517f4`/`0x4517dc`/`0x4517c4`) and `KEYLAST`/`MOUSELAST` latches, exact 3,000,000-command budget (`Yield` stop, no `ExitProgram` side effect), per-command chain hash and sampled windows; covers creation and execution of `SYSTEM`, `es.IDSubTask`, `es.IDSubTask2`, `es.IDBtnTask`, `es.ScenarioScript` | `vm_timeline_multitask.json`, `vm_timeline_multitask_port.flat.tsv`, `vm_timeline_multitask_unicorn.flat.tsv`, `vm_timeline_multitask_game.flat.tsv` |

### Command, VM, save, text, and media suites

| Script | Checks | Evidence output |
| --- | --- | --- |
| `run_ea_vectors.py` | E/A lifecycle on real CG handler, flush worker, and release function | `ea_lifecycle_vectors.json` |
| `run_ea_sequences.py` | E/A sequences: CGINFO live reads, relative A, group flush, COPY, FILE rebind/resize, alpha operators, CGEND, missing layer | `ea_sequence_vectors.json` |
| `run_cgact_implicit.py` | Which layers a CGACT creates implicitly: every pixel operation on a missing ID and on a missing ID2 (`Z`, `A`, `E`, size; a missing ID is never created, a missing ID2 is created with `Z=1`), both builds (`--game`) | `cgact_implicit_vectors.json`, `cgact_implicit_vectors_game.json`, `cgact_implicit_vectors_game_diff.json` |
| `run_path_normalize_vectors.py` | ID classifier `0x40ccbc` (game `0x40d00c`) for real over the phase-Ⅳ trace IDs and the edge list, both flag values: base prefixing, absolute `:`, `./`/`../`, empty components, trailing-slash return, space error 100242, CP932 trail bytes (`--game`, `--ids`) | `path_normalize_vectors.tsv`, `path_normalize_vectors_game.tsv`, `path_normalize_vectors_game_diff.json` |
| `run_let_vectors.py` | LET stores (menu/window/KEYLAST/MOUSELAST bytes, `_TEXT`, mouse-L counters, INP); supports `--check` and default `.work/results/` output | `let_command_vectors.json` |
| `run_flow_vectors.py` | LOOP/IFBREAK/IFCONTINUE/LOOPBREAK/LOOPCONTINUE/WAIT/GO/GOSUB/RETURN/TASK entry vectors, including corpus-shaped GOSUB positional parameter lists up to position ten; supports `--check` and default `.work/results/` output | `flow_command_vectors.json` |
| `run_flow_sequences.py` | LOOP cycles, GOSUB→RETURN, cross-script GO, IFEND levels, guarded depth-0 IFEND, TASK Z insertion; supports `--check` and default `.work/results/` output | `flow_sequence_vectors.json` |
| `run_input_loop.py` | Pad-counter producers (hold/reset/idle) | `input_loop_vectors.json` |
| `run_load_vectors.py` | LOAD[ID] variable/image restore, file-I/O stubs, 2014 +8 image header | `load_command_vectors.json` |
| `run_scheduler_vectors.py` | Scheduler loop, WAIT, click wait, timestamp skip, TASKEND unlink, new task | `scheduler_vectors.json` |
| `run_text_vectors.py` | Glyph metrics, GDI object cache, page clear, click wait, newline, page-full prepass | `text_state_vectors.json` |
| `run_bno_vectors.py` | BNO default/ink-only/right-edge rejection/negative-x clamp/outline/advance | `bno_command_vectors.json` |
| `run_p0_arg_ranges.py` | Decoder keyword range kinds 1–28 and float-typed CG keyword truncation; supports `--check` and default `.work/results/` output | `p0_arg_range_vectors.json` |
| `run_p0_flow_let_ops.py` | LOOPEND/IFBREAK/ELSE/IFBLEND/RETURN and LET int+float operator tables | `p0_flow_let_ops_vectors.json` |
| `run_p0_fpcw.py` | x87 control word under three control-word settings for evaluator and rotation kernel | `p0_fpcw_vectors.json` |
| `run_p0_redeclare.py` | Post-decode transparent-pixel normalisation and INT/FLT/STR runtime redeclaration | `p0_redeclare_vectors.json` |
| `run_p0_transition2.py` | CGACT TRANSITION2 builder tables (8 SET/SET2 pairs), 3 sweeps, 1,440-case grid | `p0_transition2_vectors.json` |
| `run_p0_dialog_underscore.py` | DIALOG MessageBoxA ordinals/input dialog and `_` formatted append | `p0_dialog_underscore_vectors.json` |
| `run_p0_window.py` | WINDOW caption/A/E/FLASH/size/WSX/WSY/window-0 constraints, chrome modes (MINIMIZE/MAXIMIZE/MAXMODE/MINMODE) and WINDOWINFO queries | `p0_window_vectors.json` |
| `run_p1_var_and_save.py` | VARACT/VARINFO and SAVE/LOAD arrays & strings | `p1_var_save_vectors.json` |
| `run_p1_word_font_math_win.py` | WORD/FONTINFO/MATH/MATH3D/WINDOWINFO, including MT19937 RND | `p1_word_font_math_win_vectors.json` |
| `run_p1_math3d_and_blends.py` | Game-binary MATH3D branches plus blend-mode vectors through the compositor | `p1_math3d_and_blends_vectors.json` |
| `run_p2_system_media.py` | SOUND/MOVIE volume & pan, SOUND PAUSE/END, FPS, INPUT, MOUSE, MOVIEINFO (VOLUME/PLAY), YMVINFO, TASKINFO (LINE/FILE0/FILENO), FILEINFO | `p2_system_media_vectors.json` |
| `run_p2_remaining_commands.py` (supports `--check` and default `.work/results/` output) | The 22 commands without other dynamic evidence (`S_INT..S_STR`, `END`, `*END`, `*INFO`, `MENU`, `CLIPACT`, `TRAY`, `FILEACT`, `ERROR`; game-only `PRODUCT` and `SYSTEMINFO`); handler addresses and command ids from `commands/TABLE-B-NAMED.txt` | `p2_remaining_commands.json` |
| `run_font_slots.py` | FONT slot selection (BNO/NO/COLOR/COLOR2/BOLD/ANTIALIASING/SX/SY), TEXT OUTPUTMODE and CG MIPMAP/TEX through the real handlers on the replay oracle's GDI stubs | `font_slot_vectors.json` |
| `run_p2_mouse_vectors.py` | MOUSE keyword sets no replay reaches (`CLICK+MODE+TIME+WHEEL`, `CURSOR`, `HX+HY+ID`), MODE/TIME/flags, the custom cursor asset path, X/Y warp and the frame-loop cursor policy | `p2_mouse_vectors.json` |
| `run_p3_decoder_table.py` | Real decoder over extracted `ysc.ybn` (run `bootstrap.py` first): 104 commands with none/full arguments, keyword table, 70 corpus commands' range checks; supports `--check` and default `.work/results/` output | `p3_decoder_table_vectors.json` |
| `run_p3_cg.py` | `CG` creation/update: FILE/RID/Z rules, missing-Z `0x18790`, FILE rebind, RID alias, `A` operators and record bytes, T/TID/TA | `p3_cg_vectors.json` |
| `run_p3_dispatcher.py` | Image-op dispatcher `0x429f19`/`0x4299a1`: all 27 cases, allocation formula, in-place MONO/RECTPAINT, COPY/COPY2 regions | `p3_dispatcher_vectors.json` |
| `run_p3_eval_tags.py` | All 31 evaluator tag handlers: nesting, OOB, int64/x87 boundaries, casts 105/115, 4 KiB string boundary; supports `--check` and default `.work/results/` output | `p3_eval_tags_vectors.json` |
| `run_screen_copy_timing.py` | Layer-set CGACT flushes E/A and composes synchronously (`in_dl=1`) before COPY2; records handler steps | `screen_copy_timing_vectors.json` |

### Bootstrap, verification, and read-only replay scripts

| Script | Purpose | Output |
| --- | --- | --- |
| `bootstrap.py` | Pure-stdlib `bn.ypf` (`YPF` v474) index parser and zlib/adler32 extractor for `ysbin/*.ybn` plus two-exe SHA-256 checks and `ysc`/`yse`/`yst_list` fingerprint assertions; `--check-only`, `--manual-dir` optional; idempotent | `reverse/.work/extracted/ysbin/*.ybn`, `reverse/.work/manifest.json` (or nothing with `--check-only`) |
| `verify_doc_claims.py` | Bidirectional doc↔engine verifier: default/`--fast` pure stdlib (files/hashes, `§3.1` vs command tables and `sdk_game_map.json`, diff JSON counters, corpus counts and `.work` recomputation, README script registry, `SHA256SUMS`, frozen 80 `§0`–`§15` titles/grades and `§16` uniqueness, all links and `#` anchors, Prev/Next/Contents navigation, command flags across volumes); `--with-binaries` (PE timestamps, range tables, rebuilt handler/tag tables vs `§3.1` and `§15.3`, evaluator starts, `yse` code pairs, `1.28` constants); `--with-unicorn` (read-only replays and `--check` suites) | Console report only (never writes `evidence/` or docs) |
| `run_scriptpos_ctx_replay.py` | Unicorn replay of §15.6.2 snapshot scope write intervals (VARS and parameter slots and `+0x450` untouched), four-reporter stop-byte matrix, and GOSUB `pre_D` `0/62/63/64` boundaries on SDK/game (`--build`, `--game`, `--sdk-exe`, `--game-exe`; never writes `reverse/evidence/`) | `reverse/.work/results/scriptpos_ctx_replay.json` by default; `--no-output` writes nothing (`--check` does not suppress output) |
| `audit_wine_image.py` | Triple check that the Wine Docker image has zero copyrighted game assets (history command text, container FS names/SHA-256, `docker save` layer blobs); exits non-zero on any hit | `.work/results/wine_image_copyright_audit.json` (`--out` override) |
| `independent_recompute.py` | Stdlib-only YSCM/YSTB/YSTL and kernel formula re-implementation (no Unicorn imports); 3-way and kernel checks | `.work/results/independent_recompute.json`; `claims/recompute_summary.json` with `--write-claims` |
| `verify_smt_equivalence.py` | Z3 bit-vector proofs of SCRIPTPOS/GOSUB/LOOP/blend/tag models vs closed formulas, with negative `sat` controls and x87 scope notes | `.work/results/smt_summary.json`; `claims/smt_summary.json` with `--write-claims` |
| `wine_cases.py` | Shared deterministic Wine/Unicorn input patches (reporters, SER/DESER, GOSUB, decoder A/B, tag 94, scheduler, full-CG fault) and Unicorn reference run | Case files and `unicorn_{build}.json` in `.work/wine-inputs/` or `--out-dir` |
| `wine_unicorn_oracle.py` | Unicorn reference runner with identical IAT stub semantics (`DialogBoxParamA`/`ShowCursor`), FPCW `0x027F`, and non-`fs:` NULL-page read guard; library module for `run_wine_suite.py` | — (module) |
| `compare_wine_unicorn.py` | Case-by-case diff of Wine and Unicorn outputs; exits non-zero on any mismatch, empty file, or zero completed cases | `--out` JSON; `claims/wine_trace_summary.json` with `--write-claims` |
| `run_wine_suite.py` | Container-side Wine W1/W2, unstubbed `DialogBoxParamA` (`WM_COMMAND 0x40a`), anti-debug, and whole-exe startup observer | Logs/results under `YURIS_RE_WORK`; `claims/wine_trace_summary.json` only with `--write-claims` |
| `mutation_probes.py` | Mutation probe suites (`baseline` pre-augmentation probes and `augmented` probes) for DESER, SER, GOSUB, flow depth, decoder range, reporter stores, and tag arithmetic | — (module for `mutation_audit.py`) |
| `mutation_audit.py` | Instruction-boundary byte mutants on in-memory PE copies; baseline/augmented suites; `--dummy-suite` self-test | `.work/mutation/`; `claims/mutation_summary.json` with `--write-claims` |
| `expand_corpus_coverage.py` | Targeted execution of extra corpus `(command, keyword_set)` pairs on both builds via real decoder | `.work/results/`; `evidence/corpus_coverage_expansion.json` only with `--write-evidence` (`--check` read-only) |
| `run_vm_fingerprint_diff.py` | Per-instruction VM state-hash traces for 5 scenarios on both builds, diffed and cross-checked | `.work/results/`; updates `vm_fingerprint_trace` in `claims/coverage_and_vm_trace.json` with `--write-claims` |
| `plan_rust_evidence_bindings.py` | Rust test evidence-binding audit and golden binding test generator (`--preview-dir` preview only by default; `--apply` writes `crates/yu-gfx/tests/surface/evidence_plan_bindings.rs` and registers its `mod` line; `--check` verifies plan claims and generated Rust file are current). Current result: 191 evidence stems (`123` `engine_bound`, `68` `cross_file_only`, `0` `unbound`), `7` generated tests in `evidence_plan_bindings.rs` | Preview `evidence_plan_bindings.rs` under `.work/rust_binding_preview/`; `claims/evidence_links_audit.json` and `claims/rust_test_binding_plan.json` with `--write-claims` (also with `--apply`) |
| `run_mm3_initial_replay.py` | Unicorn replay of §8.4 initial `mm1` dependence in kernel `0x402f40` (SDK) / `0x402fe4` (game): verifies `mm1` pass-through to first `punpcklbw` and exact 32-byte outputs across `TA ∈ {0, 65, 128, 255}` on both builds (never writes `reverse/evidence/`) | `reverse/.work/results/mm3_initial_replay.json` by default; `--no-output` writes nothing (`--check` does not suppress output) |
| `run_resize_id2.py` | Unsized/`ID2` resize boundary suite (pre-existing script registered here; unmigrated output behavior — inspect before running) | Writes evidence JSON on execution (unmigrated) |

### Mapping, reporting, and guard tools

| Script | Purpose | Output |
| --- | --- | --- |
| `map_sdk_to_game.py` | Masked byte matching plus instruction-by-instruction operand pairing for SDK→game functions | `sdk_game_map.json` |
| `map_normalized.py` | Shape matcher for functions the byte matcher cannot pair | `sdk_game_map_normalized.json` |
| `map_calls.py` | Pairs relative call/jmp targets of matched functions by instruction index | — |
| `check_game_addresses.py` | Verifies game-harness addresses come from the generated maps | `sdk_game_address_check.json` |
| `audit_corpus_coverage.py` | Corpus-driven `(command, keyword_set)` audit; `--coverage-files` / `--traces` report executed coverage from `EUPHORIA_COMMAND_COVERAGE` first-hit files or trace streams; `--harness-coverage` merges the per-suite handler keyword coverage that `uc_coverage.py` writes at every `Engine.cdecl` handler entry and classifies each uncovered pair (suite / suite-atoms / documented via `corpus_unreachable.json`) | `corpus_coverage_audit.json`; committed replay report `corpus_replay_coverage.json` (Rust consumer `corpus_replay_coverage.rs`), regenerated at `--coverage-out`; `corpus_unreachable.json` (documented uncovered pairs) |
| `uc_coverage.py` | Per-suite handler keyword coverage: records `(command, keyword_set)` at every `Engine.cdecl` handler entry from the engine context's argument records (`WORK_ROOT/harness_kw_coverage/<suite>[_game].json`) | — (input to `audit_corpus_coverage.py --harness-coverage`) |
| `check_reference_frames.py` / `run_reference_frame_validator.py` | Validates the optional external Windows/Wine reference-frame manifest (`reverse/evidence/reference_frames/manifest.json`): required format/provenance fields, font/game/data hashes, approvals, and per-file SHA-256; exits 0 with a boundary notice when no external anchors are recorded; `run_reference_frame_validator.py` self-tests the empty/valid/tampered cases | — (optional supplementary evidence) |
| `flatten_evidence.py` | Flattens JSON evidence to `<name>.flat.tsv` (`path<TAB>value`) for `include_str!` readers | `evidence/*.flat.tsv` |
| `check_evidence_links.py` | Audits evidence consumers against `crates/` (reads `include_str!`/`include_bytes!`, `concat!(...)` evidence paths, `evidence!`, `evidence_json!` and `repo_str!`/`repo_bytes!` macros) and checks `0474`/`unicorn`-named tests for evidence links; exits `1` on `no-consumer > 0` or `hand-copied > 0` unless `--exit-zero-audit` is passed (`--json-out` and `--write-claims` also supported). Current result: **191/191** evidence files read by Rust (`no-consumer` = **0**), `hand-copied` = **0**, exit code `0` (see `claims/evidence_links_audit.json`) — not in pre-commit | — |
| `check_doc_refs.py` | Checks backticked file and symbol refs (and PE address spans when `pefile` and the two `.exe` files are available; without `pefile` it prints `address check skipped` and continues without address validation). `--reverse` scopes to `RE-EUPHORIA.md` plus all `docs/reverse/*.md`; `--strict-paths` (or `DOC_REFS_STRICT_PATHS=1`) requires exact repository-relative `.rs` paths. Default scans `docs/*.md`; not run by pre-commit or `--fast` | — |

### Core harness modules

These modules are imported by the runner suites and are not standalone command-line tools.

| Module | Role |
| --- | --- |
| `common.py` | Locates tables/evidence relative to `reverse/`, resolves `SDK_EXE` via `paths.py` and `WORK_ROOT` via `paths.work_root()` (defaults `reverse/.work`), and creates Unicorn CPUs with x87 control word `0x027F`. |
| `paths.py` | Standard-library path resolution for `sdk_exe`/`game_exe` (CLI/env/`local.json`/defaults with SHA-256 check), `game_data` (`bn.ypf`), and `reverse/.work` (`extracted/`, `results/`) |
| `evidence_io.py` | Shared `--check` comparison and output router (`.work/results/` default, `--write-evidence`/`--update` opt-in for `evidence/`) |
| `game_map.py` | Resolves game-build addresses and struct displacements directly from the generated maps for every `--game` suite. |
| `uc_cmd.py` | Shared command-level Unicorn harness with real variable store, evaluator table, and `0x41ff31` decoder. |
| `uc_cg.py`, `uc_cgact.py`, `uc_cgact_game.py` | Real CG/CGACT command harnesses; `uc_cgact_game.py` is the address twin for `euphoriaHD.exe`. |
| `uc_compositor.py`, `uc_compositor_game.py` | Real CPU scene compositor under Unicorn, SDK and game-build twins. |
| `uc_kernels.py`, `uc_golden.py`, `uc_rotation_ref.py` | Pixel kernel engines, golden comparisons, and closed-form rotation reference. |
| `uc_let.py`, `uc_let_game.py`, `uc_flow.py`, `uc_ctrl.py`, `uc_if_ret.py` | LET/control-flow/IF/RETURN VM harnesses (including game twins). |
| `uc_load.py`, `uc_load_game.py`, `uc_text.py`, `uc_bno.py`, `uc_scheduler.py` | LOAD, text/BNO, and scheduler harnesses. |
| `uc_full.py`, `uc_aot.py` | Full-run and AOT-oriented Unicorn helpers. |
| `uc_ystb.py`, `uc_ysv.py`, `uc_ysl.py` | YSTB script reader, YSVR variable-image reader, and YSLB label-table reader used by `uc_task_loop.py` to load real scenario script/variable/label records. |
| `uc_fast_mem.py` | Fast Unicorn slot allocator (`ActiveSlots`, `install_fast_mem`) used by `uc_task_loop.py`. |
| `vm_task_loop_evidence.py` | Trace/flat-TSV formatting and summary helpers shared by the VM boot/timeline task-loop oracles. |
| `review_resize2.py`, `review_size.py` | Ad-hoc Unicorn probe scripts for `RESIZE`/`ID2` (`set99`/`REMALLOC` flag) and bilinear scaling edge cases; execute probes at module level and print results (no files written). |
| `strict_review.py` | Static corpus bytecode scanner: writes `target_sites.tsv`, `system_lets.tsv`, `target_commands.tsv`, `font_commands.tsv`, `sd_calls.tsv`, and `strict-review-summary.json` into `results_dir()` (`reverse/.work/results/`) when run. |
| `eval_tags.json`, `eval_tags_game.json` | Evaluator tag tables for SDK and game builds. |

### Notes on evidence coverage

- The completed CGACT, BNO, font-metric/cache, text-state, LET, control-flow, LOAD, E/A lifecycle, MERGE2/COPY2,
  scheduler, default-path, reachability, integration-matrix, E/A-sequence, control-flow-sequence, input-loop, CPU scene
  compositor, frame-timing, sampler-state, SAVE/COLOR residual, corpus coverage, mask-transition, CGINFO hit-test,
  tone-kernel, VARACT/VARINFO/SAVE-array, WORD/FONTINFO/MATH/MATH3D/WINDOWINFO, DIALOG/`_`, WINDOW multi-window,
  game-binary MATH3D, CPU blend modes, decoder range kinds/float-typed keywords, FLT compound operators, 0.474
  control-flow corrections, x87 control word, evaluator tags, `CG` creation/update, image-op dispatcher, and
  system/media vectors are reconciled into `../docs/RE-EUPHORIA.md` and the 23 topical volumes in `../docs/reverse/`.
- `scripts/uc_cgact_game.py` is the address-for-address twin of the CGACT harness for `game/euphoriaHD.exe`; its
  addresses come from `scripts/map_sdk_to_game.py`, `evidence/sdk_game_map.json`, and `scripts/eval_tags_game.json`.
- Every harness creates its CPU through `scripts/common.py::new_uc()`, which installs the real process x87 control word
  (`0x027F`, set by the CRT FP initializer before `WinMain`); Unicorn's reset word `0x0000` rounds every x87 result to
  float and is an artefact (`run_p0_fpcw.py`, `RE-EUPHORIA.md §15.7`).
- The 71 `run_*.py` suites cover the command, VM, graphics, pixel-kernel, and render/compositor scenarios listed above;
  host stubs and controlled-input boundaries are stated in the document and JSON evidence.
