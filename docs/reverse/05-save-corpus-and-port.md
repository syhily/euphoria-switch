# 05 — `SAVE`/`LOAD`, Corpus Statistics, SDK Manual, Port Mapping, and Method

YU-RIS 0.474 (`yu-ris.exe` 2012 SDK build and `game/euphoriaHD.exe` 2014 game build) reverse-engineering reference —
sections §9–§14 of the complete reference.

- **Index and full section directory:** [`docs/RE-EUPHORIA.md`](../RE-EUPHORIA.md)
- **Grades and binary artifacts:** §0.1–§0.2 in [`01-binaries-and-layout.md`](01-binaries-and-layout.md). Section
  numbers (`§`) are global to the whole reference and are unchanged across volumes.

---

## 9. SAVE and thumbnails [S, U, C, P]

Snapshot scope distinction: `SAVE`/`LOAD` persist variables or one layer image to `.sd`; port-owned full-game
snapshots (§9.2) are separate, and the single-task `SCRIPTPOS` snapshot restores control-flow state only — see
[`§15.6.2`](06-semantics-and-boundaries.md#1562-scriptpos-ctx-serializer-pair-taskinfo-write-task-read-and-exact-gosub-depth-bounds-s-u-c).

`SAVE` (cmd 69, `0x444da8` / `0x445ccc`): `FILE` (gets `.sd`), `DNO` (slot buffer), `ID` (thumbnail
source layer). Thumbnail branch of serializer `0x445b34` (`in_EDX ≠ 0`; game `0x446a6c`; slot table
`0x7d9c20` → game `0x7db9c0`, cursor `0x7dad20` → `0x7dcac0`, verified by `function_pairs` on serializer):

```text
w, h   = img->w, img->h
buf    = malloc(w*4*h + 0x608)
u32[0] = 0x600                 # at buf+0
u32[1] = w*4*h                 # at buf+4
memcpy(buf + 8, img, 0x600)    # full 0x600-byte image object header
memcpy(buf + 0x608, img->pixels, w*4*h)   # pixels at command instant
zlib compress via 0x482b04 (SDK) / 0x484eb0 (game); error -4 (Z_STREAM_ERROR) → "Compress Error."
```

(`0x608 = 8 + 0x600`.)

- **Timing:** no frame wait, no D3D readback — `memcpy` of the target layer's current CPU buffer at `SAVE`
  execution (`[S, U]`). Same-batch `COPY2 → SAVE` sees the just-copied pixels. Verified compiled sequence in
  `es_saveload.yst` (`yst00017`) `[C]`:
  `pc332/L430` `CG[ID="SLTEMP2" Z=1 A=0 SX=1 SY=1 FILE=""]` (creates canvas layer with explicit `SX=1, SY=1`
  initial size and `FILE=""`), `pc333/L431` `CGACT[COPY2=1 ID="SLTEMP" ID2="SLTEMP2"]` (copies `SLTEMP`
  into `SLTEMP2` — `SLTEMP` itself is prepared at 112×84 thumbnail dimensions by the surrounding script's
  `SIZE`/layout code), then after three variable saves (`DNO=1,2` at pc337–338) **`pc339/L449`
  `SAVE[DNO=3 ID="SLTEMP2"]`** (the **only** `SAVE` command with `ID` in the entire corpus).
- **Build difference in serialized header:** layout after zlib (`0x608 + w*h*4` bytes, pixel bytes
  verbatim) is structurally identical, but the embedded `0x600`-byte image header uses **2014 field
  offsets** in game-written files (`w/h` `+0x78`, `x/y` `+0x68`, alpha `+0x80`, E `+0x89`) vs SDK offsets
  (`w/h` `+0x70`, `x/y` `+0x60`, alpha `+0x78`, E `+0x81`) — so SDK and game `.sd` image payloads are not
  byte-header-compatible. `[P]` Port (`yu-save` `SaveState` backed by `yu-format` `YssdWriter`/`YssdSave`;
  `crates/yu-save/src/state/container.rs`, `crates/yu-format/src/save/yssd/`) reads and writes this same
  `YSSD` container (version `0x138`, Modern `u32` file-offset table of `0x400` slots, zlib block bodies via
  `flate2`) and uses the game-version `0x600` image-block layout (`btype = 1`, `WH_OFFSET = 0x78` in
  `crates/yu-save/src/image_block.rs`, so `w/h` at `+0x78/+0x7c`, `alpha` at `+0x80`, `E` at `+0x89`, with
  BGRA pixel bytes on disk; Port's in-memory `CapturedImage` is RGBA and is converted to/from BGRA by an R/B
  swap `image_block::swap_rb`). Original game-written `.sd` files therefore load directly in Port, subject
  to the `[P]` differences listed below.
- **YSSD container (474 layout `[S]`):** fixed `0x10`-byte header: `+0x00` `u32` magic `'YSSD'` (`0x44535359`
  LE), `+0x04` `u32` container version `0x138` (a version field value, not a header byte count), `+0x08` `u32`
  `block_count`, `+0x0c` `u32` offset-table `capacity` (`0x400` = 1024 slots). From `+0x10` follows an offset
  table of `capacity` (`0x400`) `u32` file offsets (`0x1000` bytes), so header plus default table occupy
  `0x10 + 0x1000 = 0x1010` bytes and the first block record starts at `0x1010`. `LOAD` (`0x440208`) looks up
  slot `dno - 1` at file offset `0x10 + 4*(dno - 1)` (equivalently reads the block's `u32` file offset at file
  offset `0xc + 4*dno`), seeks to that block offset `+4` to skip the leading `dno` dword, and decompresses
  with the exe's embedded zlib 1.2.3 (`SAVE` `0x445ccc` compresses with it; not Snappy). Each block record at
  its table offset is laid out as: 4-byte `u32 dno` prefix + 12-byte block header
  `[u8 btype][u8 strict][u16 var_id][u32 clen][u32 ulen]` + `clen` bytes of zlib stream (`ulen` = uncompressed
  byte length). Engine-written blocks have `strict = 1` and `var_id = 0`, so the first 4 bytes of the 12-byte
  block header are `[btype, 1, 0, 0]` — `[0, 1, 0, 0]` for variable blocks (`btype = 0`; the leading `0` is
  `btype`, not a fixed marker) and `[1, 1, 0, 0]` for image blocks (`btype = 1`). A variable block
  (`btype = 0`) inflates to `u32 vtype (1=Int, 2=Flt, 3=Str) + u32 ndims + u32 dims[] + u32 payload_len +
  payload` (a scalar INT/FLT has `ndims = 0` and an 8-byte `payload`, giving `ulen = 0x14`). An image block
  (`btype = 1`) inflates to `u32 a_len (0x600) + u32 b_len (w*h*4) + 0x600-byte game image header +
  w*h*4 pixel bytes` (`0x608 + w*h*4` bytes total, §15.6). 474 game vectors `p1_var_save_vectors_game.json`
  (`reverse/evidence/p1_var_save_vectors_game.json`) record `slot_hdr4 = [0, 1, 0, 0]` for all three
  variable cases (`int_2d_2x3`, `flt_1d_3`, `str_1d_3`; e.g. `int_2d_2x3` has `vtype=1, ndims=2, dims=[2,3]`,
  `payload_len=48`, `uncomp_len=68`).
- **Port `[P]` differences from 474 in YSSD container handling** (implementation contract of `yu-save` /
  `yu-format`, not official engine behavior; 474 layout above is authoritative):
  - **Offset-table and file-layout strictness on read:** `YssdSave::parse`
    (`crates/yu-format/src/save/yssd/reader/file.rs`) parses the whole file eagerly and rejects `version !=
    0x138`, `capacity == 0` or `capacity > 0x10000`, and files where the `block_count` blocks are not
    physically contiguous starting at `0x10 + 4*capacity` (each preceded by its 4-byte `dno` and followed by
    its 12-byte header and `clen` bytes). It also requires each `dno` in `1..=capacity` with no duplicates,
    requires `table[dno - 1]` to equal that block's sequential scan offset, and rejects non-zero trailing
    bytes after the last block (all-zero padding is accepted). 474 `LOAD` instead reads only `table[dno - 1]`
    and seeks straight to `offset + 4` (failing if the table entry is `0`): it ignores `block_count` and file
    tail, tolerates sparse, non-contiguous, or out-of-order block placement when each table entry points to
    its block, and skips the 4-byte `dno` prefix without comparing it to `DNO` or table order. Port lookup
    (`load_var`/`load_image` in `crates/yu-save/src/state/load.rs`) uses the parsed `dno` index and also
    requires `btype == 0` for variable loads and `btype == 1` for image loads. Game-written `.sd` files meet
    Port's stricter layout because game `SAVE` emits blocks contiguously in ascending `dno` order (`dno =
    1..0x400` loop at `0x446135`–`0x44618a`) and fills `table[dno - 1]` with each block's exact offset.
  - **Block-body and header construction on write:** new reservations are written via `encode_block_body(0,
    1, 0, ...)` / `encode_block_body(1, 1, 0, ...)` (`strict = 1`, `var_id = 0`) and compressed at zlib level
    1 (`zlib_compress_level1`), whereas 474 uses its embedded zlib 1.2.3 default stream parameters. Preserved
    blocks from an existing container keep their parsed `btype`/`strict`/`var_id` and raw compressed bytes
    (`crates/yu-save/src/state/container.rs` `existing_blocks` + `build_container` via
    `YssdWriter::set_block`). `image_block::encode` writes a zero-initialized `0x600`
    descriptor containing `w`, `h` (`WH_OFFSET = 0x78`, `u32` each), `alpha = 256u16` (`+0x80`, 2 bytes),
    and `E = 1` (`+0x89`, 1 byte), swaps R/B in place to BGRA pixel bytes (rather than 474 `SAVE`'s
    `memcpy` of the live `0x600` image object header with its `x/y` and other fields), and
    `image_block::decode` checks `a_len == 0x600`, `b_end == raw.len()`, and `b_len == w*h*4` with
    `w, h != 0` and converts BGRA back to RGBA via `swap_rb_in_place`.

### 9.1 `LOAD` restores one variable or one layer image [S, U, C]

`LOAD` is `0x43f52c` (SDK) / `0x440208` (game), keywords `FILE`/`DNO`/`LET`/`ID`. Synchronously reads a
YSSD slot and inflates, then takes one of two exclusive paths:

- **Without `ID` (variable load):** `LET` must identify a declared variable. Checks saved `type`,
  dimensions, and total size against declaration; copies int/float data into existing storage; strings
  length-checked, copied, and NUL-terminated via `0x440288` (`0x440f64` game). **Does not create
  declarations and does not call LET system-variable side-effect dispatcher.** Visible to next
  instruction.
- **With `ID` (image load):** payload must have `0x600` image header + pixels. Dirts and releases
  existing target (`0x43fa20`–`0x43fa2c` SDK; game calls dirty `0x408670` and release `0x43700c` at
  `0x4406fc`/`0x440708`), then allocates **new `0x38` node and new default `0x600` image**. Reads only
  **`w` and `h`** from saved header (using build's offsets), allocates CPU buffer, copies pixels.
  Saved E/A, pending flags, x/y, mode, filenames, texture pointers, Z, and other header fields are
  **discarded**. Replacement node uses fresh tree insertion state (fresh Z/defaults, not saved Z) and
  constructor defaults **live E=1, A=256, pending flags clear**. CPU pixels complete when `LOAD`
  returns; normal dirty/upload/compose runs later. Releasing current text layer clears its text flag.

| State | Variable `LOAD` | Image `LOAD` |
| --- | --- | --- |
| Current task script and `pc` | Unchanged (advances to next instruction) | Same |
| Other tasks, WAIT, click scheduling | Unchanged | Same |
| IF/LOOP/GOSUB stacks and return slots | Unchanged | Same |
| Text page, char offset, click wait | Unchanged | Same, except releasing current text layer clears text-layer flag |
| Live/pending E/A | All unchanged | Target recreated at live `1/256`, pending clear; others unchanged |
| Target pixels and `w/h` | Unchanged | Replaced immediately from file |
| Other layers and `COPY`/`COPY2` surfaces | Unchanged | Unchanged (independent) |
| Sound/MIDI/movie, PRNG state | No stop/seek/reseed | Same |
| `KEYLAST`/`MOUSELAST`, input counters | No latch reset | Same |
| GPU texture / frame | No global rebuild | Upload/present on normal later frame path |

Vectors `load_command_vectors.json` and `load_command_vectors_game.json` (`run_load_vectors.py`, 2/2
identical on game; minimal in-memory YSSD, file I/O and inflate stubbed, real handler `0x43f52c` /
`0x440208` runs slot parsing and restore — game header read uses 2014 +8 offsets):

- Variable INT payload (`type=1, dims=0, size=8, data=0x123456`) → returns `0`, stores 0x123456.
- Image payload (`0x600` header, 2×2 BGRA, saved E=0/A=0/pending flags) → returns `0`, byte-identical
  pixels and dims, new image live `E=1/A=256` with no pending flags; unrelated layer untouched.
- Sentinels unchanged across both: `pc=0x100`, IF/LOOP/GOSUB depths `3/4/2`, WAIT frames/deadline
  `9/1234`, text offset `7`, `KEYLAST=65`, `MOUSELAST=1`, `MENUCODE=99`.

Euphoria has **235 `LOAD` commands**: 234 variable loads and exactly 1 image load
(`es_saveload.yst` pc563/L1018 for `_TMP_OF`). Game-level save system is **script code** rebuilding the
scene with variable loads and ordinary `CG`/control flow.

- **Port `SAVE`/`LOAD` runtime behavior `[P]` (container format matches 474; runtime differences below):**
  (`op_save`/`op_load` in `crates/yu-vm/src/vm/handlers/file_io/save.rs` and `load.rs`, `SaveState` in
  `crates/yu-save/src/state/`):
  - **Write timing and batching (same staging model as 474, different parameter guards):** 474 `SAVE`
    stages serialized blocks in per-slot memory buffers (`0x7db9bc`/`0x7dcabc` indexed by `dno`), merges
    them with existing container blocks and writes the `.sd` file on a `FILE`-bearing `SAVE` (writing the
    `YSSD`/`0x138` header and `0x400`-entry table at `0x4460e4`–`0x4461dc`), and releases the staging
    buffers (`SAVEEND` at `0x447364` calls `0x45c954(-1)`, which frees and clears all slot buffers without
    writing any file). Port follows the same staging flow with `BTreeMap<u32, ReservedFact>` reservations:
    `SAVE[SET]` / `SAVE[ID]` call `reserve` / `reserve_image` without touching disk; `SAVE` carrying `FILE`
    calls `flush` (`crates/yu-save/src/state/write.rs`) to write the container synchronously (preserving
    existing on-disk blocks not overwritten by a reservation) and clear reservations; `SAVEEND` clears
    pending reservations without flushing (`op_saveend` → `SaveState::save_end`), and duplicate `DNO`
    reservations before a flush are refused (matching 474's non-empty slot-buffer check at `0x445fa7`).
    Port-only guards `[P]`: `DNO` must be `1..=1024` (`MAX_SAVE_DNO`), `FILE` must contain no `/` or `\` path
    separators and fit within 32 CP932 bytes before `.sd` is appended (`op_save`), and read-only save roots
    reject `flush` (`SAVE[FILE] rejected: the save root is read-only by construction`).
  - **Variable `LOAD`:** `SaveState::load_var` parses and inflates via `YssdSave` (`btype` must be `0`),
    and `restore_snapshot` (`crates/yu-vm/src/vm/handlers/file_io/snapshot.rs`) requires a declared `LET`
    variable of matching type; whole-variable restore requires exact dimension equality and writes via
    `self.store.restore_elements` (`VariableStore::restore_elements` in
    `crates/yu-model/src/value/write.rs`, bypassing the LET setter side-effect dispatcher, matching engine).
    Unlike engine `LOAD` (which compares the saved dimensions and total element count against the whole
    variable declaration), Port also accepts an indexed `LET` target (`indices` length equal to the
    variable's dimension count and saved block scalar `snap.dims` empty, `snap.data.len() == 1`) and
    writes just that single element via `self.store.write` — element-level restore that 474 `LOAD` does
    not perform. `DNO` is restricted to `1..=1024` and `FILE` to a bare file name (`ensure_sd_ext` in
    `crates/yu-vm/src/vm/handlers/file_io/saveend.rs` appends `.sd`).
  - **Image `LOAD`:** `SaveState::load_image` (`btype` must be `1`) decodes `w`, `h` and BGRA pixels into an
    RGBA `CapturedImage` via `image_block::decode`, then `op_load_layer`
    (`crates/yu-vm/src/vm/handlers/file_io/load/layer.rs`) calls `host.restore_layer` → `GfxCapture::restore`
    (`crates/yu-engine/src/capture/layer_capture.rs` and `crates/yu-engine/src/capture.rs`), which encodes
    those pixels to PNG in the composite asset overlay and rebinds the layer texture via
    `GfxState::set_layer_asset` (`crates/yu-gfx/src/state/cg/assets.rs`) instead of allocating a fresh
    `0x38` tree node and `0x600` image object. It sets `layer.texture`/`layer.kind`, resets `alpha = 256`,
    `visible = true`, and pending alpha/visibility flags on the existing node, and clears `display_rect`/
    `fill` and status flags, but preserves the node's `Z`, position, and tree membership rather than
    performing 474's tree release-and-reinsert. If the target node is missing, `set_layer_asset` creates
    an image when its parent group exists (`parent_group_exists`); otherwise it reports a recoverable
    `LAYER_MISSING` diagnostic (`0x18786`) and returns `false`.

### 9.2 Port-owned full-game snapshot contract [P]

Port's same-version snapshot (`yu-save` `SaveState`/`SaveSnapshot` plus engine/VM snapshot state and
`VariableStore` restore) explicitly saves what engine `LOAD` leaves alone:

1. Every task's script/`pc`, scheduling state, IF/LOOP stacks (counters/limits/snapshots), GOSUB frames,
   and typed arg/return slots.
2. Current text page/layer association, code and char indices, `x/y`/line metrics, click wait and
   per-character progress; WAIT counters/deadlines and task yields.
3. PRNG state, input latches and event-queue boundary; sound/movie playback position or documented
   restart policy.
4. Every live layer's immutable content version, dimensions, live and pending properties, tree/order,
   text association, and frozen `COPY`/`COPY2` versions.
5. Restore rebuilds CPU content before subsequent script-visible `CGINFO`/`SAVE`/image ops without
   invoking LET setters; GPU upload/present may follow. Verified by `save_roundtrip`
   (`save_restart_and_continue` in `crates/yu-devtools/tests/save_roundtrip.rs`) and
   `normal_runtime_soft_save_load_roundtrip` in `crates/yu-devtools/tests/normal_runtime_parity/`.

---

## 10. Six semantic questions — final answers [S, U, C]

| Question | Answer (0.474 engine, verified on both builds unless noted) | Grade |
| --- | --- | --- |
| `SIZE2` aliasing | Never creates an alias to another layer's image object: on dimension change allocates and replaces target buffer; on equal dimensions rewrites target's own buffer in place; `REMALLOC` (`img+0x99 == 1`) on two-axis shrink reuses target allocation but still runs the kernel and updates `w/h` (§7.9.2). Only `RID` in `CG` aliases image objects (`layer->img` shared, `refcount = 2`, §7.1). | [S, U] |
| `COPY2` ordering and lifetime | Command-time allocation + copy into independent pixels; never shares source buffer; survives source `CGEND` and same-name `FILE` rebind (`copy2_freeze` in `merge_copy_vectors.json`, 3/3 identical on game; §7.1.1, §7.4). | [S, U] |
| `MERGE` read order | In place on target `ID2`, `ID` = source (`merge_copy_vectors.json` direction). Source and target rows are read before blending into target; per-channel formulas and low-byte `& 0xFF` wrap in §7.5 (`22,540` golden TSV rows 0 mismatches against the 4 scalar formulas; engine test checks `20,580` dispatch-reachable + `1,960` direct-probe rows). | [S, U] |
| Text base retention | `TEXT` command selects layer without clearing existing pixels (§5); control byte `'P'`/`'p'` (page clear) runs `memset(0, pixels, w*4*h)` clearing the full layer buffer and resets x/y to 0; image ops and text share the same layer pixel surface (`§5`, §7.4, §7.10). | [S, U] |
| Thumbnail timing | `memcpy` of target layer CPU buffer plus `0x600` bytes of image struct at `SAVE` command instant, zlib compressed (`§9`, `render_residual_vectors.json`: pixel bytes round-trip identically on both builds; slot header `[1,1,0,0]`, 12-byte slot header; 112×84 compressed length differs by 1 byte between builds due to embedded header layout). | [S, U] |
| `CGACT` allocation | New buffer for new-buffer dispatcher ops (§7.4 `4*w*h + 4*w + 4` allocation formula) and different-size `SIZE` (§7.9.2); in place for `MONO`/`RECTPAINT` family and `MERGE`/`MERGE2` and same-size `SIZE`/`SIZE2` into own buffer; `img+0x99` (`REMALLOC`) reuses allocation on shrink but runs kernel and updates `w/h`. | [S, U] |

Corpus micro-test locations (verified directly from compiled YSTB `pc`/line tables `[C]`; static sites):

| # | Behavior demonstrated | Verified compiled site(s) in YSTB |
| --- | --- | --- |
| 1 | `SIZE2` into separate `ID2` targets that then persist while source `BUF` is reused | `es_font.yst` (`yst00010`) pc297/L494 (`ID="TX.GAIJI.BUF" ID2="TX.GAIJI1" SIZE2=1 SX SY`), pc301/L500 (`ID2="TX.GAIJI2"`), pc312/L515 (`ID2="TX.GAIJI3"`) |
| 2 | `SIZE2` scaled output with color modifier between copies | `es_font.yst` pc297–pc302 (`SIZE2` into `TX.GAIJI1` then `MEIDO=1` at pc298/L495 on target while source `BUF` unchanged; same for `TX.GAIJI2` at pc301–302) |
| 3 | `CG` canvas + `COPY2` → same-batch `SAVE` of thumbnail layer (only 1 `SAVE` with `ID` in entire corpus) | `es_saveload.yst` (`yst00017`) pc332/L430 `CG` on `ID=SLTEMP2` (`raw` window kw bytes present), pc333/L431 `CGACT[COPY2=1 ID=SLTEMP ID2=SLTEMP2]`, then pc339/L449 `SAVE[DNO=3 ID=SLTEMP2]` (`DNO=3` literal) — `SAVE` total is **234** commands corpus-wide (`SAVE` keyword counts: `DNO` 229, `SET` 228, `FILE` 5, `ID` **1**). §9 also cites thumbnail pre-shrink at L430–L449. |
| 4 | `MERGE2` outline passes from source `ID` into target `ID2` (no `ID == ID2` self-merge in corpus) | `es_font.yst` pc303–pc308 / L503–L508: 6 `MERGE2` commands (`ID="TX.GAIJI2"`, `ID2` variable target layer, explicit `X`/`Y` offsets). Direct YSTB scan found **0** `CGACT[MERGE or MERGE2]` sites whose `kw 0` and `kw 1` windows carry identical raw expression bytes. |
| 5 | `TEXT` repeated on same layer with changing parameters (no clear between draws) | `es_font.yst` **4** `CGACT[TEXT=1]` sites (not 18): pc348/L564 (`SET=11`), pc351/L571 (`SET=0`), pc356/L583 (`SET=1`), pc359/L589 (`SET=0`), separated by `GOSUB "es._txcolor"` color setup calls (`pc346/L561`, `pc355/L581`, `pc358/L587`) |
| 6 | `CGEND` after `COPY2` into scratch layers | `es_scenario.yst` (`yst00018`) pc400–pc403 / L1196–L1199: pc400 `CGACT[COPY2=1 ID=":/W0/" ...]`, pc401 `RECTPAINT2`, pc402 `COPY2 ID=SLTEMP_ ID2=SLTEMP`, pc403 `CGEND[ID=SLTEMP_]` (all four sites verified; note ID string in pc400 window raw is `":/W0/"`). |

---

## 11. Euphoria corpus statistics [S, U, C, P]

Script list `yst_list.ybn` (`YSTL` v474, `New20` 20-byte record tails) has **594** path entries (`index`
`0..593` contiguous; `pos` walk consumes all `58,438` bytes of the file to exact EOF). Of those 594
entries, **588** have `has_script()` (`var_count != 0xFFFFFFFF` and `label_count != 0xFFFFFFFF`), and their
`index` values are **exactly** the 588 `NNNNN` numbers of the compiled script files `ysbin/ystNNNNN.ybn`
present in the game container (the remaining 6 indices `30, 31, 66, 69, 70, 113` have `var_count = label_count =
0xFFFFFFFF` and no standalone `yst{index:05d}.ybn` file — §3.3; `ysbin/yst.ybn` is a 16-byte
`YSTD` header file and `yst_list.ybn` is `YSTL`, not script bodies). Static command audit `corpus_coverage_audit.json`
scans **588** extracted script bodies (`scripts_scanned = 588`) containing **182,233 commands**, **454,106
argument windows** (`sum` of `argc` across all 588 bodies recomputed directly from decrypted YSTB headers =
`454,106` exact), and **70 distinct commands**. Unreachable pair list `corpus_unreachable.json` contains
`{}` (empty object, 0 unreachable `(command, keyword_set)` pairs listed there).

- **Top commands** (`corpus_coverage_audit.json` and independent YSTB `opcode` tally agree exactly on every
  number below):
  `GOSUB` 61,857; `WORD` 37,774; `RETURNCODE` 34,034; `LET` 12,102; `IF` **6,883** and `IFEND` **6,883**;
  `_` 3,775; `GO` 2,705; **`IFBLEND` 2,678** and **`ELSE` 2,678**; `RETURN` 2,059; `INT` 1,758; `S_INT` 1,175;
  `CG` 765; `END` 660; `LOOP` 586 and `LOOPEND` 586; `STR` 464; `CGACT` 357; `VARACT` 309; `LOAD` **235**;
  `SAVE` **234**.
- **`WORD` compiled text stream** (`[S, C]` direct YSTB scan of all 37,774 `cmd 91` window-0 payloads):
  first windows are **raw byte streams**, not `(tag,len,data)` packet lists (`tag` packet parser finds no
  packets on them). ASCII control letters appear directly in the stream with substantial counts: `'C'`
  (4,134 bytes total occurrences), `'R'` (2,117), `'P'` (921), `'E'` (2,228), `'r'` (2,039), `'p'` (1,529),
  and lowercase `'c'` (`0x63`: 41,824 — inside CP932 trail bytes and text, so single-byte totals mix trail
  bytes with stream codes; parser must step CP932 lead bytes, §5). This matches §5 machine-code behavior
  where `'1'`, `'C'`, `'E'`, `'P'`, `'R'` (and lowercase `p`/`r`) dispatch through jump table `0x56d37c`.
- **`CGACT` keywords** (357 `CGACT` commands, **28 distinct keyword sets** in `corpus_coverage_audit.json`
  `distinct_kw_sets`; counts below match `keywords_used` and direct YSTB window `kw` tally exactly):
  `ID` 357, `ID2` 149, `SET` 144, `Y` 117, `X` 111, `COPY2` 90, `Y2` 70, `RECTPAINT3` 65, `X2` 64, `SX` 52,
  `SY` 52, `RECTPAINT2` 47, `SIZE` 43, `RESIZE` 24, `TEXT` 23, `SETSTR` 23, `MERGE2` 21, `MEIDO` 10, `SIZE2` 9,
  `BNO` 9, `AKARUSA` 7, `SAIDO` 7, `REVERSE` 4, `MERGE` 3, `SIZE4` 2 (`strict-review-summary.json`
  `target_values.SIZE4` = `{"4": 2}` — both pass `SIZE4=4`), `FX`/`FY`/`FX2`/`FY2`/`FSX`/`FSY` 2 each,
  `TRANSITION` 1, `ID3` 1, `ROTATION` 1.
  - **Never used in corpus `CGACT`** (each has **0 window occurrences** among `CGACT` windows in the 357
    `CGACT` instructions and `0` entries in `corpus_coverage_audit.json` `keywords_used`; **exactly 29**
    unused keyword names out of **63** `CGACT` keywords in `ysc.ybn`, flat list in ascending `kw_index`
    order, `29 + 34 = 63`): `ID4` (kw 3, 0), `Z2` (kw 4, 0), `SET2` (kw 6, 0), `SIZE3` (kw 22, 0),
    `SIZE5` (kw 24, 0), `ROTATION2` (kw 26, 0), `SEPIA` (kw 29, 0), `TRANSITION2` (kw 33, 0), `XOR` (kw
    34, 0), `AND` (kw 35, 0), `TRIM` (kw 36, 0), `MONO` (kw 39, 0), `VERTICAL` (kw 40, 0), `HORIZONTAL`
    (kw 41, 0), `MOSAIC` (kw 42, 0), `BLUR` (kw 43, 0), `BLUR2` (kw 44, 0), `BLUR3` (kw 45, 0), `BLUR4`
    (kw 46, 0), `DIFFUSION` (kw 47, 0), `RASTER` (kw 48, 0), `RASTER2` (kw 49, 0), `RASTER3` (kw 50, 0),
    `RECTPAINT` (kw 52, 0), `WHIRLPOOL` (kw 55, 0), `COPY` (kw 58, 0), `SWAP` (kw 60, 0), `SWAP2` (kw
    61, 0), `TEXCOPY` (kw 62, 0). Each count is a window `kw`-byte occurrence count, verified by direct
    YSTB scan and by `verify_doc_claims.py` recomputation.
- **`CG` keywords and sets** (765 `CG` commands; direct YSTB `kw` byte counts and `corpus_coverage_audit.json`):
  window `kw` byte occurrence counts `ID` 765, `E` 349, `X` 275, `Y` 252, `Z` 242, `FILE` 218, `A` 153, `SX`
  and `SY` 42 each, `MODE` 36, `TID` 8, `T` 6, `LINT2` 4, `LINT` 3, `TA` 3, `REMALLOC` 1, `MIPMAP` 1, `TEX`
  1 (18 nonzero keywords). Top keyword sets (`ID` + `E` shown sorted): `E+ID` 182, `ID+X` 110, `ID+Y` 88,
  `A+ID` 53, `FILE+ID+Z` 52, `E+FILE+ID+X+Y+Z` 30, `E+FILE+ID+Z` 28. `RID` and `MID` occur **0** times.
  **`CG` with `A` but no `FILE`/`RID`** occurs at **80** static sites (verified both by keyword sets and
  direct scan). `DXDRAW` occurs **0** times. `MODE` at **36** sites (§8.2). `LINT2` (game-added kw 39 on
  `CG`) appears at 4 corpus sites — compiled script uses game schema keyword numbering (`LINT2` = kw 39 in
  `ysc.ybn`, which exists in game 2014 compiled YSTBs). Note on `LINT2` in Euphoria YSTBs: 4 sites carry
  `kw = 39` on `CG`; because `YSCD` `CG` only has 39 keywords (`0..38`), those 4 `kw=39` slots decode to
  `LINT2` only under `ysc.ybn` (game 2014 schema) and are out-of-range of `YSCD`'s 39-entry name array —
  another proof that Euphoria's compiled bytecode targets the game schema layout.
- **Distribution of `CGACT`** (direct YSTB script-body counts): `es_sprite.yst` 104, `es_button.yst` 57,
  `es_vomode.yst` 52, `es_log.yst` 35, `es_font.yst` 26, `es_eris.yst` 13, remaining across other scripts.
- **Replay vs static coverage:** `corpus_replay_coverage.json` records `corpus_pairs = 374` and
  `executed_pairs = 212` (212/374 `(command, keyword_set)` pairs executed by replay), with uncovered classes
  `{'suite-atoms': 70, 'suite': 92}` (`70 + 92 = 162 = 374 − 212`, sum matches). Static audit covers all 588
  script bodies.

  Targeted expansion (`expand_corpus_coverage.py`, evidence in
  `reverse/evidence/corpus_coverage_expansion.json`, summary in `claims/coverage_and_vm_trace.json`)
  executes 40 additional candidate `(command, keyword_set)` pairs from real constructed windows
  decoded by the real decoder on both SDK and game: **37** pairs complete cleanly on both builds with
  no engine error and identical post-state on both builds, so the expanded dynamically executed pair
  count is `expanded_executed_pairs` = **249** out of **374** (`expanded_new_pairs` = **37** newly
  covered pairs; 374 − 249 = 125 pairs remain not cleanly covered in this expansion metric, which
  supplements rather than rewrites `corpus_replay_coverage.json`'s 212-pair replay baseline). The
  3 other executed pairs (`VARACT[LET+SET+UPPER/UPPER2/LOWER2]`) execute identically on both builds but
  report engine error `108010` on undeclared system string slots, so they are deliberately **not**
  counted as clean coverage; 1 pair (`TASKINFO[FILE+ID+LET]`) faults in both builds because task
  enumeration requires a started task table. These are targeted synthetic executions, not added to
  `corpus_replay_coverage.json`'s replay-pass count. The same claims file records a 5-scenario VM
  fingerprint trace (`run_vm_fingerprint_diff.py`) hashed after every handler dispatch across both
  builds (identical SDK↔game trace SHA-256 on all 5 scenarios, cross-checked against committed VM
  vector evidence and the Wine W1/W2 scenarios).

### 11.1 Why the settings screen produces many "empty renders" [C, S, P]

- `es_config.yst` has **1,633** commands and only **12** literal `CG` commands (`[C]` direct YSTB count on
  `es_config.yst` body — both numbers exact). Widgets come from `es_button.yst` macros: each registered
  button owns 5 state layers (`BT.OFF/OVER/ON/ONOV/NA.n` conventions in `es_button.yst` L829–L833), paints
  scratch layers, and creates scratch canvases via `CG[FILE='']` + `COPY2` and `SIZE` + `RESIZE` calls in
  `es_button.yst` pc1950–2081.
- Closing settings (`es.BT.END.SET` has **62** `GOSUB` call sites across the corpus — `[C]` exact string count
  in YSTB windows matches `strict-review-summary.json`/direct scan; sites start at `es_button.yst` pc921/L1409
  and `es_date.yst` pc248–251/L318–321) loops over button indices × widget slots emitting dynamic `CG` property
  updates (`CG[ID=… E=… A=…]`) for many nonexistent layer IDs. Dynamic trace runs of the settings-close
  loop record **9,696** missing-layer `CG` executions — **9,600** with `A=0` plus **96** with `E=0, A=0`
  (runtime execution counts from traced loops, not static instruction counts; static bytecode has only
  **80** `CG` sites carrying `A` without `FILE`/`RID`, executed repeatedly inside loops).
- In 0.474 `CG` on a missing layer without `FILE`/`RID` returns `0` before node creation (`0x4215c6`–`0x421601`
  SDK; verified `[U]` in `p3_cg_vectors.json` `no_file_no_rid_*` and in Unicorn `Oracle` runs on both SDK and game for
  `A=0 Z=1` and `Z=1`), so **the official engine allocates none of those 9,696 nodes**. Port
  follows the same no-node rule (`[P]`).
- In SDK compositor loop `0x421b2a`–`0x421b40` (all addresses exact instruction starts `[S]`):
  `0x421b2a` loads image pointer `ebx = [ebp+0x34]`, `0x421b2d` reads live E byte `movsx ecx, byte [ebx+0x81]`,
  `0x421b34` tests `ecx` (`je 0x421b40` skip when `E == 0`), `0x421b38` reads live A word
  `movsx ecx, word [ebx+0x78]`, and `0x421b3c` `test ecx, ecx` skips at `0x421b3e` (`je 0x421b40`) when
  `A == 0`. So both `E == 0` and `A == 0` layers are skipped before pixel composition (`[S]`; game
  handler/compositor offsets for live E/A fields follow §2.2 field pairing). `CG` writes pending E/A that
  commit at frame/group flush; image ops still write surfaces regardless of visibility.
- Port consequences `[P]`: keep no-node `CG` semantics, skip `E=0`/`A=0`/0×0 layers in pass planning per
  engine visibility rules, use lightweight surface representations without changing `CGINFO`/`SAVE` results,
  and never cache script-created writable slices across frames in a way that changes per-frame creation.
  `ERROR` command (`0x45aa4c`/`0x45ca6c`) only sets per-command missing-layer error flag
  `(&DAT_00665a41)[cmd-1]` (strict-missing-layer error `0x18b6e`, §7.1).

---

## 12. SDK manual essentials [M]

All entries below quote the Japanese original phrases verbatim (`[M]`, cp932 from SDK 0.474 HTML manual
`マニュアル/YU-RIS/html/`) together with their page paths so they are self-contained without an external
manual directory. Optional HTML presence checks on a user-supplied manual directory use
`bootstrap.py --manual-dir` (see [`08-reproducing-and-verification.md`](08-reproducing-and-verification.md#177-known-external-boundaries)).
Manual describes author intent and occasionally conflicts with 0.474 machine code — machine code (`[S]`/`[U]`)
always wins.

- **`cg/cg.html` (`CG[ ]`):**
  - Manual `FILE` description literally states: `※ FILE="" で1x1サイズの黒画像生成` ("`FILE=""` generates a
    1×1 black image") and example [3] `CG [ ID = BG Z = 3 FILE = "" ]` is described as generating a 1×1 black
    image. **Engine conflict `[S, U]`:** 0.474 `CG[FILE='']` with `Z` actually creates a layer with pixel
    `(128, 128, 128, 0)` (BGRA, transparent grey) and `flag7e = 0` (`p3_cg_vectors.json` `creation.empty_file` — `w = 1,
    h = 1`, pixel `[128, 128, 128, 0]`, `flag7e = 0`, §7.1),
    not opaque black `(0,0,0,255)`.
  - Manual lists `A = 値(0～256)` (`0`–`256`! Not `0–255` — the manual range matches engine decoder `kind = 12`
    `0..256`), `T = 値(0～256)`, `TA = 値(0～256)`, `E = 値(0/1)`, `MODE = 値(0～18)` with names `0=通常 / 1=加算 / 2=減算 / 3=乗算 /
    4=除算 / 5=スクリーン / 6=比較(明) / 7=比較(暗) / 8=差分 / 9=除外 / 10=オーバーレイ / 11=覆い焼きカラー / 12=焼き込みカラー / 13=焼き込みリニア / 14=ハードライト /
    15=ソフトライト / 16=ビビットライト / 17=リニアライト / 18=ピンライト`. Engine decoder `MODE` `kind = 11` (`0..18`) matches range; manual
    mode 4
    name is `除算` (divide), whereas engine CPU/D3D9 tables in §8.2 only cover `MODE` 0–9 (`[U]` for 0–9).
  - Manual says `SX`/`SY` are "レイヤセットの幅／高さ（※レイヤセットに対してのみ有効）" ("only valid on layer
    sets"). **Engine conflict/nuance `[S, U]`:** engine `CG` also uses `SX`/`SY` on image layers to allocate or
    resize a canvas (`SX`/`SY` with `FILE` or `FILE=''`, §7.1 — e.g. `FILE='' SX=1280 SY=768` creates a
    `1280×768` canvas on an image ID, and `SX=4 SY=4` on an existing image updates dimensions).
  - Manual says `MID` is `マスクとして適用するレイヤＩＤ` (layer ID of mask, external mask in example [7]).
    Engine `CG[MID]` (`§7.1`, `uc_compositor` default notes) copies mask Blue byte into destination pixel
    alpha (`dst[3] = src[0]`), not layer-ID-based external mask pointer lookup (engine `MID` loader path).
  - Manual extension search order when extension omitted: `".PNG"`, `".BMP"`, `".JPG"`, `".GIF"`; supported
    formats listed BMP/PNG/JPG/GIF with 32-bit BMP and transparent PNG/GIF. Manual example [4]
    `CG[ID=BG X=50]` notes "レイヤが存在していない場合はエラーとなります" (error if layer does not exist),
    whereas 0.474 default `ERROR` flag is off and returns `0` without node creation unless `ERROR` enabled
    strict flag (§7.1, `0x18b6e` when strict).
  - Manual layer-set description (`レイヤセットについて`): setting group `A` to `128` composites child layers
    into it first and displays at `A=128`; setting group `E=0` hides `A1, A2, A3`; using `CGACT COPY` on a set
    copies the composited result ("screenshot" capability); setting group size can act as a range mask.
    Consistent with engine group canvas behavior (§8.3.2), with group `COPY` specifics in §7.1.1.

- **`cg/cgact.html` (`CGACT[ ]`):**
  - Keyword list documented in `cgact.html`: `ID, ID2, SET, SET2, SETSTR, X, Y, X2, Y2, SX, SY, COPY, COPY2, SWAP,
    SWAP2, SIZE, SIZE2, ROTATION, TRANSITION, RESIZE, TRIM, MERGE, MERGE2, SAIDO, MEIDO, AKARUSA, MONO, VERTICAL,
    HORIZONTAL, MOSAIC, BLUR, DIFFUSION, REVERSE, WHIRLPOOL, RASTER, RASTER1, RASTER2, RECTPAINT, RECTPAINT2,
    RECTPAINT3, TEXT`. **Not listed in the manual keyword list:** `SIZE3`, `SIZE4`, `SIZE5`,
    `ROTATION2`, `SEPIA`, `MERGE` variants beyond `MERGE2`, `TRANSITION2`, `XOR`, `AND`, `BLUR2`–`BLUR4`,
    `TEXCOPY`, `Z2`, `ID3`, `ID4` — all present in `ysc.ybn`/`YSCD` schemas (§3.1–§3.2), showing schema extends
    beyond manual documentation. Note manual writes `RASTER1` where schema names kw 49 `RASTER2` etc.
    (`RASTER`, `RASTER1`, `RASTER2` in manual vs `RASTER`, `RASTER2`, `RASTER3` in `ysc.ybn`).
  - Manual `RECTPAINT` = "RGBチャンネルを指定した色で塗りつぶす" (**RGB channels**, matching engine writing
    `(SET & 0xFFFFFF) | 0xFF000000`), `RECTPAINT2` = alpha channel (`αチャンネル`, example [19] `SET = 0x80` sets
    alpha to `0x80` = 128 with note `完全透過が 0 で、完全不透明が 255`), `RECTPAINT3` = alpha and RGB
    (example [20] `SET = 0xff2840ff` → alpha `0xff` and RGB value `2638079` (`0x28 << 16 | 0x40 << 8 | 0xff` — written
    with hex byte shifts, decimal packed integer) — matches §7.7 alpha = high byte of
    `SET` in example, while engine `RECTPAINT2` uses **low byte of `SET`**; for `SET = 0x80` both interpretations
    give `0x80`, and for multi-byte `SET` engine uses low byte `0x56` in `0x80123456` §7.7). Manual `RECTPAINT` text
    refers to RGB channels while `RECTPAINT2` refers to alpha (`[M]`); engine `RECTPAINT2` writes the low byte of `SET`
    (`[S, U]`, §7.7).
  - Manual `RESIZE` (example [21]): `X = 10 Y = 20 X2 = -30 Y2 = -40` = left `+10`, top `+20`, right `−30`,
    bottom `−40` ("左方向に+10, 上方向に+20, 右方向に-30, 下方向に-40"), positive enlarges, negative crops,
    added region described as transparent ("サイズが増えた部分は透明部分になり") — engine fills added pixels
    with BGRA `(128,128,128,0)` which **is** transparent grey with alpha 0 (§7.9.1), consistent in alpha.
    Manual says `RESIZE` "レイヤを、画像はそのままの大きさでレイヤのサイズだけ変更する" (changes layer size
    keeping image size unchanged); engine `RESIZE` actually changes image canvas dimensions `new_w = old_w + X + X2` and
    `new_h = old_h + Y + Y2` and re-bounds pixel buffer (§7.9.1), so manual wording on canvas
    dims vs pixels is loose.
  - Manual `TRIM` (example [22]): `TRIM = 1` trims transparent border; `SET` bit values **`8 = 上` (top),
    `4 = 下` (bottom), `2 = 左` (left), `1 = 右` (right)**, additive for multiple directions (right+bottom =
    `5`, all four = `15`). Matches engine bitmask behavior verified on both SDK and game in §7.3 (`SET=15`
    trims all four sides, `SET=16` rejected by `SET <= 15` check).
  - Manual `SAIDO` = `値(0/1)` ("レイヤの彩度を設定", switch) with example [6] `SAIDO = 1 SET = 64` (saturation
    strength passed via `SET`, matching engine kw 27 switch + `SET` strength, **not** `SAIDO` value `0..255`).
        `MEIDO` switch + `SET` 24-bit value: manual example [7] sets `SET = 0xffff00` with text
    `明度を赤２００％緑２００％青０％に設定する` (`[M]`, `cg/cgact.html`). Engine kernel `0x42ef58` (`[S, U]`)
    maps `SET` byte `0` (`SET & 0xff`) to pixel byte `+0`, `SET` byte `1` (`(SET >> 8) & 0xff`) to pixel
    byte `+1`, and `SET` byte `2` (`(SET >> 16) & 0xff`) to pixel byte `+2` (`0x42f1ac`–`0x42f1dc`; verified
    by `ref_meido_pixel` in `run_p0_tone_kernels.py` against 1,036 pixels in `p0_tone_kernel_vectors.json`).
    For `SET = 0xffff00`, bytes 0 and 1 are `0xff` (`v − 128 = 127` boosts `x` toward 255) and byte 2 is
    `0x00` (`lo = 128` drives `delta` negative toward `0`); `v` is capped at `0..255` by `SET <= 0xFFFFFF`
    decoding so `"200%"` is approximate wording for the `v = 255` curve, and manual colour names (赤/緑/青)
    correspond to `SET` bytes 0/1/2 while engine pixel bytes `+0/+1/+2` in BGRA memory are byte 0 = B, byte 1 = G,
    byte 2 = R.
    `AKARUSA` switch + `SET` (`SET = 192` example → `clamp(c + 192 − 128)` = `c + 64` in engine, §7.8).
  - Manual `ROTATION` example [5]: `ROTATION = 1 SET = 30` described as `時計回りに３０度` (**clockwise 30°**).
    **Engine conflict `[S, U]`:** in top-left screen coordinates engine 90° maps source top-right to top-left
    (`1 2 3 / 4 5 6 / 7 8 9` → `3 6 0 / 2 5 0 / 1 4 0`), which is **counter-clockwise** visually (§7.9.5).
  - Manual `SIZE` = nearest neighbour (`ニアレストネイバー`), `SIZE2` = bilinear (`バイリニア`); manual says
    nothing about `SIZE3`–`SIZE5` (not listed). Manual `MERGE` (source alpha only) vs `MERGE2` (both alphas)
    matches §7.5 kernel `D` parameter usage (`MERGE` uses target `Ad` in T1 path with source layer `S`, `MERGE2`
    scales by both `D` and `S` — §7.5 formulas authoritative).
  - Manual `COPY` = image + attributes, `COPY2` = image only (`レイヤの画像のみをコピーする`); manual
    `TEXT` draws string specified by `SETSTR` (does not document `BNO` font slot keyword in `cgact.html` keyword
    list, though `TEXT` example [25] `CGACT [ ID = BG TEXT = 1 SETSTR = $A ]` omits `BNO`).

- **`cg/cginfo.html` (`CGINFO[ ]`):**
  - Keyword list has no `TRIM` keyword (23 keywords in `YSCD` includes `TRIM` kw 18 in schema, but manual
    `cginfo.html` keyword list omits `TRIM` — manual lists `ID, LET, SET, SET2, EXIST, E, A, TID, T, TA, X, Y, Z, SX,
    SY, MODE, COLOR, ONMOUSE, ONMOUSE2, ONMOUSE3`). Also manual says `ONMOUSE`/`2`/`3` are
    `値(0/1)` and returns `-1` when mouse is not on layer; examples [8]–[10] explicitly pass
    `SET = @_MOUSE_X SET2 = @_MOUSE_Y` with `ONMOUSE` — engine supports explicit `SET`/`SET2` override
    (§8.5). `COLOR` example [7] passes `SET = 50 SET2 = 30`, matching §7.10.2 engine use of `SET`/`SET2` as
    query coordinates!

- **Text macros in `basic/basic.html` (`[M]`):** manual specifies text macros **`\[r]` (newline / 改行),
  `\[p]` (page break / 改頁), `\[c]` (click wait / クリック待ち)** — with brackets omitted as `\r`, `\p`,
  `\c` when followed by a full-width character, newline, or another macro character (verbatim example
  `あいうえお\[r]かきくけこ\[c]さしすせそ\[p]` and `あいうえお\rかきくけこ\r\cさしすせそ\p`).
  So the bracketed forms are `\[r]`, `\[p]`, `\[c]` (backslash + square brackets), which was right in
  concept; variable display macro is `_[expr]` (e.g. `_[@BANANA]`). Compiler compiles these text macros
  into the engine's stream control bytes handled in `§5` (`'R'`/`'r'`, `'P'`/`'p'`, `'C'` etc.).

---

## 13. Implications for the Switch port, including the emergency screen [S, U, C, P]

- **Command-time single surface `[P]`:** matches the engine (§7, §9); frozen versions and copy-on-write are
  valid port optimizations only while preserving `CGINFO`/`SAVE`/image results (`RENDER-2.0.md` §2–§3).
- **Bare `CG` on missing layer `[S, U]`:** missing image layer without `FILE`/`RID` creates nothing (returns `0`,
  §7.1; verified in `Oracle` Unicorn runs on both builds), eliminating the settings-close missing-layer spike
  described in §11.1. `RID` is unused by the corpus (`0` sites `[C]`) and reported as `gfx.image.rid.unsupported`
  by the port `[P]`.
- **AOT state compatibility `[P]` (aligned with engine `[S]` semantics):** native blocks maintain
  `(script, pc, task, if_depth, loop_depth, gosub_depth, counters/limits)` at command boundaries (§2.1, §6).
  Port `LOOP` limit helpers (`canonical_loop_limit`/`loop_continues`) keep `−1` infinite, `0` skipping the
  body (loop body runs 0 times, `LOOPEND` pops immediately), and `≤ −2` running the body once consistent
  across interpreter/plan/native (matches engine `LOOP`/`LOOPEND` machine-code behaviour verified in Unicorn:
  `limit = -2` and `-3` run the body exactly once, `-1` loops indefinitely, `3` runs it 3 times, §6.1);
  `apply_if_break` restores loop depth snapshot; float→int uses `trunc_f64_to_i64` (§4.1, §15.3.1).

### 13.1 Emergency (camouflage) screen: verified script flow and port mapping [C, P]

- **Script flow `[C]`** (decoded directly from YSTB `(tag u8, u16 len, payload)` packets and instructions;
  `pc` and source lines verified. Array indices are **0-based** as proven by executing `tag 41` (`0x29`)
  index packets on declared 1D/2D arrays via `TagHarness` in Unicorn: `[10,20,30][0] = 10`, `[1] = 20`,
  and 2D `dims(2,3)` `[1..6]` at `(a=1,b=1)` = `5`, `(a=1,b=2)` = `6`; out-of-bounds index reports `107010`
  = `0x1a202`. Multi-dimension packets separate index expressions with `tag 44` (`0x2c`, no-op tag) and
  terminate with `tag 41` (`0x29`, payload `00`)):
  - **`es_scenario.yst` (`yst00018`) main scenario loop** (`LOOP -1` at pc195/L433):
    - **`pc215` / L534** condition: `((@1067 == 1 && _KEY_ESC == 1) || _WINDOW_EXEC_MIN == 1)`. Exact packets:
      exact window 0 bytes at `pc215` (`len = 45`, `off = 3253`) are 11 tags:
      `48 03 00 40 2b 04` (`tag 72` slot `0x042b` = **1067**), `42 01 00 01` (`i8 1`), `3d 00 00` (`tag 61` `==`),
      `48 03 00 40 ec 00` (`tag 72` slot `0x00ec` = **236**), `42 01 00 01` (`i8 1`), `3d 00 00` (`tag 61` `==`),
      `26 00 00` (`tag 38` `&&`), `48 03 00 40 60 00` (`tag 72` slot `0x0060` = **96**), `42 01 00 01` (`i8 1`),
      `3d 00 00` (`tag 61` `==`), `7c 00 00` (`tag 124` `||`).
      Packet sequence in order: `[var(1067), i8(1), tag61(==), var(236), i8(1), tag61(==), tag38(&&), var(96), i8(1),
      tag61(==), tag124(||)]`
      RPN evaluation (each binary operator pops top two stack values) yields
      **`(((v1067 == 1) && (_KEY_ESC == 1)) || (_WINDOW_EXEC_MIN == 1))`**.
      Here slot 236 is `_KEY_ESC` (`DECLS_0474[236]`) and slot 96 is `_WINDOW_EXEC_MIN` (`DECLS_0474[96]`)
      (index == slot mapping in `SysVarTable::id`). Slot 1067 is a
      `kind = 1` integer global in `ysv.ybn` (script-level ESC-permission flag). So the branch is entered
      on either **ESC press while script flag 1067 == 1** or **window minimize button event (`_WINDOW_EXEC_MIN == 1`)**.
      (String `"es.ESCALLOW"` occurs 0 times in compiled YSTB expression pools.)
    - Inside branch: `pc216`–`pc217` zero slot 96 (`_WINDOW_EXEC_MIN` reset to `0`). Then **`pc219` / L538**
      tests equality with `0` of `array_1140[115, 17]` — exact 6 packets: `tag 86` (`0x56`) var-ref payload
      `40 74 04` (slot `0x0474` = **1140**), `i8(115)` (`42 01 00 73` — payload byte `0x73` = 115), `tag 44`,
      `i8(17)` (`42 01 00 11` — payload byte `0x11` = 17), `tag 41` index (`29 01 00 00`), `i8(0)`, `tag 61` `==`.
      In `ysv.ybn` global **slot 1140** has `kind = 1, type = 1`, **`dims = (256, 128)`**, and **initial value
      `0` for all elements** (parsed from `YSVR` directly) — this is the script's GSD settings array in
      which index `(115, 17)` is the ESC/camouflage mode, default **`0`** (independently asserted by
      `emergency.rs` reading `VarRef(VarSpace::At, 0x0474)` at indices `[115, 17]` and expecting `0`).
    - **`mode == 0` path** (`pc219` then-branch through `pc226` / L544): calls `GOSUB "es.WindowMinimumTasktray"`
      (after optional `ES.AUTO.LOOP` handling on slots 1121/1120). Label `es.WindowMinimumTasktray` in `ysl.ybn`
      is **script 20 (`es_screenchange.yst`), `pc = 23` / L64**: builds task-tray menu (`MENU` `ID="MIN/"`,
      `MIN/BACK` code `1001` name `"元のサイズに戻す(&R)"`, `MIN/QUIT` code `1003` name `"閉じる(&C)"`), sets
      `TRAY E=1` with `ID="ICONCG"`, mutes `":/S0/"` volume to `0` (`pc34`), `SYSTEM BACKGROUNDEXEC=1`,
      exits fullscreen if active (`WINDOW FULLSCREEN=0`), and executes `WINDOW NO=0 MINIMIZE=1` (`pc41` / L100).
    - **Non-zero `mode` path** (`IFBLEND` / `ELSE` branch `pc227`–`pc235` / L551–L557): after the same optional
      `ES.AUTO.LOOP` calls, executes `GOSUB "es.WindowCamouflage"` at **`pc235` / L557** with **`PINT = array_1140[115,
      17]`** (`PINT` value packets are exactly the same `var(1140), i8(115), tag44, i8(17), tag41`
      sequence — passes the mode integer itself).
  - **`es.WindowCamouflage` body** (`ysl.ybn` label `es.WindowCamouflage` = **script 20 (`es_screenchange.yst`),
    `pc = 56` / L150**, ends at `RETURN` `pc112` / L280):
    - Reads its first `PINT` argument from `_PINT` array at **index `1`** (`tag 86` var-ref payload `40 32 00`
      = slot `0x0032` = **50** = `_PINT` in `DECLS_0474[50]`, `i8(1)`, `tag 41` index): `INT` stores result into
      local slot **`0x08d9` = 2265** (`pc67` / L169). Verified `_PINT[idx]` reads `ctx + 0xba0 + 88*g + 8*idx`
      (`0x442414`–`0x442436` with `ebp = edx` index set at `0x442041`), which matches GOSUB `PINT` store layout
      `+0xba0 + 88*D_new + 8*pos` for `pos = 1..10`. So `_PINT[1]` is the 1st `PINT` argument (the mode value).
      If local 2265 `> 3` (`IF @2265 > 3` at `pc68` / L170), it calls `GOSUB "es._rnd"` with `PINT = 1, PINT2 = 3`
      and copies result slot 54 (`_RINT` = `DECLS_0474[54]`) into 2265. Modes `1, 2, 3` therefore select dummy
      `1, 2, 3` and `mode > 3` picks a random integer in `1..3`.
    - Sets a script flag slot 1186 to `1`, pauses BGM `SOUND ID=":/S0/" PAUSE=1` (`pc58` / L156); queries window
      `NO=0` `FULLSCREEN` into slot 2260 and exits fullscreen if set (`pc59`–`pc62`); saves current window
      `CAPTION` into string slot (`pc64`).
    - Selects caption string from 2D string array referenced by `tag 86` var-ref payload `24 72 04` (scope byte
      `0x24`, slot `0x0472` = **1138**) at indices `[91][1]` by default (`pc72` / L172: `i8` byte `0x5b` = 91,
      tag 44, `i8` byte `1`, `tag 41`), `[91][2]` when mode `==2` (`pc74` / L173), `[91][3]` when mode `==3`
      (`pc77` / L174); applies with `WINDOW NO=0 CAPTION=<str>` (`pc86` / L180).
    - Creates and fills the two layers (all 5 / 4 `CG` args verified):
      - **`pc87` / L184:** `CG` `ID = "CAMOUFLAGE"` (`kw 0`), `X = 0` (`kw 3`), `Z = <var 1147> - 1` (`kw 5`,
        packet `40 7b 04` slot `0x047b` = 1147), `FILE = <var 2264>` (`kw 29`, `tag 72` payload `24 d8 08` →
        slot `0x08d8` = 2264). Slot 2264 is assigned the CP932 strings `"緊急回避用ダミー画像/dummy1"`
        (default, `pc79` / L176), `"緊急回避用ダミー画像/dummy2"` (mode `2`, `pc81` / L177), or
        `"緊急回避用ダミー画像/dummy3"` (mode `3`, `pc84` / L178).
      - **`pc88` / L187:** `CG` **5 args** `ID = "CAMOUFLAGE_BASE"`, `Z = <var 1147> - 2`, `SX = 1280`
        (`i16` `5702000005` → 1280), `SY = 768` (`5702000003` → 768), **`FILE = ""`** (`4d02002222` →
        empty string literal `""`).
      - **`pc89` / L188:** `CGACT` `ID = "CAMOUFLAGE_BASE"`, `RECTPAINT3 = 1`, `SET = 4278190080` (`0xFF000000`,
        fills BGRA `(0,0,0,255)` opaque black).
      Because `CAMOUFLAGE_BASE` passes `FILE=""` and `Z` and `SX`/`SY`, engine `CG` creates its canvas
      (§7.1) and `RECTPAINT3` paints it opaque black.
    - Loop (`LOOP -1` at pc90/L191): `WAIT[FRAME=1]`; at `pc92` / L194 checks `(_KEY_ESC == 1)` (`tag 72`
      `40 ec 00` slot 236) → **`LOOPBREAK`** at `pc93`. (Also checks `_WINDOW_EXEC_CLOSE` slot 97 / `@97` to
      open a `DIALOG` YESNO exit-confirmation dialog `"アプリケーションを終了します。宜しいですか？"` that calls
      `es.ERIS.END` if confirmed.) After loop break:
      `CGEND ID="CAMOUFLAGE"` (`pc103`), `CGEND ID="CAMOUFLAGE_BASE"` (`pc104`), restores fullscreen if it
      had been active (`WINDOW NO=0 FULLSCREEN=1` if slot 2260 set), unpauses `":/S0/"` `SOUND PAUSE=0`,
      restores the saved window `CAPTION`, clears flag slot 1186 back to `0`, and returns (`pc112`).

- **Port mapping `[P]` (all code locations and test names read directly from repository files):**
  - `crates/yu-host/src/emergency.rs`: `ESC_MODE_VAR = VarRef::new(VarSpace::At, 0x0474)` (slot `0x0474` =
    **1140**), `ESC_MODE_INDICES = [115, 17]`. `emergency_escape_mode(current)` returns `Some(1)` **only**
    for `Some(0)` and `None` otherwise (unit-tested in `crates/yu-host/tests/emergency.rs` for inputs
    `0, 1, 2, 3, 4, None`). `enable_emergency_escape(engine)` reads that variable and writes `1` via
    `Engine::write_variable` when current mode is `0`.
  - Input/startup wiring: `crates/yu-host/src/input.rs:233` maps internal button code `14` to
    `&["MOUSE_R", "KEY_ESC"]` (`14 => &["MOUSE_R", "KEY_ESC"]` exact source line in `button_names`).
    Note the SDL controller path: `SWITCH_CONTROLLER_MAPPING` maps physical `back` (`b11`) to SDL
    `Button::Back` (enum index `4`), and `pad_button_code(4)` (`crates/yu-host/src/input.rs`) returns `6`,
    which `button_names` maps to `&["KEY_ESC"]`; code `14` is reached by SDL `MouseButton::Right` (or
    SDL controller slot `5`/`Guide` if mapped, which `pad_button_code` does not map — so controller Minus
    normally arrives via code `6` `KEY_ESC`, while `14` also carries `KEY_ESC`). `crates/yu-host/src/run.rs:93`
    calls `enable_emergency_escape(&mut engine)` each loop iteration.
  - Effect: shipped default mode `0` would minimize the Switch window to a nonexistent taskbar tray, so port
    rewrites setting `(1140, [115, 17])` from `0` to `1`, making ESC follow the `es.WindowCamouflage` dummy
    screen branch instead. Since port maps mode `1` to dummy `1` (`"緊急回避用ダミー画像/dummy1"`), dummy
    artwork/behavior comes from game/script data rather than hardcoded Rust images.
  - Tests (files and function names verified present): unit assertions in `crates/yu-host/tests/emergency.rs`
    and ignored local-game-data integration test `minus_escape_toggles_the_emergency_screen` in
    `crates/yu-devtools/tests/normal_runtime_parity/emergency.rs` (marked `#[ignore = "requires local game data"]`),
    which asserts initial setting `0`, port switch to `1`, and that pressing `KEY_ESC` creates
    `LayerId(":/W0/CAMOUFLAGE")` and `LayerId(":/W0/CAMOUFLAGE_BASE")` and a second `KEY_ESC` removes both with
    `e.script_errors().is_empty()`.

---

## 14. Method and reproduction [S]

- **Tooling:** Ghidra 11.4.2 headless (`reverse/ghidra/` scripts `FuncList.java`, `DumpDecomp.java`,
  `MakeFuncs.java`, `Q.java` — see `reverse/ghidra/`), disassembly with `capstone` (use `skipdata=True` and
  exact instruction-start scanning from call/jump targets when scanning whole `.text`: plain linear
  disassembly without `skipdata` stops early on embedded data such as `0x45dbe1` and misses later instructions
  and `kw_table` references), `pefile` for PE/IAT layout, and Unicorn executing real machine code. Python
  dependencies in `reverse/scripts/requirements.txt`. `reverse/scripts/paths.py` resolves executables (CLI flags, `YURIS_SDK_EXE`/`YURIS_GAME_EXE`,
  `reverse/local.json`, default candidates with SHA-256 verification) and `reverse/.work/` paths.
    Verification discipline: use `python3 reverse/scripts/verify_doc_claims.py` or suite `--check` runs
  to verify values without writing files. Suites migrated to `evidence_io.py` write to `reverse/.work/results/`
  by default and touch `reverse/evidence/` only with `--write-evidence` (full guide:
  [`08-reproducing-and-verification.md`](08-reproducing-and-verification.md#175-running-and-updating-evidence-suites-safely)).
- **Schemas and containers (directly byte-parsed during audit; all walks hit exact EOF):**
  - Runtime engine schema loaded by both executables is `ysbin\ysc.ybn` (`YSCM` v474; path string `0x7e58a4`
    SDK and `0x7e98a4` game; schema loaders `0x4544ac` and `0x455d88` read `kw_end+1` as `flag` and `kw_end+2`
    as `kind` with `add edi, 3` step). Game `ysc.ybn` (extracted to `reverse/.work/extracted/ysbin/ysc.ybn`
    by `bootstrap.py` from `game/pac/bn.ypf`) parses via `crates/yu-format/src/script/yscm.rs` (`end+3`
    step, 104 commands ending at byte `8,431`, then **37 MSVC CRT `errno` strings** — e.g.
    `ファイルまたはディレクトリがありません。` (`ENOENT`), `引数リストが長すぎます。` (`E2BIG`), many entries `' '` placeholders, verified
    byte-identical to the 37 `errno` strings in `YSCD` and distinct from `yse.ybn` script error messages —
    plus one `0x100`-byte key table, ending at exact byte `9,476` = file length). SDK's install tree ships
    `システム/system/YSCom/YSCom.ycd` (`YSCD` v474, input to `YSCom.exe` converter, 4 metadata bytes
    `[b0, b1, flag, kind]` with `flag` at `kw_end+3` and `kind` at `kw_end+4` per converter loop `0x416af1`–`0x416b21`);
    `yu-ris.exe` does **not** read `YSCD` at runtime. Shared-keyword comparison: `flag` has **0**
    differences, `kind` differs only on `WINDOW.MINIMIZE` (`3` vs `4`); command slot shifts (`SYSTEMINFO` at
    77, `PRODUCT` at 99 on game) and keyword additions (`LINT2`, `COM_SYSTEMINFO`, `FILEPRIORITY*`) are in
    §3 and §3.2.
  - `YSVR` (`ysv.ybn`): `"YSVR"`, version `474` at `+4`, `count u16` at `+8` = **2,662**, records from `0x0a`,
    each `{kind u8, file_id u16, slot u16, type u8, ndims u8}` + `4*ndims` bytes dims + init (`type 1/2`:
    8 bytes, `type 3`: `u16 len + payload`, `type 0`: 0 extra bytes); exact walk ends at byte **37,647** = file size.
  - `YSLB` (`ysl.ybn`): `"YSLB"`, version `474`, `count u32` at `+8` = **3,222**, `0x400`-byte bucket index
    block, records from `0x40c` of layout `{u8 name_len, name bytes, u32 hash, u32 pc, u16 script_id, u8 base_if, u8 base_loop}`
    (`13 + name_len` bytes each, matching §2.3); exact walk ends at byte **`0x1765d` = 95,837** = file size.
  - `YSTL` (`yst_list.ybn`): `"YSTL"`, version `474`, `count u32` at `+8` = **594**, records `{u32 index, u32 name_len,
    name, tail}`
    with **20-byte `New20` tail** on game (`8 + name_len + 20` stride; SDK loader `0x454e08` uses `Old16`
    16-byte tail stride `8 + name_len + 16`); exact walk of game file ends at byte **58,438** = file size.
        `reverse/commands/YST-LIST-GAME.txt` is an unnumbered 594-line path list (matched by 0 lines in
    `load_yst_names()`'s numbered regex), and `YSC-GAME-0474.txt` maps labels `1..103` to game `ysc.ybn`
    indices `1..103` (`CDDA` at index `0` absent; see §3.3 for the exact dump-file format notes).
  - Error strings `yse.ybn` (`u32 code` + NUL-terminated cp932 string records): all decimal error codes in
    §3–§15 cross-checked against this file (e.g. `0x18a88 = 101000`, `0x18a92 = 101010`, `0x18a9c = 101020`,
    `0x18aa6 = 101030`, `0x18b5a = 101210`, `0x18b64 = 101220`, `0x1a202 = 107010`, `0x1a5ea = 108010`,
    `0x1a658 = 108120`, `0x1a694 = 108180`, `0xdbbaa = 900010`, `0xdbbbe = 900030`, `0xdbbd2 = 900050`,
    `0xdbbe6 = 900070`, `0xdbfb0 = 901040`).
  - Port uses game `ysc.ybn` (`YscmTable`) and fixed 0474 sysvar ABI `crates/yu-model/src/sysvar_abi.rs`
    (`DECLS_0474` index = variable `slot`, e.g. index/slot 50 `_PINT`, 54 `_RINT`, 96 `_WINDOW_EXEC_MIN`,
    97 `_WINDOW_EXEC_CLOSE`, 236 `_KEY_ESC`) `[P]`. It never loads `YSCom.ycd` at runtime.
- **Character case-conversion tables (verified byte-for-byte in both PEs `[S]` and Rust source `[P]`):**
  - **`ASCII_FULL` (95 `u16` LE values, 190 bytes, `0x8140, 0x8149, ...`)**: located at **`0x597050` (SDK)** and
    **`0x598050` (game)** — both confirmed by exact byte-pattern search in the memory-mapped images (note SDK and game
    `ASCII_FULL` addresses are identical offset `+0x1000` apart). Matches `ASCII_FULL` in
    `crates/yu-vm/src/case_tables.rs`
    in both builds.
  - **`WIDE_TO_NARROW` (126 entries of 4-byte struct `{src u8, span u8, dst u16 LE}`)**: immediately following
    `ASCII_FULL` at **`0x597110` (SDK)** and **`0x598110` (game)** (504 bytes, ending `0x597308` SDK /
    `0x598308` game). All **126** `(src, span, dst)` triples match the binary structs with **0 mismatches** in
    both PEs and equal `WIDE_TO_NARROW` in `crates/yu-vm/src/case_tables/wide.rs` (`span` is the table's
    range-span field used by `zentohan` grouping `(code ^ dst) & 0xff00 == 0 && code > dst && code - dst < span`).
    - The 126th and final `WIDE_TO_NARROW` entries (`0x5972e8` onward) already cover half-width kana
    `src` `0xA1`–`0xDF` (`dst` `0x8142`, `0x8175`, `0x8176`, `0x8141`, `0x8145`, `0x815B`, `0x814A`,
    `0x814B` etc., `span = 1`); `WIDE_TO_NARROW` ends at `0x597308` SDK / `0x598308` game. The following
    4-byte-aligned words at `0x597308` (`{u16 0, u16 0}`) and subsequent tables are not part of
    `WIDE_TO_NARROW` (its 126-entry extent and `{src u8, span u8, dst u16}` layout are verified by code
    at `0x461626`–`0x4616ca` and by exact equality with Rust's `WIDE_TO_NARROW` — §14). The `0xDC` → `0x838F` rule in Rust
    `crates/yu-vm/src/case_tables.rs:60` is **not** present in machine code as an immediate comparison (full
    `.text` scan found no `0x838F` immediate in code — it exists in data/table context); treat it as a
    port/source-level special case verified in Rust tests rather than a cited machine-code instruction.
    - **Keyboard input:** address `0x5720f5` is ASCII string data (`"ea\0south africa..."`, part of a
    language/country string table), **not** a keyboard virtual-key table (`[S]` raw bytes). Real keyboard
    state polling uses `GetKeyboardState` (`IAT slot 0x56d398` SDK / `0x5703a0` game):
    `0x403f1b` `push 0x660f40; call dword ptr [0x56d398]` reads into buffer **`0x660f40`**, and `SetKeyboardState`
    (`IAT 0x56d39c` SDK / `0x5703a4` game) is called with **`0x660e40`** at `0x403f06`/`0x403f0b` (two 0x400-byte
    cleared buffers at `0x660e40` and `0x660f40`, first cleared via `0x403ef8` `push 0x660f40` with `0x400`
    bytes at `0x403ef3`). Windows virtual-key codes index into the `GetKeyboardState` 256-byte state arrays;
    script-visible `KEY_*` variables live at `DECLS_0474` slots (e.g. `_KEY_ESC` at slot 236, verified).
- **x87 rule:** create every Unicorn CPU via `common.new_uc()` which installs control word **`0x027F`** before
  engine code runs (§15.7); Unicorn's reset control word `0x0000` is a harness artifact.
- **Running suites:** bootstrap first (`python3 reverse/scripts/bootstrap.py`), then run migrated suites with
  `--check` for read-only comparison against `reverse/evidence/` (`run_flow_vectors.py`, `run_flow_sequences.py`,
  `run_p3_eval_tags.py`, `run_p3_decoder_table.py`, `run_p0_arg_ranges.py`, `run_p2_remaining_commands.py`,
  `run_let_vectors.py` — 7 suites). Read-only scripts `run_scriptpos_ctx_replay.py` and `run_mm3_initial_replay.py`
  never write `reverse/evidence/`. Unmigrated older suites still write to `reverse/evidence/` on invocation; list
  in [`08-reproducing-and-verification.md`](08-reproducing-and-verification.md#175-running-and-updating-evidence-suites-safely).
- **Rust consumers:** integration tests under `crates/*/tests/` (use `cargo test -p <crate> --tests` or
  `--test <target>`, not `--lib`) read evidence through `yu-test-support` (`evidence!`, `repo_str!`,
  `repo_bytes!`). VM harness readers in `reverse/scripts/` include `uc_ystb.py`, `uc_ysv.py`, `uc_ysl.py`
  (all three files confirmed present in `reverse/scripts/`).
- **Guards:** `reverse/scripts/verify_doc_claims.py` (doc ↔ evidence/schema/PE cross-check with `--fast`,
  `--with-binaries`, and `--with-unicorn` modes, see [`08-reproducing-and-verification.md`](08-reproducing-and-verification.md#174-verifying-the-documentation-against-the-engine)),
  `reverse/scripts/check_doc_refs.py` (validates documentation file references, Rust/Python symbol
  references, code addresses, and `--strict-paths` for repository-relative `.rs` paths and `crate::`
  symbols), `check_game_addresses.py` (harness addresses vs generated maps), `check_evidence_links.py`
  (evidence consumer and hand-copied expectation audit), and `cd reverse && shasum -a 256 -c SHA256SUMS`.
