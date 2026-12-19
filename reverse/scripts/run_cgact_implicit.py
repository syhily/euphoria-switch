#!/usr/bin/env python3
from paths import extracted_ysbin, extracted_root
"""Which layers a `CGACT` creates implicitly (RE-EUPHORIA.md §7.3, "Implicit layers"): the real
handler on a missing `ID` and on a missing `ID2`, per pixel operation, on both builds
(`--game` runs it on game/euphoriaHD.exe).

A fresh oracle tree (`uc_oracle.Oracle`, root window `W0`, one asset layer `SRC`) receives
`CGACT[ID=<missing> <op>=1 ...]` and `CGACT[ID=SRC ID2=<missing> <op>=1 ...]`; the evidence
records whether the named layer exists afterwards and its `Z`, live `A`, `E`, `W`, `H`. The
handler creates a missing `ID2` with `Z=1`, `A=256`, `E=1` (COPY, COPY2, SWAP, MERGE, SIZE) and
never creates a missing `ID` (RECTPAINT2, SIZE, RESIZE, REVERSE, HORIZONTAL, VERTICAL leave it
absent, the command returning 0); `MERGE` and `TRANSITION` on the fresh target fault in the
harness after the creation, which the evidence records as `fault`. Output
`cgact_implicit_vectors{_game}.json` and `cgact_implicit_vectors_game_diff.json`.
"""

import json
import sys

from common import EVIDENCE_ROOT

GAME = "--game" in sys.argv
SUFFIX = "_game" if GAME else ""

CASES = [
    ("COPY", 58, []),
    ("COPY2", 59, []),
    ("SWAP", 60, []),
    ("MERGE", 30, []),
    ("SIZE", 20, [("SX", 12, 4), ("SY", 13, 4)]),
    ("RESIZE", 37, [("SX", 12, 4), ("SY", 13, 4)]),
    ("RECTPAINT2", 53, [("SET", 5, 255)]),
    ("REVERSE", None, []),
    ("HORIZONTAL", None, []),
    ("VERTICAL", None, []),
]


def main():
    import run_p3_decoder_table as dec
    from common import WORK_ROOT
    from uc_oracle import Oracle

    _, commands = dec.parse_ysc(extracted_ysbin(WORK_ROOT) / "ysc.ybn")
    cgact_args = next(a for c, a in commands if c == "CGACT")
    slots = {name: i for i, (name, _, _) in enumerate(cgact_args)}
    out = {}
    for name, slot, extra in CASES:
        slot = slots[name] if slot is None else slot
        for where in ("ID", "ID2"):
            o = Oracle()
            o.run(
                "CG",
                [(0, "SRC", 0), (5, 9, 0), (1, 1, 0), (2, 200, 0), (29, "cgsys/extra/cgmode/tip_c01", 0)],
            )
            args = [(0, "NEW" if where == "ID" else "SRC", 0), (slot, 1, 0)] + [
                (s, v, 0) for _, s, v in extra
            ]
            if where == "ID2":
                args.append((1, "NEW", 0))
            ret, errs = o.run("CGACT", args)
            row = o.layer_row(":/W0/NEW")
            out[f"{name}.{where}"] = {
                "args": [(a[0], a[1]) for a in args],
                "ret": ret,
                "errors": errs,
                "created": row is not None,
                "layer": None if row is None else {
                    "z": row[1],
                    "alpha": row[2],
                    "visible": row[4],
                    "w": row[9],
                    "h": row[10],
                },
            }
    (EVIDENCE_ROOT / f"cgact_implicit_vectors{SUFFIX}.json").write_text(
        json.dumps(out, indent=1) + "\n"
    )
    created = [k for k, v in out.items() if v["created"]]
    print(f"cgact implicit vectors: {len(out)} cases, created {created}")
    if GAME:
        sdk = json.loads((EVIDENCE_ROOT / "cgact_implicit_vectors.json").read_text())
        mine = json.loads(json.dumps(out))
        report = {k: {"identical": sdk[k] == mine[k]} for k in mine}
        report["identical_cases"] = sum(1 for r in report.values() if r.get("identical"))
        report["compared_cases"] = len(out)
        (EVIDENCE_ROOT / "cgact_implicit_vectors_game_diff.json").write_text(
            json.dumps(report, indent=1) + "\n"
        )
        print(f"cgact implicit vectors game vs sdk: {report['identical_cases']}/{len(out)} identical")


if __name__ == "__main__":
    main()
