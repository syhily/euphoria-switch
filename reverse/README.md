# YU-RIS 0.474 reverse engineering

Core reverse-engineering material for the Euphoria Switch port.

- `../docs/RE-EUPHORIA.md`: the single authoritative semantic reference and SDK↔game address map. Evidence grades: static `[S]`, Unicorn `[U]`, corpus `[C]`, manual `[M]`, uncovered `[?]`. It remains in `docs/` for existing users and is not duplicated here.
- `commands/`: 1-based SDK/game command definitions, handler tables and script-path mapping.
- `evidence/`: validated pixel/state vectors and focused corpus scans. `corpus/` contains command/keyword frequencies and combinations.
- `scripts/`: executable analysis and Unicorn harness snapshots used to produce the evidence.
- `ghidra/`: Ghidra scripts for function creation, listing, vtable inspection and decompilation.

Game assets remain in the project-level `game/`; there is deliberately no `reverse/game/`. SDK binaries, extracted game scripts, Ghidra projects and raw disassembly/decompiler dumps are external inputs or regenerable intermediates and are not duplicated here.

## Reproduction

Scripts are maintained in this project. `scripts/common.py` locates all tables and evidence relative to `reverse/`; external SDK binaries and unpacked scripts default to `/tmp/yure` and can be relocated with `YURIS_RE_WORK` and `YURIS_SDK_EXE`. Install `scripts/requirements.txt` in a virtual environment, then run the six suites from `reverse/`:

```sh
python scripts/run_cgact_vectors.py
python scripts/run_text_vectors.py
python scripts/run_bno_vectors.py
python scripts/run_let_vectors.py
python scripts/run_flow_vectors.py
python scripts/run_load_vectors.py
```

Each suite writes its checked JSON to `evidence/`. Failed superseded harnesses are excluded. `SHA256SUMS` covers the organized core files.

The completed CGACT, BNO, font-metric/cache, text-state, LET, control-flow and LOAD vectors have been reconciled into `../docs/RE-EUPHORIA.md`. The six focused suites produce 54 checked scenarios; host stubs and controlled-input boundaries are stated in the document and JSON evidence.
