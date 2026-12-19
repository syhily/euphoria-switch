# YU-RIS 0.474 Engine Internals — Reverse-Engineering Reference for the Switch Port

Authoritative semantic reference for the two YU-RIS 0.474 builds behind *Euphoria HD Remaster*:

- **SDK build (2012)** — `システム/yu-ris.exe` (`yu-ris.exe`)
- **Game build (2014)** — `game/euphoriaHD.exe` (`euphoriaHD.exe`)

Wherever the two builds differ — handler addresses or slots, struct offsets, keyword slots or range
kinds, kernels, or save headers — **both values are stated** (in an `SDK / game` pair `A / B` means SDK `A`
and game `B`). The game build governs Euphoria gameplay behavior; the SDK build cross-checks formulas
and structures.

## How this reference is organized

The reference is split by subsystem into six volumes under `docs/reverse/`. **Section numbers (`§0`–`§15`, including `§x.y` and `§x.y.z`) are global and unique across the volumes**, so a cross-reference like `§7.6.1` unambiguously identifies one section in one volume.

| Volume file (under `docs/`) | Global sections | Contents |
|---|---|---|
| `01-binaries-and-layout.md` ([`docs/reverse/01-binaries-and-layout.md`](reverse/01-binaries-and-layout.md)) | §0–§2 | Binaries, Evidence Grades, Address Maps, and Data Layouts |
| `02-commands-and-vm.md` ([`docs/reverse/02-commands-and-vm.md`](reverse/02-commands-and-vm.md)) | §3–§6 | Command Schema, Argument Decoder, Main Loop, and Flow/Task VM |
| `03-graphics-commands.md` ([`docs/reverse/03-graphics-commands.md`](reverse/03-graphics-commands.md)) | §7 | Graphics Commands (`CG`, `CGACT`, `CGEND`, `CGINFO`, Pixel Kernels, `FONT`) |
| `04-rendering-and-compositor.md` ([`docs/reverse/04-rendering-and-compositor.md`](reverse/04-rendering-and-compositor.md)) | §8 | Rendering, Dirty Rectangles, Blend Modes, and Compositors |
| `05-save-corpus-and-port.md` ([`docs/reverse/05-save-corpus-and-port.md`](reverse/05-save-corpus-and-port.md)) | §9–§14 | `SAVE`/`LOAD`, Corpus Statistics, SDK Manual, Port Mapping, and Method |
| `06-semantics-and-boundaries.md` ([`docs/reverse/06-semantics-and-boundaries.md`](reverse/06-semantics-and-boundaries.md)) | §15 | Cross-Build Semantics, Expression/LET Boundaries, Sysvars, and Remaining Commands |

## Evidence grades (summary)

Full rules and binary artifact hashes are in [`docs/reverse/01-binaries-and-layout.md`](reverse/01-binaries-and-layout.md) (§0.1–§0.2). Every engine-behavior claim carries one or more grades:

- **`[S]` Static** — proven in disassembly, PE layout, or binary schema/script container parsing (instruction addresses given for the build(s) named).
- **`[U]` Unicorn** — real engine machine code executed under Unicorn with recorded state, pixel, or error outputs in `reverse/evidence/*.json`. Stated for both builds only when game-run evidence exists; otherwise labeled SDK.
- **`[C]` Corpus** — observed in Euphoria’s 588 compiled YSTB script bodies (`ystNNNNN.ybn`, `pc`/line and/or counts). Static bytecode observation, never by itself promoted to runtime reachability.
- **`[M]` Manual** — SDK Japanese HTML manual intent (`マニュアル/YU-RIS/html/`), cited for intent only and never overriding `[S]`/`[U]`.
- **`[P]` Port source / contract** — Switch port Rust source, configuration, tests, or deliberate port policy (`crates/`), kept distinct from original-engine behavior.

## Section directory

Every numbered section and subsection in its containing volume:

### §0–§2 — [`01-binaries-and-layout.md`](reverse/01-binaries-and-layout.md)

- **[`§0`](reverse/01-binaries-and-layout.md)** — Scope, evidence grades, and binaries
  - [`§0.1`](reverse/01-binaries-and-layout.md) — Evidence grades and discipline
  - [`§0.2`](reverse/01-binaries-and-layout.md) — Binary and schema artifacts
- **[`§1`](reverse/01-binaries-and-layout.md)** — Address map (SDK ↔ game)
  - [`§1.1`](reverse/01-binaries-and-layout.md) — VM, decoder, and task globals
  - [`§1.2`](reverse/01-binaries-and-layout.md) — Graphics, text, save, and worker globals/functions
- **[`§2`](reverse/01-binaries-and-layout.md)** — Data structures
  - [`§2.1`](reverse/01-binaries-and-layout.md) — Task context (`ctx`)
  - [`§2.2`](reverse/01-binaries-and-layout.md) — Layer node and image object
  - [`§2.3`](reverse/01-binaries-and-layout.md) — Variable (`YSVR`) and label (`YSLB`) records

### §3–§6 — [`02-commands-and-vm.md`](reverse/02-commands-and-vm.md)

- **[`§3`](reverse/02-commands-and-vm.md)** — Command slots, handler tables, and containers
  - [`§3.1`](reverse/02-commands-and-vm.md) — Complete dual command and handler table (slots 0–103)
  - [`§3.2`](reverse/02-commands-and-vm.md) — Keyword indices, `flag` vs `kind`, and schema differences
  - [`§3.3`](reverse/02-commands-and-vm.md) — Script, variable, and label containers
- **[`§4`](reverse/02-commands-and-vm.md)** — Argument decoding
  - [`§4.1`](reverse/02-commands-and-vm.md) — Keyword range kinds and float-to-int conversion
- **[`§5`](reverse/02-commands-and-vm.md)** — Main loop, WAIT, and the text engine
- **[`§6`](reverse/02-commands-and-vm.md)** — Control flow and task scheduler
  - [`§6.1`](reverse/02-commands-and-vm.md) — Flow commands
  - [`§6.2`](reverse/02-commands-and-vm.md) — Task scheduler transitions

### §7 — [`03-graphics-commands.md`](reverse/03-graphics-commands.md)

- **[`§7`](reverse/03-graphics-commands.md)** — Graphics commands
  - [`§7.1`](reverse/03-graphics-commands.md) — `CG` (create / update)
    - [`§7.1.1`](reverse/03-graphics-commands.md) — E/A pending-to-live state machine
    - [`§7.1.2`](reverse/03-graphics-commands.md) — ID path normalization
  - [`§7.2`](reverse/03-graphics-commands.md) — `CGEND`
  - [`§7.3`](reverse/03-graphics-commands.md) — `CGACT` — fixed priority and one pixel operation
  - [`§7.4`](reverse/03-graphics-commands.md) — Image-op dispatcher `0x429f19` (SDK) / `0x4299a1` (game)
  - [`§7.5`](reverse/03-graphics-commands.md) — `MERGE` and `MERGE2` kernels
  - [`§7.6`](reverse/03-graphics-commands.md) — `TRANSITION` and `TRANSITION2`
    - [`§7.6.1`](reverse/03-graphics-commands.md) — `TRANSITION` (`0x436228` SDK / `0x435d1c` game)
    - [`§7.6.2`](reverse/03-graphics-commands.md) — `TRANSITION2` (`0x4363f4` SDK / `0x435eec` game)
  - [`§7.7`](reverse/03-graphics-commands.md) — `RECTPAINT` family
  - [`§7.8`](reverse/03-graphics-commands.md) — Tone kernels (`MEIDO`, `AKARUSA`, `REVERSE`, `SAIDO`)
    - [`§7.8.1`](reverse/03-graphics-commands.md) — `SAIDO` kernel formula
    - [`§7.8.2`](reverse/03-graphics-commands.md) — Reachability vectors and conclusion
  - [`§7.9`](reverse/03-graphics-commands.md) — Size, resize, and rotation kernels
    - [`§7.9.1`](reverse/03-graphics-commands.md) — `RESIZE` and `img+0x99` (`REMALLOC`)
    - [`§7.9.2`](reverse/03-graphics-commands.md) — `SIZE` and `SIZE2` allocation and sampling
    - [`§7.9.3`](reverse/03-graphics-commands.md) — `SIZE4=4` (mode 44) integer box filter
    - [`§7.9.4`](reverse/03-graphics-commands.md) — `SIZE4=1` (mode 41) partial supersampler
    - [`§7.9.5`](reverse/03-graphics-commands.md) — `ROTATION=1` and `RZ` data flow
  - [`§7.10`](reverse/03-graphics-commands.md) — `CGACT[TEXT]` and `FONT`
    - [`§7.10.1`](reverse/03-graphics-commands.md) — `FONT` slots, glyph metrics, and cache invalidation
    - [`§7.10.2`](reverse/03-graphics-commands.md) — `CGINFO` pixel queries (`COLOR` and `TRIM`)

### §8 — [`04-rendering-and-compositor.md`](reverse/04-rendering-and-compositor.md)

- **[`§8`](reverse/04-rendering-and-compositor.md)** — Rendering: dirty rectangles, compositor, and presentation
  - [`§8.1`](reverse/04-rendering-and-compositor.md) — Dirty-rect propagation
  - [`§8.2`](reverse/04-rendering-and-compositor.md) — D3D9 presenter blend modes (`MODE`)
  - [`§8.3`](reverse/04-rendering-and-compositor.md) — CPU scene compositor, frame timing, and sampler states
    - [`§8.3.1`](reverse/04-rendering-and-compositor.md) — Real pipeline
    - [`§8.3.2`](reverse/04-rendering-and-compositor.md) — Composition rules, group canvases, and Z order
    - [`§8.3.3`](reverse/04-rendering-and-compositor.md) — Integer CPU blend kernels and build differences
    - [`§8.3.4`](reverse/04-rendering-and-compositor.md) — Explicit port contracts vs closed items
  - [`§8.4`](reverse/04-rendering-and-compositor.md) — Mask transitions `CG[T/TID/TA]` in CPU compositor
  - [`§8.5`](reverse/04-rendering-and-compositor.md) — `CGINFO` hit testing and keyword slots

### §9–§14 — [`05-save-corpus-and-port.md`](reverse/05-save-corpus-and-port.md)

- **[`§9`](reverse/05-save-corpus-and-port.md)** — SAVE and thumbnails
  - [`§9.1`](reverse/05-save-corpus-and-port.md) — `LOAD` restores one variable or one layer image
  - [`§9.2`](reverse/05-save-corpus-and-port.md) — Port-owned full-game snapshot contract
- **[`§10`](reverse/05-save-corpus-and-port.md)** — Six semantic questions — final answers
- **[`§11`](reverse/05-save-corpus-and-port.md)** — Euphoria corpus statistics
  - [`§11.1`](reverse/05-save-corpus-and-port.md) — Why the settings screen produces many "empty renders"
- **[`§12`](reverse/05-save-corpus-and-port.md)** — SDK manual essentials
- **[`§13`](reverse/05-save-corpus-and-port.md)** — Implications for the Switch port, including the emergency screen
  - [`§13.1`](reverse/05-save-corpus-and-port.md) — Emergency (camouflage) screen: verified script flow and port mapping
- **[`§14`](reverse/05-save-corpus-and-port.md)** — Method and reproduction

### §15 — [`06-semantics-and-boundaries.md`](reverse/06-semantics-and-boundaries.md)

- **[`§15`](reverse/06-semantics-and-boundaries.md)** — Cross-build semantics, boundaries, and port contracts
  - [`§15.1`](reverse/06-semantics-and-boundaries.md) — Verified 0.474 invariants against common engine assumptions
  - [`§15.2`](reverse/06-semantics-and-boundaries.md) — Game-build verification of remaining handlers
  - [`§15.3`](reverse/06-semantics-and-boundaries.md) — Expression evaluator and tag machine
    - [`§15.3.1`](reverse/06-semantics-and-boundaries.md) — AOT numeric and nesting boundaries
  - [`§15.4`](reverse/06-semantics-and-boundaries.md) — System-variable root writes (24 dedicated stores)
    - [`§15.4.1`](reverse/06-semantics-and-boundaries.md) — Generic input-counter writes (51 roots)
    - [`§15.4.2`](reverse/06-semantics-and-boundaries.md) — Complete `LET` dispatch and read-back
    - [`§15.4.3`](reverse/06-semantics-and-boundaries.md) — Input-counter event loop
  - [`§15.5`](reverse/06-semantics-and-boundaries.md) — Remaining uncovered items and explicit boundaries
  - [`§15.6`](reverse/06-semantics-and-boundaries.md) — Corpus-driven command audit and remaining command semantics
    - [`§15.6.1`](reverse/06-semantics-and-boundaries.md) — The remaining-command suite (`run_p2_remaining_commands.py`)
  - [`§15.7`](reverse/06-semantics-and-boundaries.md) — x87 control word of the running engine
  - [`§15.8`](reverse/06-semantics-and-boundaries.md) — `DIALOG` and `_` text-out
  - [`§15.9`](reverse/06-semantics-and-boundaries.md) — `WINDOW` and `WINDOWINFO`
