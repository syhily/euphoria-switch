# CGACT Scaling, Resize, and Rotation (Volume 10)

`RESIZE`/`REMALLOC` reuse, `SIZE`/`SIZE2` bilinear kernels, `SIZE4` box and mode-41 supersamplers, and `ROTATION`
fixed-point transform.

← Previous: [09 — Paint & Tone Kernels](09-cgact-paint-and-tone-kernels.md)  
[Index](../RE-EUPHORIA.md) · Next: [11 — Font, Queries & Filters](11-cgact-font-and-filters.md) →

## Contents

- [§7.9 Size, resize, and rotation kernels](#79-size-resize-and-rotation-kernels-s-u-c)
- [§7.9.1 RESIZE and img+0x99 (REMALLOC)](#791-resize-and-img0x99-remalloc-s-u)
- [§7.9.2 SIZE and SIZE2 allocation and sampling](#792-size-and-size2-allocation-and-sampling-s-u)
- [§7.9.3 SIZE4=4 (mode 44) integer box filter](#793-size44-mode-44-integer-box-filter-s-u)
- [§7.9.4 SIZE4=1 (mode 41) partial supersampler](#794-size41-mode-41-partial-supersampler-s-u)
- [§7.9.5 ROTATION=1 and RZ data flow](#795-rotation1-and-rz-data-flow-s-u-c)

## Scaling, resize, and rotation kernels (part of §7)

### 7.9 Size, resize, and rotation kernels [S, U, C]

Shared SIZE-family dispatcher `0x430838` (SDK) / `0x430308` (game); `SX`/`SY` at `CGACT` are absolute output pixel dimensions.

#### 7.9.1 `RESIZE` and `img+0x99` (`REMALLOC`) [S, U]

`RESIZE` (kw 37 switch with decoder `kind = 3` on switch value `0..1`; border delta keywords `X/X2/Y/Y2` have
`kind = 0`. Kernel `0x437019` SDK / `0x436b21` game; copy helper `0x437280` / `0x436d94`, both verified
instruction/function starts in respective PEs):

- `X/X2/Y/Y2` are **relative border deltas**: X = left, X2 = right, Y = top, Y2 = bottom. Positive expands
  that side, negative crops it. Kernel computes `new_w = old_w + X + X2`, `new_h = old_h + Y + Y2`
  directly (no absolute-region conversion). Non-positive output dimensions reject the operation.
- **Omitted keywords default to `(0, w−1, 0, h−1)`** of source in the handler's coordinate slots
  (`resize_id2_vectors.json`), so bare `RESIZE` expands right/bottom by `w−1`/`h−1` giving `(2w−1)×(2h−1)`
  (`575×768` → `1149×1535`). SDK manual example `X=10, Y=20, X2=-30, Y2=-40` = left `+10`, top `+20`,
  right `−30`, bottom `−40`, matching machine code. All 24 corpus sites (`es_button.yst` ×12,
  `es_sprite.yst` ×12) pass explicit deltas.
- **Fill operand is a memory load, not immediate colour:** SDK `0x4370d6` is `push dword [0x596738]`
  (`DAT_00596738 = 0x00808080`), game `0x597738` (`0x00808080`). `fill32` (`0x4019a0`, same address in
  both builds, args `(dst, byte_count, value)` at stack `+4/+8/+0xc`) writes `byte_count/8` qword pairs
  via `movq` plus one dword when `(byte_count/4) & 1` — fills every added pixel with **BGRA
  `(128,128,128,0)`**. Port `apply_resize` and wgpu resize pass fill `0x00808080` (BGRA), verified by
  `cgact_pixels_match_0474_unicorn_vectors` and `extent.rs`.
- Copy geometry (`0x437280`): source starts at `(max(−X, 0), max(−Y, 0))`, destination at
  `(max(X, 0), max(Y, 0))`, old right/bottom clipped by X2/Y2. Verified 2×2→4×3 `X=0, X2=2, Y=0, Y2=1`:

  ```text
  (10,20,30,40)     (50,60,70,80)     (128,128,128,0) (128,128,128,0)
  (90,100,110,120)  (130,140,150,160) (128,128,128,0) (128,128,128,0)
  (128,128,128,0)   (128,128,128,0)   (128,128,128,0) (128,128,128,0)
  ```

- **Flag (`flag7e`):** target `flag7e` becomes `1` if any delta is positive (`X`/`X2`/`Y`/`Y2` > 0), otherwise
  it inherits source `flag7e` (`source_flag7e || any_positive` verified in Unicorn on both `ID` and `ID2`
  cases; `apply_resize` / `image.rs` use this exact formula). Non-positive output dimensions reject the
  operation (engine returns `-1`, port keeps previous surface and emits `IMAGEOP_UNSUPPORTED`).

Port `apply_cgact_filter_rgba` and `resize_rgba` (`crates/yu-gfx/src/surface/cgact_filter.rs`) share the exact
BGRA→RGBA and resize formulas with §7.11 and are verified against both recorded JSON evidence and
`GfxState` end-to-end layer baking (`crates/yu-gfx/tests/state/cgact_filter_bake.rs`).

- **`img+0x99` single writer:** written only by `CG[REMALLOC]` (kw 28, store at `0x42121f` SDK / `0x42171b`
  game, value via `0x4217e0`), and only read by SIZE-family entry (`cmp byte [ebx+0x99], 1` at `0x43094a`
  SDK / `0x43041a` game). `RESIZE` never touches it. When `0x99 == 1` with `ID2` and both dimensions
  shrink, SIZE dispatcher reuses `ID2` allocation without free/pointer publication but **still runs the
  mode kernel and updates `w/h`** (proved by §7.9.2 vector).

#### 7.9.2 `SIZE` and `SIZE2` allocation and sampling [S, U]

Shared dispatcher `0x430838` (SDK) / `0x430308` (game). `SX`/`SY` at `CGACT` are **absolute output pixel dimensions**
(not percentages; `CGACT` `SX`/`SY` have
decoder `kind = 2` `>= 1` and the `CGACT` handler also checks `SX−1 <= 0x1FFF` unsigned, i.e. `1..8192`, at
`0x427b4e` before calling the size dispatcher). Mode byte passed to dispatcher `0x430838` at `[esp+0x24]`
(`movsx edi, byte ptr [esp + 0x84]` after pushes at `0x4308cf`): `SIZE` = fixed `10` (`0x0a`, immediate
`mov byte ptr [esp+0x24], 0xa` at `0x427b7e`); `SIZE2`/`3`/`4`/`5` = `20`/`30`/`40`/`50` + keyword value
(`add ebx, 0x14/0x1e/0x28/0x32` at `0x427c2b`/`0x427ce2`/`0x427d99`/`0x427e50`; so `SIZE2=1` → 21, `SIZE4=4` →
44, `SIZE4=1` → 41).

**Allocation / reuse:**

- No `ID2`: always allocates new output.
- With `ID2` (`ID` input → `ID2` output): equal output dims reuse `ID2`'s own buffer (in-place overwrite);
  different dims allocate and replace — **except** `ID2` `img+0x99 == 1` and both dimensions shrinking →
  reuse `ID2` allocation and still run kernel, then update `w/h`.
- Unicorn vector `[U]` (engine behavior): In `size2_remalloc_reuse` (`cgact_matrix_vectors.json`):
  2×2 input scaled by `SIZE2` into a 4×4 `REMALLOC` target reuses the same buffer pointer
  (`ptr_before == ptr_after` in the recorded engine run), updates target logical size to `2×2`
  (`B.w = 2, B.h = 2`), and writes the sampled pixels
  (`[[0,10,20,200],[3,13,23,203],[12,22,32,212],[15,25,35,215]]` into the reused layout).
  `cgact_matrix_vectors_game_diff.json` reports **41/41 groups identical on game, 0 differing leaves**.
  So "`REMALLOC` leaves pixels untouched" is false. **Port `[P]` boundary:** Rust's
  `crates/yu-render/tests/soft/imageop/matrix.rs` tests only the `size2_remalloc_reuse.B.pixels` bytes via
  `scale::bilinear(..., ScaleProfile::Legacy)` — it does not assert buffer-pointer reuse. In current
  `yu-gfx`, `CG[REMALLOC]` is parsed only into `layer.extra` (`crates/yu-gfx/src/state/params.rs`) and is
  never read by SIZE/`update_surface` allocation (`SurfaceEdit` publication swaps `FrozenSurface`
  textures rather than `ID2`'s `img+0x99` C++ buffer).
- `SIZE` family copies source `flag7e` transparency flag to target (or leaves unchanged if source==target).

**`SIZE` nearest kernel** (`0x40fc74` / game `0x40ffcc`; worker `0x41d5ec` / `0x41dad0`):
`step_x = trunc(((x1 − x0 + 1) << 16) / dst_w)` (16.16 fixed), `map[i] = (i*step_x) >> 16`. Worker
zero-fills leading/trailing out-of-range columns and out-of-range rows; no edge clamp (`1024→1025`
repeats last column only because truncated step maps index 1024 to 1023).

**`SIZE2` bilinear coordinate mapping (hundredths):** `rx = x2 − x`, `dw = 100*out_w`, `den = dw − 100`
(or `100` when zero, i.e. `out_w = 1`), `f = trunc((x % 100) * 256 / 100)` (C signed `%` and `/`):

```text
if dw < rx:  a = f, b = 0      else:  a = 0, b = f
map_x[i] = trunc(rx * (i*256 + a) / den) + b        (same independently for y)
ix = trunc(x / 100) + (map_x[i] >> 8) ; fx = map_x[i] & 255
```

Fractional-start vectors (`cgact_pixels.tsv` `size2_fx_*`, `hundredth_starts_match_the_0474_worker` on
8×1 source `B = 30*i`, output 1×1 `rx=100`):

- `FX` 0/10/20/30/40/50/60/70 → `B` 0/2/5/8/11/15/17/20.
- Output 3×1 `rx=100`: `FX=0` → `0/15/30`; `FX=33` → `9/24/39`; `FX=50` → `15/30/45`.
- Output 1×1 `rx=200`: `FX` 0/25/50/75 → `B` 0/15/30/45.

Rounding region to whole pixels first agrees only by coincidence. The 2 corpus sites
(`es_sprite.yst` L8160/L8183) feed `FX/FY/FX2/FY2/FSX/FSY` from sprite variables. Port materializes this
on CPU on both backends via `bilinear_hundredths` (`crates/yu-gfx/src/surface/scale.rs`) and
`scaled_hundredths` (`crates/yu-gfx/src/surface/frozen/scale.rs`, `SurfaceEdit::ScaleHundredths`).

**Two different bilinear rounding kernels:** direct `0x41004c` (SDK) / `0x4103a4` (game) vs threaded
setup `0x410c34` / `0x410f8c` + worker `0x41d2f8` / `0x41d7dc`:

```text
Direct:     h0 = floor((p00*(256−fx) + p01*fx) / 256)
            h1 = floor((p10*(256−fx) + p11*fx) / 256)
            out = floor((h0*(256−fy) + h1*fy) / 256)

Threaded:   out = floor((p00*(256−fx) + p01*fx)*(256−fy) / 65536)
                + floor((p10*(256−fx) + p11*fx)*fy / 65536)
```

Direct uses `psrlw 8` after each horizontal `paddusw` (`0x410b4f`–`0x410b75`); threaded uses two `pmulhuw`
and `paddusb`. RGB and alpha use identical arithmetic. Selection at `0x430bc5`–`0x430c61` (SDK) and
`0x430695`–`0x430731` (game: threaded `0x410f8c` called at
`0x4306ef`, direct `0x4103a4` called at `0x430731`): threaded iff `[0x5b34ec] != 0` and `[0x59604c] != 0`
(game `[0x5b44ec]` and `[0x59704c]`). `default_paths.json` records `size2_cpu_feature_0 = ['0x41004c']` and
`size2_cpu_feature_1 = ['0x410c34']` (identical on game). Verified: direct
matches 36 boundary-weight vectors + 500 random 4-pixel cases; threaded matches every pixel of 3×3→5×4
differential.

**Port deterministic profile `[P]`:** port configuration field `scale_profile` in `GfxState` config
(`crates/yu-gfx/src/state/config.rs:25`, `GfxConfig::default()` at `config.rs:44` sets
`crate::ScaleProfile::default()`) defaults to `ScaleProfile::Modern` (`#[default]` on `ScaleProfile` in
`crates/yu-gfx/src/surface/scale.rs`), avoiding dependence on x86 `cpuid` dispatch.

Direct sample vectors (`p00=(10,20,30,40), p01=(50,60,70,80), p10=(90,100,110,120), p11=(130,140,150,160)`):

| fx | out at fy=128 | fy | out at fx=0 |
| --- | --- | --- | --- |
| 0 | `(50,60,70,80)` | 0 | `(10,20,30,40)` |
| 1 | `(50,60,70,80)` | 1 | `(10,20,30,40)` |
| 127 | `(69,79,89,99)` | 127 | `(49,59,69,79)` |
| 128 | `(70,80,90,100)` | 128 | `(50,60,70,80)` |
| 254 | `(89,99,109,119)` | 254 | `(89,99,109,119)` |
| 255 | `(89,99,109,119)` | 255 | `(89,99,109,119)` |

Generated source `p(i)` with BGRA `((37i+11)&255, (73i+7)&255, (29i+101)&255, (53i+23)&255)`:
direct `3×3→5×4` starts `(11,7,101,23) (29,43,115,49) (48,80,130,76) (66,116,144,102) (85,153,159,129)` on
row 0 and ends `(233,189,19,85) (123,97,33,111) (14,6,48,138) (32,42,62,164) (51,79,77,191)` on row 4.
Threaded `3×3→5×4` differs from direct **only** at flat row-major indices
`5, 7, 10, 11, 12, 13, 14`, with threaded values `(84,152,157,127)`, `(121,54,187,181)`,
`(158,212,131,149)`, `(134,121,146,176)`, `(110,29,159,201)`, `(128,67,174,143)`, `(146,103,189,84)`
respectively. Full 20-pixel vectors are asserted by `hundredth_starts_match_the_0474_worker` / scale
tests rather than duplicated here. Direct `5×4→3×3` rows are `(11,7,101,23) (85,153,159,129) (159,43,217,235)` /
`(160,170,190,36) (106,60,120,142) (52,78,178,248)` / `(54,78,24,50) (128,224,82,156) (202,114,140,6)` (9 pixels, 3 rows
— exact matrix).

#### 7.9.3 `SIZE4=4` (mode 44) integer box filter [S, U]

Both corpus `SIZE4` sites pass `SIZE4=4` (`es_eris.yst` pc332/L782 and `es_system.yst` pc184/L434) →
dispatcher mode `44`. Setup `0x40ca40` (SDK) / `0x40cd90` (game); worker `0x41cffc` (SDK) / `0x41d4e0`
(game) (232 normalized instructions identical). Setup splits rows across workers when worker gate
`DAT_005966f4` is `> 0` (real play has gate `1`).

CPU startup `0x403254` (SDK) / `0x4032f8` (game) picks CPU level from SSE bytes `0x5b34ec`/`0x5b34f0`
and config bytes `0x59604c`/`0x596050` (`0x59704c`/`0x597050` game): level ≤ 1 installs **divide**
helper `0x40171c` at `[0x5b34cc]` (`0x5b44cc` game); level ≥ 2 installs **MMX2 `pavgb`** helper `0x4016d8`.
**Both helpers reside at identical addresses `0x40171c` and `0x4016d8` in SDK and game binaries** (code
identical — verified byte comparison and game CPU init stores). `default_paths.json` / `default_paths_game.json` record
`startup_cpu_levels = {level1: '0x40171c', level2: '0x4016d8', level3: '0x4016d8'}`, `size4_divide_pointer =
['0x40171c', '0x40171c']`, and
`size4_pavgb_pointer = ['0x4016d8', '0x4016d8']` (`default_paths_game_diff.json` **5/5 identical**).
`[0x5b34cc]` is stored twice in startup (`0x403364` writes `0x40171c`, `0x40345d` writes `0x4016d8`, level 3
shares level 2's store — `[S]` verified store table).

Worker uses **one ratio from width only** for both axes:

```text
r = trunc(src_w / dst_w)
source block for output (x, y) = (X + x*r, Y + y*r) size r×r
out channel = sum(block channels) / (r*r)       # signed division truncating toward zero
```

- `X2`/`Y2` and source height do not determine ratio. No clipping, boundary clamp, or zero fill: leftover
  rows/cols ignored when output smaller; excessive output reads beyond source allocation.
- `r = 0` (upscale such as 3×3→5×4) reaches **division by zero (#DE)** — not an upscaler. Port skips
  `ImageAction::SizeBox` when `source.width / size.width == 0` and skips `ImageAction::SizeSupersample`
  when `size.width > source.width || size.height > source.height` (advancing `next_texture_seq()` without
  running the kernel, in `crates/yu-gfx/src/state/cgact/image.rs` `image.rs:141–148`).
- `r = 1` (including same size) copies top-left-aligned 1×1 grid.
- Generic `r != 2` accumulation wraps as **signed 16-bit** before division and stores low byte; alpha
  averaged like RGB.

Special `r = 2` path calls four-pixel row helper `[0x5b34cc]`:

```text
0x40171c (divide): out = floor((p00 + p01 + p10 + p11) / 4)          # unpack, paddusw, psrlw 2
0x4016d8 (pavgb):  out = avg_up(avg_up(p00, p10), avg_up(p01, p11))  # avg_up(a,b) = (a+b+1)>>1
```

For channel `(0,0,0,3)` divide gives `0` and pavgb gives `1`; 999 of 1,000 random 2×2 BGRA inputs differ on
at least one channel. In port `size4` (`crates/yu-gfx/src/surface/scale.rs:233`, branch at line `248`),
  `ratio == 2 && profile ==
ScaleProfile::Modern` computes the pairwise average `avg_up(avg_up(p00,p10), avg_up(p01,p11))` with
`a0 = p00 + p10 + 1`, `a1 = p01 + p11 + 1`, `out = ((a0>>1) + (a1>>1) + 1) >> 1` (the exact `0x4016d8`
expression with cross-row pairing `p00,p10` and `p01,p11`; the `average` helper `(a+b).div_ceil(2)` is
written inline in this loop), while other ratios and `ScaleProfile::Legacy` use wrapping `i16` `sums[c]`
and `(sums[c] as i32 / count) as u8` (low byte of `sum / (ratio*ratio)`).

Worker-level vectors with `p(i) = (i, 10+i, 20+i, 30+i)`:

```text
3×3→5×4: x86 divide-by-zero fault (r=0)
5×4→3×3: p0 p1 p2 / p5 p6 p7 / p10 p11 p12                         (r=1)
4×4→2×2: (2,12,22,32) (4,14,24,34) / (10,20,30,40) (12,22,32,42)   (r=2)
5×5→2×2: (3,13,23,33) (5,15,25,35) / (13,23,33,43) (15,25,35,45)   (r=2, row/col 4 unread)
3×3→2×2: p0 p1 / p3 p4                                            (r=1)
```

Allocation/reuse decisions are those of §7.9.2.

#### 7.9.4 `SIZE4=1` (mode 41) partial supersampler [S, U]

Kernel `0x4325f4` (SDK) / `0x4320cc` (game), both instruction starts verified; selected when
`SIZE4=1` (port maps to `ImageAction::SizeSupersample` / `SurfaceEdit::Size4(..., true)` calling
`size4_supersample`).

- Executes only when `out_w <= region_w && out_h <= region_h`; upscale returns **without writing
  destination**. For `k = 0…2*out_n − 1`:
  `map_n[k] = ((trunc(k*65536 / (2*out_n)) * region_n) >> 8)`.
- Four samples at map pairs `(2x,2y)`, `(2x+1,2y)`, `(2x,2y+1)`, `(2x+1,2y+1)` with fractional weights
  `fx`, `fy`:

  ```text
  h0 = p00 + ((p01 − p00)*fx >> 8) ; h1 = p10 + ((p11 − p10)*fx >> 8)
  sample = (h0 + ((h1 − h0)*fy >> 8)) & 255
  out = (sample00 + sample01 + sample10 + sample11) >> 2
  ```

  Alpha treated like RGB.
- Scalar reference matched all written pixels for `5×4→3×3`, `6×5→4×4`, `3×3→3×3`, `8×8→5×5`. Main
  loops write only `x < out_w − 1` and `y < out_h − 2`: **last column and last two rows are left
  unwritten**, and upscale leaves whole destination unwritten. Those bytes keep previous allocation
  contents (`U` = untouched, not a colour):

  ```text
  3×3→5×4: all 20 pixels U (prefill 0xCC in harness)
  5×4→3×3: (1,11,21,31) (3,13,23,33) U
           U             U             U
           U             U             U
  ```

  Port tests represent untouched regions explicitly rather than inventing a fixed official BGRA value.

#### 7.9.5 `ROTATION=1` and `RZ` data flow [S, U, C]

`ROTATION` branch (`0x429ad1` in SDK `CGACT`): when `X` (kw 8), `Y` (kw 9), `X2` (kw 10), and `Y2` (kw 11)
are all absent (`kw_table` bytes `0x660ca8..0x660cab` all zero at `0x429ad1`–`0x429b00`), it selects wrapper
mode = `ROTATION` value + 10 (`mov ebx, [eax*8 + 0x660280]; add ebx, 0xa` at `0x429b28`–`0x429b32`, so
`ROTATION=1` → mode `11`; note keyword `ROTATION` is kind 5 `0..3` so value `1` gives mode `11`, and value `0`
gives mode `10` if `ROTATION=0` is passed — corpus passes `ROTATION=1`) → wrapper `0x4337f4` (SDK) /
`0x4332cc` (game) at `0x429b48`. When any of `X/Y/X2/Y2` is present it branches to `0x429b68` instead. In the
corpus call no `X/Y/X2/Y2` are passed (site args are only `ID`, `ROTATION`, `SET` — `[C]` verified), so mode
`11` path applies:
→ kernel `0x434a64` / `0x434544` (both instruction starts verified). Wrapper preserves source `w/h`,
allocates/reuses destination, copies four BGRA channels for written pixels, and sets transparency flag
according to angle.

`SET` is integer degrees (floats truncated toward zero before handler). Kernel computes
`angle = C_remainder(angle, 360)`, `theta = angle * 3.1415926535 / 180`, `s = trunc(65536*sin(theta))`,
`c = trunc(65536*cos(theta))` via x87 `fsincos`/`fistp` with control word `0xC00` (truncate toward zero —
not Ghidra's generic `ROUND`). With `cx = w/2`, `cy = h/2` (integer division):

```text
base_x = cx*65536 + s*cy − c*cx
base_y = cy*65536 − cx*s − c*cy
sx = (base_x + c*x) >> 16
sy = (base_y + s*x) >> 16
copy source[sy*w + sx] only when 0 <= sx < w and 0 <= sy < h; otherwise leave destination pixel untouched
```

Non-cardinal positive angles use **quadrant scanline spans with zero fill** (not full-canvas sampling).
Corner points computed in kernel's x87 operation order under process control word `0x027F` (53-bit
precision, §15.7) and truncating conversion:

```text
P0 = (trunc(cx − cos*cx + sin*cy),               trunc(cy − sin*cx − cos*cy))
P1 = (trunc((w−cx−1)*cos + cx + sin*cy),         trunc((w−cx−1)*sin + cy − cos*cy))
P2 = (trunc((w−cx−1)*cos + cx − sin*(h−cy−1)),   trunc((w−cx−1)*sin + cy + cos*(h−cy−1)))
P3 = (trunc(cx − cos*cx − sin*(h−cy−1)),         trunc(cy − sin*cx + cos*(h−cy−1)))
A(Q) = Q.x + 1 + trunc((h − Q.y)*(−s)/c)     B(Q) = Q.x + 1 + trunc((−Q.y*c + h*c)/s)
C(Q) = Q.x + 2 + trunc((h − Q.y)*(−s)/c)     D(Q) = Q.x + 2 + trunc((−Q.y*c + h*c)/s)
```

Per row use current `y` of named pair, clamp start to `>= 0` and end to `<= w−1`, copy for `start <= x < end`,
and advance pair `y` components after each row:

| Angle range | Start | End (exclusive) | Pair advanced |
| --- | --- | --- | --- |
| 0…90 | `max(C(P0), D(P2))` | `min(B(P0), A(P2))` | P0, P2 |
| 90…180 | `max(C(P1), D(P3))` | `min(B(P1), A(P3))` | P1, P3 |
| 180…270 | `max(D(P0), C(P2))` | `min(A(P0), B(P2))` | P0, P2 |
| 270…360 | `max(D(P1), C(P3))` | `min(A(P1), B(P3))` | P1, P3 |

- Exactly `90°`/`270°`: `start = max(w/2 − h/2, 0)`, `end = min(w/2 + h/2, w − 1)`, `x < end`.
- `0°` row-copies source; `180°` fully reverses axes; **negative C remainder** enters no writing branch
  and leaves destination allocation untouched (`U`).

Exact per-row write order: `memset(row, 0, start*4)` → `start <= x < end` sampling loop (no-write on
out-of-bounds source leaves the just-zeroed pixel at `0` if inside span) → `memset(current_ptr, 0, (w − end)*4)` where
`current_ptr` is `row + end*4` only when loop ran, else `row + start*4`. This order
explains even-sized 90°/270° and overhanging span bytes.

Scalar model with this exact order matched **4,380 real-kernel vectors** (`rotation_vectors.tsv`,
`run_rotation_vectors.py` over 3×3, 4×4, 5×5, 7×7, 4×6, 6×4, 8×8, 9×5, 12×12, 2×3, 1×1, 5×2 for every
angle 0…359 plus −45, −1, 360, 450, 725):

- Game kernel `0x434544` produces the identical table (`rotation_vectors_game.tsv`).
- Requires process control word `0x027F`: under Unicorn reset `0x0000` (24-bit precision) `fsincos`
  collapses sin 45° and cos 45° and 45° square corners shift by one pixel (§15.7).
- Port `crates/yu-gfx/src/surface/rotation.rs` `apply` (f64 transliteration of exact op order) is bit-exact
  on all 4,380 vectors (`matches_unicorn_vectors` in `crates/yu-gfx/tests/surface/rotation.rs`, plus
  `soft_cgact_rotation_matches_unicorn_vectors` and GPU counterpart in `capture`). Only `sin`/`cos`
  libm inputs could differ in last bit (matched x87 `fsincos` for every integer angle).

Unicorn samples (source `p(i) = (i+1, i+11, i+21, i+31)`, digits `1`…`9` denote pixels `p(0)`…`p(8)`,
`0` = zero-filled pixel `(0,0,0,0)`, `U` = untouched `0xCC` prefill):

```text
3×3, 0°:    1 2 3 / 4 5 6 / 7 8 9
3×3, 90°:   3 6 0 / 2 5 0 / 1 4 0        (last column zero; source top-right lands top-left)
3×3, 180°:  9 8 7 / 6 5 4 / 3 2 1
3×3, 45°:   all nine = (0,0,0,0)
3×3, −45°:  all nine = U
5×5, 45°:   only (3,2),(2,3),(3,3),(2,4) copied from source indices 12,11,17,15; rest (0,0,0,0)
4×4, 45°:   only (2,3) copied from source index 9; all other pixels (0,0,0,0)
```

In top-left CPU coordinates 90° is counter-clockwise; manual says "clockwise" but executable mapping is
authoritative.

**Corpus `ROTATION` site and angle-source variable data flow** (`[C]` direct YSTB/YSLB/YSVR binary parse,
packet-exact): sole `ROTATION` site is `es_sprite.yst` **pc5335 / L7677** with arguments `ID` (`kw 0`),
`ROTATION = 1` (`kw 25`), and `SET = (360 * 1000000) − slot_3435` (raw packets: `0x49` i32 `360`, `0x49` i32
`1000000`, tag `42` `*`, tag `72` var-ref payload `40 6b 0d` → scope byte `0x40` and slot u16 `0x0d6b` =
**3435**, tag `45` `-`). Kernel takes C remainder of the angle modulo `360` — **no divide by one million
and no `48°` constant**. Since `360 * 1000000` is an exact multiple of `360`, `SET mod 360 == (−slot_3435) mod 360` (C
signed remainder).

- **Slot 3435** is not a static record in `ysv.ybn` (`[S]` all 2,662 `YSVR` records parsed to exact EOF; no
  record has `slot == 3435`). Across all 588 script bodies it has **exactly one** assignment: `FLT` at
  **`es_sprite.yst` pc5161 / L7407** setting slot 3435 to `<arr A>[i] + <arr B>[i]` (two array elements summed
  as float). It is read by `IF (slot 3435 != 0)` at L7643 (`pc5318`) and `LET` at L7656 (`pc5328`) prior to
  the `ROTATION` site.
- Claims that `RZ` comes from `es.EF.COM.RZ` or `LOAD[DNO=+48]` are **not supported** by the
  binaries or scripts: the strings `es.SP.RZ.SET`, `es.EF.COM.RZ`, and `es.EF.COM.SD` occur **0** times in
  the expression pools of all 588 decrypted YSTB script bodies (they exist as label names in `ysl.ybn`
  pointing into `es_sprite.yst` — `es.EF.COM.RZ` at `pc1593` L2249 and `es.SP.RZ.SET` at `pc4235` L6230 —
  but no compiled `GOSUB`/string packet references them), and no `LOAD` or `SAVE` references slot 3435.
- Because the site is guarded by `slot 3435 != 0` and its source is a computed runtime sum of two array
  elements written by `FLT`, non-multiple-of-360 angles from script state are **reachable in normal compiled
  play**; exact value distribution at runtime requires a real execution trace and is not assumed here.
  Full kernel behaviour across `0..359` and negative angles is verified by `rotation_vectors.tsv`.

---

← Previous: [09 — Paint & Tone Kernels](09-cgact-paint-and-tone-kernels.md)  
[Index](../RE-EUPHORIA.md) · Next: [11 — Font, Queries & Filters](11-cgact-font-and-filters.md) →
