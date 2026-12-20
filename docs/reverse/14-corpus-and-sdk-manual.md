# Euphoria Corpus Statistics and SDK Manual (Volume 14)

Corpus bytecode statistics over the 588 compiled scripts, settings-screen `es_config` behavior, and the 0.474 SDK
manual essentials vs machine-code facts.

← Previous: [13 — SAVE, LOAD & Snapshots](13-save-and-snapshots.md)  
[Index](../RE-EUPHORIA.md) · Next: [15 — Port & Emergency Screen](15-port-contracts-and-emergency-screen.md) →

## Contents

- [§11 Euphoria corpus statistics](#11-euphoria-corpus-statistics-s-u-c-p)
- [§11.1 Why the settings screen produces many "empty renders"](#111-why-the-settings-screen-produces-many-empty-renders-c-s-p)
- [§12 SDK manual essentials](#12-sdk-manual-essentials-m)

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
`bootstrap.py --manual-dir` (see [`21-reproduction-setup-and-evidence.md`](21-reproduction-setup-and-evidence.md#177-known-external-boundaries)).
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

← Previous: [13 — SAVE, LOAD & Snapshots](13-save-and-snapshots.md)  
[Index](../RE-EUPHORIA.md) · Next: [15 — Port & Emergency Screen](15-port-contracts-and-emergency-screen.md) →
