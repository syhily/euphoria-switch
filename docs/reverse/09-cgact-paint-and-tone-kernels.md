# CGACT RECTPAINT and Tone Kernels (Volume 09)

`RECTPAINT` family alpha/color packing and `flag7e` rules, plus `MEIDO`/`AKARUSA`/`REVERSE`/`SAIDO` tone kernels,
`SAIDO` formula, and reachability.

← Previous: [08 — CGACT Dispatch & Blending](08-cgact-dispatch-and-blending.md)  
[Index](../RE-EUPHORIA.md) · Next: [10 — Scaling & Rotation](10-cgact-scaling-and-rotation.md) →

## Contents

- [§7.7 RECTPAINT family](#77-rectpaint-family-s-u)
- [§7.8 Tone kernels (MEIDO, AKARUSA, REVERSE, SAIDO)](#78-tone-kernels-meido-akarusa-reverse-saido-s-u-c-p)
- [§7.8.1 SAIDO kernel formula](#781-saido-kernel-formula-s-u)
- [§7.8.2 Reachability vectors and conclusion](#782-reachability-vectors-and-conclusion-u-c)

## Paint and tone kernels (part of §7)

### 7.7 `RECTPAINT` family [S, U]

Kernel `0x42ba64` (SDK) / `0x42b528` (game), in place over inclusive region `X..X2, Y..Y2`:
`RECTPAINT` (52) writes `(SET & 0xFFFFFF) | 0xFF000000`; `RECTPAINT2` (53) sets only byte 3 (`alpha` =
**low byte** of `SET`, e.g. `0x80123456` → `0x56`); `RECTPAINT3` (54) writes full `SET` BGRA dword
(alpha = high byte `(SET >> 24) & 0xFF`).

**Transparency flag (`flag7e`) rule** — `rectpaint_flag_vectors.json` (`cases` group is `identical: true`
on game in `rectpaint_flag_vectors_game_diff.json` with `differing_leaves: 0`, covering all 14 case rows in
`cases`; port `paint_flag` (`crates/yu-gfx/src/state/cg.rs:144`, re-exported as `yu_gfx::state::paint_flag`) and its
call sites in `crates/yu-gfx/src/state/cgact/image.rs` `[P]`):

| Action | Flag condition (for target layer of the operation) | Resulting `flag7e` |
| --- | --- | --- |
| `RECTPAINT` (52), in place (no `ID2`) | Always | Unchanged (`0` stays `0`, `1` stays `1`) |
| `RECTPAINT` (52), with `ID2` | Always | Copies **source** `flag7e` onto target `ID2` |
| `RECTPAINT2` (53) | `alpha` (`SET` low byte) `== 255` AND region covers whole layer | `0` |
| `RECTPAINT2` (53) | `alpha` `< 255`, or partial region (even when region writes 0 pixels) | `1` |
| `RECTPAINT3` (54) | Alpha byte `((SET >> 24) & 0xff) == 255` AND region covers whole layer | `0` |
| `RECTPAINT3` (54) | Alpha byte `!= 255`, or partial region (even when `b3 == 255` or region writes 0 pixels) | `1` |

Here `alpha` for `RECTPAINT2` is `SET & 0xff` (`0x80123456` → alpha `0x56` = 86). Whole-layer coverage is
tested on the **original requested coordinates before clamping** (`X <= 0`, `Y <= 0`, `X2 >= w-1`,
`Y2 >= h-1`, with omitted edges defaulting to the bounds): e.g. `(X, Y, X2, Y2) = (0, 0, 10, 2)` on `4×4`
covers the whole 4×4 pixel area when painted but has `X2 = 10 > w-1 = 3`, which is still accepted as whole
(`x2 >= w-1` holds), whereas `(0, 0, 3, -1)` has `Y2 = -1 < h-1` and counts as partial (`flag = 1`). Reversed
clamped regions such as `(X, Y, X2, Y2) = (0, 0, 3, -1)` write only row 0 (y clamped `0..0`) and set `flag = 1`.

Verified vector rows: `RECTPAINT2 set=255 region=[-1,-1,-1,-1]` → `flag=0`; `set=255 region=[0,0,0,0]` →
`flag=1`; `RECTPAINT3 set=0xff030236` (`4278985782`) with whole region → `flag=0` (even when `X2/Y2` is
clipped back from `10` to `w-1`, whole coverage is preserved); the same `RECTPAINT3` with partial region
`(1,1,2,2)` on `4×4` → `flag=1` (Unicorn re-verified); `set=0x000c2200` (`795702`, alpha `0`) → `flag=1`.
`SET` omitted defaults to `0` (`RECTPAINT` paints black opaque, `RECTPAINT2` paints alpha `0`, `RECTPAINT3`
paints all zeros).
With `ID2` present, target layer `B` is first filled with **source layer `A`'s pixels** (and resized to
source `W×H`), then the rectangle region is painted; outside the painted region `B` therefore holds source
pixels, not `B`'s previous pixels (`cgact_subregion_survey.json` `RECTPAINT*.sub.id2_1` all match this with
100% deterministic bytes).

**Partial and boundary regions** (`cgact_pixels.tsv` non-comment rows — 98 data rows — are byte-identical to
`cgact_pixels_game.tsv` row for
row `[S, U]`; `render_boundary_vectors.json` has `identical_cases: 21` in `render_boundary_vectors_game_diff.json`;
port `Paint::apply` (`crates/yu-gfx/src/surface.rs:192`) and private `paint_axis`
(`crates/yu-gfx/src/surface.rs:315`) plus `yu_gfx::state::cg::region_covers_whole`
(`crates/yu-gfx/src/state/cg.rs:125`, re-exported in `yu_gfx::state`) `[P]`):

- Absent edge defaults to bound (`X→0`, `X2→w−1`, `Y→0`, `Y2→h−1`), then each endpoint is clamped to
  `0..size−1`, then loop runs inclusive.
- A region entirely before buffer (`X=-5, X2=-3`) clamps to `(0, 0)` and **paints column 0**; a region
  entirely beyond it (`X=5, X2=9` on width 4) clamps to `(3, 3)` and **paints column 3**. Region that
  remains reversed after clamping writes no pixels and still applies the flag rule above.
- Explicit `(0,0)-(w-1,h-1)` counts as whole layer for `RECTPAINT2` alpha-255 flag (`region_covers_whole`
  also treats omitted edges as whole bounds; `rectpaint53_0_0_3_3_set0000ff` → `flag=0`).
- Reversed `COPY2` region note: `COPY2` (kw 59) is outside the 12 raw-region keywords (§7.3) and clamps its
  `X/Y/X2/Y2` coordinates. Reversed-region cases (cases copy2_reversed_2_1 and copy2_reversed_3_1 in
  `cgact_matrix_vectors.json`, 41/41 matrix groups identical on game in `cgact_matrix_vectors_game_diff.json`)
  pass identically on both engine builds; port `apply_cgact` mirrors that behavior (`[P]`).

### 7.8 Tone kernels (`MEIDO`, `AKARUSA`, `REVERSE`, `SAIDO`) [S, U, C, P]

`SAIDO` (kw 27 switch, `SET` strength checked `<= 256` unsigned in handler, §7.3) scales saturation around
grey; `MEIDO` (kw 28, `SET` colour checked `<= 0xFFFFFF` unsigned at `0x427f2c`) uses three per-channel LUTs;
`AKARUSA` (kw 38 switch, `SET` strength `<= 256` checked at `0x428036`) adds brightness; `REVERSE` (kw 51)
inverts colour. All four preserve source alpha on full-region runs (with the sub-region alpha quirk noted
below). `MONO` (dispatcher op `0x11`, kw 39 switch with `SET <= 256` check at `0x4280bb`) runs in place
(`p3_dispatcher_vectors.json` shows no allocation) and has **0** corpus `CGACT` sites (`[C]` direct YSTB
scan). Corpus `CGACT` tone keyword counts from direct YSTB scan (`[C]`): `MEIDO=1` **10** sites,
`AKARUSA=1` **7** sites, `REVERSE=1` **4** sites, `SAIDO=1` **7** sites.

- **`MEIDO`** (kernel `0x42ef58` SDK / `0x42ea28` game): three 256-entry LUTs built per channel `v` of `SET`
  (`B/G/R` bytes of the 24-bit `SET`) with `hi = max(v − 128, 0)`, `lo = max(128 − v, 0)`:
  `lut[x] = (x + (((255 − x) * hi) >> 7) − ((x * lo) >> 7)) & 0xFF` (low byte stored). Verified by **1,036**
  pixels in `p0_tone_kernel_vectors.json` and `p0_tone_kernel_vectors_game.json` (`run_p0_tone_kernels.py`;
  `p0_tone_kernel_vectors_game_diff.json` reports **5/5 groups identical, 0 differing leaves**, game twin
  kernels `MEIDO 0x42ea28`, `AKARUSA 0x42b8a8`, `REVERSE 0x42f6d0`, `SAIDO 0x42f7b8`). Port
  `apply_meido` / `meido_channel` (`crates/yu-gfx/src/surface/glyph.rs`) and WGSL `transform.wgsl` mode 3 `[P]`.
- **`AKARUSA`** (kernel `0x42bdd8` / `0x42b8a8`): `out = clamp(c + SET − 128, 0, 255)` for `SET` in `0..256`
  (1,036 pixels verified on both builds; `SET = 128` is identity). Sub-region quirk on original when
  `x0 = 1 > 0`: alpha in output comes from column `x0 − 1` (`subregion_x0_1_set128` on 2×2 input alphas
  `11, 22, 33, 44` returns `[[40,50,60,11], [100,110,120,33]]` — alpha `11` and `33` instead of `22` and `44`;
  `subregion_x0_1_set64` likewise keeps `11, 33`; general rule verified for `x0=1,2,3`: alpha comes from source
  `(ox, Y0+oy)` with `ox` relative to `0` (so source column `x0-1` for pixel `ox=0`, and column `ox` in
  general). Port `apply_cgact_filter_rgba` reproduces this exact quirk (§7.11) `[P]`. All 7 corpus
  `AKARUSA` sites pass `AKARUSA=1` (`[C]`).
- **`REVERSE`** (kernel `0x42fc00` / `0x42f6d0`): `out[c] = 255 − c` (`255 − B, 255 − G, 255 − R`) with alpha
  preserved on full region (1,000 pixels verified on both builds). Same sub-region alpha quirk on original
  (`subregion_x0_1` yields `[[215,205,195,11], [155,145,135,33]]`; general alpha source is `(ox, Y0+oy)`
  just like `AKARUSA` and `SAIDO`); port `apply_cgact_filter_rgba` reproduces the same rule `[P]`.
  All 4 corpus `REVERSE` sites pass `REVERSE=1` (`[C]`). Also `VERTICAL` (kw 40) and `HORIZONTAL` (kw 41)
  are exact mirrors on RGBA with source alpha (§7.11).

#### 7.8.1 `SAIDO` kernel formula [S, U]

SDK `0x42fce8`, game `0x42f7b8`. `p0_tone_kernel_vectors.json` `saido` records **2,080** pixels (recomputed
from `run_p0_tone_kernels.py:170-208` and JSON structure): `257` `SET` values `0..256` × 4 sample pixels
(`1,028`) + `13` boundary `SET` values `{0, 1, 32, 64, 127, 128, 129, 130, 192, 200, 254, 255, 256}` × 4
boundary pixels (`52`) + `250` random `(SET, pixels)` cases × 4 pixels (`1,000`) = **2,080** (all identical
on game). Kernel arguments (`run_p0_tone_kernels.py:56-64`): `eax = DST`, `edx = SRC`, `ecx = x0`, stack
args `[y0, x1, y1, w, h, out_w, out_h, SET]` (`SET` read at `[esp+0x38c]` at `0x42fd59`).

Grey is looked up from a stack LUT built for sums `0..765` (`ebx = 0 .. 0x2fd` at `0x42fd29`–`0x42fd42` using
signed `imul 0x55555556` division-by-3 = `trunc(sum/3)`), stored at `[esp + sum + 4]` and read as `byte`
(`0x42fe31`/`0x42ffa2`) → `gray = (B + G + R) // 3` for non-negative byte sums. Exact scalar formula
(re-evaluated in Python against **all 2,080** recorded JSON pixels: **0 mismatches**; `>>` arithmetic shift,
`trunc_div` signed division truncating toward zero):

```text
gray = (B + G + R) // 3

if SET < 128:
    k = 128 - SET
    out[c] = (c + ((gray - c) * k >> 7)) & 0xFF     for c in (B, G, R)
else:
    a = SET - 128
    d[c] = c - gray
    trial[c] = c + (a * d[c] >> 7)
    gain = a
    for c in (B, G, R):                              # overshoot pass, 0x430000..0x430096
        if trial[c] > 255:
            lim = trunc_div((255 - c) * 128, d[c])   # d[c] != 0 whenever trial[c] > 255
            if lim < gain: gain = lim
    for c in (B, G, R):                              # undershoot pass, 0x43009d..0x4301d9
        if trial[c] < 0:
            lim = trunc_div((-c) * 128, d[c])        # d[c] != 0 whenever trial[c] < 0
            if lim < gain: gain = lim
    out[c] = (c + (d[c] * gain >> 7)) & 0xFF         for c in (B, G, R)
out_alpha = source_alpha
```

One shared `gain` per pixel is applied to all three colour channels: both passes take `min(gain, lim)`
(`cmp ebx, eax; jle skip; mov ebx, eax` in each step, so signed minimum is kept). Example on `(10,100,250,7)`
at `SET = 192`: `gray = 120`, `d = (−110, −20, +130)`, `a = 64` gives `trial = (−45, 90, 315)`. The overshoot
pass on `R` (`trial = 315 > 255`) limits `gain` from `64` to `trunc((255−250)*128/130) = 4`; the undershoot
pass on `B` (`trial = −45 < 0`) limits `gain` to `min(4, trunc((−10)*128/(−110)) = 11) = 4`. Output = `(10 + ((-110*4)
>> 7), 100 + ((-20*4) >> 7), 250 + ((130*4) >> 7))` =
`(10 − 4, 100 − 1, 250 + 4)` = `(6, 99, 254, 7)` — matches JSON and Unicorn trace.

Outputs on input BGRA `(10, 100, 250, 7)` from `saido.boundary` (identical on game):

| `SET` | Output |
| --- | --- |
| `0` | `(120,120,120,7)` |
| `127` | `(10,100,248,7)` |
| `128` | `(10,100,250,7)` (identity) |
| `129` | `(9,99,251,7)` |
| `192` / `200` / `255` | `(6,99,254,7)` |

**Corpus `SAIDO` and `SD` data flow (`[C]` direct YSTB/YSLB/YSVR binary parse):**

- All **7** `CGACT[SAIDO=1]` sites are in `es_sprite.yst` at `(pc, source line)`: `(3017, 4404)`, `(3055, 4460)`,
  `(3587, 5418)`, `(3617, 5455)`, `(3748, 5648)`, `(3866, 5861)`, `(5808, 8368)`. Each is inside an enclosing
  `IF (... != 128)` condition on the value passed as `SET` (verified by block-stack parse of enclosing `IF`
  instructions at those source lines: every site's innermost enclosing `IF` compares that exact `SET`
  variable with `128` using tag `0x21` `!=` and i16 `128`).
- Label `es.CM.SD.SET` is called via `GOSUB` **86** times (`[C]`, `sd_calls.tsv` and direct scan agree):
  `PINT = 32` 43 times, `PINT = 128` 43 times. In `ysl.ybn`, label `es.CM.SD.SET` is record index `2802`,
  **script 26 (`es_sprite.yst`), `pc = 4805`**. Its function body (`pc4805..4807`, L6837–L6839) calls
  `es.WA.SET` then executes `LET` writing global **slot 1084** (`V` packet `40 3c 04` → slot `0x043c` =
  1084) from `_PINT[1]` (the first `PINT` argument). Exact window bytes at `pc4806` L6838 (`cid = 39` `LET`): target
        window 0 `48 03 00 40 3c 04` (tag `72` slot `0x043c` = **1084**) and RHS window 1 `56 03 00 40 32 00 42 01 00 01
        29 01 00 00` (tag `86` reference to slot `0x0032` = **50**, which is `_PINT` in `DECLS[50]`, indexed by
        `i8` `1` and closed by tag `41`; `_PINT[idx]` reads `ctx + 0xba0 + 88*g + 8*idx`, matching GOSUB `PINT` store
        slots — §2.1 and §13.1). Strings `es.SP.SD.SET` and `es.EF.COM.SD` appear **0** times in any
  of the 588 YSTB expression pools.
- Global **slot 1084** in `ysv.ybn` (`YSVR` parsed directly from `+0xa`, all 2,662 records consumed to exact
  EOF `37,647`) has `kind = 1, type = 1` (integer scalar, `ndims = 0`), **initial value `128`**.
- Persistence of slot 1084: `SAVE` at `es_sprite.yst` L4066 (`pc2800`) saves `SET = slot 1084` with runtime
  `DNO = (<slot 3212> + 231)`, and `LOAD` at L4236 (`pc2940`) restores `LET = slot 1084` from
  `DNO = (<slot 3214> + 231)`. `DNO` is a computed expression (not a fixed literal `+71`), and neither
  `LOAD` variable restoration nor `LET` applies an `0..256` range clamp to slot 1084. However, compiled
  writes through `es.CM.SD.SET` supply `32` or `128`, and every `CGACT[SAIDO]` call site is guarded by
  `SET != 128`, so compiled play applies `SAIDO` strength `32` (or any value restored into slot 1084 that is
  `!= 128` and `0 <= SET <= 256`, since values outside `0..256` are rejected by the `CGACT` front-end
  `SET <= 256` unsigned check before reaching the kernel). Thus `SAIDO` strength `32` is demonstrated in
  normal compiled play, and other `SET` values within `0..256` (such as `200`) are **reachable-by-state** via
  unclamped save-data restoration into slot 1084.

#### 7.8.2 Reachability vectors and conclusion [U, C]

`reachability_vectors.json` and `reachability_vectors_game.json` (`run_reachability_vectors.py`,
**10/10 cases identical on both builds** in `reachability_vectors_game_diff.json`; Rust consumer
`reachability_vectors_match_the_kernels` in `crates/yu-render/tests/soft/imageop/reachability.rs` `[P]`):

- `SAIDO` kernel on `[(10,100,250,7),(200,50,0,200),(0,128,255,255),(255,255,255,1)]` (`saido_kernel_32` etc.
  in JSON): `SET=32` → `[(92,115,152,7),(112,74,62,200),(95,127,159,255),(255,255,255,1)]`; `SET=128` →
  identity (`equals source`); `SET=200` → `[(6,99,254,7),(200,50,0,200),(0,128,255,255),(255,255,255,1)]`
  (only the first pixel changes at `SET=200`). All match the scalar formula above; the three `SET` values
  produce three distinct outputs.
- `ROTATION` (`0x434a64` / `0x434544`) on that 2×2 pixel block: `SET=0` and `SET=360` equal source;
  `SET=180` → `[(255,255,255,1),(0,128,255,255),(200,50,0,200),(10,100,250,7)]`; `SET=45` → four `(0,0,0,0)`
  pixels; `SET=90` → `[(204,204,204,204),(0,0,0,0),(200,50,0,200),(0,0,0,0)]` (showing untouched prefill and
  zeroed span pixels); `SET=270` → `[(204,204,204,204),(0,0,0,0),(204,204,204,204),(0,0,0,0)]` (`summary`
  `rotation_injective_angles: [45, 90, 180, 270]`).

These vectors prove kernel-level acceptance of `SAIDO` `SET` values `32`/`128`/`200` and `ROTATION` angles
`0/360/180/45/90/270` (all within the engine's handler input ranges). Combined with the script data flow
above, `SAIDO` at `32` is exercised by normal compiled calls, and `SET` values in `0..256` beyond `32`/`128`
are reachable via `LOAD` into slot 1084. Exact non-reachability of a specific intermediate angle or `SET`
inside those ranges would require a full official execution trace, which is not claimed here.

---

← Previous: [08 — CGACT Dispatch & Blending](08-cgact-dispatch-and-blending.md)  
[Index](../RE-EUPHORIA.md) · Next: [10 — Scaling & Rotation](10-cgact-scaling-and-rotation.md) →
