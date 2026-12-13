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
micro-script, screenshot, and GDI differential verification are excluded from the validation plan.
Static disassembly, Unicorn vectors, independent mathematical references, and fixed game replays are
the accepted evidence. Remaining `[?]` items only block release when the Euphoria corpus uses them.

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
| Main VM loop | `0x404208` (dispatch `0x40436c/0x4043e4`) | `0x404394`-ish (reads `ctx+0x8014` at `0x404416`) | |
| Command table B (runtime built) | `0x788ba0`, init `0x454628` | `0x78a940`, init `0x456006` | 1-based cmd ids, §3 |
| Command table A (76 × 2 ptrs, +0x18 pairs) | `0x787560`, init `0x453657` | not located | region 0x4147xx; purpose undetermined [?] |
| Arg decoder | `0x41ff2c/0x41ff31` | `0x420415` | §4 |
| Keyword presence table | `0x660ca0[kw]` | `0x662a40[kw]` | |
| Arg value (int64) / string tables | `0x660280[i*8]` / `0x660b00[i*4]` | `0x662020[i*8]` / `0x6628a0[i*4]` | |
| Dirty rect propagate | `0x408320` | `0x408670` | §8 |
| Subtree dirty | `0x426b68` | — | |
| Image object ctor (0x600 B) | `0x45c7d4` (alloc via `0x403230`) | ≈`0x45af6e` (alloc `0x4032d4`) | |
| Layer lookup by path | `0x422b61` | `0x421d1c` | |
| Image load (`FILE=`) | `0x42306c` | `0x423145` | decoders inside |
| CG / CGACT / CGEND / CGINFO | `0x42041c` / `0x426fd4` / `0x437400` / `0x437600` | `0x420900` / `0x426a20` / `0x436f14` / `0x437114` | |
| CGEND release (refcount) | `0x4374f8` | `0x43700c` | |
| Image-op dispatcher | `0x429f19` | `0x4299a1` | §7.2 |
| SIZE family (SIZE..SIZE5) | `0x430838` | `0x430308` | §7.3 |
| MERGE / MERGE2 | `0x435ac4` / `0x43605c` | kernels `0x402668`/`0x402598`/`0x4024c8`/`0x4023c4` | handlers not needed; kernels §7.5 |
| TRANSITION / TRANSITION2 | `0x436228` / `0x4363f4` | — | §7.6 |
| RECTPAINT kernel | `0x42ba64` | — | |
| Text engine step / per-char loop | `0x404598` / `0x4047b0` | — (page-break memset at `0x4048d8`) | §5 |
| Glyph rasteriser / blitter | `0x43d4c8` / `0x405544`→`0x405d88` | — | |
| SAVE handler / thumbnail writer | `0x444da8` / `0x445b34` | `0x445ccc` / `0x446a6c` | §9 |
| WAIT | `0x44e460` | `0x44f784` | |
| WORD / RETURNCODE (line end) | `0x450780` / `0x444cd0` | `0x451af8` / `0x445bf4` | |
| SYSTEMINFO (game only, cmd 77) | — | `0x449594` | §5.4 |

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
| `+0xba0+88d`, `+0x21a0+88d`, `+0x37a0+…`, `+0x7a7c+11d` | i64×10 / f64×10 / char*×10 / u8×10 | GOSUB frame d: PINT/PFLT/PSTR arguments and per-slot type flags |
| `+0x42a0+88d`, `+0x58a0+88d`, `+0x6ea0+…`, `+0x7d3c+11d` | same | GOSUB frame d: RINT/RFLT/RSTR return values (written by RETURN) |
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
  Game: x/y/w/h at +0x68/+0x70/+0x78/+0x7c, flag at +0x87, buffer and +0x99 unchanged
```

The buffer is `malloc`/`HeapAlloc` memory; nothing in the engine reads pixels from D3D surfaces
(the only `GetRenderTargetData` sites are the start-up display self-test `0x40f018` and D3DX helpers).

## 3. Script numbering and dispatch [S]

- Command ids are **1-based positions in the project's `ysc.ybn`** (alphabetical). The engine holds
  no names: the compiler emits the id, the engine dispatches through a table built at start-up by a
  static sequence of `movl $handler, table+4*id` (`0x454628` SDK / `0x456006` game).
- Two tables exist: SDK 103 commands (archived in `rev474/re-euphoria/tableB_sdk_yu-ris.tsv`), Euphoria 104 commands
  (`tableB_euphoriaHD.tsv`, source names in `ysc_euphoria_104.txt`, archived alongside). Euphoria inserts `SYSTEMINFO` at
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

## 5. Main loop, WAIT and the text engine [S]

- Each visit of a task: `if ctx->0x8008 (frames) != 0 then --` it; `if ctx->0x800c (deadline) != 0`
  compare with `timeGetTime` and clear when passed; run commands only if both are zero. `WAIT[FRAME=n]`
  sets the counter (`n = 0` means no wait), `WAIT[TIME=t]` sets `now + t` (handler `0x44e460`).
  `WAIT` returns -1 = yield this tick.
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
| `IFEND` | pop IF level (`if_pc[d] = 0`). Error if depth 0. |
| `ELSE`/`IFBLEND` (cmd 31, shared code with IFBREAK) | jump to ENDIF of the current IF, pop it. |
| `IFBREAK[n]` (`0x43e8c0`) | `d = depth - n + 1`; set depth = d; pc = endif_pc[d-1]; restore loop depth from snapshot. **Pops n IF levels at once.** |
| `IFCONTINUE[n]` | same, but pc = if_pc[d-1] (re-evaluate the IF) and depth = d-1. |
| `LOOP[SET=count]` (`0x440384`) | push loop k: body pc = pc+1, IF-depth snapshot, counter = 1, limit = count (omitted SET = -1 = infinite). **count == 0 → skip the body**: jump straight to the LOOPEND pc (which then pops). |
| `LOOPEND` (`0x440620`) | `limit == -1` → continue; `counter >= limit` → pop (depth--, counter/limit/body_pc cleared, **IF depth restored to the snapshot**, pc unchanged); else counter++, pc = body pc, IF depth restored. |
| `LOOPBREAK[n]` (`0x4404d8`) | jump to the LOOPEND of the n-th outer loop, restore its IF-depth snapshot, clear its counter and limit (so the following LOOPEND pops). |
| `LOOPCONTINUE[n]` | jump to that LOOPEND without touching counter/limit. |
| `GO[label]` (`0x43dc28`) | label record (built at load: pc, script, IF depth, loop depth **at the label**) → pc = rec.pc; **IF/loop depth = label depths (+ GOSUB-frame base when inside a subroutine)**; switch script if needed. Stacks are not unwound — only the depth counters are reset. |
| `GOSUB(label, PINT… PSTR…)` (`0x43ddc8`) | push frame: return pc/script/line, IF and loop depth; evaluate the up-to-10 int/float/string arguments into the frame; jump. Depths are **not** reset. |
| `RETURN(RINT… RSTR…)` (`0x444948`) | no frame → no-op; otherwise write the return values into the **caller's** frame receive slots, depth--, pc/script restored. IF/loop depths are not restored here (RETURNBREAK is a no-op stub). |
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

Corpus: IF = IFEND = 6 883, ELSE(IFBLEND) = 2 678, LOOP = LOOPEND = 586, RETURN 2 059, GOSUB 61 857.

## 7. Graphics commands

### 7.1 `CG` (create / update) [S]

Handler `0x42041c` / `0x420900`, keyword order: ID, SX, SY, Z, FILE, MID, TID, E, A, X, Y, (layer-set
SX/SY), FILE, T, TA, MODE, DXBUF, FX…FSY, REMALLOC, DXDRAW, LINT.

- Layer lookup is by path (`0x422b61`, hash + `strcmp`); numeric IDs (`IDNO`) use the same slot with a flag.
- **Creation requires `FILE` or `RID` *and* `Z`** (`Z` missing → error 0x18790). With neither FILE nor
  RID on a missing layer the handler returns 0 **without creating anything, regardless of `A`**
  (`0x4215c6`–`0x421601`; strict-config flag `0x665a41` turns this into an error). The "A creates a
  1×1 blank layer" rule is **not** present in 0.474 — it is a later-engine behaviour. The 0.474 idiom
  for an empty layer is **`CG[ID=x E=1 Z=1 FILE='']`** (empty file name → 1×1 fully transparent
  pixel, `0x42306c`), used by Euphoria's gaiji chain (`es_font.yst` L493).
- `FILE=name` on an existing layer reloads synchronously: engine-native decoders (BMP `0x425bc0`,
  PNG `0x4252a4`, JPG `0x4241d8`, …), buffer obtained through `0x426a28` (malloc or **realloc** of the
  old buffer, dimensions ≤ 8192), then `0x426af0` **normalises every alpha-0 pixel to `0x00808080`
  (B=G=R=128, A=0)** and `0x426b58` timestamps the load. No lazy references survive the command.
- `MID=file` loads a mask image of identical size and copies its **byte 0** into the layer alpha
  (`dst[3+i*4] = src[i*4]`), sets the transparency flag.
- `RID=other` (`0x421656`) makes the new layer **share the other layer's image object**
  (`layer->img = other->img; img->refcount++`, `0x45c7b0`). This is the only true alias in the engine:
  two layers, one buffer, one x/y. `CG` with both FILE and RID creates a fresh object instead.
- `SX/SY` are only meaningful for layer sets (`ID` ending in `/`): new canvas of that size, filled
  `0xFF000000`, old pixels copied top-left, old buffer freed. For numeric IDs they resize the canvas
  (realloc + `memset 0`).
- `CASH`, `TEX`, `MIPMAP` are accepted by the compiler but **never read** by the 0.474 handler (no
  references to their keyword slots) — they are no-ops in this version.
- Property writes (E, A, X, Y, MODE, DXBUF/DXDRAW, F*) go straight into the image object; moving a
  layer calls the dirty-rect routine on the old rectangle.

### 7.2 `CGEND` [S]

`0x437400` → `0x4374f8`: clears text-layer flags (`img[1]`, `ctx_text = 0`), unlinks the node, then
**`img->refcount--`; only at zero**: release GPU texture (`0x40b404`), `free(img->0x90)`, free both
name strings. Layers that alias through RID keep the buffer; COPY/COPY2 copies own theirs.

### 7.3 `CGACT` — fixed execution order [S]

One `CGACT[...]` is processed in a fixed order regardless of script order (`0x426fd4`, 12 KB fall-through chain):

```
ID/ID2/ID3/ID4 resolve → SET/SET2/SETSTR → X → [RESIZE|MERGE|MERGE2|TRANSITION|TRANSITION2|XOR|AND|SIZE|SIZE2|SIZE3|SIZE4|SIZE5 check]
→ Y → [check] → X2 → [check] → Y2 → [check] → SX → SY → FX → [check] → FY → [check] → FX2 → [check] → FY2 → [check] → FSX/FSY → [check]
→ ROTATION → SAIDO → MEIDO → SEPIA → AKARUSA → MONO → VERTICAL → HORIZONTAL → MOSAIC → BLUR/2/3/4 → DIFFUSION → RASTER/2/3 → WHIRLPOOL
→ REVERSE → RECTPAINT/2/3 → BNO → TEXT → MERGE → MERGE2 → TRANSITION/2 → XOR → AND → TRIM → RESIZE → COPY → COPY2 → SWAP/SWAP2 → TEXCOPY
```

The geometric block is re-checked after every coordinate property, i.e. SIZE/MERGE/… are re-applied
after each of X, Y, X2, Y2, SX, SY, FX, FY, FX2, FY2, FSX, FSY when present. Regions (`X,Y,X2,Y2`)
are inclusive and default to the whole layer.

### 7.4 Image-op dispatcher `FUN_00429f19` [S]

`op` in `AL`; flag28 = "has source layer" (`ID3`/`ID4` path).

- flag28 = 0 (self): `malloc(w*h*4 + 8 + h*(w*4))` **new buffer** → kernel(dst=new, src=old `img->0x90`,
  region, w, h, SET) → `free(old)`, publish, update w/h, dirty. Ops: 1 AKARUSA, 2–5 BLUR..BLUR4,
  8 DIFFUSION, 9 HORIZONTAL, 10 MEIDO, 0x12 MOSAIC, 0x13–0x15 RASTER.., 0x19 REVERSE, 0x1b SAIDO,
  0x24 SEPIA, 0x23 VERTICAL, 0x25 TEXCOPY/WHIRLPOOL, **6 COPY / 7 COPY2** (kernel `0x42bc48` = row
  `memcpy`), 1–5.
- flag28 ≠ 0 (ID3/ID4 as source): same shape with the source rectangle; RECTPAINT (0x16/0x17/0x18) is
  the exception: it runs **in place** on the target buffer and never allocates.
- Every op publishes a new buffer and frees the old one; **no image op stores a reference to a file or
  texture**. Pixels are materialised at command time (closes micro-test 7).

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

Integer formulas (verified: reference model `merge_reference.py` (archived with the corpus tables, §11) reproduces the real
kernels on 22 540 input combinations with zero mismatches):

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
| 0x4025e4 | (50,60,70,128) | (200,100,50,128) | 256 | 256 | (125,80,60,192) |
| 0x4025e4 | (50,60,70,255) | (200,100,50,255) | 256 | 256 | (200,100,50,255) |
| 0x402514 | (50,60,70,0) | (200,100,50,2) | 256 | 200 | **(28,122,38,1)** — 50+234 wraps to 28 (no clamp) |
| 0x402444 | (50,60,70,0) | (200,100,50,1) | 256 | 256 | (200,100,50,1) |
| 0x402444 | (50,60,70,255) | (200,100,50,255) | 256 | 256 | (199,99,51,255) |
| 0x402340 | (50,60,70,0) | (200,100,50,2) | 256 | 256 | (150,86,57,2) |
| 0x402340 | (50,60,70,128) | (200,100,50,128) | 128 | 128 | (134,82,59,112) |
| 0x402340 | (50,60,70,0) | (200,100,50,100) | 256 | 1 | **(50,60,226,0)** — 70−100 wraps to 226 |

Comparison with `engine/crates/yu-gfx/src/surface/merge.rs` (Python port of the Rust code against the
kernel outputs; 22 540 cases):

| Path | Cases | Divergent | Cause |
|---|---|---|---|
| MERGE, S=256 (`0x4025e4`) | 980 | 0 | — |
| MERGE, S≠256 (`0x402514`) | 3 920 | 51 | Rust clamps colour to 0..255; engine stores the low byte (wrap) |
| MERGE2, S=256 (`0x402444`) | 1 960 per D | ~75 % | Rust uses the `(Aout+1)` divisor formula for all MERGE2; the engine uses the **MERGE colour tail** when the source alpha is 256 (destination alpha pre-scaled by D) — e.g. transparent destination yields the untouched source pixel, alpha = `d' + As − T1` |
| MERGE2, S≠256 (`0x402340`) | 980 per (D,S) | 0 except S=1 (20) | wrap vs clamp at tiny alpha |

The common Euphoria case (opaque source layer, 21 MERGE2 sites in `es_font.yst`) is the S=256 path.
The first-round claim "alpha 255+255 → 254" is **not** reproduced: `T1[255][255] = 255`, MERGE gives
alpha 255; the real no-clamp effect is the colour byte wrap above.

### 7.6 TRANSITION / TRANSITION2 [S]

- `TRANSITION[SET=r]` (`0x436228`): `ID` = A, `ID2` = B, `ID3` = **target** (must already have a buffer,
  otherwise no-op); region from X/Y/X2/Y2; `f = min(SET,255) + 1`; per row `out = A + ((B − A) * f) >> 8`
  (MMX `pmulhw`, floor), written in place, target transparency flag set. Used once in Euphoria
  (`es_sprite.yst` L7612).
- `TRANSITION2` (`0x4363f4`): four layers (A, B, target, mask) and a reversed factor `f = 256 − r`:
  `f == 256` → copy A, `f < 2` → copy B, otherwise per pixel `factor = T[mask_byte]` with
  `T[i] = clamp((i*f)/2 + (f/2)*p + p − 128*f, 0..255) + 1` (`0x436860`), `out = B − ((B − A)*factor >> 8)`,
  factor < 2 → B. The exact role of `p` (SET2 vs. ID4 alpha) is [?]. Not used by Euphoria.

### 7.7 RECTPAINT family [S]

`0x42ba64`, in place, region X..X2 / Y..Y2 inclusive:
mode 1 (`RECTPAINT`): `px = (colour & 0xFFFFFF) | 0xFF000000`; mode 2 (`RECTPAINT2`): `px[3] = colour`
(alpha only); mode 3 (`RECTPAINT3`): `px = colour`. Modes 2/3 clear the transparency flag
(`img+0x7e/+0x87 = 0`) when the whole layer becomes opaque, set it otherwise.

### 7.8 Per-pixel tone ops (dispatcher, new buffer) [S]

All take `SET` (MEIDO/SAIDO/AKARUSA: 128 = neutral, byte per channel for MEIDO), alpha copied unchanged:

- `MEIDO` (`0x42ef58`): three 256-entry LUTs, `lut[c] = ((c*hi + hi*255) >> 7) − (lo >> 7)` with
  `hi = max(v−128,0)`, `lo = max(128−v,0)` per channel v of SET.
- `SAIDO` (`0x42fce8`): `gray = (R+G+B)/3`; `SET < 128`: `out = c + ((gray − c) * (128−SET) >> 7)`; `SET ≥ 128`: branch not decoded [?].
- `AKARUSA` (`0x42bdd8`): `SET < 128`: `out = max(c − 128 + SET, 0)`; `SET ≥ 128`: `out = T[SET + c]` (512-entry clamp table at `0x665be0`).
- `REVERSE` (`0x42fc00`): channel inversion, alpha preserved (body not decoded line-by-line [?]).
- `SIZE`/`SIZE2` sampling (`0x40fc74` nearest / `0x41004c`, `0x410c34` bilinear): fixed-point 16.16
  source coordinate per destination pixel `pos += (src_w << 16) / dst_w`, i.e. **pixel-centre-free
  top-left mapping with integer truncation**; bilinear uses 8-bit fractional weights.
  `SIZE2` = mode 21 of the shared `0x430838`: new buffer unless same size (in-place rewrite of the
  destination's own buffer), `img->0x99 == 1 && shrinking && ID2` → size changed, pixels untouched.
- `ROTATION` (kw 25, `0x427e89`), `BNO` (kw 56), `RESIZE` (kw 37), `MODE 0..18` (render-time D3D
  blend, stored in the image object): not decoded in this pass [?].

### 7.9 `CGACT[TEXT]` and `CGINFO` [S]

- `TEXT` (kw 57): per-character loop at `0x428990` calling `0x405544` → `0x43d4c8` (GDI `TextOutA`
  into a per-font 1-bpp `size×size` DIB section, ink bounding box measured) → `0x405d88`/`0x4078f0`
  write the tinted glyph into `img->0x90 + (y*w + x)*4` (1 pass = fill, 9 passes = 8-direction outline + fill).
  Text is plain pixels in the layer buffer: image ops after text overwrite it, COPY freezes it.
- `CGINFO[COLOR=1 ONMOUSE=x ONMOUSE2=y LET=v]` reads `img->0x90` at (x,y) (bounds-checked, −1 outside),
  returns `B | G<<8 | R<<16`; `CGINFO[TRIM=1 …]` scans every alpha byte for the bounding box. Both
  are **command-time CPU reads = barriers** for any deferred surface work.

## 8. Rendering: dirty rectangles and presentation [S]

`FUN_00408320` merges the image rectangle into the owner's dirty rect and walks the parent chain;
`FUN_00426b68` marks a whole subtree dirty (load, rebuild). The D3D9 side only uploads/presents
(`FUN_0040d040` sampler states + `DrawIndexedPrimitive`, `Present` in `0x411ff4/0x41adb8`). Every
pixel decision happens at command time on CPU buffers; the frame is mostly composition.

### 8.1 Blend modes (`MODE`) in the presenter `FUN_0040d040` [S]

The per-layer draw reads the mode byte (`img+0x7f`) and programs D3D9 render states (`SetRenderState`,
vtable +0xe4). In D3D9: `SRCBLEND = 0x13`, `DESTBLEND = 0x14`, `BLENDOP = 0xab` (ADD=1, SUBTRACT=2,
REVSUBTRACT=3, MIN=4, MAX=5; blend factors ZERO=1, ONE=2, SRCCOLOR=3, INVSRCCOLOR=4, SRCALPHA=5,
INVSRCALPHA=6, INVDESTCOLOR=10). The fixed-function table is:

| MODE | Name (manual) | SRCBLEND | DESTBLEND | BLENDOP | Colour result (ignoring alpha modulation) | Vertex alpha modulated? | Our wgpu mapping |
|---|---|---|---|---|---|---|---|
| 0 | 通常 Normal | SRCALPHA (5) | INVSRCALPHA (6) | ADD (1) | standard α blend | yes | identical |
| 1 | 加算 Add | SRCALPHA (5) | ONE (2) | ADD (1) | `dst + src·src_alpha` | yes | identical |
| 2 | 減算 Subtract | **ZERO (1)** | **INVSRCCOLOR (4)** | **REVSUBTRACT (3)** | **`dst·(1 − src)`** | yes | **diverges**: SRCALPHA/ONE/REVSUBTRACT (`dst − src·src_alpha`) |
| 3 | 乗算 Multiply | ZERO (1) | SRCCOLOR (3) | ADD (1) | `dst·src` | yes | identical |
| 5 | スクリーン Screen | INVDESTCOLOR (10) | ONE (2) | ADD (1) | `dst + src·(1 − dst)` | yes | identical |
| 6 | 比較(明) Lighten | ONE (2) | ONE (2) | MAX (5) | `max(dst, src)` | yes | identical |
| 7 | 比較(暗) Darken | ONE (2) | ONE (2) | MIN (4) | `min(dst, src)` | yes | identical |
| 9 | 除外 Exclusion | INVDESTCOLOR (10) | INVSRCCOLOR (4) | ADD (1) | `src·(1 − dst) + dst·(1 − src)` | yes | identical |
| 4, 8, 10–18 | 除算 / 差分 / 比較(明・暗以外) / 覆い焼き… | **pixel-shader path** (CreatePixelShader `0x414614`, per-mode vertex/pixel shader table) | — | — | shaders not extracted [?] | vertex alpha forced `0xFF000000` (modes 100 and 98 are in the modulated set) | pixel shaders |
| other / 100 / 98 | — | SRCALPHA (5) | ONE (2) | ADD (1) | `dst + src·src_alpha` | yes (100, 98) | — |

When a mode uses a shader, `FUN_0040d040` also selects a vertex/pixel shader variant from a
`mode`-derived range switch (`sVar1` ranges 2–3, 4–7, 8–15, 16–31, 32–63, 64–127, 128–255, `0x414614`
creates the pixel shader).

**Corpus usage [C]:** 36 `CG` sites in Euphoria specify `MODE` (7 distinct static keyword sets); the
18 literal sites are all `MODE=1` (`es_button.yst` L3105, `es_oprain.yst` L42–43, `es_opsnow.yst`
L281–282, `es_sprite.yst` L529/L4458/L5374…), and the remaining sites pass a variable whose value in
the button/widget tables is likewise 1. No site uses 2, 4, 8 or 10–18, so the shader modes and the
MODE-2 divergence do not affect Euphoria.

## 9. SAVE and thumbnails [S]

`SAVE` (cmd 69, `0x444da8`): `FILE` (gets `.sd`), `DNO` (slot buffer), `ID` = thumbnail source layer.
Thumbnail branch of the serializer (`0x445b34`, `in_EDX ≠ 0`):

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

## 10. The six semantic questions — final status

| Question | Answer (0.474, both builds) | Grade |
|---|---|---|
| SIZE2 alias | Frozen at creation (new buffer); same-size → in-place rewrite of the destination's own buffer; `0x99` virtual-resize exception. No aliasing through RID unless the layers share an image object. | S |
| COPY2 ordering | Command-time `malloc` + row `memcpy`; never shares; survives CGEND of the source. | S |
| MERGE read order | In place, both rows addressed before each blend (read-before-write); formulas and wrap in §7.5. | S, U |
| Text base retention | None: page break wipes the whole text layer to transparent; TEXT does not clear; text shares the pixel buffer with image ops. | S |
| Thumbnail timing | `memcpy` of the layer's CPU buffer at the SAVE command (plus 0x600-byte object header), zlib. | S |
| CGACT allocation | New buffer for dispatcher ops and SIZE (different size); in place for MERGE/MERGE2, RECTPAINT, TEXT, same-size SIZE; size-only for the `0x99` case. | S |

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
arguments. Full data tables (archived outside the repo at `/Users/Yufan/WorkBuddy/2026-12-13-23-21-57/rev474/re-euphoria/`, together with the generator scripts `corpus_scan.py` / `corpus_patterns.py`): `cmd_freq.tsv`, `cgact_kw_freq.tsv`, `cgact_kw_cooc.tsv`,
`cgact_kw_sets.tsv`, `cgact_kw_by_source.tsv`, `cg_kw_sets.tsv`, `cgact_per_script.tsv`,
`arg_values.tsv`, `pattern_*.tsv` (script + source + line + pc for each pattern).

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

The configuration screen is the worst case in the port's profiles (≈10 000 placeholder layers at close,
COPY2 logs from zero-size sources, 23 k commands per idle frame). The corpus and the engine binary
explain all three symptoms.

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
6. When the slice rectangle is empty the copy is `COPY2 X=0 … X2=-1` → width 0; the dispatcher
   `malloc`s a 0×0 buffer (`0x429f19`: `malloc(w*h*4 + 8 + h*(w*4))` with w = 0) and publishes it.
   These are the `BT.OFF.TMP → CLICK` 0×0 logs recorded in `RENDER-2.0.md` (G041).

So "empty renders" are a property of the ERIS button system: state layers at 1×1, slice layers at
0×0 or 1×1, and dozens of blank scratch layers, all `E=1` with alpha 255.

**(c) Closing the screen hides buttons that were never created.** `es.BT.END.SET` (pc543–579, called
62 times across the scripts) runs **five loops — one per state name — over the whole registered index
range**, not over existing layers: `CG[ID='BT.OFF'+n E=@e A=@a]`, `BT.OVER`, `BT.ON`, `BT.ONOV`,
`BT.NA` (pc554–576). With a range of 100 indices × 96 widgets that is the measured 9 600 `CG[A=0]`
plus 96 `CG[E=0,A=0]`. In 0.474 these are **free**: a `CG` without `FILE`/`RID` on a missing layer
returns before doing anything (`0x4215c6–0x421601`, §7.1); the official engine never has those layers.
The port applies the later "A creates a 1×1 blank layer" rule and materialises 9 696 nodes that then
take part in traversal, dirty propagation and frame collection. That difference alone accounts for the
settings-close spike (frame 822→823: 1 483 → 11 178 nodes).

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

1. Adopt the 0.474 semantics for Euphoria: `CG[ID=missing, no FILE/RID]` must not create a node. This
   removes the 9 696-node spike without a lightweight-layer representation. (Keep the A-rule only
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

## 14. Tools and reproduction

- Ghidra 11.4.2 headless projects: `/tmp/yure/ghidra-proj` (SDK), `/tmp/yure/ghidra-euph` (game);
  scripts `Q.java` (decomp/callers/calls/vtable/xrefs/func), `MakeFuncs.java`, `FuncList.java`,
  `DumpDecomp.java`; wrapper `/tmp/yure/q.sh`, `/tmp/yure/qe.sh`.
- Unicorn harnesses (archived in `/Users/Yufan/WorkBuddy/2026-12-13-23-21-57/rev474/second-pass/`): `uc_blend.py` / `uc_golden.py` (kernels + table init), `uc_ctrl.py` (LOOPEND), `uc_if_ret.py` (evaluator probe, IF, IFEND, RETURN).
- Corpus scanner `/tmp/yure/corpus_scan.py`, pattern miner `corpus_patterns.py` (YSTB v474 parser with
  the `78 1B 73 30` key). Corpus tables and `merge_reference.py` are archived in `/Users/Yufan/WorkBuddy/2026-12-13-23-21-57/rev474/re-euphoria/`.

## 15. Systematic audit of 0.495-derived rules and remaining port semantics [S, C]

Windows differential trace and official per-frame command counts are intentionally out of scope.
Everything below was verified statically on **both** 0.474 builds (SDK 2012 and game 2014).

### 15.1 Rules inherited from 0.495 (`DIV-GFX-xxx`) vs. 0.474

| Upstream rule | 0.474 SDK | 0.474 game | Status for Euphoria |
|---|---|---|---|
| `DIV-GFX-016` pure `CG[ID]` probe on a missing layer returns −1, no node | Missing layer without FILE/RID returns **0** (`0x4215c6`), unless the per-command error flag `0x665a41` is set (`ERROR`, `0x45aa4c`) → fatal 0x18b6e | Same (`0x421b26`) | Keep no-node semantics; return code is 0, not −1. |
| `DIV-GFX-102` `CG[ID A=0]` on a missing layer creates a 1×1 blank layer | **Absent** — A is ignored when no FILE/RID. Blank layer = `CG[ID E=1 Z=1 FILE='']` | Absent (`0x421b35`) | Remove the A-rule for 0.474; eliminates the 9 696-node settings-close spike. |
| `DIV-GFX-097` deferred materialization of hidden portrait COPY2 loses pixels in transitions | No lazy materialisation exists: every layer owns an eager CPU buffer | Same | Our invariant ("a deferred version must hold immutable pixels / protected GPU resource / complete immutable dependency graph") is consistent. |
| `DIV-GFX-056` half-width advance is `SX/2` (`Likely`) | GDI rasterises 1-bpp glyphs (`0x43d4c8`); advance comes from the glyph measurement, not `SX/2` alone | Same | Use the port's font metrics; verify layout properties and approved game keyframes, with no Windows GDI differential. |
| `DIV-GFX-076` in-place TEXT ↔ image op order | Text is pixels in the layer buffer; page break wipes the whole layer (`0x404828`) | Same (`0x4048d8`) | Single-surface ordered writes confirmed. |
| `DIV-GFX-082` UTF-8 localized build | Official build is CP932; our port uses GBK/UTF-8 translation data | Same | Port-specific patch, not an engine rule. |

### 15.1b Game-build verification of the remaining handlers [S]

All graphics conclusions now have a verified game-build counterpart:

| Item | Game address | Verified behaviour |
|---|---|---|
| MERGE kernels | `0x402668` / `0x402598` / `0x4024c8` / `0x4023c4` (table init `0x403412–0x403430`) | Instruction-for-instruction identical to SDK `0x4025e4` / `0x402514` / `0x402444` / `0x402340`; lookup tables at T1 `0x61081e`, T2 `0x769200` |
| SIZE family | `0x430308` | Same three paths (new malloc + `free(old)`; same-size in-place rewrite of dst buffer; `img+0x99==1` & shrink & ID2 → size only), bilinear mode 21 → `0x4103a4` |
| COPY / COPY2 | dispatcher `0x4299a1`, copy kernel `0x42b528` | flag28=0 path mallocs `4w + 8 + h*(4w+4)`, row-memcpys the source buffer, frees old, publishes buffer (`+0x90`) and w/h (`+0x78/+0x7c`); COPY metadata list in §15.2 item 7 |
| CGEND release | `0x43700c` (called from CGEND `0x436f14`) | 64-bit refcount `--`; at zero releases GPU texture (`0x40b754`), frees buffer `+0x90` and strings `+0x4c/+0x1f8` |
| CGINFO[COLOR] | inside `0x437114` (`0x437798–0x4377b4`, `0x437907–0x437923`) | Bounds-checked read of `img+0x90`, packs `B \| G<<8 \| R<<16`, −1 outside |
| Control flow | IFBREAK `0x43f59c`, LOOPEND `0x4412fc`, GO `0x43e904`, GOSUB `0x43eaa4`, RETURN `0x445868`, INT `0x43f7a8` | Same `ctx` offsets and INT zeroing as SDK |



| # | Item | Official 0.474 behaviour (SDK / game) | Our engine today | Verdict |
|---|---|---|---|---|
| 1 | **E/A deferral** | `CG[E/A]` only writes pending fields (`+0x83/+0x82`, `+0x86/+0x84` SDK; `+0x8b/+0x8a`, `+0x8e/+0x8c` game). Flushed by `0x426c74` / `0x426734` at the frame boundary, **and at CGACT entry** (`0x4270c7` / `0x426b13`) and after CG load/resize. `CGINFO[E/A]` reads the **live** fields (`+0x81/+0x78` SDK at `0x4376b5/0x4376cf`; `+0x89/+0x80` game at `0x4371c9/0x4371e3`). | Applied immediately (`state.rs:2558-2559` reads `layer.visible/alpha`) | **Divergence, narrow window**: only `CG[E/A]` → immediate `CGINFO[E/A]` before any CGACT/CG returns the old value officially. For `CG → CGACT` and the presenter the official values are already flushed; **the corpus never calls `CGINFO[E/A]` at all** (only `EXIST`, 18 sites in sprite/cgmode/scenario scripts; zero in `es_button.yst`/`es_config.yst`), so hover/disable is unaffected. |
| 2 | `CG[SX/SY]` | Valid **only for layer sets** (`ID` ending in `/`); resizes the canvas (`0xFF000000` fill + top-left copy). Never scales a normal image layer. | Group/display_rect path only | Consistent. |
| 3 | Transparent-pixel normalisation | After every decode, `alpha == 0` pixels become **`0x00808080`** (B=G=R=128, A=0): SDK `0x426af0` (`DAT_00596738`), game `0x4265b0` (`DAT_00597738`) | No normalisation on decode | **Divergence**: `RECTPAINT2` on a loaded transparent pixel yields grey officially, black here. |
| 4 | Text page clear / full stop | Page break `memset`s the **entire** text-layer buffer to 0 (`0x404828` / `0x4048d8`), wiping any image ops on that layer; TEXT does not clear; page full stops output without auto-clearing. | `PageClear` calls `clear_layer_texts` (glyph list only) | **Divergence** for scripts that draw images onto the text layer; fine for normal transparent-overlay usage. |
| 5 | Control-flow stacks | IFBREAK/IFCONTINUE pop n IF levels and restore the LOOP-depth snapshot; GOSUB does not reset IF/LOOP depths; RETURN does not restore them; GO resets depths to the label record (+ GOSUB-frame base in subroutines); LOOP 0 skips body; LOOPBREAK clears counter/limit; max 64 each. | `ctx` offsets identical in game build (IFBREAK `0x43f59c`, LOOPEND `0x4412fc`, GO `0x43e904`, GOSUB `0x43eaa4`, RETURN `0x445868`) | Static proof complete; AOT must preserve these exact transitions. |
| 6 | `INT`/`FLT`/`STR` runtime redeclaration | Zeroes all 8 value dwords, sets type and dimension sizes, then evaluates SET (`0x43eacc`/`0x43c6ec`/`0x447fdc` SDK; `0x43f7a8` game) | `reset_declared` (`value.rs:1688`) resets slot and applies init | Consistent. |
| 7 | COPY attributes / COLOR | `COPY` (op 6) copies image + live E/A, x/y, second alpha, pending A, flags and both file names; clears `+0x9c`; does **not** copy pending E or the GPU texture. `CGINFO[COLOR]` returns `B \| G<<8 \| R<<16` from `img->0x90`, −1 out of bounds. | COLOR packing (`state.rs:2758`) and −1 match | Consistent; Euphoria uses neither COPY nor RID. |
| 8 | MODE 0–18 | Fixed-function (`FUN_0040d040`): 0 = SRCALPHA/INVSRCALPHA/ADD; **1 = SRCALPHA/ONE/ADD**; **2 = ZERO/INVSRCCOLOR/REVSUBTRACT**; 3 = ZERO/SRCCOLOR/ADD; 5 = INVDESTCOLOR/ONE/ADD; 6 = ONE/ONE/MAX; 7 = ONE/ONE/MIN; 9 = INVDESTCOLOR/INVSRCCOLOR/ADD. Vertex colour carries layer alpha for 0,1,2,3,5,6,7,9,100,98. 4/8/10–18 use pixel shaders [?]. | `pipelines.rs` matches 0,1,3,5,6,7,9; **2 uses SRCALPHA/ONE/REVSUBTRACT**; shaders for the rest | **Euphoria uses only MODE=1** (18 literal sites) → matches. MODE 2 differs officially (`dst·(1−src)` vs `dst − src·src_alpha`); shader modes uncovered. |

### 15.3 Expression evaluator and remaining kernels

- Evaluator: six typed entry points (`0x41d890/0x41d8c0/0x41d744/0x41d85c/0x41d914/0x41d940`) call the
  tag machine `0x41d780` (`(tag u8, len u16, data)` items → `0x798e60[tag]`). `/` (`0x41f44c`) and `%`
  (`0x41f500`) return **0 on division by zero** (no fault), otherwise signed 64-bit `__alldiv`/`__allrem`.
  Float→int sets FPU control word `|0xC00` = **truncation toward zero** (`0x41d8e7–0x41d901`).
  Array `]`/`)` (`0x41e360`) checks `dims[d] − 1 < (unsigned)index[d]` per dimension: out of bounds
  (negative or ≥ dim, on reads and writes) is **fatal error 0x1a202**. Variable slot cap = 1000 user
  variables; undeclared slot → fatal 0x1a5ea. Strings use lazily allocated 4 KB temporary slots
  (`0x7971c0[]`), copied once into the destination at the end of evaluation (`0x41d780` tail).
- Still uncovered [?]: ROTATION (kw 25), BNO (kw 56), RESIZE (kw 37) kernels; TRANSITION2 parameter
  roles; shader-based blend modes 4, 8, 10–18; per-index system-variable write side effects in LET;
  pixel-exact GDI glyph metrics and bilinear rounding.
