# Render-Layer Reverse-Engineering Plan (wgpu Port)

This document bridges [RE-EUPHORIA.md](RE-EUPHORIA.md) and [RENDER-2.0.md](RENDER-2.0.md). The goal is to ensure the Switch port's `yu-gfx` / `yu-render` (`wgpu` and `soft`) pipeline consumes the same engine-level layer state and timing as YU-RIS 0.474 (`euphoriaHD.exe`) and renders equivalent frames, verified directly against the original x86 compositor executed under Unicorn.

## 1. Architecture Finding: The Real YU-RIS 0.474 Render Pipeline `[S, U, C]`

Early static exploration hit an apparent contradiction: the binary imports only `Direct3DCreate9` and contains just two `DrawPrimitiveUP` sites (`0x40d735` under `CG[DXDRAW]` and `0x411afd` for final full-screen presentation), while the Euphoria script corpus uses `DXDRAW` (`kw 13`) **0 times**.

Full disassembly of both SDK (2012) and game (`game/euphoriaHD.exe`, 2014) builds, verified dynamically under Unicorn, resolves this completely:

1. **Main scene composition is a pure CPU multithreaded compositor**, entered every frame from the main tick `0x403f2c` [game `0x403fdc`]:
   - `0x41208c` (pre-tick bookkeeping)
   - `do { 0x404208 [0x4042b8]; } while ([0x7e06c0] != 0)` (VM scheduler, text step `0x404598`, WAIT)
   - `0x426c74 [0x426734]` (global E/A pending→live flush across the root tree)
   - 4-window loop calling `0x408618 [0x408968]` → **`0x421911 [0x421ecd]`** (recursive CPU scene compositor)
   - `0x412644 [0x41299c]` (frame pacing and next-frame skip flag `[0x5b3600]`)
   - `0x412748 [0x412aa0]` (fullscreen menu bar check)
   - 4-window loop calling `0x40f424 [0x40f780]` → `0x40f538` → `0x41127c` (uploads the single pre-composited CPU buffer of `window+0x124` via `UpdateSurface` and draws one full-screen quad; `game/yscfg.dat` dword[8] = 1 selects D3D9 present mode 2, with GDI `StretchDIBits` as fallback)
   - `0x412858 [0x412bb0]` (present FPS counter) → `0x412864 [0x412bbc]` (recursive dirty-state clear across the layer tree)
2. **Every layer group owns a CPU BGRA buffer (`img+0x90`)**:
   - `0x421911` scans siblings tail-to-head for a topmost opaque normal-mode occluder covering the dirty rect; if none exists, it zeroes the dirty rect and starts from the head (lowest Z).
   - Siblings are stored in ascending signed 64-bit Z order by `0x457c44` (strict `<` scan, so equal-Z nodes append at the tail). Updating `Z` via `CG` calls `0x429ecc [0x429954]`, which unlinks and re-inserts the node at the tail of its target Z bucket.
   - Groups (`node+0x30 != 0`) recurse in **post-order** with `in_DL = 1`, which forces `child_group->img+0x7e = 1 - in_DL = 0`. Consequently, a child group composites into its parent as an **opaque** surface (ignoring per-pixel alpha; modulated only by group `A` and optional `T/TID/TA` mask).
   - Blending dispatches worker thread `0x41cabc` jobs `0x65`–`0x68` (`0x41cf04 / 0x41cdc4 / 0x41cccc / 0x41cb9c` [game `0x41d3dc / 0x41d290 / 0x41d18c / 0x41d054`]) through four CPU blend-kernel tables at `0x787560..0x787740` [game `0x789300..0x7894e0`] initialized by `0x453650 [0x454f33]` (previously listed as `Command table A [?]` in `RE-EUPHORIA.md`).
3. **No per-layer GPU transforms exist on the main path**:
   - `CG[TSX/TSY]` are never read by `0x42041c`.
   - `CG[FX..FPY]` (`img+0x1b0..0x1f0`) are consumed only by the unused `DXDRAW` path (`0x40d040`), and appear **0 times** in the Euphoria corpus (`reverse/evidence/corpus/cg_kw_sets.tsv`).
   - `CG[SX/SY]` are pixel canvas dimensions: on groups they resize/zero the group canvas and synchronously flush + re-compose; on normal image layers (`FILE+SX+SY`) they allocate an `SX×SY` canvas filled with `0xFF000000` and copy the decoded image 1:1 to the top-left corner.
4. **Sampler state is configured once at D3D device setup** (`0x4599f8 [0x45bb20]`):
   - Startup defaults (`DAT_005966e4=1`, `DAT_005966e8=1`, `DAT_007e01e0=0`) set `MAGFILTER=LINEAR`, `MINFILTER=LINEAR`, `MIPFILTER=POINT`, and `ADDRESSU/V=CLAMP` on stages 0–2, and apply only to final full-screen scaling in `0x41127c`.

## 2. Core Strategy: Synchronous Unicorn Pixel Oracle

Because `0x421911` operates purely on CPU BGRA buffers with zero D3D9/GDI calls, Windows VMs, Wine, and apitrace are unnecessary for establishing rendering ground truth:

- **`reverse/scripts/uc_compositor.py`** loads the real 0.474 PE image into Unicorn, runs real startup initialization (`0x403254`, `0x453650`, `0x458cd5`), sets worker count `DAT_005966f4 = 1`, and replaces the Win32 `SetEvent` (`*0x56d23c`) and `WaitForSingleObject` (`*0x56d238`) IAT slots with a 17-byte synchronous x86 trampoline that invokes the real worker (`0x41cf04 / 0x41cdc4 / 0x41cccc / 0x41cb9c`) inline.
- Arbitrary layer trees, Z updates, nested groups, clips, blend modes, and mask transitions run directly through the original machine code on macOS in under a second, producing 100% deterministic BGRA reference pixels and composition event traces.
- Rather than inventing a parallel external JSON scene schema, oracle vectors plug directly into the existing Rust `CompositorFrame` / `SoftRenderer` / `WgpuRenderer` test harness (`engine/crates/yu-gfx/src/state.rs`, `engine/crates/yu-engine/src/capture.rs`) and `matrix` differential suite.

## 3. Scope, Evidence Rules & Non-Goals

**Evidence grades:** `[S]` static disassembly/decompilation, `[U]` Unicorn dynamic execution of original machine code, `[C]` Euphoria corpus scan, `[M]` SDK manual intent, `[?]` uncovered. Every `[U]` conclusion has a reproducible script in `reverse/scripts/`, JSON evidence in `reverse/evidence/`, and a checksum entry in `reverse/SHA256SUMS`.

**Explicit non-goals:**
- D3D9 texture tiling (`0x40b438`), `D3DFORMAT`, mip chains, `LockRect`, vertex strides, or `DrawPrimitiveUP` API call parity.
- Unused `DXDRAW` (`0x40d040`), `FX..FPY`, `TSX/TSY`, `TRANSITION2`, `RID`, and pixel-shader blend modes 4/8/10–18 (0 sites in Euphoria).
- Windows GDI glyph pixel equality and x86 MMX 2-pixel pair vs. odd-tail 1-LSB rounding quirks (`0x4020d4`, `0x401124`).
- Windows VM / Wine / apitrace screenshot differentials or official per-frame command counts.

## 4. Streamlined Execution Plan (3 Slices)

The original 8 tasks (R1–R8) and 4 milestones (M0–M3) consolidate into 3 execution slices:

### Slice 1 — CPU Compositor Oracle (Closes R1, R2, R7)

- **Scripts:** `reverse/scripts/uc_compositor.py`, `reverse/scripts/run_render_compositor.py`
- **Evidence:** `reverse/evidence/render_compositor_vectors.json` (8 suites, all passing `[U]`)
- **Verified rules:**
  - **R1 Traversal & Z:** Ascending signed 64-bit Z (`0x457c44`), FIFO same-Z tie-break, `0x429ecc` unlink + tail reinsertion on any `CG[Z=...]` update (including re-assigning the same Z), visibility skips (`E=0`, `A=0`, `0×0`, `TA=0` mask), and tail-to-head occluder culling (requires `E=1`, `MODE=0`, `A=256`, `flag7e=0`, no partial mask, full dirty-rect coverage).
  - **R2 Coords, Groups, `FILE+SX+SY`, Blends & Masks:** Parent-local integer coordinates `(x, y)` with `0x4227c0` clipping and sub-rect dirty preservation; post-order child group recursion with `in_DL=1 → flag7e=0` (group rendered onto cleared black buffer, then composited opaquely into parent with group `A` and mask; empty visible groups still clear/draw black; hidden `E=0` groups still refresh dirty child buffers before being skipped on parent); normal `CG[FILE+SX+SY]` allocates `SX×SY` filled with `0xFF000000` and copies top-left 1:1 (`FILE=''` leaves `(0,0) = (128,128,128,0)` and all other pixels `(0,0,0,255)`); CPU blend modes `0/1/2/3/5/6/7/9` across `flag7e ∈ {0,1}` × `A ∈ {128,256}`; `T/TID/TA` mask transitions via `0x767060` LUT (jobs `0x66`/`0x68`, `TA=0` skipped, `TA=256` drops mask to `0x65`/`0x67`).
  - **R7 Boundaries:** `1×1`, `1×3`, `3×1`, `3×3`, `0×0`, negative/overhanging/off-canvas origins, extreme 64-bit Z (`±2^62`), alpha sweep `{0, 1, 127, 128, 254, 255, 256}`, empty/single-child/hidden groups.

### Slice 2 — Frame Timing, Samplers, Switch Present Contract & Rust Parity (Closes R3, R4, R5)

- **R3 Frame Timing (`reverse/scripts/run_render_frame_timing.py` → `reverse/evidence/render_frame_timing_vectors.json`, 4/4 passing `[U]`):**
  - Normal tick sequence: `0x41208c` → `0x404208` → `0x426c74` (E/A commit) → `0x408618`/`0x421911` (compose sees newly committed live alpha) → `0x412644` → `0x412748` → `0x40f424`/`0x40f538` (present) → `0x412858` → `0x412864` (clears dirty flags across tree).
  - Rerun flag `[0x7e06c0]`: loops `0x404208` before `0x426c74` and `0x421911`.
  - Frame skip `[0x5b3600]`: still runs VM and E/A flush `0x426c74`, skips compose (`0x408618`), present (`0x40f424`), and dirty clear (`0x412864`), preserving dirty state for the next drawn frame.
  - Group `CG[ID='G/' SX=...]`: synchronously runs `0x426c74` then `0x421911` inside `CG`.
- **R5 Sampler States (`reverse/scripts/run_render_samplers.py` → `reverse/evidence/render_sampler_vectors.json`, 4/4 passing `[U]`):**
  - Real `0x4599f8` against fake D3D9 device proves startup defaults (`MAGFILTER=LINEAR`, `MINFILTER=LINEAR`, `MIPFILTER=POINT`, `ADDRESSU/V=CLAMP`, `FVF=0x444` for present mode 2) and config switches (`0/1/2` and `-1/0/1/2`).
  - Matches `engine/crates/yu-engine/src/engine.rs:3736` (`TextureFilter::engine_settings(Linear, Linear, Point)`).
- **R4 Screen Mapping (Explicit Switch Port Contract `[S]`):**
  - Windows `0x41127c` fullscreen modes (`0x7e046c` 0=centered 1:1, 1=fit-width, 2=fit-height, 3=stretch; plus D3D9 half-texel vertex bias) are Windows desktop display policies.
  - The Switch port contract is fixed in `engine/crates/yu-host-switch/src/viewport.rs` (`fit_viewport`: 4:3 aspect-preserving centered letterbox/pillarbox to 1280×720 / 1920×1080 with linear present filtering; WebGPU/deko3d pixel centers need no D3D9 `-0.5` offset).
- **Direct Rust Parity Wiring:**
  - `engine/crates/yu-gfx/src/state.rs`: fixed `CG[Z=...]` tail reinsertion (`reinsert_z_tail`, matching `0x429ecc`→`0x457c44`) with unit test `cg_z_update_reinserts_at_tail_of_target_z_bucket`.
  - `engine/crates/yu-render/src/soft/render.rs`: aligned offscreen group opacity in `render_screen_snapshot` (`px[3] = 255`) with the main `SoftRenderer` pass and `WgpuRenderer` (`OPAQUE_TEX = 1u`).
  - `engine/crates/yu-engine/src/capture.rs`: added `compositor_oracle_z_reinsert_group_opaque_and_clipping_{soft,gpu}` running Slice 1 oracle scenarios end-to-end through `GfxState`, `SoftRenderer`, and `WgpuRenderer`.

### Slice 3 — Residuals & Real-Game Acceptance (Closes R6, Replaces R8)

- **R6 Residuals (`reverse/scripts/run_render_residuals.py` → `reverse/evidence/render_residual_vectors.json`, 2/2 passing `[U]`):**
  - `CGINFO[COLOR]` (`0x437600`): verified local-coordinate `(0..w-1, 0..h-1)` bounds check, `B | (G<<8) | (R<<16)` packing (including `(128,128,128,0)` → `0x808080`), and `-1` for negative, `>= w/h`, and world-offset queries.
  - `SAVE` thumbnail serializer (`0x445b34` + real `zlib` `0x482b04`): verified slot header `[1, 1, 0, 0] + u32(comp_len) + u32(raw_len)`, inner `u32(0x600) + u32(w*h*4) + 0x600-byte image header + raw BGRA pixels`, and byte-identical `zlib.decompress` round-trip on both `2×2` and Euphoria's `112×84` thumbnail dimensions.
  - `REVERSE`: channel inversion already covered by existing kernel vectors; no further investment needed.
- **R8 Acceptance (Aligned with `RENDER-2.0.md`):**
  - Automated parity uses Slice 1–3 Unicorn vectors, `cargo test` (`yu-gfx`, `yu-render`, `yu-engine`), GPU command matrix, and fixed/incremental random exploration.
  - Visual approval uses the existing `euphoria-perf --gpu --scenario title-config,menu-config,s139-sprites,hover-buttons --shots` replay workflow rather than external Windows traces.

## 5. Dual-Build Address Map `[S]`

| Subsystem | SDK (2012) | Game `euphoriaHD.exe` (2014) | Role |
|---|---|---|---|
| Main frame tick | `0x403f2c` | `0x403fdc` | VM loop → E/A flush → compose → pace → present → dirty clear |
| Per-window compose gate | `0x408618` | `0x408968` | Checks window/root visible & `+0x4a` dirty, calls compositor |
| CPU scene compositor | `0x421911` | `0x421ecd` | Occluder cull, ascending-Z traversal, post-order groups, worker dispatch |
| Worker jobs `0x65 / 0x66 / 0x67 / 0x68` | `0x41cf04 / 0x41cdc4 / 0x41cccc / 0x41cb9c` | `0x41d3dc / 0x41d290 / 0x41d18c / 0x41d054` | Row loops for opaque/alpha × plain/mask composition |
| CPU blend kernel tables | `0x787560..0x787740` (init `0x453650`) | `0x789300..0x7894e0` (init `0x454f33`) | Per-mode, per-alpha CPU blend function pointers |
| Z-sorted insert / Z-update reinsert | `0x457c44` / `0x429ecc` | `0x4592d4` / `0x429954` | Strict `<` insertion; unlink + tail reinsertion on `CG[Z=...]` |
| Per-window present / D3D full-screen quad | `0x40f424 / 0x40f538 / 0x41127c` | `0x40f780 / 0x40f894 / 0x4115d8` | Uploads single composited root buffer to backbuffer |
| Frame pace / FPS inc / dirty tree clear | `0x412644 / 0x412858 / 0x412864` | `0x41299c / 0x412bb0 / 0x412bbc` | Frame-skip flag `[0x5b3600]` and post-present dirty reset |
| D3D device & sampler setup | `0x4599f8` | `0x45bb20` | `SetFVF`, `SetRenderState`, `SetSamplerState` (`LINEAR/LINEAR/POINT/CLAMP`) |
| `CG` normal `FILE+SX+SY` canvas | `0x42041c` | `0x420900` | `0xFF000000` fill + 1:1 top-left copy of loaded buffer |
| `CGINFO[COLOR]` / `SAVE` thumbnail | `0x437600` / `0x445b34` | `0x437114` / `0x446a6c` | Local-coord `B\|G<<8\|R<<16` read; `0x600` header + pixels + zlib |

## 6. Port Parity Audit & Explicit Contracts

| Item | Original 0.474 `[U]` | Current Port (`yu-gfx` / `yu-render`) | Status / Decision |
|---|---|---|---|
| Z ordering & `CG[Z=...]` reinsertion | Strict `<` ascending Z; `CG[Z]` moves node to tail of target Z bucket | `yu-gfx/src/state.rs` (`reinsert_z_tail`) | **Closed & fixed** |
| Child group opacity (`in_DL=1 → flag7e=0`) | Child group cleared black, composited opaquely into parent using group `A` / mask | `wgpu` (`OPAQUE_TEX=1u` in `quad.wgsl`), `soft` (`px[3]=255` incl. snapshot replay) | **Closed & aligned** |
| Default sampler state | `LINEAR / LINEAR / POINT / CLAMP` (stages 0–2, present scaling only) | `yu-engine/src/engine.rs:3736` (`Linear / Linear / Point`) | **Closed & aligned** |
| Switch screen mapping | Windows `0x41127c` modes 0–3 (`0x7e046c`) | `yu-host-switch/src/viewport.rs` (`fit_viewport`, 4:3 centered, linear) | **Explicit Switch contract** |
| `CG[FILE='' SX=w SY=h]` fill | `(0,0) = (128,128,128,0)`, all remaining pixels `0xFF000000` `(0,0,0,255)` (`0x42041c`) | G050h publishes an immutable Snapshot with transparent-grey origin and opaque-black expansion (`yu-gfx/src/state.rs`) | **Closed & fixed** |
| `MEIDO` (`0x42ef58`) | `lut[x] = x + (((255−x)*max(v−128,0)) >> 7) − ((x*max(128−v,0)) >> 7)` per B/G/R byte of `SET`, low byte stored | `yu-gfx/src/surface/glyph.rs` (`meido_channel`), WGSL `transform.wgsl` mode 3 | **Closed & fixed** (1,036 pixels) |
| `CG[MID]` mask channel | Alpha ← mask **byte 0 (Blue)**; flag `+0x7e` set | `FrozenSurface::masked`, `soft::render` `mask_alpha`, WGSL `composite.wgsl` mode 3 | **Closed & fixed** |
| `CG[T/TID/TA]` mask transition | Integer LUT at `0x767060`: hard threshold for `TA=256`, otherwise `clamp((m*TA)>>1 + (TA>>1)*t − 128*TA + t, 0..255) + 1`; `eff = (raw*A) >> 8`, `eff <= 1` transparent | `yu_gfx::mask_transition_alpha`, `surface/composite.rs`, `soft::render`, WGSL `transition_psc.wgsl` | **Closed & fixed** (17,920 LUT entries) |
| `CGINFO[ONMOUSE/ONMOUSE2/ONMOUSE3]` | Window client bounds check, ancestor-group offset accumulation, `B\|G<<8\|R<<16` / alpha / `A<<24\|R<<16\|G<<8\|B`; `E=0`/`A=0` still return the pixel | `yu-gfx/src/state.rs` (`query_onmouse`) | **Closed & fixed** |
| Sound pan out of range | `p < 0` or `p > 512` → centre (0 dB) | `yu-sound/src/mixer.rs` (`pan_hundredths_db`) | **Closed & fixed** |
| `MODE=1` Add (`flag7e=1`) | `flag7e=0` pair loop: `min(dst + src*a, 255)`; `flag7e=1` (`0x4149d8/0x414a7c`): `dst + ((min(dst+src,255)-dst)*a >> 8)` (`227` vs `255` at `dst=200,src=200,a=128`) | Fixed-function GPU `SrcAlpha / One / Add` (`min(dst + src*a, 255)`) | **Explicit port contract** (avoids per-draw dst ping-pong on Switch GPU; reopen only if real Euphoria scenes show visible highlight error) |
| `MODE=2` Subtract | CPU `0x414cc4` uses `max(src - dst, 0)`; D3D9 `0x40d040` uses `dst*(1-src)` | `wgpu`/`soft` match `0x40d040` (`ZERO / INVSRCCOLOR / REVSUBTRACT`) | **Explicit port contract** (0 sites in Euphoria) |
| Empty visible group (`ops.is_empty()`) | Clears/draws black `SX×SY` rect into parent | `yu-gfx` omits offscreen pass for empty groups | **Explicit optimization contract** (reopen if any script relies on empty-group black fill) |
| MMX pair vs odd-tail rounding (`0x4020d4`, `0x401124`) | 1-LSB difference between 2-pixel SIMD pairs and trailing odd pixel | Uniform per-pixel arithmetic | **Explicit non-goal** |

## 7. Status & Reproduction

| ID | Task | Priority | Status | Evidence |
|---|---|---|---|---|
| R1 | Scene traversal, Z, reinsertion & occlusion | P0 | **Closed `[U]`** | `reverse/evidence/render_compositor_vectors.json` |
| R2 | Coordinates, clipping, groups, `FILE+SX+SY`, CPU blends & masks | P0 | **Closed `[U]`** | `reverse/evidence/render_compositor_vectors.json` |
| R3 | Frame timing, rerun, frame skip & early commit | P0 | **Closed `[U]`** | `reverse/evidence/render_frame_timing_vectors.json`, `ea_sequence_vectors.json`, `scheduler_vectors.json` |
| R4 | Screen mapping & Switch presentation | P1 | **Closed (Switch contract) `[S]`** | `0x41127c` disassembly; `engine/crates/yu-host-switch/src/viewport.rs` |
| R5 | Sampler & filter states | P1 | **Closed `[U]`** | `reverse/evidence/render_sampler_vectors.json` |
| R6 | `CGINFO[COLOR]` & `SAVE` thumbnail residuals | P1 | **Closed `[U]`** | `reverse/evidence/render_residual_vectors.json` |
| R7 | Degenerate & boundary cases | P1 | **Closed `[U]`** | `reverse/evidence/render_compositor_vectors.json`, `render_boundary_vectors.json`, `render_dirty_vectors.json` |
| R8 | Reference frames & end-to-end acceptance | P1 | **Integrated (Unicorn oracle + Rust `soft`/`wgpu` + `euphoria-perf`)** | `yu-gfx` / `yu-engine` oracle tests; `RENDER-2.0.md` §7 |
| C1 | Corpus-driven `(command, keyword_set)` audit | P0 | **Closed `[C]`** | `reverse/evidence/corpus_coverage_audit.json` |
| C2 | `MEIDO`, `CG[MID]`, `CG[T/TID/TA]` mask semantics | P0 | **Closed `[U]`** | `p0_tone_kernel_vectors.json`, `p0_transition_mask_vectors.json` |
| C3 | `CGINFO[ONMOUSE*]` hit testing | P0 | **Closed `[U]`** | `p0_cginfo_vectors.json` |
| C4 | `VARACT`/`VARINFO`/`SAVE` arrays/strings | P1 | **Closed `[U]`** | `p1_var_save_vectors.json` |
| C5 | `WORD`/`FONTINFO`/`MATH`/`MATH3D`/`WINDOWINFO` | P1 | **Closed `[U]`** | `p1_word_font_math_win_vectors.json` |
| C6 | Volume/pan, `FPS`/`INPUT`/`MOUSE`, `MOVIEINFO`/`YMVINFO`/`TASKINFO`/`FILEINFO` | P2 | **Closed `[U]`** | `p2_system_media_vectors.json` |

### Reproduction commands

```sh
# 1. Regenerate and verify all new render-layer Unicorn vectors (from repo root)
python reverse/scripts/audit_corpus_coverage.py
python reverse/scripts/run_render_compositor.py
python reverse/scripts/run_render_frame_timing.py
python reverse/scripts/run_render_samplers.py
python reverse/scripts/run_render_residuals.py
python reverse/scripts/run_p0_transition_mask.py
python reverse/scripts/run_p0_cginfo.py
python reverse/scripts/run_p0_tone_kernels.py
python reverse/scripts/run_p1_var_and_save.py
python reverse/scripts/run_p1_word_font_math_win.py
python reverse/scripts/run_p2_system_media.py
(cd reverse && shasum -a 256 -c SHA256SUMS)

# 2. Verify Rust render-layer oracle parity (from engine/)
cargo test --profile fast --locked -p yu-gfx -p yu-render -p yu-sound -p yu-engine --lib -- --test-threads=1
cargo test --profile fast --locked -p yu-engine --lib gpu_masked_transition_pixels -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-engine --lib compositor_oracle_z_reinsert_group_opaque_and_clipping_gpu -- --ignored --test-threads=1
```
