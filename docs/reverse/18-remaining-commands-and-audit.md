# Remaining Command Audit and Numeric/Media Helpers (Volume 18)

Reachability and port policy boundaries, corpus-driven command audit, `VARACT`/`MATH`/`MATH3D`/`MOUSE`/media
behavior, and the `run_p2_remaining_commands.py` suite.

← Previous: [17 — Sysvars, Dialog & Window](17-sysvars-dialog-window.md)  
[Index](../RE-EUPHORIA.md) · Next: [19 — SCRIPTPOS Scope & Paths](19-scriptpos-serializer.md) →

## Contents

- [§15.5 Remaining uncovered items and explicit boundaries](#155-remaining-uncovered-items-and-explicit-boundaries-s-u-c-p)
- [§15.6 Corpus-driven command audit and remaining command semantics](#156-corpus-driven-command-audit-and-remaining-command-semantics-s-u-c-p)
- [§15.6.1 The remaining-command suite (run_p2_remaining_commands.py)](#1561-the-remaining-command-suite-run_p2_remaining_commandspy-u-s)

## Remaining command semantics and audit (part of §15)

### 15.5 Remaining uncovered items and explicit boundaries [S, U, C, P]

Kernel pixel behaviors verified in §7 are closed `[U]` on both builds within their documented input
domains (`SAIDO` full `SET`, `SIZE2` both paths, `SIZE4` box and mode 41, `RESIZE`, `BNO`/`FONT`,
`ROTATION`). Original-state reachability is stated precisely (not conflated with kernel domain):

- **`SAIDO` (`[C]`):** handler rejects `SET > 256`; `SET` domain `0..256` is kernel-tested. Compiled
  `es.CM.SD.SET` calls in Euphoria pass `32` and `128` (§7.8.1); `LOAD` restores saved slot `1084`
  without clamping (§7.8.1). Therefore `SET = 32` (and `128`) is reachable in normal compiled calls,
  other `0..256` values are reachable via save-data restoration, and values `> 256` are rejected by
  the command handler. Port keeps full `0..256` kernel behavior (`[P]`).
- **`ROTATION` (`[C, S]`):** `SET = (360 * 1000000) − slot_3435` where slot `3435` is assigned in
  `es_sprite.yst` L7407 (`FLT`) from the sum of two array elements, and slot `3435` is **not** a
  `YSVR` initial-data record in `ysv.ybn` (§7.9.5); strings `es.SP.RZ.SET` and `es.EF.COM.RZ` do not
  occur in YSTB bytecode, and rotation argument packets using `DNO = +48` or `+71` do not occur in the
  corpus. Nonzero `ROTATION` kernel paths are implemented in port for save/LOAD and variable-state
  generality (`[P]`).
- No original bitmap glyph atlas ships as a standalone image asset — any port atlas is a port-owned
  asset contract (`[P]`).

Outside deterministic pixel-verification scope (`[P]` policy boundaries):

- **Shader blend modes `4, 8, 10–18`** in `DXDRAW` presenter: states recorded `[S]`; shader pixel
  programs are not reimplemented in the software path; **0 literal corpus sites** (`[C]`, §8.2).
  Port keeps explicit unsupported/unverified diagnostics per mode.
- **Windows GDI glyph pixels and decoded movie pixels:** out of scope (Switch host has no Windows GDI
  and cannot guarantee identical GDI rasterization or video decode). GDI vectors validate calls,
  metrics, layout, caches, and structure only (`[U]`); movie commands are verified at metadata, query,
  and layer-structure level (`[U]`).
- **wgpu scaled-layer screen pixels:** drawn by GPU sampling so interpolated values follow GPU filter
  rounding rather than integer CPU kernels. Materialized results (`COPY2`/`SAVE` snapshots,
  command-time freezes, `bilinear_hundredths` CPU results) are bit-exact on CPU semantics (`[P]`).
- **Engine memory-corruption / external-fault inputs:** 4 KiB+ string temp-slot overflow, break/
  continue `n > depth + 1` (`d < 0`), missing required `TRANSITION`/`TRANSITION2` targets, `0.1 %= 0.2`
  `#DE`, and null/unloaded COM/media object dereferences documented in §15.3/§15.6 — these fault or
  corrupt memory in the original (`[S]`/`[U]` boundary); port uses safe explicit policies or
  diagnostics rather than emulating crashes (`[P]`).

**Whole-exe Wine startup boundary (observed in Wine, not claimed as Microsoft Windows behavior and not
claimed to reach first screen):** running `euphoriaHD.exe` and `yu-ris.exe` end-to-end under `xvfb-run`
in a bare Wine 9.0 `win32` prefix (working directory containing the exe plus read-only symlinks to
mounted `game/` data files, zero `.text` or memory byte patches, debugger `--mode observe` with hardware
execution breakpoints only) records:

- `euphoriaHD.exe` creates its main window and then calls reporter 0 `0x45eef0` with code `0x18786`
  (`100230`, `yse.ybn` layer-set-missing error) and `flag = 1` from call site `0x4232de` inside the
  layer-set lookup function `0x423145` (invoked by `CG`/`CGACT` paths such as `0x420976`); stop byte
  `[0x7e459c]` becomes `1` and a modal `IDD_YSE` `#32770` dialog remains open at 20 s.
- `yu-ris.exe` calls reporter 3 `0x45cb9c` with code `0xdbfa6` (`901030`, an internal memory-leak
  diagnostic slot in `yse.ybn`) and `flag = 1` from call site `0x454f33` inside the script-list/manifest
  loader function `0x454e08` (which references `ysbin\yst_list.ybn` at `0x7e59b0`); stop byte
  `[0x7e05e8]` becomes `1` and a modal `IDD_YSE` dialog remains open at 20 s.
- Whole-exe first-screen gameplay VM execution in Wine is **not verified** and **not claimed**
  (`reached_first_screen_gameplay_vm = false` in `claims/wine_trace_summary.json`); Wine also logs ALSA
  sound-device errors and `Microsoft.Windows.Common-Controls` manifest warnings. Gameplay-level command
  behavior is verified via the mapped-PE W1 cases and W2 scheduler slices instead.

### 15.6 Corpus-driven command audit and remaining command semantics [S, U, C, P]

`audit_corpus_coverage.py` scans **588** scripts (**182,233** commands, **70** distinct commands) into
`corpus_coverage_audit.json` with each `(command, keyword_set)` pair and representative site
(`[C]`); positional commands (`LET`, `IF`, `RETURNCODE`, `S_INT`, …) form one `(none)` set. Script
`--coverage-files` compares against `EUPHORIA_COMMAND_COVERAGE` first-hit events from `euphoria-perf`;
`--harness-coverage` merges `uc_coverage.py` handler-entry keyword files. Values read directly from
`corpus_replay_coverage.json`: `corpus_pairs` = **374**, `executed_pairs` = **212**, `uncovered` = **162**
(`uncovered_in_loaded_scripts` 154 + `uncovered_in_unloaded_scripts` 8), `uncovered_classes` =
**`{"suite": 92, "suite-atoms": 70}`** (92 exact suite-executed and 70 every-keyword-atom
suite-executed). `corpus_unreachable.json` exists and parses to **`{}` (an empty JSON object)** —
there are no documented unreachable pairs. Rust consumer test
`crates/yu-host/tests/corpus_replay_coverage.rs` reads `corpus_replay_coverage.json` (`[P]`).

Command semantics below were executed with `uc_cmd.py` (`CmdHarness`: real handler machine code,
variable store, evaluator table). Where a `*_game.json` or `*_game_diff.json` is cited, behavior is
`[U]` on both builds (with any differing leaves stated); rows citing SDK-only JSON are `[U]` SDK +
`[S]` static cross-check on game. Full handler addresses per build are in §3.1 and globals in §1.

| Command / subsystem | Verified behavior | Evidence `[U]` (and parity scope) |
| --- | --- | --- |
| **`VARACT`** (309 corpus sites `[C]`) | `DIMSIZE=n` reallocates and zero-fills on growth, truncates on shrink (`+=`/`-=` adjust size). `PUSH=n` shifts right from 0-based `n` and zeroes slot `n`; `POP=n` shifts left and zeroes tail (string arrays same). `COPY`/`CUT` with `POS`/`LENGTH` count **CP932 characters** (1-based; `POS=0` acts as `1`). `UPPER`/`LOWER` fold ASCII half-width letters only. `UPPER2`/`LOWER2` use CRT `CharUpperA`/NLS — host NLS boundary; port `fullwidth_case` is a port contract for Japanese NLS (`[P]`). | `p1_var_save_vectors.json` and `p1_var_save_vectors_game.json`; `p1_var_save_vectors_game_diff.json` has **`differing_leaves: 0`** (`[U]` both builds, `varact` game twin `0x44d3b8`). |
| **`VARINFO`** (114 corpus sites `[C]`) | `LENGTH` counts CP932 characters; `STRTYPE` returns `1` (single-byte first char) or `2` (double-byte), with empty string raising `0x18c4a`; `SEARCH` with `STR`/`NO` scans 1-D string array from 0-based `NO` returning index or `−1`. | `p1_var_save_vectors.json`, `p1_var_save_vectors_game.json` (`differing_leaves: 0` — `[U]` both builds; game `varinfo` twin `0x44ed04`). |
| **SAVE arrays** | Slot header `[0,1,0,0]` + `u32(comp_len)` + `u32(raw_len)` followed by zlib stream over `u32(vtype) u32(ndims) u32 dims[] u32(payload_len) payload` (SDK serializer `0x445b34` + zlib `0x482b04`; game serializer `0x446a6c` (`save_serializer` twin) + zlib `0x484eb0` — all four verified as exact instruction starts in their respective PE `[S]`). 2-D `INT`, 1-D `FLT`, 1-D `STR` (CP932 and empty) round-trip exactly. | `p1_var_save_vectors.json`, `p1_var_save_vectors_game.json` (`differing_leaves: 0` — `[U]` both builds; thumbnail `.sd` slot header difference is separate, §9). |
| **`WORD` / `FONTINFO`** | `WORD` appends raw argument bytes with per-char style snapshot via lead-byte table `0x5960a0` (SDK) / `0x5970a0` (game); advance is **`requested_width / (2 − lead)`** — `width/2` for 1-byte (`lead = 0`), **full `width`** for 2-byte (`lead = 1`) (§5); overflow `cur_len + len − 1 >= 0x1ffe` raises `0x18e70` (`102000`). `FONTINFO` reads live style fields `SX`/`SY` (`text_ctx+0x20/+0x24`), `COLOR`/`COLOR2` (`+0x28/+0x2c`), `ANTIALIASING` (`+0x34`). | `p1_word_font_math_win_vectors.json`, `p1_word_font_math_win_vectors_game.json`; diff `p1_3_word_style_snapshot` and `p1_3_fontinfo` both `identical: true` (`[U]` both builds). |
| **`MATH` / `MATH3D`** | `MATH` trig/`SQRT`/`RND` (MT19937) and **`MATH3D` position-scale difference** (SDK `1.0` vs game `1.28` `fmul`, sole differing leaf `math3d_out_31_34`). Full engine, evidence, and port details below. | `p1_word_font_math_win_vectors.json`, `p1_word_font_math_win_vectors_game.json`, `p1_word_font_math_win_vectors_game_diff.json` (`[U]` both builds); `p1_math3d_and_blends_vectors.json` (`euphoria_hd_math3d` model-vs-exe on game). Port `math3d_project` (`crates/yu-vm/src/vm/handlers/media_info/math3d.rs`) takes `pos_scale` and `op_math3d` (`crates/yu-vm/src/vm/handlers/media_info/math3d.rs`) passes `self.math3d_position_scale`, writing `31..34` (as `Float`, or `trunc_f64_to_i64` for `Int` targets). `crates/yu-engine/src/math3d_scale.rs` `detect` auto-detects the unique `1.28` double constant with exactly 6 VA references in game-style exes (`REFS = 6` in `crates/yu-engine/src/math3d_scale.rs`, entry points `math3d_scale::detect` and `math3d_scale::detect_in_exe`), default scale `1.0` (`BootConfig::default()` `math3d_position_scale: 1.0` in `crates/yu-vm/src/vm/config.rs`) (`[P]`). |
| **Sound / movie volume and pan** | Volume `v` (`0..256`) → `round(log10(v/256)*4000)` clamped `[-10000, 0]`, `v=0` → `-10000` (amplitude gain `(v/256)^2`). Pan `p` (`0..512`): `gauge = p` for `p ≤ 256` else `512 − p`, dB scaled by `log10(gauge/256)` to left/right; `p<0` or `p>512` resets centre (`0` dB). Port `pan_hundredths_db` matches (`[P]`). Game twin helpers `0x41c8d0` (volume), `0x41ca40` (pan), `0x444f70` (movie volume). | `p2_system_media_vectors.json` and game diff (`p2_system_media_vectors_game_diff.json` `identical_cases: 9, compared_cases: 9, differing_leaves: 0` — `[U]` both builds). |
| **`FPS` / `INPUT`** | `FPS[SET=n]` stores `[0x5966d0]` (`0x5976d0` game); `FPS[SKIP=1]` sets `[0x5966d4]` (`0x5976d4` game) consumed by frame pacing (§8.3.1 — skips compose/present/dirty-clear while running VM/flush and pacing/menu updates, then updates skip flag for next frame). `INPUT[KEY/PAD/MOUSE]` writes device-enable bytes; enabling MOUSE from `0` shows cursor. Handlers `FPS` `0x43dba0`/`0x43e87c` and `INPUT` `0x43ea14`/`0x43f6f0` (`§3.1`, slots 23 and 35). | `p2_system_media_vectors.json` + `_game` diff (`9/9 identical` — `[U]` both builds). |
| **`MOUSE`** (never waits; stores window/global state only) | Writes mouse mode, timing, and cursor state globals only (never waits). `MODE` range, exact `CURSOR` `1..13` IDC mapping, and handler addresses below. | `p2_mouse_vectors.json` and `p2_mouse_vectors_game_diff.json` (`identical_cases: 6, compared_cases: 6, differing_leaves: 0` — 6/6 groups identical on game, `[U]` both builds; `CURSOR` mapping table above is `[S]` from `0x443580`–`0x443933`). |
| **`MOVIEINFO` / `YMVINFO` / `TASKINFO` / `SYSTEM`** | `MOVIEINFO[VOLUME]` reads `0x596780` (`0x597780` game). `YMVINFO[NUM/SX/SY/FPS]` reads YMV globals. `TASKINFO` (`0x449f8c` SDK / `0x44b2e0` game): `LINE` current frame source line, `LINE0` root frame line, `FILE` writes script path into the `LET` string variable (`SCRIPTPOS` is a separate full-`ctx` stack serializer to `LET` — §15.6.2). `SYSTEM[SX=n SY=m]` (`0x448148`/`0x449128`, `SYSTEM` slot 76 both) writes screen globals and resizes window `0` (`win+0x0c/0x10`), ignoring nonpositive values. | `p2_system_media_vectors.json` + game diff (`9/9 identical` — `[U]` both builds). |
| **`FILEINFO`** | `EXIST` script-visible value is `1` present / `0` missing on both builds (`[U]`), but **internal VFS convention differs `[S]`**: SDK (`0x43ab60`) normalizes `/`→`\` and checks lookup at `0x43ba95` treating nonzero as present; game (`0x43ac20`) calls VFS lookup `0x43b704` with `/` path in `ECX` returning status `0` for present and maps status `0`→`1`, `1`/`-1`→`0`. `RELATION` calls Win32 `FindExecutableA` (IAT `0x56d278` SDK, verified import name) and trims trailing space; Switch port returns empty association (`[P]`). | `p2_system_media_vectors.json` + game diff (`9/9 identical` for tested probes — `[U]` both builds; VFS path convention is static `[S]`). |
| **`TASK` / `TASKEND` via system media suite** | `TASKEND[ID]` (`0x449c90` / `0x44afe4`, `TASKEND` is SDK slot 78 / game slot 79 per §3.1) unlinks task via `0x449f14`/`0x44b268`. `TASK[SCRIPTPOS=s]` (`SCRIPTPOS` = keyword index `35` of `TASK`, string argument) deserializes `s` into the target task's `ctx` (`IF`/`LOOP`/`GOSUB` stacks, `pc`, and script id on valid restore), returning `0` on normal restore as well as on snapshot-rejected error paths, and `-1` when `DESER` returns negative (§15.6.2). `TASK` creation and Z ordering verified in flow suites (`§6.1`–`§6.2`). | `p2_system_media_vectors.json` + game diff (`9/9 identical`), `flow_sequence_vectors.json` + game diff (`12/12 identical`) (`[U]` both builds); §15.6.2 read-only `[U]` reproduction both builds. |

**MOUSE handler details (`0x443374` SDK / `0x4440a4` game) `[S, P]`:**

- `MOUSE` keywords, globals, and `CURSOR` resource mapping

  Keywords (`ysc.ybn` slot `55`, 11 keywords with `kind`/`flag` verified `[S]`): `0 MODE` (`kind = 4`
  range `0..2` — so `MODE` `>2` or `<0` is rejected by the **decoder** with `0x18a88` before handler
  entry), `1 TIME` (`kind = 1` `>=0`), `2 MOVE` (`kind = 3` `0..1`), `3 CLICK` (`kind = 3`), `4 WHEEL`
  (`kind = 3`), `5 X` (`kind = 26` client width), `6 Y` (`kind = 27` client height), `7 CURSOR` (`kind = 12` `0..256`),
  `8 HX` (`kind = 12` `0..256`), `9 HY` (`kind = 12` `0..256`), `10 ID` (`flag = 1`
  string). Handler `[S]` (`0x443374` SDK / `0x4440a4` game, slot `55` both): `MODE=0`
  (`0x4433be`–`0x4433e8`) if `[0x59675c] == 1` sets cursor flag `[0x7e05dc] = 2` and clears
  `[0x59675c]`, sets `win[+0x2b9]` and bytes `[0x596764]` and `[0x596760]` to `0`; `MODE=1` branch at
  `0x443870` and `MODE=2` branch at `0x443852` write `[0x596760]` (mode byte; game twin `0x597760`
  verified at game `0x444118`) and `[0x596764]` (game `0x597764`, game `0x444113`) with `[0x59675c]` =
  cursor-hide/auto state byte (game `0x59775c`, game `0x4440f4`/`0x444104`); `[0x7e05dc]` cursor flag
  = game `0x7e4590` (paired at `0x4433cd`). `TIME` stores low 32 bits raw at `0x596768` / `0x597768`
  (`0x443423`, game `0x444153` — idle timeout, not a `WAIT`). `MOVE`/`CLICK`/`WHEEL` store low byte at
  `win+0x2b6`/`0x2b7`/`0x2b8`. `CURSOR` (`0x44356a`–`0x443933`) dispatches on `CURSOR` value `1..13`
  via explicit `cmp`/`je` chain to `LoadCursorA` (`IAT [0x56d2a0]` = `LoadCursorA` verified) resource
  IDs — exact mapping `1→0x7F01`, `2→0x7F02`, `3→0x7F03`, `4→0x7F04`, `5→0x7F82`, `6→0x7F83`,
  `7→0x7F84`, `8→0x7F85`, `9→0x7F86`, `10→0x7F88`, `11→0x7F89`, `12→0x7F8A`, `13→0x7F8B`, and values
  outside `1..13` (including `0`, `14`, `255` — all pass `kind 12` `0..256`) fall through `0x4435f5`
  to default arrow **`0x7F00`**; `CURSOR` omitted (`[0x660ca7] == 0`) skips `LoadCursorA` and proceeds
  to `HX`/`HY`/`ID` (`0x443625`). `HX`/`HY` store 16-bit hotspots (`u16` loads from `kw_val` at
  `0x443630`/`0x443647`); `ID` builds custom cursor from asset name (`0x443662` onwards, string slot
  `[0x660b00]`). `X`/`Y` store window cursor position and warp cursor via Win32 APIs. Port
  `InputState::apply_mouse`, `cursor_frame` follow (`[P]`).

**MATH and MATH3D details (`[S, U, P]`):**

- `MATH` / `MATH3D` engine behavior and port mapping

  `MATH` (`0x440714` SDK / `0x4413f0` game, §3.1): `SIN`/`COS`/`TAN`/`ACOS`/`POW`/`ATAN2` return C
  libm doubles bit-exact on probes (`POW(2,5)` = `32.0`); `POW` calls the statically linked Borland
  x87 `pow` (`0x460b59` SDK, `fyl2x` then `frndint`/`f2xm1`/`fscale` expansion at `0x4666e0`) under
  `0x027F` (53-bit significand), so non-exact `log2(10)*k` products such as `POW(10,15)` yield
  `1000000000000003.5` and truncated `INT` `1000000000000003` instead of exact `10^15` on host `powf`
  (boot array `1146` indices `15..18` in `vm_boot_task_loop.json`, SDK and game identical `[U]`); `ASIN(0.5)`
  within 1 ulp under `0x027F` (§15.7). **`SQRT` is
  `MATH` keyword index `14`** (`kind = 3`, `ysc.ybn` confirmed). `RND[SET=a, SET2=b]` is MT19937
  (state `0x5c5040`, index `0x5966d8` on SDK): `min(a,b) + rand % (abs(b−a)+1)` (seed `5489` vector
  `rnd_mt19937_seed5489_10_20` → `16`). **`MATH3D` build difference `[S, U]`:** handler `0x440d50`
  (SDK) vs `0x441a2c` (game), command slot `47` both (`§3.1`): SDK multiplies camera/position terms by
  `1.0` (no `1.28` `fmul` in `0x440d50..0x4413f0`); game multiplies position terms at `0x441f2c` and
  `0x441f9b` (`fmul qword ptr [0x572570]`, double `1.28` — plus 4 further references at
  `0x4425be`/`0x4425d7` region giving exactly **6** `0x572570` references in the image). For identical
  probe inputs (`p1_4_math_and_math3d` in `p1_word_font_math_win_vectors.json` /
  `p1_word_font_math_win_vectors_game.json`) SDK writes FLT indices `31..34` =
  **`[462.0, 384.0, 100.0, 100.0]`** while game writes **`[434.0, 384.0, 100.0, 100.0]`**
  (`math3d_out_31_34` is the **sole differing leaf** of `p1_4_math_and_math3d` and of the whole
  4-group suite: `identical_cases: 3, compared_cases: 4, differing_leaves: 1`; the other 3 groups
  `p1_3_word_style_snapshot`, `p1_3_fontinfo`, `p1_4_windowinfo` are `identical: true`).
  `p1_math3d_and_blends_vectors.json` group `euphoria_hd_math3d` passes `pos_scale: 1.28` to both
  sides' model checks (`exe_out_31_34 == rust_out_31_34`, e.g. `[181.0, -100.8, 150.0, 80.0]`) — it
  models game projection explicitly rather than comparing SDK vs game exes. `INT` outputs truncate via
  x87 (`fistpll` with RC truncation).

#### 15.6.1 The remaining-command suite (`run_p2_remaining_commands.py`) [U, S]

`p2_remaining_commands.json` and `p2_remaining_commands_game.json` each have **23 top-level command
keys** (`CASES` in script lists 23 tuples: 21 shared command names `S_INT`, `S_FLT`, `S_STR`, `END`,
`SAVEEND`, `MOVIEEND`, `SOUNDEND`, `YMVEND`, `FLASHEND`, `FLASH`, `SOUNDINFO`, `MOVIE`, `YMV`, `MENU`,
`MENUINFO`, `LABELINFO`, `CLIPACT`, `TRAY`, `FILEACT`, `ERROR`, `FLASHINFO`, plus game-only `PRODUCT`
and `SYSTEMINFO`). On SDK, the 21 shared commands execute and `PRODUCT`/`SYSTEMINFO` are recorded as
`{"skipped": "2014-only command (the game table's appended command 99)"}` and `...command 77...`
strings (not executed values). On game all 23 run via startup handler table (`PRODUCT` slot `99`,
`SYSTEMINFO` slot `77`).

Game parity from `p2_remaining_commands_game_diff.json` (`[U]`):

- Summary fields in JSON: `identical_cases: 20, compared_cases: 21, differing_leaves: 3` (note: these
  summary counters count only the 21 shared command groups; `PRODUCT` and `SYSTEMINFO` entries in the
  same file carry `{"skipped": ...}` markers). Per-group `identical` flags: **20 of 21 shared groups
  have `identical: true`**, and only **`FILEACT`** has `identical: false`.
- The **3 differing leaves** are all `FILEACT` `external.site_offset` instruction offsets relative to
  handler entry (offsets relative to the `FILEACT` handler entry — §3.1 SDK `0x43957c` / game `0x4395f4`):
  `FILEACT.FILE+DELETE.external.site_offset` `1275` SDK → `1229` game, `FILEACT.FILE+EXEC.external.site_offset`
  `1904` → `1858`, `FILEACT.FILE+EXEC2.external.site_offset` `1588` → `1542`. All three shifts are
  **exactly `−46` bytes** (`1229−1275 = −46`, `1858−1904 = −46`, `1542−1588 = −46`); the import names
  (`DeleteFileA`, `ShellExecuteExA`) and arguments match. (`FILEACT` handler addresses from §3.1 are
  SDK `0x43957c` and game `0x4395f4`.)

Verified behaviors below are transcribed directly from the JSON entries (`ret: 4294967295` written as
`-1`; `ret: null` means Unicorn stopped at an external API/COM/object-read boundary before the handler
returned — never read as a return value of `0`). All entries below have `errors: []` unless an error
list is explicitly shown; decimal error codes verified against `yse.ybn` (`[S]`):

- **Stub and end commands `[U]`:**
  - `S_INT`, `S_FLT`, `S_STR` (`0+0` case): all `ret = 0`, `vars` unchanged (`{"0": -999}` sentinel
    intact), `global_writes: []` — explicit stub `0x4905c0` (SDK) / `0x445bf0` (game) (`xor eax, eax; ret`).
    Contrast with *unassigned* handler-table slots which point to default error handler `0x4514f0` (SDK) /
    `0x452d28` (game) reporting `0xdbbd2` = `900050` and returning `-1` (§3).
  - `END` (`0x4394dc` SDK / `0x439554` game, slot `12` both): `(none)` writes byte `1` at `0x7e05e8` (`0x439505` `mov
    byte ptr [0x7e05e8], 1`; `gw` shows `[0]→[1]`), `ret = 0`; `END[RESTART]` also writes the low byte of the `RESTART`
    keyword value to `0x7e0284` (`0x439500` `mov byte ptr [0x7e0284], al` — vector used `RESTART=1` so `gw` lists
    `[0]→[1]` at `0x7e0284` plus `0x7e05e8`), `ret = 0`. Game twins verified in game disassembly: `[0x7e4224]`
    (`0x439578`) for `RESTART` and `[0x7e459c]` (`0x43957d`) for the end flag (`[S, U]`).
  - `SAVEEND` (`(none)`), `MOVIEEND` (`(none)`), `SOUNDEND` (`ID`), `YMVEND` (`(none)`): all `ret = 0`,
    `global_writes: []`, `vars: {}` (for `SOUNDEND` case `vars` unchanged).
  - **`FLASHEND` (`(none)`):** `ret: null` — stops at `user32.dll!DestroyWindow` import fetch at
    `site_offset: 35` (external Win32 boundary; does **not** return `0` inside Unicorn). On game the
    `FLASHEND` group is `identical: true` in the diff (same `DestroyWindow` boundary).
- **`MENU`, `MENUINFO`, `LABELINFO` `[U]` (all `identical: true` on game):**
  - `MENU` `ID+NAME+Z` and `ID+NAME+Z+CODE`: **`ret = -1` with `errors: []`** (no error code reported).
  - `MENU` `ID+Z+E`, `ID+Z+A`, `ID+Z+CHECK` (missing `NAME`): **`ret = -1` with error `100260`**
    (raised via `0x45cb10` in SDK JSON `errors: [["0x45cb10", 100260]]`; `yse.ybn` text is the
    missing-`NAME` message — code `0x187a4` = `100260`). Script-visible `MENU` layers created with
    `NAME` and valid combinations require full asset/state setup beyond these minimal vectors.
  - `MENUINFO` (all 7 cases `LET+ID+A`/`NAME`/`EXIST`/`Z`/`E`/`CHECK`/`CODE`): all `ret = 0`, `LET`
    written to `0`, no error.
  - `LABELINFO`: `#+LET+EXIST` → `ret = 0`, `vars` has `LET: 1` (and input `EXIST` untouched at `-999`);
    `#+LET` (without `EXIST`) → `ret = 0`, `LET` left unchanged at `-999` (`vars: {"LET": -999}`) —
    confirms without `EXIST` it writes nothing.
- **`SOUNDINFO` and `FLASHINFO` `[U]` (both `identical: true` on game):**
  - `SOUNDINFO` (all 6 cases with `LET`): `ret = 0`, `LET` written to `0`, `errors: []`.
  - `FLASHINFO` (all 5 cases with `LET` — `PLAY`, `X`, `FRAME`, `TOTALFRAME`, `VAR`): `ret = 0`, `LET`
    written to `0`, `errors: []`. (Corpus notes for these info commands live in §11.)
- **`FLASH` and `YMV` `[U]` (`identical: true` on game):**
  - `FLASH` `FILE+PLAY`: `ret = -1`, `errors: [104060]` (`0x1967c`, `yse.ybn` `ファイルが存在しません`),
    and writes globals `0x7e057c` `0→1024` and `0x7e0580` `0→768` before failing file open; ActiveX/COM
    Flash playback is a Windows host boundary.
  - `YMV` `ID+FRAME` and `ID+FILE` (unloaded layer ID): both **`ret = -1` with error `101250`**
    (`0x18b82` = `101250`, `yse.ybn` `指定したレイヤ[ID=%s] が見つかりません` — distinct hex `0x18b78`).
- **`MOVIE`, `CLIPACT`, `TRAY` `[U]` (`identical: true` on game):**
  - `MOVIE`: `VOLUME` `ret = 0`; `PLAY` `ret = 0` (`PLAY` argument slot (`kw_pos` entry) untouched);
    `X+Y+SX+SY` `ret = 0` and writes dwords at `0x7e050c`, `0x7e0510`, `0x7e0514`, `0x7e0518` on SDK (`MOVIE`
    handler `0x443b7c` writes them, e.g. `0x443bd6` / `0x443d03` reference `0x7e050c`) from `0` to `1` —
    game globals `0x7e44bc`, `0x7e44c0`, `0x7e44c4`, `0x7e44c8` verified in game `MOVIE` handler `0x4448ac`
    (`0x444906`/`0x444946`/`0x444986`/`0x4449c6` stores) (`[S]`); `FILE` has **`ret: null`** with `external`
    kind `object`, `fault: read` (null/unloaded media object dereference — external boundary).
  - `CLIPACT`: `TEXT` (get) `ret = 0`; `TEXT+SET` has **`ret: null`** stopping at import
    `kernel32.dll!GlobalAlloc` fetch (`site_offset: 113`, arg `flags = 0x42 = 66`) — clipboard memory
    allocation is the external boundary.
  - `TRAY`: `E` alone → **`ret = 0`** (no external call); `E+NAME+ID+MENUID` → **`ret: null`** with
    `external` kind `object`, `fault: read` (shell notify icon / menu COM object dereference — external
    boundary; not `ret = 0` and not an explicit import fetch).
- **`FILEACT` `[U]` (`identical: false` on game only in the 3 `site_offset` integers above):**
  - `FILE` (`ret = 0`), `FILE+PARAM` (`ret = 0`), `FILE+CGCASH` (`ret = 0`), `FILE+SOUNDCASH`
    (`ret = 0`) all return `0` with no external boundary and no variable/global writes.
  - External API/COM boundaries with `ret: null`:
    `FILE+FILE2+COPY` → `kernel32.dll!CopyFileA` (`site_offset` `1207` SDK);
    `FILE+DELETE` → `kernel32.dll!DeleteFileA` (`1275` SDK / `1229` game);
    `FILE+EXEC` → `shell32.dll!ShellExecuteExA` (`1904` SDK / `1858` game);
    `FILE+EXEC2` → `shell32.dll!ShellExecuteExA` (`1588` SDK / `1542` game);
    `FILE+CREATE` and `FILE+FOLDER` → `external` kind `object`, `fault: read` (shell COM object
    dereference, `site_offset: null`).
  - `FILE+ID+JPG`, `FILE+ID+PNG`, `FILE+ID+BMP`: all **`ret = -1` with error `101250`** (same missing
    layer ID error code `0x18b82`).
- **`ERROR` `[U]` (`identical: true` on game):** cases `COM_CG`, `NO`, `SET`, `COM_CGACT`, `COM_CLIPACT`
  all record `ret = 0`, `global_writes: []` in this harness (sets the per-command strict flag table byte
  `[0x665a41 + cmd − 1]` used by `§15.1` / `CG` probe — `0x45aa4c` handler region `[S]`; harness
  `global_writes` filter records only tracked ranges).
- **`PRODUCT` and `SYSTEMINFO` (game-only commands, `ysc.ybn` slot `99` and `77`) `[S, U]`:**
  - `PRODUCT` (game handler `0x452b38`, **32 keywords** in `ysc.ybn` slot 99: `COM` (`kind 1`), `LET`
        (`kind = 1` for `COM`), `LET` (`kind = 0`), `PINT`…`PINT10` (`kind = 0`, 10 keywords),
    `PFLT`…`PFLT10` (`kind = 0`, 10 keywords), `PSTR`…`PSTR10` (`flag = 1, kind = 0`, 10 keywords)
    — count `1 + 1 + 10 + 10 + 10 = 32` and kinds verified directly from `ysc.ybn`): game JSON cases
    `COM+LET`, `COM+LET+PINT`, `COM+LET+PSTR` all record **`ret: null`** with `errors: []`, `LET` still
    at `-999`, and `external` kind `object`, `fault: read` — they stop at an external COM object read
    before producing a script-visible return value. No success `[U]` result is claimed for `PRODUCT`;
    SDK has no `PRODUCT` command; SDK slot **98** is the compiler placeholder `");"` whose 32 keywords are all named
    `");"`, while game places `PRODUCT` at slot 99 and `SYSTEMMODE` at slot 100 (§3.1–§3.2).
  - `SYSTEMINFO` (game handler `0x449594`, 5 keywords `SCRIPTFILE`, `SCRIPTNUM`, `TEXTNUM`, `NO`,
    `LET`): all 3 game cases (`NO+LET+SCRIPTNUM`, `NO+LET+TEXTNUM`, `LET+SCRIPTFILE`) record
    **`ret: null`** at an external `object` read boundary (`LET` remains `-999` in JSON). Static
    disassembly semantics are documented in §5; no successful Unicorn return is claimed here.

---

← Previous: [17 — Sysvars, Dialog & Window](17-sysvars-dialog-window.md)  
[Index](../RE-EUPHORIA.md) · Next: [19 — SCRIPTPOS Scope & Paths](19-scriptpos-serializer.md) →
