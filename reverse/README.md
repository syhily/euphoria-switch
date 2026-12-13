# YU-RIS 0.474 reverse engineering

Core reverse-engineering material for the Euphoria Switch port.

- `../docs/RE-EUPHORIA.md`: the single authoritative semantic reference and SDK↔game address map. Evidence grades: static `[S]`, Unicorn `[U]`, corpus `[C]`, manual `[M]`, uncovered `[?]`. It remains in `docs/` for existing users and is not duplicated here.
- `commands/`: 1-based SDK/game command definitions, handler tables and script-path mapping.
- `evidence/`: validated pixel/state vectors and focused corpus scans. `corpus/` contains command/keyword frequencies and combinations.
- `scripts/`: executable analysis and Unicorn harness snapshots used to produce the evidence.
- `ghidra/`: Ghidra scripts for function creation, listing, vtable inspection and decompilation.

Game assets remain in the project-level `game/`; there is deliberately no `reverse/game/`. SDK binaries, extracted game scripts, Ghidra projects and raw disassembly/decompiler dumps are external inputs or regenerable intermediates and are not duplicated here.

## Reproduction

The scripts are preserved with their original `/tmp/yure` working-directory contract. Place the SDK `yu-ris.exe`, unpacked scripts and generated tables there, then install `scripts/requirements.txt` in a virtual environment. The two focused command/state suites are:

```sh
python scripts/run_cgact_vectors.py
python scripts/run_text_vectors.py
```

Their checked outputs are `evidence/cgact_command_vectors.json` and `evidence/text_state_vectors.json`. Failed superseded harnesses and unfinished probes are excluded. `SHA256SUMS` covers the organized core files.

The main document still contains historical sections whose command-level CGACT wording is being reconciled with the newer vectors. The validated JSON is authoritative for those newly tested transitions until that reconciliation is complete.
