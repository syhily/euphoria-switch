# Reverse-Engineering Goal · Evidence and Full-Run Differencing

Execution entry point for reverse engineering. Goal: close the loop **binary execution → evidence file
→ mechanically read by Rust tests** for commands, kernels, and rendering, and run complete real-script
traces against an automatic Unicorn oracle so port correctness rests on recorded evidence rather than
hand-copied vectors. Phase Ⅰ of [GOAL-2.0.md](GOAL-2.0.md) consumes semantic fixes found here; rendering
performance belongs to GOAL-2.0.

Correctness sources follow [RENDER-2.0.md](RENDER-2.0.md): static control flow and integer formulas,
Unicorn vectors, independent mathematical references, and real game replay. Pure-Unicorn harnesses do
not run a Windows runtime. External Windows/Wine GDI glyph reference frames and decoded video pixel
oracles are **Backlog (out of scope)** — see [Backlog](#backlog). Reverse-execution results on real engine
code are the certainty; assumptions are hypotheses until executed. Both builds are covered:
SDK 2012 (`yu-ris.exe`) and game 2014 (`game/euphoriaHD.exe`), with game-specific behavior and address
twins derived by the mapping scripts.

Former phase labels used in script docstrings and `reverse/README.md`: **Phase Ⅰ** (evidence-to-Rust closure)
and **Phase Ⅱ/Ⅲ** (game-build `--game` runs and dynamic verification of formerly static sections) are
established and covered by §2 and `reverse/README.md`; **Phase Ⅳ** (full-run trace differencing, VM task
loop, and the frame-pixel oracle) is §1–§4; **Phase Ⅴ** (closeout guards and Backlog boundaries) is §5 and
[Backlog](#backlog).

## 1. Current status

| Area | Status | Current fact |
| --- | --- | --- |
| Evidence closure and game-build execution | Established | Command, rendering, kernel, VM, text, window, media, and save suites run on the SDK build and (where supported) `--game` on `euphoriaHD.exe`. Game addresses and structure offsets come from `map_sdk_to_game.py` / `map_normalized.py` / `game_map.py`. Evidence files and which Rust suites read them are listed in `reverse/README.md`; run `check_evidence_links.py` to audit current consumers. |
| Command, kernel, and compositor coverage | Closed | Behavioral sections of `RE-EUPHORIA.md` (volumes in `docs/reverse/`) carry explicit evidence grades (`[S]`/`[U]`/`[C]`/`[M]`/`[P]`); `[U]` claims without a build qualifier are backed by both-build Unicorn evidence. All 104 commands decode on the game decoder (`run_p3_decoder_table.py`), 31 evaluator tags are exercised (`run_p3_eval_tags.py`), all corpus `(command, keyword_set)` pairs are classified (`corpus_unreachable.json` is empty). |
| Replay oracle: layer state, queries, strict pixels | Closed on 16 scenarios | 16 scenarios (`boot-title`, `title-config`, `dialogue`, `s139-sprites`, `log-scale`, `save-storm`, `movie`, `menu-config`, `save-page`, `load-page`, `qsave-qload`, `log-page`, `cgmode`, `hover-buttons`, `full-run`, `idle`) have zero harness faults and zero layer/row divergence on both builds. Game-build strict pre-GDI RGB frames match on all 16; SDK differs only on the documented 127 kernel-build frames in 13 scenarios (§4). |
| VM task-loop differencing | In progress | Scheduler-level VM harness (`uc_task_loop.py`) and scenario-level `SYSTEM_START` task-graph harness (`run_vm_scenario_task_loop.py`) compare per-command task/wait/depth/store fingerprints. Committed vectors verify the first 1,000 `boot-title` commands across port/SDK/game and prefixes up to 450,000 commands on port/game (`vm_scenario_boot_title_{1000,450000}.json`, plus `55435` branch-lock vector). Full boot through its first `WAIT` (`run_vm_boot_task_loop_oracle.py`), full input/timer timelines, and the later multi-task graph are still open. |

## 2. Verification infrastructure (current components)

### Binary-to-game mapping

- `map_sdk_to_game.py` pairs functions by masked byte matching and instruction operand pairs;
  `map_normalized.py` pairs remaining functions by normalized instruction shape; `game_map.py` resolves
  game twins of handlers, globals, struct displacements, call targets, and evaluator tables from the
  generated maps (`sdk_game_map.json`, `sdk_game_map_normalized.json`).
- `INSERTED_COMMANDS = (77,)` in `game_map.py` shifts command slots from `SYSTEMINFO` (game command 77)
  onward: SDK command `c` maps to game command `c` for `c < 77` and `c + 1` for `c >= 77`. See
  `reverse/02-commands-and-vm.md` §3 for the complete dual command/handler table.
- Game image layout shifts fields from `X`/`Y` through `E` by +8 bytes relative to SDK while keeping the
  pixel buffer pointer at `+0x90` (`reverse/01-binaries-and-layout.md` §2.2).

### Evidence rules

- Rust tests read evidence via `yu-test-support` (`evidence!`, `repo_str!`, `repo_bytes!`), never via
  direct `reverse/evidence` paths in `src/` and never via hand-copied expected numbers.
- When SDK and game outputs are identical, Rust asserts exact parity against the base evidence; when
  they differ legitimately (build-specific kernels, `MATH3D` position scale, command/keyword indices),
  explicit `*_game` and `*_game_diff.*` files record the difference.
- `reverse/SHA256SUMS` tracks hashes of curated `reverse/` sources and evidence. Update it whenever
  intentionally changing tracked files (`cd reverse && shasum -a 256 -c SHA256SUMS`). Never edit an
  evidence file to make a failing test pass.

### Replay oracle pipeline

- **Trace recording (port)**: `euphoria-perf` (`yu-engine` / `yu-gfx`) with `EUPHORIA_COMMAND_TRACE`
  writes executed graphics/sound/save/window commands. `GfxState::trace_snapshot` exports frame-end
  layer tables; `EUPHORIA_COMMAND_TRACE_ROWS=1` exports per-command `gfx_rows`;
  `EUPHORIA_COMMAND_TRACE_STATE=1` (optional `_STATE_FRAMES`) exports per-command full layer tables,
  numeric text styles, and image-buffer SHA-256 digests. `query_result` lines record `CGINFO`,
  `WINDOWINFO`, and `FONTINFO` inputs/returns.
- **Oracle**: `reverse/scripts/uc_oracle.py` loads the real PE under Unicorn and executes real handlers
  (CG/CGACT/CGEND, `FONT`, truthy `CGACT TEXT`, `CGINFO`, `WINDOWINFO`, `FONTINFO`) with the real
  allocator, layer tree, file loader (engine-decoded PNG pixels), ID classifier, and CPU compositor,
  using IAT stubs for GDI/Win32 boundaries (inventory in [Appendix A](#appendix-a--harness-stubs-and-approximations)).
- **Runner and comparison**: `run_p4_replay_oracle.py` replays a recorded trace against the oracle and
  reports the first divergent frame/query/row/state, requiring zero faults and zero layer/row
  divergence before comparing pixels. Faulted or layer-divergent frames are diagnostic only and are
  never pixel ground truth.
- **Coverage and first-hit audit**: `EUPHORIA_COMMAND_COVERAGE=<path>` records first-hit `(script, pc)`
  `VmEvent::Command` entries; `audit_corpus_coverage.py` and `uc_coverage.py` classify executed and
  suite-covered `(command, keyword_set)` pairs. Port normal-runtime coverage is checked in
  `crates/yu-host/tests/corpus_replay_coverage.rs` against `corpus_replay_coverage.json`.
- **Frame digests and pixel comparison**:
  - `EUPHORIA_FRAME_DIGEST=<path>` writes per-frame RGBA and RGB SHA-256 digests of the deterministic
    software renderer's `last_surface`. `EUPHORIA_FRAME_DUMP_DIR` plus `EUPHORIA_FRAME_DUMP_FRAMES`
    writes raw RGBA for selected frames.
  - `run_p4_replay_oracle.py --frame-digests <jsonl>` compares digests; `--frame-raw-dir` and
    `--dump-oracle-pixels` compare raw bytes on mismatch and report `diff_pixels` and first differing
    coordinate. Screen alpha is presentation-only; strict comparison is on RGB.

### VM task-loop harness

- `uc_task_loop.py` runs the real scheduler loop (`0x404208` SDK / `0x4042b8` game) with real LET/WAIT/
  CG/CGINFO handlers, variable store, and task list over pre-bound synthetic tables and real `.ybn`
  scripts (`uc_ystb.py`), variable images (`uc_ysv.py`), and label tables (`uc_ysl.py`).
  `run_vm_task_loop_vectors.py` produces the 20-scenario suite (`vm_task_loop_vectors{_game}.json`).
- Scenario-level runner `run_vm_scenario_task_loop.py` executes the real `SYSTEM_START`/`es.ERIS`
  graph with on-demand script, label, and global/script-local YSVR loading and real `TASK` nodes.
  `run_vm_scenario_task_loop_oracle.py` produces Unicorn oracle state;
  `compare_vm_scenario_task_loop.py` compares it with the port's `command_state` trace
  (`EUPHORIA_COMMAND_TRACE_STATE_VM=1`, bounded by `EUPHORIA_COMMAND_TRACE` command/frame limits and
  event capacity settings, plus `EUPHORIA_VM_DIGEST`/`EUPHORIA_VM_DUMP_DIR` frame-level store digests).
- Normalized asset roots are required for agreement: extracted archives contain nested roots such as
  `cg/cg` and `cgsys/cgsys`, which both sides map to `cg/` and `cgsys/` with `switch/assets` taking
  highest precedence, and archive-root `FILEINFO` checks apply the same VFS root mapping.

## 3. Remaining work (Phase Ⅳ closeout)

- [ ] **Full scenario-level VM task-loop coverage**: extend verified prefix parity to the complete
  `SYSTEM_START` boot through its first real `WAIT` (`run_vm_boot_task_loop_oracle.py`), then to
  scenario input/timer timelines (real cursor/key event injection on both sides) and the later
  multi-task graph, comparing per-command task/wait/IF/LOOP/GOSUB state and variable-store fingerprints.
- [ ] **New traces or input paths**: add new recorded traces and verify the same zero-fault, zero-layer/
  row-divergence baseline before adding strict pixel comparisons.
- [x] Query and host-call parity on existing traces: `CGINFO`/`WINDOWINFO` integer values and
  `WINDOWINFO[CAPTION]` (via STR LET slot) compare exactly; `FONTINFO` numeric style fields compare
  against `TEXT_CTX` while `NAME/NUM/LANG/PITCH` are `font-environment`; `CGINFO` `COLOR` and `ONMOUSE*`
  compare using the trace cursor. Only declared environment classes (`font-environment`,
  `WINDOWINFO[ACTIVE]`) and string results are excluded from exact value equality.
- [x] Corpus coverage classification: replay executes 212/374 `(command, keyword_set)` pairs; of the
  remaining 162, 92 are exact suite-executed and 70 have every keyword atom suite-executed
  (`corpus_unreachable.json` is empty).
- [x] Randomized differential tests and minimization: fixed-seed kernel (`RowKernel` vs per-pixel
  reference), scheduler (`fixed_seed_randomized_scheduler_matches_reference_order_and_wait_gates`),
  and navigation/input (`fixed_seed_randomized_navigation_and_input_search`) differential tests, plus
  a delta-debugging minimizer (`minimize_failing`, `delta_debugging_minimizes_failing_sequence`). Any
  newly found failing sequence must be minimized and committed as a deterministic vector.

## 4. Reachable scope and non-comparable categories

Strict pixel comparison applies **only** to fault-free frames with identical layer tables and rows,
before Windows GDI text pixels make the frame non-comparable. Non-comparable or structural-only
categories are always reported explicitly (`pixel_not_comparable` or `structural-only`), never silently
counted as passes.

| Category | Verification boundary |
| --- | --- |
| GDI text and font pixels | `FONT`, `WORD`, `BNO`, and `CGACT TEXT` handlers, metrics, cache, layout, call order, and glyph blit rules run on real engine code with GDI API stubs (`uc_text.py`, fixed `0xff` DIB pattern, `skipped_text_commands == 0`). This validates calls, layout, and state — **not** Windows GDI glyph pixels. From the first `CGACT TEXT` onward, frames are `pixel_not_comparable["gdi-text"]` (443–2003 per scenario). |
| SDK-vs-game blend kernels | Port soft kernels ship `KernelBuild::Game`. Game build matches 917/917 strict frames in every scenario (`boot-title` 780/780, `title-config` 540/540, `full-run` 540/540). SDK matches those three scenarios, and in the other 13 differs on 127 frames (621–747) by max channel delta 1 due to documented 2012 SDK vs 2014 game kernels (`src_R` fold in `0x4020d4` vs physical-channel carry in game `0x4020f8`, plus full-effect Screen kernel). Recorded in `cpu_blend_grid_game_diff.json`, not a port bug. |
| Video / movie pixels | `MOVIE`, `YMV`, `MOVIEINFO`, `YMVINFO` semantics are verified by unit vectors (`p2_system_media_vectors`, `p1_word_font_math_win_vectors`); replay compares layer properties and presence. Decoded video frames are `structural-only` / Backlog. |
| Window-system chrome | `WINDOW`, `WINDOWEND`, `WINDOWINFO` (caption, geometry, stacking, NO/A/E rules) are verified by `run_p0_window.py`; OS desktop/compositor chrome pixels are not compared. |
| GPU / wgpu output | GPU checks follow the explicit GPU contract in `RENDER-2.0.md` §2 (fixed-function blend factors and `src_mode` reductions), not soft `RowKernel` bit equality where the contracts differ. `gpu_layer_alpha_boundaries` (`matrix/combos_tests.rs`, `--ignored`) and `gpu_screen_blend_pixels` assert the GPU fixed-function contract. |
| Path classifier quirks | Real classifier `0x40ccbc` (game `0x40d00c`) is run over 20,508 distinct trace IDs plus edge cases (`run_path_normalize_vectors.py`, 20,570 cases / 41,140 rows per build, identical on game). Port `path::normalize` matches every row; the two engine memory-writing quirks not copied (`../` writing base first byte, `:/` empty write) are asserted in the Rust test (`crates/yu-gfx/tests/path.rs`). |

### Wording discipline

- Zero layer-table or row divergence across scenarios does **not** mean the whole engine is confirmed.
- GDI API stubs and `skipped_text_commands == 0` do **not** mean Windows GDI glyph pixels are verified.
- Matching frame digests or a strict-frame pass only covers the compared non-GDI RGB pixels, not GDI
  glyph pixels or unexecuted scenarios.
- Faulted runs, exception-continued runs, or skipped/stubbed commands are never valid passes.
- GPU contract differences are neither engine bugs nor reasons to relax soft `RowKernel` exactness.

## 5. Guards and validation

Run these guards and test suites after changing evidence, harness scripts, or `docs/`:

```sh
# From reverse/ (virtualenv with reverse/scripts/requirements.txt):
python scripts/check_evidence_links.py     # reports evidence without a Rust consumer and hand-copied 0474/unicorn tests
python scripts/check_doc_refs.py           # resolves backticked files, Rust/Python symbols, and 6-hex addresses in docs/*.md
python scripts/check_game_addresses.py     # checks uc_cgact_game.G against the generated maps
shasum -a 256 -c SHA256SUMS

# Rust workspace tests and RE-affecting suites:
cargo check --profile fast --locked --tests --workspace
cargo test --profile fast --locked --workspace --tests
```

- Keep fixed-seed differential tests, normal-runtime parity tests (test directory `crates/yu-devtools/tests/normal_runtime_parity/`
  — e.g. `normal_runtime_soft_save_load_roundtrip` and the prefetch/missing-asset recovery tests), and
  minimized regression vectors in sync with any new evidence.
- Code style: Rust production code follows the repo layout and comment rules (`AGENTS.md`,
  `DEVELOPMENT.md`); Python scripts are formatted to 4-space indentation (`black` 88-column equivalent);
  Rust formatting uses the pinned nightly rustfmt.
- Large traces and raw dumps stay outside version control (work directory `/tmp/yure` or ignored
  `target/` subdirectories). Do not commit multi-hundred-megabyte traces without an explicit artifact
  policy and size/checksum limit.

## Implementation and execution order

For each semantic change: update the relevant volume under `docs/reverse/` (indexed by `RE-EUPHORIA.md`) with evidence
grade and addresses → add or update the
Unicorn script and evidence vector (both builds where supported) → add the Rust consumer via
`yu-test-support` → fix the port implementation if behavior deviates (and note any 2.0 impact in
`GOAL-2.0.md` §Ⅰ) → update `reverse/SHA256SUMS` and run the guards above → commit only task files
(protect concurrent work in the worktree).

## Appendix A · Harness stubs and approximations

- **Bounded code hooks**: only image loader (decoded pixels), event/worker stubs, allocator hooks, and
  command error/dialog stubs are hooked per address (recorded in `_hook_addresses`). ID classification,
  layer lookup/insertion, and other engine instructions execute natively. Worker jobs `0x0B`/`0x15`/
  `0x29` (image scaling/box) and `0x65`–`0x68` (compositor blend) run inline synchronously with saved
  scratch registers, instead of real threads. Kernel suites cap instructions at 10M; replay oracle lifts
  the cap (`max_instructions=0`) because group `CGACT` can compose many children. Hitting an instruction
  cap inside a handler is a harness fault, never engine evidence.
- **GDI and Win32 IAT stubs**: stdcall-correct stubs for `SelectObject`, `TextOutA`, `CreateCompatibleDC`,
  `SetBkMode`, `CreateFontIndirectA`, `CreateDIBSection`, `DeleteObject`, `DeleteDC`, `GetDC`,
  `ReleaseDC`, `SetTextColor`, plus `GetLocalTime`, `GetClientRect`, `GetWindowRect`, `IsIconic`,
  `GetWindowLongA`. The fixed all-`0xff` DIB is a test-glyph stand-in. Boot-path file Win32 calls use
  declared stubs (`CopyFileA`/`DeleteFileA`/`CreateDirectoryA` return success, find APIs return
  not-found, `GetFullPathNameA` copies bytes, `MessageBoxA` returns IDOK, `DialogBoxParamA` returns 0,
  cursor coordinate conversion is identity). These are declared boundaries, not Windows runtime evidence.
- **Byte-exact strings and CP932**: layer IDs and texture names are serialized byte-exact as JSON
  (`\u00XX` escaping via `yu_vm::json::push_json_bytes`, decoded via latin-1 and re-encoded to bytes by
  the oracle), preserving CP932 names and trail-byte `0x5C`. Layer-name lookup uses the real classifier
  `0x40ccbc` with its startup path-special table (`0x665ac0` / game `0x667860`).
- **Preload (`EUPHORIA_PRELOAD_FILE`)**: NUL-separated asset-key list preloaded synchronously at boot
  during trace generation to avoid async timing noise. Missing keys are marked missing and fall back to
  the engine's 1×1 `(128,128,128,0)` default surface (`alpha_aware=false`). Preload is a harness aid;
  preload-free normal runtime recovery is tested separately in the normal-runtime parity suite
  (`crates/yu-devtools/tests/normal_runtime_parity/main.rs`) and renderer tests.
- **Asset precedence**: `FILE=` resolution checks `switch/assets` first (the localized images shipped by
  the port, matching `UPDATE2.YPF` precedence over original `cgsys.ypf`), then the original extracted
  corpus tree. Reading only original archives makes localized button images the wrong size.
- **Pixel normalizer and screen compose**: the oracle's PNG loader applies the engine's post-decode
  normalizer (`alpha == 0` → RGB `(128,128,128)`; `0x426af0` SDK / `0x4265b0` game, vectors in
  `p0_redeclare_vectors.flat.tsv`). Frame-end composition calls the real CPU compositor (`0x421904` /
  `0x421ec0` root compose entry; `0x421911` / `0x421ecd` scene compositor) after prefilling the root
  buffer opaque black `(0,0,0,255)`, saving/restoring root `+0x7e`, and comparing BGRA→RGBA **RGB bytes**
  (root alpha is presentation-only).
- **Allocator model**: malloc/realloc/free in Unicorn use a Python bump allocator with exact-size
  free-list reuse (`uc_cmd.py` releases per-command `ARG_STR` buffers between commands). There is no
  heap coalescing, Windows heap segment layout, or `0x80000000+` mapping. Allocation-layout-sensitive
  behavior (such as `SIZE4=1` unwritten bytes) is only compared against explicit prefill/discard rules.
- **Snapshot timing and query classes**: `TraceHost` emits `trace_snapshot` after render/bake so
  frame-loaded sizes/alpha flags are present (distinct from raw `FrameEnd` or per-command snapshots).
  Query comparison classes: integer value mismatch = port divergence; `font-environment` (font
  enumeration), `WINDOWINFO[ACTIVE]` (window focus environment), `string-result`, `oracle-fault`, and
  `port-error` are counted separately. `TEXT_CTX` in the harness is initialized to port default style
  values (a harness setup choice, not a proven game startup default). The real `LET` store executes for
  query results (`INFO_READ` hooks only capture the value).

## Backlog

Explicitly outside acceptance criteria and not pending work:

- **External Windows/Wine GDI reference frames**: not required. Windows GDI 1-bpp glyph rasterization
  depends on Windows version, font files, hinting, and anti-aliasing, cannot be reproduced by Unicorn
  stubs or approximated FreeType rasterization with pixel equality, and is not part of Switch rendering.
  GDI coverage stays at calls, metrics, layout, and structure.
- **Decoded video / movie pixel oracle**: not required. Decoded frames depend on the Windows media
  decoding stack and cannot be guaranteed identical on Switch. Movie/YMV commands are covered at
  command, metadata, query, and layer-structure level.
