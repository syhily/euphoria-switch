# CGACT Font, Pixel Queries, and Pixel Filters (Volume 11)

`CGACT[TEXT]` and `FONT` glyph slots and cache invalidation, `CGINFO` pixel queries (`COLOR`/`TRIM`), and
sub-region pixel filters (`MONO`/`MOSAIC`/`BLUR`/`RASTER`/flips).

← Previous: [10 — Scaling & Rotation](10-cgact-scaling-and-rotation.md)  
[Index](../RE-EUPHORIA.md) · Next: [12 — Rendering & Compositor](12-rendering-and-compositor.md) →

## Contents

- [§7.10 CGACT[TEXT] and FONT](#710-cgacttext-and-font-s-u-c)
- [§7.10.1 FONT slots, glyph metrics, and cache invalidation](#7101-font-slots-glyph-metrics-and-cache-invalidation-s-u-c)
- [§7.10.2 CGINFO pixel queries (COLOR and TRIM)](#7102-cginfo-pixel-queries-color-and-trim-s-u)
- [§7.11 Other CGACT pixel filters and sub-region rules (MONO, MOSAIC, TRIM, BLUR, RASTER, flips)](#711-other-cgact-pixel-filters-and-sub-region-rules-mono-mosaic-trim-blur-raster-flips-s-u-p)

## Font, pixel queries, and filters (part of §7)

### 7.10 `CGACT[TEXT]` and `FONT` [S, U, C]

- **`BNO` (kw 56):** sets current font slot global `[0x5b353c]` (game `[0x5b453c]`) via `0x403660`
  (called at `0x429ac6` before TEXT loop). Does not select a different blitter — all 8 slots use the
  GDI/DIB path described in this section (`0x43d4c8` / game `0x43e1a4`). **No pre-baked `fnt_s*` bitmap atlas**
  is used by this path (glyphs are rasterized through GDI `TextOutA`). All **9** corpus `BNO` sites
  (`es_sprite.yst` L847–L1168, `[C]` direct YSTB scan) use `BNO=1, TEXT=1` (`strict-review-summary.json`
  `target_values.BNO` = `{"1": 9}`). Ink and background colours come from the font slot's colour fields
  configured by `FONT`, not from `CGACT[TEXT]`'s `SET` keyword.
- **`TEXT` blit and `DRAWMODE`:**
  - Per-character path in `CGACT` `TEXT` branch calls `0x405554` (SDK; `call 0x405554` at `0x428a1e`, SDK
    instruction start `0x405554` verified) / game twin `0x405604` (`call 0x405604` at `0x428473`, game
    instruction start `0x405604` verified) → GDI rasterization `0x43d4c8` (`0x43e1a4` game) `TextOutA` into
    per-slot `size×size` 1-bpp DIB → blitters `0x405d88` (SDK; instruction start verified) / `0x4060d0`
    (game; instruction start verified) and `0x4078f0` (instruction start in both PEs) write tinted pixels
    into layer buffer at `(x, y)`. Text becomes plain surface pixels
    (later image ops overwrite it; `COPY`/`COPY2` copy it).
  - DIB cleared to `0xFF`, black `TextOutA`: **DIB bit `0` = glyph ink**, **DIB bit `1` = non-ink
    background** (`run_bno_vectors.py`, `bno_command_vectors.json`, both builds `bno_command_vectors_game.json`):
    - **`DRAWMODE = 0` (default, initialized at `0x45c1cb` by `mov byte ptr [edi + 0x5b35f8], dl` with `edx`
      zeroed at `0x45c1c9` — instruction start `0x45c1cb` verified in SDK `insn_starts`; game twin store to
      `0x5b45f8` at `0x45e1ec` also verified): writes the whole cell** — `ink_pixel` `[0, [3,2,1,255]]`, `non_ink_pixel`
      `[1, [0,0,0,255]]`, `changed_count = 64` on 8×8 (64 pixels changed),
      one raster call and one blit call. Bit `0` receives ink/foreground colour and bit `1` receives
      background colour, both alpha 255, no source-over.
    - **`DRAWMODE = 1`:** writes only ink pixels (`changed_pixels = [[0, [3,2,1,255]]]`), leaving non-ink
      destination pixels untouched. Neither mode does source-over blending.
- **Coordinates, passes, and bounds:**
  - `TEXT` is outside the 12 raw-region keywords, so `X=-1` clamps to `0` (`negative_x_clamped_to_zero`
    → ink at `x=0`). Two 1-byte glyphs at requested width 16 advance 8, placing ink at `x=0` and `x=8`
    (`two_glyph_advance`).
  - `SET=1` on `CGACT[TEXT]` draws 9 blit passes (8 directional outline offsets plus centred fill) in
    recorded order (`outline.coordinates` in `bno_command_vectors.json`): `(1,−1), (1,0), (1,1), (0,−1), (0,0), (0,1),
    (−1,−1), (−1,0), (−1,1)` — outer loop `dx = +1, 0, −1`, inner loop `dy = −1, 0, +1`
    (`4294967295` in the JSON dump is unsigned `−1`). Fill `(0,0)` is the **5th pass**, followed by
    `(0,+1), (−1,−1), (−1,0), (−1,+1)`. Port `TextDraw::composite_offsets` (`crates/yu-gfx/src/text.rs:130`)
    follows this order.
  - Whole-cell bounds: blitter `0x405d88` (`0x4060d0` game) rejects a cell when `x + size − 1 > w − 1` (or
    y) — **no partial right/bottom edge write** (`right_edge_rejects_whole_cell`: `unchanged=true` even
    though raster and blit entry were reached). Port `ImageGlyph::paint`
    (`crates/yu-gfx/src/surface/glyph.rs:65`, checks `end_x > w || end_y > h` before painting) and
    `GlyphImage::draw_onto` (`crates/yu-font/src/image.rs:109`) check right/bottom endpoints.

#### 7.10.1 `FONT` slots, glyph metrics, and cache invalidation [S, U, C]

There are **8 font slots** (`0x403788` / game `0x40382c` init loop). `FONT` (`0x43c830` / game `0x43d50c`)
selects slot via `BNO` and installed GDI face via `NO`/`NAME` (`0x403670`/`0x4036fc`) and fills LOGFONT/
style fields. Character mapping is OS CP932 font mapping — **no pre-baked bitmap atlas exists**. Port's
proportional/bitmap font stack and any port-side cache are port-owned contracts with their own metrics.

**`FONT ROTATION` is a per-glyph switch, not an angle** `[S]` (game build, Capstone): the handler clamps
kw 7 `ROTATION` to `0..8` (`0x43d8a8`–`0x43d8b4`) and stores it as a byte at `[slot + 0x5b45e8]` (SDK
`0x5b35e8`). The font-object builder (`0x43e4f5`) writes only `lfHeight`, `lfWidth = 0`, `lfWeight`
(`0x190`/`0x2bc`) and `lfFaceName` into the slot `LOGFONTA` (`[slot*4 + 0x7e4738]`); `lfEscapement` and
`lfOrientation` are never written, so GDI itself never rotates a glyph. The sole consumer is the
`CGACT[TEXT]` per-character loop (`0x4283fd`), which passes the slot byte to `0x405604`; there
`cmp rotation, 1 / je 0x405b8a` (`0x405641`): value `1` routes every pass (fill `0x40605b`, outline
`0x405cdd`, fixed outline `0x405ba3`) through blitter `0x4060d0` instead of the ordinary blitter
`0x407c3c`, while `0` and `2..8` take the ordinary path. `0x4060d0` resamples the `size×size` DIB with four
row-direction taps and the x87 constants `0.0/1.0/0.5/2.0` (`0x5722b0`–`0x5722c8`, never written); whether
its loop order transposes the cell was not established statically, so the exact official placement of a
`ROTATION=1` glyph is an open `[U]` item. The corpus only reaches this path from the game's vertical-text
routine `es.TX.OUTPUT.ONE.W`, which sets `ROTATION=1` for its hard-coded punctuation list `[C]`. Port:
`yu_font::style::Rotation::from_script` maps `1` to `QuarterClockwise` and `0`, `2..8` to `None`; for the
localization a `vertical` text style substitutes the font's Unicode vertical presentation forms
(U+FE10–U+FE48) for every mark that has one and only falls back to the quarter turn otherwise.

`font_slot_vectors.json` (`run_font_slots.py`, **9/9 cases identical on game** in `font_slot_vectors_game_diff.json`):

- `FONT[BNO=n COLOR COLOR2]` (corpus set) returns `0` with no GDI call.
- `BNO` with an enumerated face `NO` the font list does not hold reports error `0x45cb10` code `101010`
  (`NO=0` with `BNO, SX, SY, BOLD, ANTIALIASING, COLOR, COLOR2`) or `101240` (`NO=2` alone).
- `TEXT[OUTPUTMODE=n]` returns `0` without error; `CG[ID MIPMAP TEX]` returns `0` without error (stored
  D3D texture settings have no soft-renderer effect).

Each slot owns LOGFONT, HFONT, compatible HDC, and one `size×size` 1-bpp DIB (`0x43d819` / `0x43e4f5`).
Per character `0x43d4c8` (`0x43e1a4`):

1. Ensures GDI objects match face/height/cell/bold.
2. Clears DIB to `0xFF`, selects font/bitmap, sets black text on white DIB, calls `TextOutA(0,0)` with byte
   length `char_width_table[first_byte] + 1` (1 or 2 CP932 bytes).
3. Scans zero bits as ink when face is proportional, stores cell width/height into `0x7e0848[slot]` /
   `0x7e0868[slot]` (`0x7e47fc` / `0x7e481c` game) and returns metrics.

Proportional flag from `LOGFONTA.lfPitchAndFamily & 3` (`0x403621–0x403640`): `FIXED_PITCH` → 0,
`DEFAULT`/`VARIABLE_PITCH` → 1.

- Fixed-pitch: `advance = requested_width / (3 − encoded_char_len)` (`requested_width/2` for 1-byte,
  `requested_width` for 2-byte), `cell_height = requested_height`.
- Proportional: scans DIB ink bounds and uses `min(requested_width, ink_metric_x/4 + 4)` and
  `min(requested_height, ink_metric_y/4 + 4)` (`0x43d63c`–`0x43d6a5`, integer division). `TextOutA` starts
  at `(0,0)`; line pitch comes from text context metric arrays.

Controlled-DIB metric results (`requested_width=16, requested_height=20`):

| Controlled input | `(advance, cell height)` |
| --- | --- |
| Fixed-pitch, 1-byte char | `(8, 20)` |
| Fixed-pitch, 2-byte char | `(16, 20)` |
| Proportional ink pattern | `(6, 8)` |
| Proportional blank space cell | `(4, 4)` |

GDI object cache vs rasterization (real `0x43d819` and `0x43d4c8` executed with stubs):

- `0x43d819` caches GDI objects per slot by glyph-pointer/face params, requested sizes, bold, and face
  index. Identical second call returns `0` with **no WinAPI calls**; changing `BOLD` calls `DeleteObject`/
  `DeleteDC` and recreates first.
- **Every glyph metric call still clears DIB and runs `TextOutA` again** even on object-cache hit: writing
  the same character address twice produces **two rasterizations**, so string edits at the same buffer
  address never read stale bitmaps. (Port's glyph cache is separately keyed by character and every
  rasterizing style field — `font_changes_and_character_edits_never_reuse_a_glyph` in `yu-font` tests.)
- Space, missing glyphs, and half/full-width substitution have no special engine branch — GDI maps them
  and the same metric branch consumes result. Port tests its own space/missing-glyph policy as a port
  contract.
- Colour/gradation/outline/alpha are applied at blit (`0x405554` selects pass count, `0x405d88`/`0x4078f0`
  colour & whole-cell bounds), so `FONT` colour changes affect next glyph write without touching existing
  pixels. `PageClear` and image ops have their separate semantics (§5, §7.7).

---

#### 7.10.2 `CGINFO` pixel queries (`COLOR` and `TRIM`) [S, U]

Handler `0x437600` (SDK) / `0x437114` (game); both call the decoder with `eax = 4` first (`0x43760c` SDK).
Keyword positions: `COLOR` is kw 17 (`flag = 0, kind = 3` `0..1`) and `TRIM` is kw 18 (`flag = 0, kind = 7`
`0..4`) in both schemas, whereas `LET`/`SET`/`SET2` are `20/21/22` on SDK's schema layout and `21/22/23` in
game `ysc.ybn` (§8.5). The `kw_table` byte test for `COLOR` (`0x437af8` reads `0x660cb1` = `0x660ca0+17` on
SDK) and `TRIM` (`0x437b07` reads `0x660cb2` = `0x660ca0+18`) tests **whether the keyword was supplied**
(`kw_table[kw] != 0`), not the keyword's numeric value. Decoder `kind` still constrains values in the real
pipeline: `TRIM` values `-1` and `5` fail decoder `kind = 7` and return `-1` with error `101000` (`0x18a88`),
`0` and `4` pass (`[U]` verified by direct runs of decoder `0x41ff31` with `kind[18] = 7`).

**`CGINFO[COLOR]`** (`0x437efb`–`0x437f76` SDK) `[S, U]`:

- Query coordinates are read from **`SET` and `SET2`** (`kw_table[21]` / `kw_table[22]` on SDK at
  `0x4377a5`–`0x4377d0`; on game `SET`/`SET2` sit at kw `22`/`23`). Supplying `X`/`Y` without `SET`/`SET2`
  does not set these query coordinates.
- Checks `0 <= x < w` and `0 <= y < h` against the layer's own pixel buffer width `+0x70` and height `+0x74`
  (`0x437f0b`–`0x437f31`, signed `jl`/`jge` — no layer X/Y offset subtraction and no parent-canvas scaling).
  Out-of-bounds (negative or `>= w`/`h`) writes i64 **`-1`** to `LET` and returns handler status `0`.
- In bounds reads `img->pixels + 4*(y*w + x)` and packs `byte0 | (byte1 << 8) | (byte2 << 16)` — for BGRA
  pixels that is **`B | (G << 8) | (R << 16)`**, ignoring alpha byte `+3` (`0x437f42`–`0x437f76`).
- Corroborated by `render_residual_vectors.json` `r6_cginfo_color` (2×2 layer at world `(10,20)`: `(0,0)` →
  `3351057`, `(1,0)` → `6706500`, alpha-0 pixel `(0,1)` → `8421504` (the packed `(128,128,128,0)` value,
  `128 + 128*256 + 128*65536`), `(1,1)` → `13417386`; queries `(-1,0)`, `(0,-1)`, `(2,0)`, `(0,2)`, `(10,20)`
  all write `-1`. In `render_residual_vectors_game_diff.json` group `r6_cginfo_color` has 0 differing leaves —
  the only 2 differing leaves in that file are `r6_save_thumbnail.euphoria_112x84.compressed_len` and
  `r6_save_thumbnail.euphoria_112x84.total_slot_bytes` (§9).
- Also verified directly in Unicorn on **both** SDK `0x437600` and game `0x437114`: on a 4×4 layer at world
  `(100,200)` with pixel `(x,y)` bytes `(10x, 20y, 1, 255)`, `COLOR` with `SET=1, SET2=2` (`21, 22` on SDK;
  `22, 23` on game) returns `0x1280a` (`byte0 = 10` | `(40 << 8)` | `(1 << 16)` = `10 + 10240 + 65536 = 75786`,
  confirming `byte0` is the low byte of the packed integer), and `SET=-1, SET2=0` returns `-1`.

**`CGINFO[TRIM]`** (`0x437b16`–`0x437c05` and `0x437e72`–`0x437ec1` SDK) `[S, U]`:

- Scans all `w × h` pixels of `img->pixels` and tests **alpha byte `+3 != 0`** (`movzx edi, byte ptr [...+3]`
  at `0x437ba1`, `test edi, edi; je skip` — `alpha = 1` counts). Computes the non-empty alpha bounding box
  `(xmin, xmax, ymin, ymax)` in layer-local coordinates (all initialised to `-1` if no pixel has `alpha != 0`,
  see `0x437b36`–`0x437b45` and `0x437ee1`–`0x437ef4`).
- Writes **one** value (not four) to `LET` via the numeric variable store `0x44d3c8` (called at `0x437c2d`)
  and returns `0`. Selection by `SET` (`[esp+0x38]` low dword and `[esp+0x34]` high dword checked as zero
  64-bit integer at `0x437e82`–`0x437ebc`):
  - `SET == 1` → **`ymin`**
  - `SET == 2` → **`ymax`**
  - `SET == 3` → **`xmin`**
  - `SET == 4` → **`xmax`**
  - Any other `SET` (`<= 0`, `>= 5`, or high dword nonzero, e.g. omitted `SET` = `0`): writes `0`.
  If no pixel has nonzero alpha, the bounding values are all `-1` and the `SET` selection above is applied
  to those `-1`s — **except** the `SET` selector itself still selects among them: `SET=1..4` yields `-1`
  (verified directly; the all-`-1` locals are moved into `esi`/`edx`/`[esp+0x40]` in `0x437ee1`–`0x437ef9`
  and selected by the same code — confirmed by Unicorn `empty TRIM` probes below).

  Verified in Unicorn on **both** SDK `0x437600` and game `0x437114` (passing `TRIM=1`, with lvalue target
  bound to a declared variable slot):
  - Layer 8×8 with non-empty alpha pixels at `(x=3, y=2)` (alpha `50`) and `(x=5, y=7)` (alpha `200`), so
    `xmin=3, xmax=5, ymin=2, ymax=7`: `SET=1 → 2 (ymin)`, `SET=2 → 7 (ymax)`, `SET=3 → 3 (xmin)`,
    `SET=4 → 5 (xmax)` — identical results on SDK and game (`TRIM=0` as keyword value also triggers the scan
    and gives the same results because `TRIM`'s value is not read).
  - Layer with all-zero alpha (`2×2` or `4×4`): `SET=1/2/3/4` all return `-1` on both builds.
  - In `p0_cginfo_vectors.json` (`trim` group, keys `trim_0`..`trim_5`), those bare `TRIM=n` probe vectors
    record `vals: [0]` because the harness passed no `SET` (`SET` value defaults to `0` → selector falls
    through to `0`) and its `LET` argument was not bound to a declared variable; `p0_cginfo_vectors_game_diff.json`
    reports `trim` (and `basic_queries`, `onmouse`) `identical: true` on game (`[U]`).

For `CGINFO[ONMOUSE*]` hit testing and `CGINFO` window-table addresses, see §8.5.

### 7.11 Other `CGACT` pixel filters and sub-region rules (`MONO`, `MOSAIC`, `TRIM`, `BLUR`, `RASTER`, flips) [S, U, P]

Evidence: `cgact_subregion_survey.json` and `cgact_subregion_survey_game.json`
(`run_cgact_subregion_survey.py [--game] [--check] [--write-evidence]`) run **23** filter keywords × full/sub
`(1,1,2,2)` region × with/without `ID2` = **92** cases per build on source `5×4` (`B` initially `4×4` filled
with BGRA `[9,19,29,39]` when `ID2` is given), each executed **twice** with `malloc` fill `0x00` and `0xAB` to
distinguish deterministic pixel bytes from uninitialised/out-of-bounds memory: each case stores a per-byte
`pixel_mask` (`1` where the two `malloc` fills produce identical bytes, `0` otherwise). Per build there are
**86** accepted (`ret = 0`) cases and **6** rejected cases (`MOSAIC.sub.id2_0`, `MOSAIC.sub.id2_1`, and
`MERGE`/`MERGE2` without `ID2`), all with unchanged layer pixels on rejection
(`all_rejected_layers_untouched: true`). Accepted `cases` maps and `unchanged_layers` are **identical**
between SDK and game; only the `errors` representation differs (SDK stores `"0x18ba3"` strings via a logger
hook while game stores decimal numbers from `c.errors`). Without `--check` and without `--write-evidence`,
`run_cgact_subregion_survey.py` emits text to `.work/results/` via `emit_text` (`--check` compares the
recorded file under `reverse/evidence/`).

Additional evidence: `cgact_full_filter_vectors.json` and `cgact_full_filter_vectors_game.json`
(`run_cgact_full_filter_vectors.py [--game] [--check]`) execute **744** cases per build across 24 keywords
over 4 sizes `(w,h) ∈ {(7,5), (4,6), (8,4), (6,7)}`, `f7e ∈ {0,1}` (source alpha `((x*53 + y*37) & 255)` when
`f7e=1` else `255`), and multiple `SET`/`SET2` values with `ID2` present/absent (initial `B` is `(w+1)×h` filled
with `[9,19,29,39]`, initial `B` `flag7e` = 0): **736 accepted + 8 rejected**, with
`harness_unmapped_fault_cases` empty on both builds. The recording script writes `img + FLAG` using the
build-specific `FLAG` offset (`0x7e` SDK, game `GameCGAct.FLAG`) and sets SDK string-table pointers
`0x7E04E0`/`0x7E04E4` to a mapped scratch buffer so rejection paths never dereference null
(`run_cgact_full_filter_vectors.py` `get_instance` / `run_once`). Without `--check`, it writes to
`reverse/evidence/` (or pass `--check` for read-only verification). Accepted pixels, `pixel_mask`, and
`out_flag7e` for all **736** accepted cases are **byte-for-byte identical** between SDK and game (asserted by
`cgact_full_filter_vectors_accepted_pixels_identical_between_builds`).

Early `p0_tone_kernel_vectors*.json` entries `subregion_x0_1_set128`/`subregion_x0_1` invoked kernels directly
with a hand-built stack frame; `run_cgact_subregion_survey.py` and `run_cgact_full_filter_vectors.py` go
through the full `0x426fd4` command handler, so their recorded shapes, target-layer writes, and `flag7e`
include the complete command-level behaviour.

**Common region, `ID2`, and `flag7e` rules `[U, P]`** (`apply_cgact_filter_rgba` and `cgact_filter_bake.rs`):

- Coordinates `X/Y/X2/Y2` clamp to `[0, W-1]`/`[0, H-1]` (default `0` for `X/Y` and `W-1`/`H-1` for `X2/Y2`),
  inclusive. Whole-layer mode is used when the **unclamped** requested box covers the whole layer; otherwise
  `SAIDO`, `AKARUSA`, `REVERSE`, `MEIDO`, `SEPIA`, `HORIZONTAL`, `VERTICAL`, `RASTER*`, `MOSAIC`, and `BLUR*`
  write a **compact `ow×oh` result** (`ow = x1-x0+1`, `oh = y1-y0+1`) containing the filtered sub-region
  (they do **not** leave region-exterior pixels in place). Explicit full-coverage region `X=0,Y=0,X2=W-1,Y2=H-1`
  produces the same full-layer output as omitting the region.
- With `ID2` given (different layer): source layer `A` and its pixels and `flag7e` remain **unchanged**; result
  pixels go into `B`, and `B`'s dimensions become the output dimensions (compact `ow×oh` for sub-region
  filters, full `W×H` for full-layer filters, `W×H` kept for `MONO`/`RECTPAINT*`).
- `flag7e` (`alpha_aware` on port layers): non-paint filters copy **source `flag7e`** to `B` when `ID2` is
  present (and leave it unchanged in place). `RECTPAINT*` and `RESIZE` follow §7.7 / §7.9.1;
  `MERGE`/`MERGE2` set target `flag7e = 1` (§7.5). Per-pixel alpha byte `p[3]` below is separate from layer
  `flag7e`.

**Exact per-filter pixel formulas `[U, P]`** (BGRA memory byte indices `0=B, 1=G, 2=R, 3=A`; port
`apply_cgact_filter_rgba` takes RGBA slices and computes the equivalent RGB-mapped output with identical
channel weights):

- **`MONO`** (op `0x11`, runs with no allocation for in-place): first **copies the whole source buffer** into
  the destination (hence with `ID2` output is `W×H` including source pixels outside the region), then for
  each pixel inside `[X0..=X1] × [Y0..=Y1]` computes `v = 255` if `R+G+B >= 3*SET` else `0` and writes
  `(v, v, v, src_alpha)` (alpha kept from source pixel; `SET` in `0..=256`). Output `W×H`. Earlier port code
  used luma thresholding; corrected and verified 0 mismatch on all deterministic `MONO` bytes.
- **`MOSAIC`** (kernel `0x42f238`, block size `s = max(SET, 1)`; rejects region with `0x18ba3` so accepted
  calls have `ow=W`, `oh=H`): 1-D blocks along an axis of length `n` are **centre-aligned** via
  `mosaic_axis_blocks(n, s)`: compute `ys = n >> 1`, repeatedly subtract `s` while `ys >= s` (i.e.
  `ys = (n >> 1) % s`); if `ys > 0` emit block `(0, min(ys, n))`, then starting at `cur = ys` emit
  `(cur, min(cur+s, n))` stepping `cur += s` until `cur >= n`. Examples: `n=4, s=4` → `[(0,2), (2,4)]`
  (`ys = 2 % 4 = 2`), `n=5, s=2` → `[(0,2), (2,4), (4,5)]`, `n=7, s=3` → `[(0,3), (3,6), (6,7)]`. Each block
  writes the **RGB block mean** `floor(sum / count)` for all pixels in the block and **keeps each source
  pixel's own alpha**. Verified 0 mismatch on all deterministic `MOSAIC` bytes in both evidence files.
- **`SAIDO`** (`0x42fce8` / `0x42f7b8`), **`AKARUSA`** (`0x42bdd8` / `0x42b8a8`), **`REVERSE`** (`0x42fc00` /
  `0x42f6d0`), **`MEIDO`** (`0x42ef58` / `0x42ea28`), **`SEPIA`**: colour formula for `MEIDO` is per-channel
  `meido_channel(c, target)` with `target = (SET>>16)&0xFF` for R, `(SET>>8)&0xFF` for G, `SET&0xFF` for B, and
  for `SEPIA` is `base = (117*B + 601*G + 306*R) << 10`, `B_out = clamp(trunc_div(base - 0x2c33311, 2^20))`,
  `G_out = clamp(trunc_div(base - 0x46361, 2^20))`, `R_out = clamp(trunc_div(base + 0x11e1400, 2^20))`
  (`0x11e1400 = 18,748,416`, exact constant also in `soft/imagefilters/merge.rs` and `transform.wgsl` mode 7).
  `SAIDO`, `AKARUSA`, and `REVERSE` alpha on **sub-region** comes from source **`(ox, y0+oy)`** (column `ox`
  without adding `x0`); `MEIDO` and `SEPIA` sub-region alpha comes from the colour source pixel
  `(x0+ox, y0+oy)` (alpha = `p[3]` of the colour sample).
- **`HORIZONTAL`** (kw 41, `SET` `0..=1` ignored after validation): full-region source `(W-1-ox, oy)`;
  sub-region source colour **and alpha** at `(W-1-x0-ox, y0+oy)` (horizontal flip within the compact
  `ow×oh` window: for `W=6, reg=(2,1,4,3)` output columns `ox=0..2` read source x `3,2,1`).
- **`VERTICAL`** (kw 40): full-region source `(ox, H-1-oy)`; sub-region source colour **and alpha** at
  `(x0+ox, y1-y0-oy)` (vertical flip within the window: for `y0=1, y1=3` output rows `oy=0..2` read source
  y `2,1,0` at source x `x0+ox`). Port takes `p[3]` from the colour sample `(sx, sy)` for both flips, which
  matches Unicorn on both `(x, y)` coordinate probes and alpha probes.
- **`RASTER` / `RASTER2` / `RASTER3`** (kw `48/49/50`; `SET`/`SET2` are unbounded `int` parameters, no
  `0..=256` check on `RASTER*` `SET`): `cdeg = f32(0.01745329238474369)`,
  `shx = trunc_i64(f32(sin(f32(y0 + oy + SET2) * cdeg)) * f32(amp_sin))`, and
  `shy = trunc_i64(f32(cos(f32(x0 + ox + SET2) * cdeg) * f32(amp_cos)))`, where amplitudes are
  `RASTER` `(amp_sin, amp_cos) = (SET, 0)`, `RASTER2` `(0, SET)`, `RASTER3` `(SET, SET)`.
  Then `rx = ox + shx` (**relative `ox`, no `x0` offset**): `sx = 0` if `rx < 0`, else `x1 - 1` if `rx > x1`
  (`x1` = clamped `X2`; `x1` itself is reachable and overshoot goes to `x1-1`), else `sx = rx`. And
  `ry = (y0 + oy) + shy`, `sy = clamp(ry, y0, y1)`. Output compact `ow×oh`, all 4 bytes including alpha from
  source `(sx, sy)`. Verified 0 mismatch on all deterministic `RASTER*` bytes.
- **`TRIM`** (kw 36, `SET` mask `0..=15`): bits mean `1` = right, `2` = left, `4` = bottom, `8` = top. A border
  row/column is empty when every pixel in it has `alpha == 0` (RGB values do not matter). `2` advances `left`
  from `0` while column `left` is empty across full `0..H`; `1` moves `right` down from `W` while column
  `right-1` is empty over `left..right`; `8` advances `top` while row `top` has all alpha `0` over
  `left..right`; `4` moves `bot` down similarly. Output is compact `(right-left)×(bot-top)` (copies cropped
  pixels with alpha preserved), ignores `X/Y/X2/Y2` for crop bounds, and copies source `flag7e` to `ID2`.
  All-transparent edge cases on the original exhibit bounds-loop quirks (e.g. `mask=2` on an all-transparent
  `4×4` reported `5×4` with uninitialised content, `mask=15` reported `1×1`); port clamps counts non-negative
  and never reads or writes out of allocation bounds.
- **`BLUR` / `BLUR2` / `BLUR3` / `BLUR4`** (kw `43..46`, `SET` `0..=256`): full-region output keeps source `W×H`;
  **sub-region output is compact `ow×oh`** (`2×2` for `(1,1,2,2)` on `5×4`), copying source `flag7e` to target.
  - `BLUR` (Box) is a two-pass box mean (horizontal radius `r = max(SET, 1)` clamped to row bounds, then
    vertical radius `r` clamped to column bounds). When source `flag7e = 0` (`alpha_aware == false`), alpha is
    preserved from the source pixel on full-region runs; when `flag7e = 1`, alpha is averaged along with RGB.
    Verified **0 mismatch** on all `BLUR.full` deterministic bytes in both evidence files.
  - **`BLUR2` / `BLUR3` / `BLUR4` non-determinism and original memory-safety quirks (important):**
    - `BLUR2` with source `flag7e = 0` **writes only RGB 3 bytes and leaves the freshly allocated buffer's alpha
      byte uninitialised** (`B` alpha `pixel_mask` = 0: `BLUR2.full.id2_0` target `B` has `60/80` deterministic
      bytes, and the source `A` `80` bytes account for the total `140/160`).
    - For `BLUR2`/`BLUR3`/`BLUR4`, when `2*SET` approaches or exceeds the row width `W`, the original sliding
      window is **not** a standard clamped symmetric box blur (e.g. `BLUR3` on `7×5` `SET=3,4` matches radius
      1 and 2 but not any simple vertical box radius; window spans cross rows and the divisor count behaves
      non-standardly, and very large `SET` on direct kernel calls can read unmapped memory).
    - On **sub-region** runs (`(1,1,2,2)` on `5×4`), target `B` is resized to compact `2×2`, but the target
      `B` `pixel_mask` has only **0/16** deterministic bytes for `BLUR.sub` and `BLUR2.sub` and **4/16** for
      `BLUR3.sub` and `BLUR4.sub` (the aggregate `80/96` or `84/96` counts in earlier notes summed the
      untouched source layer `A`'s `80/80` deterministic bytes plus target `B`'s `0` or `4` deterministic
      bytes; target `B` itself has 16 channel bytes, of which `0` or `4` are `malloc`-fill-independent). The
      original sub-region blur writes out of the compact allocation or reads heap-dependent bytes, so its
      target pixels are **not a deterministic function of the input image**.
    - Because those sub-region outputs and the non-reset-window `BLUR2/3/4` cases are **not deterministic
      functions of the input pixels**, the Rust port implements memory-safe box-blur kernels for `BLUR*` and
      tests assert their output dimensions (`W×H` full, `ow×oh` sub), source-layer immutability with `ID2`,
      and `flag7e` propagation (`cgact_evidence.rs` asserts all 14 survey non-exact blur cases and all 96
      `BLUR2/3/4` full-filter cases structurally, while asserting exact deterministic bytes for every other
      filter). This is an explicit, evidenced boundary of original determinism, not an omitted formula.

**Rust tests directly consuming these evidence files `[P]`:**

- `crates/yu-gfx/tests/surface/cgact_evidence.rs`:
  - `cgact_subregion_survey_evidence_matches_exact_pixel_kernels_sdk` / `_game`: verifies all 86 accepted
    dimensions, `pixel_mask` coverage structure, source-`A` immutability with `ID2`, target `flag7e` values,
    and **all 5,048 deterministic target bytes** (`pixel_mask == 1`) across the exact modelled filters,
    `MERGE`/`MERGE2` (`apply_merge_at_layers` into original target `B` base pixels), and `resize_rgba`, with
    **0 mismatches**; verifies all 6 rejected cases return `-1` with error `0x18ba3` (`MOSAIC`) or `0x18bb2`
    (`MERGE`/`MERGE2`) and untouched layers.
  - `cgact_subregion_survey_two_builds_are_pixel_identical`: asserts `cases` maps and rejected return/layer
    state are identical between SDK and game JSON and error codes match numerically (`0x18ba3`, `0x18bb2`).
  - `cgact_full_filter_vectors_evidence_matches_exact_kernels_sdk` / `_game`: verifies all 744 cases
    (736 accepted + 8 rejected with `0x18bb2`), source-`A` immutability, exact output dimensions, target
    `flag7e` (both kernel-override and source `flag7e` propagation rules), and **all 75,696 deterministic
    target bytes** across 632 exact-kernel cases and 8 `MERGE` cases, with **0 mismatches**.
  - `cgact_full_filter_vectors_accepted_pixels_identical_between_builds`: asserts all 736 accepted cases have
    identical `layers`, `pixel_mask`, and `out_flag7e` between builds.
- `crates/yu-gfx/tests/state/cgact_filter_bake.rs`: end-to-end `GfxState` `CGACT` command dispatch using
  `SAIDO`/`MEIDO`/`SEPIA`/`AKARUSA`/`MONO`/`MOSAIC`/`HORIZONTAL`/`VERTICAL`/`REVERSE`/`RASTER*`/`RECTPAINT*`
  across full/sub/`ID2` combinations, asserting `GfxState` layer pixels (RGBA internal surfaces compared
  per BGRA channel) and `flag7e` match the survey evidence for the **53** cases that are baked synchronously
  at command time (`2,960` deterministic bytes verified 0 mismatch) and logical size/`flag7e` on the rest,
  plus front-end `SET` range rejections and flag propagation rules.
- `cgact_filter.rs` (`apply_cgact_filter_rgba`) is shared by `FrozenSurface::apply_cgact_filter` (`GfxState`
  baking) and `soft` `imagefilters`; `wgpu` deferred filters run the matching integer formulas in
  `transform.wgsl` (`mono` `R+G+B >= 3*SET` keeping alpha, centre-aligned block-mean `mosaic`, `blur` alpha
  flags, and `raster` `sx` upper-bound `x1` reachability). Full-frame `soft` vs `wgpu` comparison
  `wgpu_cgact_filters_match_soft_on_full_frame` (`crates/yu-render/tests/wgpu/filter_exactness.rs`) checks
  **23 filter cases × 2 `flag7e` states** (full and sub-region, `ID` and `ID2`) for **0 RGBA difference**.

---

← Previous: [10 — Scaling & Rotation](10-cgact-scaling-and-rotation.md)  
[Index](../RE-EUPHORIA.md) · Next: [12 — Rendering & Compositor](12-rendering-and-compositor.md) →
