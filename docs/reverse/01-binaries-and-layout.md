# 01 — Binaries, Evidence Grades, Address Maps, and Data Layouts

YU-RIS 0.474 (`yu-ris.exe` 2012 SDK build and `game/euphoriaHD.exe` 2014 game build) reverse-engineering reference —
sections §0–§2 of the complete reference.

- **Index and full section directory:** [`docs/RE-EUPHORIA.md`](../RE-EUPHORIA.md)
- **Grades and binary artifacts:** §0.1–§0.2 in [`01-binaries-and-layout.md`](01-binaries-and-layout.md). Section
  numbers (`§`) are global to the whole reference and are unchanged across volumes.

---

## 0. Scope, evidence grades, and binaries [S]

### 0.1 Evidence grades and discipline

Every engine-behavior claim in this reference is graded by the strongest evidence that actually
verifies it; no claim is upgraded without the corresponding run or disassembly. Port-side Rust
behavior and manual intent are never merged into engine grades.

| Grade | Meaning | Proof required in this reference |
| --- | --- | --- |
| **[S]** Static | Proven in disassembly / PE layout / schema or script binary parser (instruction addresses given). | Verified against `yu-ris.exe` and/or `euphoriaHD.exe` machine code or `.data` constants; where only one build is named, the claim applies to that build unless instruction/struct pairing is given. |
| **[U]** Unicorn | Real engine machine code executed under Unicorn and resulting state, pixels, or errors recorded. | Recorded in `reverse/evidence/*.json` or reproduced read-only by scripts in `reverse/scripts/` that never write to `reverse/evidence/` on default runs (`run_scriptpos_ctx_replay.py`, `run_mm3_initial_replay.py`; see [`08-reproducing-and-verification.md`](08-reproducing-and-verification.md#174-verifying-the-documentation-against-the-engine)). Marked **both builds** only when a game run (`*_game.json` or diff report) backs it; SDK-only vectors are labeled **SDK**. |
| **[C]** Corpus | Observed in Euphoria's compiled scripts (`ystNNNNN.ybn`, script + `pc` and/or source line given, or counts from `corpus_coverage_audit.json`). | Static observation of compiled bytecode. Never upgraded to a runtime reachability proof without `[U]` or state linkage. |
| **[M]** Manual | SDK Japanese HTML manual intent (`マニュアル/YU-RIS/html/`). | Cited for intent only; never overrides `[S]`/`[U]` on conflict. |
| **[P]** Port source / contract | Switch port Rust code, configuration, tests, or deliberate port policy. | Verified against current `crates/` source/tests. Distinguished from original-engine behavior everywhere it appears. |

**Section-heading grades** summarize the grades present in that section and its subsections (`§0.1` defines the grading
scheme itself and carries no grade tag). Individual rows, table
cells, or bullets carrying a narrower or additional grade (for example `[S]` on a static address row,
`[C]` on corpus counts, or `[P]` on a port-policy row) govern that item. A claim labeled `[S, U]` with
no build qualifier is statically paired in both PEs and backed by Unicorn runs on both builds (or an
SDK Unicorn run plus a recorded game-parity diff). Updated cross-volume references use anchor links. The strict rule
"never guess" also means:
"unregistered/unassigned" in the static handler table does **not** mean runtime `NULL` (§3), and
unreachable/malformed inputs that fault in the original are stated as boundaries rather than hidden.

**Validation boundary.** Unicorn runs real engine machine code without Windows. GDI stubs verify
calls, metrics, layout, and structure only — never Windows GDI glyph pixels. Windows/Wine GDI
reference frames and decoded movie pixel oracles are excluded by the maintained verification boundary in
[`RE-EUPHORIA.md`](../RE-EUPHORIA.md#current-verification-status-and-boundaries). CPU composition is
pixel-exact under Unicorn against the matching build's kernel model; GPU differences are explicit
port contracts (`RENDER-2.0.md` §2).

**Probe hygiene rules (`[U]` evidence discipline).** Probes used to support `[U]` claims must be able
to distinguish field order, slot identity, and omission from a coincidence:

- **Non-zero distinct fields.** Sequence serializers, frame layouts, and array field order tests fill
  fields with distinct, non-zero values that differ in both high and low bytes (for example
  `0x11223344`, `0xDEADBEEF`, `0x01020304`), never an all-zero template.
- **Non-zero sentinels and write hooks.** Claims that a field is *not* written prefill the target region
  with non-zero sentinels (`0x5A` or `0xDEADBEEF`) and compare bytes before and after, backed by a
  Unicorn write hook recording writer EIP, address, width, and value. `ctx` snapshots prefill with
  `0x5A`, never all-zero bytes, for non-write claims.
- **Pointer safety.** Regions containing `char*` pointers (`ctx` pointer slots, `arg_str`,
  `lvalue`/`expr_ptr` slots, schema name-pointer tables) are never blanket-filled with `0xAA` or
  `0xDEADBEEF`; pointer slots receive valid addresses of mapped, non-zero string buffers. Harnesses that
  map linear address `0` for `fs:[0]` convenience must guard non-`fs:` reads of `< 0x1000` or they mask
  real NULL dereferences (Wine execution exposed this class of harness artifact).
- **Index distinct from position, value, and destination slot.** Tests of index tables (`kw_table`,
  `arg_int[kw]`, slot arrays) choose inputs so keyword index, parameter position, expression value, and
  destination slot differ (for example `kw_table[3] = 7` must read parameter `7` and write destination
  slot `3`).
- **Universal and exclusive claims.** Words such as `only`, `never`, and `no other` require a complete
  control-flow graph reaching every `ret` and unconditional tail `jmp` block, or an aligned `.text`
  scan recording whether `skipdata` was enabled and how embedded data regions were handled. Without that
  coverage the claim is scoped to the tested range.
- **Aligned disassembly.** Linear disassembly starts at a function entry or a verified instruction
  boundary, never at an arbitrary byte offset.

`verify_doc_claims.py --fast` checks `wine_cases.py`, `mutation_probes.py`, and
`run_scriptpos_ctx_replay.py` for unallowlisted all-zero target prefills and verifies that `wine_cases.py`
keeps the non-zero `0x5A` `ctx` prefill.

**Independent recomputation and provenance.** Committed evidence JSON files, harness parsers, and the
documentation form three separate layers that can fail together if they share one parser or test
template. Two independent layers counter that:

- `reverse/scripts/independent_recompute.py` is a standard-library-only re-implementation of the `YSCM`,
  `YSTB` (four sections each restarting key `78 1b 73 30` at key byte 0), and `YSTL` (`New20`) wire
  formats plus pure Python reference formulas. It never imports `bootstrap.py`, `uc_*`, or Unicorn. It
  checks 113 three-way assertions (documentation value, `corpus_coverage_audit.json` value, recomputed
  value) and 4,402 kernel-model vectors across 16 models (`SAIDO`, `MEIDO`, `AKARUSA`, `REVERSE`,
  `RECTPAINT` flag rule, `MATH3D` `1.0` vs `1.28` projection, `libm`/`MT19937` wrappers) on both builds
  with 0 mismatches (`reverse/claims/recompute_summary.json`). `verify_doc_claims.py` runs it when
  `reverse/.work/extracted/ysbin/` exists (or with `--recompute-corpus`); otherwise `--fast` prints
  `corpus recompute: skipped (run bootstrap.py to enable)` and does not count it as run.
- Cross-oracle proofs and Wine runs use their own committed deterministic summaries under
  `reverse/claims/` (`smt_summary.json`, `wine_trace_summary.json`, `mutation_summary.json`,
  `blind_review_reconciliation.json`, `coverage_and_vm_trace.json`). These summaries carry sorted keys,
  no wall-clock timestamps, and repository-relative logical identifiers, and are verified by
  `verify_doc_claims.py --fast` together with the document numbers that cite them.

**Wine execution and SMT proof placement in the grading scheme.** No sixth heading grade is introduced:
Wine runs execute real engine machine code (`[U]`-class dynamic evidence, recorded as Wine cross-oracle
runs) and SMT proofs check bit-vector instruction semantics (`[S]`-class static models). Neither replaces
`[S]`/`[U]` on section headings, and Wine evidence is explicitly scoped to Wine's Windows API
implementation (`[U]` Wine sub-run; see [`§17.8`](08-reproducing-and-verification.md#178-wine-in-docker-w1-w2-real-dialogboxparama-and-image-audit-s-u)).

**Reproducible mutation audit.** Byte-level mutants are produced only at instruction boundaries decoded
by `capstone` from verified function entry points and executed against both the pre-augmentation
(`baseline`) probe suite and the augmented (`augmented`) suite in fresh Unicorn instances. Class counts
(`killed_assertion`, `killed_crash`, `killed_loop_bound`, `killed_env`, `survived`) are kept separate so
that crashes and timeouts cannot inflate assertion kill rate; full rules and baseline-to-augmented
numbers are summarized in [`§15.6.2`](06-semantics-and-boundaries.md#1562-scriptpos-ctx-serializer-pair-taskinfo-write-task-read-and-exact-gosub-depth-bounds-s-u-c).

### 0.2 Binary and schema artifacts [S]

Dates below are PE header TimeDateStamp fields converted to UTC: `yu-ris.exe` = `1346601454`
(`2012-09-02 15:57:34 UTC`); `euphoriaHD.exe` = `1395106985` (`2014-03-18 01:43:05 UTC`).

| Artifact | File | Full SHA-256 | Date (UTC) | Notes `[S]` |
| --- | --- | --- | --- | --- |
| SDK engine (2012) | `システム/yu-ris.exe` | `828bdccc53981608c8c65181ed01af3e0b811db03c328c73ff384eedfd9262ad` | 2012-09-02 15:57:34 | `.text` `0x401000..0x56d000` (`Misc_VirtualSize 0x16bf1f`); static handler table `0x788ba0` (103 slots, `0..102`); supplied externally and located via `paths.py` (see [`08-reproducing-and-verification.md`](08-reproducing-and-verification.md#172-providing-the-two-executables)) |
| Game engine (2014) | `game/euphoriaHD.exe` | `e77a11486b6d94a42f9d7d39fd768b4e763f163b977d3eaed94cf9e13217f995` | 2014-03-18 01:43:05 | `.text` `0x401000..0x56f400` (`Misc_VirtualSize 0x16e34f`); static handler table `0x78a940` (104 slots, `0..103`) |
| SDK command defs (converter input) | `システム/system/YSCom/YSCom.ycd` (`YSCD` v474, 26,752 B) | `ba66d7ecd298782710ab45b00cdd10d3ae6b3c2ac3ad8b0661dfb6ad6f520e96` | 2012-09-02 | 103 command records (`CDDA` at 0), 914 keywords; 4-byte metadata per keyword with `kind` at byte 3 (§3.2). **Not** loaded by `yu-ris.exe` at runtime (`0x4544bc` loads `ysbin\ysc.ybn`). |
| Game runtime schema | `game` VFS → `ysbin/ysc.ybn` (`YSCM` v474, 9,476 B) | `522bbe2ba884dcd030456fb4e01c779cf31b8611f52e8f056aa78b7efb644834` | 2014 | 104 commands (`CDDA` at 0, `SYSTEMINFO` at 77, `PRODUCT` at 99), 925 keywords; 2-byte metadata `[flag, kind]` |
| Script list | `ysbin/yst_list.ybn` (`YSTL` v474, 58,438 B) | `4812cbdeaa586dc28714a5a59c9c1f31add61c16bbde68b10f6ea4a0490583d8` | 2014 | Header `count u32 = 594`; `0x14`-byte (20-byte) `New20` record tail; `index` fields `0..593` (`script_id` space for `yst{index:05d}.ybn`, §3.3) |

Both engines are 32-bit MSVC PE executables. Both import `Direct3DCreate9`, `TextOutA` (used into 1-bpp
DIBs for glyphs), and `timeGetTime` (`[S]` import directories). `GetRenderTargetData` is **not** an
IAT import in either binary (`[S]`): the ASCII string `GetRenderTargetData` at SDK `0x7e9858` is
error/debug text in startup display self-test `0x40f00c`, which calls device vtable slot `+0x80`
(method 32) at `0x40f05c`, followed by `Surface->LockRect` (`vtable+0x34` at `0x40f07d`). Save
compression uses statically linked zlib (`0x482b04` SDK / `0x484eb0` game). Game VFS also ships
`ysv.ybn` (`YSVR` v474: `count u16` at header `+8` = **2,662** declarations — 1,192 `kind=1` records
and 1,470 `kind=2` script-locals; §2.3) and `ysl.ybn` (`YSLB` v474: 3,222 label records). Scripts
(`YSTB`, version field 474, four-region V5 layout) use repeating 4-byte XOR key `78 1B 73 30` from key
byte 0 (§3.3). Port schema `YscmTable` (`crates/yu-model/src/tables/yscm.rs`) matches all 104 game
`ysc.ybn` keyword lists (`[P]`, tested by
`decoder_table_matches_the_real_decoder_on_every_command` in `crates/yu-engine/tests/engine/frame_skip.rs`);
the port's 0474 system-variable ABI is `crates/yu-model/src/sysvar_abi.rs` (`yu_model::sysvar_abi`, imported
by `yu-vm` and other crates directly from `yu-model`; `yu-vm` no longer re-exports it).

**Address-map verification `[S]`.** Game addresses come from `reverse/scripts/map_sdk_to_game.py`
(masked byte matching) and `map_normalized.py` (normalized instruction shape), resolved via
`reverse/scripts/game_map.py`. `reverse/scripts/check_game_addresses.py` checks harness addresses
against those maps (`reverse/evidence/sdk_game_address_check.json`: code 28/28, kernels 4/4, workers
7/7, data 38/38, compositor code 8/8, job slots 10/10, image fields 14/14, derived 12/12, handlers
89/89, evaluators 16/16, CRT 5/5, error reporters 5/5, keywords 3/3, paired 32/32, all `ok`).

---

## 1. Address map (SDK ↔ game) [S]

Command handler entry addresses are in §3.1 (not duplicated here). Game addresses are generated by
`reverse/scripts/map_sdk_to_game.py` and `map_normalized.py` and resolved by `game_map.py`; the listed
categories in `sdk_game_address_check.json` are 100% `ok` (§0.2). In tables below with separate `SDK`
and `Game` columns, every address in the SDK column was verified against `yu-ris.exe` and every address
in the Game column against `euphoriaHD.exe`. Inside one cell, `/` between two addresses of the same
column separates parallel items listed left-to-right in that cell's label (e.g. four workers `0x65` /
`0x66` / `0x67` / `0x68`), not an SDK/game pair.

### 1.1 VM, decoder, and task globals [S]

| Object | SDK | Game |
| --- | --- | --- |
| Current task `ctx` pointer / current task node pointer | `0x7e04c4` / `0x7e04c8` | `0x7e4474` / `0x7e4478` |
| **Variable descriptor pointer table** (`VARS[slot]` descriptor ptr; `[desc+0]` type, `[desc+1]` ndims) / **variable slot-count limit** (`[slot_limit]`, `ysv` bounds check `0x449aca` / `0x44ae1e`) | `0x7e04cc` / `0x7e04d0` | `0x7e447c` / `0x7e4480` |
| Current instruction index (`pc` used by scheduler dispatch and decoder) / current instruction `argc` byte (`argc_global`) | `0x7e04d8` / `0x7e04dc` | `0x7e4488` / `0x7e448c` |
| Script descriptor table pointer (`script_table[script_no]` → loaded script descriptor, §2.3) | `0x7e04d4` | `0x7e4484` |
| Script manifest path pointer table (`yst_list` `name` strings indexed by `script_id`, §15.6) | `0x7e05d0` | `0x7e4580` |
| Schema pointer tables: cmd names / kw names / **kw `flag` (eval-kind) table** / **kw `kind` (range-checker) table** | `0x7e04e0` / `0x7e04e4` / `0x7e04e8` / `0x7e04ec` | `0x7e4490` / `0x7e4494` / `0x7e4498` / `0x7e449c` |
| Static command handler table base (`u32[104]` storage, indexed by command slot) | `0x788ba0` (default-fill loop `0x454614`–`0x454626`; explicit stores `0x454628`–`0x454998`) | `0x78a940` (default-fill loop `0x455ff2`–`0x456004`; explicit stores `0x456006`–`0x45638a`) |
| Mode-selector bytes for dual per-PC dispatch: `[mode_flag]` and `[msg_pump_flag]` | `0x596700` / `0x7e0288` | `0x597700` / `0x7e4228` |
| Scheduler loop entry / per-instruction dispatch call sites (`call dword ptr [ecx + edi*4]`) | `0x404208` / `0x40436f`, `0x4043e4` | `0x4042b8` / `0x40441f`, `0x404494` |
| Script loader (allocates descriptor, decrypts regions, prebinds dual per-PC arrays) / `ysv` declaration loader | `0x4495bd` / `0x449a58` | `0x44a75d` / `0x44adac` |
| Mode-0 per-PC prebound handler value (`arr0[pc]` = message-pump wrapper) | `0x451508` (store at `0x449855`) | `0x452d40` (store at `0x44ab0f`) |
| Argument decoder wrapper / body (`eax = cmd`; returns `0` normally or `-1` on range-check failure; expression errors return `0` — §4) | `0x41ff2c` / `0x41ff31` | `0x420410` / `0x420415` |
| `kw_table` (`kw_index` → `kw_pos` `u8[100]`; see the index-space vocabulary table below §1.1) | `0x660ca0` | `0x662a40` |
| `arg_int` (`i64` per `kw_pos` `i` at `+8*i`) / `arg_str` (`char*` per `kw_pos` `i` at `+4*i`) | `0x660280` / `0x660b00` | `0x662020` / `0x6628a0` |
| Per-slot `u32` arrays: `kw_arr` / `type_arr` / `len_arr` / `op_arr` / `off_arr` (`[base + 4*i]`) | `0x65fa60` / `0x65fc00` / `0x65fda0` / `0x6600e0` / `0x65ff40` | `0x661800` / `0x6619a0` / `0x661b40` / `0x661e80` / `0x661ce0` |
| `flag=2` `expr_ptr` array / lvalue side arrays (`lvalue_a` / `lvalue_b` / byte flag) | `0x660960` / `0x6605a0` / `0x660740` / `0x6608e0` | `0x662700` / `0x662340` / `0x6624e0` / `0x662680` |
| Lvalue result globals (copied into per-slot arrays after numeric/string eval) | `0x793160` / `0x793168` / `0x793171` | `0x794f00` / `0x794f08` / `0x794f11` |
| Numeric evaluator table (`u32* eval_table`, called via `[table + 4*type]`) / string evaluator table (`[0x7e066c + 4*type]`) | `0x7e0630` / `0x7e066c` | `0x7e45e4` / `0x7e4620` |
| Tag handler table (`u32* tag_table[256]`, call at `0x41d7e1`) / 4 KiB string temp slot pointer table | `0x798e60` / `0x7971c0` | `0x79ac00` / `0x798f60` |
| Range jump table (`u32[29]`) / `min` `i32[29]` / `max` `i32[29]` | `0x56d7bc` / `0x5965a0` / `0x596600` | `0x5707bc` / `0x5975a0` / `0x597600` |
| Error reporters: range formatted reporter / alt formatted reporter / non-`vsnprintf` reporter / wide-format reporter (all converge on modal error UI) | `0x45cb10` / `0x45cb40` / `0x45cb70` / `0x45cb9c` (converge on `0x457ac4` via `0x45cbc8`/`0x45cc84`, `0x40cb98` is another error helper) | `0x45eef0` / `0x45ef20` / `0x45ef50` / `0x45ef7c` (`game_map.call_target` verified; modal error UI `0x459c74`) |
| Text engine context pointer global (`text_ctx`; `text_ctx+0` = current text layer node pointer) | `0x7e0584` | `0x7e4534` |
| Window struct pointer table `WIN_TABLE` indexed by window slot `0..3` (`[WIN_TABLE + 4*idx]`, clamped `0..3` in `CGINFO` `0x437800`; SDK slot-0 window init writes `win_ptrs` at `0x7e06ec + 4*NO` from `0x4596af`) | `0x7e06e8` (`CGINFO` window table), `0x7e06ec` (window ptr array) | `0x7e469c` (`CGINFO` window table), `0x7e46a0` (window ptr array) |

**Index-space vocabulary (fixed terms):**

Five distinct index spaces are used throughout these volumes; never mix their names. Here `kw_index`
indexes `kw_table` (`kw_table` is `u8[100]`, holding `kw_pos` values at byte offset `kw_index`), whereas
`pos` in the `GOSUB` argument-slot rows of §2.1 is a separate parameter-position variable `1..10`.

| Term | Definition and range | Concrete `TASK` / `SCRIPTPOS` example (`[S, U, C]`) | Engine address (SDK / game) |
| --- | --- | --- | --- |
| `opcode` | Byte `0` of a YSTB region-A 4-byte instruction record `{opcode u8, argc u8, param u16}` (§3.3). In Euphoria scripts it equals the game 0-based command slot (`ysc.ybn` index) and indexes the static handler table (`0x788ba0`/`0x78a940`) during prebinding. | `TASK` at `yst00017.ybn` `pc=440` has `opcode` **`78`** (`inst` bytes `4e 02 00 00`); `TASKINFO` at `es_scenario.yst` `pc=377` has `opcode` **`80`**. | YSTB region A byte `+0` per instruction (script data); prebound handler pointer stored in script `desc` arrays |
| `cmd_slot` | 0-based runtime command slot in `ysc.ybn` and in the command handler table (`0..102` SDK / `0..103` game). Distinct from `opcode` across builds (`TASK` `77` SDK vs `78` game) and from the 1-based record ordinal (`ysc` index + 1: `TASK` ordinal `78` SDK / `79` game; `YSC-GAME-0474.txt` label `78` for `TASK` is a 1-based dump label that skips `CDDA` at index `0`, not an SDK `cmd_slot`). | `TASK` `cmd_slot` is **`77` (SDK) / `78` (game)**. Slot `77` of SDK table holds `0x4484f0`; slot `78` of game table holds `0x449690` (game slot `77` is `SYSTEMINFO` `0x449594`). | Static handler table `0x788ba0` (SDK) / `0x78a940` (game), entry byte offset `+4*cmd_slot` |
| `kw_index` | 0-based keyword position within a command's keyword schema (`0..kw_count−1`); the `kw` byte of each 12-byte argument window. | `SCRIPTPOS` is `kw_index` **`35`** in `TASK` and **`19`** in `TASKINFO`; `ID` is `kw_index` **`0`** in both. | YSTB window byte `+0` (`kw`); indexes `kw_table` at `kw_index` |
| `kw_pos` | 1-based argument position of a window among the instruction's `argc` windows (`1..argc`). Decoder stores `byte [kw_table + kw_index] = kw_pos` (`0` = absent). Handlers use this `kw_pos` value to index `arg_int`, `arg_str`, and other per-position arrays. | At `pc=440` (`ID` then `SCRIPTPOS`): `kw_table[0] = 1` and `kw_table[35] = 2`. `TASK` reads `arg_str` at `4*kw_pos` for `SCRIPTPOS` (`arg_str[2]`). | `kw_table` `0x660ca0` / `0x662a40` (`+kw_index`, holds `kw_pos`); `arg_int` `0x660280` / `0x662020` (`+8*kw_pos`); `arg_str` `0x660b00` / `0x6628a0` (`+4*kw_pos`) |
| `var_slot` | Variable slot number (`u16` in variable-reference payloads; `tag 72` `len=3` payload is `(scope u8, slot u16 LE)`), used to index `VARS[var_slot]`. Stored as values in `lvalue_a` / `lvalue_b` arrays per position. | `24 23 04` → `var_slot` `1059` (`0x0423`); `24 24 04` → `1060`; `24 28 04` → `1064`; `24 71 08` → `2161` (§15.6.2). | `VARS` table `[0x7e04cc]` / `[0x7e447c]` (`+4*var_slot`); `lvalue_a` `0x6605a0` / `0x662340` and `lvalue_b` `0x660740` / `0x6624e0` (`+4*pos`, values hold `var_slot` and context dword) |

### 1.2 Graphics, text, save, and worker globals/functions [S]

| Object | SDK | Game | Notes |
| --- | --- | --- | --- |
| Main frame tick / pre-tick | `0x403f2c` / `0x41208c` | `0x403fdc` / `0x4123e4` | §8.3 |
| Frame pace / FS menu check / FPS draw / dirty clear | `0x412644` / `0x412748` / `0x412858` / `0x412864` | `0x41299c` / `0x412aa0` / `0x412bb0` / `0x412bbc` | Skip flag `0x5b3600` → `0x5b4600`; rerun flag `0x7e06c0` → `0x7e4674` |
| Compose gate / CPU scene compositor / root compose entry | `0x408618` / `0x421911` / `0x421904` | `0x408968` / `0x421ecd` / `0x421ec0` | §8.3 |
| Blend workers `0x65` / `0x66` / `0x67` / `0x68` (four jobs, listed left-to-right per column) | `0x41cf04` / `0x41cdc4` / `0x41cccc` / `0x41cb9c` | `0x41d3dc` / `0x41d290` / `0x41d18c` / `0x41d054` | Four separate workers per build |
| CPU blend kernel pointer tables / init | `0x787560..0x787740` / `0x453650` | `0x789300..0x7894e0` / `0x454f2c` | |
| Z insert / Z-update reinsert | `0x457c44` / `0x429ecc` | `0x459df4` / `0x429954` | §8.3.2 |
| D3D device & sampler setup | `0x4599f8` | `0x45ba18` | Paired via `game_map` |
| Present chain `0x40f424` → inner → quad; `DrawPrimitiveUP` site (SDK chain addresses then game chain addresses) | `0x40f424` → `0x40f538` → `0x41127c` (`DrawPrimitiveUP` `0x411afd`) | `0x40f780` → `0x40f894` → `0x4115d4` (`DrawPrimitiveUP` `0x411e55`) | Uploads composed buffer of `window` struct |
| `DXDRAW` presenter / quad site / PS creator | `0x40d040` / `0x40d735` / `0x414614` | `0x40d390` / `0x40da8b` / `0x414970` | `DXDRAW` 0 corpus sites |
| Dirty propagate / touch self+ancestors | `0x408320` / `0x426b68` | `0x408670` / `0x426628` | §8.1 |
| Image ctor / helper layer allocator / root creation | `0x45c7d4` / `0x433699` / `0x458f38` | `0x45e9c4` / `0x433171` / `0x45af58` | Root call sites `0x458f44`/`0x458f53` (SDK) → `0x45af64`/`0x45af73` (game) |
| Path classifier / layer lookup / `FILE` loader / realloc helper | `0x40ccbc` / `0x422b61` / `0x42306c` / `0x426a28` | `0x40d00c` / `0x423145` / `0x423650` / `0x4264e8` | Path-special table `0x665ac0` → `0x667860` |
| Alpha-0 normalizer / load timestamp / gray constant | `0x426af0` / `0x426b58` / `0x596738` | `0x4265b0` / `0x426618` / `0x597738` | Constant `0x00808080` in both |
| PNG / BMP / JPG decoders | `0x4252a4` / `0x425bc0` / `0x4241d8` | `0x424aa4` / `0x425638` / `0x4239d4` | |
| `CGEND` internal release / sub-dispatch / GPU tex release | `0x4374f8` / `0x437374` / `0x40b404` | `0x43700c` / `0x436e88` / `0x40b754` | |
| E/A flush (outer / inner entry) | `0x426c74` / `0x426c70` | `0x426734` (inner entry; game outer wrapper `game_map` paired) | §7.1.1 |
| Property compound updater / value compound helper | `0x426f14` / `0x4217e0` | `0x421d1c` / `0x421d9c` | §7.1 |
| Image-op dispatcher / SIZE-family dispatcher | `0x429f19` / `0x430838` | `0x4299a1` / `0x430308` | |
| RESIZE kernel / copy helper | `0x437019` / `0x437280` | `0x436b21` / `0x436d94` | §7.9.1 |
| MERGE / MERGE2 handlers | `0x435ac4` / `0x43605c` | `0x4355a4` / `0x435b44` | Kernels §7.5 |
| TRANSITION / TRANSITION2 handlers | `0x436228` / `0x4363f4` | `0x435d1c` / `0x435eec` | §7.6 |
| `TRANSITION2` weight-table builder / blend helper | `0x436860` / `0x436758` | `0x43635c` / `0x436254` | Game builder called at game `0x4360aa`; table `0x768e00` in both |
| RECTPAINT kernel | `0x42ba64` | `0x42b528` | §7.7 |
| Text step / char loop / full-page pre-pass | `0x404598` / `0x4047b0` / `0x404afc` | `0x404648` / `0x404860` / `0x404bac` | Page clear block `0x404828` (zero call `0x40483a`) SDK → `0x4048d8` (call `0x4048ea`) game |
| Text code jump table (`u32` table indexed by ASCII code byte, dispatch checks `byte - 0x31 <= 0x41`) | `0x56d37c` | `0x57037c` | §5 |
| Glyph rasterizer / blit wrapper / cell blitter | `0x43d4c8` / `0x405544` / `0x405d88` | `0x43e1a4` / `0x4055f4` / `0x4060d0` | §7.10 |
| GDI object prep / font slot init loop / `BNO` setter | `0x43d819` / `0x403788` / `0x403660` | `0x43e4f5` / `0x40382c` / `0x403704` | Game `BNO` setter `0x403704` writes `[0x5b453c]` (`0x403708`) |
| Current `BNO` slot / cell-width array / cell-height array / CP932 lead-byte table | `0x5b353c` / `0x7e0848` / `0x7e0868` / `0x5960a0` | `0x5b453c` / `0x7e47fc` / `0x7e481c` / `0x5970a0` | Lead table maps byte `b` to CP932 extra-byte count (`1` for lead, `0` otherwise: code `'1'` = `table[b]+1` at `0x450899`) |
| SAVE serializer / zlib compress | `0x445b34` / `0x482b04` | `0x446a6c` / `0x484eb0` | Slot pointer table `0x7d9c20` → `0x7db9c0`, cursor `0x7dad20` → `0x7dcac0` |
| LOAD string NUL-copy | `0x440288` | `0x440f64` | Game image release via `0x4406fc` + `0x43700c` |
| Worker job id / gate / event objects range (`ev_go`..`ev_done`) | `0x791464` / `0x5966f4` / `0x792e60`–`0x793060` | `0x793204` / `0x5976f4` / `0x794c00`–`0x794e00` | |
| `SetEvent` / `WaitForSingleObject` IAT slots | `0x56d23c` / `0x56d238` | `0x570240` / `0x57023c` | |
| CPU SSE flag byte / SIZE4 row-helper slot / config switches | `0x5b34ec` / `0x5b34cc` / `0x59604c`, `0x596050` | `0x5b44ec` / `0x5b44cc` / `0x59704c`, `0x597050` | SIZE4 helpers `0x40171c` (divide) and `0x4016d8` (`pavgb`) at **identical addresses in both builds** |
| CRT `zerofill` (`memset0`) / `fill32` / `memcpy` / `memset(dst,c,n)` helpers | `0x403184` / `0x4019a0` / `0x401780` / `0x401a88` | `0x403228` / `0x4019a0` / `0x401780` / `0x401a88` | Initialized at CRT init `0x403254` SDK / `0x4032f8` game; `0x5b3480` = `memset0` (2 args `(dst, byte_len)`) |
| CRT helper pointer slots / blend init / startup init | `0x5b3480..0x5b348c` / `0x453650` / `0x458cd5` | `0x5b4480..0x5b448c` / `0x454f2c` / `0x45acf5` | `malloc` `0x45f17c`/`0x46155c`, `free` `0x45f3df`/`0x4617bf`, `realloc` `0x45f4c8`/`0x4618a8` |

---

## 2. Data structures [S, U, C]

### 2.1 Task context (`ctx`) [S, U, C]

Offsets below are identical in SDK and game unless a table cell states otherwise (`[S]` verified in
instruction displacements; GOSUB/`RETURN` parameter slots also confirmed by Unicorn vectors
`flow_command_vectors.json` `gosub_typed_params` / `gosub_positional_params_up_to_ten` and
`return_rint1`). Depth convention: `D` is a **1-based nesting depth** (`ctx` byte holds `D`, the slot
index inside 64-entry arrays is `D − 1`, and array-element byte offsets below write that `D − 1`
explicitly). For GOSUB arguments and RETURN results, `pos` is the **position index `1..10`** within
one typed group (not a raw keyword index).

| Offset | Type | Meaning `[S]` |
| --- | --- | --- |
| `+0x00` / `+0x04` | i64 / u32 | Per-task timestamp (`lo` dword compared at `0x404283` against frame timestamp `[0x7e0158]` SDK / game paired; `+0x04` high dword) |
| `+0x08` | u8 | Error/context latch: nonzero makes `RETURN` without a GOSUB frame report `0x18bb4` (`101300`) instead of unlinking the task (`0x444cc5` region; `return_without_frame` `[U]`). Also gates window creation (`0x45e66a` region) |
| `+0x09` | u8 | Blocked on text click-wait (set to `1` by `RETURNCODE` at `0x444d9a`; scheduler tests it at `0x4042a4` and skips dispatch while nonzero; cleared by text step `0x4046c9`) |
| `+0x0a` | u8 | IF nesting depth (`0`…`64`; `IF` increments then checks `>= 64` (`0x43e816`) reporting `0x18ce0` (`101600`) overflow) |
| `+0x0b + (D − 1)` | u8 | Loop-depth snapshot of IF level `D` (`IF` writes `ctx[0x550]` at `[ctx + 0x0b + old_if_depth]` `0x43e7ee`; `IFBREAK`/`IFCONTINUE`/`LOOPBREAK` restore loop depth via `[ctx + depth_new + base]` equivalents — see §6.1 exact addresses) |
| `+0x4c + 4*(D − 1)` | u32 | `if_pc` of IF level `D` (`IF` writes at `0x43e7d9` using pre-increment old IF depth, and `IFCONTINUE` reads `[ctx + 4*d + 0x48]` = `+0x4c + 4*(d − 1)` `0x43e98c`) |
| `+0x14c + 4*(D − 1)` | u32 | `endif_pc` of IF level `D` (`IF` writes `[ebx+0x1c]` of window array at `[ctx + 4*old_if_depth + 0x14c]` `0x43e7ff`; `IFEND` decrements depth then clears `[ctx + 4*new_depth + 0x14c]` `0x43e9e1`; `IFBLEND` reads `[ctx + 4*depth + 0x148]` = same slot for `depth` `0x43e88e`) |
| `+0x24c` | u8 | Byte immediately before GOSUB depth `+0x24d`. Within `ctx`, a continuous linear disassembly of the entire `.text` section found exactly two non-stack memory instructions with displacement `+0x24c` (and zero non-stack multi-byte accesses starting at another displacement that span `0x24c`): written by `DESER` (`0x448d80` SDK / `0x449f20` game; `mov byte ptr [esi + 0x24c], bl` at `0x448f48` SDK / `0x44a0e8` game) and read by `SER` (`0x44a77c` SDK / `0x44bad0` game; `movzx edx, byte ptr [esi + 0x24c]` at `0x44a988` SDK / `0x44bcdc` game), so it round-trips verbatim in the `SCRIPTPOS` snapshot (§15.6.2, `[S, U]`). Other `+0x24c` displacements in `.text` belong to other struct types (e.g. `0x4b38c8`), not `ctx`. Task `ctx` is allocated and zero-filled for `0x8030` bytes by `0x45c728` (SDK) / `0x45e918` (game) via `0x403230` / `0x4032d4` (calls `zerofill` through `[0x5B3480]` / `[0x5B4480]`), so `+0x24c` starts at `0`. Indirect writes via neighboring-array overruns or bulk block copies are not excluded (§15.6.2). |
| `+0x24d` | u8 | GOSUB frame depth byte. `GOSUB` reads it with `movsx ecx, byte [ctx+0x24d]` (`0x43dde9` SDK / `0x43eac5` game, signed `pre_D = int8(byte)`) before any parameter-slot or frame-array write: `pre_D == 63` is rejected by `pre_D + 1 == 0x40` (`je` at `0x43ddf6` SDK / `0x43ead2` game) reporting `0x18ce0` (`101600`) and returns `-1` with **zero `ctx` writes** (`[U]` both builds, §6.1). For `pre_D` `0`…`62`, `GOSUB` pushes frame index `pre_D` and increments this byte to `pre_D + 1`. Independently of `GOSUB`, `TASK[SCRIPTPOS=...]` (`kw` index `35`, §15.6.2) writes any raw byte `0`…`255` directly to `ctx+0x24d` via `DESER` without a depth check (`[U]` both builds). Full `GOSUB` `pre_D` `0`…`255` boundary table (including `64`…`255`): §15.6.2. |
| `+0x24e + (D − 1)`, `+0x28e + (D − 1)` | u8 | 64-entry `u8` arrays `if_snap` (`+0x24e`…`+0x28d`, IF depth at GOSUB frame `D`) and `loop_snap` (`+0x28e`…`+0x2cd`, LOOP depth at GOSUB frame `D`), with **no padding** between them; `+0x2ce`…`+0x2cf` are 2 alignment-padding bytes before the 4-aligned `u32` `ret_pc` array. `GOSUB` stores `if_snap` at `0x43e129` SDK / `0x43ee05` game and `loop_snap` at `0x43e13d` / `0x43ee19` (`gosub_no_params` `[U]` records `if_snapshot` `3`, `loop_snapshot` `4`). At `GOSUB` `pre_D = 64`, `if_snap[64]` lands on `+0x28e` and `loop_snap[64]` on `+0x2ce` (§15.6.2). |
| `+0x2d0 + 4*(D − 1)` / `+0x3d0 + 2*(D − 1)` / `+0x450 + 4*(D − 1)` | u32 / u16 / u32 | Three contiguous 64-slot arrays with **no padding** between them: `ret_pc` (`+0x2d0`…`+0x3cf`, `u32`), `ret_script` (`+0x3d0`…`+0x44f`, `u16`), and source-line `line` (`+0x450`…`+0x54f`, `u32`). `GOSUB` step (5) stores: `ret_pc = [0x7e04d8] + 1` (`[0x7e04d8]` SDK / `[0x7e4488]` game is the current instruction index global, loaded at `0x43e0e2` and incremented by `inc eax` at `0x43e0e7` SDK / `0x43edc3` game → `u32` store `0x43e0e8` / `0x43edc4`, e.g. `0x101` for instruction `0x100`); `ret_script = word [ctx+0x8028]` (`0x43e0fc` / `0x43edd8`); `line = [ctx+0x8024][pc_global]` using the **unincremented** `[0x7e04d8]` reloaded at `0x43e10a` (store `0x43e119` SDK / `0x43edf5` game). `gosub_no_params` `[U]` (`pc_global = 0x100`) records `return_pc = 257` (`0x101`), `return_script = 2`, `line = 123`. `DESER` writes `ret_pc` and `ret_script` and never writes `line` directly (§15.6.2). |
| `+0x550` | u8 | LOOP nesting depth (`0`…`64`; `LOOP` checks incremented depth `>= 64` at `0x44045e` → `0x18ce0`) |
| `+0x551 + (D − 1)` | u8 | IF-depth snapshot of LOOP level `D` (`LOOP` writes `ctx[0xa]` at `0x4403cc`; `LOOPEND` on continue restores `ctx[0xa]` from `[ctx + loop_depth + 0x550]` at `0x4406d9` for current loop level `loop_depth`) |
| `+0x594 + 4*(D − 1)` / `+0x694 + 4*(D − 1)` | u32 | Body `pc` (`LOOP pc + 1` in file instruction indices, `0x4403ad` `inc ebx` → stored at `0x4403b5`) / `exit_pc` (`LOOPEND` instruction index taken from argument window 1's `len` field via `len_arr[2]`, stored at `0x44040e` — see §3.1 note on compiler windows) of LOOP level `D`. In-loop instructions read these slots as `[ctx + 4*D + 0x590]` and `[ctx + 4*D + 0x690]` (`LOOPEND` `0x4406cc`/`0x4406cc`, `LOOPBREAK` `0x440526`), which are the exact same addresses (`0x590 + 4*D = 0x594 + 4*(D−1)`). |
| `+0x798 + 8*(D − 1)` / `+0x998 + 8*(D − 1)` | i64 | Counter (`1` on entry with nonzero `limit`, `0` when `limit == 0`) / limit (`SET` value evaluated via `evaluator[type_arr[1]]`, stored at `0x44043f`). `LOOPEND` reads limit at `[ctx + 8*loop_depth + 0x990]` (`0x440639`) and counter at `[ctx + 8*loop_depth + 0x790]` (`0x440655`), which equal `+0x998 + 8*(D − 1)` and `+0x798 + 8*(D − 1)` for `D = loop_depth`. |
| **GOSUB argument slots** (`pre_D` = `movsx` signed `int8` value of byte `ctx+0x24d` loaded into `ecx` at `0x43dde9` SDK / `0x43eac5` game; `D_new = pre_D + 1` signed from `lea edi, [ecx+1]` at `0x43ddf0`/`0x43eacc`; `pre_D` saved to `[esp+0xc]` at `0x43de63`/`0x43eb3f`, `11*D_new` saved to `[esp+8]` at `0x43de48`–`0x43de5b` / `0x43eb24`–`0x43eb37`; `pos` = position `1`…`10` held in loop register `ebp`) | | Destination offsets below are relative to `ctx` and depend **only on `pos` and `D_new`** — never on the value stored in `kw_table`. `kw_table` is `0x660ca0` SDK / `0x662a40` game; Group tests in main pass: `kw_table[pos]` at `0x43de67`, `kw_table[10 + pos]` at `0x43debf`, `kw_table[20 + pos]` at `0x43dece` (omit branch entry `0x43df1e`). decoder stores each supplied keyword's 1-based argument position `bl` (`1`…`argc`) into `byte [kw_table + kw]` (`0x41ffde`, §6.1). In `GOSUB` step (3), that byte value `kw_table[kw]` is used as the **argument-array index**: `PINT` reads `arg_int[kw_table[pos]]` (i64 at `0x660280 + 8*kw_table[pos]` SDK / `0x662020` game); `PSTR` reads `arg_str[kw_table[20+pos]]` (pointer at `0x660b00 + 4*kw_table[20+pos]` SDK / `0x6628a0` game); `PFLT` evaluates expression index `idx = kw_table[10 + pos]` via `call [0x7e064c]` (`0x43df90`–`0x43df9e` SDK: pushes `len_arr[idx]` at `[0x65fda0 + 4*idx]` and `expr_ptr[idx]` at `[0x660960 + 4*idx]`) / `call [0x7e4600]` (game `0x43ec6c`–`0x43ec7a`: pushes `[0x661b40 + 4*idx]` and `[0x662700 + 4*idx]`) returning `double` in `st0` (verified `[U]` on both builds with `kw_table[kw]` set to values different from `pos`: value sources followed `kw_table` values while destination offsets followed `pos`). Positions `pos = 1`…`10` are all written on every `pre_D != 63` entry, in one of two ways (§6.1 exact branch trace): normal path (main pass `pos = 1`…`k` then tail-clear pass `pos = k+1`…`10`, or main pass `pos = 1`…`10` when `k = 10`/no keywords), or the `argc_byte == 1 && kw_table[0] != 0` path (`argc_byte` = `[0x7e04dc]`/`[0x7e448c]`) which skips main pass and tail-clears all `pos = 1`…`10` (`0x43e1fc`–`0x43e201` → `0x43dfee` SDK / `0x43eed8`–`0x43eedd` → `0x43ecca` game). Formulas verified with 0 mismatches on real machine-code store traces on both builds across all 255 non-`63` `pre_D` × `pos` `1`…`10` in each group-supply scenario and in the tail-only scenario (12,750 TAIL stores/build) and randomized `kw_table` indices. At negative or overlapping `D_new`, final memory follows the exact store order (main pass `pos` ascending then tail pass ascending, or tail `1`…`10` alone). |
| `+0xba0 + 88*D_new + 8*pos` | i64 | `PINT` slot (frame stride `88` bytes, position stride `8` bytes): written with `arg_int[kw_table[pos]]` (`eax`/`ecx` loaded at `0x43de92`/`0x43de99` from `[kw_table[pos]*8 + 0x660280]`/`+0x660284`, stored by `0x43dea0`/`0x43dea7` SDK or `0x43eb7c`/`0x43eb83` game, base `edx` computed at `0x43de78`–`0x43de90`) when `kw_table[pos] != 0`. Zeroed in both dwords when omitted inside main pass (`0x43df3f`/`0x43df46` SDK, `0x43ec1b`/`0x43ec22` game) or inside tail pass (`0x43e03c`/`0x43e043` SDK, `0x43ed18`/`0x43ed1f` game). Example: `D_new=1, pos=1` → `ctx+0xc00` (`gosub_typed_params` `[U]` records `pint1` = `291` at position `1`). |
| `+0x21a0 + 88*D_new + 8*pos` | f64 | `PFLT` slot: written via `fstp qword ptr [edx + ebp*8 + 0x21a0]` (`0x43dfc7` SDK / `0x43eca3` game) when `kw_table[pos] == 0` and `kw_table[10 + pos] != 0`. Zeroed in both dwords when all three groups are omitted at `pos` in main pass (`0x43df4d`/`0x43df54` SDK, `0x43ec29`/`0x43ec30` game) or tail pass (`0x43e04a`/`0x43e051` SDK, `0x43ed26`/`0x43ed2d` game). Example: `D_new=1, pos=2` → `+0x2208`. |
| `+0x37a0 + 44*D_new + 4*pos` | char* | `PSTR` string buffer pointer slot (frame stride `44` bytes, position stride `4` bytes; slot address formed by `lea eax, [esi + ebx + 0x37a0]` at `0x43def5` SDK / `0x43ebd1` game with `ebx = 4*pos`): supplied only when `kw_table[pos] == 0`, `kw_table[10 + pos] == 0`, and `kw_table[20 + pos] != 0` (`0x43dece`–`0x43ded7`), copying `arg_str[kw_table[20 + pos]]` via helper `0x43e234` (SDK) / `0x43ef10` (game, `call` at `0x43df03` / `0x43ebdf`) and setting present flag `1`. Helper `0x43e234` behavior on slot pointer `p = [eax]` and source `s = edx`: if `p != NULL` and `s != NULL`, keeps/reallocs `p` (`realloc` `0x45f4c8` when existing buffer length + 1 < source length + 1, i.e. `strlen(p)+1 < strlen(s)+1` at `0x43e274` `jge`) and `memcpy`s `s`; if `p != NULL` and `s == NULL`, writes `byte [p] = 0` (`0x43e29b`); if `p == NULL` and `s != NULL`, allocates via `0x45f17c`, stores new pointer to `[eax]`, and copies; if both NULL, leaves slot untouched (`0x43e2a7` `je 0x43e295`). When all three groups are omitted at `pos`, handler reads pointer slot (`0x43df6f` SDK / `0x43ec4b` game) and writes `byte [p] = 0` if `p != NULL` (`0x43df7a` / `0x43ec56`), **leaving the pointer slot value itself unchanged** (tail pass identical logic at `0x43e05b`–`0x43e066` / `0x43ed37`–`0x43ed42`); in overlapping `D_new` ranges that slot memory can be overwritten by another position's store in the same pass. |
| `+0x7a7c + 11*D_new + pos` | u8 | Presence flag byte for position `pos` (frame stride `11` bytes, position stride `1` byte; base `ctx + [esp+8]` where `[esp+8] = 11*D_new`): set to `1` when any group supplies `pos` (`PINT` `0x43deb2`/`0x43eb8e`, `PFLT` `0x43dfd2`/`0x43ecae`, `PSTR` `0x43df11`/`0x43ebed`), set to `0` when omitted in main pass (`0x43df86` SDK / `0x43ec62` game) or tail pass (`0x43e073` SDK / `0x43ed4f` game, after zeroing `PINT`/`PFLT` dwords and clearing `[PSTR_ptr]` first byte at that `pos`). `gosub_typed_params` `[U]` records flags `0x7a88`…`0x7a8a` = `[1, 1, 1]` for `D_new = 1, pos = 1`…`3`. |
| **RETURN receiver slots** (`post_D` = GOSUB depth *after* `RETURN` decrements it, `0`…`63`; `pos` = `1`…`10`) | | `RETURN` decrements `ctx[0x24d]` at `0x444bdb`–`0x444be3`, then uses `post_D` in the receive-slot bases below (`0x444b8e` etc.). Slots `pos` beyond supplied receivers are zeroed (`0x444b68`–`0x444bd9`). |
| `+0x42a0 + 88*post_D + 8*pos` | i64 | `RINT` receiver value (`pre_D=1 → post_D=0, pos=1` → `0x42a8`, verified by `return_rint1` `f.q64(CTX + 0x42A8)` `[U]`; `post_D=1, pos=1` → `0x4300`). Store instruction `0x444a1e`. |
| `+0x58a0 + 88*post_D + 8*pos` | f64 | `RFLT` receiver double (`store` `0x444b45` for supplied, `0x444abb` for RSTR conversion clear). |
| `+0x6ea0 + 44*post_D + 4*pos` | char* | `RSTR` receiver string buffer pointer (stride 4 per position; `store` `0x444aed` clears previous buffer first byte to NUL if non-null). |
| `+0x7d3c + 11*post_D + pos` | u8 | Receiver type/present flag (`1` for supplied `RINT`/`RFLT`/`RSTR`, `0` for cleared slots; `return_rint1` checks `CTX + 0x7D3D` `[U]`). |
| `+0x7ffc` / `+0x8000` | u32 / u32 | Written by `RETURNCODE` from the first argument window's first dword (`window[0][0..4]` → `+0x7ffc` at `0x444ce8`) and second dword (`len` field, `window[0][4..8]` → `+0x8000` at `0x444cf4`). Read by `TASKINFO[TEXTLINE]` (kw 12) → `+0x7ffc` (`0x44a1db` → `0x44a37f`) and `TASKINFO[NEXTVOICE]` (kw 13) → `+0x8000` (`0x44a1ea` → `0x44a355`), returned as integers to `LET` (`0x44d3c8`). `[C]` across all 34,034 `RETURNCODE` instructions: `argc=1` and `type=0` on 100% of sites; the `+0x8000` dword is `0` (24,205) or `1` (9,829). Also `+0x7ffc` is written by `TASK` state restore `0x448d80` (`0x4493dc`). |
| `+0x8004` / `+0x8005` | u8 | Task enable flags (`0x40424c`/`0x404253`: scheduler skips task if either is `0`); initialized to `1` by task-context constructor `0x45c745`–`0x45c74b`. |
| `+0x8008` / `+0x800c` | u32 | `WAIT` frame counter and deadline (`timeGetTime + TIME`); decremented/polled by scheduler at `0x4042b0`–`0x4042fb` (§5). |
| `+0x8010` | u32 | Next instruction index (`ctx->pc`). Scheduler pre-increments (`ctx->pc = edi + 1` with current instruction `edi` also written to `[0x7e04d8]` at `0x404337`–`0x404346` and `0x4043a6`–`0x4043bb`) **before** calling the handler. |
| `+0x8014` | ptr | Pointer to 8-byte **dual per-PC handler-table descriptor**: `group[0]` = mode-0 `u32*` array (prebound to message-pump wrapper `0x451508` / `0x452d40`), `group[1]` = mode-1 `u32*` array (prebound to the static handler table indexed by `opcode`). Scheduler selects `[group + 4*flag]` with `flag = byte[0x596700] \| (byte[0x7e0288] == 0)` (`0x40434c`–`0x40436f` SDK; `0x4043fc`–`0x40441f` game) and calls `array[pc_index]`. Default initial bytes make `flag = 1` → normal command handlers run (`[S]` + loader Unicorn `[U]`). |
| `+0x8018` / `+0x801c` | ptr | `argc`: `u8` per instruction (`[ptr + pc]`) / `args`: `u32*` per instruction pointing to that instruction's `argc` 12-byte argument windows (`[ptr + 4*pc]`, each window `{kw u8 @0, pad u8 @1, type u8 @2, op u8 @3, len u32 @4, off u32 @8}`). |
| `+0x8020` / `+0x8024` | ptr | Expression byte pool base (`expr_pool + off` windows) / source line-number `u32` table (`[ptr + 4*pc]`). |
| `+0x8028` | u16 | Current script id (`script_no`; `GO`/`GOSUB`/`RETURN` compare old vs new and reload `+0x8014..+0x8024` via script loader `0x4495bd` when changed, e.g. `0x444c0c`–`0x444c5b`). |

**Loaded script descriptor** (`script_table[script_no]`, allocated `0x18` bytes at `0x4495e8`, fields copied into `ctx`
on script switch at `0x444c28`–`0x444c5b` and boot `0x45c560`–`0x45c593`):

| Script descriptor offset | Size | Contents |
| --- | --- | --- |
| `+0x00` | u32 | Instruction count (`header.count`, `[esi+8]`) |
| `+0x04` | ptr | `group` pointer: 8-byte pair of `u32[count]` handler arrays (`group[0]` mode-0 = `0x451508`/game `0x452d40`; `group[1]` mode-1 = static handler table indexed by `opcode`, prebound at `0x449855`/`0x44986d`/`0x449874` SDK and `0x44ab0f`/`0x44ab25`/`0x44ab2c` game) |
| `+0x08` | ptr | `argc` byte array (`count` bytes; `[buf+0x21 + 4*pc]` after XOR decryption → `argc` at `0x449884`) |
| `+0x0c` | ptr | `u32[count]` per-instruction pointers into argument-window region B (`ptr[pc]` advances by `12 * window1.argc` per instruction — specifically `12 * byte[regionA + 4*pc + 1]` at `0x449787`–`0x449790`) |
| `+0x10` | ptr | Start of decrypted region C (expression byte pool, `buf + 0x20 + s1 + s2`, computed at `0x44967b`/`0x449685`), copied to `ctx+0x8020` |
| `+0x14` | ptr | Start of decrypted region D (`u32[count]` source line numbers, `buf + 0x20 + s1 + s2 + s3`, computed at `0x449688`/`0x44968f`), copied to `ctx+0x8024` |

Here `s1..s4` are the header `u32` size fields at `+0x0c/+0x10/+0x14/+0x18` (`[esi+0xc]`, `[esi+0x10]`, `[esi+0x14]`,
`[esi+0x18]`). Loader allocation and pointer setup are at `0x44975f`–`0x44978e` (`desc+0xc` pointer array),
`0x4497a1`–`0x4497fd` (`desc+0x04` dual table and `desc+0x08` `argc` array). Unicorn runs of the real script loader on
`yst00000.ybn` (`[U]` both builds) confirmed `desc+0x10` offset from buffer base = `0x20 + s1 + s2`, `desc+0x14` first
four `u32` values `9, 10, 11, 12` (source line numbers), `arr1[pc]` equal to the static handler
table entry for `A[pc].opcode` with 0
mismatches, and `argc` byte array matching region A byte 1 with 0 mismatches (3,586 instructions).

**Argument windows and compiler-prepared control-flow targets `[S, C]`.** A decoded window is 12 bytes
`{kw u8, pad u8, type u8, op u8, len u32, off u32}` (decoder reads `word [p+2] & 0xff` as `type` at
`0x41ffa7`, `byte [p+3]` as `op` at `0x41ffbc`, `u32 [p+4]` as `len` at `0x41ffc7`, `u32 [p+8]` as `off`
at `0x41ffd1`). In control-flow instructions the compiler stores target instruction indices in the
`len` field of reserved trailing windows, which handlers read directly without running the
evaluator on them: `IF` (`0x43e7c0`) reads `if_pc` from its own instruction index (`[0x7e04d8]`),
`else_pc` from **window 1's `len` at `[args[pc] + 0x10]`** (`0x43e83a`), and `endif_pc` from **window 2's
`len` at `[args[pc] + 0x1c]`** (`0x43e7fc`). `ELSE` (`0x439418`) evaluates window 0 and on false jumps
to **window 1's `len`** (copied to `len_arr[1]` at `0x439469` and read back from `[0x65fda4]` at
`0x43948a`), or current `endif_pc` if that value is `0`. `LOOP` (`0x440384`) evaluates **window 0**
(slot 1 `type`/`off`/`len`) as `limit` and reads **window 1's `len`** (`len_arr[2]` at `0x65fda8`,
`0x4403d3`) as `exit_pc`. In compiled `LOOP` instructions (`[C]` all 110 `LOOP` instructions in
`yst00000.ybn` have `argc=2`, `window[0]` has `type=1`/`len=6` variable-ref or literal expression,
`window[1]` has `type=0, len = matching LOOPEND instruction index`, verified `pc=212` → `exit_pc=224`
where opcode is `44` = `LOOPEND`).

### 2.2 Layer node and image object `[S]`

Layer node (`0x38` bytes, offsets identical in both builds; `0x38` allocated at `0x45c6b4` SDK):
`+0x00` first child, `+0x0c` next sibling, `+0x10` parent, `+0x14` `char*` name (`malloc(0x105)` at
`0x45c6c2`–`0x45c6cd`), `+0x1c` name hash, `+0x28`/`+0x2c` signed 64-bit Z key (node field, outside image
object), `+0x30` layer-set (group) flag, `+0x34` pointer to image object (`0x600` bytes, refcounted).

Image object (`0x600` bytes). Constructor `0x45c7d4` (SDK) / `0x45e9c4` (game) zero-allocates `0x600`
bytes and sets: live `E = 1` (`+0x81` SDK / `+0x89` game), live `A = 0x100` (`+0x78` word SDK / `+0x80`
word game), `w = h = 1` (`+0x70/+0x74` dword SDK / `+0x78/+0x7c` dword game), `T` (`+0x7a` word) `= 0x100`
(`+0x82` word game), `+0x1ec = 0x80`, `+0x1f0 = 0x808080`, `flag7e = 0` (`+0x7e` SDK / `+0x86` game),
and `char*` pointers at `+0x4c` and `+0x1f8` each pointing to a freshly `malloc(0x105)` zero-terminated
string (they are **pointer fields, not inline arrays**; `CGEND` `free`s both via the pointers at
`0x4375a3`/`0x4375bb`).

Game build shifts offsets from `X` through live `E` by **+8 bytes** relative to SDK (except fields
after that block such as `+0x1ec`, `+0x1f0`, `+0x1f8`, which do not shift — note `+0x1ec/+0x1f0` are at
identical addresses in both ctors `0x45c808`/`0x45e9fe`). Pixel pointer, `REMALLOC`, and dirty-rect
fields stay at identical offsets:

| Field | SDK | Game | Type / width `[S]` and notes |
| --- | --- | --- | --- |
| Selected / current-TEXT flags | `+0x00` / `+0x01` | `+0x00` / `+0x01` | `u8` bytes. `TEXT[ID=…]` sets new layer `+0x01 = 1` (`0x44b306`) and clears previous text layer's `+0x01` (`0x44b21a`); `CGEND` clears `+0x01` (`0x437539`) |
| Dirty fields | `+0x04` counter, `+0x28/+0x30/+0x38/+0x40` rect (four `i64`), `+0x48` valid byte, `+0x4a` subtree byte | Same | §8.1 (`render_dirty_vectors.json` `[U]`) |
| File name / mask name pointers | `+0x4c` / `+0x1f8` | `+0x4c` / `+0x1f8` | `char*` (`malloc(0x105)` buffers, identical offset in both builds) |
| Reference count (`u64`) | `+0x50` | `+0x50` | Incremented by `1` at creation/alias attach (`0x45c854`–`0x45c858`); decremented on `CGEND` (`0x437563`–`0x43756c`) |
| `X` / `Y` (`i64`) | `+0x60` / `+0x68` | `+0x68` / `+0x70` | Game `+8` |
| `w` / `h` (`i32`) | `+0x70` / `+0x74` | `+0x78` / `+0x7c` | Game `+8` (`w`/`h` dwords at `0x45c7fe`/`0x45e9f1`) |
| Live alpha `A` (`u16`, `0x100` = 256) | `+0x78` | `+0x80` | Word store `0x426cd9` / game `0x42679c` |
| Mask-transition progress `T` (`u16`) | `+0x7a` | `+0x82` | Written by `CG` kw `33 T` (`0x420b44` reads `kw_table[0x21]` = kw 33 `T`, `mov word [ebp+0x7a], dx` at `0x420b99`; game `word [ebp+0x82]` at `0x421086`). Constructor default `0x100`. |
| Mask-transition softness `TA` (`u16`, signed read `movsx` at `0x420bb8`) | `+0x7c` | `+0x84` | Written by `CG` kw `35 TA` (`0x420ba6` reads `kw_table[0x23]` = kw 35 `TA`, `mov word [ebp+0x7c], si` at `0x420bcf`; game `word [ebp+0x84]` at `0x4210c2`) |
| `flag7e` transparency flag / `MODE` byte | `+0x7e` / `+0x7f` | `+0x86` / `+0x87` | `u8` bytes (`MODE` kw 36 = `kw_table[0x24]` store `mov byte [ebp+0x7f], dl` at `0x420c06` SDK / `0x4210ff` game) |
| Live `E` byte | `+0x81` | `+0x89` | `u8` (ctor `0x45c7ef`/`0x45e9df`, flush write `0x426ca5`/`0x426765`) |
| Pending E value (`u8`) / pending E flag | `+0x82` / `+0x83` | `+0x8a` / `+0x8b` | Written by `CG` kw 1 `E` (`kw_table[1]` = `0x660ca1`, store `0x4206ec`/`0x4206de` SDK; game `0x420bd3`/`0x420bc5`) |
| Pending A value (`u16`) / pending A flag | `+0x84` / `+0x86` | `+0x8c` / `+0x8e` | Written by `CG` kw 2 `A` via value compound helper `0x4217e0`/`0x421d9c` (`word` store at `0x420749` SDK / `0x420c33` game; flags set at `0x4206fd` SDK / `0x420be4` game) |
| Pixel buffer pointer (BGRA, row stride `w*4` bytes) | `+0x90` | `+0x90` | Same in both builds |
| `REMALLOC` flag | `+0x99` | `+0x99` | `u8`; written only by `CG[REMALLOC]` (`kw_table[0x1c]` = kw 28, store `0x42121f` SDK / `0x42171b` game) |

Window struct fields used by `WINDOW`/`WINDOWINFO`/`CGINFO` (`win+0x0c` client width, `+0x10` client
height, `+0x14` A, `+0x18` E, `+0x1d` caption C-string buffer, `+0x2ac`/`+0x2b0` cursor X/Y, `+0x2b6`/
`+0x2b7`/`+0x2b8` mouse move/click/wheel, `+0x2b9` cursor state byte) are at identical offsets in both
builds (`[S]`: in `WINDOW` handler `0x44e4f0`, `A` keyword `kw = 2` store is `0x44eba0` `mov dword ptr [ecx + 0x14],
edx` and `E` keyword `kw = 3` store is `0x44ebee` `mov byte ptr [ebp + 0x18], al`; §15.9). Engine scene buffers are
CPU memory; the device-to-surface readback call in startup self-test `0x40f00c` (`0x40f05c` calling
device vtable `+0x80`) is the only display self-test path touching it, not normal `CG`/`SAVE`/`CGINFO`.

### 2.3 Variable (`YSVR`) and label (`YSLB`) records `[S]`

Both schemas are fixed binary layouts read directly by engine loaders (`ysv` loader `0x449a58` SDK /
`0x44adac` game; `ysl` loader `0x455260` SDK / `0x457400` region game starting from entry containing
`0x4574ab`):

**`YSVR` (`ysbin/ysv.ybn`):**

- Header: `"YSVR"` (4 B), `version u32` (`474`), `count u16` (`+8` = **2,662**), records start at **`0x0a`** (`0x449a67`
  reads `movzx edx, word [esi+8]`; `0x449a6f add esi, 0xa`). The engine loader hardcodes a fixed **7-byte record
  header** — there is no runtime branch on a "with-flag" layout (`uc_ysv.py` probes two layouts for robustness, but this
  file parses with the 7-byte no-flag layout).

Exact 7-byte header layout read by `0x449a9d`–`0x449b3e` (SDK) and `0x44adf1`–`0x44ae8f` (game), relative to record
start `r`: `+0` `kind u8` (`byte [r]`), `+1` `file_id u16` (`word [r+1]` loaded at `0x449aa3` into `ecx` and compared
with requested `script_id` at `0x449ab3`), `+3` `slot u16` (`word [r+3]` read via `word [edx+2]` with `edx = r+1` at
`0x449ac6`, bounds-checked against `[[0x7e04d0]]` slot limit at `0x449aca` → error `0xdbbe6` (`900070`) when `slot >=
slot_limit`), `+5` `type u8` (`byte [r+5]` at `0x449b23` / `0x449ada`), `+6` `ndims u8` (`byte [r+6]` at `0x449b34` /
`0x449ade`). Record cursor `esi` advances by `4` (`r+3 + 4 = r+7`) past header after `kind`/`file_id` reads
(`0x449b3b`), so `ndims × u32` dimension sizes start at `r+7` (`0x449b4f`–`0x449b67`); numeric/string initializer
payload follows immediately after `4*ndims` dimension bytes (`0x449ae2`–`0x449b0c` computes skip stride for skipped
records: `esi + 4*ndims + 4` plus `8` for types `1`/`2` or `2 + u16_len` for type `3`, `0` extra for type `0` or `>3`).

Loader selection logic (`eax` input parameter to `0x449a58` moved into `edi` at `0x449a5f`):

- When `eax == -1` (`0xffffffff`, boot call at `0x45c3e1`): `cmp ebx, -1; je 0x449c22` → tests `kind == 1` (`cmp ebp,
  1`) and declares those records (`mov ebp, 1` → flag `ebp = 1` means *process this
  declaration*). This declares all **1,192** `kind=1` records (whose `file_id` is `0` in the file and
  ignored in this branch).
- When called per script from script loader (`eax = script_id` at `0x4498b8` → `ebx = script_id`):
  `cmp ebx, ecx` (`script_id == file_id` at `0x449ab3`) and `cmp ebp, 2` (`kind == 2` at `0x449ab7`)
  required to declare; otherwise it skips allocation and only advances `esi` past the record
  (`0x449ada`–`0x449bf9`).
- **`type` field values** (`byte [desc+0]` written from record `type`, `0x449b27`):
  - `1` = integer (`i64` initializer: 8 bytes after dims; `0x449bdd` calls `0x45aeb4` passing two stack
    dwords `[esi]`/`[esi+4]` and fills the whole array's elements with that `i64` value — `0x45af48`
    loop stores the same `ebp:ecx` qword to `[data + index*8]` up to element count, confirming "a
    single scalar initializer fills every array element").
  - `2` = float (`f64` initializer: 8 bytes after dims; `0x449b79` calls `0x45add8`).
  - `3` = string (`u16` byte length followed by payload bytes, `0x449b9c`–`0x449ba5`; payload passed to string evaluator
    slot `[0x7e0678]` SDK / `[0x7e462c]` game at `0x449bb0` and stored via `0x45ac2c`; `uc_task_loop._ysv_init_value`
    `[P]` also unwraps leading `0x4d` quoted-string packets and evaluates dynamic packets through `TagHarness`).
  - `0` (not handled by the `cmp 1 / cmp 2 / cmp 3` chain: falls straight through to `inc edi` at
    `0x449bf9` after advancing `esi` past `4 + 4*ndims` bytes without allocating/initializing values):
    `ysv.ybn` has **474** `type=0` records, all with `kind=1`, `ndims=0`, occupying `slot` values
    **526…999** exactly once each (slots `0..525` have `type` `1`/`2`/`3`, slots `526..999` are the 474
    `type=0` records, `kind=1` slots `1000..1191` are 192 further global declarations with types
    `1/2/3`, and `kind=2` records occupy `slot` range `1192` upward with max `5008`). `kind=3` never
    appears in this file (loader's `kind` checks only test `1` and `2`; `uc_ysv.py` also accepts `kind`
    `1/2/3` and `type` `0/1/2/3` when parsing).

**`YSLB` (`ysbin/ysl.ybn`) `[S]`:**

- Header: `"YSLB"`, `version u32` (`474`), `count u32` (`+8` = **3,222**); then `0x400`-byte block of 256
  `u32` hash-bucket metadata copied to `0x789340` (SDK `0x4552e8`–`0x4552fe`, with entry `[0]` forced to
  `0` at `0x4552fe`) / `0x78b0e0` (game `0x457503`–`0x457516`). Record stream starts at `0x0c + 0x400 = 0x40c` (`lea
  ebp, [edi + 0xc]` at `0x455298` then `0x400` bytes consumed by hash loop).
- Each record on disk (`0x45531a`–`0x45538d`): `{u8 name_len, name bytes (not NUL-terminated on disk), u32 hash, u32 pc,
  u16 script_id, u8 base_if, u8 base_loop}` (length `1 + name_len + 12` bytes).
- In-memory label record allocated by loader is `0x10` bytes (`push 0x10` calloc `0x4552ba`): `+0x00`
  `char*` name (copied `name_len` bytes into `malloc(name_len + 1)`), `+0x04` hash (`0x45535a`), `+0x08`
  target `pc` (`0x455368`), `+0x0c` `script_id` `u16` (`0x455373`), `+0x0e` `base_if` `u8` (`0x45537f`),
  `+0x0f` `base_loop` `u8` (`0x45538a`). The `count` pointers to these records are stored in an array at `[0x7e073c]`
  (SDK) / `[0x7e46f0]` (game), indexed sequentially `0..count-1` (`0x455329`–`0x455332` writes `ptr_array[i]` with `i =
  0..count-1`). Label lookup `0x4499c4` (SDK) / `0x44ad18` (game) hashes the target name via `0x454c84`, uses top byte
  `hash >> 24` to index the 256-entry `u32` metadata array (`0x789340` SDK / `0x78b0e0` game — holds per-bucket start
  offsets from the YSLB header, with entry `0` set to `0` by the loader) as lower bound and `[0x7e0738]` (SDK) /
  `[0x7e46ec]` (game) (`count`) as upper bound, scanning sequentially and comparing `record->hash` and
  `strcmp(record->name, target)`.
