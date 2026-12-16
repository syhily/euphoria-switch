# YU-RIS 0.474 reverse engineering

Core reverse-engineering material for the Euphoria Switch port.

- `../docs/RE-EUPHORIA.md`: the single authoritative semantic reference and SDK↔game address map. Evidence grades: static `[S]`, Unicorn `[U]`, corpus `[C]`, manual `[M]`, uncovered `[?]`. It remains in `docs/` for existing users and is not duplicated here.
- `commands/`: 1-based SDK/game command definitions, handler tables and script-path mapping.
- `evidence/`: validated pixel/state vectors and focused corpus scans. `corpus/` contains command/keyword frequencies and combinations.
- `scripts/`: executable analysis and Unicorn harness snapshots used to produce the evidence.
- `ghidra/`: Ghidra scripts for function creation, listing, vtable inspection and decompilation.

Game assets remain in the project-level `game/`; there is deliberately no `reverse/game/`. SDK binaries, extracted game scripts, Ghidra projects and raw disassembly/decompiler dumps are external inputs or regenerable intermediates and are not duplicated here.

## Reproduction

Scripts are maintained in this project. `scripts/common.py` locates all tables and evidence relative to `reverse/`; external SDK binaries and unpacked scripts default to `/tmp/yure` and can be relocated with `YURIS_RE_WORK` and `YURIS_SDK_EXE`. Install `scripts/requirements.txt` in a virtual environment, then run the focused suites from `reverse/`:

```sh
python scripts/run_cgact_vectors.py
python scripts/run_cgact_vectors.py --game   # CGACT clamp / COPY2 / SIZE-MEIDO terminal ops / RECTPAINT3 on game/euphoriaHD.exe (probes via game_map.instruction, gate off like the SDK harness) -> cgact_command_vectors_game.json + _diff.json
python scripts/run_text_vectors.py
python scripts/run_text_vectors.py --game   # glyph metrics / GDI object cache / page clear / click wait / newline / page-full prepass on game/euphoriaHD.exe -> text_state_vectors_game.json + _diff.json
python scripts/run_bno_vectors.py
python scripts/run_bno_vectors.py --game   # BNO default / ink-only / right-edge rejection / negative-x clamp / outline / two-glyph advance on game/euphoriaHD.exe -> bno_command_vectors_game.json + _diff.json
python scripts/run_p0_redeclare.py   # post-decode transparent-pixel normalisation (0x426af0) and INT/FLT/STR runtime redeclaration on the SDK -> evidence/p0_redeclare_vectors.json
python scripts/run_p0_redeclare.py --game   # the same on game/euphoriaHD.exe (0x426af0 -> 0x4265b0; INT/FLT/STR handlers from the command table) -> p0_redeclare_vectors_game.json + _diff.json
python scripts/run_p0_transition2.py   # CGACT TRANSITION2 (kernel 0x4363f4, LUT builder 0x436860): the builder's table for 8 (SET, SET2) pairs, 3 sweeps and a 1440-case grid -> p0_transition2_vectors.json
python scripts/run_p0_transition2.py --game   # the same on game/euphoriaHD.exe (0x435eec / 0x43635c / table 0x768e00) -> p0_transition2_vectors_game.json + _diff.json
python scripts/run_p2_remaining_commands.py   # the 21 commands no other suite executes (S_INT..S_STR, END, *END, *INFO, MENU, CLIPACT, TRAY, FILEACT, ERROR) through the command table -> p2_remaining_commands.json
python scripts/run_p2_remaining_commands.py --game   # the same on game/euphoriaHD.exe (PRODUCT = 2014-only command 99) -> p2_remaining_commands_game.json + _diff.json (FILEACT call-site offsets)
python scripts/run_screen_copy_timing.py   # CGACT[ID=':/W0/' COPY2=1]: the layer-set CGACT flushes E/A and composes the set synchronously (in_dl=1) before the copy; every handler step by entry address -> screen_copy_timing_vectors.json
python scripts/run_screen_copy_timing.py --game   # the same on game/euphoriaHD.exe (uc_compositor_game.py, hooks through game_map) -> screen_copy_timing_vectors_game.json + _diff.json
python scripts/run_p3_decoder_table.py   # the real decoder (0x41ff31, eax = command number) over the real ysc.ybn: every command with no / full arguments, the 70 corpus commands' range-checked keywords below / above their range -> p3_decoder_table_vectors.json
python scripts/run_p3_decoder_table.py --game   # the same on game/euphoriaHD.exe (decoder 0x420415, jump table 0x5707bc) -> p3_decoder_table_vectors_game.json + _diff.json (jump-table addresses)
python scripts/run_let_vectors.py
python scripts/run_let_vectors.py --game   # LET stores (menu / window / KEYLAST / MOUSELAST byte slots, _TEXT slots, mouse-L counter states, INP slot) on game/euphoriaHD.exe -> let_command_vectors_game.json + _diff.json
python scripts/run_flow_vectors.py
python scripts/run_flow_vectors.py --game   # LOOP / IFBREAK / IFCONTINUE / LOOPBREAK / LOOPCONTINUE / WAIT / GO / GOSUB / RETURN / TASK entry vectors on game/euphoriaHD.exe -> flow_command_vectors_game.json + _diff.json
python scripts/run_load_vectors.py
python scripts/run_load_vectors.py --game   # LOAD[ID] variable / image restore on game/euphoriaHD.exe (file-I/O stubs paired by the handler call order, 2014 +8 image header) -> load_command_vectors_game.json + _diff.json
python scripts/run_ea_vectors.py
python scripts/run_merge_copy_vectors.py
python scripts/run_merge_copy_vectors.py --game   # MERGE2 opaque region / dual-alpha kernel dispatch / COPY2 frozen copy on game/euphoriaHD.exe -> merge_copy_vectors_game.json + _diff.json
python scripts/merge_overflow.py
python scripts/run_scheduler_vectors.py
python scripts/run_default_paths.py
python scripts/run_default_paths.py --game   # startup CPU levels, SIZE2 setup per CPU feature byte, SIZE4 worker kernel per pointer on game/euphoriaHD.exe -> default_paths_game.json + _diff.json
python scripts/run_reachability_vectors.py
python scripts/run_reachability_vectors.py --game   # SAIDO / ROTATION kernel outputs at the disputed boundaries on game/euphoriaHD.exe -> reachability_vectors_game.json + _diff.json
python scripts/run_rotation_vectors.py
python scripts/run_rotation_vectors.py --game   # the 4380-case rotation table from the game kernel (0x434a64 -> 0x434544) -> rotation_vectors_game.tsv + rotation_vectors_game_diff.json
python scripts/run_cgact_matrix.py
python scripts/run_cgact_matrix.py --game   # the complete command matrix (TEXT/BNO cases included) on game/euphoriaHD.exe -> cgact_matrix_vectors_game.json + _diff.json
python scripts/run_ea_sequences.py
python scripts/run_flow_sequences.py
python scripts/run_flow_sequences.py --game   # LOOP cycles, GOSUB->RETURN, cross-script GO, IFEND levels, guarded IFEND at depth 0, TASK Z insertion on game/euphoriaHD.exe -> flow_sequence_vectors_game.json + _diff.json
python scripts/run_input_loop.py
python scripts/run_input_loop.py --game   # pad-counter producers (hold / reset / idle) on game/euphoriaHD.exe -> input_loop_vectors_game.json + _diff.json
python scripts/run_render_dirty.py
python scripts/run_render_boundaries.py
python scripts/run_render_states.py
python scripts/run_render_compositor.py
python scripts/run_render_frame_timing.py
python scripts/run_render_samplers.py
python scripts/run_render_residuals.py
python scripts/audit_corpus_coverage.py
python scripts/run_p0_transition_mask.py
python scripts/run_p0_cginfo.py
python scripts/run_p0_tone_kernels.py
python scripts/run_p0_tone_kernels.py --game   # MEIDO / AKARUSA / REVERSE / SAIDO kernel differential on game/euphoriaHD.exe -> p0_tone_kernel_vectors_game.json + _diff.json
python scripts/run_p1_var_and_save.py
python scripts/run_p1_word_font_math_win.py
python scripts/run_p2_system_media.py
python scripts/run_p0_dialog_underscore.py
python scripts/run_p0_window.py
python scripts/run_p0_arg_ranges.py
python scripts/run_p1_math3d_and_blends.py
python scripts/run_p1_math3d_and_blends.py --game   # the blend-mode vectors through the game compositor (0x421911 -> 0x421ecd; MATH3D already runs the game binary) -> p1_math3d_and_blends_vectors_game.json + _diff.json (full-effect Screen differs: 0x4028c4)
python scripts/run_p0_flow_let_ops.py
python scripts/run_p0_flow_let_ops.py --game   # LOOPEND / IFBREAK / ELSE / IFBLEND / RETURN / LET int+float operator tables (from the game initialiser) on game/euphoriaHD.exe -> p0_flow_let_ops_vectors_game.json + _diff.json (only the #DE CRT site address differs)python scripts/run_p0_fpcw.py
python scripts/run_cgact_pixels.py   # SDK + game build (euphoriaHD.exe), rows must be identical
python scripts/map_sdk_to_game.py    # regenerates evidence/sdk_game_map.json
python scripts/map_normalized.py      # shape matcher for functions the byte matcher cannot pair -> sdk_game_map_normalized.json
python scripts/check_game_addresses.py # every uc_cgact_game.G address must come from the two maps -> sdk_game_address_check.json
python scripts/run_cpu_blend_grid.py --check 60   # CPU compositor blend kernels: cpu_blend_grid/rows/capture (reuses one Compositor; --check re-runs N cells on a fresh instance)
python scripts/run_cpu_blend_grid.py --game     # the same grid on game/euphoriaHD.exe through scripts/uc_compositor_game.py -> cpu_blend_{grid,rows,capture,transition}_game.* + cpu_blend_grid_game_diff.json (per-file identical/different counts against the SDK run) + cpu_blend_mm3_game.json (mm3 at the entry of the game build's 0x4020f8 per compose: the kernel reads the previous call's leftover at its first pixel)
python scripts/blend_reference.py    # integer reference of every 0.474 blend kernel; exits non-zero on any evidence mismatch
python scripts/run_render_compositor.py --game   # the ten compositor cases (Z/reinsert, visibility/occluder, nested groups, clipping/sub-dirty, CG FILE+SX+SY, blend modes, masked jobs, odd surfaces, CGACT mask ops) on game/euphoriaHD.exe -> render_compositor_vectors_game.json + render_compositor_vectors_game_diff.json
python scripts/run_render_dirty.py --game   # dirty-rect propagation / touch on game/euphoriaHD.exe, every address and displacement resolved through scripts/game_map.py from the generated maps -> render_dirty_vectors_game.json + render_dirty_vectors_game_diff.json
python scripts/run_scheduler_vectors.py --game   # scheduler loop / WAIT / click wait / timestamp skip / TASKEND unlink / new task on game/euphoriaHD.exe, addresses and globals through game_map.py -> scheduler_vectors_game.json + scheduler_vectors_game_diff.json
python scripts/run_ea_vectors.py --game   # E/A lifecycle (CG handler E writes, frame flush preorder, group early flush, FILE rebind, release path) on game/euphoriaHD.exe through uc_cgact_game.GamePixels (E/A fields +8, pairs confirmed by game_map.paired) -> ea_lifecycle_vectors_game.json + ea_lifecycle_vectors_game_diff.json
python scripts/run_ea_sequences.py --game   # E/A sequences (CGINFO live reads, relative A, group early flush, COPY, FILE rebind/resize, CG A operator matrix, CGEND release, missing layer) on game/euphoriaHD.exe; dispatcher-only handlers derived through game_map.instruction / following_function -> ea_sequence_vectors_game.json + ea_sequence_vectors_game_diff.json
python scripts/run_p0_cginfo.py --game   # CGINFO basic / ONMOUSE* / TRIM on game/euphoriaHD.exe (handler derived after the release function, window table + struct displacements from the handler pair's operand pairs, SET/SET2 keywords 22/23) -> p0_cginfo_vectors_game.json + p0_cginfo_vectors_game_diff.json
python scripts/run_render_states.py --game   # DXDRAW presenter render/sampler/stage states per MODE on game/euphoriaHD.exe (presenter 0x40d390, device global and image alpha from the maps) -> render_state_vectors_game.json + render_state_table_game.tsv + render_state_vectors_game_diff.json
python scripts/run_render_boundaries.py --game   # RESIZE/ROTATION/SIZE2/RECTPAINT/COPY2 boundary cases on game/euphoriaHD.exe -> render_boundary_vectors_game.json + render_boundary_vectors_game_diff.json
python scripts/run_render_samplers.py --game   # D3D presenter sampler/present states (0x4599f8 -> 0x45ba18) on game/euphoriaHD.exe -> render_sampler_vectors_game.json + render_sampler_vectors_game_diff.json
python scripts/run_render_residuals.py --game   # CGINFO COLOR packing/bounds and the SAVE slot serializer's thumbnail branch (0x445b34 -> 0x446a6c; +8 image header layout) on game/euphoriaHD.exe -> render_residual_vectors_game.json + render_residual_vectors_game_diff.json
python scripts/run_p0_transition_mask.py --game   # CG[T/TID/TA] transition LUT (17920 entries vs the integer reference), masked jobs 0x66/0x68 channel reads, image ctor defaults and CG[MID] on game/euphoriaHD.exe (LUT 0x768e00, ctor 0x45e9c4) -> p0_transition_mask_vectors_game.json + p0_transition_mask_vectors_game_diff.json
python scripts/run_render_frame_timing.py --game   # frame-loop stage order / rerun flag / E/A flush before compose / blit pixel / dirty-clear walk / frame skip / group SX early compose on game/euphoriaHD.exe (every stage, the frame entry, the blit instruction and the globals from the maps) -> render_frame_timing_vectors_game.json + render_frame_timing_vectors_game_diff.json
python scripts/run_p0_fpcw.py --game   # the float evaluator (twin from the game's startup code) and the rotation kernel under the three x87 control words on game/euphoriaHD.exe -> p0_fpcw_game.json + p0_fpcw_game_diff.json
python scripts/run_p1_var_and_save.py --game   # VARACT / VARINFO / SAVE arrays & strings on game/euphoriaHD.exe (handlers from the command table) -> p1_var_save_vectors_game.json + _diff.json
python scripts/run_p0_dialog_underscore.py --game   # DIALOG MessageBoxA ordinals / input dialog / `_` formatted append on game/euphoriaHD.exe -> p0_dialog_underscore_vectors_game.json + _diff.json
python scripts/run_p1_word_font_math_win.py --game   # WORD / FONTINFO / MATH (incl. MT19937 RND) / MATH3D / WINDOWINFO on game/euphoriaHD.exe -> p1_word_font_math_win_vectors_game.json + _diff.json (MATH3D differs by the 1.28 position scale)
python scripts/run_p2_system_media.py --game   # SOUND/MOVIE volume & pan / FPS / INPUT / MOUSE / MOVIEINFO / YMVINFO / TASKINFO / FILEINFO on game/euphoriaHD.exe (2014 status-code VFS lookup 0x43b704, path in ECX) -> p2_system_media_vectors_game.json + _diff.json
python scripts/run_p0_window.py --game   # WINDOW (caption / A,E / FLASH / SX,SY,WSX,WSY / window-0 constraints) and WINDOWINFO (defaults, secondary windows, missing-window queries) on game/euphoriaHD.exe (handler operands via game_map.operand_pairs, Win32 import slots by name) -> p0_window_vectors_game.json + _diff.json
python scripts/run_p0_arg_ranges.py --game   # decoder keyword range kinds 1-28 (WAIT/DIALOG/SOUND/VARACT/FPS/FONT/LOAD/SAVE/MOUSE/WINDOW) and float-typed CG keywords on game/euphoriaHD.exe -> p0_arg_range_vectors_game.json + _diff.json
python scripts/run_rectpaint_flag.py  # transparency flag after each RECTPAINT variant -> evidence/rectpaint_flag_vectors.json (also cpu_blend_transition.tsv from run_cpu_blend_grid.py: CGACT TRANSITION kernel for every SET)
python scripts/run_rectpaint_flag.py --game   # the RECTPAINT transparency-flag cases on game/euphoriaHD.exe (0x42ba64 -> 0x42b528) -> rectpaint_flag_vectors_game.json + _diff.json
python scripts/flatten_evidence.py   # evidence/*.json -> <name>.flat.tsv (path<TAB>value) for Rust include_str! readers
python scripts/check_evidence_links.py   # non-zero when an evidence file has no Rust consumer or a 0474/unicorn test carries hand-copied expectations
python scripts/check_doc_refs.py   # non-zero when docs/RE-EUPHORIA.md cites a file, Rust/Python symbol or Win32 name that does not exist
```

Each suite writes its checked JSON to `evidence/`. Failed superseded harnesses are excluded. `SHA256SUMS` covers the organized core files (sources and evidence; `__pycache__` is excluded).

The completed CGACT, BNO, font-metric/cache, text-state, LET, control-flow, LOAD, E/A lifecycle, MERGE2/COPY2, scheduler, default-path, reachability, integration-matrix, E/A-sequence, control-flow-sequence, input-loop, CPU scene compositor, frame-timing, sampler-state, SAVE/COLOR residual, corpus coverage, mask-transition, CGINFO hit-test, tone-kernel, VARACT/VARINFO/SAVE-array, WORD/FONTINFO/MATH/MATH3D/WINDOWINFO, DIALOG/`_`, WINDOW multi-window, game-binary `euphoriaHD.exe` MATH3D, CPU blend (`MODE=1/3/5/6/7/9`), decoder range kinds / float-typed keywords, FLT compound operators, the 0.474 control-flow corrections (LOOPEND ≤ −2, IFBREAK loop snapshot, ELSE/IFBLEND, frame-less RETURN), the x87 control word and system/media vectors have been reconciled into `../docs/RE-EUPHORIA.md`. `scripts/uc_cgact_game.py` is the address-for-address twin of the CGACT harness for `game/euphoriaHD.exe`; its addresses come from `scripts/map_sdk_to_game.py` (masked byte matching plus instruction-by-instruction operand pairing, `evidence/sdk_game_map.json`) and `scripts/eval_tags_game.json`. `scripts/uc_cmd.py` is the shared command-level Unicorn harness (real variable store, real evaluator table, real `0x41ff31` argument decoder) used by the command suites. Every harness creates its CPU through `scripts/common.py::new_uc()`, which installs the x87 control word of the real process (`0x027F`, set by the CRT FP initializer before `WinMain`); Unicorn's own reset word `0x0000` rounds every x87 result to float and is an artefact (`run_p0_fpcw.py`, RE-EUPHORIA.md §15.7). The command/state suites produce 63 checked scenarios plus the boundary, integration, and render suites listed above; host stubs and controlled-input boundaries are stated in the document and JSON evidence.
