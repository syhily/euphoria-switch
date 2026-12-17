# YU-RIS 0.474 Engine Internals — Reverse-Engineering Reference for the Switch Port

Static reverse engineering of the two YU-RIS 0.474 builds that matter for _euphoria HD Remaster_,
written for the 2.0 CG pipeline and the AOT compiler. Every statement carries an evidence grade:

| Grade | Meaning |
|---|---|
| **[S]** Static proof | visible in the disassembly / decompilation of the binary (address given) |
| **[U]** Unicorn | the real engine code was executed under Unicorn and the state before/after was recorded |
| **[C]** Corpus | observed in the compiled Euphoria scripts (script + pc given) |
| **[M]** Manual | taken from the SDK HTML manual (Japanese), included where it clarifies intent |
| **[?]** Uncovered | not determined in this pass; listed in §15 |

Port decision: this document is the semantic baseline for the Switch 2.0.0 port. Windows runtime,
micro-script, screenshot, and GDI differential verification are excluded from the pure-Unicorn
validation plan. Approved external Windows/Wine reference frames and manually approved screenshot
anchors are separate supplementary evidence governed by the provenance, storage, approval, and
tolerance rules of `RE-GOAL.md` Phase Ⅳ extension; they do not replace Unicorn vectors, static
evidence, or fixed game replays. Remaining `[?]` items only block release when the Euphoria corpus
uses them.

## 0. Binaries, versions, hashes

| Build / artifact | File | Full SHA-256 | Timestamp | Notes |
|---|---|---|---|---|
| SDK engine (2012) | `システム/yu-ris.exe` | `828bdccc53981608c8c65181ed01af3e0b811db03c328c73ff384eedfd9262ad` | 2012-09-02 | `.text` 0x401000+0x16bf1f; 103 commands |
| Game engine (2014) | `game/euphoriaHD.exe` | `e77a11486b6d94a42f9d7d39fd768b4e763f163b977d3eaed94cf9e13217f995` | 2014-03-17 | `.text` 0x401000+0x16e34f (+9.2 KB), `.rdata` 0x170000; 104 commands; no game-specific strings |
| SDK command defs | `システム/system/YSCom/YSCom.ycd` (YSCD v474) | `ba66d7ecd298782710ab45b00cdd10d3ae6b3c2ac3ad8b0661dfb6ad6f520e96` | 2012-09-02 | 103 commands, 526 system variables |
| Game command table | `game` VFS → `ysbin/ysc.ybn` (YSCM v474, 9 476 B) | `522bbe2ba884dcd030456fb4e01c779cf31b8611f52e8f056aa78b7efb644834` | 2014 | 104 commands; adds SYSTEMINFO at 77 |
| Game script list | `ysbin/yst_list.ybn` (YSTL v474) | `4812cbdeaa586dc28714a5a59c9c1f31add61c16bbde68b10f6ea4a0490583d8` | 2014 | 594 source paths, `yst_list[i]` ↔ `yst{i:05d}.ybn` |

Both are 32-bit MSVC PE, D3D9 renderer (only `Direct3DCreate9` imported statically, everything else
through COM vtables), GDI `TextOutA` on a 1-bpp DIB for glyphs, zlib for saves. Addresses in this
document are **SDK first, game build in brackets**; see §1 for the full table. Where the two builds
differ, the game build is authoritative for Euphoria.

Game data: `ysc.ybn` (YSCM v474, 104 commands), scripts XOR-encrypted with key `78 1B 73 30`
(see `docs/DECRYPT.md` §8), `yst_list.ybn` maps `ystNNNNN.ybn` → source path (index = file number).

## 1. Address map SDK ↔ game build [S]

| Object | SDK | Game | Note |
|---|---|---|---|
| Task context pointer | `[0x7e04c4]` | `[0x7e4474]` | `struct ctx`, §2 |
| Script table | `[0x7e04d4]`, current pc `[0x7e04d8]` | `[0x7e4484]`-ish | |
| Main VM loop | `0x404208` (dispatch `0x40436c/0x4043e4`) | `0x4042b8` (reads `ctx+0x8014` at `0x404416`, `derived.main_loop_pc_read`) | |
| Command table B (runtime built) | `0x788ba0`, init `0x454628` | `0x78a940`, init `0x456006` (bases and writers derived: the cluster of `mov [slot], imm32` stores whose immediates announce their slot's command id, `sdk_game_address_check.json` `handler_table`) | 1-based cmd ids, §3 |
| Main frame tick | `0x403f2c` | `0x403fdc` | VM → E/A flush → CPU compose → pace → present → dirty clear, §8.2 |
| CPU scene compositor / window gate | `0x421911` / `0x408618` | `0x421ecd` / `0x408968` | recursive BGRA buffer compositor (`0x41cf04..0x41cb9c` workers), §8.2 |
| CPU compositor blend tables (4 × mode × alpha) | `0x787560..0x787740`, init `0x453650` | `0x789300..0x7894e0`, init `0x454f2c` | region `0x4147xx`; dispatched by jobs `0x65..0x68` [S, U] |
| Z-sorted insert / Z-update reinsert | `0x457c44` / `0x429ecc` | `0x459df4` / `0x429954` | strict `<` ascending Z; unlink + tail reinsertion on `CG[Z]` |
| D3D device & sampler setup | `0x4599f8` | `0x45ba18` (byte-identical, 1 990 bytes; generator-paired) | `SetFVF`, `SetRenderState`, `SetSamplerState` (`LINEAR/LINEAR/POINT/CLAMP`) |
| Arg decoder | `0x41ff2c/0x41ff31` | `0x420415` | §4 |
| Keyword presence table | `0x660ca0[kw]` | `0x662a40[kw]` | |
| Arg value (int64) / string tables | `0x660280[i*8]` / `0x660b00[i*4]` | `0x662020[i*8]` / `0x6628a0[i*4]` | |
| Dirty rect propagate | `0x408320` | `0x408670` | §8 |
| Mark node + ancestors dirty | `0x426b68` | — | |
| Image object ctor (0x600 B) | `0x45c7d4` (alloc via `0x403230`) | `0x45e9c4` (zeroed alloc `0x4032d4`, `derived.new_layer_alloc`) | |
| CG layer creation helper (allocs 0x38 node + 0x600 image) | `0x433699` | `0x433171` | |
| Root layer creation (engine init: 0x38 node + 0x600 image) | `0x458f38` (new-layer calls `0x458f44` / `0x458f53`) | `0x45af58` (`0x45af64` / `0x45af73`; `derived.root_layer_new_call`) | |
| Layer lookup by path | `0x422b61` | `0x423145` | (the E-flag setter is `0x421d1c`) |
| Image load (`FILE=`) | `0x42306c` | `0x423650` | decoders inside |
| CG / CGACT / CGEND / CGINFO | `0x42041c` / `0x426fd4` / `0x437400` / `0x437600` | `0x420900` / `0x426a20` / `0x436f14` / `0x437114` | |
| CGEND release (refcount) | `0x4374f8` | `0x43700c` | |
| Image-op dispatcher | `0x429f19` | `0x4299a1` | §7.2 |
| SIZE family (SIZE..SIZE5) | `0x430838` | `0x430308` | §7.3 |
| MERGE / MERGE2 | `0x435ac4` / `0x43605c` | kernels `0x402668`/`0x402598`/`0x4024c8`/`0x4023c4` | handlers not needed; kernels §7.5 |
| TRANSITION / TRANSITION2 | `0x436228` / `0x4363f4` | — | §7.6 |
| RECTPAINT kernel | `0x42ba64` | — | |
| Text engine step / per-char loop | `0x404598` / `0x4047b0` | `0x404648` / `0x404860` (through the scheduler's rerun call site, `derived.text_step_entry`); page-break clear setup `0x404828 → 0x4048d8`, zerofill call `0x40483a → 0x4048ea` | §5 |
| Glyph rasteriser / blitter | `0x43d4c8` / `0x405544`→`0x405d88` | — | |
| SAVE handler / thumbnail writer | `0x444da8` / `0x445b34` | `0x445ccc` / `0x446a6c` | §9 |
| WAIT | `0x44e460` | `0x44f784` | |
| WORD / RETURNCODE (line end) | `0x450780` / `0x444cd0` | `0x451af8` / `0x445bf4` | |
| SYSTEMINFO (game only, cmd 77) | — | `0x449594` | §5.4 |
| Keyword range kinds (jump table / min / max) | `0x56d7bc` / `0x5965a0` / `0x596600` | same tables | decoder range validation, §4.1 |

Game-build addresses in this table come from the generators:
`reverse/scripts/map_sdk_to_game.py` pairs functions whose bytes match with relocation targets
wildcarded (`evidence/sdk_game_map.json`), `reverse/scripts/map_normalized.py` pairs the rest by
normalized disassembly shape — mnemonic and operand kinds with every absolute address and every
call/jump target wildcarded, struct displacements recorded as operand pairs (`evidence/
sdk_game_map_normalized.json`, 43 pairs including the compositor `0x421911 → 0x421ecd`, the blend
table init `0x453650 → 0x454f2c`, the dirty tree `0x408320 → 0x408670`, the E/A flush
`0x426c74 → 0x426734`, the Z insert `0x457c44 → 0x459df4`, the scheduler `0x404208 → 0x4042b8`
and the four compositor workers). `reverse/scripts/check_game_addresses.py` asserts every address
of the game harness table `uc_cgact_game.G` against those maps (`evidence/sdk_game_address_check.json`:
28/28 code, 4/4 kernels, 7/7 workers, 38/38 data pairs — the float evaluator `0x41d940`, whose 2014
body changed, through the game's own startup table, and the three keyword-table pointers through the
decoder's own operand pairs; nothing unpaired). Both generators pair
operands only for instructions whose normalized shapes agree (`diverges_after` / `prefix` mark where
a pairing stops), so a function whose 2014 body grew never yields positional drift; the byte matcher
wildcards `call` targets like jumps (a group-membership test that never matched calls had left 154 of
166 functions on a 48-byte prefix with index-paired operands — fixed 2026-12-16, after which the byte
map pairs 22 bodies and 56 prefixes and the union holds no data↔code pair). `game_map.operand_pairs`
extends this to a handler whose body diverges in the middle (the `WINDOW` handler): call sites pair in
order and, inside each segment, instructions pair from both ends while the shapes agree; import slots
pair only by imported name.
| LET operator functions (int / float) | `0x7e09f8[op]` / `0x7e0a1c[op]` (init `0x45ab74`) | `0x7e49b0[op]` / `0x7e49d4[op]`, operators `0x41fca4..0x420350` (the game's own initialiser, `game_map.startup_op_table`; identical operator semantics, `p0_flow_let_ops_vectors_game.json`) | §15.3a |
| CG property compound apply | `0x426f14` | — | §7.1 |

Blend kernel tables (both builds): `T1[d][s] = floor(d*s/255)` at `0x60e880` (kernel index
`0x60ea7e + d*1024 + s*2`), `T2[a][s] = floor(256*s/a)` (0 for a=0) at `0x767460`; generated at start-up
by `0x453650` and the loop at `0x458cd5–0x458d4e` [S, U].

## 2. Data structures [S]

### 2.1 Task context (`ctx`, one per script task; offsets valid for both builds unless noted)

| Offset | Type | Meaning |
|---|---|---|
| `+0x09` | u8 | task blocked on text output (set by RETURNCODE, cleared when the line finished) |
| `+0x0a` | u8 | IF nesting depth (max 64) |
| `+0x0b[d]` | u8 | loop-depth snapshot taken when IF #d was entered |
| `+0x48+4(d+1)` | u32 | pc of IF #d (`0x4c + d*4`) |
| `+0x148+4(d+1)` | u32 | ENDIF pc of IF #d (`0x14c + d*4`) |
| `+0x24d` | u8 | GOSUB frame depth (max 64) |
| `+0x24e[d]`, `+0x28e[d]` | u8 | IF / loop depth at GOSUB call #d |
| `+0x2d0[d]`, `+0x3d0[d]`(u16), `+0x450[d]` | u32/u16/u32 | return pc, return script, source line of call #d |
| `+0x550` | u8 | LOOP nesting depth (max 64) |
| `+0x551[k]` | u8 | IF-depth snapshot when LOOP #k was entered |
| `+0x594+4k`, `+0x694+4k` | u32 | body pc (LOOP pc+1) and exit pc (LOOPEND) of loop #k |
| `+0x798+8k`, `+0x998+8k` | i64 | iteration counter (starts at 1) and limit (-1 = infinite) of loop #k |
| `+0xba0+88d+8s`, `+0x21a0+88d+8s`, `+0x37a0+44d+4s`, `+0x7a7c+11d+s` | i64 / f64 / char* / u8 | GOSUB frame d (1-based), argument slot s (1…10): PINT/PFLT/PSTR and per-slot type flag |
| `+0x42a0+88(d−1)+8s`, `+0x58a0+88(d−1)+8s`, `+0x6ea0+44(d−1)+4s`, `+0x7d3c+11(d−1)+s` | same | RETURN at depth d writes caller receive slot s: RINT/RFLT/RSTR and type flag |
| `+0x7ffc`, `+0x8000` | u32 | current text line serial (from RETURNCODE arg) and its data pointer |
| `+0x8008`, `+0x800c` | u32 | WAIT frame counter, WAIT deadline (`timeGetTime + TIME`) |
| `+0x8010` | u32 | pc |
| `+0x8014`, `+0x8018`, `+0x801c`, `+0x8020`, `+0x8024`, `+0x8028`(u16) | ptr/u16 | handler table group, argc[pc], args[pc], label table, line-number table, current script |

### 2.2 Layer node and image object

```
layer +0x0c  next sibling      +0x10 parent        +0x14 name (char*)
layer +0x1c  name hash         +0x34 -> image object (refcounted)

image object (0x600 bytes, zero-initialised by ctor):
  +0x00 / +0x01   flags: "selected", "is current TEXT layer"
  +0x04..+0x48    dirty rectangle (x0,y0,x1,y1 as i64 pairs, +0x48 valid flag, +0x04 counter, +0x4a subtree-dirty)
  +0x4c, +0x1f8   char[0x105] file name, mask file name
  +0x50 (u64)     reference count
  SDK: +0x60 x, +0x68 y, +0x70 w, +0x74 h, +0x78 layer alpha (u16, 0x100 = opaque), +0x7a second alpha,
       +0x7e "may contain transparency" flag, +0x90 pixel buffer (BGRA, pitch = w*4), +0x99 "virtual resize" flag
  Game: every field from w onward lies 8 bytes higher — x/y +0x68/+0x70, w/h +0x78/+0x7c, alpha +0x80,
        second alpha +0x82, transparency flag +0x86, mode +0x87, E +0x89; buffer +0x90 and +0x99 unchanged
        (paired field accesses of the dispatcher, CGACT, MERGE and SIZE handlers, §15.1b; the game
        harness in uc_cgact_game.py runs on exactly these offsets)
```

The buffer is `malloc`/`HeapAlloc` memory; nothing in the engine reads pixels from D3D surfaces
(the only `GetRenderTargetData` sites are the start-up display self-test `0x40f018` and D3DX helpers).

## 3. Script numbering and dispatch [S]

- Command ids are **1-based positions in the project's `ysc.ybn`** (alphabetical). The engine holds
  no names: the compiler emits the id, the engine dispatches through a table built at start-up by a
  static sequence of `movl $handler, table+4*id` (`0x454628` SDK / `0x456006` game).
- Two tables exist: SDK 103 commands and Euphoria 104 commands (full 104-command table in §3.1). Euphoria inserts `SYSTEMINFO` at
  id 77, so every command after `SYSTEM` is **+1** versus the SDK (`TASK`=78, `TEXT`=81, `WAIT`=87,
  `WORD`=91, `RETURNCODE`=64 unchanged). All graphics/save/text/flow handlers listed in §1 were
  re-derived from the game build; the CG/CGACT/CGEND/CGINFO/SAVE ids coincide in both tables.
- NULL slots are compile-time-only commands: `G_FLT G_INT G_STR G_VAR MACRO S_VAR` (both) plus
  `_IFDEF _IFNDEF _IFEND SYSTEMMODE COMPILEMODE RELEASEMODE PROJECTFOLDER` (game). `0x4905c0` (SDK)
  / `0x445bf0` (game) is the generic no-op (`xor eax,eax; ret`) used for DEBUGLIST, LABEL, PREP,
  RETURNBREAK, S_* and similar.
- The runtime handler table is **pre-bound per instruction at load time**: each loaded script carries
  `handler[pc]` (`+0x04`), `argc[pc]` (`+0x08`), `args[pc]` (`+0x0c`), label/line tables (`+0x10/+0x14`);
  `GO`/`GOSUB` copy them into `ctx+0x8014..0x8024`. The main loop is `handler_variant = *(ctx+0x8014)[sel];
  pc = ctx+0x8010; call handler_variant[pc]` with `sel = [0x596700] | ([0x7e0288]==0)` — a debug-hook
  variant selector. **There is no opcode decoding at run time.** This is the same shape as the
  "pre-bound runtime handlers" layer in the AOT pipeline.

## 4. Argument decoding [S]

Every handler starts with `FUN_0041ff31(cmd_id)` (`0x420415` in the game):

```
memset(kw_table, 0, 100)                       ; kw_table = 0x660ca0 SDK / 0x662a40 game
argc = argc[pc]; p = args[pc]                  ; 12-byte records in file: {kw u8, ?, type u8, ?, len u32, off u32}
for i in 1..argc:                              ; in-memory record: {type @+2, data @+4, expr @+8, else_pc @+0x10, endif_pc @+0x1c, …}
    kw_table[rec.kw] = i ; type[i] = rec[+2] ; data[i] = rec[+4] ; expr[i] = rec[+8]
```

Handlers read `kw_table[kw]` (0 = absent) and values from the int64 table (`0x660280[i*8]`) or the
string-pointer table (`0x660b00[i*4]`). Expressions are evaluated by a type-dispatched evaluator
(`*(0x7e0630 + type*4)(expr_table + expr_off, data)`), result in `edx:eax` (int64) or `st0` (float).
The decoder also stores, per record `i`: the keyword index at `0x65fa60[i]`, the record type at
`0x65fc00[i]`, the operator byte (`rec[+3]`) at `0x6600e0[i]`, the expression offset at
`0x65ff40[i]` and the lvalue registers (`0x6605a0[i]`, `0x660740[i]`, `0x6608e0[i]`).

### 4.1 Typed conversion and keyword range validation in the decoder [S, U]

The second byte of every keyword definition in `ysc.ybn` is a **range kind** (the port's
`ParamDecl.kind`). For each integer keyword the decoder evaluates the expression through
`*(0x7e0630 + type*4)` and, *before the handler runs*, checks the resulting int64 against that kind
through the jump table `0x56d7bc`:

| Kind | Check | Error | Runtime range (tables read after the real startup init) |
|---|---|---|---|
| 1 | `value >= min[1]` | `0x18a92` | `>= 0` (`WAIT FRAME/TIME`, `VARACT PUSH/POP`, `SOUND FADE/LOOP`, `IFBREAK/IFCONTINUE/LOOPBREAK/LOOPCONTINUE LV`, `FONTINFO NO`, …) |
| 2 | `value >= min[2]` | `0x18a92` | `>= 1` (`Z` of `CG`/`CGACT`/`MENU`/`TASK`, `MOVIE SX/SY`, `VARACT POS/LENGTH/DIMSIZE`, `FONT NO`, `ERRORINFO NO`) |
| 3–23 | `min[kind] <= value <= max[kind]` | `0x18a88` | 3: 0..1 (`E`, flags) · 4: 0..2 (`MINIMIZE`) · 5: 0..3 (`WINDOW Z`, `CLOSEMODE`, `ROTATION`, `FQU`) · 6: 1..3 (`DEFBUTTON`) · 7: 0..4 (`SIZE4`, `ICON`, `ONMOUSE*`, `TRIM`, `CGCASH`) · 8: 0..8 (`GRADATION`) · 9: 1..8 (`PREP SERIAL_*`) · 10: 0..15 (`MIPMAP`) · 11: 0..18 (`MODE`) · 12: 0..256 (`A`, `T`, `TA`, `INPUTLIMIT`, `VOLUME`, `CURSOR`, `F`, `FSD`) · 13: 1..256 (`FONT SX/SY`, `FPS SET`) · 14: 0..512 (`PAN/PITCH/SPEED`) · 15: 0..1024 (`TEXT CLICKBUTTON*`) · 16: 1..1024 (`LOAD/SAVE DNO`) · 17: 128..1024 · 18: 0..2048 (`TEXT WAIT`) · 19: 1..2048 · 20: 0..8192 (`CG SX/SY`) · 21: 1..8192 (`TSX/TSY`) · 22: 16..8192 (`SYSTEM SY`) · 23: 128..8192 (`SYSTEM SX`) |
| 24 | `value + 1 <= 0x1000000` (signed, so negative values pass) | `0x18a9c` | `FONT COLOR2` |
| 25 | `value <= 0xFFFFFF` | `0x18aa6` | `FONT COLOR` |
| 26 | `value <= main window client width - 1` (`[win+0x0c] - 1`) | `0x18a88` | `MOUSE X` |
| 27 | `value <= main window client height - 1` (`[win+0x10] - 1`) | `0x18a88` | `MOUSE Y` |
| 28 | `0 <= value <= 3` | negative `0x18b64`, `>= 4` `0x18b5a` | `WINDOW/WINDOWEND/WINDOWINFO NO` |

A failing keyword makes the decoder report the engine error (`0x45cb10`) and return −1: **the whole
command is skipped**, including its valid keywords (`CG[ID=A X=78 A=999]` leaves X unchanged and
raises `0x18a88`). Unchecked keywords (`CG X/Y`, `SET`, coordinates, …) accept any int64.

**Float-typed integer keywords** (`CG[X=@fx]`, `Z`, `A`, `T`; 53 `CG` and 31 `CGACT` corpus sites,
e.g. the rain/snow positions in `es_oprain.yst`/`es_opsnow.yst` and `SPLN`/`CM100` in
`es_sprite.yst`): the type-2 record selects evaluator `0x41d8c0`, which converts the double with the
x87 rule of §15.3a — toward zero, `i64::MIN` when not representable — *then* the range check and the
handler see the integer. `CG[X=<28.7>]` stores 28, `CG[X=<-28.7>]` −28, `CG[X=<-0.999>]` 0,
`CG[A=<256.9>]` pending 256, `CG[Z=<10.5>]` passes kind 2.

Under Unicorn (`reverse/scripts/run_p0_arg_ranges.py`, evidence `p0_arg_range_vectors.json`, 2/2):
`WAIT FRAME=-1 → 0x18a92`; `DIALOG DEFBUTTON` 0/4, `ICON` 5, `INPUTLIMIT` 257 → `0x18a88`; `SOUND
VOLUME` 257/−1, `PAN` 513/−1 → `0x18a88`; `VARACT PUSH/POP` −1, `POS` 0, `DIMSIZE` 0 → `0x18a92`;
`FPS SET` 0/257 → `0x18a88`; `FONT SX` 0/257, `SY` 300 → `0x18a88`; `FONT COLOR` 16777216 →
`0x18aa6`, `FONT COLOR2` 16777216 → `0x18a9c`; `LOAD/SAVE DNO` 0/1025 → `0x18a88`; `MOUSE X` 1024
and `Y` 768 in a 1024×768 window (and −1) → `0x18a88`; `WINDOW NO` 4 → `0x18b5a`, −1 → `0x18b64`
(`NO=3` passes the decoder and the `WINDOW` post-processor then reports `0x18bc8` because the test
window has no `CAPTION`). Every other kind is read from the `0x56d7bc` jump table and the
`min`/`max` arrays after the real startup init (static).

`reverse/evidence/p3_decoder_table_vectors.json` (`run_p3_decoder_table.py`) closes the rest: the
decoder itself (`eax` = command number) runs over the real `ysc.ybn` for all 104 commands with no
arguments and with every keyword (string keywords as `0x4d` literal packets, integers as `0x4c`
push packets, `flag & 2` var-reference keywords omitted): return 0, no error, the slots hold the
inputs. For the 70 commands Euphoria uses (`corpus_coverage_audit.json`) every range-checked keyword
the corpus uses — 195 keywords, 360 cases — rejects the value one step below / above its runtime
range with the kind's code (the jump table `0x56d7bc` and the `min`/`max` arrays `0x5965a0` /
`0x596600` read after the startup init; kinds 25 and 28 also reject a negative value, kinds 24 and
26/27 are bounded above only) and returns −1. The decoder assigns argument slots in record order
(`arg_str + 0x1a0 + kw` holds the 1-based slot, 0 when absent; `arg_int[slot * 8]`, `arg_str[slot * 4]`).
Game build (`p3_decoder_table_vectors_game.json`, `--game`, decoder `0x420415`, jump table `0x5707bc`):
every command identical; the jump-table addresses are the one differing leaf.

The port does not enforce these ranges: a value outside its kind never occurs in correct play (the
original would stop with an engine error), so the port keeps executing the command. It does apply
the conversion: `yu-gfx::int_arg`, the fast `CG` path, the general `apply_layer_params` path (every
numeric keyword goes through `kw_int`) and every script-visible float-to-int conversion in `yu-rt`
use the x87 rule
(`float_typed_integer_keywords_truncate_toward_zero` replays `cg.float_args` through both paths).

## 5. Main loop, WAIT and the text engine [S, U]

- Each visit of a task: `if ctx->0x8008 (frames) != 0 then --` it; `if ctx->0x800c (deadline) != 0`
  compare with `timeGetTime` and clear when passed; run commands only if both are zero. `WAIT[FRAME=n]`
  sets the counter (`n = 0` means no wait), `WAIT[TIME=t]` sets `now + t` (handler `0x44e460`).
  The handler returns -1 (yield this tick) only when a non-zero `FRAME` (low 32 bits of the value →
  `ctx+0x8008`) or a non-zero `TIME` is given, and `FRAME` wins over `TIME`; `WAIT[FRAME=0]`,
  `WAIT[TIME=0]` and a bare `WAIT` return 0 and the task continues in the same tick
  (`p0_arg_range_vectors.json` `commands.WAIT FRAME=0/3/2147483647`; the port's `op_wait` follows
  `wait_outcome`). Corpus: 132 `FRAME` and 18 `TIME` sites, no bare `WAIT`.
- Every 1024 commands the loop calls `GetCursorPos` and sets `[0x5b3618] |= 1/2` when the pointer
  touches the top-left / bottom-right screen edge (edge-skip). It does **not** pump frames; the
  official engine stalls on script bursts exactly like the port does.
- **Text output.** `WORD` (cmd 91, `0x450780`) appends its string to the current text page
  (per-char tables: code `'1'`/`'2'`, x-advance, style bytes, line position) and returns 0 — no yield.
  `RETURNCODE` (cmd 64, `0x444cd0`/`0x445bf4`) is the **line terminator** the compiler emits after each
  dialogue line: stores the line serial (`rec[+0]` → `ctx+0x7ffc`), appends `'C'` (click wait) if the
  text style has `+0x10`, `'R'`/`'r'` (newline + line position) if `+0x08`, `'P'` (page break) if
  `+0x0c`, always `'E'`, sets `ctx+9 = 1` and yields. The per-frame text step (`0x404598`→`0x4047b0`)
  walks the code stream with a 7-entry jump table (`0x56d37c`, codes `0x31..0x72`):
  `'1'`/`'2'` draw one half-/full-width glyph (`0x405544`), `'C'` waits for click, `'R'/'r'` newline,
  `'P'/'p'` **page break = `memset(img->0x90, 0, w*4*h)`** (SDK `0x404828`, game `0x4048d8`), `'E'` end.
  Any other byte is a fatal error (0xdbbaa).
- `TEXT[ID=…]` (cmd 81, `0x44b1b4`) only selects the text layer (`ctx_text = layer; img->flag1 = 1`),
  clears the flag on the previous one and seeds `'R'/'r'`; it **never clears pixels**. Text therefore
  accumulates across TEXT commands until a `\[p]` wipes the whole layer. There is no "base image"
  retention anywhere: the text layer is a transparent overlay and the window frame lives in other layers.
- Page full: the per-char pre-pass (`0x404afc`) returns -1 when `y + 2 + line_height > h`; drawing
  simply stops (position not advanced) until the script emits a page break. No automatic clear.

Command/state Unicorn vectors executed the real `0x4047b0` and `0x404afc` with a synthetic text context
(`reverse/scripts/run_text_vectors.py`):

| Scenario | Observed state transition |
|---|---|
| `P,E` on a 4×4 layer initially `(9,8,7,6)` | all 16 pixels became `(0,0,0,0)`; x=y=0; code index 0→2; dirty helper called |
| `C,E` | code index stayed 0; `text+0x35=1`; all pixels unchanged |
| `R,E` with line pitch 6 | x→0, y→6, code index 0→2 |
| full-page pre-pass, y=8, h=10, next line height 6 | returned −1; character pointer reset to `text+0x60` base; pixels unchanged; no automatic page clear |

- `SYSTEMINFO` (cmd 77, `0x449594`, game only): `SCRIPTNUM` → current script number (`[0x7e44a0]`),
  `TEXTNUM NO=n` → text count of script n (`[0x7e4584][n-1]`), `SCRIPTFILE NO=n` → file name
  (`[0x7e4580][n-1]`), result into `LET`. Used 5× by `es_text.yst` (L3606–L3940) for the read-text
  (KIDOKU) tracker. It is a generic query, not a game-specific escape hatch; the game exe contains no
  game-specific strings at all (string sets of both exes are identical apart from five extra entries).

## 6. Control flow [S, U]

IF / LOOP stacks live in `ctx` (§2.1). Limits: 64 levels each, 64 GOSUB frames (error 0x18ce0 on
overflow); a level argument `< 1` on IFBREAK/IFCONTINUE/LOOPBREAK/LOOPCONTINUE is a silent no-op.

| Command | Behaviour |
|---|---|
| `IF` (`0x43e7c0`) | push `{pc, loop_depth snapshot, endif_pc}`; evaluate condition; **false → pc = else_pc if non-zero else endif_pc**; true → fall through. |
| `IFEND` | pop IF level (`if_pc[d] = 0`). No depth-0 guard: the real handler dereferences the empty slot and faults. |
| `ELSE` (cmd 11, `0x439418`) | argc 0 → no-op (fall into the branch). Otherwise evaluate window 0: **false → pc = next-else target (`rec+0x10`) if non-zero, else the ENDIF pc of the current IF**; true → fall through. Does not pop. |
| `IFBLEND` (cmd 31, `0x43e880`) | pc = ENDIF pc of the current IF (`0x148+4*depth`). Does not pop; the `IFEND` there pops. IF depth 0 → error `0x18bb4`. |
| `IFBREAK[n]` (`0x43e8c0`) | `d = depth - n + 1` (0 → error `0x18bb4`); set depth = d; pc = endif_pc[d-1]; **loop depth = the target IF's entry snapshot** (counter only; frames are not walked). **Pops n IF levels at once.** |
| `IFCONTINUE[n]` (`0x43e948`) | same, but pc = if_pc[d-1] (re-evaluate the IF), loop depth = snapshot, then depth = d-1. |
| `LOOP[SET=count]` (`0x440384`) | push loop k: body pc = pc+1, IF-depth snapshot, counter = 1, limit = count (omitted SET = -1 = infinite). **count == 0 → skip the body**: jump straight to the LOOPEND pc (which then pops). |
| `LOOPEND` (`0x440620`) | `limit == -1` → continue; `counter >= limit` → pop (depth--, counter/limit/body_pc cleared, pc unchanged, IF depth **not** touched); else counter++, pc = body pc, **IF depth = the loop's entry snapshot** (`ctx[0x551+k]` → `ctx+0x0a`). |
| `LOOPBREAK[n]` (`0x4404d8`) | jump to the LOOPEND of the n-th outer loop, restore its IF-depth snapshot, clear its counter and limit (so the following LOOPEND pops). |
| `LOOPCONTINUE[n]` | jump to that LOOPEND without touching counter/limit. |
| `GO[label]` (`0x43dc28`) | label record (built at load: pc, script, IF depth, loop depth **at the label**) → pc = rec.pc; **IF/loop depth = label depths (+ GOSUB-frame base when inside a subroutine)**; switch script if needed. Stacks are not unwound — only the depth counters are reset. |
| `GOSUB(label, PINT… PSTR…)` (`0x43ddc8`) | push frame: return pc/script/line, IF and loop depth; evaluate the up-to-10 int/float/string arguments into the frame; jump. Depths are **not** reset. |
| `RETURN(RINT… RSTR…)` (`0x444948`) | no GOSUB frame → `ctx+8` set: error dialog; otherwise the task is unlinked through the TASKEND helper `0x449f14` and −1 is returned (the task ends). With a frame: return values go into the **caller's** frame receive slots, depth--, pc/script restored. IF/loop depths are not restored here (dangling frames stay until the next push overwrites them, a `LOOPEND` continue-path restore or a `GO` reset; the port drops them at RETURN, which is indistinguishable wherever the official flow is well formed). RETURNBREAK is a no-op stub. |
| `TASK`/`TASKEND` | spawn/end script tasks (`0x4484f0`, `0x449c90`); each task has its own `ctx`. |

Unicorn evidence (SDK code executed, synthetic `ctx`, LOOPEND at `0x440620`):

| Scenario | Before | After |
|---|---|---|
| counter 1 < limit 3 | ld=1 pc=0x1300 | counter=2, pc=0x1234 (body), ld=1, IF depth = snapshot (2) |
| counter 3 == limit 3 | ld=1 | ld=0, counter/limit cleared, body pc cleared, pc unchanged, IF depth 0 |
| limit = -1 | counter 1000 | counter 1001, pc = body |
| nested inner exit | ld=2 | ld=1, inner counters cleared |
| no loop (ld=0) | — | fatal path `0x1a658` (error table index) |

Additional function-level Unicorn runs (`uc_if_ret.py`, manually loading the evaluator dispatch table
`0x7e0630` and the CRT `memset`/`memcpy` pointers `0x5b3480/0x5b348c` that the start-up code normally
initialises):

| Handler | Setup | Observed after |
|---|---|---|
| Evaluator entry `0x41d890` | `expr = INT64(7)` | returns 7 (`0x7931c0`) |
| `IF` (`0x43e7c0`) | cond 0, 1, −5; else 0x2000, endif 0x3000; loop_depth=2 | cond 0 → pc=0x2000; cond 1/−5 → pc=0x10; `if_depth=1`, `if_pc[0]=0x10`, `endif_pc[0]=0x3000`, loop snapshot=2 |
| `IFEND` (`0x43e9cc`) | after the above | `if_depth=0` |
| `RETURN` (`0x444948`) | GOSUB depth=1, ret pc=0x2222, same script 5, argc=0 | depth→0, pc→0x2222, script stays 5 |

Complete-entry vectors in `reverse/evidence/flow_command_vectors.json` add **20 passing scenarios**
(`reverse/scripts/run_flow_vectors.py`):

| Entry | Executed scenarios and observed state |
|---|---|
| LOOP | limit 3 and −2: depth 1, counter 1, body pc+1, supplied exit pc, IF snapshot retained; limit 0: pc=exit and **counter=0** before LOOPEND |
| IFBREAK / IFCONTINUE | depth 3, n=2: pc=ENDIF/IF respectively, loop snapshot 5 restored, resulting IF depths 2/1; n=0 is a full no-op |
| LOOPBREAK / LOOPCONTINUE | depth 2, n=1: pc=LOOPEND and IF snapshot restored; BREAK clears counter/limit, CONTINUE preserves 4/9; n=0 is a no-op |
| GO | same-script jump in GOSUB adds frame bases (label 4/5 + base 2/3 → 6/8); cross-script jump uses label depths and reloads all five script-table pointers |
| GOSUB | no-arg frame stores return pc/script/line and IF/LOOP snapshots without resetting current depths; typed PINT1/PFLT2/PSTR3 values and flags verified in frame 1 |
| RETURN | RINT1=0x456 reaches caller receive slot/type flag; depth 1→0, pc restored, IF/LOOP depths 7/8 deliberately unchanged |
| WAIT | FRAME=3 returns −1 and stores 3; FRAME=0 returns 0; TIME=5 with clock 1000 returns −1 and stores deadline 1005 |

Function-level vectors for the corrections above (`reverse/evidence/p0_flow_let_ops_vectors.json`,
`reverse/scripts/run_p0_flow_let_ops.py`, 4/4 groups, real handlers on a synthetic `ctx`):

| Handler | Setup | Observed |
|---|---|---|
| `LOOPEND` (`0x440620`) | counter 1, IF depth 7, loop entry snapshot 3 | limit −1 and 3 → counter 2, pc = body 0x101, IF depth 3; limit −2, −3, −100, 0 and 1 → loop depth 0, counter/limit/body pc cleared, pc unchanged, IF depth 7 |
| `LOOPEND` (`0x440620`) | limit 3 | counter 3 → pops; counter 2 → counter 3, pc = body |
| `IFBREAK` / `IFCONTINUE` n=2 (`0x43e8c0` / `0x43e948`) | IF depth 3, LOOP depth 7, snapshot[2]=5 | pc = ENDIF 0x2222 / IF 0x1111 of the target, LOOP depth 5, IF depth 2 / 1 |
| `ELSE` (cmd 11, `0x439418`) | IF depth 3 | cond 1 → falls through (pc unchanged); cond 0 → pc = else target, or the ENDIF pc 0x3333 when the target is 0; argc 0 → no-op; nothing pops |
| `IFBLEND` (cmd 31, `0x43e880`) | IF depth 3 | pc = ENDIF 0x3333, depth still 3; depth 0 → −1 and error `0x18bb4` |
| `RETURN` (`0x444948`) | no GOSUB frame | `ctx+8 == 0` → the task node in EAX is unlinked through `0x449f14` and −1 is returned; `ctx+8 != 0` → engine error, no unlink |
| `RETURN` (`0x444948`) | GOSUB frame, IF/LOOP depth 7/8 | pc = return pc 0x2222, depths stay 7/8, task stays linked |
| TASK | real node/task construction returns 0, creates pc=0x4000/script=2 and reloads script tables; only script-resource lookup was stubbed |

### 6.1 Task scheduler transitions [S, U]

The top-level scheduler enters `0x404208` with the task-manager pointer in EAX. Task nodes are a
doubly-linked list: next `+0xc`, previous `+0x8`, task context `+0x34`, manager `+0x10`; the manager
count is `+0x20`. `0x404578(root,index)` is 1-based and walks `+0xc`, so scheduling runs the list from
**tail to head**. A task whose context timestamp (`ctx+0/+4`) equals the frame timestamp
(`[0x7e0158]/[0x7e015c]`) is considered already run and skipped. The current task globals are
`[0x7e04c4]` (context) and `[0x7e04c8]` (node).

A command handler returning nonzero sets `[0x7e0274]`, immediately ending that task's slice; the next
task is selected. The main loop decrements `ctx+0x8008` at `0x4042ba` and skips dispatch while
`ctx+0x8008 + ctx+0x800c != 0` (`0x4042fb`), so WAIT storing `FRAME=2` makes the task skip one pass and
run when the counter reaches 0. A text click-wait sets `ctx+9`; the scheduler skips that
task until the text engine clears it. TASKEND (`0x449c90`) calls the shared unlink helper
`0x449f14`, which handles head/middle/tail nodes and decrements the manager count. Task creation does
not simply push at the head: `0x457c44` inserts a node into the doubly-linked list by its signed
64-bit Z key (`node+0x28/+0x2c`); the startup task node created at `0x45909e` has key 100 (static). A
default-priority task therefore lands before the startup node and runs later in the tail-to-head pass,
but a higher key can place it after existing tasks. `0x457c44` inserts before the first node with a strictly
greater key, so equal-`Z` nodes keep creation order head to tail and the tail-to-head pass runs
**the newer equal-priority task first** (`flow_sequence_vectors.json` `task_z_insertion`: `T`,`U`
default `Z=1` → list `X,T,U,V,W`, pass `W,V,U,T,X`; the port's `insert_sorted`/`sort_nodes` order
by descending `Z`, then descending `seq`). [S, U]

Six real-scheduler vectors are in `reverse/evidence/scheduler_vectors.json`:
base order C→B→A; frame-timestamp equality skips B (`0x404288`–`0x404296`); WAIT 2/1/0 gives
skip/run transitions; click wait removes B; the unlink helper removes the middle node; a task
hand-inserted at the head executes as C→B→A→D (this exercises traversal, not the TASK insertion rule).

The harness runs the real loop, including the timestamp compare, counter decrement, click-wait flag and
unlink code. It stubs three host calls per iteration: the time source `0x56d3dc`, the cursor poll
`0x56d3a0` (returns 0,0), and the text step `0x404598` (returns 0). These stubs can influence the
polling-derived state but not task-list traversal.


### 6.2 Multi-instruction control-flow sequences [S, U]

`reverse/evidence/flow_sequence_vectors.json` chains the real handlers instead of testing each entry in
isolation. The observed state uses the layout of §2.1: loop depth `ctx+0x550`, counter `+0x790+d*8`,
limit `+0x990+d*8`, body pc `+0x590+d*4`, loop end `+0x690+d*4`.

| Sequence | Observed |
|---|---|
| `LOOP 3` → three `LOOPEND` | entry sets depth 1, counter 1, limit 3, body 0x101, end 0x3000; `LOOPEND` yields counters 2, 3, then pops to depth 0 and clears counter/limit |
| `LOOP 0` | entry sets pc directly to the end label and counter 0; one `LOOPEND` pops to depth 0 |
| `LOOP -1` | infinite: every `LOOPEND` increments the counter (1→4 over three passes) and jumps to the body; depth stays 1 |
| `LOOP -2` | entry counter 1; the first `LOOPEND` sees `1 - (-2) >= 0` and pops, i.e. exactly one iteration |
| `LOOP 5` + `LOOPBREAK 1` | pc becomes the loop-end label, counter/limit are zeroed in place |
| `LOOP 5` + `LOOPCONTINUE 1` | pc becomes the loop-end label, counter/limit unchanged |
| three `IFEND` from depth 3 | pops one level each time (3→2→1→0) and leaves pc unchanged |
| `IFEND` at depth 0 | guarded on both builds: the handler reports engine error `0x18bb4` (IFEND without IF) and returns −1 (`flow_sequence_vectors.json` `ifend_unmatched`) |
| `GOSUB` → `RETURN` | GOSUB sets pc 0x4000, gosub depth 1, return pc 0x101, preserving IF/LOOP depths 3/4; RETURN restores pc 0x101, depth 0 and writes receiver 0x456 |
| `GOSUB` → cross-script `GO` → `RETURN` | GO switches to script 3 and raises IF/LOOP depths to 7/9 while keeping gosub depth 1; RETURN restores script 2, pc 0x101, gosub depth 0 and the same receiver |
| `TASK #+ID+TINT+Z` / `TASK #+ID+TINT+TINT2+TINT3+TINT4+Z` | creates the task node with signed Z ordering and writes TINT/TINT2/TINT3/TINT4 at `ctx+0x79a8..`; identical on SDK and game (`task_tint_create`) |

Task-list insertion: `0x457c44` sorts nodes by their signed 64-bit
**Z** key at `node+0x28/+0x2c`, not by a separate priority field. The startup node created at
`0x45909e` has Z=100 (static); TASK without `Z` creates Z=1. The vector creates T/U (default Z=1), V Z=50,
W Z=200 and X Z=−5; the resulting head-to-tail order is `X,T,U,V,W`, so the tail-to-head scheduler pass
runs `W,V,U,T,X`. The vector stubs the path lookup `0x457bac` to the test root but uses the real TASK
handler for node/context creation and the real insertion routine.

Corpus: IF = IFEND = 6 883, ELSE(IFBLEND) = 2 678, LOOP = LOOPEND = 586, RETURN 2 059, GOSUB 61 857.

## 7. Graphics commands

### 7.1 `CG` (create / update) [S, U]

Handler `0x42041c` / `0x420900`. The authoritative keyword indices from YSCD v474 are:
`0:ID, 1:E, 2:A, 3:X, 4:Y, 5:Z, 6:SX, 7:SY, 8:TSX, 9:TSY, 10:MIPMAP, 11:TEX, 12:DXBUF,
13:DXDRAW, 14:FX…23:FID, 27:F, 28:REMALLOC, 29:FILE, 30:RID, 31:MID, 32:MFILE, 33:T, 34:TID,
35:TA, 36:MODE, 37:CASH, 38:LINT`.
The argument record's third byte is the value type and its fourth byte is the operator consumed by
`0x4217e0`. Executing the real handler with live A=200 and RHS 30 gives pending A=30 (op 0, assign),
230 (op 1, add), 170 (op 2, subtract), 256 (op 3, multiply, clamped) and 6 (op 4, divide); `A/=0`
leaves pending A at 200. Thus a decoded-integer `A=value` is record type byte 0 and type word `0x0000`,
`A+=n` is type word `0x0100`, and a float record has record type byte 2 and type word 2. Both builds
were driven through the real handler by `run_p3_cg.py` (`reverse/evidence/p3_cg_vectors.json`,
6/6 identical with zero differing leaves).

- Layer lookup is by path (`0x422b61`, hash + `strcmp`); numeric IDs (`IDNO`) use the same slot with a flag.
- **Creation requires `FILE` or `RID` *and* `Z`** (`Z` missing → error 0x18790, return −1; dynamic
  `p3_cg_vectors.json` `creation.file_missing_z`). With neither FILE nor RID on a missing layer the
  handler returns 0 **without creating anything, regardless of `A`** (dynamically checked at wrapper
  level: `CG[ID=missing]` with A=0, A=0+Z=1 and Z=1 all return 0, perform one ID lookup and make no
  loader call; `ea_sequence_vectors.json`; rechecked in `p3_cg_vectors.json`
  `creation.no_file_no_rid_*`) (`0x4215c6`–`0x421601`; strict-config flag `0x665a41` turns this into an
  error). The "A creates a 1×1 blank layer" rule is **not** present in 0.474 — it is a later-engine
  behaviour. The 0.474 idiom for an empty layer is **`CG[ID=x E=1 Z=1 FILE='']`** (empty file name →
  1×1 transparent-grey pixel `(128,128,128,0)`, `0x42306c`, now dynamically confirmed in
  `p3_cg_vectors.json` `creation.empty_file` with no loader call), used by Euphoria's gaiji chain
  (`es_font.yst` L493).
  **A `FILE=''` canvas is drawn as an opaque surface**: the engine's own `FILE=''` path leaves the
  transparency flag clear (`flag7e = 0`, with or without `SX/SY`), so the compositor takes job
  `0x65` — the per-channel layer-alpha blend of all four bytes that ignores the pixel alpha for the
  colour. Over a green background the `(128,128,128,0)` pixel lands as grey: `A=256` copies it
  verbatim (`(128,128,128,0)`, the destination alpha included), `A=128` gives `(64,192,64,128)`; the
  same layer with the flag set takes job `0x67` and leaves the background there (0.474 with a ±1
  residue, 2014 exact — the two build differences). `reverse/evidence/empty_canvas_flag_vectors.json`
  (`run_empty_canvas_flag.py`, 3/5 cases identical, both builds). The port matches this rule:
  `FILE=''` canvases keep `alpha_aware` clear, the soft and wgpu renderers keep the kernel-written
  alpha on offscreen/readback canvases (the presented screen surface stays opaque), and the matrix
  Model's `Canvas`/`ScreenTile` and `PanelChild` alpha-aware flags follow the layer's `flag7e`
  (group copies of a `FILE=''` canvas use job `0x65`). The GPU four-scenario anchor
  (`s139-sprites.png`, `fe3f1ffe…`) is unchanged.
- `FILE=name` on an existing layer reloads synchronously: engine-native decoders (BMP `0x425bc0`,
  PNG `0x4252a4`, JPG `0x4241d8`, …), buffer obtained through `0x426a28` (malloc or **realloc** of the
  old buffer, dimensions ≤ 8192), then `0x426af0` **normalises every alpha-0 pixel to `0x00808080`
  (B=G=R=128, A=0)** and `0x426b58` timestamps the load. No lazy references survive the command.
  Rebinding an existing layer preserves pending E/A fields and their dirty flags
  (`p3_cg_vectors.json` `file_rebind.pending_preserved=true`, pixels replaced, `flag7e` cleared).
- `MID=file` loads a mask image of identical size and copies its **byte 0 (Blue)** into the layer alpha
  (`dst[3+i*4] = src[i*4]`), sets the transparency flag. Verified with a mask whose B/G/R differ
  (`p0_transition_mask_vectors.json`); the port's `FrozenSurface::masked`, software `mask_alpha` and
  WGSL `composite.wgsl` mode 3 all read the Blue channel.
- `T`, `TID`, and `TA` record mask transition properties on the layer: `T=128`, `TID="M"`, `TA=64`
  yields `t=128`, `ta=64`, `mask="M"`, `flag7e=1` in `p3_cg_vectors.json` `mask_properties` (port
  `apply_cg_parts` replays the same values).
- `RID=other` (`0x421656`) makes the new layer **share the other layer's image object**
  (`layer->img = other->img; img->refcount++`, `0x45c7b0`). This is the only true alias in the engine:
  two layers, one buffer, one x/y. `CG` with both FILE and RID creates a fresh object instead. The
  dynamic vector confirms identical pixels, `same_image_object=true`, `same_buffer=true`, and
  `refcount=2` on both layers (`p3_cg_vectors.json` `rid`). The port currently rejects this resource
  path with `gfx.image.rid.unsupported` (a documented out-of-scope item in `GOAL-2.0.md`).
- `SX/SY` are only meaningful for layer sets (`ID` ending in `/`): new canvas of that size, filled
  `0xFF000000`, old pixels copied top-left, old buffer freed. For numeric IDs they resize the canvas
  (realloc + `memset 0`).
- **Layer-set creation and unsized sets**: `CG` creates a layer set (`ID` ending in `/`) only when
  `Z`, `SX` and `SY` are all present (either axis may be 0); without any of them the handler returns 0
  and creates nothing, even with `E`/`A`/`X`/`Y`, and `FILE`/`RID` on a group is rejected (`0x18ba0`,
  return −1, nothing created). A set with a zero dimension owns no canvas (`img` w/h 0, no buffer):
  the compositor skips it like a 0×0 image layer, `E` and `A` notwithstanding, so none of its children
  is composed; a sized set composes its children into its canvas (children outside it are clipped
  away) and then covers its parent with that canvas as an opaque surface. `CGINFO[SX/SY]` of an
  unsized set reports 0; `CGACT[ID='G/' ID2=D COPY2=1]` from it leaves D alone. A child command whose
  parent set does not exist or is an image layer is rejected (`CG[ID='G/A' FILE='' Z=1]` with `G/`
  missing: errors `0x18786` twice, return −1, nothing created), so a set always comes from an
  explicit `CG` and there is no implicit parent set. Evidence `reverse/evidence/unsized_set_vectors.json`
  (`run_unsized_set.py`, identical on the game build, 14/14). Port: an unsized set has a 0×0 canvas —
  no offscreen pass, no `Op::Group`, `CGINFO` 0, COPY2 from it empty; a window's root set stays the
  window; `CG` group creation requires `Z`/`SX`/`SY`, and `CG`, `CGACT` target creation and `LOAD`
  reject missing or non-group parents without creating an implicit viewport-sized group. The matrix
  creates its containers explicitly before child commands (`unsized_set_is_never_composed`).
- `CASH`, `TEX`, `MIPMAP` are accepted by the compiler but **never read** by the 0.474 handler (no
  references to their keyword slots) — they are no-ops in this version.
- Property writes (E, A, X, Y, MODE, DXBUF/DXDRAW, F*) go straight into the image object; moving a
  layer calls the dirty-rect routine on the old rectangle. `X`/`Y` are 64-bit fields (`img+0x60`,
  `+0x68`; `+0x68`/`+0x70` on the game build, §15.1b) updated through `0x426f14(old, value, op)`: op 0 assigns, 1 adds, 2 subtracts, 3 is
  `__allmul`, 4 is `__alldiv` with **`/= 0` leaving the property unchanged**; the value is the
  already-converted int64 of §4.1. `Z`/`SX`/`SY`/`E`/`A`/`T`/`TA`/`MODE` additionally pass the
  decoder range kinds 2/20/20/3/12/12/12/11 before the handler runs (§4.1). The same `0x426f14`
  operator applies to the pending alpha (`ea_sequence_vectors.json` `cg_alpha_operator_matrix`, live
  A = 200, rhs 30): `=` → 30, `+=` → 230, `-=` → 170, `*=` → 6000 clamped to 256, `/=` → 6.
  Port: `ArgValue` carries the operator; the CG host applies `*=`/`/=` to the live property in
  `apply_layer_params` before the normal range clamp. `/= 0` preserves the property. Interpreter and
  compiled CG share this path; other domains retain explicit unsupported diagnostics pending evidence.

### 7.1a E/A pending-to-live state machine [S]

The image fields are:

| State | SDK | Game |
|---|---|---|
| live E | `+0x81` | `+0x89` |
| pending E value / dirty flag | `+0x82 / +0x83` | `+0x8a / +0x8b` |
| live A (0…256) | `+0x78` | `+0x80` |
| pending A value / dirty flag | `+0x84 / +0x86` | `+0x8c / +0x8e` |

The zero-initialised image constructor (`0x45c7d4`, game `0x45e9c4`) sets **live E=1 and live A=256**;
both pending dirty flags and pending values start at zero. CG[E] writes only pending E and sets its flag.
CG[A] calls `0x4217e0` and writes only pending A/flag. Relative alpha uses **live A** as its left operand
(`movswl 0x78(%ebp)` at `0x420704`), clamps to 0…256, and does not read pending A. Thus with live A=200,
two consecutive `CG[A+=30]` commands both produce pending A=230, not 260; the last pending assignment
wins. CGINFO[E/A] reads live fields, never pending ones.

The flush routine (`0x426c74` / `0x426734`) clears each pending flag even when the value equals live.
For each node it applies E first, then A; if either live value changed it marks the tree dirty and calls
the dirty-rectangle helper. It then recurses into children and finally advances to the next sibling:
**pre-order depth-first traversal**, from the root pointer supplied by the caller.

There are exactly five direct SDK call sites, in three categories:

| Trigger | What is flushed | What is not flushed |
|---|---|---|
| Frame loop `0x404028` / game `0x4040d8` | Entire root tree | — |
| CGACT on an ID ending `/`, `0x4270c7` / `0x426b13` | Entire root tree, before ID2/ID3 resolution and before any image operation; the handler then marks the set's canvas fully dirty (`0x427093..0x4270bf`) and composes the set synchronously — `0x4270d8` → `0x4337d9` → `0x421911(set, in_dl = 1)`, game `0x426b24` (§7.3e) | Normal-image CGACT calls neither |
| Layer-set CG SX and SY resize, `0x420952` and `0x420a5d` / game `0x420e3c`, `0x420f47` | Entire root tree after that group-canvas operation | Ordinary FILE, ordinary CG updates, RESIZE and SIZE-family calls have no post-flush |

The ID classifier `0x40ccbc` (game `0x40d00c`) runs before every CG / CGACT / CGEND lookup
(`eax` = output buffer, `edx` = ID, `ecx` = base `W0`, a byte flag at `[esp+0x10]` that every engine
call site sets to 0). It scans the ID for a path-special byte — the table at `0x665ac0` (game
`0x667860`) marks `.`, `:` and `/` at start-up (`0x458cc1`) — and without one only prefixes the
base: `CGS1` → `W0/CGS1`. With one it runs the full normalizer: a leading `:` (then one optional `/`)
makes the ID absolute, a leading `/` drops that byte, otherwise the base and `/` are prefixed;
components are stepped with the static CP932 length table (`0x5960a0`); `./` and `../` count only
when a separator follows (`../` also removes the adjacent separators and the previous component),
a trailing `.` / `..` stays literal and consecutive separators stay as empty components
(`W0//CGS1` → `W0/W0//CGS1`). The return is 1 when the result ends in `/` (the separator is
stripped); this explains the CGACT branch. A space outside a trail byte raises error 100242 through
`0x45cb10` (game `0x45eef0`): the classifier returns -1 and the handler skips the command. Backslashes
are never rewritten, so a CP932 trail byte `0x5c` stays a name byte.
`reverse/evidence/path_normalize_vectors{_game}.tsv` (`run_path_normalize_vectors.py`) records 20570
cases per build — the 20508 distinct phase-Ⅳ trace IDs plus the edge list, both flag values — and the
game outputs are identical to the SDK's. The port's `path::normalize` (`yu-gfx/src/path.rs`) matches
every row; the two engine quirks it does not copy are recorded in the test (`../` leaves the base's
first byte `W`, `:/` writes nothing). There
is no separate “flush source and target” rule for normal CGACT. A group CGACT flushes every layer in the
root tree, which includes all later source/target IDs, but the flush is a property of the group command.

For a normal layer starting at live `(E,A)=(1,256)` with no pending flags:

| Statement | live E/A | pending E/A and flags | CGINFO result |
|---|---|---|---|
| `CG[E=0 A=128]` | `1,256` | `0,128`, both flags 1 | — |
| immediate `CGINFO[E/A]` | `1,256` | unchanged | `1,256` |
| normal-image `CGACT[RECTPAINT2…]`, FILE reload, RESIZE or SIZE | `1,256` | still pending | — |
| second `CGINFO[E/A]` | `1,256` | still pending | `1,256` |
| frame flush | `0,128` | values retained, flags cleared | — |
| later `CGINFO[E/A]` | `0,128` | no pending change | `0,128` |

Replacing the normal CGACT with a group-ID CGACT moves the flush into that command, so the following
CGINFO already returns `0,128`. Group SX/SY has the same early-commit effect. The corpus has no
CGINFO[E/A] call, but this is still part of the general 0.474 contract.

COPY adds one subtlety: it copies source **live** E/A and pending A into the target, but does not copy
source pending E and does not overwrite the target's pending E value/flag. For example, target live E=1
with pending E=0 flagged, followed by COPY from a source with live E=1, produces target live E=1 with the
same pending E=0 still flagged; the next flush hides it. If the source live E=0, COPY immediately makes
target live E=0 while that pending E=0 remains flagged, so the later flush makes no further E change.

### 7.1b E/A lifecycle combination vectors [S, U]

`reverse/scripts/run_ea_vectors.py` adds six state-transition vectors. Layer trees use child pointer
`layer+0x0` guarded by flag `+0x30`, sibling `+0xc`; the real flush is entered at `0x426c70`.

| Vector | Observed result |
|---|---|
| two `CG[ID,E=0]` commands in one tick | live E stays 1; pending E=0 with flag set |
| normal-image `CGACT[RECTPAINT3]` | pending E/A and flags still set after the image command |
| frame flush on parent→child→sibling | E/A applied E-first then A; flags cleared; observed layer order A,B,C |
| group-ID `CGACT[ID=“A/”]` | same flush occurs inside CGACT before the command returns |
| `CG[FILE=…]` rebind | pixels/dimensions replaced immediately; existing pending E/A and flags preserved |
| CGEND release path `0x4374f8` | refcount 2→1 and buffer retained |

Together with the image-LOAD vector: FILE and LOAD rebinds do **not** inherit saved header E/A,
whereas an ordinary FILE update preserves pending fields until a frame/group flush. Hex identified the
true CG keyword indices above and the A-operation type byte; the evidence does not claim a fully
validated complete CGEND ID-decode vector.

### 7.1c E/A sequence vectors [S, U]

`reverse/evidence/ea_sequence_vectors.json` runs CG → CGINFO → CGACT → CGINFO → frame flush → CGINFO
against the real handlers. CGINFO is executed at `0x437600`; its result is captured at the shared store
call `0x44d3c8`, which the harness stubs so no LET target is required. The captured value is the same
value the handler read from the layer. Results:

- `CG[A=128 E=0]` leaves live E/A at 1/256 and sets both pending flags; CGINFO still reports 1/256.
  A normal `CGACT[RECTPAINT2]` does not commit, so CGINFO remains 1/256; the frame flush applies
  E=0/A=128 and clears both pending flags, after which CGINFO reports 0/128.
- With live A=200, two consecutive `CG[A+=30]` commands both leave pending A=230 (the second
  assignment overwrites the first); CGINFO still reads live 200; the flush makes live A=230.
- A group `CGACT[ID='A/']` flushes A→B→C before the operation. The dirty-propagation trace records
  A,B,C in that order; the operation itself then dirties A again, so the full trace is A,B,C,A.
- `COPY` (kw 58) copies live E/A and pixel data but leaves the target's pending E untouched
  (pending E=0 with flag still set while live E becomes the source's value).
- `FILE` reload and `RESIZE` keep pending A=128 and leave live A at 200 until a flush.

### 7.2 `CGEND` [S, U]

`0x437400` → `0x4374f8`: clears text-layer flags (`img[1]`, `ctx_text = 0`), unlinks the node, then
**`img->refcount--`; only at zero**: release GPU texture (`0x40b404`), `free(img->0x90)`, free both
name strings. Layers that alias through RID keep the buffer; COPY/COPY2 copies own theirs.

The real `CGEND` handler was executed with a 2×2 layer: it performs one ID lookup, reaches
`0x4374f8` with the layer, resolves the image at `layer+0x34`, and decrements refcount 1→0. The free
path inside `0x4374f8` is host-stubbed in this vector (`ea_sequence_vectors.json`).

### 7.3 `CGACT` — fixed priority and one pixel operation [S, U]

The real argument decoder `0x41ff31` and complete handler `0x426fd4` were executed under Unicorn.
Only layer-name lookup, allocation, freeing and dirty notification were host stubs; the handler and
pixel kernels were real code. The keyword tests have this fixed priority regardless of script order:

```
ID/ID2/ID3/ID4 resolve → SET/SET2/SETSTR → coordinates and scaling parameters
→ ROTATION → SAIDO → MEIDO → SEPIA → AKARUSA → MONO → VERTICAL → HORIZONTAL → MOSAIC → BLUR/2/3/4 → DIFFUSION → RASTER/2/3 → WHIRLPOOL
→ REVERSE → RECTPAINT/2/3 → BNO → TEXT → MERGE → MERGE2 → TRANSITION/2 → XOR → AND → TRIM → RESIZE → COPY → COPY2 → SWAP/SWAP2 → TEXCOPY
```

This is a **priority selector, not a sequential pixel-operation chain**. Successful SIZE and MEIDO
vectors returned immediately through `0x429918`; later RECTPAINT keywords in the same command were not
executed. Thus a normal command performs at most one pixel-changing operation. BNO is only font-slot
selection for the following TEXT operation.

The repeated 12-keyword test after coordinates contains only RESIZE, MERGE, MERGE2, TRANSITION,
TRANSITION2, XOR, AND and SIZE…SIZE5. Without one of those keywords, X/Y/X2/Y2 clamp to
**`[0,w−1]` / `[0,h−1]`**. With one, their raw signed values are retained. RECTPAINT and TEXT do not
suppress clamping. Regions are inclusive and default to the original layer's whole area, except RESIZE's
relative border deltas. Group-ID setup has its own reset at `0x42708a–0x4270bc`.

ID/ID2/ID3/ID4 are looked up once at entry and their layer pointers retained. COPY2 copies ID→ID2 into
an independent allocation with compact output dimensions. A complete-handler probe on a 2×2 source gives
`X=0,Y=0,X2=-1,Y2=1` → clamped locals `(0,0,0,1)` and a 1×2 target; `(-5,99,-7,88)` → `(0,1,0,1)` and
one pixel copied from source `(0,1)`. Since the pixel operations terminate the command, there is no
SIZE→MEIDO or MEIDO→RECTPAINT current-buffer handoff to reproduce. Empty-region behaviour remains operation-specific:
a reversed RECTPAINT3 vector left pixels unchanged but set `img+0x7e=1`; a reversed MERGE2 vector left
both pixels and that flag unchanged. RESIZE rejects non-positive output dimensions.

The six checked command vectors are in `reverse/evidence/cgact_command_vectors.json` (all six
identical on the game build, `cgact_command_vectors_game.json`: the CGACT entry `0x426fd4 → 0x426a20`,
the coordinate probes `0x4273e9/0x4274c7/0x427589/0x42764a → 0x426e35/0x426f13/0x426fd5/0x427096`):

| Vector | Observed result |
|---|---|
| X=-5, Y=99, X2=-7, Y2=88 on 2×2, no 12-keyword op | final locals `(0,1,0,1)` |
| same coordinates with MERGE2 | final locals `(-5,99,-7,88)`; pixels and transparency flag unchanged |
| ID+ID2+COPY2 | lookups exactly `ID,ID2`; source pixels copied to independent ID2 buffer |
| SIZE+MEIDO+RECTPAINT3 | only SIZE dispatcher called; 2×2→4×4; later operations skipped |
| MEIDO+RECTPAINT3 | only MEIDO dispatcher called; new neutral-toned buffer; RECTPAINT skipped |
| reversed RECTPAINT3 | pixels unchanged; transparency flag set |

Implicit layers [U]: `CGACT` never creates its `ID` — `RECTPAINT2`, `SIZE`, `RESIZE`, `REVERSE`,
`HORIZONTAL` and `VERTICAL` on a missing ID leave it absent (no error). The layer named as `ID2`
that does not exist yet is created by the handler with `Z=1`, live `A=256` and `E=1`, the same for
`COPY`, `COPY2`, `SWAP`, `MERGE` and `SIZE`, whatever the source's `Z` (a `Z=5` source still gives
`Z=1`). The per-command row comparison (`gfx_rows`, RE-GOAL.md phase Ⅳ) found the port creating it
with `Z=0` (`cgmode` frame 16, `CGACT[SPLBUF401 ID2=SPLBUF201 COPY2=1]`, undone by the next
`CG[Z=1]` of the frame, so the frame-end snapshot agreed). `COPY` copies the image fields (E, A,
X, Y, MODE, transparency flag, mask, file name) and leaves the target's `Z` alone: `Z` is a node
field (`node+0x28`), outside the image copy (`cgact_implicit_vectors.json`: a `Z=9` source leaves
the fresh target at `Z=1`). The engine sizes a missing ID2 at creation with the source's size for
`RECTPAINT2` and the flips, operations that never read it; the port creates such a target 1x1 — no
corpus command names an ID2 there (`row_divergences` empty over every scenario).

`CGINFO[SX]` / `[SY]` of a layer whose `FILE=` failed to load answer 1: the image keeps the
engine's 1x1 default, so the port's injected 0x0 size for a missing asset must not reach the query
(`cgmode`/`boot-title` `query_result` lines: the per-command replay found the port answering 0). A
query on a missing layer stores 0 into the LET variable (every field) and returns 0.

The port now matches all three points. `CG[FILE=asset]` calls `note_cg_asset_size`
(`engine/crates/yu-rt/src/vm/handlers/media_info.rs`) at command time: it resolves the asset header
size through `resolve_asset_size` and records it with `host.note_asset_size`, using the engine's
1×1 default for a missing asset, so `CGINFO[SX]/[SY]` answers 1 immediately after a failed `FILE`
as on the engine (which loads the image synchronously). `GfxState::query_cginfo`
(`engine/crates/yu-gfx/src/state.rs`) answers `0` for every field of a missing layer (no per-field
`-1`), and `CGINFO[COLOR]` on a missing-asset layer samples the engine 1×1 default surface
`(128,128,128,0)` — both when the resident asset is marked missing (frozen 1×1 fill) and when the
sampler returns `None` for an unresolved asset — answering `0x808080`. Unit tests
`cginfo_on_a_missing_layer_answers_zero_for_every_field` and
`cginfo_color_of_a_missing_asset_answers_the_default_gray` cover the query semantics. A fresh
780-frame `boot-title` game replay with these fixes is zero-divergence on all query values: 16,279
`WINDOWINFO`, 12,784 `CGINFO`, 1,373 `FONTINFO` queries, zero query-value divergences, and 1,371
`FONTINFO` values classified `font-environment`.

`CGINFO[ONMOUSE*]` on a hidden layer whose own pixel is transparent answers that pixel (`0`), not
the content below it: the engine handler reads only the queried layer's image buffer. The port's
earlier beneath-layer fallback was removed and `cginfo_onmouse_of_a_hidden_transparent_layer_answers_its_own_pixel`
covers it; the fresh `cgmode` game replay exposed the difference (370 `ONMOUSE` answers on a hidden
`snapshot` thumbnail layer that returned a lower layer's pixel).

### 7.3a Actual CGACT combinations [S, C]

The complete corpus has 28 keyword sets. Relationship codes: **self** = modify ID; **copy** = ID→ID2;
**scale** = ID→ID2 (or self without ID2); **blend** = ID source into ID2 target; **transition** =
ID/ID2 inputs into ID3 target. Apart from RESIZE's border deltas, every row uses the stored region
described above.

| Keyword set | Count | Representative script, pc/line | I/O |
|---|---:|---|---|
| ID+ID2+COPY2 | 71 | es_button 1980/2755 | copy |
| ID+SET+RECTPAINT3 | 59 | es_button 1880/2603 | self |
| ID+SET+Y+Y2+RECTPAINT2 | 24 | backlog/es_log 428/917 | self |
| ID+X+Y+X2+Y2+RESIZE | 24 | es_button 1988/2769 | self |
| ID+SET+RECTPAINT2 | 23 | es_eris 389/895 | self |
| ID+ID2+X+Y+MERGE2 | 21 | es_font 303/503 | blend |
| ID+ID2+SX+SY+SIZE | 19 | es_debug 188/358 | scale |
| ID+ID2+X+X2+COPY2 | 18 | es_button 1954/2718 | copy |
| ID+SX+SY+SIZE | 12 | es_sprite 390/485 | self |
| ID+SET+MEIDO | 10 | es_font 298/495 | self |
| ID+SETSTR+X+Y+BNO+TEXT | 9 | es_sprite 639/847 | self text, font slot 1 |
| ID+SETSTR+X+Y+TEXT | 8 | es_sprite 1212/1569 | self text |
| ID+SET+AKARUSA | 7 | es_saveload 564/1027 | self |
| ID+SET+SAIDO | 7 | es_sprite 3017/4404 | self |
| ID+X+Y+X2+Y2+SX+SY+SIZE | 7 | es_button 1987/2768 | self |
| ID+SET+SETSTR+X+Y+TEXT | 6 | es_debug 220/452 | self text |
| ID+SET+X+Y+X2+Y2+RECTPAINT3 | 6 | es_spexec 117/215 | self |
| ID+ID2+X+Y+X2+Y2+SX+SY+SIZE | 5 | es_sprite 5707/8150 | scale |
| ID+ID2+SX+SY+SIZE2 | 4 | es_font 297/494 | scale |
| ID+REVERSE | 4 | es_sprite 3085/4526 | self |
| ID+ID2+X+Y+MERGE | 3 | es_spexec 121/219 | blend |
| ID+ID2+X+Y+X2+Y2+SX+SY+SIZE2 | 3 | config/es_config 183/322 | scale |
| ID+ID2+FX+FY+FX2+FY2+FSX+FSY+SIZE2 | 2 | es_sprite 5714/8160 | scale |
| ID+ID2+ID3+SET+TRANSITION | 1 | es_sprite 5301/7612 | transition |
| ID+ID2+SX+SY+SIZE4 | 1 | es_system 184/434 | scale |
| ID+ID2+X+Y+X2+Y2+COPY2 | 1 | es_scenario 402/1198 | copy |
| ID+SET+ROTATION | 1 | es_sprite 5335/7677 | self |
| ID+SX+SY+SIZE4 | 1 | es_eris 332/782 | self |

**No Euphoria CGACT contains two pixel-changing operations.** BNO+TEXT is font selection plus one text
write. The complete-handler vectors independently show that apparent multi-operation combinations select
only the highest-priority operation; a chain such as SIZE→MEIDO→MERGE must not be implemented.

### 7.3b CGACT integration matrix [S, U]

`reverse/evidence/cgact_matrix_vectors.json` executes the complete handler for the corpus keyword
combinations (all 41 cases identical on the game build, `cgact_matrix_vectors_game.json`, the five
TEXT/BNO cases included — the 2014 image struct keeps the buffer pointer at `+0x90` and the
REMALLOC-reuse flag at `+0x99`, `0x43094a → 0x43041a`, while w/h/flag move to `+0x78/+0x7c/+0x86`).
`TEXT`'s `SET` is the corpus's mode selector (every site passes 0 or 1: one pass, or nine outline
passes); the ink comes from the font struct (`0x5b35a0+4`). The matrix's `text_after_image` row records
`SET=1`; other values do not occur in the corpus (0.474 would lay nine passes at `±SET`, 2014 three
at `SET−10`, so no glyph lands on either build). Each vector records the return value, the real ID lookups, every dispatcher/kernel call
with its register arguments and source buffer, and the final layer dimensions, buffer pointer,
transparency flag and pixel sample.

Wrapper-layer findings that the kernel vectors cannot show:

- `COPY2` with `X/Y/X2/Y2` **resizes the target to the region** and copies that region (A 4×4,
  region (1,1)–(2,2) → B becomes 2×2 with A[5],A[6],A[9],A[10]). Without a region it copies the whole
  image into a new independent buffer; rewriting the source buffer or rebinding `FILE` leaves the copy
  unchanged. Coordinates are clamped before dispatch as described in §7.3; the complete-handler vectors
  produce compact 1×2 and 1×1 outputs for the two out-of-range probes, not raw reversed-region dimensions.
- `RESIZE` maps X=left, X2=right, Y=top, Y2=bottom; positive expands with `(128,128,128,0)` fill,
  negative crops and shifts the retained pixels (e.g. X=−1,X2=+1 rotates the content left and fills
  the right column grey).
- `SIZE2` with ID2 uses A as input and B as output; equal output dimensions reuse B's buffer and still
  overwrite its pixels. With `img+0x99=1` and a shrink, the dispatcher reuses B's allocation and still
  runs the kernel (4×4 → 2×2 samples A[0],A[3],A[12],A[15]).
- `SIZE` (kw 20) and `SIZE4` (kw 23) update the target dimensions and allocation, but their setup
  returns before the row worker when `0x5966f4 == 0`; the new buffer keeps its `0xCC` prefill. Worker
  execution itself is covered by the direct-entry vectors (default-path and kernel suites). The
  `SIZE`…`SIZE5` family copies the source layer's `img+0x7e` transparency flag to the target (or
  leaves it unchanged when source and target are the same layer), replacing any previous target flag
  (`cgact_command_vectors.json` `size_flag_copy_set` / `size_flag_copy_clear`).
- `CGACT` with coordinates but no operation is a no-op: the handler looks ID up, clamps the
  coordinates to the layer internally and returns 0 (`cgact_command_vectors.json`
  `clamp_without_operation`); with an operation present the coordinates stay raw
  (`raw_reversed_region_with_operation`). The port reports it as a verbose no-op.
- `MERGE` / `MERGE2` treat ID as source and ID2 as target, blend only `(X,Y)` through the target's
  right/bottom edges, and ignore X2/Y2. Transparent source pixels leave the target unchanged; with
  target alpha 128 and source alpha 128 the first pixel is `(149,86,56,192)`.
- `RECTPAINT` (52) fills RGB from SET with alpha 255; `RECTPAINT2` (53) rewrites only alpha from SET's
  low byte; `RECTPAINT3` (54) writes SET's RGB and alpha byte. With a non-opaque SET alpha, a normal
  RECTPAINT2/3 sets `img+0x7e`; a reversed region writes no pixels but RECTPAINT2/3 still set the
  flag, while RECTPAINT leaves it clear. A fully opaque RECTPAINT3 (`SET` alpha 255) clears the flag.
- `TRANSITION` reads ID=A, ID2=B, ID3=target, leaves A and B unchanged and writes the blended result
  into the target. SET=127 selects f=128, which takes the `pavgb` path and yields `(128,0,128)` for
  A=(0,0,255), B=(255,0,0); the scalar `pmulhw` formula alone would give 127.
- `ROTATION[SET=90]` on a 3×3 source produces the documented `[3,6,0, 2,5,0, 1,4,0]` first-channel
  pattern. MEIDO/SAIDO/AKARUSA/REVERSE all allocate a new buffer and write the tone-op result.
- Fixed priority is real at command level: `SIZE + MERGE2 + COPY2` calls only the SIZE dispatcher.
- `TEXT` selects the ID layer without touching other layers. `BNO=1` with DRAWMODE 0 writes the full
  8×8 cell with the font slot's ink `(3,2,1)` and black background; `SET` does not override that ink.
  Out-of-bounds cells still reach the rasteriser and the blit entry, but the blitter's bounds check writes
  nothing; image pixels outside the cell are preserved.

### 7.3c Render boundary vectors [U]

`reverse/evidence/render_boundary_vectors.json` (21 cases) closes the small-size and edge-coordinate
cases the keyword matrix does not cover:

- `RESIZE` (−1,−1,−1,−1) on 3×3 → 1×1 center; (−1,0,−1,0) → 2×2 top-left; (1,−1,1,−1) shifts the
  content down/right and fills the old border; (2,−2,0,0) keeps a 3×3 canvas with only x=2 retained.
- `ROTATION` keeps the canvas size for non-square images: 2×3 at 90° leaves only the mapped pixels and
  leaves the rest at the allocator fill (`0xCC` in the harness), i.e. undefined, not transparent;
  180° is the exact reversal; 270° mirrors 90°.
- `SIZE2` 1×1→2×2 replicates the single pixel; 2×2→1×1 returns the top-left source pixel (fx=fy=0);
  2×2→2×2 is the identity.
- `RECTPAINT` clips negative and overhanging regions to the layer bounds; a reversed region writes
  nothing. `RECTPAINT2` with alpha 255 leaves `img+0x7e` clear; alpha 128 sets it even for a reversed
  region. `RECTPAINT3` writes SET's RGB with SET's high byte as the alpha (`cgact_pixels.tsv`
  `rectpaint3_*`: 0, 255 and 128 from `SET` 0x00020304 / 0xff030201 / 0x7f030204); it sets the flag
  unless that alpha byte is 255 (fully opaque), which clears it.
- `COPY2` on the same layer resizes that layer to the region; an overhanging region is clipped to the
  source bounds; a reversed target region yields degenerate dimensions (0xffffffff × 0xfffffffe here)
  instead of a fault, while the same-layer reversed case faults.

### 7.3d Command-level pixel vectors for every corpus pixel operation [U]

`reverse/evidence/cgact_pixels.tsv` (97 cases, `reverse/scripts/run_cgact_pixels.py`) runs the real
`CGACT` entry `0x426fd4` with the real decoder on synthetic layers and records the operated layer
buffer, in the configuration the Windows build really runs in: CPUID reports MMX/SSE/SSE2, the yscfg
switches `0x59604c/0x596050` are on (CPU level 3, pavgb `SIZE4`, threaded `SIZE2`), and the worker
pool is up (`0x5966f4 = 1`). The setups publish a job id at `0x791464` (`0x0b` nearest, `0x15`
bilinear, `0x29` box filter, `0x65–0x68` compositor) and signal `SetEvent`; the thread loop
`0x41cb08` runs `0x41d5ec` / `0x41d2f8` / `0x41cffc` / the compositor workers. The harness stubs
`SetEvent`/`WaitForSingleObject` so the worker runs synchronously, exactly as `uc_compositor` does
for the compositor. The `cgact_matrix_vectors.json` rows `size_*_worker_gated` run with the worker
gate off (`0x5966f4 = 0`: the new allocation keeps its prefill) and the `size2_*` rows through the
direct kernel with the SSE byte cleared; these are harness configurations, the worker path itself
being `cgact_pixels`' business.

| Group | Cases |
|---|---|
| `COPY2` (90 sites) | full, cropped (`X/Y/X2/Y2`), negative origin, with `SX/SY` (dispatches `SIZE`, `priority_size_over_merge_copy`) |
| `RECTPAINT`/`2`/`3` (82) | region, no region, reversed, clipped, negative origin, alpha 0/128/255, and every partial-region form (§7.7) |
| `RESIZE` (24) | expand, left/top/right crop, diagonal, shrink |
| `SIZE` (43) | self up/down/same/wide, ID→ID2, ID2 of other size, source region, non-integer ratios, 5×4→3×3 |
| `SIZE2` (9) | self, ID→ID2, region, downscale, the `FX+FY+FX2+FY2+FSX+FSY` corpus form at two sizes, plus a 16-case sweep of fractional hundredth starts (§7.8a) |
| `SIZE4` (2) | self, ID→ID2 |
| `MERGE`/`MERGE2` (24) | opaque, source alpha 128, transparent source, per-pixel alpha ramp, layer alpha |
| `MEIDO`/`AKARUSA`/`SAIDO` (24), `REVERSE` (4) | SET 0/32/128/200/255 |
| `TRANSITION` (1) | SET 0/63/127/128/200/255 onto a third target layer |

The same 97 cases executed on `game/euphoriaHD.exe` produce identical rows
(`cgact_pixels_game.tsv`, §15.1b). `CGACT[ID=A COPY2=1]` without `ID2` is rejected with engine error
`0x18bb0`. The Rust consumer
(`capture::tests::cgact_pixels_match_0474_unicorn_vectors`, `gpu_…` ignored) replays each command
through `CG`/`CGACT` and reads the buffer back through a `COPY2` snapshot: soft 97/97, wgpu 97/97.
Writing this consumer found and fixed three divergences: partial `RECTPAINT` regions were dropped as
unimplemented (24 corpus sites), the `RESIZE` fill was transparent black in `yu-render` instead of
`0x80808000` (§7.7b), and the fractional `FX/FY` start of `SIZE2` was rounded away (§7.8a).

### 7.3e Screen COPY2 timing [U]

`reverse/evidence/screen_copy_timing_vectors.json` (`run_screen_copy_timing.py`; the game build
`screen_copy_timing_vectors_game.json` is leaf-identical, 3/3, every hook address through
`game_map`) runs the real compositor and CGACT handler on one scene — root `:/W0` (layer set, 4×4)
with `D` (E=0, z −1), `BG` (opaque red, z 0) and `FG` (alpha 128, z 1) — and records every handler
step by entry address:

- A CGACT whose ID is a layer set resolves ID, flushes the pending E/A of the root tree, marks the
  set's canvas fully dirty and composes the set **synchronously** with `in_dl = 1` before it resolves
  ID2 and runs the pixel operation (`classify, lookup, flush, compose(in_dl=1), classify, lookup,
  copy2`); the frame-end compose at `0x408662` passes `in_dl = 0`. The composed node keeps
  `img+0x7e = 1 − in_dl`: the frame-end compose leaves the root's flag at 1, the CGACT compose at 0
  (the root's flag does not take part in its children's composition).
- After `CG[ID=FG E=0]` (pending E only) the screen copy `CGACT[ID=':/W0/' ID2=D COPY2=1]` copies the
  composition **made inside the command after the flush** — red, FG hidden — whereas the frame-end
  buffer still holds the purple blend; a `RECTPAINT` on FG is copied the same way, and a second
  COPY2 after an explicit compose gives the same pixels. The screen copy never reads the frame-end
  buffer.
- Port: `apply_cgact` flushes the pending E/A for a trailing-slash ID and `capture_screen_snapshot`
  composes the screen from the state at that point
  (`screen_copy_reads_the_command_time_composition_after_the_flush` replays the `hide_fg` case: FG
  is flushed before the snapshot and the snapshot's draw order excludes it).

### 7.4 Image-op dispatcher `FUN_00429f19` [S, U]

`op` in `AL`; `flag` in the dispatcher argument block is "has second layer" (`ID2`/`ID3`/`ID4`
paths). `run_p3_dispatcher.py` executes the real dispatcher (`0x429f19` SDK, `0x4299a1` game) through
the command pipeline for all 27 cases on both builds (27/27 identical, zero differing
leaves; `reverse/evidence/p3_dispatcher_vectors.json`). Recorded dispatch ops: 1 AKARUSA, 2–5
BLUR..BLUR4, 6 COPY, 7 COPY2, 8 DIFFUSION, 9 HORIZONTAL, 10 MEIDO, 0x11 MONO, 0x12 MOSAIC, 0x13–0x15
RASTER..RASTER3, 0x16 RECTPAINT family, 0x19 REVERSE, 0x1B SAIDO, 0x23 VERTICAL, 0x24 SEPIA,
0x25 WHIRLPOOL.

- **Allocation formula and buffer lifecycle**: the self path allocates a new buffer of
  `4*w*h + 4*w + 4` bytes (`0x429fdf`: `(4*h + 4) * w + 4`; 4×4 → 84 bytes, a 2×2 region → 28,
  4×2 → 52 and 2×4 → 44 — the non-square cases `alloc_4x2` / `alloc_2x4` / `copy2_region_4x2` tell
  `w` from `h`), runs the kernel, frees the old
  buffer, and publishes the new one (`old_buffer_freed=true`, `buffer_replaced=true`,
  `published_new_buffer=true`). The earlier static formula `w*h*4 + 8 + h*(w*4)` is superseded by
  the measured allocation sizes. `WHIRLPOOL` additionally allocates two 16-byte scratch buffers
  (`allocation_sizes=[84,16,16,32]` for a 4×4 layer).
- **In-place ops**: in the self path, MONO (`0x11`) and `RECTPAINT`/`RECTPAINT2`/`RECTPAINT3`
  (dispatcher op `0x16` with `mode=1/2/3`) mutate the target buffer with no allocation
  (`allocation_sizes=[]`, `old_buffer_freed=false`, `buffer_replaced=false`,
  `published_new_buffer=false`). RECTPAINT2 changes only alpha to the low byte of `SET`
  (`SET=0x80123456` → alpha `0x56` = 86); RECTPAINT writes opaque `SET` RGB; RECTPAINT3 writes the
  `SET` RGB and alpha (`0x80` = 128).
- **COPY / COPY2**: dispatched with `flag=1`, source `ID=A`, target `ID2=B`. `COPY` copies the source
  pixels into the target with an 84-byte allocation for 4×4; `COPY2` produces the same result;
  `COPY2` with a 2×2 region (`X=1 Y=1 X2=2 Y2=2`) publishes a 2×2 target (28-byte allocation) and
  leaves the 4×4 source unchanged.
- **Materialisation**: every executed op writes pixels at command time and the resulting buffer has
  no reference to a file or texture (the layer keeps its mask/file-name metadata separately).

### 7.5 MERGE / MERGE2 kernels [S, U]

Per-row calls from `0x435ac4` (MERGE: `dst` = ID layer, `src` = ID2 layer... precisely: the target
buffer is written in place, source read from the other layer; both rows are addressed before the
call = read-before-write). Kernel choice by layer alpha (`img+0x78`, 0x100 = opaque):

| Command | Source alpha | Kernel | Arguments |
|---|---|---|---|
| MERGE | 256 | `0x4025e4` | (dst, src, width*4) |
| MERGE | S ≠ 256 | `0x402514` | (dst, src, S, w) |
| MERGE2 | 256 | `0x402444` | (dst, src, **D**, w) — destination alpha pre-scaled |
| MERGE2 | S ≠ 256 | `0x402340` | (dst, src, D, S, w) — exact `idiv`, truncating |

Integer formulas (a scalar reference implementation of these exact formulas reproduced the real
kernels on 22 540 input combinations with zero mismatches; vectors in §7.5):

```
T1[d][s] = floor(d*s/255)          T2[a][s] = floor(256*s/a)  (a = 0 → 0)
core(dst, src, d'):  Aout = (d' + As − T1[d'][As]) & 0xFF           ; low byte, no clamp
                      Cout = Cd + ((Cs − Cd) * T2[Aout][As]) >> 8    ; arithmetic shift = floor, low byte
0x4025e4 : core(dst, src, Ad)
0x402514 : w = ((As − T1[Ad][As]) * S) >> 8 ; Aout = (Ad + w) & 0xFF ; Cout = Cd + ((Cs − Cd) * (T2[Aout][As] * S) >> 16) & 0xFF
0x402444 : d' = (Ad * D) >> 8 ; core(dst, src, d')
0x402340 : a1 = (Ad*D) >> 8 ; t = ((As+1)*a1) >> 8 ; w = ((As − t)*S) >> 8 ; Aout = (a1 + w) & 0xFF
           den = Aout + 1 ; delta = ((Cs − Cd) * S) >> 8 ; Cout = Cd + trunc(delta*As / den)  (low byte)
```

Derived vectors (real kernel output, Unicorn) — edge alpha, wrap, transparent source:

| kernel | dst | src | D | S | official |
|---|---|---|---|---|---|
| 0x4025e4 | (50,60,70,0) | (200,100,50,1) | 256 | 256 | (200,100,50,1) — source copied when destination is transparent |
| 0x4025e4 | (50,60,70,128) | (200,100,50,128) | 256 | 256 | (149,86,56,192) — T2[192][128]=170; rechecked against the real kernel |
| 0x4025e4 | (50,60,70,255) | (200,100,50,255) | 256 | 256 | (200,100,50,255) |
| 0x402514 | (50,60,70,0) | (200,100,50,2) | 256 | 200 | **(28,122,38,1)** — 50+234 wraps to 28 (no clamp) |
| 0x402444 | (50,60,70,0) | (200,100,50,1) | 256 | 256 | (200,100,50,1) |
| 0x402444 | (50,60,70,255) | (200,100,50,255) | 256 | 256 | (200,100,50,255) |
| 0x402340 | (50,60,70,255) | (200,100,50,255) | 256 | 256 | (199,99,51,255) — direct dual-kernel probe; normal dispatch selects 0x402444 when S=256 |
| 0x402340 | (50,60,70,0) | (200,100,50,2) | 256 | 256 | (150,86,57,2) |
| 0x402340 | (50,60,70,128) | (200,100,50,128) | 128 | 128 | (134,82,59,112) |
| 0x402340 | (50,60,70,0) | (200,100,50,100) | 256 | 1 | **(50,60,226,0)** — 70−100 wraps to 226 |

The disputed opaque case is consistent with both formulas. Normal `0x402444` dispatch computes `d'=255`,
`Aout=255`, `T2[255][255]=256`, hence `Cout=Cs=(200,100,50)`. A direct five-argument call to `0x402340`
instead computes `den=256`; for blue, `50 + trunc(150*255/256) = 199`, with the same truncation giving
99 and 51 for green/red. The 199/99/51 vector therefore tests the dual-alpha kernel directly and must
never be attached to the normal opaque-source MERGE2 path.

`yu-gfx::surface::merge::tests::matches_22540_unicorn_vectors` now reads
`reverse/evidence/merge_golden_full.tsv` directly: all 20 540 rows that the dispatch can reach are
bit-exact; the 1 960 `0x402340` rows with `S == 256` are direct five-argument probes of the dual-alpha
kernel that no command selects (the dispatch takes `0x402444` for `S == 256`) and are counted separately.

`engine/crates/yu-gfx/src/surface/merge.rs` implements the exact formulas above, including low-byte
wrapping and the dedicated opaque-source MERGE2 path (`matches_22540_unicorn_vectors`).

The common Euphoria case (opaque source layer, 21 MERGE2 sites in `es_font.yst`) is the S=256 path:
`T1[255][255] = 255`, so MERGE gives alpha 255; the kernels store colour bytes without clamping
(low-byte wrap).

### 7.5a Extreme 32-bit intermediates [S, U]

`0x402514` computes `w = T2[Aout][As] * S` with a 32-bit `imull`, then a colour `delta * w` with another
32-bit `imull` before `sar $16`. With S=65535, Ad=2, As=1 the vector reaches `T2=256`, `w=16,776,960`,
and `delta*w` exceeds signed 32 bits. The real kernel output matches both the 64-bit mathematical model
and the model that first wraps to signed 32 bits: after `>>16`, the two differ only by a multiple of
65536, so the low BGRA byte is identical. The same invariant holds for all three extreme vectors in
`reverse/evidence/merge_overflow_vectors.json`. Implementations may use a wider intermediate; wrapping
the product before the final `>>16` produces the same observable byte.

Complete-command vectors in `reverse/evidence/merge_copy_vectors.json` close the wrapper layer (all
three identical on the game build, `merge_copy_vectors_game.json`: merge `0x435ac4 → 0x4355a4`,
merge2 `0x43605c → 0x435b44`, kernels `0x402444 → 0x4024c8` / `0x402340 → 0x4023c4`, the copy
kernel `0x42bc48 → 0x42b718`):

- Command direction is **ID source → ID2 target** for both MERGE2 and COPY2.
- Opaque MERGE2 selects `0x402444`. On a 4×4 target with X=1,Y=1,X2=2,Y2=2, source `(200,100,50,255)`
  overwrote target pixels 5–15 with that colour while indices 0–4 stayed `(50,60,70,255)`. The observed
  right/bottom extent reaches the layer edge; do not generalize it to an inclusive x2/y2 region.
- Source alpha 128 selects one `0x402340` call per row. With target `(50,60,70,255)` and source
  `(200,100,50,128)`, the first output `(87,70,65,254)` matches the dual-alpha integer formula.
- COPY2 produced an independent ID2 buffer from ID. Overwriting the source buffer, setting source
  refcount to zero and rebinding the same name to a new buffer all left the copy byte-identical.

### 7.6 TRANSITION / TRANSITION2 [U]

- `TRANSITION[SET=r]` (`0x436228`): `ID` = A, `ID2` = B, `ID3` = **target** (must already have a buffer;
  a missing target is dereferenced without a guard); region from X/Y/X2/Y2; `f = min(SET,255) + 1`.
  The kernel `0x402a48(dst, A, B, f, count)` runs one call per target row (`count = target_width *
  4`, so the geometry follows the target, not the sources). Its MMX pair loop has three branches:
  `f < 128` → `A + ((B−A)*f >> 8)` (`pmulhw`, floor), `f == 128` → `pavgb`, `(A+B+1) >> 1`,
  `f > 128` → `B + ((A−B)*(256−f) >> 8)`; the scalar tail pixel of an odd-width row always uses
  the first form. Evidence `reverse/evidence/cpu_blend_transition.tsv` (real handler, red over blue
  for every SET 0..256 and a translucent pair, on 1x1 / 2x1 / 3x1 targets): `SET = 127` gives
  `127` on a 1x1 or 3x1 target and `128` on the MMX pairs (the pair value applied to a scalar
  pixel). The alpha channel is blended like the colours.
  Written in place, target transparency flag set. Port: `yu-render::soft::imageop::transition_pixel`
  with the row/tail geometry and the target-sized output. Used once in Euphoria
  (`es_sprite.yst` L7612).
- `TRANSITION2` (`0x4363f4`; `p0_transition2_vectors.json`, identical on the game build in
  `p0_transition2_vectors_game.json` — kernel `0x435eec`, builder `0x43635c`, blend loop `0x436254`,
  table `0x768e00`): four layers — `ID` = A, `ID2` = B, `ID3` = mask, `ID4` = target. The result is
  written into ID4 with its transparency flag set; A, B and the mask layer stay unchanged, the
  target's former pixels and alpha take no part, and a missing ID3 or ID4 is a null dereference.
  `SET` = `r` gives `f = 256 − min(r, 255)` in 32 bits (`0x43649a`): `f == 256` → copy A, `f ≤ 1` →
  copy B; a negative `r` gives `f > 256` and runs the builder like any other value. Otherwise per
  pixel `factor = T[mask byte 0]` (the mask pixel's blue byte), `factor ≤ 1` → B, else
  `out = B − ((B − A) · factor >> 8)` per channel including alpha (arithmetic shift of the signed
  product, `0x436758`). `0x436860(eax = f, edx = SET2)` builds `T`; ID4's alpha plays no role and an
  omitted `SET2` equals `SET2 = 0`. `SET2 == 256` exactly is a hard threshold — `T[i] = 0` for
  `i < min(r, 255)`, `256` from there, `T[0]` included — and with a negative `r` its fill also
  writes `0x100` into the `−r` ints before the table. Every other `SET2`, values above 256 included,
  runs `T[i] = min((i·SET2)/2 + (SET2/2)·f + f − 128·SET2, 255) + 1` in 32-bit arithmetic with the
  upper clamp only: a negative entry stays negative and the pixel loop copies B for every weight
  ≤ 1. With `SET2 = 0` the table is the constant `f + 1`, a plain `A → B` blend by `r/256` that
  ignores the mask; `SET = 1, SET2 = 300` gives `T[0] = 106`. The suite compares the builder's
  table for eight `(SET, SET2)` pairs, three sweeps and a 1440-case grid (`SET` −50…256 × `SET2`
  absent/0/3/64/128/255/256/300 × six mask bytes × three A/B pairs) through the port's
  `yu-render::soft::imageop::transition2_into` (`transition2_weight_table`,
  `transition2_pixel`). Not used by Euphoria.

### 7.7 RECTPAINT family [S, U]

`0x42ba64`, in place, region X..X2 / Y..Y2 inclusive:
mode 1 (`RECTPAINT`): `px = (colour & 0xFFFFFF) | 0xFF000000`; mode 2 (`RECTPAINT2`): `px[3] = colour`
(alpha only); mode 3 (`RECTPAINT3`): `px = colour`. The transparency flag (`img+0x7e`) follows the
command (`reverse/evidence/rectpaint_flag_vectors.json`, real handler on a 2x2 layer with the flag
initially clear and set — all 14 cases identical on the game build, `rectpaint_flag_vectors_game.json`,
`0x42ba64 → 0x42b528` with the flag at `img+0x86`; port `state.rs::paint_flag`): `RECTPAINT` leaves it untouched;
`RECTPAINT2` with alpha 255 clears it when the whole layer is covered and sets it for a partial
region; `RECTPAINT2` with any other alpha and `RECTPAINT3` with an alpha byte below 255 set it;
`RECTPAINT3` with alpha 255 (fully opaque) clears it. `state.rs::paint_flag` applies exactly this
rule (RECTPAINT leaves the flag alone).

Executed boundary cases (`render_boundary_vectors.json`): negative and overhanging regions are clipped
to the layer bounds, a reversed region writes no pixels, `RECTPAINT2` with alpha 255 leaves the flag
clear and alpha 128 sets it (even for a reversed region), and `RECTPAINT3` writes SET's alpha byte
(0 for the corpus's `SET` values) and sets the flag unless that alpha byte is 255, which clears it.

**Partial regions [U]** (`cgact_pixels.tsv` `rectpaint2_*`, the common corpus form `SET+Y+Y2+RECTPAINT2`
at 24 sites): an absent edge is the buffer bound — `X` defaults to 0, `X2` to `w−1`, `Y` to 0, `Y2` to
`h−1` — and then both edges are clamped into `0..size−1` before the inclusive loop. A region entirely
before the buffer (`X=-5, X2=-3`) still paints the first column, one entirely beyond it
(`X=5, X2=9` on width 4) paints the last, a reversed region paints nothing. The port had rejected
partial regions as unimplemented; `rect_paint_precheck` accepts them and `paint_axis`
(`yu-gfx/src/surface.rs`) applies the engine clamping (the shared `clip_axis` keeps its semantics for
copy/resize regions). Two further port deviations were closed against `render_boundary_vectors.json`
(`paint_flag_boundary_regions_match_0474_vectors`, `boundary_vectors_match_the_handlers`): a reversed
region was still rejected by the precheck as unsupported (the engine runs the command, writes nothing
and still applies the flag rule), and the "whole layer covered" test for the RECTPAINT2 alpha-255 flag
only accepted an absent region, whereas an explicit `(0,0)-(w-1,h-1)` region also counts
(`rectpaint53_0_0_3_3_set0000ff` → flag 0); `region_covers_whole` now decides for the command path
and the image log. The same file pins RESIZE `(X, X2, Y, Y2)` deltas, SIZE2 degenerate sizes and the
2×3 rotation canvas through `apply_resize` / `bilinear` / `apply_new`, and the COPY2 region window
(same layer, overhang clipped to the source, 1×1). One documented deviation remains: a reversed COPY2
region (`X2 < X`) does not fault in the engine but stores the wrapped size `w = h = 0xfffffffe`
(`x2 - x + 1` as u32); the port produces a 1×1 copy of the clamped corner. No corpus site uses it.

### 7.7b RESIZE and the `0x99` virtual-resize flag [S, C, M]

- `RESIZE` (kw 37, `FUN_00437019`, handler call at `0x428ea4`/`0x428ed7`) treats X/X2/Y/Y2 as
  **relative left/right/top/bottom border deltas**, not an absolute rectangle. It allocates a canvas of
  `(old_w+X+X2) × (old_h+Y+Y2)`: positive values expand that side, negative values crop it. It fills the
  canvas with transparent grey, copies the retained old rectangle, frees the old buffer, updates w/h and
  dirties the layer. The SDK manual's example X=10,Y=20,X2=−30,Y2=−40 means left +10, top +20, right
  −30, bottom −40, matching the machine code. All 24 corpus sites (`es_button.yst` ×12,
  `es_sprite.yst` ×12) use `RESIZE=1`.
- **The fill operand is a memory load, not an immediate colour.** The relevant SDK instructions are:

  ```asm
  4370cb  movl %esi,%edx             ; edx = new_h
  4370cd  imull 0x48(%esp),%edx      ; edx = new_h * new_w
  4370d2  addl %edx,%edx
  4370d4  addl %edx,%edx             ; byte_count = new_w * new_h * 4
  4370d6  pushl 0x596738             ; value = DWORD DAT_00596738
  4370dc  pushl %edx                 ; byte_count
  4370dd  movl 0x38(%esp),%edi
  4370e1  pushl %edi                 ; dst = new buffer
  4370e6  calll *0x5b3488            ; fill32, normally 0x4019a0
  ```

  `DAT_00596738` contains **`0x00808080`** in the SDK file; game `DAT_00597738` contains the same value.
  Fixed in `yu-render` (`soft/imageop.rs::apply_resize` and the wgpu resize pass in `wgpu/plan.rs`
  cleared the new canvas to transparent black); pinned by `cgact_pixels_match_0474_unicorn_vectors`
  and `resize_follows_official_geometry`.
  `fill32(dst, byte_count, value)` at `0x4019a0` reads those three stack arguments at entry offsets
  `+4/+8/+0xc`, writes `byte_count/8` pairs of dwords with `movq`, then one final dword when
  `(byte_count/4) & 1`. Thus every added pixel is BGRA `(128,128,128,0)`.
- Internally `0x437019` receives `(X,X2,Y,Y2)` after three register shadow slots and directly computes
  `new_w=old_w+X+X2`, `new_h=old_h+Y+Y2`; there is no absolute-region conversion. Copy helper
  `0x437280` starts the source at `max(-X,0),max(-Y,0)` and the destination at `max(X,0),max(Y,0)`,
  clipping the old right/bottom edges by X2/Y2. Thus expanding left/top shifts the old image right/down;
  cropping left/top removes old leading pixels. If any delta is positive the transparency flag is set;
  an all-nonpositive crop inherits the source flag.
- Unicorn executed the real `0x437019`, `0x437280`, `0x4019a0` and `0x401780` with only allocation,
  freeing and dirty-rectangle hooks. Expanding 2×2 to 4×3 with `X=0,X2=2,Y=0,Y2=1` produced exactly:

  ```text
  input BGRA:  (10,20,30,40)       (50,60,70,80)
               (90,100,110,120)    (130,140,150,160)
  output BGRA: (10,20,30,40)       (50,60,70,80)       (128,128,128,0) (128,128,128,0)
               (90,100,110,120)    (130,140,150,160)   (128,128,128,0) (128,128,128,0)
               (128,128,128,0)     (128,128,128,0)     (128,128,128,0) (128,128,128,0)
  ```
- **`img+0x99` has exactly one writer in the whole binary**: the `CG` handler's `REMALLOC` keyword
  (`kw 28`, `0x4211c5–0x42122d`, value via `0x4217e0`). `RESIZE` never touches it. In the SIZE-family
  dispatcher, `0x99 == 1` with ID2 and both dimensions shrinking selects buffer reuse: no allocation,
  free or pointer publication occurs, and w/h are updated after the operation. The mode-specific kernel
  **still writes into the reused buffer**; see the Unicorn counterexample in §7.8a.

### 7.8 Per-pixel tone ops (dispatcher, new buffer) [S, U]

All take `SET` (MEIDO/SAIDO/AKARUSA: 128 = neutral, byte per channel for MEIDO), alpha copied unchanged:

- `MEIDO` (`0x42ef58`): three 256-entry LUTs built per channel `v` of `SET` (B/G/R bytes) with
  `hi = max(v−128,0)`, `lo = max(128−v,0)`: `lut[x] = x + (((255−x)*hi) >> 7) − ((x*lo) >> 7)`, stored
  as the low byte (no clamp). A 1,036-pixel Unicorn differential (`p0_tone_kernel_vectors.json`) matches
  this scalar model exactly (the whole tone-kernel differential — MEIDO, AKARUSA, REVERSE, SAIDO — is
  identical on the game build, `p0_tone_kernel_vectors_game.json`: `0x42ef58 → 0x42ea28`,
  `0x42bdd8 → 0x42b8a8`, `0x42fc00 → 0x42f6d0`, `0x42fce8 → 0x42f7b8`); the port's `apply_meido`
  and WGSL `transform.wgsl` mode 3 implement this formula.
- `AKARUSA` (`0x42bdd8`): `out = clamp(c + SET − 128, 0, 255)` for the whole `SET ∈ 0..256` domain;
  1,036 pixels verified. On a sub-region with `x0 > 0` the original reads the alpha byte from column
  `x0−1` (an original indexing quirk; the port keeps alpha from the correct column).
- `REVERSE` (`0x42fc00`): `out[c] = 255 − c`, alpha preserved; 1,000 pixels verified. The same `x0 > 0`
  sub-region alpha-column quirk applies.

**SAIDO is fully decoded.** SDK `0x42fce8`, game `0x42f7b8` (306 normalized instructions identical).
For each BGRA pixel, `gray = floor((B+G+R)/3)`, `d[c] = c−gray`, and all shifts are arithmetic:

```text
SET < 128:  out[c] = c + ((gray−c) * (128−SET) >> 7)
SET ≥ 128:  a = SET−128; gain = a
            trial[c] = c + (a*d[c] >> 7)
            if trial[c] > 255: gain = min(gain, trunc((255−c)*128 / d[c]))
            if trial[c] < 0:   gain = min(gain, trunc(−c*128 / d[c]))
            out[c] = c + (d[c]*gain >> 7)
out alpha = source alpha
```

The single `gain` for all three colour channels is intentional: it clips at the first channel boundary
instead of independently clamping each channel. The division cases are only reached with a nonzero
matching `d[c]`; division truncates toward zero. A 1,000-case random scalar differential had zero
mismatches. For input BGRA `(10,100,250,7)`, real-kernel outputs are: SET 0 → `(120,120,120,7)`,
127 → `(10,100,248,7)`, 128 → `(10,100,250,7)`, 129 → `(9,99,251,7)`, and 200/255 → `(6,99,254,7)`.
The CGACT front end accepts SET 0…256 (unsigned check at `0x427ea7`). Corpus data-flow review closes
the actual range: all 86 compiled calls to `es.CM.SD.SET` pass either 32 or 128 (43 each), the global
default is 128, and there are no writes through `es.SP.SD.SET` or `es.EF.COM.SD`. Each of the seven
SAIDO sites is guarded by `SD != 128`. Consequently normal compiled Euphoria reaches SAIDO only with
**SET=32**. Source review adds one important qualification: both `@L.SD` and `@es.EF.SAIDO` are covered
by the `SAVE[DNO=+71]` slot and restored by `LOAD[DNO=+71]`. The only active compiled writer is
`es.CM.SD.SET`, whose 86 call sites pass 32/128. A command-level experiment also confirmed those and
SET=200 reach the real decoder. Because LOAD restores the saved integer without applying a range
check, there is no code-level proof that every official save contains only 32/128; a runtime save trace
would be required. Therefore the high branch must remain in the full-compatibility implementation even
though 32 is the only demonstrated gameplay value.

### 7.8a SIZE / SIZE2 allocation and sampling [S, U]

The shared dispatcher is SDK `0x430838`, game `0x430308`. At the complete CGACT entry, SX/SY are the
**absolute output pixel dimensions**: SX=SY=4 produced 4×4, while SX=SY=200 produced 200×200; they are
not percentages. SIZE uses mode 10; SIZE2/3/4/5 use `20/30/40/50 + their keyword value`, respectively.
Thus ordinary SIZE2=1 is mode 21, while the game's SIZE4=4 is mode 44. With no ID2 it always allocates
a new output. With ID2, ID is the input and ID2 is
the output: equal output dimensions reuse ID2's own buffer; different dimensions allocate and replace.
If output `img+0x99 == 1`, ID2 is present, and **both** dimensions shrink, the dispatcher reuses the
output allocation and skips free/pointer publication, but still calls the mode-specific kernel and then
updates w/h. Unicorn proved the write: a 2×2 input `(10,20,30,40),(50,60,70,80)/(90,100,110,120),
(130,140,150,160)` scaled through SIZE2 into a REMALLOC output whose 4×4 allocation initially contained
bytes 0…63 changed its first 16 bytes to those four input pixels, retained bytes 16…63, kept the same
buffer pointer, and set logical size to 2×2. Thus “REMALLOC means pixels untouched” is false.

`SIZE` nearest (`0x40fc74` / game `0x40ffcc`) uses 16.16 steps
`step_x = trunc(((x1−x0+1)<<16)/dst_w)`, `map[i] = (i*step_x)>>16`. Worker `0x41d5ec` zero-fills
leading/trailing out-of-range columns and all out-of-range rows; there is no edge clamp. Repeating the
last column for 1024→1025 is only a consequence of the truncated step mapping index 1024 to 1023.

`SIZE2` coordinates and output sizes are in hundredths. Let `rx=x2−x`, `dw=100*out_w`,
`den=(dw−100)` with zero replaced by 100, and `f=trunc((x % 100)*256/100)` using C signed remainder
and division. If `dw < rx`, use `a=f,b=0`; otherwise `a=0,b=f`. Then:

```text
map_x[i] = trunc(rx * (i*256+a) / den) + b       (same independently for y)
ix = x/100 + (map_x[i] >> 8); fx = map_x[i] & 255
```

**Fractional starts [U]** (`cgact_pixels.tsv` `size2_fx_*`, kernel test
`hundredth_starts_match_the_0474_worker`): `x`, `x2` above are hundredths of a pixel and the
engine keeps the fraction — `f = trunc((x % 100) · 256 / 100)` weights `a` when `dw < rx` and `b`
otherwise, `ix = x/100 + (map >> 8)`, every division truncating toward zero. On an 8×1 source with
`B = 30·i`, output 1×1 with `rx = 100`: `FX` 0/10/20/30/40/50/60/70 → `B` 0/2/5/8/11/15/17/20;
output 3×1: `FX` 0 → 0/15/30, 33 → 9/24/39, 50 → 15/30/45; `rx = 200`, output 1×1: `FX`
0/25/50/75 → 0/15/30/45. Rounding the region to whole pixels first only agrees with this by
coincidence. The two corpus sites (`es_sprite.yst` L8160,
L8183) feed `FX/FY/FX2/FY2/FSX/FSY` from sprite variables, so fractional starts are the normal
case there; `yu-gfx::surface::scale::bilinear_hundredths` implements the mapping and both
renderers materialise this form through it (`scale_region_hundredths`; the wgpu planner uploads
the CPU result instead of sampling).

The direct kernel (`0x41004c`, game `0x4103a4`) and threaded setup/worker
(`0x410c34` + `0x41d2f8`, game `0x410f8c` + worker) have **different rounding**. For source pixels
`p00,p01,p10,p11` and each BGRA channel independently:

```text
Direct/default:
  h0 = floor((p00*(256−fx) + p01*fx) / 256)
  h1 = floor((p10*(256−fx) + p11*fx) / 256)
  out = floor((h0*(256−fy) + h1*fy) / 256)

Threaded worker:
  out = floor((p00*(256−fx) + p01*fx)*(256−fy) / 65536)
      + floor((p10*(256−fx) + p11*fx)*fy / 65536)
```

The first form comes from `psrlw $8` after each horizontal `paddusw`, followed by the vertical multiply
and final shift (`0x410b4f–0x410b75`). The second uses two `pmulhuw` operations and `paddusb`.
RGB and alpha use exactly the same arithmetic. The direct formula matched all 36 boundary-weight
vectors and 500 additional random four-pixel/weight cases. The threaded formula matched every pixel
of the 3×3→5×4 differential below. The dispatcher at `0x430bc5–0x430c61` selects threaded when
`[0x5b34ec] != 0 && [0x59604c] != 0`; otherwise it uses direct. Both bytes are 1 in the normal modern
configuration, so the Windows visual reference is the threaded path.

**Port strategy:** Switch has no x86 CPUID, so make the choice deterministic. The default compatibility
profile uses the threaded SIZE2 formula and the pavgb SIZE4 `r=2` formula to match ordinary modern
Windows execution. The direct/divide variants remain available only under an explicit legacy profile;
they must not be selected from host CPU features, because their 1-pixel differences are observable.

For these one-pixel direct vectors, `p00=(10,20,30,40)`, `p01=(50,60,70,80)`,
`p10=(90,100,110,120)`, `p11=(130,140,150,160)`:

| fx | output at fy=128 | fy | output at fx=0 |
|---|---|---|---|
| 0 | `(50,60,70,80)` | 0 | `(10,20,30,40)` |
| 1 | `(50,60,70,80)` | 1 | `(10,20,30,40)` |
| 127 | `(69,79,89,99)` | 127 | `(49,59,69,79)` |
| 128 | `(70,80,90,100)` | 128 | `(50,60,70,80)` |
| 254 | `(89,99,109,119)` | 254 | `(89,99,109,119)` |
| 255 | `(89,99,109,119)` | 255 | `(89,99,109,119)` |

For a two-dimensional vector, generate source pixel `i` in row-major order as
`(B,G,R,A)=((37i+11)&255,(73i+7)&255,(29i+101)&255,(53i+23)&255)`. Direct 3×3→5×4 output is:

```text
(11,7,101,23)    (29,43,115,49)    (48,80,130,76)   (66,116,144,102)  (85,153,159,129)
(84,152,158,128) (102,103,172,154) (121,55,187,181) (139,91,201,122)  (158,128,216,64)
(158,213,131,149)(134,121,145,175)(110,30,160,202)  (128,66,174,143)  (147,103,189,84)
(233,189,19,85)  (123,97,33,111)   (14,6,48,138)    (32,42,62,164)    (51,79,77,191)
```

Direct 5×4→3×3 output (20 generated source pixels) is:

```text
(11,7,101,23)   (85,153,159,129) (159,43,217,235)
(160,170,190,36)(106,60,120,142) (52,78,178,248)
(54,78,24,50)   (128,224,82,156) (202,114,140,6)
```

For the 3×3→5×4 case, threaded output differs at flattened indices 5, 7, 10, 11, 12, 13 and 14,
respectively: `(84,152,157,127)`, `(121,54,187,181)`, `(158,212,131,149)`,
`(134,121,146,176)`, `(110,29,159,201)`, `(128,67,174,143)`, `(146,103,189,84)`.
Both paths produce these out-of-range vectors with the four-pixel source above:

| Region / output | BGRA rows |
|---|---|
| X=−100,X2=100, 2×2→3×1 | `(0,0,0,0), p00, p01` |
| X=0,X2=200, 2×2→3×1 | `p00, p01, (0,0,0,0)` |
| Y=−100,Y2=100, 2×2→1×3 | `(0,0,0,0) / p00 / p10` |
| Y=0,Y2=200, 2×2→1×3 | `p00 / p10 / (0,0,0,0)` |

### 7.8b SIZE4=4: the integer box filter actually used by Euphoria [S, U, C]

Strict packet decoding shows that **both corpus sites pass SIZE4=4**, not 1: `es_eris.yst` pc332/L782
and `es_system.yst` pc184/L434. The dispatcher adds 40 to that value, so the actual path is mode 44:
setup SDK `0x40ca40`, game `0x40cd90`; worker SDK `0x41cffc`, game `0x41d4e0` (232 normalized
instructions identical). Setup splits output rows across workers when `DAT_005966f4 > 0`; with no
workers it returns without processing.

Startup routine `0x403254` computes a CPU level from `0x5b34ec/0x5b34f0` and configuration bytes
`0x59604c/0x596050`. Level ≤1 installs the divide kernel `0x40171c` at `0x5b34cc`; level ≥2 installs
the MMX2 `pavgb` kernel `0x4016d8`. Executing `0x403254` with configuration bytes (0,0), (1,0) and
(1,1) installs `0x40171c`, `0x4016d8` and `0x4016d8` respectively (`default_paths.json`); with host
CPU detection and both configuration bytes set, the routine reaches level 3.

Dynamic path checks (`reverse/evidence/default_paths.json`; identical on the game build,
`default_paths_game.json` — setups `0x410c34 → 0x410f8c`, `0x41004c → 0x4103a4`, worker
`0x41cffc → 0x41d4e0`, job block `+0x1da0`, the divide / pavgb helpers byte-identical at the same
addresses) execute the real SIZE2 dispatcher and the real SIZE4 worker into a probe at the kernel entry: CPU feature 0 selects `0x41004c`, feature 1 selects
`0x410c34`; a `0x5b34cc` value of `0x40171c` reaches the divide kernel and `0x4016d8` reaches pavgb.
The Switch port therefore has a concrete deterministic contract: default to the threaded SIZE2 and
pavgb SIZE4 paths, matching normal modern-Windows execution, with legacy paths only under an explicit
profile.

The worker derives one integer ratio from width only and applies it to both axes:

```text
r = trunc(src_w / dst_w)
source block for output (x,y) = (X + x*r, Y + y*r) through (r−1,r−1)
out channel = sum(block channels) / (r*r)       ; signed division truncates toward zero
```

X2/Y2 and source height do not determine the ratio. There is no clipping, boundary clamp or zero fill:
leftover odd rows/columns are ignored when the output is smaller, while excessive output dimensions
read beyond the source allocation. `r=0` (including 3×3→5×4) reaches division by zero; it is not an
upscaler. Same-size and any case where truncating width division gives `r=1` copy a top-left-aligned
1×1-block grid. Generic `r!=2` accumulation is signed 16-bit wrapping before division and low-byte
storage. Alpha uses the same average as RGB.

The actual half-size case `r=2` calls a dedicated four-pixel row kernel through `0x5b34cc`. Its two CPU
variants have different rounding:

```text
0x40171c: out = floor((p00+p01+p10+p11)/4)              ; unpack, paddusw, psrlw $2
0x4016d8: out = avg_up(avg_up(p00,p10), avg_up(p01,p11)) ; two pavgb stages
          avg_up(a,b) = floor((a+b+1)/2)
```

For one channel with source values `(0,0,0,3)` in row-major 2×2 order, the first returns 0 and the
second 1. All four channels are processed identically. In 1,000 random 2×2 BGRA inputs, 999 produced at
least one channel difference between the paths. Thus a port must select the intended original CPU path;
a single “average 2×2” description is insufficient.

Using source `p(i)=(i,10+i,20+i,30+i)`, the `0x40171c` path gives these worker-level vectors:

```text
3×3→5×4: x86 divide-by-zero fault (r=0), no pixel result
5×4→3×3: p0  p1  p2 / p5  p6  p7 / p10 p11 p12       (r=1)
4×4→2×2: (2,12,22,32)  (4,14,24,34)
         (10,20,30,40) (12,22,32,42)                  (r=2)
5×5→2×2: (3,13,23,33)  (5,15,25,35)
         (13,23,33,43) (15,25,35,45)                  (r=2; source column/row 4 unread)
3×3→2×2: p0 p1 / p3 p4                                  (r=1)
```

All allocation/same-size/REMALLOC decisions remain those of the shared dispatcher in §7.8a. The corpus
uses exact half-size requests, so `r=2` is the required game path; the generic overflow and out-of-bounds
cases are documented to prevent presenting this filter as a general safe resampler.

### 7.8b1 SIZE4=1 (mode 41): partial 2×2 supersampler, unused by Euphoria [S, U]

This subsection applies only to SIZE4=1. The mode-41 kernel is SDK `0x4325f4`, game `0x4320cc`
(726 normalized instructions identical).
It only executes when `out_w <= region_w && out_h <= region_h`; an upscale returns without writing the
destination. For `k=0…2*out_n−1`, its subpixel maps are:

```text
map_n[k] = ((trunc(k*65536/(2*out_n)) * region_n) >> 8)
```

For every written output `(x,y)`, take the four source samples at map pairs `(2x,2y)`, `(2x+1,2y)`,
`(2x,2y+1)`, `(2x+1,2y+1)`. For each sample and channel:

```text
h0 = p00 + ((p01−p00)*fx >> 8)
h1 = p10 + ((p11−p10)*fx >> 8)
sample = (h0 + ((h1−h0)*fy >> 8)) & 255
out = (sample00 + sample01 + sample10 + sample11) >> 2
```

Alpha is not special. The scalar reference matched all written pixels for 5×4→3×3, 6×5→4×4,
3×3→3×3 and 8×8→5×5. Out-of-range leading/trailing rows and columns are zero-filled, but the main
loops only write `x < out_w−1` and `y < out_h−2`. **The last column and last two rows are left
unwritten**, and an upscale leaves the whole destination unwritten. These bytes retain the allocation's
previous contents; they have no fixed official BGRA value. `U` below means untouched, not a colour.

Using linear source `p(i)=(i,10+i,20+i,30+i)`, Unicorn with destination prefill `0xCC` produced:

```text
3×3→5×4: every one of the 20 pixels = U
5×4→3×3: (1,11,21,31) (3,13,23,33) U
         U             U             U
         U             U             U
```

This behaviour must be represented explicitly in tests; initializing a new buffer and claiming those
bytes are an official transparent-black result would invent semantics.

### 7.8c ROTATION=1 (one static Euphoria site) [S, U, C]

`ROTATION=1` selects wrapper mode 11 (`0x429b28–0x429b48`), then SDK nearest kernel `0x434a64`,
game `0x434544` (1,190 normalized instructions identical). `0x433c20` is mode 12 and is not the game
site's kernel. The wrapper `0x4337f4` / `0x4332cc` preserves the source w/h, allocates or reuses a same-
size destination, copies all four BGRA channels, and sets transparency when `angle % 180 != 0`.

SET is an **integer degree**; fractional script values are truncated toward zero by the evaluator before
this handler. The kernel computes `angle = C_remainder(angle,360)`, `theta=angle*3.1415926535/180`,
`s=trunc(65536*sin(theta))`, `c=trunc(65536*cos(theta))` with x87 `fsincos/fistp`. Before every
`fistp` the kernel sets the x87 control word's `0xC00` bits, so these and all corner conversions below
truncate toward zero; Ghidra's generic `ROUND` label must not be read as round-to-nearest. With `cx=w/2`,
`cy=h/2` (integer division), fixed-point sampling is:

```text
base_x = cx*65536 + s*cy − c*cx
base_y = cy*65536 − cx*s − c*cy
sx = (base_x + c*x) >> 16
sy = (base_y + s*x) >> 16       ; base_x−=s and base_y+=c after each row
copy source[sy*w+sx] only when 0<=sx<w and 0<=sy<h; otherwise leave the destination pixel untouched
```

Positive non-cardinal angles do **not** evaluate that formula over the full canvas. The original uses
quadrant-specific scanline spans and zero-fills both sides. To reproduce them, define floating-corner
points with the x87 operations in the kernel's own order (the process control word selects 53-bit
precision control, i.e. IEEE-double rounding after every operation — §15.7) and truncating conversion:

```text
P0=(trunc(cx−cos*cx+sin*cy),             trunc(cy−sin*cx−cos*cy))
P1=(trunc((w−cx−1)*cos+cx+sin*cy),      trunc((w−cx−1)*sin+cy−cos*cy))
P2=(trunc((w−cx−1)*cos+cx−sin*(h−cy−1)),trunc((w−cx−1)*sin+cy+cos*(h−cy−1)))
P3=(trunc(cx−cos*cx−sin*(h−cy−1)),      trunc(cy−sin*cx+cos*(h−cy−1)))
A(Q)=Q.x+1+trunc((h−Q.y)*(−s)/c)  B(Q)=Q.x+1+trunc((−Q.y*c+h*c)/s)
C(Q)=Q.x+2+trunc((h−Q.y)*(−s)/c)  D(Q)=Q.x+2+trunc((−Q.y*c+h*c)/s)
```

For each row, use the current y components of the named pair, clamp start to at least zero and end to
at most `w−1`, copy only for `start <= x < end`, and increment the pair's y components after the row:

| Angle | Start | End (exclusive) | Pair advanced |
|---|---|---|---|
| 0…90 | `max(C(P0),D(P2))` | `min(B(P0),A(P2))` | P0,P2 |
| 90…180 | `max(C(P1),D(P3))` | `min(B(P1),A(P3))` | P1,P3 |
| 180…270 | `max(D(P0),C(P2))` | `min(A(P0),B(P2))` | P0,P2 |
| 270…360 | `max(D(P1),C(P3))` | `min(A(P1),B(P3))` | P1,P3 |

At exactly 90° or 270°, start=`max(w/2−h/2,0)`, end=`min(w/2+h/2,w−1)`, again with `x<end`.
At 0° the kernel row-copies the source; at 180° it fully reverses both axes. A negative C remainder
enters no writing branch, leaving the new destination allocation untouched.

The exact write order is linear-memory `memset(row,0,start*4)`, then the `start <= x < end` sampling
loop (including its no-write out-of-bounds cases), then `memset(current_output_ptr,0,(w−end)*4)`.
The second pointer is `row+end*4` only when the loop ran; otherwise it remains `row+start*4`. This
matters for even-sized 90°/270° images and for spans extending past a row: untouched bytes and later
overwrite order are observable. A scalar model implementing this order matched the real kernel for
**4,380 cases**: 3×3, 4×4, 5×5, 7×7, 4×6, 6×4, 8×8, 9×5, 12×12, 2×3, 1×1 and 5×2 for every integer angle
0…359 plus −45, −1, 360, 450 and 725. The checked compact output is in
`reverse/evidence/rotation_vectors.tsv`, produced by `reverse/scripts/run_rotation_vectors.py`, which
runs the kernel with the process control word (§15.7); the game build's kernel (`0x434a64 → 0x434544`)
produces the identical table (`rotation_vectors_game.tsv`): under Unicorn's reset word `fsincos` collapses
sin 45° and cos 45° onto one value, the corner bound `trunc(cx − cos·cx + sin·cy)` of a square source
becomes `cx` instead of `cx − 1`, and the 4×4/5×5/7×7 45° vectors draw nothing. `yu-gfx::surface::rotation::apply`
is an f64 transliteration of the same operation order and is bit-exact on all 4,380 vectors
(`matches_unicorn_vectors`, the soft and wgpu `CGACT ROTATION` pipelines in `yu-engine`). The only
libm-dependent inputs are `sin`/`cos` of `angle·3.1415926535/180`, which matched x87 `fsincos` for every
integer angle; a libm that differs in the last bit could still flip a `trunc` at a symmetric boundary.

Unicorn vectors use source `p(i)=(i+1,i+11,i+21,i+31)` and `0xCC` prefill (`U`=untouched):

```text
3×3, 0°:    1 2 3 / 4 5 6 / 7 8 9                    (each digit denotes its full BGRA tuple)
3×3, 90°:   3 6 0 / 2 5 0 / 1 4 0                    (last column really is zero)
3×3, 180°:  9 8 7 / 6 5 4 / 3 2 1
3×3, 45°:   all nine pixels = (0,0,0,0)
3×3, −45°:  all nine pixels = U
5×5, 45°:   only (x,y)=(3,2),(2,3),(3,3),(2,4) are copied from source indices 12,11,17,15;
            every other output is (0,0,0,0)
4×4, 45°:   only (x,y)=(2,3) is copied from source index 9; every other output is (0,0,0,0)
```

In top-left CPU-buffer coordinates the 90° vector is counter-clockwise (source top-right becomes target
top-left). The SDK manual calls its ROTATION=1/SET=30 example clockwise; the executable mapping above,
including its omitted edge pixels, is the authority for this port.

The sole corpus site is `es_sprite.yst` pc5335/L7677. Strict packet decoding gives
`SET = int16(360) * int32(1,000,000) − @RZ`, corresponding to the SDK ERIS source
`CGACT[ID=$L1 ROTATION=1 SET=360*1000000-@RZ]`. The handler evaluates this expression directly and the
kernel takes the C remainder modulo 360; there is **no additional divide by one million** and no
48° constant involved.

The site is guarded by `_DXMODE == 0 && RZ != 0`. Source review shows that RZ is not a constant:
`es.EF.COM.RZ` writes `@L.RZ` from effect parameters, and `SAVE[DNO=+48]`/`LOAD[DNO=+48]` preserve it
(static source review; no dynamic RZ/SAVE vector exists).
The default is zero and no direct compiled `GOSUB es.SP.RZ.SET` call was found, but effect-driven writes
and saved values mean static corpus analysis **cannot prove the site unreachable**. ROTATION therefore
remains in scope, with the 4,380-case differential and formulas above as the implementation contract.
The exact RZ value range requires a real effect/script trace; do not substitute an assumed constant.

### 7.8d Reachability boundary [U, C]

`reverse/evidence/reachability_vectors.json` executes the real kernels at the disputed input
boundaries (identical on the game build, `reachability_vectors_game.json`). The harness compares every SAIDO output against the independent scalar formula above
rather than only recording it, and asserts the rotation identities:

- SAIDO on the 4-pixel input `(10,100,250,7),(200,50,0,200),(0,128,255,255),(255,255,255,1)`:
  SET=32 → `(92,115,152,7),(112,74,62,200),(95,127,159,255),(255,255,255,1)`;
  SET=128 is the identity; SET=200 → `(6,99,254,7)` for the first pixel. All 12 channel outputs match
  the scalar reference, and the three SET values produce three distinct outputs.
- ROTATION through `0x434a64`: SET=0 and 360 are the identity, 180 is the exact row/column reversal,
  and 45/90/270 produce three distinct outputs (45° leaves the tested 2×2 region fully transparent,
  matching the documented "defined regions only" behaviour).

This is code evidence that the kernels accept and correctly process those inputs. It is **not** a
runtime trace proving an official scenario supplies them.

Combined with the compiled setter scan and persisted SD/RZ slots, the defensible conclusion is:
32/128 and RZ=0 are the only demonstrated gameplay values, while high SAIDO and nonzero ROTATION
remain reachable-by-state and must not be deleted from the compatibility profile. Absolute
non-reachability cannot be claimed without a full official trace.

### 7.9 `CGACT[TEXT]` and `CGINFO` [S, U]

- **`BNO` (kw 56)** simply sets the current font slot `DAT_005b353c = value` (`0x403660`, called at
  `0x429ac6` before the TEXT loop); it does not select a different blitter. All slots use the GDI/DIB
  path in §7.9a. There is no pre-baked `fnt_s*` atlas source in these binaries or the game VFS. All 9
  corpus sites (`es_sprite.yst` L847–L1168) use `BNO=1, TEXT=1` to print sprite numbers onto
  `:W2/TX01–03`; slot 1 is configured by FONT commands in that script. At pc614/L815 those commands set
  `ANTIALIASING=0` and `BOLD=0`; the styles feeding these nine writes use equal fill colours and do not
  select DRAWMODE. Initialisation `0x45c1cb` sets **DRAWMODE=0**. Complete-command Unicorn vectors with
  an 8×8 controlled DIB show that this default writes the **whole cell**: zero DIB bits become the fill
  colour `(3,2,1,255)`, while one bits become the background `(0,0,0,255)`. Optional DRAWMODE=1 writes
  only zero-bit ink with alpha 255 and leaves non-ink destination pixels unchanged. Neither mode performs
  source-over blending.
- **Coordinates and bounds [U]:** TEXT is outside the 12-keyword raw-region set, so X=-1 clamps to 0.
  An 8×8 cell at X=1 on an 8×8 destination is rejected as a whole; there is no partial right-edge write.
  Two one-byte glyphs at requested width 16 produced advances of 8, placing their ink at x=0 and x=8.
  SET=1 selects nine passes (eight directional outline passes plus fill); the blit order is
  x = +1, 0, −1 with y = −1, 0, +1 inside it, so the fill cell is the fifth pass and the four passes
  after it are (0,+1), (−1,−1), (−1,0), (−1,+1) (`bno_command_vectors.json` `outline.coordinates`;
  the port's `TextDraw::composite_offsets` follows it). **Port gap:** the engine rejects a cell that
  does not fit the layer as a whole (`0x405d88`: `x + size − 1 > w − 1` → no write); the port clips
  glyphs per pixel (§15).

- `TEXT` (kw 57): per-character loop at `0x428990` calling `0x405544` → `0x43d4c8` (GDI `TextOutA`
  into a per-font 1-bpp `size×size` DIB section, ink bounding box measured) → `0x405d88`/`0x4078f0`
  write the tinted glyph into `img->0x90 + (y*w + x)*4` (1 pass = fill, 9 passes = 8-direction outline + fill).
  Text is plain pixels in the layer buffer: later image commands overwrite it, COPY freezes it.
- `CGINFO[COLOR=1 ONMOUSE=x ONMOUSE2=y LET=v]` reads `img->0x90` at (x,y) (bounds-checked, −1 outside),
  returns `B | G<<8 | R<<16`; `CGINFO[TRIM=1 …]` scans every alpha byte for the bounding box. Both
  are **command-time CPU reads = barriers** for any deferred surface work.

### 7.9a FONT slots, glyph cells, styles and invalidation [S, U, C]

There are **8 font slots** (initialisation loop `0x403788`). FONT (`0x43c830`, game `0x43d3c8`) selects
a slot with BNO and an installed GDI face by NO/NAME (`0x403670` / `0x4036fc`). Its other keywords fill
LOGFONT/style fields. The handler has no file-loading call or atlas parameter. Character mapping is the
OS CP932 font mapping, not an engine row/column index. This closes the original “bitmap atlas” question:
such an asset format is absent; any pre-baked atlas used by the Switch port is a port-owned format and
must document its metrics separately rather than attributing them to YU-RIS.

`run_font_slots.py` (`font_slot_vectors.json`, both builds identical) runs the handler on the
replay oracle's startup state and GDI stubs: `FONT[BNO=n COLOR COLOR2]` (the corpus set) returns 0
with no GDI call, `BNO` plus a face number the enumeration does not hold reports error `0x45cb10`
code 101010 (`NO=0` with `BNO`, `SX`, `SY`, `BOLD`, `ANTIALIASING`, `COLOR`, `COLOR2`) or 101240
(`NO=2` alone), `TEXT[OUTPUTMODE=n]` returns 0 without an error, and `CG[ID MIPMAP TEX]` returns 0
with no error (the D3D texture settings are stored on the layer and have no soft-renderer effect).

Each slot owns a LOGFONT, HFONT, compatible HDC and a **single `size×size` 1-bpp DIB section**, created
in `0x43d819`. For each character, `0x43d4c8`:

1. Ensures the slot's GDI objects match the requested face/height/cell/bold parameters.
2. Clears the DIB to `0xFF`, selects font/bitmap, sets black text on the white DIB, and calls
   `TextOutA(0,0)` with length `char_width_table[first_byte]+1` (one or two CP932 bytes).
3. Scans zero bits as ink when the selected face is proportional, stores cell width/height in
   `0x7e0848[slot]` / `0x7e0868[slot]`, and returns those metrics to the text loop.

The proportional flag comes from `LOGFONTA.lfPitchAndFamily & 3` in the enum callback `0x403621–0x403640`:
FIXED_PITCH gives 0; DEFAULT/VARIABLE_PITCH give 1. For a fixed-pitch face the metric rule is explicit:

```text
advance = requested_width / (3 − encoded_character_length)
        = requested_width/2 for one byte, requested_width for two bytes
cell_height = requested_height
```

For a proportional face the engine scans the DIB ink bounds and uses
`min(requested_width, ink_metric_x/4+4)` and `min(requested_height, ink_metric_y/4+4)` in the metric
block `0x43d63c–0x43d6a5` (positive integer division). This is the original advance/cell rule; there is no
separate atlas advance table. TextOutA starts at cell `(0,0)` and the engine has no independent baseline
record. Ordinary line pitch/height comes from the text context's metric arrays and the returned cell
metrics, not from a pre-baked row height.

The real metric scanner `0x43d4c8` was run with controlled DIB/WinAPI stubs. Requested width/height were
16/20 unless noted:

| Controlled input | Returned `(advance, cell height)` |
|---|---|
| fixed-pitch, one-byte character | `(8,20)` |
| fixed-pitch, two-byte character | `(16,20)` |
| proportional, ink pattern with extrema exercised | `(6,8)` |
| proportional, completely blank space cell | `(4,4)` |

The GDI-object preparer `0x43d819` was also executed with stdcall-correct stubs. The first parameter set
created DIB/DC/font objects; an identical second call returned 0 with **no WinAPI calls**; changing bold
rebuilt them and issued DeleteObject/DeleteDC first. Independent of that object-cache hit, every glyph
metric call cleared the DIB and invoked TextOutA again. Two writes through the same character address
therefore produced two rasterisations, closing the dynamic-string/cache-invalidation question without
claiming Windows font pixel equivalence.

Space, missing glyphs and half/full-width substitution have no engine special case in this path: GDI
performs the mapping/rasterisation, and the same metric branch consumes the result. Consequently Windows
font availability affects those pixels and proportional advances. The port deliberately uses its own
font stack and must test its chosen space/missing-glyph policy as a port contract.

Fill/outline colour and alpha are applied only when writing `img+0x90`: `0x405554` chooses one fill pass
or eight directional outline passes plus fill; `0x405d88` / `0x4078f0` implement solid/gradation colour,
source-cell row limits and all-or-nothing destination-cell bounds checks. Thus FONT colour/gradation/outline
changes affect the next glyph write, without modifying existing pixels until that write. PageClear and
later image operations retain their separate semantics.

`0x43d819` caches **GDI objects**, keyed per slot by glyph-pointer/face parameters, requested sizes,
bold flag and enumerated face index. A key change deletes and recreates HFONT, HBITMAP and HDC. A cache
hit does not skip glyph rasterisation: the DIB is still cleared and TextOutA still runs for every
character. Therefore editing string contents at the same address cannot expose a stale glyph-bitmap
cache. Script FONT changes take effect on the next glyph; no additional atlas-generation barrier exists.

## 8. Rendering: dirty rectangles and presentation [S]

`FUN_00408320` walks up the parent chain and unions each ancestor's **own image rectangle** into that
ancestor's dirty rect; it does not propagate the child's dirty sub-rectangle. `FUN_00426b68` marks the
node and its **ancestors** dirty (it also walks `+0x10` upward), not its descendants. The D3D9 side only
uploads/presents (`FUN_0040d040` sampler states + `DrawPrimitiveUP`, `Present` in `0x411ff4/0x41adb8`).
Every pixel decision happens at command time on CPU buffers; the frame is mostly composition.

### 8.1a Dirty-rect propagation vectors [U]

`reverse/evidence/render_dirty_vectors.json` executes the real `0x408320` / `0x426b68` with synthetic
layer trees. Image dirty state is `+0x04` counter, `+0x28/+0x30/+0x38/+0x40` (x0,y0,x1,y1 as i64),
`+0x48` valid and `+0x4a` subtree flag.

| Case | Observed |
|---|---|
| child (2,3) 4×4 inside an 8×8 parent | parent rect (2,3)–(5,6), valid=1, subtree=1, counter=1 |
| child (6,6) 4×4 overhangs the 8×8 parent | parent rect (6,6)–(9,9): the rect is **not clipped** to the parent size |
| child starts at x=8 (outside) | no update at all; valid/subtree stay 0 |
| child starts at x=−2 | negative origin is kept: (−2,1)–(1,4) |
| two children | each level unions the rectangles |
| grandparent chain, parent at (2,3) 16×16 | parent gets the child rect (1,1)–(4,4); grandparent gets the **parent's own bounds** (2,3)–(17,18), not the child rect |
| parent entirely outside the grandparent | grandparent is skipped, parent still updated |
| `0x426b68` on the parent | parent `+0x4a=1` and dirty valid=1; child remains clean |

For the wgpu port this means: ancestor dirty areas are full layer bounds, not the changed sub-rectangle;
clamp the accumulated rectangle at upload/draw time; and treat `0x426b68` as “touch self and ancestors”,
not as a subtree invalidation.

### 8.1 Blend modes (`MODE`) in the presenter `FUN_0040d040` [S, U]

`reverse/evidence/render_state_vectors.json` (`run_render_states.py`) executes the real presenter with
a stubbed D3D9 device for MODE 0–9 and records the `SetRenderState`/sampler/texture-stage calls;
`render_state_table.tsv` (same suite) holds the SRCBLEND/DESTBLEND/BLENDOP triple per mode and is read
mechanically by `yu-gfx` (`layer.rs::blend_factors_match_0474_presenter_states`, MODE 4/8 issue no
states and the port renders them as Normal).

The per-layer draw reads the mode byte (`img+0x7f`) and programs D3D9 render states (`SetRenderState`,
vtable +0xe4). In D3D9: `SRCBLEND = 0x13`, `DESTBLEND = 0x14`, `BLENDOP = 0xab` (ADD=1, SUBTRACT=2,
REVSUBTRACT=3, MIN=4, MAX=5; blend factors ZERO=1, ONE=2, SRCCOLOR=3, INVSRCCOLOR=4, SRCALPHA=5,
INVSRCALPHA=6, INVDESTCOLOR=10). The fixed-function table is:

| MODE | Name (manual) | SRCBLEND | DESTBLEND | BLENDOP | Colour result (ignoring alpha modulation) | Vertex alpha modulated? | Port (CPU compositor semantics, §8.2.3) |
|---|---|---|---|---|---|---|---|
| 0 | 通常 Normal | SRCALPHA (5) | INVSRCALPHA (6) | ADD (1) | standard α blend | yes | identical |
| 1 | 加算 Add | SRCALPHA (5) | ONE (2) | ADD (1) | `dst + src·src_alpha` | yes | identical |
| 2 | 減算 Subtract | **ZERO (1)** | **INVSRCCOLOR (4)** | **REVSUBTRACT (3)** | **`dst·(1 − src)`** | yes | this D3D9 form (explicit contract, §8.2.5) |
| 3 | 乗算 Multiply | ZERO (1) | SRCCOLOR (3) | ADD (1) | `dst·src` | yes | `lerp(dst, dst·src, tex_a·layer_a)` |
| 5 | スクリーン Screen | INVDESTCOLOR (10) | ONE (2) | ADD (1) | `dst + src·(1 − dst)` | yes | `lerp(dst, screen, tex_a·layer_a)` |
| 6 | 比較(明) Lighten | ONE (2) | ONE (2) | MAX (5) | `max(dst, src)` | yes | `lerp(dst, max, tex_a·layer_a)` |
| 7 | 比較(暗) Darken | ONE (2) | ONE (2) | MIN (4) | `min(dst, src)` | yes | `lerp(dst, min, tex_a·layer_a)` |
| 9 | 除外 Exclusion | INVDESTCOLOR (10) | INVSRCCOLOR (4) | ADD (1) | `src·(1 − dst) + dst·(1 − src)` | yes | `lerp(dst, excl, tex_a·layer_a)` |
| 4, 8, 10–18 | 除算 / 差分 / 比較(明・暗以外) / 覆い焼き… | **pixel-shader path** (CreatePixelShader `0x414614`, per-mode vertex/pixel shader table) | — | — | shaders not extracted [?] | vertex alpha forced `0xFF000000` (modes 100 and 98 are in the modulated set) | pixel shaders |
| other / 100 / 98 | — | SRCALPHA (5) | ONE (2) | ADD (1) | `dst + src·src_alpha` | yes (100, 98) | — |

When a mode uses a shader, `FUN_0040d040` also selects a vertex/pixel shader variant from a
`mode`-derived range switch (`sVar1` ranges 2–3, 4–7, 8–15, 16–31, 32–63, 64–127, 128–255, `0x414614`
creates the pixel shader).

Executing `0x40d040` against a fake device records exactly the table above for modes 0, 1, 2, 3, 5, 6,
7 and 9: `(SRCBLEND, DESTBLEND, BLENDOP)` are `(5,6,1)`, `(5,2,1)`, `(1,4,3)`, `(1,3,1)`, `(10,2,1)`,
`(2,2,5)`, `(2,2,4)` and `(10,4,1)` (`render_state_vectors.json`). Modes 4 and 8 set none of these
states and take the shader path. Each tile is submitted with `DrawPrimitiveUP(TRIANGLESTRIP, 2, data,
0x54)` — two triangles (four vertices), stride 84. The function issues `SetPixelShader(0)`, but no
`SetSamplerState` (`0x114`), `SetFVF` (`0x164`) or `SetVertexDeclaration` (`0x15c`) call appears; those
must be set by the surrounding device setup.

The same log carries the texture stages (`SetTextureStageState`, vtable +0x10c; the game's state enum
is 1 COLOROP · 2 COLORARG1 · 3 COLORARG2 · 4 ALPHAOP · 5 ALPHAARG1 · 6 ALPHAARG2, values are the D3D
constants) and `TEXTUREFACTOR` (state 60). MODE 0: stage 0 `SELECTARG1(TEXTURE)`, alpha
`MODULATE(TEXTURE, TFACTOR)`, stage 1 and 2 DISABLE, factor `a << 24` (the layer alpha only).
MODE 1: same stage 0 with alpha `MODULATE(TEXTURE, DIFFUSE)`, no factor write. MODE 2: stage 0
`MODULATE(TEXTURE, DIFFUSE)` for colour and alpha, no factor. MODE 3 / 5: stage 0
`MODULATE(TEXTURE, DIFFUSE)`, alpha MODE 3 `SELECTARG1(TEXTURE)` (arg 2 written as DIFFUSE but
unused) / MODE 5 `MODULATE(TEXTURE, DIFFUSE)`; stage 1 `MODULATEALPHA_ADDCOLOR(CURRENT, TEXTURE)`,
alpha `SELECTARG1(CURRENT)`; MODE 3 writes factor `0xFFFFFFFF`, MODE 5 none. MODE 6: stage 0 as
MODE 5, stage 1 DISABLE, no factor. MODE 7: as MODE 3 but stage 1 arg 2 is TFACTOR, factor
`0xFFFFFFFF`. MODE 9: stage 0 as MODE 5, stage 1 DISABLE, no factor. `yu-gfx::BlendMode::fixed_state`
is asserted against every row (`fixed_pipeline_states_match_0474_presenter_vectors`); the model's
stage-1 colour op for Normal and stage-0 alpha op for Multiply match this log.

**Corpus usage [C]:** 36 `CG` sites in Euphoria specify `MODE` (7 distinct static keyword sets):
literal sites set `MODE=0` (`es_button.yst` L3105, `es_oprain.yst` L42–43, `es_sprite.yst`
L529/5847/5850–5851, `es_cgmode_bgv.yst` L425) and **`MODE=5`** (Screen, `es_opsnow.yst` L281–282,
with animated `A`); the remaining 26 sites read `MODE` dynamically from script variables in
`es_button.yst` and `es_sprite.yst`. No literal site uses shader-only modes (4, 8, 10–18).

### 8.2 CPU scene compositor, frame timing and sampler states [S, U]

#### 8.2.1 The real 0.474 render pipeline [S, U, C]

The binary imports only `Direct3DCreate9` and contains just two `DrawPrimitiveUP` sites (`0x40d735` under `CG[DXDRAW]` and `0x411afd` for final
full-screen presentation), while the Euphoria script corpus uses `DXDRAW` (`kw 13`) **0 times**. Full
disassembly of both SDK (2012) and game (`game/euphoriaHD.exe`, 2014) builds, verified dynamically under
Unicorn, resolves this completely:

1. **Main scene composition is a pure CPU multithreaded compositor**, entered every frame from the main
   tick `0x403f2c` [game `0x403fdc`]:
   - `0x41208c` (pre-tick bookkeeping)
   - `do { 0x404208 [0x4042b8]; } while ([0x7e06c0] != 0)` (VM scheduler, text step `0x404598`, WAIT)
   - `0x426c74 [0x426734]` (global E/A pending→live flush across the root tree)
   - 4-window loop calling `0x408618 [0x408968]` → **`0x421911 [0x421ecd]`** (recursive CPU scene compositor)
   - `0x412644 [0x41299c]` (frame pacing and next-frame skip flag `[0x5b3600]`)
   - `0x412748 [0x412aa0]` (fullscreen menu bar check)
   - 4-window loop calling `0x40f424 [0x40f780]` → `0x40f538` → `0x41127c` (uploads the single
     pre-composited CPU buffer of `window+0x124` via `UpdateSurface` and draws one full-screen quad;
     `game/yscfg.dat` dword[8] = 1 selects D3D9 present mode 2, with GDI `StretchDIBits` as fallback)
   - `0x412858 [0x412bb0]` (present FPS counter) → `0x412864 [0x412bbc]` (recursive dirty-state clear)
2. **Every layer group owns a CPU BGRA buffer (`img+0x90`)**:
   - `0x421911` scans siblings tail-to-head for a topmost opaque normal-mode occluder covering the dirty
     rect; if none exists, it zeroes the dirty rect and starts from the head (lowest Z).
   - Siblings are stored in ascending signed 64-bit Z order by `0x457c44` (strict `<` scan, so equal-Z
     nodes append at the tail). Updating `Z` via `CG` calls `0x429ecc [0x429954]`, which unlinks and
     re-inserts the node at the tail of its target Z bucket.
   - Groups (`node+0x30 != 0`) recurse in **post-order** with `in_DL = 1`, which forces
     `child_group->img+0x7e = 1 - in_DL = 0`. Consequently, a child group composites into its parent as
     an **opaque** surface (ignoring per-pixel alpha; modulated only by group `A` and optional `T/TID/TA`
     mask).
   - Blending dispatches worker thread `0x41cabc` jobs `0x65`–`0x68` (`0x41cf04 / 0x41cdc4 / 0x41cccc /
     0x41cb9c` [game `0x41d3dc / 0x41d290 / 0x41d18c / 0x41d054`]) through four CPU blend-kernel tables
     at `0x787560..0x787740` [game `0x789300..0x7894e0`] initialized by `0x453650 [0x454f2c]`

3. **No per-layer GPU transforms exist on the main path**:
   - `CG[TSX/TSY]` are never read by `0x42041c`.
   - `CG[FX..FPY]` (`img+0x1b0..0x1f0`) are consumed only by the unused `DXDRAW` path (`0x40d040`), and
     appear **0 times** in the Euphoria corpus (`reverse/evidence/corpus/cg_kw_sets.tsv`).
   - `CG[SX/SY]` are pixel canvas dimensions: on groups they resize/zero the group canvas and
     synchronously flush + re-compose; on normal image layers (`FILE+SX+SY`) they allocate an `SX×SY`
     canvas filled with `0xFF000000` and copy the decoded image 1:1 to the top-left corner.
4. **Sampler state is configured once at D3D device setup** (`0x4599f8` [game `0x45ba18`]): startup defaults
   (`DAT_005966e4=1`, `DAT_005966e8=1`, `DAT_007e01e0=0`) set `MAGFILTER=LINEAR`, `MINFILTER=LINEAR`,
   `MIPFILTER=POINT`, and `ADDRESSU/V=CLAMP` on stages 0–2, and apply only to final full-screen scaling
   in `0x41127c`.

#### 8.2.2 Synchronous Unicorn pixel oracle

Because `0x421911` operates purely on CPU BGRA buffers with zero D3D9/GDI calls, Windows VMs, Wine, and
apitrace are unnecessary for establishing rendering ground truth:

- **`reverse/scripts/uc_compositor.py`** loads the real 0.474 PE image into Unicorn, runs real startup
  initialization (`0x403254`, `0x453650`, `0x458cd5`), sets worker count `DAT_005966f4 = 1`, and replaces
  the Win32 `SetEvent` (`*0x56d23c`) and `WaitForSingleObject` (`*0x56d238`) IAT slots with a small
  synchronous x86 trampoline that saves scratch registers, supplies the job/index stack argument, and
  invokes the real worker (`0x41cf04 / 0x41cdc4 / 0x41cccc / 0x41cb9c`; also image workers
  `0x0b`/`0x15`/`0x29` in the oracle) inline.
- Arbitrary layer trees, Z updates, nested groups, clips, blend modes, and mask transitions run directly
  through the original machine code on macOS in under a second, producing 100% deterministic BGRA
  reference pixels and composition event traces.
- Rather than inventing a parallel external JSON scene schema, oracle vectors plug directly into the
  existing Rust `CompositorFrame` / `SoftRenderer` / `WgpuRenderer` test harness
  (`engine/crates/yu-gfx/src/state.rs`, `engine/crates/yu-engine/src/capture.rs`) and `matrix`
  differential suite.

Scope and non-goals for this layer:

- D3D9 texture tiling (`0x40b438`), `D3DFORMAT`, mip chains, `LockRect`, vertex strides, or
  `DrawPrimitiveUP` API call parity are out of scope.
- Unused `DXDRAW` (`0x40d040`), `FX..FPY`, `TSX/TSY`, `TRANSITION2`, `RID`, and pixel-shader blend modes
  4/8/10–18 (0 sites in Euphoria) are out of scope.
- Windows GDI glyph pixel equality and x86 MMX 2-pixel pair vs. odd-tail 1-LSB rounding quirks
  (`0x4020d4`, `0x401124`) are out of scope for the pure-Unicorn loop; approved external
  Windows/Wine reference frames or manual anchors are separate supplementary evidence (`RE-GOAL.md`
  Phase Ⅳ extension). Windows VM / Wine / apitrace screenshot differentials and official per-frame
  command counts are not part of deterministic Unicorn comparison.

**Phase Ⅳ replay harness approximations** (`reverse/scripts/run_p4_replay_oracle.py`, `uc_oracle.py`):
the recorded-trace oracle executes CG/CGACT/CGEND, `FONT`, and truthy `CGACT TEXT` through real
handlers over the root layer tree, with stdcall-correct IAT stubs for the GDI calls
(`SelectObject`, `TextOutA`, `CreateCompatibleDC`, `SetBkMode`, `CreateFontIndirectA`,
`CreateDIBSection`, `DeleteObject`, `DeleteDC`, `GetDC`, `ReleaseDC`, `SetTextColor`) and the
minimal Win32 helpers `WINDOWINFO` calls (`GetLocalTime`, `GetClientRect`, `GetWindowRect`,
`IsIconic`, `GetWindowLongA`). `TextOutA` writes a fixed `0xff` test DIB, so calls, layout, metrics,
and caches are structurally exercised while GDI glyph pixels stay unverified; replay reports
`gdi_text_commands`, `gdi_textout`, `gdi_calls`, and `gdi_init_calls`. `CGINFO` runs through its
real handler and its integer result is compared with the port's `query_result` line; the trace line
carries the port's cursor position (`pointer`, read from `GfxState::pointer` through
`GraphicsHost::pointer`), and the oracle sets the window cursor (`win+0x2ac/0x2b0`,
`Oracle.set_cursor`) before each `CGINFO`, so `COLOR` and `ONMOUSE`/`ONMOUSE2`/`ONMOUSE3` queries are
compared like the integer property queries (string results stay classified as `string-result` when
they occur); `WINDOWINFO` integer queries are replayed and compared; `FONTINFO` numeric style fields are replayed through the real handler and compared against the engine text context, while font enumeration fields remain `font-environment`; per-command graphics state (`gfx_state` with the full layer table, numeric text style, and image-buffer SHA-256 digests) is exported when `EUPHORIA_COMMAND_TRACE_STATE` is set (optionally limited by `EUPHORIA_COMMAND_TRACE_STATE_FRAMES`) and compared against the engine tree and buffers;
the ID classifier `0x40ccbc` runs for real with the start-up's path-special table installed
and names are byte-exact (trace strings `\u00XX` per byte, latin-1 engine strings, CP932 asset keys); missing
assets fall back to the engine 1×1 default
`(128,128,128,0)` via `ResidentAssets`; `EUPHORIA_PRELOAD_FILE` preloads NUL-separated trace asset keys
at boot; image jobs run synchronously with index 0; the kernel harness's 10-million-instruction cap per
call is lifted for the oracle (`Engine.max_instructions = 0`: a group `CGACT` composes every visible
child of the set before its operation, and the cap used to stop the handler inside that compose so that
the operation itself never ran); and end-of-frame snapshots are written after
render/bake; malloc/realloc/free use a harness bump allocator with exact-size free-list reuse and
released per-command `ARG_STR` buffers rather than the Windows heap (heap placements above
`0x80000000` are a known harness hazard and are kept out of the mapped working range). Frame
pixels are compared separately: `EUPHORIA_FRAME_DIGEST=<path>` makes the engine write per-frame
`frame/width/height/digest/rgb_digest` SHA-256 lines over the deterministic soft `last_surface`, and
`EUPHORIA_FRAME_DUMP_DIR` with `EUPHORIA_FRAME_DUMP_FRAMES` (`all` or a list) writes raw RGBA for
selected frames. `run_p4_replay_oracle.py --frame-digests` calls the real CPU compositor
(`0x421904` / game twin `0x421ec0`) on the root window and compares `rgb_digest`; mismatches can load
raw dumps (`--frame-raw-dir`) to report `diff_pixels` and the first differing coordinate. The oracle's
Pillow asset loader applies the engine's post-decode transparent-pixel normaliser (`0x426af0`, game
`0x4265b0`: `alpha == 0` pixels become RGB `(128,128,128)`), matching `decode_asset` in the port; the
compose path saves/restores root `+0x7e` and prefills the root buffer with opaque black
before composing, and `rgb_digest` ignores the root alpha byte
because the presented port surface is opaque. Frames from the first `CGACT TEXT` onward are classified
`pixel_not_comparable["gdi-text"]`, not pixel passes. Final both-build matrix results: `boot-title`
780/780, `title-config` 540/540 and `full-run` 540/540 strict frames match RGB digests on both builds;
the other 13 scenarios compare 917 frames each (remaining frames `gdi-text`): all 917 match on the
game build, and on the SDK build 127 frames (621–747) per scenario differ by the documented
SDK-vs-game kernel-build difference because the port soft renderer ships `KernelBuild::Game` (sampled
frames 621–625: 175–3970 pixels per frame, max delta 1, port one above the SDK oracle). The matrix
runs with zero faults, zero layer-table divergence, zero row divergence and zero query-value
divergence on both builds. Large
traces stay in the work directory under a retention policy. See `RE-GOAL.md` Phase Ⅳ and its harness-stub
inventory for the full effect on validation.

#### 8.2.3 Verified rules and port wiring

- **Main scene path is CPU software composition, not per-layer `DXDRAW`** (sequence as in §8.2.1). When
  `[0x5b3600] != 0`, VM and `0x426c74` still run while compose, present and dirty-clear are skipped;
  rerun flag `[0x7e06c0]` loops `0x404208` before `0x426c74` and `0x421911`; group `CG[ID='G/' SX=...]`
  synchronously runs `0x426c74` then `0x421911` inside `CG` (`render_frame_timing_vectors.json`,
  `ea_sequence_vectors.json`, `scheduler_vectors.json`); a layer-set CGACT runs the same flush and
  then composes the set with `in_dl = 1` before its operation (§7.3e).
- **Traversal, Z and reinsertion (`render_compositor_vectors.json`, every case also run on the game
  build as `render_compositor_vectors_game.json` — `run_render_compositor.py --game`; all structural
  results identical, the 7 differing leaves are pixels of the two kernels the 2014 runtime changed,
  `render_compositor_vectors_game_diff.json`):** `0x457c44` inserts siblings in
  ascending signed 64-bit Z with strict `<` (FIFO same-Z tie-break); `CG[Z=...]` calls `0x429ecc`
  [game `0x429954`] to unlink and re-insert at the **tail** of the target Z bucket (even when Z is
  unchanged). `0x421911` scans tail-to-head for a full-cover opaque `MODE=0` `A=256` `flag7e=0`
  occluder (skipping dirty-rect zeroing and lower siblings when found), skips `E=0`, `A=0`, `0×0`, and
  `TA=0` masked layers (an unsized layer set included: its children are not composed either, §7.1),
  and recurses post-order into child groups (`node+0x30 != 0`) with `in_DL = 1`,
  forcing `child_group->img+0x7e = 0` (opaque group composite into parent; modulated by group `A` and
  optional `T/TID/TA` mask; empty visible groups still clear/draw black; hidden `E=0` groups still
  refresh dirty child buffers before being skipped on parent). Port: `reinsert_z_tail` in
  `engine/crates/yu-gfx/src/state.rs` (unit test `cg_z_update_reinserts_at_tail_of_target_z_bucket`).
- **Coordinates, `FILE+SX+SY`, CPU blends and masks (`render_compositor_vectors.json`):** Child `(x, y)`
  are parent-local integer coordinates clipped by `0x4227c0` with sub-rect dirty preservation;
  `CG[TSX/TSY]` are unread and `FX..FPY` belong solely to unused `DXDRAW` (`0x40d040`, 0 Euphoria
  sites). Normal `CG[FILE+SX+SY]` allocates `SX×SY` filled with `0xFF000000` (opaque black) and copies
  the loaded buffer 1:1 top-left (for `FILE=''`, pixel `(0,0)` is `(128,128,128,0)` and all remaining
  pixels are `(0,0,0,255)`; port: G050h immutable Snapshot, `yu-gfx/src/state.rs`). Worker jobs
  `0x65–0x68` (`0x41cf04 / 0x41cdc4 / 0x41cccc / 0x41cb9c`) dispatch CPU blend tables
  `0x787560..0x787740`:
  The exact integer semantics of every kernel come from `reverse/evidence/cpu_blend_grid.tsv` /
  `cpu_blend_rows.tsv` / `cpu_blend_capture.tsv` (`run_cpu_blend_grid.py`, real compositor, MMX
  dispatch as on a modern CPU; reference model `reverse/scripts/blend_reference.py`, 0 mismatches on
  24 316 pixels) and from the same three probes on the game build (`*_game.tsv`,
  `run_cpu_blend_grid.py --game`, `evidence/cpu_blend_grid_game_diff.json`: 22 010/23 040 grid
  cells, 1 142/1 200 row pixels and 66/76 capture pixels identical, every difference in the two
  kernels below; port `yu-gfx/src/surface/kernels.rs` models both as `KernelBuild::{Sdk, Game}`
  and ships `Game`, consumed by `soft/render.rs`). Per row call
  `kernel(dst_row, src_row, A, w*4)`, slot `A>>8`, `A=0` schedules no job:
  - Scalar kernels: `d + ((T[d][s] - d) * eff >> 8)` (`sarl`); `T` = floor(d·s/255) (Multiply),
    d+s−T (Screen), d+s−2T (Exclusion), max/min (Lighten/Darken), |d−s| (Difference),
    min(255, s·255/d) with d=0→255 (Divide); Add uses `min(d+s,255)`, Subtract `max(s−d,0)`. Opaque
    (`flag7e=0`) scalar kernels touch all four bytes, per-pixel kernels (`flag7e=1`) B/G/R only with
    `eff = ((sa+1)*A) >> 8` (`sa+1` when `A>=256`); Difference at `0<A<256` truncates toward zero
    through a 16-bit table (`0x5ce67e`). Identical in both builds.
  - MMX (what the game runs; SDK 0.474 → game build where they differ): Normal opaque `A<128` =
    `d+((s-d)*A>>8)`, `A=128` = `pavgb (d+s+1)>>1`, `A>128` = `s+((d-s)*(256-A)>>8)` (same);
    Normal per-pixel `A<256` (`0x401d8c`, `e=(A·sa)>>8`): SDK `hi(s·e)+hi(d·(e^0xFF))` (weights
    sum to 255) → game `hi(s·(e+1))+hi(d·((e^0xFF)+1))` (sum to 256, like the scalar path); Normal
    per-pixel `A>=256`: SDK `0x4020d4` folds `(sa<<8)|src_R` into every channel
    (`out_c = hi(s_c·f) + hi(d_c·(f^0xFF00))`, so even a fully opaque RGBA pixel loses one step where
    `s_c·src_R` crosses 1/256) → game `0x4020f8` is a clean per-channel
    `sat((s_c·(sa+1))>>8 + (d_c·(256−sa))>>8)` over the destination words `pmulhuw` leaves in `mm3`:
    after each pixel `mm3` holds that pixel's four destination products as words `[pB,pG,pR,pA]`, and
    the next pixel's `punpcklbw mm3, mm0` interleaves its low four bytes `[lo(pB),hi(pB),lo(pG),hi(pG)]`
    with its own `[dB,dG,dR,dA]`, so its B word is `(dB<<8)|lo(pB_prev)` and its R word
    `(dR<<8)|lo(pG_prev)` (B/R ±1 from the second pixel of a pair on; G/A carry only the zero high
    bytes; a job's row calls thread the register, the first row reads whatever the previous kernel
    call left — `cpu_blend_mm3_game.json` records that entry state per probe cell). Port surfaces are
    RGBA, so `RowKernel` applies the rule per physical channel: R takes the previous pixel's G
    product, B its B product; full-effect
    Screen: SDK `d+s−(d·s>>8)` → game `d+s−(d·(s+1)>>8)` (`0x4028c4`, `paddusw` before both
    `pmulhuw`/`psubusw` pairs), both with the previous pair's products leaking into the B/R words
    (`mm0/mm2` never cleared); opaque Add `min(255, d+(s·A>>8))`, full-effect Multiply `d·(s+1)>>8`,
    Lighten/Darken `pmaxub/pminub` over all four bytes (dst alpha takes `src_a`), Subtract zeroes
    dst alpha (same).
  - Row shape: Normal kernels run scalar head pixels until the dst pointer is 8-byte aligned, all
    kernels end with a scalar pixel when `w` is odd; Multiply full runs one pixel per iteration.
  - Consequences for the port: Lighten/Darken at `0<A<256` are `lerp(dst, max/min(dst,src), eff)`, Subtract
    is `max(src−dst,0)`, the alpha channel is modified by every opaque kernel, and on the SDK runtime
    a fully opaque pixel through the per-pixel path is not an exact copy (on the game build it is:
    `s·256>>8`). The soft backend is exact on both (`kernels.rs`, `KernelBuild::Game` shipped, the
    row calls of a job threading the `mm3` state per physical channel; the evidence rows are BGRA as
    recorded and are converted to the surfaces' RGBA layout before they reach the kernels —
    `cpu_blend_rows_game.tsv` through both `RowKernel::blend` and `draw_image` fails on a
    channel-indexed carry); the wgpu fixed-function path keeps its explicit
    contract (§15).
  - The transparency flag itself (`img+0x7e`): `CG[FILE]` clears it, the PNG decoder (`0x4259fe`) sets
    it for colour types 4/6 only (alpha forced 255 otherwise, `0x4b06c4`), 32-bit BMP sets it
    (`0x425d8e`), RECTPAINT variants with a colour `SET` and resizes set it (§7.7), child groups
    composite with `1 − in_DL = 0`. Port: `TextureStore::has_alpha_channel` + `Layer::alpha_aware`.
  Boundaries `1×1`, `1×3`, `3×1`, `3×3`, `0×0`, negative/overhanging/off-canvas origins, extreme 64-bit
  Z (`±2^62`), alpha sweep `{0, 1, 127, 128, 254, 255, 256}` and empty/single-child/hidden groups are in
  `render_boundary_vectors.json` and `render_dirty_vectors.json`.
- **Sampler and present states (`render_sampler_vectors.json`):** `0x4599f8` [game `0x45ba18`, byte-identical] programs
  `MAGFILTER=LINEAR`, `MINFILTER=LINEAR`, `MIPFILTER=POINT`, and `ADDRESSU/V=CLAMP` on stages 0–2 from
  startup defaults (`0x5966e4=1, 0x5966e8=1, 0x7e01e0=0`), with `FVF=0x444` for present mode 2
  (`game/yscfg.dat` dword[8]=1). Present scaling `0x41127c` modes 0–3 (`0x7e046c` 0=centered 1:1,
  1=fit-width, 2=fit-height, 3=stretch; plus D3D9 half-texel vertex bias) are Windows desktop display
  policies; the Switch port contract is fixed in `engine/crates/yu-host-switch/src/viewport.rs`
  (`fit_viewport`: 4:3 aspect-preserving centered letterbox/pillarbox to 1280×720 / 1920×1080 with
  linear present filtering; WebGPU/deko3d pixel centers need no D3D9 `-0.5` offset). Port sampler wiring
  is `engine/crates/yu-engine/src/engine.rs` (`TextureFilter::engine_settings(Linear, Linear, Point)`).
- **Residuals (`render_residual_vectors.json`):** `CGINFO[COLOR]` (`0x437600`) local-coordinate
  `(0..w-1, 0..h-1)` bounds check, `B | (G<<8) | (R<<16)` packing (including `(128,128,128,0)` →
  `0x808080`), and `-1` for negative, `>= w/h`, and world-offset queries. `SAVE` thumbnail serializer
  (`0x445b34` + real `zlib` `0x482b04`) is byte-identical on round-trip for both `2×2` and Euphoria's
  `112×84` thumbnail dimensions (§9).
- **Acceptance:** automated parity uses the Unicorn vectors, `cargo test` (`yu-gfx`, `yu-render`,
  `yu-engine`), the GPU command matrix and fixed/incremental random exploration. Visual approval uses
  the existing `euphoria-perf --gpu --scenario title-config,menu-config,s139-sprites,hover-buttons
  --shots` replay workflow.

#### 8.2.4 Dual-build address map [S]

Every game address below is produced by the generators (`reverse/scripts/map_sdk_to_game.py`,
`map_normalized.py`) or derived from them at run time (`game_map`: instruction pairing, call
targets, handler call order, the handler-table store cluster) and recorded in
`reverse/evidence/sdk_game_address_check.json` (code 28/28, kernels 4/4, workers 7/7, data 38/38,
derived 12/12, handlers 89/89, evaluators 16/16, crt 5/5, error reporters 5/5, nothing unpaired);
the two kernel-internal sites that are not function entries — the MATH3D position-scale constant
`0x572570` and the full-effect Screen kernel `0x4028c4` — are verified by execution
(`p1_word_font_math_win_vectors_game.json`, `cpu_blend_grid_game_diff.json`). The same holds for
the §1 and §2 tables.

| Subsystem | SDK (2012) | Game `euphoriaHD.exe` (2014) | Role |
|---|---|---|---|
| Main frame tick | `0x403f2c` | `0x403fdc` | VM loop → E/A flush → compose → pace → present → dirty clear |
| Per-window compose gate | `0x408618` | `0x408968` | Checks window/root visible & `+0x4a` dirty, calls compositor |
| CPU scene compositor | `0x421911` | `0x421ecd` | Occluder cull, ascending-Z traversal, post-order groups, worker dispatch |
| Worker jobs `0x65 / 0x66 / 0x67 / 0x68` | `0x41cf04 / 0x41cdc4 / 0x41cccc / 0x41cb9c` | `0x41d3dc / 0x41d290 / 0x41d18c / 0x41d054` | Row loops for opaque/alpha × plain/mask composition |
| CPU blend kernel tables | `0x787560..0x787740` (init `0x453650`) | `0x789300..0x7894e0` (init `0x454f2c`) | Per-mode, per-alpha CPU blend function pointers |
| Z-sorted insert / Z-update reinsert | `0x457c44` / `0x429ecc` | `0x459df4` / `0x429954` | Strict `<` insertion; unlink + tail reinsertion on `CG[Z=...]` |
| Per-window present / D3D full-screen quad | `0x40f424 / 0x40f538 / 0x41127c` | `0x40f780 / 0x40f894 / 0x4115d8` | Uploads single composited root buffer to backbuffer |
| Frame pace / FPS inc / dirty tree clear | `0x412644 / 0x412858 / 0x412864` | `0x41299c / 0x412bb0 / 0x412bbc` | Frame-skip flag `[0x5b3600]` and post-present dirty reset |
| D3D device & sampler setup | `0x4599f8` | `0x45ba18` (byte-identical, 1 990 bytes; generator-paired) | `SetFVF`, `SetRenderState`, `SetSamplerState` (`LINEAR/LINEAR/POINT/CLAMP`) |
| `CG` normal `FILE+SX+SY` canvas | `0x42041c` | `0x420900` | `0xFF000000` fill + 1:1 top-left copy of loaded buffer |
| `CGINFO[COLOR]` / `SAVE` thumbnail | `0x437600` / `0x445b34` | `0x437114` / `0x446a6c` | Local-coord `B\|G<<8\|R<<16` read; `0x600` header + pixels + zlib |
| `DIALOG` / `_` text-out | `0x438b9c` / `0x44e138` | `0x438ad0` / `0x44f45c` (handler-table entries) | `MessageBoxA` ordinals; formatted append with single-byte folding |
| `WINDOW` / `WINDOWINFO` | `0x44e4f0` / `0x450130` | `0x44f814` / `0x4514a8` | Window struct fields, `CAPTION` string, per-field queries |
| `MATH3D` | `0x440d50` | `0x441a2c` | Perspective projection with `1.28` position scale (`0x572570`; the 0.474 handler has no such constant — `p1_word_font_math_win_vectors_game.json` shows the one difference, the same inputs projecting to 462 vs 434, reproduced by the port's `math3d_project` with scale 1.0 / 1.28) |

#### 8.2.5 Port parity audit and explicit contracts

| Item | Original 0.474 `[U]` | Current Port (`yu-gfx` / `yu-render`) | Status / Decision |
|---|---|---|---|
| Z ordering & `CG[Z=...]` reinsertion | Strict `<` ascending Z; `CG[Z]` moves node to tail of target Z bucket | `yu-gfx/src/state.rs` (`reinsert_z_tail`) | **Closed & fixed** |
| Child group opacity (`in_DL=1 → flag7e=0`) | Child group cleared black, composited opaquely into parent using group `A` / mask | `wgpu` (`OPAQUE_TEX=1u` in `quad.wgsl`), `soft` (`px[3]=255` incl. snapshot replay) | **Closed & aligned** |
| Default sampler state | `LINEAR / LINEAR / POINT / CLAMP` (stages 0–2, present scaling only) | `yu-engine/src/engine.rs` (`Linear / Linear / Point`) | **Closed & aligned** |
| Switch screen mapping | Windows `0x41127c` modes 0–3 (`0x7e046c`) | `yu-host-switch/src/viewport.rs` (`fit_viewport`, 4:3 centered, linear) | **Explicit Switch contract** |
| `CG[FILE='' SX=w SY=h]` fill | `(0,0) = (128,128,128,0)`, all remaining pixels `0xFF000000` `(0,0,0,255)` (`0x42041c`) | G050h publishes an immutable Snapshot with transparent-grey origin and opaque-black expansion (`yu-gfx/src/state.rs`) | **Closed & fixed** |
| `MEIDO` (`0x42ef58`) | `lut[x] = x + (((255−x)*max(v−128,0)) >> 7) − ((x*max(128−v,0)) >> 7)` per B/G/R byte of `SET`, low byte stored | `yu-gfx/src/surface/glyph.rs` (`meido_channel`), WGSL `transform.wgsl` mode 3 | **Closed & fixed** (1,036 pixels) |
| `CG[MID]` mask channel | Alpha ← mask **byte 0 (Blue)**; flag `+0x7e` set | `FrozenSurface::masked`, `soft::render` `mask_alpha`, WGSL `composite.wgsl` mode 3 | **Closed & fixed** |
| `CG[T/TID/TA]` mask transition | Integer LUT at `0x767060` (§8.3) | `yu_gfx::mask_transition_normal` exact Normal kernels in `surface/composite.rs`/`soft::render`, `mask_transition_alpha` coverage helper; GPU `transition_mask_normal.wgsl`/`transition_psc.wgsl` | **Closed** on CPU (17,920 LUT entries; exact `0x402f40`/`0x4148f8` arithmetic) |
| `CGINFO[ONMOUSE/ONMOUSE2/ONMOUSE3]` | Window client bounds check, ancestor-group offset accumulation, `B\|G<<8\|R<<16` / alpha / `A<<24\|R<<16\|G<<8\|B`; `E=0`/`A=0` still return the pixel | `yu-gfx/src/state.rs` (`query_onmouse`) | **Closed & fixed** |
| Sound pan out of range | `p < 0` or `p > 512` → centre (0 dB) | `yu-sound/src/mixer.rs` (`pan_hundredths_db`) | **Closed & fixed** |
| CPU blend modes 0–9 | Exact per-kernel integer semantics (scalar/MMX row paths, alpha-channel handling, Screen pair carry) | Soft: `yu-gfx::surface::kernels::RowKernel` (`soft/render.rs`); GPU: fixed-function `blend_state` + `SRC_MODE` stage reduction (`quad.wgsl`, `pipelines.rs`) — **deviates structurally** for Lighten/Darken at `0<A<256` (`max/min(dst, src·eff)` vs `lerp`), Subtract and the alpha channel, ±1–2 LSB elsewhere | **Soft closed on both runtimes** (`cpu_blend_grid.tsv`, `cpu_blend_rows.tsv`, `cpu_blend_capture.tsv`: 24 316 pixels + the same three `*_game.tsv` on `euphoriaHD.exe`, `cpu_blend_grid_game_diff.json` pinning the 1 098 differing cells to the two changed kernels); GPU contract reopened as a known gap |
| `MODE=1` Add (`flag7e=1`) vs GPU `SrcAlpha / One / Add` | `dst + ((min(dst+src,255)-dst)*a >> 8)` vs `min(dst + src*a, 255)`: `227` vs `255` at `dst=200,src=200,a=128` | GPU `SrcAlpha / One / Add` | **Explicit port contract** (avoids per-draw dst ping-pong on Switch GPU; reopen only if real Euphoria scenes show visible highlight error). Soft is exact. |
| `CG[FILE]` transparency flag → `Layer::alpha_aware` | PNG ct 4/6 / 32-bit BMP set `img+0x7e`; RECTPAINT variants (`rectpaint_flag_vectors.json`), the SIZE family's source-to-target flag copy (`cgact_command_vectors.json`), and resize follow the real handler; COPY/COPY2 copy the flag (`0x42ab47`); `FILE=''` canvases keep the flag clear (`empty_canvas_flag_vectors.json`) | `TextureStore::has_alpha_channel` consulted in `soft::render::draw_layer` and `GfxState::layer_pixel_alpha` for `TextureRef::Asset`; `alpha_aware` for effects/copies; `FILE=''` canvases stay clear | **Closed** (`soft_screen_blend_pixels`, `soft_glyph_copy_pixels`, `empty_canvas_composites_opaque_like_job_0x65`); GfxState-side composites (`surface/composite.rs`) run the game kernels through `RowKernel` with the same flag since G054o |
| Masked compositor jobs `0x66`/`0x68` (`CG[T/TID/TA]`) | Progress (`img+0x7A`) 0 schedules no job; softness (`img+0x7C`) 0 is a uniform fade, 256 a hard threshold on mask blue; softness 1..255 uses the LUT (`0x767060`, `(raw·A)>>8`, clamped above only). Job `0x66` reads **every** mask channel byte only for an opaque layer (alpha 256) with `TA != 256`; a layer alpha below 256 (or `TA == 256`, or per-pixel alpha) selects the scalar LUT path inside the same job, which reads byte 0 (blue) for all channels (`p0_transition_mask_vectors.json` `t128_ta64_a256` per channel vs `t128_ta64_a128` blue-only; `kernel_edges.t128_ta65_a128_op.job` is still `"0x66"`). The opaque `TA != 256` per-channel path also writes the fourth (alpha) byte using mask byte 3 (`p0_transition_mask_vectors.json` `kernel_edges.t128_ta65_a256_op_alpha`: destination alpha 200, source alpha 128, mask alpha 255 → output alpha 128), while the scalar, threshold and per-pixel-alpha jobs leave alpha untouched (`render_compositor_vectors` `r2_mask_kernel_notes` `opaque_dst_alpha_200` is the TA=256 scalar path) | `soft::render::draw_image`, the GfxState group composite and the matrix model: `mask_transition_normal` implements the exact Normal kernels (per-channel `dst + ((src*w)>>8) - ((dst*w)>>8)` for opaque `TA != 256`; LUT scalar/alpha formulas for alpha < 256, `TA == 256` and per-pixel alpha; blue byte otherwise), with `mask_transition_alpha` + `blend_channel_shader` kept only as the non-Normal fallback; `T >= 256` ignores the mask and uses the ordinary layer blend; dst alpha written only by the opaque per-channel path (`transition_mask_lut_and_pixels_match_0474`, `transition_mask_channel_reads_match_the_masked_jobs` — the latter through `draw_image` on a mask whose channels differ, so the blue-only jobs read the surfaces' blue byte) | **Closed on CPU** (`t128_reverse` R=191 now 96; `soft_masked_transition_pixels` matches the engine evidence without the residual patch); remaining residual is the MMX pair first-pixel `mm1` carry (±1, unknown job-entry state). GPU `transition_mask_normal.wgsl` keeps the separate fixed-function coverage approximation (§15) |
| `MODE=2` Subtract | CPU `0x414cc4` uses `max(src - dst, 0)`; D3D9 `0x40d040` uses `dst*(1-src)` | The CPU paths (`soft` main path since G054j, GfxState composites since G054o) run the CPU kernel through `RowKernel`; `wgpu` matches `0x40d040` (`ZERO / INVSRCCOLOR / REVSUBTRACT`) | **Explicit port contract for the GPU path** (0 sites in Euphoria) |
| Empty visible group (`ops.is_empty()`) | Clears/draws black `SX×SY` rect into parent | `yu-gfx` omits offscreen pass for empty groups | **Explicit optimization contract** (reopen if any script relies on empty-group black fill) |
| MMX pair vs odd-tail rounding (`0x4020d4`/`0x4020f8`, `0x401124`) | 1-LSB difference between 2-pixel SIMD pairs and trailing odd pixel; the game build's `0x4020f8` additionally reads the previous kernel call's `mm3` at its first pixel | Scalar head/tail pixels and the within-job `mm3` thread are modelled per physical channel (`RowKernel`, RGBA surfaces); a job's first row starts from zero (`cpu_blend_mm3_game.json`: every recorded cell enters `0x4020f8` with a zero register) and the 16-scenario frame-pixel matrix shows no pixel attributable to it | **Closed** (`cpu_blend_rows_game.tsv`, `cpu_blend_mm3_game.json`, Phase Ⅳ pixel matrix) |

#### 8.2.6 Status and reproduction

| ID | Task | Priority | Status | Evidence |
|---|---|---|---|---|
| R1 | Scene traversal, Z, reinsertion & occlusion | P0 | **Closed `[U]`** | `reverse/evidence/render_compositor_vectors.json` |
| R2 | Coordinates, clipping, groups, `FILE+SX+SY`, CPU blends & masks | P0 | **Closed `[U]`** (game build: the six-mode blend vectors through the game compositor differ from the SDK run in exactly the full-effect Screen pair — the 2014 kernel `0x4028c4` — which `KernelBuild::Game` reproduces) | `reverse/evidence/render_compositor_vectors.json`, `p1_math3d_and_blends_vectors.json`, `p1_math3d_and_blends_vectors_game{,_diff}.json` |
| R3 | Frame timing, rerun, frame skip & early commit | P0 | **Closed `[U]`** | `reverse/evidence/render_frame_timing_vectors.json`, `ea_sequence_vectors.json`, `scheduler_vectors.json` |
| R4 | Screen mapping & Switch presentation | P1 | **Closed (Switch contract) `[S]`** | `0x41127c` disassembly; `engine/crates/yu-host-switch/src/viewport.rs` |
| R5 | Sampler & filter states | P1 | **Closed `[U]`** | `reverse/evidence/render_sampler_vectors.json` |
| R6 | `CGINFO[COLOR]` & `SAVE` thumbnail residuals | P1 | **Closed `[U]`** | `reverse/evidence/render_residual_vectors.json` |
| R7 | Degenerate & boundary cases | P1 | **Closed `[U]`** | `reverse/evidence/render_compositor_vectors.json`, `render_boundary_vectors.json`, `render_dirty_vectors.json` |
| R8 | Reference frames & end-to-end acceptance | P1 | **Integrated (Unicorn oracle + Rust `soft`/`wgpu` + `euphoria-perf`)** | `yu-gfx` / `yu-engine` oracle tests; `RENDER-2.0.md` §7 |
| C1 | Corpus-driven `(command, keyword_set)` audit | P0 | **Closed `[C]`** | `reverse/evidence/corpus_coverage_audit.json` |
| C2 | `MEIDO`, `CG[MID]`, `CG[T/TID/TA]` mask semantics | P0 | **Closed `[U]`** (tone kernels identical on the game build, 5/5) | `p0_tone_kernel_vectors.json`, `p0_tone_kernel_vectors_game{,_diff}.json`, `p0_transition_mask_vectors.json` |
| C3 | `CGINFO[ONMOUSE*]` hit testing | P0 | **Closed `[U]`** (game build identical, `SET/SET2` keywords 22/23) | `p0_cginfo_vectors.json`, `p0_cginfo_vectors_game{,_diff}.json` |
| C4 | `VARACT`/`VARINFO`/`SAVE` arrays/strings | P1 | **Closed `[U]`** | `p1_var_save_vectors.json` |
| C5 | `WORD`/`FONTINFO`/`MATH`/`MATH3D`/`WINDOWINFO` | P1 | **Closed `[U]`** (game build: WORD/FONTINFO/MATH/WINDOWINFO identical, MATH3D differs by the 1.28 position scale only) | `p1_word_font_math_win_vectors.json`, `p1_math3d_and_blends_vectors.json`, `p1_word_font_math_win_vectors_game{,_diff}.json` |
| C6 | Volume/pan, `FPS`/`INPUT`/`MOUSE`, `MOVIEINFO`/`YMVINFO`/`TASKINFO`/`FILEINFO` | P2 | **Closed `[U]`** (game build identical, 4/4 suites; 2014 status-code VFS lookup) | `p2_system_media_vectors.json`, `p2_system_media_vectors_game{,_diff}.json` |
| C7 | `DIALOG` / `_` text-out & `WINDOW` / `WINDOWINFO` | P0 | **Closed `[U]`** (game build identical: DIALOG/`_` 3/3, WINDOW/WINDOWINFO 3/3) | `p0_dialog_underscore_vectors.json`, `p0_window_vectors.json`, `p0_window_vectors_game{,_diff}.json` |
| C8 | Decoder range kinds, float-typed integer keywords, LET compound operators, loop limits ≤ −2 | P0 | **Closed `[U]`** (range kinds 1–28 on both sides of every bound, the nine FLT operators through `0x43ed98`, LOOPEND/IFBREAK/ELSE/IFBLEND/RETURN on their real handlers; range kinds and float keywords identical on the game build, 2/2) | `p0_arg_range_vectors.json`, `p0_arg_range_vectors_game{,_diff}.json`, `p0_flow_let_ops_vectors.json`, `flow_sequence_vectors.json`, `let_command_vectors.json` |

```sh
# 1. Regenerate and verify the render and command Unicorn suites (from repo root)
python reverse/scripts/audit_corpus_coverage.py
python reverse/scripts/run_render_compositor.py
python reverse/scripts/run_render_frame_timing.py
python reverse/scripts/run_render_samplers.py
python reverse/scripts/run_render_residuals.py
python reverse/scripts/run_p0_transition_mask.py
python reverse/scripts/run_p0_cginfo.py
python reverse/scripts/run_p0_tone_kernels.py
python reverse/scripts/run_p0_dialog_underscore.py
python reverse/scripts/run_p0_window.py
python reverse/scripts/run_p0_arg_ranges.py
python reverse/scripts/run_p1_var_and_save.py
python reverse/scripts/run_p1_word_font_math_win.py
python reverse/scripts/run_p1_math3d_and_blends.py
python reverse/scripts/run_p2_system_media.py
python reverse/scripts/run_p0_flow_let_ops.py
python reverse/scripts/run_p0_fpcw.py
python reverse/scripts/run_p0_transition2.py
python reverse/scripts/run_p2_remaining_commands.py
python reverse/scripts/run_screen_copy_timing.py
python reverse/scripts/run_p3_decoder_table.py
python reverse/scripts/run_unsized_set.py
python reverse/scripts/run_rotation_vectors.py
python reverse/scripts/run_cgact_pixels.py
(cd reverse && shasum -a 256 -c SHA256SUMS)

# 2. Verify Rust parity across runtime, graphics, render, sound and engine (from engine/)
cargo test --profile fast --locked -p yu-rt -p yu-gfx -p yu-render -p yu-sound -p yu-engine --lib -- --test-threads=1
cargo test --profile fast --locked -p yu-engine --lib gpu_screen_blend_pixels -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-engine --lib gpu_masked_transition_pixels -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-engine --lib gpu_cgact_rotation_matches_unicorn_vectors -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-engine --lib gpu_cgact_pixels_match_0474_unicorn_vectors -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-engine --lib compositor_oracle_z_reinsert_group_opaque_and_clipping_gpu -- --ignored --test-threads=1
```

### 8.3 Mask transitions `CG[T/TID/TA]` in the CPU compositor [U]

`0x421911` rebuilds a 256-entry integer LUT at `0x767060` from the layer's live progress `T`
(`img+0x7a`), softness `TA` (`img+0x7c`) and `A` (`img+0x78`) before dispatching the masked worker
jobs. 17,920 LUT entries across `T × TA × A` sweeps match this scalar model exactly
(`p0_transition_mask_vectors.json`):

```text
t = clamp(T, 0, 256); la = clamp(A, 0, 256)
raw(m) = 0                       if t <= 0 or la <= 0
       = 256                     if t >= 256
       = (m < 256-t ? 0 : 256)   if TA >= 256            (hard threshold)
       = min((m*TA)>>1 + (TA>>1)*t - 128*TA + t, 255) + 1   otherwise (negative values stay negative)
eff = (raw * la) >> 8            ; eff <= 1 -> fully transparent
```

Worker selection by the child's `img+0x7e` and mask presence: `0x65` opaque/no mask, `0x66`
opaque + mask, `0x67` per-pixel alpha/no mask, `0x68` per-pixel alpha + mask. In job `0x66`
(`0x402f40`) the layer alpha >= 256 path (`TA != 256`) computes the weight on the fly **per colour
channel** (`raw = mask[c]*(TA>>1) + T + (TA>>1)*T - 128*TA`, `w = sat(raw, 0..255) + 1`,
`out = dst + ((src*w)>>8) - ((dst*w)>>8)`, applied to all four bytes: the alpha byte follows mask
byte 3 and becomes the source alpha at full weight), while its `TA == 256` branch and all
scalar/LUT paths (layer alpha below 256, per-pixel alpha job `0x68` at `0x4148f8`, `TA == 256`)
read only mask byte 0 (Blue), use the `0x767060` weight `w = (raw*A)>>8`, skip weights <= 1 and
leave alpha untouched: opaque `out = dst - ((dst-src)*w >> 8)`, per-pixel alpha
`out = dst + ((src-dst)*(src_alpha*w) >> 16)`.
`p0_transition_mask_vectors.json` shows `t128_ta64_a128` follows mask blue while alpha 256 keeps
the per-channel read; its `kernel_edges` suite adds odd-softness `TA=65` rows for the opaque
per-channel kernel (including the source-alpha byte its fourth channel writes when source and
destination alpha differ), the layer-alpha LUT and the per-pixel-alpha job (`src_alpha` 255/128,
layer alpha 128/256, destination alpha 200), identical on both builds. Rust tests
`mask_transition_normal_matches_kernel_edges_evidence` (the `kernel_edges` rows),
`mask_transition_tid_ta_matches_0474_compositor_vectors` (all 18 `r2_mask_transition_tid_ta`
rows through soft `draw_image`), and `composite_masked_transition_matches_compositor_evidence`
(all 18 rows through `GfxState::freeze_composite`) consume the harness outputs;
`soft_masked_transition_pixels` matches `t128_reverse` 96 without the former residual patch. The port's CPU masked paths
(soft `draw_image`, GfxState composite, matrix reference) call `yu_gfx::mask_transition_normal`
with these exact Normal integer kernels and fall back to the coverage blend only for other blend
modes; at `T >= 256` (progress complete) the engine takes the ordinary job (`0x65`/`0x67`, mask
ignored: `render_compositor_vectors_game.json` `r2_mask_transition_tid_ta` `op_ta256_t64_a128`
gives opaque `128`, `al_ta256_t64_a128` per-pixel `127`, and `A=256` cases give `src`; the
SDK/game per-pixel normal difference is recorded in the compositor diff report). The GPU
transition shader (`transition_mask_normal.wgsl`) keeps its fixed-function coverage approximation
(§15). `mask_transition_alpha` remains the u8 coverage helper. `T=0` skips the layer entirely;
`T >= 256` ignores the mask and uses the ordinary layer job;
`TA=0` gives a mask-independent fade at weight `T+1`; `TA=256` with the mask present uses the LUT
hard threshold on mask blue (`m=255` reveals completely while `m=0` stays hidden). The previous
`fade = T / (256/(256/TA+128)) / 256` float model is retired.

### 8.4 `CGINFO[ONMOUSE*]` hit testing [U]

`CGINFO` (`0x437600`) with `ONMOUSE`/`ONMOUSE2`/`ONMOUSE3` (`p0_cginfo_vectors.json`): the query
point is the window cursor (`window+0x2ac/0x2b0`) or the explicit `SET`/`SET2` override. It is first
bounds-checked against the window client size (`0..w-1`, `0..h-1`), then converted to layer-local
coordinates by subtracting the layer's own X/Y **and every ancestor group's X/Y** (the parent walk
stops at the root, whose name pointer is NULL). Out-of-window, negative, or `>= w/h` points return
`-1`. The result packs the CPU BGRA pixel as `B | G<<8 | R<<16` (`ONMOUSE`), the alpha byte
(`ONMOUSE2`), or `A<<24 | R<<16 | G<<8 | B` (`ONMOUSE3`). `E=0` and `A=0` do **not** gate the result:
the pixel is still returned. `TRIM` writes four values (the alpha bounding box) and needs four LET
targets. `COLOR` uses the same packing with local `SET/SET2` coordinates. Game build
(`0x437114`, derived as the function after the mapped release function; `p0_cginfo_vectors_game.json`
is leaf-for-leaf identical, window table `0x7e469c`, window-struct and image E/A displacements from
the handler pair's operand pairs): the only difference is the **keyword numbering** — the 2014
handler reads the LET target / `SET` / `SET2` at `arg_types[21/22/23]` where 0.474 reads
`[20/21/22]` (a keyword inserted at 20 in the game's script command table; `sdk_game_address_check.json`
`keywords`). The port resolves keywords by name, so nothing changes for it; SDK-numbered harnesses
must use 22/23 on the game build. `run_p4_replay_oracle.py` maps the trace's 2014 slots
(21/22/23 LET/SET/SET2) to SDK handler slots 20/21/22 when replaying on the SDK build, so SDK
replays compare `COLOR`/`ONMOUSE*` queries as well (full 780-frame `boot-title` SDK replay:
12,784 `CGINFO` queries, zero query divergence, `query kinds {}`).

## 9. SAVE and thumbnails [S]

`SAVE` (cmd 69, `0x444da8`): `FILE` (gets `.sd`), `DNO` (slot buffer), `ID` = thumbnail source layer.
Thumbnail branch of the serializer (`0x445b34`, `in_EDX ≠ 0`; game build `0x446a6c`, slot table
`0x7db9c0` / cursor `0x7dcac0` — `render_residual_vectors_game.json`: same slot header, zlib stream
and `0x608 + w*h*4` layout, pixels verbatim, but the copied `0x600`-byte image header carries the
2014 field layout (w/h `+0x78`, x/y `+0x68`, alpha `+0x80`), so a game-written `.sd` thumbnail is not
byte-compatible with a 0.474 one; the port keeps its own save format and does not read either):

```
w,h = img->w, img->h ; buf = malloc(w*4*h + 0x608)
buf[0] = 0x600 ; buf[1] = w*4*h
memcpy(buf+8,     img,        0x600)   ; the image object header
memcpy(buf+0x608, img->0x90,  w*4*h)   ; pixels at the instant SAVE executes
zlib compress (0x482b04, -4 = Z_STREAM_ERROR → "Compress Error.")
```

No frame wait, no readback: a same-tick `COPY2 → SAVE` sees the frozen copy. The thumbnail is
full-size; shrinking (112×84) is done by the script before SAVE. Container: `YSSD` magic, header
0x138, 0x400 slots. In Euphoria the capture is `es_saveload.yst` (yst00017) L430–L449:
`CG[ID=SLTEMP2 Z A SX SY FILE='']` → `CGACT[COPY2=1 ID=SLTEMP ID2=SLTEMP2]` → … → `SAVE[DNO=.. ID=SLTEMP2]`.

### 9.1 LOAD restores one variable or one layer image, not an engine snapshot [S, U, C]

LOAD is SDK `0x43f52c`, game `0x440208`, with FILE/DNO/LET/ID. It synchronously reads a YSSD slot and
inflates it before taking one of two exclusive paths:

- **Without ID (variable load):** LET must identify a declared variable. The loader checks saved type,
  dimensions and total size against that declaration. Integer/float data are copied into the existing
  value storage; each string is length-checked, copied and NUL-terminated through `0x440288`. It does
  not create declarations or run the LET system-variable side-effect dispatcher. The restored values are
  visible to the next instruction.
- **With ID (image load):** the saved payload must contain a 0x600-byte image header followed by pixels.
  The existing target layer is dirtied and released (`0x43fa20–0x43fa2c`), then a new 0x38 layer node and
  default 0x600 image are constructed. The serialized header is copied only to a temporary stack object:
  the loader reads **w/h**, allocates the new CPU buffer and copies the pixels (`0x43fb45–0x43fbce`).
  Saved E/A, pending flags, x/y, mode, filenames, texture pointers and other header fields are not
  restored. The replacement layer node uses fresh path/default tree insertion state rather than a saved
  Z/order record. The new image therefore starts with constructor defaults live E=1, live A=256, pending
  flags clear, plus the loaded w/h/pixels. CPU data are complete when LOAD returns; normal
  dirty/upload/frame composition happens later.

This distinction yields the complete recovery matrix:

| State | Variable LOAD | Image LOAD |
|---|---|---|
| Current TASK, script and pc | Unchanged; current task advances to the next instruction | Same |
| Other tasks and WAIT/click scheduling | Unchanged | Unchanged |
| IF/LOOP/GOSUB stacks and return slots | Unchanged | Unchanged |
| Text page, character offset, click wait | Unchanged | Unchanged except releasing a target that is the current text layer clears that layer association |
| Pending/live E/A of ordinary layers | Unchanged | Target is recreated with live 1/256 and no pending changes; all other layers unchanged |
| Target layer pixels and dimensions | Unchanged | Replaced immediately from the file |
| Other layers and old COPY/COPY2 surfaces | Unchanged | Unchanged; old copies own independent pixels |
| Sound/MIDI/movie playback | No stop, seek or restore | Same |
| Engine PRNG state | No read, write or reseed | Same |
| KEYLAST/MOUSELAST and hardware input state | No latch reset | Same |
| GPU texture/frame | No global rebuild | New CPU image is available now; upload/present follows the normal later frame path |

Complete-handler Unicorn vectors used a minimal in-memory YSSD container. File I/O and inflation were
controlled stubs; the real `0x43f52c` performed header/slot parsing, type/dimension checks and the
variable/image restore paths (`reverse/evidence/load_command_vectors.json`; both cases identical on
the game build, `load_command_vectors_game.json` — LOAD `0x43f52c → 0x440208`, its file-I/O stubs paired by
the handler's own call order, the slot's image header read with the 2014 +8 layout):

- Variable INT payload `(type=1,dims=0,size=8,data=0x123456)` returned 0 and restored exactly 0x123456.
- Image payload `(0x600 header, 2×2 BGRA)` returned 0 with byte-identical pixels and dimensions. Saved
  E=0/A=0/pending flags were ignored; the new image had live E=1/A=256 and no pending flags. An unrelated
  layer retained its original buffer and pixels.
- Across both commands, sentinels for pc=0x100, IF/LOOP/GOSUB depths=3/4/2, WAIT frames/deadline=9/1234,
  text offset 7, KEYLAST=65, MOUSELAST=1 and MENUCODE=99 were all unchanged. This dynamically confirms
  that LOAD is not a whole-game snapshot and does not pass through LET side effects.

Euphoria contains **235 LOAD commands**: 234 variable loads and exactly one image load,
`es_saveload.yst pc563/L1018` for `_TMP_OF`. The game-level save system is therefore script code that
performs many variable loads and then uses ordinary script control flow/CG commands to rebuild a scene.
TASK/WAIT state, sound positions, PRNG state and similar runtime state are not implicitly recovered by
this engine command. A port save format must explicitly preserve any such state that its own runtime
supports; it cannot rely on YU-RIS LOAD to do so.

### 9.2 Port-owned full-game snapshot contract

The Switch port's same-version save must explicitly serialize the state that original LOAD leaves alone:

1. Every task's script/pc, task scheduling state, IF and LOOP stacks with counters/limits/snapshots, GOSUB
   frames and all typed argument/return slots.
2. Current text page/layer association, code/character indices, x/y/line metrics in use, click wait and
   per-character progress; WAIT frame counters, deadlines and task-yield state.
3. PRNG state, input latches and the port's defined event-queue boundary. Sound/MIDI/movie playback must
   have an explicit serialized position or an explicit documented restart policy.
4. Every live layer's immutable pixel/content version, dimensions, live and pending properties, tree/order
   state and text association; frozen COPY/COPY2 versions and old sources needed after restore.
5. Restore must rebuild CPU content before any subsequent script-visible CGINFO/SAVE/image operation,
   while GPU upload and presentation may occur later. Variable restoration must not invoke LET setters.

A full-game round trip must resume at the next command with equivalent task, control-flow, text, random,
input and layer state. The two original LOAD vectors above are component evidence for that contract, not
a substitute for the port-level round-trip test.

## 10. The six semantic questions — final status

| Question | Answer (0.474, both builds) | Grade |
|---|---|---|
| SIZE2 alias | Frozen at creation (new buffer); same-size → in-place rewrite of the destination's own buffer; `0x99` reuses the allocation on two-axis shrink but the kernel still rewrites pixels. No aliasing through RID unless the layers share an image object. | S, U |
| COPY2 ordering | Command-time `malloc` + row `memcpy`; never shares; survives CGEND of the source. | S |
| MERGE read order | In place, both rows addressed before each blend (read-before-write); formulas and wrap in §7.5. | S, U |
| Text base retention | None: page break wipes the whole text layer to transparent; TEXT does not clear; text shares the pixel buffer with image ops. | S |
| Thumbnail timing | `memcpy` of the layer's CPU buffer at the SAVE command (plus 0x600-byte object header), zlib. | S |
| CGACT allocation | New buffer for dispatcher ops and SIZE (different size); in place for MERGE/MERGE2, RECTPAINT, TEXT and same-size SIZE; `0x99` reuses the allocation but still runs the kernel and updates w/h. | S, U |

Seven micro-tests → Euphoria corpus locations (static sites; runtime hits are loop-multiplied):

| # | Test | Corpus site |
|---|---|---|
| 1 | SIZE2 same-size + source write | `es_font.yst` (yst00010) L494/L500/L515 pc297/301/312: `CGACT[ID=TX.GAIJI.BUF ID2=TX.GAIJI.n SIZE2 SX SY]`, BUF reloaded per glyph while copies persist |
| 2 | SIZE2 resized + source write | same sites (SX/SY scaled) |
| 3 | COPY2 + write + same-tick SAVE | `es_saveload.yst` (yst00017) L431 pc333 `COPY2 ID=SLTEMP ID2=SLTEMP2` → L449 pc339 `SAVE[ID=SLTEMP2]`; 9 `SAVE[… ID=…]` sites total |
| 4 | MERGE/MERGE2 overlap | `es_font.yst` L503–L506 pc303–306 (`MERGE2 ID=TX.GAIJI2 ID2=text_layer X Y`, outline passes); no self-merge (ID = ID2) exists in the corpus |
| 5 | TEXT → image op → TEXT | 18 sites, `es_font.yst` L564–L589 pc348–359 (`CGACT[ID=layer TEXT SET X Y SETSTR]` after an image op on the same layer) |
| 6 | CGEND after copy | `es_scenario.yst` (yst00018) L1198–1199 pc402–403 `CGACT[ID=SLTEMP_ ID2=SLTEMP COPY2 X Y X2 Y2]` → `CGEND[ID=SLTEMP_]`; `es_cgmode.yst` L172/L688 |
| 7 | Atlas replacement between MEIDO and MERGE2 | same gaiji chain L493–L506: `CG[FILE=…]` reloads BUF at L499 while `TX.GAIJI1` (scaled+tinted) is merged |

## 11. Euphoria corpus statistics [C]

588 scripts (`yst00000`–`yst00587`; `yst_list[i]` gives the source path), 182 233 commands, 454 106
arguments. The key tables are inlined below and in §10–§11.

- Top commands: GOSUB 61 857, WORD 37 774 (dialogue lines), RETURNCODE 34 034, LET 12 102, IF/IFEND
  6 883 each, `_` 3 775 (lines with `_[@v]`), GO 2 705, ELSE 2 678, RETURN 2 059, INT 1 758, S_INT 1 175,
  CG 765, END 660.
- CGACT keyword frequency: ID 357, ID2 149, SET 144, Y 117, X 111, **COPY2 90**, Y2 70, **RECTPAINT3 65**,
  X2 64, SX/SY 52, **RECTPAINT2 47**, **SIZE 43**, RESIZE 24, **TEXT 23**, SETSTR 23, **MERGE2 21**,
  MEIDO 10, SIZE2 9, BNO 9, AKARUSA 7, SAIDO 7, REVERSE 4, MERGE 3, SIZE4 2, TRANSITION 1, ROTATION 1.
  Never used: TRANSITION2, SWAP/SWAP2, TEXCOPY, XOR, AND, TRIM, SEPIA, MONO, VERTICAL/HORIZONTAL, MOSAIC,
  BLUR*, DIFFUSION, RASTER*, WHIRLPOOL, SIZE3/5, RECTPAINT.
- CG keyword sets: `ID+E` 182, `ID+X` 110, `ID+Y` 88, `ID+A` 53, `ID+Z+FILE` 52 …; `RID` is **never
  used** by Euphoria (no aliasing in practice), `MID` appears 0 times in these scripts, `CG[ID A]` without
  FILE/RID occurs at 80 static sites (property updates on existing layers, e.g. hide with `A=0`).
- CGACT lives almost entirely in the ERIS system scripts: `es_sprite.yst` 104, `es_button.yst` 57,
  `es_vomode.yst` 52, `es_log.yst` 35, `es_font.yst` 26.

### 11.1 Why the settings screen produces so many "empty renders" [C, S]

The configuration screen was the worst case in early port profiles (≈10 000 placeholder layers at close,
COPY2 logs from zero-size sources, 23 k commands per idle frame). The corpus and the engine binary
explain all three symptoms; the no-node correction is now implemented.

**(a) The screen is glue plus the button macro library.** `es_config.yst` (yst00033, 1 633 commands)
contains 12 `CG` commands in total; everything else is `GOSUB es.BT.ONOFF.SET` ×142,
`es.BT.SLIDE.PER.SET` ×36, `es.SLIDER.SYNC` ×32, `es.BT.A.AFTER.SET` ×8, `es.BT.END.SET` ×4 …
(`pattern_*.tsv`, `cgact_per_script.tsv`). The screen designer (`UserDesign/コンフィグ画面設計.txt`)
emits widget declarations; the layers are created by `es_button.yst`.

**(b) Every widget owns five state layers and a scratch chain.** `es_button.yst` names its layers by
string concatenation per frame: `BT.OFF.n`, `BT.OVER.n`, `BT.ON.n`, `BT.ONOV.n`, `BT.NA.n` for each
registered button index n (L829–L833, pc555–575). The per-frame draw routine (pc1901–2106, called via
`es.BT.BTLOOP`/`es.BT.DRAW`) does, for every button and every state:

1. `CG[ID='BT.ON'+n Z FILE=<file>]` — the `CG` handler **re-decodes the image** when the layer exists
   (`0x42306c` → decoder, realloc). A layer that was never drawn is created here.
2. `CG[ID=… E=1 X Y MODE]` — position/visibility bookkeeping (deferred, see (d)).
3. `CGACT[ID=… RECTPAINT3=1 SET=<colour>]` under an `IF` — a solid fill over the state layer.
4. Slices: `CG[ID=<tmp> Z FILE='']` (blank 1×1 buffer) then
   `CGACT[ID=BT.OFF.TMP ID2=<tmp> COPY2=1 X=x X2=x+w]` — a fresh layer and a fresh `w×h` buffer
   **every frame for every visible button** (pc1950–1968, 2005–2026, 2060–2081).
5. `CGACT[ID=<tmp> SIZE=1 X Y X2 Y2 SX SY]` followed by
   `CGACT[ID=<tmp> RESIZE=1 X=1 Y=1 X2=1 Y2=1]` ×2 (kw 37 = RESIZE) — the layer is shrunk to a
   **1×1 canvas** and then shown with `E=1` (pc1987–1998): a visible layer that cannot produce pixels.
6. `COPY2 X=0 … X2=-1` does not produce a 0-wide buffer: COPY2 is outside the raw-region set, so
   the complete handler clamps X2 to 0 and emits a compact one-column copy (§7.3). Empty output
   requires a region that is reversed after clamping; the dispatcher then publishes its 0×0
   allocation.

So "empty renders" are a property of the ERIS button system: state layers at 1×1, slice layers at
0×0 or 1×1, and dozens of blank scratch layers, all `E=1` with alpha 255.

**(c) Closing the screen hides buttons that were never created.** `es.BT.END.SET` (pc543–579, called
62 times across the scripts) runs **five loops — one per state name — over the whole registered index
range**, not over existing layers: `CG[ID='BT.OFF'+n E=@e A=@a]`, `BT.OVER`, `BT.ON`, `BT.ONOV`,
`BT.NA` (pc554–576). With a range of 100 indices × 96 widgets that is the measured 9 600 `CG[A=0]`
plus 96 `CG[E=0,A=0]`. In 0.474 these are **free**: a `CG` without `FILE`/`RID` on a missing layer
returns before doing anything (`0x4215c6–0x421601`, §7.1); the official engine never has those layers.
The port follows the same no-node rule (a `CG` without `FILE`/`RID` on a missing layer creates nothing);
materialising a blank layer per `A=` would add 9 696 nodes to traversal, dirty propagation and frame
collection at that site.

**(d) Visibility and alpha are deferred; the presenter skips hidden layers.** The `CG` handler only
records *pending* E and A (`img+0x83/+0x82`, `+0x86/+0x84`, alpha on a 0x100 scale via `0x4217e0`).
`FUN_00426c74` walks the tree at the frame boundary, copies them into the live `img+0x81` (E) and
`img+0x78` (alpha), and marks the rectangle dirty only when a value actually changed. The presenter
(`FUN_0040f424`) checks the live E flag: **`E == 0` → nothing is drawn** (a GDI-fallback window is
cleared with a 1×1 `StretchDIBits`); `E == 1 && dirty` → upload/draw (`FUN_0040f538`). Alpha-0 layers
are **not** skipped — they are drawn transparent — so alpha hiding is "empty work" in the official
engine as well; E hiding is not.

**(e) No image operation short-circuits on visibility or size.** Neither the `CGACT` fall-through chain
nor `FUN_00429f19`, `0x42ba64` (RECTPAINT) or the SIZE/MERGE kernels test E, alpha, width or height.
Empty regions simply run zero loop iterations; 1×1 buffers cost one pixel; `SIZE` on a 1×1 source
allocates the minimum buffer. Empty operations are therefore *cheap* in the official engine
(≈68 ns per command) rather than absent, and the per-frame cost of the button system is dominated by
the string building around them (`es._inttostr` + concatenation for every layer name, every frame).

**Consequences for the port**

1. The port now adopts the 0.474 semantics for Euphoria: `CG[ID=missing, no FILE/RID]` does not create a node.
   This removes the 9 696-node spike without a lightweight-layer representation. (Keep the A-rule only
   behind the version switch for later engines.)
2. Mirror the official skip points exactly: hidden (`E=0`) layers leave the frame before pass planning;
   zero-size images produce no surface version, no texture and no pass; `COPY2` with an empty region
   publishes an empty surface (G040 already does this for missing sources). Alpha-0 layers may be
   dropped as well — the official result is a transparent draw, which is invisible either way.
3. Do not try to make the button-system slices cheap by caching across frames in a way that changes
   observable state: the script creates a new blank layer and a new buffer per frame on purpose
   (position-dependent text/knob strips). The saving has to come from cheap empty operations
   (`FILE=''` → 1×1 solid, no texture; `SIZE`/`RESIZE` to 1×1 → drop the buffer) and from skipping
   the string work in AOT, not from deferring the script's commands.
4. The `es.esccg1–3` layers (`es_config.yst` L52 table, L315–320 creation, files under
   `緊急回避用ダミー画像/dummy1-3`, existence probed at L273 and in `es_screenchange.yst` L173–177) are
   a **script-level** convention of ERIS: when a requested widget image is missing, the macros load
   the dummy image instead. The engine's `ERROR` command (cmd 13, `0x45aa4c`) is unrelated to this —
   it only sets the per-command error mode `(&DAT_00665a41)[cmd-1] = SET` (the flag the `CG` handler
   consults for missing layers: 0 = ignore, other = fatal); Euphoria sets it once, in `es_eris.yst`
   L28, for `COM_CGACT`. Neither mechanism creates or hides layers beyond what §7.1 describes, and
   neither is connected to `SYSTEMINFO`.

## 12. SDK manual essentials (relevant to the port) [M]

From `マニュアル/YU-RIS/html/cg/cg.html` and the command reference:

- `CG[ID E A X Y Z SX SY FILE RID MID MFILE MODE …]` creates/updates a layer; `SX/SY` only size a
  **layer set** (`ID` ending in `/`); `E` visibility, `A` alpha (0–255), `Z` draw order (higher = front),
  `MODE` 0–18 blend modes (normal, add, subtract, multiply, divide, screen, light, dark, difference,
  exclusion, …).
- `CGACT` keywords: `SIZE` nearest-neighbour, `SIZE2` bilinear, `SIZE3–5` higher-order filters;
  `COPY` copies image + attributes, `COPY2` image only, `SWAP/SWAP2` exchange two layers;
  `MERGE` combines two layers (source alpha only), `MERGE2` (both alphas); `TRANSITION` builds the
  intermediate image between A and B; `TEXT` draws a string into a layer (`SETSTR`, `BNO` bitmap font
  number); `RECTPAINT` RGB fill / `RECTPAINT2` alpha fill / `RECTPAINT3` RGBA fill; `TRIM` crops fully
  transparent borders; `RESIZE` changes the canvas while keeping the image size.
- Text: `\[r]` newline, `\[p]` page break, `\[c]` click wait (compiled to `'R'/'P'/'C'` codes);
  `TEXT[ID]` selects the message layer; `WORD` adds inline text.

## 13. What this means for the Switch port

- The "one current surface per layer, written at command time" model is exactly what the official
  engine does; there is nothing to replay. Logical versions + copy-on-write are a valid optimisation as
  long as the observable results match §7/§9 (same-size SIZE2 and RECTPAINT in place, MERGE in place,
  new buffers elsewhere).
- The 0.474 engine has **no A-rule**: `CG[ID=missing A=…]` without FILE/RID does nothing. Euphoria's
  9 600 `CG[A=0]` calls at settings close are property writes on existing layers. Creating placeholder
  layers for them is a later-engine behaviour and may diverge from the official 0.474 runtime.
- `RID` (shared image object) is the only aliasing mechanism and Euphoria never uses it.
- Two reference-implementation gaps in `yu-gfx/src/surface/merge.rs` (§7.5): MERGE2 with an opaque
  source layer must use the MERGE colour tail with destination-alpha pre-scaling; all four kernels
  store low bytes without clamping.
- For AOT: the official engine already pre-binds handlers per instruction at load time; LOOP/IF/GOSUB
  state is a fixed layout in `ctx` (§2.1/§6), so a compiled basic block may keep `(script, pc, frames,
  if_depth, loop_depth, gosub_depth, counters)` and stay save/load compatible as long as it updates
  the same fields at the same command boundaries. `LOOP` with count 0 skips the body without
  executing it; `LOOPBREAK` relies on clearing counter/limit so the following `LOOPEND` pops.
- Loop limits below −1 are normalised to 1 at frame creation (`canonical_loop_limit`), so the
  interpreter, the plan layer and the native back edges (`frame.limit < 0` guards included) all run
  the body exactly once like `0x440620`. `IFBREAK`/`IFCONTINUE` additionally reset the LOOP depth
  to the target IF's snapshot (`apply_if_break`).
- Every integer keyword fed by a float expression is converted with the x87 rule before use
  (`trunc_f64_to_i64` in `yu-rt` and `yu-gfx`); the keyword range kinds of §4.1 are documented
  but intentionally not enforced.
- The game's emergency screen is script-side: `es_Scenario`'s main loop polls `@_KEY_ESC` when
  `@es.ESCALLOW == 1` and branches on the ESC-mode variable `@es.GSD(115,17)` (the config screen's
  ESC mode; 0 = task-tray minimise through `es.WindowMinimumTasktray`, 1–3 = dummy picture,
  `> 3` = random 1–3). The non-zero branch calls `es.WindowCamouflage` (`es_ScreenChange`, game
  `yst00020.ybn`): it pauses `:/S0/`, leaves fullscreen, stores the caption, swaps the window
  caption for `$T(91, n)`, creates `CG ID="CAMOUFLAGE"` from `緊急回避用ダミー画像/dummyN` and the black
  `CAMOUFLAGE_BASE` layer, and loops on `WAIT[FRAME=1]` until `@_KEY_ESC == 1`; the second Escape
  removes both layers and restores the caption, fullscreen and BGM. The shipped default of
  `@es.GSD(115,17)` is 0 (the game files do not ship the `緊急回避用ダミー画像` assets). The Switch host
  sends `KEY_ESC` from the Minus button and maps ESC mode 0 to 1 (`yu-host-switch/src/emergency.rs`,
  `Engine::write_variable`), pinned by the ignored engine test
  `normal_runtime_parity.rs::minus_escape_toggles_the_emergency_screen`: at the title screen the ESC
  mode is 0, the host sets it to 1, and Escape creates and then removes `:/W0/CAMOUFLAGE` and
  `:/W0/CAMOUFLAGE_BASE` with no script errors.

## 14. Method and reproduction [S]

- Tooling: Ghidra 11.4.2 headless (Intel macOS; Java 21) for decompilation, Apple `objdump` for linear
  disassembly, `pefile` for PE/IAT layout, Unicorn for function-level execution of the real machine code.
- The SDK binary ships with `YSCom.ycd` (command/keyword definitions in declaration order) and the
  game's VFS ships `ysbin/ysc.ybn` (the runtime command table) and `ysbin/yst_list.ybn` (source-path
  list). Scripts are YSTB v474 with four regions XORed independently by `78 1B 73 30` (`docs/DECRYPT.md` §8).
- Integration evidence lives in `reverse/scripts/run_cgact_matrix.py`, `run_ea_sequences.py`,
  `run_flow_sequences.py` and `run_input_loop.py`; their JSON outputs are checked into
  `reverse/evidence/`. The matrix suite runs the complete CGACT handler for the corpus keyword
  combinations; the sequence suites chain real CG/CGINFO, control-flow and LET/input handlers.
- Render evidence: `run_render_dirty.py` executes dirty-rect propagation, `run_render_boundaries.py`
  covers small/overhanging/reversed regions for RESIZE/ROTATION/SIZE2/RECTPAINT/COPY2,
  `run_render_states.py` runs `0x40d040` against a fake D3D9 device vtable, `uc_compositor.py` /
  `run_render_compositor.py` run the real CPU scene compositor `0x421911` synchronously with real
  worker/blend kernels, `run_render_frame_timing.py` traces main frame tick `0x403f2c`,
  `run_render_samplers.py` records `SetSamplerState` from `0x4599f8`, and `run_render_residuals.py`
  verifies `CGINFO[COLOR]` (`0x437600`) and the `SAVE` zlib thumbnail serializer (`0x445b34`).
- All formulas, addresses, tables and micro-test sites needed for the port are contained in this file;
  no external artifacts are required to implement or verify them.

### 3.1 Euphoria 104-command table (`ysc.ybn` v474, cmd_id = 1-based index) [S]

```
 1 CG          2 CGACT         3 CGEND        4 CGINFO       5 CLIPACT      6 CLIPINFO     7 CSV          8 CSVINFO
 9 DEBUGLIST  10 DIALOG       11 ELSE        12 END         13 ERROR       14 ERRORINFO   15 FILEACT     16 FILEINFO
17 FLASH      18 FLASHEND     19 FLASHINFO   20 FLT         21 FONT        22 FONTINFO    23 FPS         24 G_FLT*
25 G_INT*     26 G_STR*       27 G_VAR*      28 GO          29 GOSUB       30 IF          31 IFBLEND     32 IFBREAK
33 IFCONTINUE 34 IFEND        35 INPUT       36 INT         37 LABEL       38 LABELINFO   39 LET         40 LOAD
41 LOOP       42 LOOPBREAK    43 LOOPCONTINUE 44 LOOPEND     45 MACRO*      46 MATH        47 MATH3D      48 MENU
49 MENUACT    50 MENUEND      51 MENUINFO    52 MIDI        53 MIDIEND     54 MIDIINFO    55 MOUSE       56 MOVIE
57 MOVIEEND   58 MOVIEINFO    59 PLUG        60 PREP        61 REGINFO     62 RETURN      63 RETURNBREAK 64 RETURNCODE
65 S_FLT*     66 S_INT*       67 S_STR       68 S_VAR*      69 SAVE        70 SAVEEND     71 SAVEINFO    72 SOUND
73 SOUNDEND   74 SOUNDINFO    75 STR         76 SYSTEM      77 SYSTEMINFO  78 TASK        79 TASKEND     80 TASKINFO
81 TEXT       82 TEXTINFO     83 TRAY        84 VAR         85 VARACT      86 VARINFO     87 WAIT        88 WINDOW
89 WINDOWEND  90 WINDOWINFO   91 WORD        92 YMV         93 YMVEND      94 YMVINFO     95 _          96 _IFDEF*
97 _IFNDEF*   98 _IFEND*     99 PRODUCT     100 SYSTEMMODE* 101 COMPILEMODE* 102 RELEASEMODE* 103 PROJECTFOLDER* 104 (error strings)
```
`ysc.ybn` v474 lists `CDDA` first (file index 1); the engine's command number — the handler-table index
and the decoder's `eax` — is the file index minus one (CG = 1, PRODUCT = 99), the numbering of the table
above and of `game_map.handler_slots()`. `p3_decoder_table_vectors.json` (`run_p3_decoder_table.py`)
records the keyword list `[name, flag, kind]` of every command as the real decoder read it; the port's
`YscmTable` equals all 104 lists (`decoder_table_matches_the_real_decoder_on_every_command`).
`*` = no runtime handler (NULL slot; compile-time only). Full CGACT keyword indices are in §7.3 order;
YSCD order: 0 ID, 1 ID2, 2 ID3, 3 ID4, 4 Z2, 5 SET, 6 SET2, 7 SETSTR, 8 X, 9 Y, 10 X2, 11 Y2, 12 SX,
13 SY, 14 FX, 15 FY, 16 FX2, 17 FY2, 18 FSX, 19 FSY, 20 SIZE, 21 SIZE2, 22 SIZE3, 23 SIZE4, 24 SIZE5,
25 ROTATION, 26 ROTATION2, 27 SAIDO, 28 MEIDO, 29 SEPIA, 30 MERGE, 31 MERGE2, 32 TRANSITION,
33 TRANSITION2, 34 XOR, 35 AND, 36 TRIM, 37 RESIZE, 38 AKARUSA, 39 MONO, 40 VERTICAL, 41 HORIZONTAL,
42 MOSAIC, 43 BLUR, 44 BLUR2, 45 BLUR3, 46 BLUR4, 47 DIFFUSION, 48 RASTER, 49 RASTER2, 50 RASTER3,
51 REVERSE, 52 RECTPAINT, 53 RECTPAINT2, 54 RECTPAINT3, 55 WHIRLPOOL, 56 BNO, 57 TEXT, 58 COPY,
59 COPY2, 60 SWAP, 61 SWAP2, 62 TEXCOPY.

## 15. Systematic audit of 0.495-derived rules and remaining port semantics [S, C]

Windows differential trace and official per-frame command counts are intentionally out of scope.
Everything below was verified statically on **both** 0.474 builds (SDK 2012 and game 2014).

**Evidence audit & corrections made in this pass:**

| Claim | Status | Note |
|---|---|---|
| Six rendering questions (§10), MERGE formulas & 22 540 vectors (§7.5), control-flow stacks (§6), SAVE thumbnail (§9) | **Closed [U]** | Cross-checked in both builds; key kernels/handlers executed under Unicorn on both builds. |
| RESIZE fill value | **Closed [U]; port fixed** | `0x4370d6` is `pushl 0x596738`, a load of `DAT_00596738 == 0x00808080`, not an immediate colour. The real resize/fill/copy functions produce the 2×2→4×3 BGRA vector in §7.7b; both `yu-render` backends fill with that value (§7.3d consumer). |
| `RECTPAINT` partial regions | **Closed [U]** | 24 corpus sites use `SET+Y+Y2+RECTPAINT2`; the port rejected any partial region as unimplemented. Engine rule and vectors in §7.7. |
| Complete CGACT handler | **Closed [U]** | The 41-vector matrix in §7.3b covers real argument decoding, one-time ID lookup, COPY2 resizing, MERGE edge regions, RESIZE borders, SIZE/SIZE4 gating, RECTPAINT variants, TRANSITION, tone ops, priority and TEXT/BNO. Clamp ends at w−1/h−1; only the listed 12 keywords bypass it. SIZE and MEIDO terminate the command (§7.3). |
| `LET` system-variable writes | **Closed [U, C]** | The strict root-lvalue walk finds 75 writes across 17 slots: 24 dedicated stores plus 51 generic input-counter writes. Array-subscript references are excluded; the conditional generic store rule is in §15.4a. |
| MERGE2 opaque vector | **Closed [U]** | Normal S=256 dispatch selects `0x402444` and produces `(200,100,50,255)`. `(199,99,51,255)` is a direct `0x402340` probe with `den=256` and signed division; it is not an output of `0x402444` (§7.5). |
| `img+0x99` single writer (`CG[REMALLOC]`) | **Static [S]** | One write site in each image (`mov %dl, 0x99(%ebp)` at `0x42121f`, game `0x42171b`; value through `0x4217e0`, §7.7b); the only other access is the SIZE entry's `cmp byte ptr [ebx+0x99], 1` (`0x43094a`, game `0x43041a`). |
| BNO / FONT / text state | **Closed [U]** | Six BNO vectors, four metric/cache groups and four text-state groups are in §5/§7.9/§7.9a. Default DRAWMODE=0 writes the full cell; DRAWMODE=1 is ink-only. No original pre-baked bitmap atlas exists. |
| SIZE nearest / both SIZE2 bilinear paths / SIZE4 / ROTATION / SAIDO | **Closed [U]** | Exact scalar formulas and boundary vectors are in §7.8–§7.8c. Direct and threaded SIZE2 differ; actual SIZE4=4 has two box-filter paths, while unused SIZE4=1 and negative ROTATION leave defined regions unwritten. Corpus gating: compiled code shows only SAIDO SET=32 and RZ=0, with no official runtime trace; SD/RZ are unclamped on save/load, so both remain reachable-by-state (§7.8d). |
| SAIDO data flow / ROTATION expression | **Closed [U, C]** | All 86 SD setters pass 32 or 128 and guards remove 128. ROTATION SET is `360*1000000-RZ`, not float 48. Neither SD nor RZ is clamped on SAVE/LOAD, so high SAIDO and nonzero ROTATION stay reachable-by-state and remain in the compatibility profile (§7.8d); only a full official trace could prove them unreachable. |
| REMALLOC resize | **Closed [U]** | Reuses the allocation and updates w/h, but still runs the pixel kernel (§7.8a). |
| Game layer/img ctor labels | **Closed [U]** | The game's root-layer creation `0x45af58` (SDK `0x458f38`) allocates a 0x38 layer node + a 0x600 image; the bare image constructor is `0x45e9c4`. |
| Unicorn control flow / LET | **Closed [U]** (host stubs stated) | Complete LET has 14 dispatch/read-back vectors (§15.4b). Twenty entry vectors plus the sequence suite in §6.2 cover LOOP/GO/GOSUB/RETURN/BREAK/CONTINUE/IFEND/TASK/WAIT, including typed arguments, cross-script tables and multi-instruction state. |
| LOAD and game recovery | **Closed [U]** (component level) | Real LOAD restores one variable or one 2×2 image while all whole-game sentinels remain unchanged. The port-owned full snapshot contract is explicit in §9.2. |

### 15.1 Rules inherited from 0.495 (`DIV-GFX-xxx`) vs. 0.474

| Upstream rule | 0.474 SDK | 0.474 game | Status for Euphoria |
|---|---|---|---|
| `DIV-GFX-016` pure `CG[ID]` probe on a missing layer returns −1, no node | Missing layer without FILE/RID returns **0** (`0x4215c6`), unless the per-command error flag `0x665a41` is set (`ERROR`, `0x45aa4c`) → fatal 0x18b6e | Same (`0x421b26`) | Keep no-node semantics; return code is 0, not −1. |
| `DIV-GFX-102` `CG[ID A=0]` on a missing layer creates a 1×1 blank layer | **Absent** — A is ignored when no FILE/RID. Blank layer = `CG[ID E=1 Z=1 FILE='']` | Absent (`0x421b35`) | Remove the A-rule for 0.474; eliminates the 9 696-node settings-close spike. |
| `DIV-GFX-097` deferred materialization of hidden portrait COPY2 loses pixels in transitions | No lazy materialisation exists: every layer owns an eager CPU buffer | Same | Our invariant ("a deferred version must hold immutable pixels / protected GPU resource / complete immutable dependency graph") is consistent. |
| `DIV-GFX-056` half-width advance is `SX/2` (`Likely`) | GDI rasterises 1-bpp glyphs (`0x43d4c8`); advance comes from the glyph measurement, not `SX/2` alone | Same | Use the port's font metrics; verify layout properties and approved game keyframes, with no Windows GDI differential. |
| `DIV-GFX-076` in-place TEXT ↔ image op order | Text is pixels in the layer buffer; page break wipes the whole layer (`0x404828`) | Same (`0x4048d8`) | Single-surface ordered writes confirmed. |
| `DIV-GFX-082` UTF-8 localized build | Official build is CP932; our port uses GBK/UTF-8 translation data | Same | Port-specific patch, not an engine rule. |

### 15.1b Game-build verification of the remaining handlers [U]

**Executed on the game build [U].** `reverse/scripts/run_cgact_pixels.py` runs its 97 command-level
pixel vectors on `game/euphoriaHD.exe` as well (`uc_cgact_game.py`, the address-for-address twin of
the SDK harness) and asserts every row identical: `reverse/evidence/cgact_pixels_game.tsv`. No
game address in that harness is a guess. `reverse/scripts/map_sdk_to_game.py` turns each SDK function
body into a byte pattern with every relocated byte wildcarded (`call/jcc rel32`, absolute
`imm32`/`disp32`), finds the unique match in the game `.text`, and pairs the absolute operands of the
two copies instruction by instruction (`reverse/evidence/sdk_game_map.json`, `map_calls.py` for
relative callees); that is where the game data addresses come from (ctx `0x7e4474`, pc `0x7e4488`,
decoder tables `0x7e4490..0x7e449c`, evaluator dispatch base `0x7e45e4`, tag table `0x79ac00`
(`eval_tags_game.json`), int/str tables `0x662020/0x6628a0/0x662a40`, worker job `0x793204`,
events `0x794c00..0x794e00`, `SetEvent`/`WaitForSingleObject` IAT `0x570240/0x57023c`, worker gate
`0x5976f4`, CPU bytes `0x5b44ec/f0`, CRT function pointers `0x5b4480..0x5b448c`). Functions whose
prologue changed (CGACT entry `0x426a20`, decoder `0x420415`, lookup `0x423145`, loader `0x423650`,
evaluators `0x41dd74/0x41dda4/0x41de24`, engine init `0x4032f8`/`0x454f2c`, worker loop `0x41cfc0`,
nearest worker `0x41dad0`, RESIZE `0x436b21`, MERGE/MERGE2 `0x4355a4/0x435b44`, release `0x43700c`)
were located by matching their bodies from a small offset and confirmed by the paired operands. Two
facts the run established that static comparison had not: the **game image struct shifts `X/Y/w/h/alpha/
flag/E` by +8** (`X/Y` at `+0x68/+0x70` — the CG dispatcher's struct copy `0x42abb3/0x42abbf →
0x42a653/0x42a65f` is the witness, `game_map.instruction_displacement` — then
`+0x78/+0x7c/+0x80/+0x86/+0x89`; the fields up to the refcount at `+0x50` and the buffer pointer at
`+0x90` stay, §2), and the
game evaluator dispatch is `call *0x7e45e4(,type,4)` while the startup fills slot 19 (`0x7e4630`)
with `0x41dd40` (the string evaluator).

All graphics conclusions now have a verified game-build counterpart:

| Item | Game address | Verified behaviour |
|---|---|---|
| MERGE kernels | `0x402668` / `0x402598` / `0x4024c8` / `0x4023c4` (table init `0x403412–0x403430`) | Instruction-for-instruction identical to SDK `0x4025e4` / `0x402514` / `0x402444` / `0x402340`; lookup tables at T1 `0x61081e`, T2 `0x769200` |
| SIZE family | dispatcher `0x430308`; SIZE2 direct/setup `0x4103a4`/`0x410f8c`; SIZE4 `0x4320cc` | Same three allocation paths (new malloc + `free(old)`; same-size in-place rewrite of dst buffer; REMALLOC reuse), but REMALLOC still executes the kernel. Exact formulas and vectors are in §7.8a/b. |
| COPY / COPY2 | dispatcher `0x4299a1`, copy kernel `0x42b528` | flag28=0 path mallocs `4w + 8 + h*(4w+4)`, row-memcpys the source buffer, frees old, publishes buffer (`+0x90`) and w/h (`+0x78/+0x7c`); COPY metadata list in §15.2 item 7 |
| CGEND release | `0x43700c` (called from CGEND `0x436f14`) | 64-bit refcount `--`; at zero releases GPU texture (`0x40b754`), frees buffer `+0x90` and strings `+0x4c/+0x1f8` |
| CGINFO[COLOR] | inside `0x437114` (`0x437798–0x4377b4`, `0x437907–0x437923`) | Bounds-checked read of `img+0x90`, packs `B \| G<<8 \| R<<16`, −1 outside |
| Control flow | IFBREAK `0x43f59c`, LOOPEND `0x4412fc`, GO `0x43e904`, GOSUB `0x43eaa4`, RETURN `0x445868`, INT `0x43f7a8` | Same `ctx` offsets and INT zeroing as SDK |



| # | Item | Official 0.474 behaviour (SDK / game) | Our engine today | Verdict |
|---|---|---|---|---|
| 1 | **E/A deferral** | Full state machine in §7.1a. Normal-image CGACT, FILE, RESIZE and SIZE do **not** flush; frame boundary, group-ID CGACT and group SX/SY do. Relative A uses live A. COPY preserves target pending E. CGINFO reads live fields. Game build: identical (`ea_lifecycle_vectors_game.json`, `ea_sequence_vectors_game.json`). | Separate live/pending E/A, the three flush categories, live-based relative A and COPY pending-E preservation are implemented and covered by command vectors. | Consistent. |
| 2 | `CG[SX/SY]` | Valid **only for layer sets** (`ID` ending in `/`); resizes the canvas (`0xFF000000` fill + top-left copy). Never scales a normal image layer. Game build: identical (`render_compositor_vectors_game.json`). | Group/display_rect path only | Consistent. |
| 3 | Transparent-pixel normalisation | After every decode, `alpha == 0` pixels become **`0x00808080`** (B=G=R=128, A=0): SDK `0x426af0` (`DAT_00596738`), game `0x4265b0` (`DAT_00597738`) Game build: identical (`p0_redeclare_vectors_game.json`; normaliser `0x426af0 → 0x4265b0`, matcher-paired). | `decode_asset` normalises every transparent pixel; `FILE=''` creates and rebinds to the same 1×1 transparent-grey value. RECTPAINT2, CGINFO, COPY and SAVE preserve its RGB. | Consistent. |
| 4 | Text page clear / full stop | Page break `memset`s the **entire** text-layer buffer to 0 (clear setup `0x404828`, game `0x4048d8`; the CRT zerofill call `0x40483a`, game `0x4048ea`), wiping any image ops on that layer; TEXT does not clear; page full stops output without auto-clearing. Game build: identical (`text_state_vectors_game.json`). | `PageClear` publishes a whole-surface zero RGBA version and clears derived text state; TEXT selects the shared writable surface without clearing it. | Consistent. |
| 5 | Control-flow stacks | IFBREAK/IFCONTINUE pop n IF levels and reset the LOOP depth to the target IF's snapshot; GOSUB does not reset IF/LOOP depths; RETURN does not restore them; GO resets depths to the label record (+ GOSUB-frame base in subroutines); LOOP 0 skips body; only limit −1 is infinite (≤ −2 runs once); LOOPEND's continue path resets the IF depth to the loop snapshot; LOOPBREAK clears counter/limit; max 64 each. Game build: identical (`flow_command_vectors_game.json`, `flow_sequence_vectors_game.json`, `p0_flow_let_ops_vectors_game.json`). | `apply_if_break` (loop-depth reset), `canonical_loop_limit` + `loop_continues` (shared by interpreter, plan and native back edges) with unit tests | Consistent. |
| 6 | `INT`/`FLT`/`STR` runtime redeclaration | Zeroes all 8 value dwords, sets type and dimension sizes, then evaluates SET (`0x43eacc`/`0x43c6ec`/`0x447fdc` SDK; `0x43f7a8` game) Game build: identical (`p0_redeclare_vectors_game.json`: INT `0x43eacc → 0x43f7a8`, FLT `0x43c6ec → 0x43d3c8`, STR `0x447fdc → 0x448fbc`; SET is read through the new type's evaluator — a FLT declaration expects the double tag the decoder emits). | `reset_declared` (`value.rs:1688`) resets slot and applies init | Consistent. |
| 7 | COPY attributes / COLOR | `COPY` (op 6) copies image + live E/A, x/y, second alpha, pending A, flags and both file names; clears `+0x9c`; does **not** copy pending E or the GPU texture. `CGINFO[COLOR]` returns `B \| G<<8 \| R<<16` from `img->0x90`, −1 out of bounds. Game build: identical (`cgact_matrix_vectors_game.json`, `render_residual_vectors_game.json`). | COPY attribute timing and COLOR packing/−1 are implemented. | Consistent; Euphoria uses neither COPY nor RID. |
| 9 | LET compound operators | Op table `0x7e09f8` / `0x7e0a1c`: `= += -= *= /= %= &= \|= ^=`; `x /= 0` and `x %= 0` leave the variable untouched; an INT target meets the truncated int64 RHS; a FLT target does IEEE-double `= += -= *= /=` (process control word 0x027F, §15.6) and int64 `%= &= \|= ^=` on both operands truncated; `0.1 %= 0.2` raises #DE in the engine. Game build: identical (`p0_flow_let_ops_vectors_game.json`; operator tables `0x7e49b0` / `0x7e49d4` from the game's own initialiser, §1). | `compound` / `compound_div_rem` / `compound_bitwise` and `int_compound_op`, unit-tested against `p0_flow_let_ops_vectors.json` (`let_compound_ops_match_the_0474_operator_table`); the port keeps the value on the #DE input | **Fixed** (was `0` on divide by zero and float `fmod`; FLT `&= \|= ^=` were `Unimplemented`). |
| 10 | Keyword range kinds (§4.1) | Decoder rejects out-of-range integer keywords with `0x18a88/0x18a92/0x18a9c/0x18aa6` before the handler runs. Game build: identical (`p0_arg_range_vectors_game.json`). | Not enforced (no correct-play effect); documented | Documented. |
| 11 | Float-typed integer keywords | x87 truncation toward zero, `i64::MIN` when not representable (`0x41d8c0`, §15.3a); `CG X/Y` are int64 fields (`img+0x60/0x68` — `+0x68/+0x70` on the game build — the harness reads the low dword, so `2500000000.0` shows as −1794967296). Game build: identical (`p0_arg_range_vectors_game.json`). | `trunc_f64_to_i64` at every conversion (`yu-rt` evaluator, store, typed params, MATH3D; `yu-gfx::int_arg`, fast `CG` and the general `apply_layer_params` path through `kw_int`) | **Fixed** (`yu-gfx` dropped non-integral floats; `Z` rounded; the general path kept fractional `X`/`Y` and rejected fractional `A`/`T`; both paths replay `cg.float_args`). |
| 8 | MODE 0–18 | Exact scalar/MMX integer kernels in §8.2.3, executed on both runtimes; the game build changes per-pixel Normal `A<256`/`A>=256` and full-effect Screen. Game build: the three changed kernels recorded in `cpu_blend_grid_game_diff.json`; the six-mode vectors differ only in the full-effect Screen pair (`p1_math3d_and_blends_vectors_game.json`). | Soft ships `RowKernel` with `KernelBuild::Game` (exact on both evidence sets). GPU Normal MMX now uses the clean game per-channel formula; other GPU modes retain the fixed-function reduction. | **Soft closed on both runtimes; GPU reopened**: Normal MMX has the fixed-pipeline ±1 rounding residual, other modes and the first-row `mm3` entry state remain open. |
| 12 | Compound `*=` / `/=` on command arguments | `0x426f14` applies `= += -= *= /=` (`__allmul` / `__alldiv`, `/= 0` keeps the value) to the live property (`ea_sequence_vectors.json` `cg_alpha_operator_matrix`). Game build: identical (`ea_sequence_vectors_game.json`). | `ArgValue::compound` preserves the operator through interpreted and compiled CG; `apply_layer_params` evaluates against the live property, clamps afterward and preserves `/= 0`. `ea_sequence_matches_0474_vectors` covers all five operators and zero division. | **Fixed for CG** (other domains remain explicit unsupported pending their own evidence). |
| 13 | Text cell that does not fit | `0x405d88` rejects a glyph cell whose `x + size − 1 > w − 1` (or y) as a whole — no partial right/bottom write (`bno_command_vectors.json` `right_edge_rejects_whole_cell`); X < 0 is clamped to 0 by the command. Game build: identical (`bno_command_vectors_game.json`; cell blit `0x405d88 → 0x4060d0`). | `ImageGlyph::paint` and `GlyphImage::draw_onto` check right/bottom endpoints before writing and reject the whole cell; both axes and unchanged destinations are covered. | **Fixed**. |
| 14 | `FPS[SKIP]` / frame skip | `[0x5b3600]` makes `0x412644` skip compose, present and the dirty-tree clear for one frame while the VM and the E/A flush still run (`render_frame_timing_vectors.json` `frame_skip_0x5b3600`: live alpha updated, dirty preserved, flag cleared); 2 corpus sites use `SET+SKIP` (yst00009 pc90). Game build: identical (`render_frame_timing_vectors_game.json`). | `Vm::take_skip` consumes the flag per tick. The engine reuses the previous output without committing baked state or replacing `last_frame`; Switch presents only rendered frames. `frame_skip_tests` verifies the next frame composes the preserved dirty content. | **Fixed**. |
| 15 | GPU transition shader channel read | Per-channel mask read for opaque layers with softness 1..255 (job `0x66`); blue-only otherwise. Game build: the masked-job channel read is identical (`p0_transition_mask_vectors_game.json`). | Normal masked jobs use two fixed-blend passes: destination multiplication by per-channel inverse coverage, then source contribution; alpha writes stay disabled on GPU (the CPU opaque `TA != 256` path writes the mask-controlled alpha byte). Other jobs retain PSC. | **Supported for Normal with the fixed-function coverage approximation** (CPU kernels exact); other jobs remain open. |

### 15.3 Expression evaluator and remaining kernels [S, U]

- Evaluator: six typed entry points (`0x41d890/0x41d8c0/0x41d744/0x41d85c/0x41d914/0x41d940`) call the
  tag machine `0x41d780` (`(tag u8, len u16, data)` items → `0x798e60[tag]`). `/` (`0x41f44c`) and `%`
  (`0x41f500`) return **0 on division by zero** (no fault), otherwise signed 64-bit `__alldiv`/`__allrem`.
  Float→int sets FPU control word `|0xC00` = **truncation toward zero** (`0x41d8e7–0x41d901`).
  Array `]`/`)` (`0x41e360`) checks `dims[d] − 1 < (unsigned)index[d]` per dimension: out of bounds
  (negative or ≥ dim, on reads and writes) is **fatal error 0x1a202**. Variable slot cap = 1000 user
  variables; undeclared slot → fatal 0x1a5ea. Strings use lazily allocated 4 KB temporary slots
  (`0x7971c0[]`), copied once into the destination at the end of evaluation (`0x41d780` tail).
- **Dynamic tag coverage [U]**: `run_p3_eval_tags.py` executes the real tag machine on both builds
  for all 31 tags registered in `eval_tags.json` (63 vectors; `reverse/evidence/p3_eval_tags_vectors.json`,
  4/4 identical across builds). It confirms tag 0 unknown → `0xdbbbe` (900030), array bounds → `0x1a202`,
  undeclared variable → `0x1a5ea`, nested parentheses, multidimensional reads, `]`/`)` index checks,
  variable reference/index tags, string literal escapes, int64 wrap/divide/remainder boundaries, x87
  float-to-int boundaries (`2^63`, ±Inf, NaN → `INT64_MIN`), casts 105 (to int) and 115 (to string:
  `1.5` → `"1.500000"`, `π` → `"3.141590"`, negative integers), and the temporary-string boundary:
  two 4096-byte temporary slots are allocated; 4095-byte concatenation fits with the next slot's first
  byte unchanged, while 4096 bytes write the terminating NUL into the adjacent slot's first byte
  (`next_slot_first_byte=0`, `overflowed_slot=true`) rather than returning a clean error. The port's
  evaluator (`yu-rt::expr`) replays all 63 vectors and keeps an explicit safe-output policy for
  oversized strings. `eval_tags_game.json` was corrected to the game startup table `0x45cfb0`.

### 15.3a AOT numeric and nesting boundary vectors [S, U]

The real tag evaluator was executed with INT64 tag `0x4c`, double tag `0x46`, unary-minus tag `0x52`
and the arithmetic operator tags. All integer results are the low 64 bits; signed division/remainder
truncate toward zero, with remainder taking the dividend's sign.

| Expression | Official result |
|---|---:|
| `INT64_MAX + 1` | `INT64_MIN` |
| `INT64_MIN − 1` | `INT64_MAX` |
| `INT64_MAX * 2` | `−2` |
| `INT64_MIN * −1` | `INT64_MIN` |
| unary `−INT64_MIN` | `INT64_MIN` |
| `INT64_MIN / −1` | `INT64_MIN` (CRT unsigned-magnitude algorithm; no #DE) |
| `INT64_MIN % −1` | `0` |
| `1 / 0`, `1 % 0` | `0`, `0` |
| `−7 / 2`, `−7 % 2` | `−3`, `−1` |

Float→int uses x87 `fistpll` after ORing the control word with `0xC00`. Real evaluator vectors:

| Input double | Official int64 |
|---|---:|
| `1.9`, `−1.9` | `1`, `−1` |
| `2^63` (not representable as int64) | `INT64_MIN` |
| below `INT64_MIN` | `INT64_MIN` |
| `+Inf`, `−Inf`, NaN | `INT64_MIN` |

`INT64_MIN` here is the x87 **integer indefinite** result for invalid conversion, not saturation. AArch64
conversion instructions do not share all of these default results, so AOT must implement the rule
explicitly. Every script-visible conversion in the port goes through `trunc_f64_to_i64`.

**LET compound operators [U].** The left record's operator byte indexes the function table
`0x7e09f8[op]` for INT targets (`0x41f7c0` assign, `0x41f810` `+=`, `0x41f860` `-=`, `0x41f8b0` `*=`
via `__allmul`, `0x41f90c` `/=` via `__alldiv`, `0x41f978` `%=` via `__allrem`, `0x41f9e4` `&=`,
`0x41fa34` `|=`, `0x41fa84` `^=`; init `0x45ab74`) and `0x7e0a1c[op]` for FLT targets (`0x41fad4`
assign, `0x41fb24` `+=`, `0x41fb70` `-=`, `0x41fbbc` `*=`, `0x41fc08` `/=`, `0x41fc68` `%=`,
`0x41fd24` `&=`, `0x41fdc8` `|=`, `0x41fe6c` `^=`). `/= 0` and `%= 0` jump straight to the epilogue:
**the variable keeps its value** (expression `a / 0` is 0, a different rule). The right-hand side is
the already-converted int64 for an INT target (a float RHS is truncated first, so `@i -= 2.7`
subtracts 2 and `@i /= 2.7` divides by 2: `10 /= 2.7` → 5, `10 %= 2.7` → 0). For a FLT target the
right-hand side goes through the float evaluator (`0x41d940`):

| FLT operator | Semantics | Vectors |
|---|---|---|
| `=`, `+=`, `-=`, `*=`, `/=` | x87 arithmetic under the process control word = IEEE double; `/= 0.0` writes nothing | `-7.9 -= 2.9` → `-10.8`, `0.1 += 0.2` → `0.30000000000000004`, `123456789.0 *= 1.0` → `123456789.0`, `100.5 /= 7.0` → `14.357142857142858` |
| `%=`, `&=`, `|=`, `^=` | int64 operation on both operands truncated toward zero (`fistp`), stored back as a double; `%= 0.0` writes nothing | `100.5 %= 7.0` → `2.0`, `-7.9 %= 2.9` → `-1.0`, `10000000000.0 %= 7.0` → `4.0`, `100.5 &= 7.0` → `4.0`, `-2.5 &= 7.0` → `6.0`, `100.5 \|= 0.0` → `100.0`, `10000000000.0 \|= 7.0` → `10000000007.0` |

The zero check is on the double, so `0.1 %= 0.2` passes it, truncates to `0 % 0` and reaches
`divl %ecx` in the CRT remainder helper (`0x4606c9`): integer divide error (#DE, no handler in the
engine). The port keeps the value there (the same rule as `%= 0`) instead of reproducing the crash —
a deliberate difference, pinned by `let_compound_ops_match_the_0474_operator_table`. Evidence:
`reverse/evidence/p0_flow_let_ops_vectors.json` (every operator × 13 value pairs plus the five
INT-target/float-RHS cases, all through the real `0x43ed98`). Corpus: ops 0–7 used
(`=` 10 761, `+=` 960, `-=` 116, `*=` 203, `/=` 24, `%=` 10, `&=` 2, `|=` 25; `^=` unused), all
`%=` targets are INT.

The 4 KiB string temporary is an allocation size, **not a truncation limit**. `0x41ecf8` concatenates
with unbounded strlen/memcpy and writes a terminator at the combined length; `0x41d780` likewise copies
the resulting length without a 0x1000 check. Thus 4095 non-NUL bytes plus NUL fit exactly; 4096 bytes
write NUL one byte past the allocation, and longer strings overwrite progressively more heap memory.
(CP932 character count is not the relevant unit.)
There is no official truncated string or clean error result to reproduce. Valid port inputs should stay
within the allocation; oversized input requires an explicit port safety policy rather than a claim of
original truncation semantics.

Control-flow limits add two final boundaries:

- LOOP limit −1 alone means infinite. Limit 0 skips the body. Limit −2 (and other negative values except
  −1) pushes the loop and enters the body once; at LOOPEND, signed `counter >= limit` is already true and
  the frame pops. Unicorn with counter=1/limit=−2 confirmed depth 1→0 and unchanged exit pc.
- IF/LOOP BREAK and CONTINUE accept n<1 as a no-op. `n=depth+1` takes fatal error `0x18bb4`. For
  `n>depth+1`, the handlers only test `depth−n+1 != 0`, then use the negative result as an array index
  and byte-truncate the depth (`0x43e8c0`, `0x43e948`, `0x4404d8`, `0x440590`). This is out-of-bounds
  state corruption, not a deeper unwind or a clean error; no valid AOT result exists for that input.

### 15.4 The 75 actual system-variable root writes [S, U, C]

A strict `(tag u8,len u16,data)` walk covers 12,102 LET assignments with zero parse failures. System
references use tag `0x56`; their data is `(scope byte, slot u16)`. Only the first variable reference is
the assignment root: references inside array subscripts are reads, not additional writes. This yields
**75 root writes across 17 slots**, comprising the 24 dedicated stores below and 51 generic input-counter
writes in §15.4a.

The old high-level decoder also treated payload bytes as opcodes and misread integer RHS `42 01 00 00`
as 1. It is tag `0x42`, length 1, data 0. Consequently **all 20 numeric dedicated stores below assign
0**, and all four string stores assign `""`. They clear state; none is a request to execute a
window/menu/input action.

Effect codes used in the site table:

- **T**: immediate C-string copy to the current text context; read-back is `""`. No text-layer clear,
  cursor change, glyph invalidation or frame flush occurs in LET. The next text-output operation sees
  the empty string.
- **W**: clear one window-event byte; read-back is 0. No WinAPI call or flush occurs. A later OS window
  event can set it again.
- **M**: clear the 64-bit menu-code latch; read-back is 0. No menu is invoked. A later menu event replaces it.
- **I**: clear one 32-bit last-input latch; read-back is 0. Key-state arrays, mouse coordinates and button
  hardware state are not cleared. A later input event replaces it.

LET is SDK `0x43ed98`, game `0x43fa74`; the table gives the specific SDK/game store block.

| Script (`.yst`) | pc / line | Variable = value | Store SDK / game | Effect |
|---|---|---|---|---|
| es_scenario | 204 / 472 | `_WINDOW_EXEC_CLOSE = 0` | `0x43f42a` / `0x440106` | W |
| es_scenario | 217 / 536 | `_WINDOW_EXEC_MIN = 0` | `0x43f443` / `0x44011f` | W |
| es_scenario | 239 / 565 | `_MENUCODE = 0` | `0x43f48e` / `0x44016a` | M |
| es_scenario | 248 / 582 | `_MENUCODE = 0` | `0x43f48e` / `0x44016a` | M |
| es_scenario | 252 / 588 | `_MENUCODE = 0` | `0x43f48e` / `0x44016a` | M |
| es_scenario | 265 / 659 | `_MENUCODE = 0` | `0x43f48e` / `0x44016a` | M |
| es_scenario | 266 / 660 | `_WINDOW_EXEC_CAPTION = 0` | `0x43f411` / `0x4400ed` | W |
| es_scenario | 494 / 1387 | `_WINDOW_EXEC_CLOSE = 0` | `0x43f42a` / `0x440106` | W |
| es_screenchange | 96 / 201 | `_WINDOW_EXEC_CLOSE = 0` | `0x43f42a` / `0x440106` | W |
| es_select | 488 / 841 | `_KEYLAST = 0` | `0x43f3f8` / `0x4400d4` | I |
| es_select | 489 / 842 | `_MOUSELAST = 0` | `0x43f3df` / `0x4400bb` | I |
| es_select2 | 132 / 427 | `_KEYLAST = 0` | `0x43f3f8` / `0x4400d4` | I |
| es_select2 | 133 / 428 | `_MOUSELAST = 0` | `0x43f3df` / `0x4400bb` | I |
| es_txexec | 0 / 9 | `_KEYLAST = 0` | `0x43f3f8` / `0x4400d4` | I |
| es_txexec | 1 / 10 | `_MOUSELAST = 0` | `0x43f3df` / `0x4400bb` | I |
| es_txexec | 78 / 119 | `_KEYLAST = 0` | `0x43f3f8` / `0x4400d4` | I |
| es_txexec | 79 / 120 | `_MOUSELAST = 0` | `0x43f3df` / `0x4400bb` | I |
| es_text | 101 / 173 | `_TEXT = ""` | `0x43f0a8` / `0x43fd84` | T |
| es_text | 102 / 174 | `_TEXT_FLAG = ""` | `0x43f056` / `0x43fd32` | T |
| es_text | 174 / 313 | `_TEXT = ""` | `0x43f0a8` / `0x43fd84` | T |
| es_text | 175 / 314 | `_TEXT_FLAG = ""` | `0x43f056` / `0x43fd32` | T |
| es_text | 1089 / 1739 | `_KEYLAST = 0` | `0x43f3f8` / `0x4400d4` | I |
| es_text | 1094 / 1740 | `_MOUSELAST = 0` | `0x43f3df` / `0x4400bb` | I |
| es_text | 2211 / 3803 | `_WINDOW_EXEC_CLOSE = 0` | `0x43f42a` / `0x440106` | W |

The backing state and its real producers/consumers are:

| Variable | Backing state and read-back | Event producer / later consumer |
|---|---|---|
| `_TEXT` | `text_ctx+0x38` char pointer; evaluator string case 100 at `0x41de04` | Text output adds numeric cursor `text_ctx+0x68` to this base (`0x404afc`); LET does not advance/reset that cursor. |
| `_TEXT_FLAG` | `text_ctx+0x3c` parallel flags pointer; case 101 at `0x41de04` | Text output reads the flag at the same character offset, including `'2'` branches in `0x404afc`; no immediate rendering on write. |
| `_WINDOW_EXEC_MIN` | byte `0x7e0698`; read `0x4422d7` | OS handler writes at `0x4524a1`; script polling/clearing is the only observed cycle. |
| `_WINDOW_EXEC_CLOSE` | byte `0x7e069c`; read `0x4422ca` | OS handler sets 1 at `0x45242b`; LET zero does not close a window. |
| `_WINDOW_EXEC_CAPTION` | byte `0x7e06a0`; read `0x4422bd` | OS handler writes at `0x451d4f`; LET zero does not change the caption. |
| `_MENUCODE` | int64 `0x7e0168/0x7e016c`; read `0x442286` | WM_COMMAND path stores `wParam & 0xffff` at `0x45177f`; LET zero issues no command. |
| `_KEYLAST` | int32 `0x7e0684`; read `0x44219f` | Window-message path writes the last key code (for example `0x451f04`); LET zero is only a latch reset. |
| `_MOUSELAST` | int32 `0x7e0688`; read `0x442194` | Button messages write 1/2/4 at `0x451d82`, `0x452045`, `0x45202f`; LET zero does not synthesize a click. |

The dedicated-store sites are exactly the 24 rows above.

### 15.4a Generic input-counter writes (the other 51 roots) [S, U, C]

The remaining slots are `_INP`, `_MOUSE_L`, `_MOUSE_R`, `_KEY_H`, `_KEY_F7`, `_KEY_F12`, `_KEY_BS`,
`_KEY_ENTER` and `_KEY_SPACE`. LET maps ordinary key/button IDs through `0x6658c3` and calls the common
store helper SDK `0x43f4b4`, game `0x440190`. `_INP` has its own entry SDK `0x43f3a3`, game `0x44007f`:
index 0 or a negative index is ignored; a valid index uses the same helper.

The backing values are signed 64-bit counters at SDK `0x661740[index]`, game `0x6634e0[index]`; the
per-counter state byte is SDK `0x661340[index]`, game `0x6630e0[index]`. The helper has two deliberately
different cases:

```text
state == 0:  negative RHS -> store RHS; non-negative RHS -> store 0
state != 0:  positive RHS -> store RHS; zero or negative RHS -> store 0
```

Thus the corpus's positive assignments are conditional writes, not unconditional read-back values.
Generic evaluator reads return those same counters (`0x44217a` for mapped buttons, `0x4421aa` for
`_INP`). Input processing decrements/increments them at `0x4517c4`/`0x4517dc` and changes state/value at
`0x4517f4`/`0x451814`. LET does not synthesize a key or click, flush a queue, or modify hardware state;
it changes the shared script-visible counter until a later event updates it.

Every generic site is listed below as `script pc/line = RHS`. `_INP` indices come from the key-binding
expressions at those sites; its first four RHS expressions are `16−5 = 11`.

| Variable | Count | Sites and RHS |
|---|---:|---|
| `_INP` | 5 | es_sprite 1017/1373, 1020/1374, 1023/1375, 1026/1376 = 11; es_button 2751/3931 = 2 |
| `_MOUSE_L` | 21 | es_sprite 1128/1477 = 2; es_log 235/527, 257/632 = 3; es_scenario 104/225, 507/1413 = 2; es_vomode 381/730, 413/797, 445/903, 467/1016 = 3; es_eris 61/129, 76/157, 91/185, 106/213, 127/255, 148/287, 171/323, 207/372 = 5; es_txexec 66/77 = 3; es_button 2787/4006, 2859/4108 = 2; es_button 2929/4273 = 0 |
| `_MOUSE_R` | 2 | es_scenario 508/1414, es_text 2224/3829 = 3 |
| `_KEY_H` | 4 | es_scenario 463/1338, 512/1418; es_text 2040/3596, 2228/3833 = 3 |
| `_KEY_F7` | 2 | es_text 2039/3595, 2227/3832 = 3 |
| `_KEY_F12` | 2 | es_scenario 462/1337, 511/1417 = 3 |
| `_KEY_BS` | 2 | es_scenario 513/1419, es_text 2229/3834 = 3 |
| `_KEY_ENTER` | 11 | es_scenario 261/644, 509/1415 = 3; es_eris 62/130, 77/158, 92/186, 107/214, 128/256, 149/288, 172/324, 208/373 = 5; es_text 2225/3830 = 3 |
| `_KEY_SPACE` | 2 | es_scenario 510/1416, es_text 2226/3831 = 3 |

For AOT, these must stay input-counter writes with the helper's state-dependent rule. Folding them into
`_KEYLAST`/`_MOUSELAST`, clearing all inputs, or treating assignment as event injection would change
behaviour.

### 15.4b Complete LET dispatch and immediate read-back [U]

`reverse/scripts/run_let_vectors.py` executed the real LET handler `0x43ed98` for 14 cases. Twelve used
real left/right expression packets and the real evaluators; the two `_INP` cases controlled only the
left-value result (slot 122 plus requested index), then executed the real `_INP` branch and store. This
boundary is explicit in `reverse/evidence/let_command_vectors.json`.

| Case | Write path and immediate result |
|---|---|
| `_MENUCODE = 0x123` | real expression read-back 0x123; backing int64 updated |
| `_MENUCODE = 1.9` (float RHS) | numeric conversion/read-back 1 |
| `_WINDOW_EXEC_MIN/CLOSE/CAPTION = 0` | each non-zero initial byte became 0; expression read-back 0 |
| `_KEYLAST/_MOUSELAST = 0` | each non-zero initial latch became 0; expression read-back 0 |
| `_TEXT/_TEXT_FLAG = ""` | real string evaluator read back empty length 0; unrelated `text+0x68` value 7 stayed 7 |
| `_MOUSE_L = 3`, state 2 | counter read-back 3 |
| `_MOUSE_L = 3`, state 0 | counter read-back 0 |
| `_MOUSE_L = 0`, state 2 | counter read-back 0 |
| `_INP[1] = 2`, state 2 | real LET branch stored counter 1 = 2 |
| `_INP[0] = 2`, initial counter 7 | index-0 guard ignored the write; counter stayed 7 |

These complete-handler vectors confirm that none of the dedicated setters synthesizes a
window/menu/input action. Generic counters retain the
state-dependent behaviour described above rather than becoming unconditional assignments.

### 15.4c Input-counter event loop [U]

`reverse/evidence/input_loop_vectors.json` closes the loop LET → real event producer → script read:

- `_MOUSE_L` mapped to counter 5 with state 2, `LET _MOUSE_L = 3` stores 3; the producer
  `0x4517dc(5)` increments the shared 64-bit counter to 4; the evaluator reads 4.
- The producer `0x4517f4(5)` sets counter −1 and state 0; `0x4517c4(5)` then decrements to −2; both
  are read back through the evaluator.
- A generic event on counter 5 leaves the dedicated `_KEYLAST`/`_MOUSELAST` latches at their previous
  0x7f values; the two paths never alias.
- With state 0, `LET` stores a negative RHS and zeroes a positive RHS, matching the helper rule.

### 15.5 Remaining uncovered items

SIZE2 (both rounding paths), SIZE4, SAIDO, RESIZE, BNO/FONT and ROTATION=1 are executed on both builds
(§7.7b–§7.9a and their `*_game` evidence). Compiled Euphoria is only observed to reach SAIDO SET=32 and RZ=0, but neither
SD nor RZ is clamped on the SAVE/LOAD path, and the kernels accept the full input range (§7.8d). High
SAIDO and nonzero ROTATION are therefore reachable-by-state: the port keeps both implemented, and no
absolute non-reachability claim is made without a full official execution trace. There is no original
pre-baked bitmap atlas to reverse. If the port
introduces one, its cell/advance/baseline rules remain a port-owned asset contract. Other uncovered items are
explicitly out of scope: shader blend modes 4, 8, 10–18, and pixel-exact Windows GDI glyph output
(TRANSITION2's parameter roles are settled in §7.6). Scaled layers on the wgpu backend are drawn by sampling, so their
screen pixels follow the GPU filter rather than the engine's integer kernels (the nearest index
mapping agrees on the §7.3d vectors; interpolated values can differ by the filter's rounding);
materialised results — COPY2/SAVE snapshots and every form the engine materialises on the CPU
(command-time freezes, fixed-region SIZE2) — are bit-exact on both backends. REVERSE's line-by-line body is verified by execution on both builds
(`p0_tone_kernel_vectors.json`, `p0_tone_kernel_vectors_game.json`); its four corpus sites only require
the identified channel-inversion behaviour. `CGINFO[COLOR]` (`0x437600`) and `SAVE` thumbnail serialization (`0x445b34` + zlib
`0x482b04`, 2×2 and 112×84) are verified in `reverse/evidence/render_residual_vectors.json`
(`run_render_residuals.py`).

### 15.6 Corpus-driven command audit and remaining command semantics [U, C]

`reverse/scripts/audit_corpus_coverage.py` scans all 588 Euphoria scripts (182,233 commands, 70
distinct commands) and emits every `(command, keyword_set)` with a representative site
(`reverse/evidence/corpus_coverage_audit.json`). Commands whose YSC entry declares no named
keywords (`LET`, `IF`, `RETURNCODE`, `S_INT`, ...) contribute one positional keyword set `(none)`;
their argument windows are positional values, not keyword names (the `RETURNCODE` window carries the
line serial). With `--coverage-files` (or `--traces`) the same script compares the corpus view
against executed coverage: `EUPHORIA_COMMAND_COVERAGE=<path>` makes `euphoria-perf` write every
first-hit `(script, pc)` command event to a compact JSONL file, and the report lists the executed
count, unmapped events, name mismatches and every uncovered pair with its corpus site. With
`--harness-coverage` it also merges the handler keyword coverage that `uc_coverage.py` records at
every `Engine.cdecl` handler entry (the keyword ids come from the engine context's argument records,
the handler names from `commands/TABLE-B-NAMED.txt` and the SDK/game pairing): the replay executes
212/374 corpus pairs and the 162 remaining ones classify as 92 exact suite-executed (both builds),
70 with every keyword atom suite-executed and none documented (`corpus_unreachable.json` is empty):
`TASK ID+SCRIPTPOS` executes `run_p2_system_media.py` with the real TASK handler, a live target
task and a valid SCRIPTPOS payload resolved through the script manifest. `FLASH FILE+PLAY` executes the real handler's deterministic `fopen`-failure
path on both builds (no Flash runtime is modeled; the COM branch remains a host boundary). `SYSTEM SX+SY` and
`FILEINFO FILE+LET+RELATION` are executed by `run_p2_system_media.py` through the real handlers:
the former writes the screen/window dimensions (nonpositive values ignored), the latter records
a stubbed `FindExecutableA` association (the Switch host has no Windows shell associations and
returns the empty association). The remaining TASK/TASKEND/TASKINFO and WINDOW CGID pairs are
executed by `run_flow_sequences.py`, `run_p2_system_media.py` and `run_p0_window.py` with live
task nodes, a script table and a real layer tree. The suites
below execute the real handlers with the real variable store and evaluator table
(`reverse/scripts/uc_cmd.py`), so each statement is `[U]` on the SDK build.

**VARACT (`0x44c094`, 309 sites) — `p1_var_save_vectors.json`**

- `DIMSIZE=n` reallocates and zero-fills on growth and truncates on shrink; the operator byte applies
  `+=` / `-=`. `PUSH=n` shifts elements right from 0-based index `n` and zeroes the slot; `POP=n`
  shifts left and zeroes the tail. String arrays behave identically.
- `COPY`/`CUT` with `POS`/`LENGTH` count **CP932 characters**, 1-based: `COPY POS=2 LENGTH=3` on
  `"AあBいC"` yields `"あBい"`; `POS=0` behaves like 1. `CUT` removes those characters in place.
- `UPPER`/`LOWER` change ASCII half-width letters only (`"aZａＺあ1"` → `"AZａＺあ1"` / `"azａＺあ1"`;
  halfwidth kana untouched). `UPPER2`/`LOWER2` go through the CRT `CharUpperA` path (`0x4616d5`):
  ASCII via the CRT `_toupper` table and double-byte characters via `LCMapStringA(CP932)`. Both
  depend on CRT/NLS state the Unicorn harness cannot emulate, so they stay `[?]`; the port's
  `fullwidth_case` (ASCII fold plus ａ-ｚ ↔ Ａ-Ｚ) is a port contract for the Japanese NLS mapping.
  Corpus scan [C] confirms the only 2 sites (`yst00067.ybn` `es._strupper`/`es._strlower`) are
  unreachable in Euphoria (`es._strupper` has 0 callers; all 35+ `es._strlower` callers pass only
  `PSTR` without `PINT2=1`). `yu-rt` unit tests pin COPY/CUT/UPPER/LOWER, DIMSIZE and PUSH/POP to
  these vectors (`vm/handlers/helpers.rs`, `value.rs`).

**VARINFO (`0x44d9e0`, 114 sites)**

- `LENGTH` counts CP932 characters (`"AあBいC"` → 5 for 7 bytes). `STRTYPE` returns 1 for a single-byte
  and 2 for a double-byte first character; an empty string raises error `0x18c4a`. `SEARCH` with `STR`
  and `NO` scans a 1-D string array from 0-based index `NO` and returns the index or `-1`.

**SAVE arrays (`0x445b34` + zlib `0x482b04`)**

- Slot header `[0,1,0,0] + u32(comp_len) + u32(raw_len)`, then a zlib stream whose plain text is
  `u32(vtype) u32(ndims) u32 dims[] u32(payload_len) payload`. Verified for a 2-D INT array, a 1-D FLT
  array and a 1-D STR array containing CP932 and empty strings; every value round-trips exactly.

**WORD (`0x450780`) and FONTINFO (`0x43d104`) — `p1_word_font_math_win_vectors.json`**

- `WORD` performs no inline-tag parsing: it appends the raw argument bytes to the text buffer and
  snapshots the current style per character (`code`, `flag`, pitch, size, colour, bold, antialiasing)
  through the `0x5960a0` lead-byte table. Pitch is `requested_width / (2 for a double-byte char)`.
  `byte_len + len - 1 >= 0x1ffe` raises error `0x18e70`.
- `FONTINFO` returns the live text-context style: `SX/SY` (`ctx+0x20/0x24`), `COLOR/COLOR2`
  (`ctx+0x28/0x2c`), `ANTIALIASING` (`ctx+0x34`).

**MATH (`0x440714`) and MATH3D (`0x440d50`, game `0x441a2c`) — `p1_word_font_math_win_vectors.json`, `p1_math3d_and_blends_vectors.json`** (the
MATH3D vectors already execute the game binary; the blend vectors of the same file run on the game
compositor too, `p1_math3d_and_blends_vectors_game.json`: identical except the full-effect Screen
pair, 244 → 243 in blue, §15.1b's `0x4028c4`)

- `SIN`, `COS`, `TAN`, `ACOS`, `POW` and `ATAN2` return the C libm `double` bit-for-bit on the probed
  inputs (`sin(π/2)=1`, `cos(π)=−1`, `tan(0.3)`, `pow(1.1,2.3)`, `atan2(1,3)`) and `ASIN(0.5)` is within
  one ulp (`0.5235987755982989`), provided the harness runs with the process control word (§15.7); under
  Unicorn's reset word the CRT `_CIasin/_CIacos/_CIpow` paths rounded to float, which was an artefact.
  `SQRT` is keyword 14 (not 18).
- `RND[SET=a, SET2=b]` is MT19937 (`0x5c5040`, index at `0x5966d8`): `min(a,b) + rand % (|b−a|+1)`,
  so reversed bounds swap automatically. Seed 5489 reproduces `3499211612` as the first draw.
- `MATH3D` in the actual game binary `game/euphoriaHD.exe` (`0x441a2c`, all 6 references to `1.28` at
  `0x572570`) was executed directly under Unicorn across all four branches (`tip != 0`, `lno == lbg`,
  `lno != lbg && parent == 0`, `lno != lbg && parent != 0`) and is **bit-exact** against
  `yu-rt::math3d_project(..., 1.28)` (`max_abs_err == 0`; `math3d_project_matches_euphoria_hd_unicorn_vectors`
  pins the full-precision values). The `1e-5` residuals recorded before were the Unicorn reset control
  word rounding every x87 result to float (§15.7). Writing back into an `INT` target array truncates
  toward zero (`fldcw 0xc00 + fistpll`: `+3.84 → 3`, `-3.84 → -3`), fixed in
  `yu-rt/src/vm/handlers/media_info.rs`.

**Argument decoder (`0x41ff31`) — `p0_arg_range_vectors.json`, `run_p0_arg_ranges.py` (every kind with a script-reachable bound executed under Unicorn; 2/2)**

- Keyword range kinds and the x87 float-to-int conversion for float-typed integer keywords are
  specified in §4.1 with the runtime min/max tables. A failing keyword skips the entire command.
- Corpus cross-tab of `LET`: the operator byte sits on the lvalue record; the only INT-target
  compound form with a float RHS is `+=` (6 sites, truncation-equivalent).

**Sound and movie volume/pan (`0x41c418`, `0x41c588`, `0x4440d4`) — `p2_system_media_vectors.json`**

- Volume `v` (0..256) becomes DirectSound hundredths of dB: `round(log10(v/256) * 4000)`, clamped to
  `[-10000, 0]`, with `v = 0 → -10000`. The equivalent amplitude gain is `(v/256)²`, which
  `yu-sound::volume_gain` already applies.
- Pan `p` (0..512) uses `gauge = p <= 256 ? p : 512 - p`, `dB = round(log10(gauge/256) * 4000)`,
  negated for the right channel; `p < 0` or `p > 512` resets to **centre (0 dB)** rather than clamping
  to an extreme. `yu-sound::pan_hundredths_db` follows this.

**FPS, INPUT, MOUSE, MOVIEINFO, YMVINFO, TASKINFO, FILEINFO**

- `FPS[SET=n]` stores the target rate at `0x5966d0`; `FPS[SKIP=1]` sets the frame-skip flag at
  `0x5966d4` that `0x412644` consumes.
- `INPUT[KEY/PAD/MOUSE]` writes the device-enable bytes; enabling MOUSE from 0 also shows the cursor.
- `MOUSE` (`0x443374`, keyword ids `0 MODE 1 TIME 2 MOVE 3 CLICK 4 WHEEL 5 X 6 Y 7 CURSOR 8 HX 9 HY 10 ID`)
  stores its arguments as window/global state and never waits: the handler reads no input counter and
  returns 0 (`p2_mouse_vectors.json`, `run_p2_mouse_vectors.py`; identical on the game build `0x4440a4`):
  - `MODE` 0 hides the cursor when shown (`0x7e05dc = 2`, `0x59675c = 0`), clears `win+0x2b9` and
    sets `0x596760 = 0`, `0x596764 = 0`; `MODE` 1 sets `0x596760 = 1`, `0x596764 = 1` and shows the
    cursor unless it is already shown or `win+0x2b9 != 0`; `MODE` 2 always shows it and sets
    `0x596760 = 2`, `0x596764 = 0`, `win+0x2b9 = 0`; other values (`3`, `-1`, `2^32`) write nothing.
  - `TIME` stores the low 32 bits raw at `0x596768` (`-1` → `0xffffffff`, `2^32+5` → `5`); it is the
    idle timeout of the frame loop, not a wait in the handler.
  - `MOVE` / `CLICK` / `WHEEL` store the low byte of the value at `win+0x2b6/0x2b7/0x2b8`
    (`256` → `0`, `-1` → `255`): the reactive flags gating whether that activity wakes the cursor.
  - `CURSOR` 1..13 maps to the Win32 standard cursors (`LoadCursorA(0, id)`, `SetClassLongA(hwnd,
    -12, handle)`, `SetCursor(handle)`): 1 IDC_IBEAM `0x7f01`, 2 IDC_WAIT `0x7f02`, 3 IDC_CROSS
    `0x7f03`, 4 IDC_UPARROW `0x7f04`, 5–9 `0x7f82`–`0x7f86` (sizing), 10 IDC_NO `0x7f88`, 11 IDC_HAND
    `0x7f89`, 12 IDC_APPSTARTING `0x7f8a`, 13 IDC_HELP `0x7f8b`; 0, 14 and negative values load
    IDC_ARROW `0x7f00`.
  - `HX` / `HY` are the 16-bit hotspot (`word` reads: `0x12345` → `0x2345`, `-1` → `0xffff`) and `ID`
    the custom cursor image name. With the image in the cursor asset list (`0x7e04a4`), the handler
    builds the cursor through `0x4439a0` — `GetDC`, `CreateDIBSection`, `CreateBitmap(1×1)` mask,
    `CreateIconIndirect(&ICONINFO{fIcon = 0, xHotspot = HX, yHotspot = HY})` — then `SetClassLongA(hwnd,
    -12, handle)` and `SetCursor(handle)`, and stores the buffer pointer/size and handle at
    `0x7e0af8/0x7e0afc/0x7e0b00`. Without a matching asset entry the ID path only resolves the name
    (`0x40ccbc`), writes no global and returns 0.
  - `X` / `Y` store the position at `win+0x2ac` / `win+0x2b0` and warp the OS cursor through
    `GetCursorPos` → `ScreenToClient` → `ClientToScreen` → `SetCursorPos(x + 0x7e0294, <current y>)` /
    `SetCursorPos(<current x>, y + 0x7e0298)`.
  - The frame loop (`0x4122b2..0x4123d5`) applies `MODE` 1: with `0x596764 = 1` and `win+0x2b9`
    clear, a positive `counter[0]` (any key) sets `win+0x2b9 = 1` and stamps `timeGetTime()` into
    `win+0x2bc`; while `win+0x2b9` is set the cursor hides (`0x7e05dc = 2`, `0x59675c = 0`) once
    `TIME + stamp < now` (`0x7e0588`; an equal or later `now` keeps it shown), and mouse motion
    (`win+0x2b5`), the key flag (`0x596750`), `counter[7] > 0` with `win+0x2b6`, a button counter
    `counter[1]/[2]/[4] > 0` with `win+0x2b7`, or a wheel counter `counter[5]/[6] > 0` with
    `win+0x2b8` clears `win+0x2b9` and shows it. The hide branch does not require `0x596764`; the
    wake/show branch does. 36 state/counter/clock cases are recorded under `frame_loop` in
    `p2_mouse_vectors.json`. The port's `yu_rt::input::InputState::apply_mouse` follows these stores
    (MODE only 0..2, TIME raw 32-bit, flags from the low byte, CURSOR 1..13 else 0, HX/HY 16-bit);
    `yu_platform::input::cursor_frame` is the frame-loop model and the Switch host picks the pointer
    artwork from `CURSOR` 11 (hand) against the arrow/button-hover fallback.
- `MOVIEINFO[VOLUME]` reads `0x596780`. `YMVINFO[NUM/SX/SY/FPS]` read `0x7e0abc/0x7e0ac4/0x7e0ac8/
  0x7e0acc`.
- `TASKINFO[LINE]` returns the current frame's source line (`ctx+0x450[d]`); `LINE0` returns the root
  frame's line.
- `FILEINFO[EXIST]` normalises `/` to `\` and returns `1`/`0` from the file lookup at `0x43ba95`
  (`0x43b704` on the game build — see below).
- `SYSTEM[SX=n SY=m]` stores the screen size in `0x7e044c`/`0x7e0450`, resizes window 0's client
  dimensions (`win+0x0c`/`+0x10`), and when the fullscreen/window flags are unset updates the
  `0x7e0444/48/54/58` copies; nonpositive values are ignored (`system_screen`).
- `FILEINFO[FILE=... LET=$var RELATION=1]` calls `FindExecutableA` at `0x56d278` and writes the
  returned association (trimmed of a trailing space) to `var`; the Switch host has no Windows
  shell association, so the port's `file_association` returns the empty association
  (`fileinfo_relation`).
- `TASKEND[ID]` unlinks the named task node from the task manager and decrements its count;
  `TASKINFO[FILE]` writes the script-file table path for the current task (or the `ID`-selected
  task) into a STR variable (`taskend_and_task_files`).
- `TASK[ID SCRIPTPOS]` decodes the nibble-encoded SCRIPTPOS payload inside the real handler,
  resolves the embedded script name through the manifest (`0x7e05d0` / game `0x7e4580`), and
  applies its `text_line`, `pc` and stack depths to the target task context (`task_scriptpos`).

Game build (`p2_system_media_vectors_game.json`, `run_p2_system_media.py --game`: 9/9 suites leaf-identical
to the SDK run; MOUSE `p2_mouse_vectors_game.json`, `run_p2_mouse_vectors.py --game`: 5/5 identical):
the volume/pan helpers (`0x41c418→0x41c8d0`, `0x41c588→0x41ca40`, `0x4440d4→0x444f70`)
and the SYSTEM / SYSTEMINFO / MOUSE / MOVIE / TASK / YMV handlers (`0x43dba0→0x43e87c`,
`0x43ea14→0x43f6f0`, `0x443374→0x4440a4`, `0x44449c→0x445338`, `0x449f8c→0x44b2e0` = game command 80,
`0x451414→0x452950` = game command 94) behave as above. The MOUSE twins use the game's own image
struct offsets (width `+0x78`, height `+0x7c` against `+0x70`/`+0x74`; pixels `+0x90`) and scratch
buffers (`0x5bf520`/`0x5bf920` against `0x5be520`/`0x5be920`); the frame-loop snippet is
`0x41260a..0x41272d`, the show-cursor helper `0x439298→0x439310` and the cursor builder
`0x4439a0→0x4446d0` (the probe derives each from the build's own instructions, never hand-copied). The 2014 `FILEINFO` handler (`0x43ab60→0x43ac20`)
keeps the 0.474 keyword structure, but its lookup changed convention with the 2014 file-system layer:
`0x43b704` receives the script's path with its forward slashes in ECX (EAX and EDX are two output
buffers; it folds `\` to `/` itself) and returns a status code in which only `0` means present — the
handler writes `1` on `0` and `0` on `1` or `-1`, whereas 0.474 passes the backslash path in EAX and
treats any non-zero result as present. The script-visible `EXIST` result is the same; the probe models
each convention. The lookup body has no shape pair, so its twin comes from the handler's own direct
call targets paired in first-call order (`game_map.handler_callees`; three of the four pairs are
witnessed independently) — recorded as `derived.vfs_lookup` in `sdk_game_address_check.json`.

**The 23 commands no other suite executes — `p2_remaining_commands.json`**

`run_p2_remaining_commands.py` runs S_INT / S_FLT / S_STR, END, SAVEEND, MOVIEEND, SOUNDEND, YMVEND,
FLASHEND, FLASH, SOUNDINFO, MOVIE, YMV, MENU, MENUINFO, LABELINFO, CLIPACT, TRAY, FILEACT, ERROR,
FLASHINFO and the 2014-only SYSTEMINFO through the command table (`CmdHarness`), recording the
return value, errors, command counter, global writes and external calls; the handler addresses and
command ids come from `commands/TABLE-B-NAMED.txt` by name (the YSC-GAME list numbers SYSTEMINFO
and the compile-time directives too, so from TASK on the SDK slot is one below the list number):

- `S_INT` / `S_FLT` / `S_STR` share the handler `0x4905c0` (`0x445bf0`), `xor eax,eax; ret`: a return
  of 0 and no variable touched at runtime (the port routes them to `Noop` in both profiles).
- `END` sets the end flag `0x7e05e8`; `END[RESTART]` also sets `0x7e0284`. `SAVEEND`, `MOVIEEND`,
  `SOUNDEND`, `YMVEND` and `FLASHEND` return 0 without a global write in the harness.
- `YMV[ID+FILE]` and `YMV[ID+FRAME]` with nothing loaded report error `0x45cb10` code 101250 and
  return −1; `TRAY[E]` returns 0 without a write and `TRAY[E+NAME+ID+MENUID]` reads the null shell
  object (an external boundary the harness records as a fault). `SYSTEMINFO[NO LET SCRIPTNUM]`,
  `[NO LET TEXTNUM]` and `[LET SCRIPTFILE]` exist only in the 2014 table (command 77) and read the
  null script-file table as an external read boundary. The handler addresses and the
  keyword-table indices of every command in this suite come from `commands/TABLE-B-NAMED.txt` by
  name: the YSC-GAME list numbers `SYSTEMINFO` and the compile-time directives too, so from `TASK`
  on the SDK handler-table slot is one below the list number.
- `FLASH[FILE+PLAY]` with a window-0 object reaches the deterministic `fopen` failure path
  (`0x45fbf2`): the handler reports error `0x1967c`, writes the requested rectangle into
  `0x7e057c/0x7e0580` and returns −1; the Windows ActiveX/Flash COM path is a host boundary (no
  Flash runtime is modeled on the Switch target).
- `LABELINFO[#=name LET=$v EXIST=1]` writes 1 (found) or 0 into `$v`; without `EXIST` nothing is
  written. `MENUINFO`, `SOUNDINFO` and `FLASHINFO` write 0 into LET with nothing loaded; `MENU` with
  an unknown keyword (`E`, `A`, `CHECK`) reports error `0x45cb10` code 100260 and returns −1.
- `MOVIE[X,Y,SX,SY]` stores the rectangle at `0x7e050c/0x7e0510/0x7e0514/0x7e0518` (game
  `0x7e44bc..0x7e44c8`, instruction-level twins of the handler's reads); `MOVIE[FILE]` reads the
  null media object.
- `CLIPACT[TEXT,SET]` calls `GlobalAlloc(0x42, len+1)`; `FILEACT[COPY]` → `CopyFileA`, `[DELETE]` →
  `DeleteFileA`, `[EXEC]` / `[EXEC2]` → `ShellExecuteExA`; `[CREATE]` / `[FOLDER]` read the null COM
  object; `[PARAM]`, `[CGCASH]`, `[SOUNDCASH]` return 0; `[ID+JPG/PNG/BMP]` reports error `0x45cb10`
  code 101250 and returns −1.

Game build (`p2_remaining_commands_game.json`, `--game`): 19/20 commands leaf-identical; the three
FILEACT import call sites sit at other offsets in the 2014 handler (DELETE 1275→1229, EXEC 1904→1858,
EXEC2 1588→1542; the imports and their arguments are identical). `PRODUCT` exists only in the 2014
table (command 99, `0x452b38`) and is recorded as skipped.

### 15.7 x87 control word of the running engine [S, U]

Evidence: `reverse/evidence/p0_fpcw_vectors.json`, `reverse/scripts/run_p0_fpcw.py`.

Unicorn resets the x87 control word to `0x0000`: 24-bit precision control and every exception
unmasked. Every harness therefore now creates its CPU through `common.new_uc()`, which installs
`0x027F` before any engine code runs. The real word is fixed by the binaries (identical in SDK and
`euphoriaHD.exe`, addresses below are SDK / game):

- `WinMainCRTStartup` calls `__xi_a[0]` (`0x45f390` / `0x461770`, the first entry of the `.CRT$XI`
  table at `0x596e48` / `0x597e48`, called at `0x45ffde` / `0x4623be`), which runs
  `_control87(_PC_53, _MCW_PC)` (`0x463bae` / `0x465f7e`) and `fnclex` before `WinMain`. Executed
  from the x87 reset state `0x037F` the leaf leaves `0x027F` (Unicorn reads `0x023F`: it does not force
  reserved bit 6 to 1). The leaf only sets precision control: started from Unicorn's unmasked word it
  leaves `0x0200`, so the exception masks are the thread's reset state, which the engine never clears.
- `_controlfp` (`0x469cbc` / `0x46c08c`) has 13 call sites in each binary, the same in both: the CRT
  `_PC_53` setter above; the statically linked shader-compiler region (`libpng 1.2.28 / zlib / D3DX
  strings) queries the word, masks all exceptions (`_controlfp(-1, _MCW_EM)`), sets
  `_controlfp(0, _MCW_PC)` = `_PC_64` (`0x4c51f0–0x4c5214`) and restores the saved word with mask
  `0xB001F` (`0x4c52b1`); a COM media object does the same around its own code (`0x50e363`/`0x50e500`
  set `_PC_64`, `0x51096c`/`0x515594`/`0x5156bf`/`0x516aae` restore `[this+0x114]`). No site loads
  `_PC_24` (`0x20000`) anywhere.
- `fninit`: 0. `fldcw`: 462 / 490 sites, 456 / 484 of them the compiler's truncating-`fistp`
  save/restore pairs on stack slots; the six absolute loads all read `0x027F` (the `_CI*`
  transcendental helpers force 53-bit for argument reduction and restore). `fnsave/frstor` (2) and
  `fnstenv/fldenv` (2) only restore the state saved by their pair (`_CIpow`, `_CI*`).
- Emulated `_controlfp(new, mask)` from `0x027F`: `(0, 0x30000)` → `0x037F`, `(0x10000, 0x30000)` →
  `0x027F`, `(-1, 0x8001F)` → `0x027F`, `(queried 0x9001F, 0xB001F)` → `0x027F`.
- Consequences for the port, all executed through the real evaluator `0x41d940` (postfix packets):
  `0.1+0.2` → `0.30000000000000004`, `123456789.0*1.0` → `123456789.0`, `1.0/3.0` →
  `0.3333333333333333`, `-7.9-2.9` → `-10.8` under `0x027F` and `0x037F` alike, i.e. IEEE double as
  the Rust `f64` paths compute; under `0x0000` the same packets give `0.30000001192092896`,
  `123456792.0`, `0.3333333432674408`, `-10.800000190734863`. The rotation kernel `0x434a64` under
  `0x0000` draws nothing for 4×4 at 45° and `0x027F`/`0x037F` both copy source pixel 9 to (2,3).

**DIALOG (`0x438b9c`, game `0x438ad0`, handler-table entries; 21 sites) and `_` (`0x44e138`, game `0x44f45c`, one command later in the 2014 table; 3,775 sites) — `p0_dialog_underscore_vectors.json`**

- `DIALOG` maps keyword flags to Win32 `MessageBoxA` (`OK`=0, `OKCANCEL`=1, `YESNO`=4,
  `YESNOCANCEL`=3, precedence `INPUT > YESNOCANCEL > YESNO > OKCANCEL > OK`) and translates the Win32
  return code back to 1-based ordinals for `LET` (INT or FLT; STR raises `0x18b14`): `OK`/`OKCANCEL`
  write `IDOK(1)→1`, `IDCANCEL(2)→2`; `YESNO`/`YESNOCANCEL` write `IDYES(6)→1`, `IDNO(7)→2`,
  `IDCANCEL(2)→3`. `DEFBUTTON` maps `1→0`, `2→0x100`, `3→0x200`, others (including `4`) → `0`
  (fixed in `yu-rt/src/vm/handlers/system.rs`). `ICON` maps `1→0x40`, `2→0x20`, `3→0x30`, `4→0x10`,
  others → `0`. `INPUT` opens modal template `"IDD_YSI"` (`DialogProc` `0x4392f8` deletes `SC_CLOSE`,
  enforces `EM_SETLIMITTEXT` when `INPUTLIMIT > 0`), writes `1` to `LET` and input bytes to `LETSTR`
  (non-STR raises `0x18b14`), or returns `-1` leaving both untouched if `DialogBoxParamA` returns `-1`.
- `_` formats INT (`_i64toa` base 10), FLT (native MSVC CRT `sprintf("%f")` after real `_cfltcvt_init`
  `0x45f3a7`), and STR (`*0x7e0678`), rejects `len > 0x400` (`0x18e8e`) and `byte_len + len >= 0x1ffe`
  (`0x18e70`), preserves CP932 double-byte characters (`flag='2'`, full pitch), and folds every
  single-byte character `< 0x20` or `>= 0x7f` (including half-width katakana `0xA1..0xDF`) to `0x20`
  (`flag='1'`, half pitch), matching `yu-rt::text::TextState::fold_text_out_bytes` and `op_text_out`.

**WINDOW (`0x44e4f0`, 45 sites) and WINDOWINFO (`0x450130`, game `0x4514a8`, 40 sites) — `p0_window_vectors.json`**

- `NO` maps through `0x7e0494` (`-1` = absent). Window init (`0x458458`) sets `A=256`, `CLOSEMODE=1`,
  `MINMODE=1`, `MAXMODE = (no == 0 ? 1 : 0)`, and copies the title C-string into `win + 0x1d`
  (`yscfg.title` for window 0).
- `CAPTION` is a CP932 C-string (`win + 0x1d`), not an integer: `WINDOW[CAPTION=""]` stores `" "`
  (`0x7e67f4`); `WINDOWINFO[CAPTION=1 LET=$var]` writes the title into a STR variable and is a silent
  no-op if `LET` is non-STR (`0x4501ce`). All 12 `WINDOWINFO[CAPTION]` sites in Euphoria read the game
  title before confirmation `DIALOG`s.
- `A` (`win + 0x14`) and `E` (`win + 0x18`) are independent: `WINDOW[A=0]` does not alter `E`, and
  `WINDOWINFO[A]` returns `win + 0x14`.
- `WINDOW[CGID=name]` binds the window to an existing layer by name without requiring `CAPTION`;
  with `CAPTION`/`CLOSEMODE`/`NO`/`SX`/`SY`/`X`/`Y` it updates the window fields identically on
  both builds (`window_cgid_layer_name`).
- `SX` (`win + 0x0c`) and `SY` (`win + 0x10`) can be updated individually; new secondary windows
  require `CAPTION` (else error `0x18bc8`) and default omitted `SX`/`SY` to `128`. `WSX`/`WSY`
  query/resize the client rect (`GetClientRect` / aspect-preserving `MoveWindow`). `FLASH`/`FLASHTIME`
  invoke Win32 `FlashWindowEx` with no persistent state. Window 0 rejects `Z=3` and `CLOSEMODE=3`
  (`0x18bbe`). `WINDOWINFO` on a missing window writes `0` (INT), `0.0` (FLT), or `""` (STR) without
  error (`0x450667`).
- Fixed in `yu-gfx` (`frame.rs`, `state.rs`, pinned by unit test `window_and_windowinfo_match_0474_unicorn_vectors`)
  and `yu-rt` (`vm/handlers/media_info.rs`).

Game build (`p0_window_vectors_game.json`, `run_p0_window.py --game`: 5/5 suites leaf-identical to the
SDK run): the 2014 `WINDOW` handler (`0x44f814`, 0xf45 bytes against 0xef8) keeps every call site in
order (decoder, caption `0x44fbac → 0x450f24`, create `0x44fc24 → 0x450f9c`, resize
`0x44ffcd → 0x451345`, `0x453578 → 0x454e54`, `0x450040 → 0x4513b8`) and the window struct displacements
(`+0x0c/+0x10/+0x14/+0x18/+0x1a/+0x1d/+0x2a4/+0x2a8`) unchanged; it calls `ShowWindow` three times
where 0.474 calls it once, with the same script-visible results. Its globals pair through its own
operands (`0x7e042c/0x7e0430 → 0x7e43dc/0x7e43e0`, `0x7e0360/64/68 → 0x7e4304/08/0c`,
`0x7e01c4 → 0x7e4164`, window table `0x7e06ec → 0x7e46a0`, window-number table
`0x7e0494 → 0x7e4444`, the `" "` caption fallback `0x7e67f4 → 0x7ea7d4`); `hInstance`
(`0x7e0328 → 0x7e42c8`) and the class-name buffer (`0x65f4c0 → 0x661260`) through the window
placement helpers; the 25 Win32 import slots pair by imported name. The windowed-mode flag
(`0x7e036c`) is read only by `0x44f7a4`/`0x454f5c`, which the suite does not reach.

Game build (`p0_fpcw_game.json`): the 2014 float evaluator (`0x41d940 -> 0x41de24`, twin read from the game's own startup code because its body changed) and the rotation kernel (`0x434a64 -> 0x434544`) produce the same values as the 0.474 ones under all three control words — the game build's engine arithmetic is IEEE double for every `double` as well, and its CRT initialiser leaves the same `0x027f` word (`p0_fpcw_vectors.json` scans both binaries).
