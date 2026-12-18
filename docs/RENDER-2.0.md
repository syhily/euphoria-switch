# Switch 2.0.0 · Final Design and Technical Acceptance

[GOAL-2.0.md](GOAL-2.0.md) tracks the queue and status. This document keeps only the current design, hard gates, and reproduction entry points. The full semantic and rendering reverse-engineering basis is [RE-EUPHORIA.md](RE-EUPHORIA.md) (rendering pipeline and contracts in §8.3); inspect older revisions with `git show <SHA>:docs/RENDER-2.0.md`. Paths are relative to `crates/`.

## 1. Semantic authority and 2.0.0 scope

1. The in-game 0.474 build of Euphoria is authoritative; the SDK build provides cross-proof. Reverse-engineered `[S]`, real-instruction Unicorn `[U]`, and corpus `[C]` evidence take precedence over upstream 0.495 rules, old implementation comments, and implementation inferences.
2. No Windows runtime, micro-script, screenshot, or GDI differential verification. Correctness sources are static control flow and integer formulas, Unicorn vectors, independent mathematical references, real game replay, and manually approved keyframes. Reference executors must not generate expected values by calling production pixel kernels.
3. Adopt these six established conclusions directly: SIZE2 creates no new alias; COPY2 copies at command time and holds independent pixels; MERGE reads the old source/target before writing in place; TEXT and images share one surface and keep no separate base image; SAVE captures at the command position; physical buffer allocation may be optimized for this port, but observable results must match.
4. RESIZE, BNO/FONT, both SIZE2 paths, SIZE4, SAIDO, and ROTATION=1 are closed by static reverse engineering and Unicorn evidence; formulas and vectors are in `RE-EUPHORIA.md`. Compiled corpus evidence only reaches SAIDO SET=32/128 and RZ=0, but SD/RZ save files are not clamped and high-gain/ROTATION states are reachable-by-state. A compatible implementation must keep them; an absolute unreachability claim requires a complete official execution trace. ROTATION RZ can be written by effects and saved, so runtime hits cannot be excluded. The original has no pre-baked bitmap atlas; this port's font stack owns proportional/bitmap text layout and rasterization as an independent contract, verified by layout properties and manually approved keyframes rather than Windows GDI pixel equality.

## 2. Command, layer, and pixel protocol

### CG / layer state

- A missing image layer without FILE/RID creates no node through CG, including A, E, and all other attributes; only `FILE=''` creates the 1×1 `(128,128,128,0)` transparent-gray pixel. Creation also requires the 0.474 Z rule, with error mode following ERROR configuration. Remove the old A-rule and its reference-model branch.
- On an existing layer, FILE synchronously switches to a new logical content generation and resets dimensions, text, and related state. Immutable decode caches may be shared; the previous writable layer version must not be reused. RID is the only original object alias; Euphoria does not use it, and 2.0.0 does not add its resource tree.
- E/A are split into pending and live. Ordinary CG property writes modify only pending state; normal CGACT/FILE/RESIZE/SIZE do not commit, while frame boundaries, group-ID CGACT, and group SX/SY flush the whole tree. Relative A uses live A; consecutive relative writes do not accumulate pending state. CGINFO[E/A] and frame composition read live state. COPY preserves the target's pending E; see `RE-EUPHORIA.md §7.1a` for the complete state table.
- Layers with E=0 are excluded before frame Pass planning; hiding does not skip CGACT writes. Zero-sized layers keep ID, attributes, existence, and an empty content version, but allocate no texture or Pass. Alpha=0 may omit the final invisible draw, but not later readable surface writes.
- CGEND releases path ownership. Frozen copies, groups, text, save readbacks, and in-flight GPU work each hold a reference; release to the pool only after the last reader is gone and GPU work completes. Rebuilding under the same name and FILE rebinding use a new generation.

### CGACT / text / SAVE

- CGACT uses the fixed 0.474 keyword priority; a command performs at most one pixel operation. After SIZE or MEIDO succeeds the command ends immediately and must not execute a following MEIDO/RECTPAINT. ID is resolved once. Ordinary X/Y/X2/Y2 clamp to w−1/h−1; only the designated 12 geometry/blend keywords keep raw signed regions, excluding RECTPAINT/TEXT. Handle empty regions per operation: reverse RECTPAINT3 may set the transparency flag, reverse MERGE2 does not, and they must not share a blanket short-circuit.
- Ordinary regions include X2/Y2 endpoints; RESIZE is the exception, where X/X2/Y/Y2 are left/right/top/bottom relative expansion or cropping amounts. COPY copies pixels and the live/pending attributes listed by reverse engineering; COPY2 copies pixels only. Both clamp ordinary regions and output compact w/h, freeze at the command position, and a later source rewrite, destruction, or same-name rebuild does not affect the copy. Subsequent operations, SAVE, and readback consume only the copy's logical size without restoring the source canvas or padding transparency.
- MERGE/MERGE2 execute exactly the four integer formulas in `RE-EUPHORIA.md §7.5`, including the S=256 MERGE2-specific branch, division rounding, and low-byte wrap on all results. Saturating/clamping substitutes are forbidden.
- TRANSITION uses `f=min(SET,255)+1` in three segments, with the same integer rule for all four channels: `f<128` is `A+((B−A)·f>>8)`, `f=128` is `(A+B+1)>>1`, and `f>128` is `B+((A−B)·(256−f)>>8)`; negative values use arithmetic right shift. Do not substitute the old alpha-weighted interpolation or ordinary midpoint formula.
- RESIZE fills transparent gray; SIZE2 direct/threaded rounding are verified separately, with Modern defaulting to threaded and direct only in the explicit Legacy profile. SIZE4=4 implements actual integer box filtering, width ratio, and X/Y offset; default `r=2` uses pavgb and divide only in explicit Legacy; generic ratios preserve signed 16-bit accumulation wrap and low-byte storage (unused SIZE4=1 writes only partial output). SAIDO implements the full SET domain, including corpus values 32/128 and high-gain decrement; ROTATION keeps the complete implementation per the original 96 kernel vectors. ROTATION produces an immutable Snapshot at command time and the GPU never reinterprets pixels; self negative rotation writes newly allocated `0xCC`, while a reused target keeps original pixels. SAIDO's SET front end only checks unsigned 0…256 and does not clamp to 32/128; RZ has no range check. Both are reachable-by-state and must not drop branches because corpus use is sparse. REMALLOC reuses the allocation but still runs the pixel kernel; vectors are in §7.7b–§7.8c.
- Every image decode exit normalizes Alpha=0 pixels to RGBA `(128,128,128,0)`; the empty-file 1×1 transparent layer follows the same rule. For `FILE=''` with SX/SY, only `(0,0)` keeps that transparent gray; all extended pixels are `(0,0,0,255)`, published as an immutable Snapshot that later commands can modify. RECTPAINT2 changes only Alpha, so transparent RGB and the extended region remain observable through later commands.
- TEXT selects the text layer without clearing it. Proportional and BNO-selected font paths each complete layout/glyph generation, then draw sequentially onto the same writable surface. Euphoria's BNO=1 uses ANTIALIASING=0, BOLD=0, and default DRAWMODE=0: the 1-bpp path writes the whole cell, with foreground color for ink and background color for non-ink, both Alpha=255; optional DRAWMODE=1 writes only ink and preserves non-ink target pixels. Out-of-bounds cells are rejected as a whole, with no source-over fallback. PageClear clears the current text layer's whole surface to zero RGBA and resets text-derived state; a full page stops advancing without automatically clearing.
- CGINFO[COLOR] SET/SET2 are layer-local coordinates indexing the current CPU surface directly, packed as `B|G<<8|R<<16`; negative coordinates or `x>=w/y>=h` return −1, without subtracting layer X/Y. ONMOUSE variants still use world coordinates.
- SAVE captures the complete frozen version of the layer for ID at command execution, without waiting for frame end or rebuilding the whole frame in software. Euphoria's 112×84 is a scripted pre-shrunk source; what is saved is the content at that moment.
- LOAD is not a machine snapshot: variable LOAD writes only declared variables without triggering LET system-variable side effects; image LOAD immediately rebuilds the target layer, restoring only w/h/pixels and discarding other saved header fields, with the new image at live E=1/A=256 and pending cleared. Tasks, control flow, text progress, sound, RNG, and input latches are not implicitly restored by LOAD. This port's same-version full-game snapshot must explicitly save those states and frozen layer versions per `RE-EUPHORIA.md §9.2`, and verify continuation from the next command after loading.

### Compositing and blending

- Groups and the screen freeze ordered children, transforms, clipping, blending, and content versions at the command position. Static subtrees may be cached; complex children are evaluated independently and merged at their original Z position. One unsupported child must not force the whole group back to historical replay.
- The fixed pipeline strictly follows the reverse-engineered D3D9 states. wgpu MODE=2 is `ZERO / INVSRCCOLOR / REVSUBTRACT`, color `dst*(1-src)`. The CPU path (software main path and GfxState group/screen frozen composition) executes `kernel(dst_row, src_row, A, w*4)` row by row per `RE-EUPHORIA.md §8.3.3`, with MODE=2 as `max(src−dst,0)`; the independent Model reproduces the same kernel with its own row jobs and passes the same game-build evidence. Euphoria actually uses only MODE=1; the established general formulas remain implemented and tested.
- Unused shader modes keep their current state and explicit diagnostics and are not new adaptation work. The roles of layer Alpha and pixel Alpha are determined by the corresponding command/composition formula; do not invent a unified approximation.

## 3. Surface and GPU architecture (X1, X6, H1–H4)

```text
CG / CGACT / WORD / SAVE
        ↓ command-time freeze of inputs, properties, parameters, and order
publish immutable logical version ── no readers: keep recoverable representation, skip physical work
        ↓                                  small operations: execute directly on CPU by measurement
local invalidation propagation             large surfaces: GPU batched encode and submit
        ↓
target readback / same-tick SAVE / CGINFO wait only for target dependency
        ↓
final visible-set composition → GPU completion → last reference released → resource to pool
```

1. **Single resolution**: Asset Runtime resolves FILE to an immutable content key and generation; Surface Runtime resolves images, solid colors, empty surfaces, copies, crops, text, groups, and screens into frozen inputs. Names, paths, and texture IDs are never pixel versions.
2. **Single authoritative write**: `SurfaceEdit` defines operations; `update_surface` owns read-before-write, copy-on-write, and version publication. Physical storage may be reused when exclusive and order-safe; logical behavior need not mimic original malloc/realloc.
3. **Recoverable deferral**: A live version holds at least one of immutable CPU pixels, protected GPU resources, reloadable raw data at a fixed generation, or complete immutable dependencies. Materialize before dependency invalidation when this cannot be guaranteed. Hidden, 0×0, 1×1, and constant surfaces use lightweight representations without changing CGINFO/SAVE/subsequent operation results.
4. **Local execution**: Local content/property versions propagate invalidation to ancestors, and static subtrees are cached. Do not build the screen contract key from per-frame full logs, text hashes, and Pass hashes. Record recomputed subtrees, cache hits, and unrelated full traversal counts.
5. **Bounded dependencies**: Writes with no readers and fully overwritten targets may be eliminated; break dependencies on completion and bound dependency depth, in-flight resources, and cached bytes. Forbid per-command submission, full-texture readback for ordinary image operations, and repeated CPU/GPU transfers.
6. **Single path**: Migrated operations must show zero entries into old logs/historical replay, zero frozen-state fallback lookups to current sources, and zero whole-frame software rebuilds for SAVE. Retire `push_copy_log`, `push_image_log`, `replay_snapshot` and other last readers item by item and delete dead state. GPU and the independent CPU reference consume the same frozen semantics, while mathematical expectations are implemented independently.
   Current state: `update_surface` is the single execution authority for pixel operations. Operations deferred because source pixels are not resident retry in log order at the next `FrameStart` through the same `cgact_image` path (`retry_deferred_image_ops`; later operations sharing a layer with an earlier still-deferred operation stay behind it, and subsequent same-layer operations temporarily leave the log during retry). Success removes them from the log, and the renderer no longer replays them. `FX/FY/FX2/FY2` regions execute at command time in hundredths of a pixel (`scaled_hundredths`), deleting the 0.495 frame-time recomputation from fractional layer position. Scaling reuse is keyed by the input layer's `TextureRef` (frozen version id or asset key), never by a raw buffer address. `RESIZE` freezes at the command too (`SurfaceEdit::Resize` → `FrozenSurface::resized`, the §7.7b geometry with the whole-area default for omitted deltas; `resize_into_id2_matches_the_engine`). Text draws of every style freeze at the command through the host rasterizer (`paint_command_text`: the renderer's own composer lays out outline passes, stroke, gradation and blend mode), and a frozen version carries the file's transparency flag onto the layer. Remaining log readers are text-layer source SIZE/RECTPAINT and screen `COPY2` whose inputs are not resident at the command; they are renderer requests that compose pixels from frozen inputs and return a frozen version to GfxState.

## 4. AOT and asset optimization (A1–A8, C4, X5)

### Compilation and execution

- Build time performs instruction/parameter prebinding, structured control-flow validation, IR validation, and AArch64 code generation. Normal scripts use native code; precompiled archive IR and bound runtime cover 100%, with zero generic/unbound/runtime lowering. Missing packages, corruption, and ABI mismatch have diagnostics and safe fallback.
- Native control flow preserves `(script, pc, task, if_depth, loop_depth, gosub_depth, counters/limits, return slots)` exactly. IF/LOOP/GOSUB limits, LOOP 0, BREAK/CONTINUE, GO label depth, and the fact that RETURN does not restore IF/LOOP all follow the reverse-engineered behavior.
- Prioritize fusing integer-to-string, concatenation, and path normalization; intern strings/paths stably and prebind CG parameters; then handle nested backedges, static calls/returns, induction variables, and cross-fragment forwarding/CSE/DCE. Materialize at barriers, merges, aliases, exceptions, yields, and save points as required.
- Constant folding shares semantics with runtime `int_binary`: division/modulo by zero returns 0, signed integer arithmetic wraps, `INT64_MIN/-1` wraps, NaN/Inf/out-of-range float-to-int returns `INT64_MIN`, and array bounds/undeclared-variable failures follow the 0.474 error path. String 4 KiB overflow and over-deep break/continue are original memory corruption and must not be disguised as truncation or normal jumps; complete vectors are in `RE-EUPHORIA.md §15.3a`.
- The 75 system-variable root writes split into 24 dedicated stores and 51 generic input-counter writes. Dedicated stores clear/set empty strings and clear window events, menu codes, keyboard/mouse LAST latches, or text context without executing window/menu actions, clearing layers, or rebuilding glyphs; generic writes keep the `_INP` index limit, state-dependent positive write-back, and subsequent input-event updates without injecting input. Per-site tables are in `RE-EUPHORIA.md §15.4/§15.4a`.
- Each fused/linked prefix executes once. `--unfused`, `--pump-cap 200000`, and combinations compare PC, variables, stack, return values, events, waits, scheduling, and first divergence; no extra allocation when `--native-profile` is off.
- `LetStrParts`/`DeclareStrParts` work in ordinary and split native loops and direct chains. Native writes reuse `eval_str_parts_into` and the same scratch; literals, variables, arrays, system strings, and integer decimal formatting share existing semantics; evaluation/write failure does not advance PC, and a successfully committed prefix is not repeated as the original path resumes.
- Prebound `Plan::Cg` uses the same native rule. Runtime IR and generated code share `apply_compiled_cg`, including dynamic ID/IDNO, parameter values, offsets/negation, scratch recycling, and host calls. On failure PC does not advance, and a successful CG must not execute again outside the native block.
- `Plan::CgAct(index)` stores four ID/IDNO groups, slots, and ordinary parameters in `CgActPlan`, keeping archived tag 28 at `Op<=24` bytes. Runtime and native code share `apply_compiled_cgact` and construct one host CGACT; `GfxState` still owns fixed keyword priority, single ID resolution, freezing, and pixel operations. PGO uses a minimum 100 hits and independent cost weighting for direct CGACT, keeping the original 960 blocks plus at most 32 CGACT-retention blocks so new sites do not crowd out old hot sites.
- The CGACT path interns immutable `ParsedPath` by raw ID content through a 4096-entry `PathInterner`; IDNO and directory paths keep full normalization. The cache stores only an Arc and a copy of raw bytes; it owns no layer generations and is not saved. Same-name destroy/rebuild, script edits, and different translated content cannot hit stale pixel state. perf reports `path_intern` hits, misses, and entries separately.

### Assets and slow frames

- FILE command semantics cannot be skipped by caches; cache keys point to immutable file bytes/generations, decode results may be shared, and layer versions/writable state are created fresh each time. Measure first read, repeated read, first decode, repeated decode, upload, eviction, and re-upload separately.
- Build time extracts scene/menu resource sets, hot order, sizes, and next-scene hints; asynchronously read/decode before first use and constrain upload with time and byte budgets. Empty files, solid colors, zero-size, and 1×1 surfaces skip pointless GPU allocations.
- Settings-button gains come from AOT string/path elimination, eliminating fake nodes, lightweight no-ops, and local frame invalidation; never cache script-created writable slice results across frames.
- Report VM, dispatch, host, strings, I/O, decode, upload, surface, GPU, synchronization, and present separately for startup, settings open/close/reopen, story text, menu buttons, animation, large sprites, save/load, and CG gallery. Microbenchmark and dispatch reductions must not be extrapolated into end-to-end multipliers.

## 5. Correctness and exploration (C1–C4, E1–E8)

### Operation × source matrix

`Matrix` = parameterized independent pixel matrix; `Case` = targeted/local combination; `TBD` = to be added; `—` = operation does not accept that source. Images are resident by default; text includes proportional and bitmap; groups/screens cover their legal children. Every new source extends the independent model, generator, reducer, and real follow-up consumption in the same change.

| Operation | Image | Solid color | COPY | Cropped | Text | Group | Screen |
|---|---|---|---|---|---|---|---|
| COPY / COPY2 | Matrix | Matrix | Matrix | Matrix | Case | Case | Case |
| RECTPAINT family | Matrix | Matrix | Matrix | Matrix | Case | — | Case |
| HORIZONTAL / VERTICAL / REVERSE | Matrix | Matrix | Matrix | Matrix | Case | — | Case |
| SIZE / SIZE2 | Matrix | Matrix | Matrix | Matrix | Case | — | Case |
| SIZE4=4 / SAIDO (full SET domain) | Matrix | Matrix | Matrix | Matrix | Case | — | Case |
| ROTATION | Matrix | Case | Case | Case | Case | — | Case |
| MERGE / MERGE2 | Matrix | Matrix | Matrix | Matrix | Case | Case | Case |
| MASK (same-size MID) | Matrix | Matrix | Matrix | Matrix | Case | Case | Case |
| TRANSITION | Case | Case | Case | Case | Case | Case | Case |
| SAVE | Matrix | Matrix | Matrix | Matrix | Case | Case | Case |

- **C1/E3**: Real CG/CGACT/CGEND interleaved with COPY/COPY2, self-copy, shared rewrite, and same-name rebuild; check pixels, existence, live/pending attributes, and CGINFO step by step. E3a covers legal double/triple events; E3b exhausts source × same/cross-frame × visible/hidden × exclusive/shared × materialized/deferred × source exists/destroyed/rebuilt × before/after render × pool reuse, listing legality and skip reasons.
- **C2/E4**: 3×3, 4×4, 7×5 with distinct colors and alphas; alpha enumeration 0/1/2/63/64/127/128/129/254/255/256; coordinates including -1/0/1/last pixel/boundary/out-of-range. Verify horizontal + vertical flip, double invert, 180°, repeated fill, alpha-only edits, MERGE low-byte wrap, transparent RGB, blends, overlap, nearest/bilinear, mask transition first/middle/last, resolution, and reuse color bleed. Production soft/GPU compare against independent expectations; sampling tolerances are declared per item.
- **C3**: Same-tick COPY2→SAVE, hidden targets, allocation-failure retry, load reset, old copies. `save_roundtrip` checks a 1024×768 frozen source and DNO3 112×84 BGRA from a real `SLTEMP` copy, independently executing three SIZE4 pavgb half-sizes and one threaded SIZE2; all four channels are pixel-exact, without old 64:7 center-bilinear or half-integer tolerance, and checks slots, story, text, and continuation.
- **C4**: Real four-scenario stepwise diff for normal/AOT, unfused, capped, and capped+unfused; keyframe PNGs, diagnostics, critical, and script state match; separately verify default and AOT workspaces.

### Random, exhaustive, and stress testing

- **E1/E2**: Every commit runs fixed `[0,10000)`; every migration round runs at least 50,000 new seeds; quick 1,000, deep 1,000,000, release 10,000,000. Persist locked reserved intervals and record generator digest, Git, backend, interval, commands/frames/sequences, coverage, and first error; only `status=passed` passes. Preserve generations, first divergence, and minimal sequence for the first error, then promote approved cases to the permanent library.
- **E5/E6**: Bounded-depth search compares full states for attributes, pixels, generation reference graph, ownership, pending execution, and GPU in-flight/completed/reused states; hash hits recheck the full state. Coverage-guided testing raises low-frequency combination weights while keeping unbiased exploration; anonymize and mutate real traces with provenance recorded.
- **E7**: Short 10–50, medium 100–1,000, long 10,000–100,000, and millions of commands; one instance holds copies across thousands of frames and repeatedly creates/destroys/reuses. `matrix::soak` has 20 checkpoints, waits at the end and submits a static frame again, requires in-flight zero and pool ≤4, compares medians of checkpoints 6–10 and the last 5, and requires no growth in surfaces, physical textures, bytes, owners, or frozen count; RSS growth limit is the larger of 5% and 4 MiB. E7b covers real game and Switch multi-hour runs.
- **E8**: 100% of source matrices, legal double-operation, and triple-operation classes proven for 0.474 and used by the game; all attributes/permanent cases pass; static-frame differences, unexpected skipped/unsupported, freeze violations, migrated replay, and independent pixel differences are zero. Manually approved title, settings, menu, story, save/load, CG gallery, transition, and destroy screenshots are compared with fixed clock/input/frame numbers; explain each difference, and require manual approval for baseline updates.

## 6. Resource, performance, and platform hard gates

- **X2–X4/L**: Two 20-round groups (settings toggle; menu/save-load/CG gallery), comparing exit medians of rounds 6–10 vs 16–20. Report logical nodes, physical layers, frozen, owners, in-flight, pool, unique physical allocation count/bytes, high-water mark, cache, and RSS separately. Unreleased generations, orphan surfaces, and frozen growth without readers must be zero; RSS >5% or rising 5 consecutive rounds requires investigation. Record last-use/completion sequence numbers; early pooling, color bleed, missing eviction, and duplicate decoding/upload for the same key at generation change must be zero.
- **X3/L1**: First settings exit must not create nodes for 9,600 `A=0` and 96 `E=0,A=0` entries; existing layers still write pending attributes normally. Check CGINFO[EXIST], parent/child, Z, hit testing, empty surface, and same-name new generation. Batch CGEND deduplicates and merges text/order invalidation; reads/writes and rebuilds are barriers.
- **R5/L3**: Verify rebuild before async completion, failure retry, hidden references, low-memory recovery, and no reuse before GPU completion; repeated entry must not cause unattributed cache churn.
- **Correctness hard gates**: All applicable C/X/H/E items above pass; unexplained pixel/state/save-load differences are zero; normal scripts are 100% AOT, native dynamic share ≥70%, and initialization is reduced ≥50% from `1.1.0` (`c145a33`).
- **Formal optimization targets**: native dynamic ≥95%, indirect dispatch reduced ≥70% from G040, and initialization/first exit/reopen ≤30/25/35 ms. These are stage optimization targets and do not replace minimum hard gates. Performance tests use the same RomFS/translations, GPU, fast profile, fixed clock `2026-11-12T12:34:20`, and inputs, running old-new-new-old-old-new serially; the first pair runs four scenarios with warmup/screenshots and the last two pairs run the two settings scenarios. Each round takes the maximum `max_ms` over open-0/1 and config-0/1/2, then the median of three rounds; keep samples and never add peaks from different frames.
- **S1**: Per DEVELOPMENT/BUILD/SHADER-SMOKE verify default and AOT workspaces, relevant ignored tests, same-package replay, ARM64 ELF, NSO, NPDM, NACP, archive, shader manifest, NSP and hashes. On Switch record model, build, inputs, cold boot, frame distribution, settings/transition P95/P99, pointer first-slow-then-fast, click latency, deko3d synchronization, code size/instruction cache, memory, sleep/wake, long soak, and save/load.

## 7. Common reproduction entry points

Run serially from the repository root; AOT uses a `YU_AOT_RS` matching the RomFS, scripts, and translations, regenerated after changes. Failures go to `target/render-failures/`; set `YU_MATRIX_GPU=1` for GPU comparison; exploration tiers are `quick/incremental/deep/release`.

```sh
cargo fmt --all --check && cargo check --workspace --all-targets --locked
cargo test --profile fast --locked -p yu-engine -p yu-gfx -p yu-render --lib -- --test-threads=1
cargo test --profile fast --locked -p yu-engine --lib matrix::gpu_command_oracle -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-render --features backend-soft,backend-wgpu --lib -- --ignored --test-threads=1
YU_MATRIX_TIER=fixed cargo test --profile fast --locked -p yu-engine --lib matrix::campaign::explore -- --ignored --nocapture --test-threads=1
YU_MATRIX_SEED=42 cargo test --profile fast --locked -p yu-engine --lib matrix::replay_seed -- --ignored --nocapture
cargo test --profile fast --locked -p yu-engine --lib matrix::exhaustive -- --include-ignored --test-threads=1
YU_MATRIX_CYCLES=200000 cargo test --profile fast --locked -p yu-engine --lib matrix::soak::continuous -- --ignored --test-threads=1
export YU_AOT_RS="$PWD/../target/aot2/g046/span.rs"
YU_SMOKE_GAME=target/nsp/romfs/game cargo test --profile fast --locked -p yu-host-switch --test save_roundtrip -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-host-switch --test resource_lifecycle -- --ignored --nocapture --test-threads=1
cargo build --profile fast --locked -p yu-host-switch --bin euphoria-perf
cd ..
out=$(mktemp -d target/aot2/replay.XXXXXX)
target/fast/euphoria-perf target/nsp/romfs/game --gpu --scenario title-config,menu-config,s139-sprites,hover-buttons --shots --out "$out"
```
