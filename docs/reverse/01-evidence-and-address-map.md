# Evidence Discipline, Binary Artifacts, and Address Map (Volume 01)

Evidence grades `[S]`/`[U]`/`[C]`/`[M]`/`[P]`, binary SHA-256 fingerprints, and the SDK ↔ game global/function
address map.

← Previous: start of reference  
[Index](../RE-EUPHORIA.md) · Next: [02 — Data Structures & Containers](02-data-structures-and-containers.md) →

## Contents

- [§0 Scope, evidence grades, and binaries](#0-scope-evidence-grades-and-binaries-s)
- [§0.1 Evidence grades and discipline](#01-evidence-grades-and-discipline)
- [§0.2 Binary and schema artifacts](#02-binary-and-schema-artifacts-s)
- [§1 Address map (SDK ↔ game)](#1-address-map-sdk--game-s)
- [§1.1 VM, decoder, and task globals](#11-vm-decoder-and-task-globals-s)
- [§1.2 Graphics, text, save, and worker globals/functions](#12-graphics-text-save-and-worker-globalsfunctions-s)

## 0. Scope, evidence grades, and binaries [S]

### 0.1 Evidence grades and discipline

Every engine-behavior claim in this reference is graded by the strongest evidence that actually
verifies it; no claim is upgraded without the corresponding run or disassembly. Port-side Rust
behavior and manual intent are never merged into engine grades.

| Grade | Meaning | Proof required in this reference |
| --- | --- | --- |
| **[S]** Static | Proven in disassembly / PE layout / schema or script binary parser (instruction addresses given). | Verified against `yu-ris.exe` and/or `euphoriaHD.exe` machine code or `.data` constants; where only one build is named, the claim applies to that build unless instruction/struct pairing is given. |
| **[U]** Unicorn | Real engine machine code executed under Unicorn and resulting state, pixels, or errors recorded. | Recorded in `reverse/evidence/*.json` or reproduced read-only by scripts in `reverse/scripts/` that never write to `reverse/evidence/` on default runs (`run_scriptpos_ctx_replay.py`, `run_mm3_initial_replay.py`; see [`21-reproduction-setup-and-evidence.md`](21-reproduction-setup-and-evidence.md#174-verifying-the-documentation-against-the-engine)). Marked **both builds** only when a game run (`*_game.json` or diff report) backs it; SDK-only vectors are labeled **SDK**. |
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
[`RE-EUPHORIA.md`](21-reproduction-setup-and-evidence.md#176-what-runs-in-pre-commit-and-public-ci). CPU composition is
pixel-exact under Unicorn against the matching build's kernel model; GPU differences are explicit
port contracts documented under `[P]` in the relevant sections of this reference.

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
implementation (`[U]` Wine sub-run; see [`§17.8`](22-wine-cross-oracle.md#178-wine-in-docker-w1-w2-real-dialogboxparama-and-image-audit-s-u)).

**Reproducible mutation audit.** Byte-level mutants are produced only at instruction boundaries decoded
by `capstone` from verified function entry points and executed against both the pre-augmentation
(`baseline`) probe suite and the augmented (`augmented`) suite in fresh Unicorn instances. Class counts
(`killed_assertion`, `killed_crash`, `killed_loop_bound`, `killed_env`, `survived`) are kept separate so
that crashes and timeouts cannot inflate assertion kill rate; full rules and baseline-to-augmented
numbers are summarized in
[`§17.9`](23-smt-mutation-and-verification-bounds.md#179-smt-proofs-mutation-audit-independent-oracle-coverage-and-binding-audits-s-u).

### 0.2 Binary and schema artifacts [S]

Dates below are PE header TimeDateStamp fields converted to UTC: `yu-ris.exe` = `1346601454`
(`2012-09-02 15:57:34 UTC`); `euphoriaHD.exe` = `1395106985` (`2014-03-18 01:43:05 UTC`).

| Artifact | File | Full SHA-256 | Date (UTC) | Notes `[S]` |
| --- | --- | --- | --- | --- |
| SDK engine (2012) | `システム/yu-ris.exe` | `828bdccc53981608c8c65181ed01af3e0b811db03c328c73ff384eedfd9262ad` | 2012-09-02 15:57:34 | `.text` `0x401000..0x56d000` (`Misc_VirtualSize 0x16bf1f`); static handler table `0x788ba0` (103 slots, `0..102`); supplied externally and located via `paths.py` (see [`21-reproduction-setup-and-evidence.md`](21-reproduction-setup-and-evidence.md#172-providing-the-two-executables)) |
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

← Previous: start of reference  
[Index](../RE-EUPHORIA.md) · Next: [02 — Data Structures & Containers](02-data-structures-and-containers.md) →
