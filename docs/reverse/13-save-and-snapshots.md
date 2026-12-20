# SAVE, LOAD, and Snapshot Contracts (Volume 13)

Engine `.sd` `SAVE`/`LOAD` (variables, thumbnails, single layer images), variable array serialization, and the
port-owned full-game snapshot contract.

← Previous: [12 — Rendering & Compositor](12-rendering-and-compositor.md)  
[Index](../RE-EUPHORIA.md) · Next: [14 — Corpus & SDK Manual](14-corpus-and-sdk-manual.md) →

## Contents

- [§9 SAVE and thumbnails](#9-save-and-thumbnails-s-u-c-p)
- [§9.1 LOAD restores one variable or one layer image](#91-load-restores-one-variable-or-one-layer-image-s-u-c)
- [§9.2 Port-owned full-game snapshot contract](#92-port-owned-full-game-snapshot-contract-p)

## 9. SAVE and thumbnails [S, U, C, P]

Snapshot scope distinction: `SAVE`/`LOAD` persist variables or one layer image to `.sd`; port-owned full-game
snapshots (§9.2) are separate, and the single-task `SCRIPTPOS` snapshot restores control-flow state only — see
[`§15.6.2`](19-scriptpos-serializer.md#1562-scriptpos-ctx-serializer-pair-taskinfo-write-task-read-and-exact-gosub-depth-bounds-s-u-c).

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

← Previous: [12 — Rendering & Compositor](12-rendering-and-compositor.md)  
[Index](../RE-EUPHORIA.md) · Next: [14 — Corpus & SDK Manual](14-corpus-and-sdk-manual.md) →
