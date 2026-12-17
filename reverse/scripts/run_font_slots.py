#!/usr/bin/env python3
"""FONT slot selection and TEXT output mode through the real handlers on the replay oracle's
startup state and GDI API stubs: `FONT[BNO=n ...]` picks the slot the other keywords configure
(no GDI call until a face is installed), `FONT[NO=k]` installs enumerated face k (error
`0x45cb10` code 101240 when the enumeration holds no such face), and `TEXT[OUTPUTMODE=n]`
returns 0 without an error, and `CG[ID MIPMAP TEX]` returns 0 with no error (the D3D texture
settings are stored on the layer and have no soft-renderer effect). Output
`font_slot_vectors{_game}.json` and `font_slot_vectors_game_diff.json`; the corpus sets `FONT BNO+COLOR+COLOR2`,
`FONT ANTIALIASING+BNO+BOLD+COLOR+COLOR2+SX+SY` and `TEXT OUTPUTMODE` are cases here.
"""

import json
import sys

from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff

SUFFIX = "_game" if GAME else ""

CASES = [
    ("FONT", "bno2_face0_24", [(0, 2), (1, 0), (9, 24), (10, 24)]),
    ("FONT", "bno1_face0_12", [(0, 1), (1, 0), (9, 12), (10, 12)]),
    ("FONT", "bno3_colors", [(0, 3), (4, 0xFF0000), (5, 0xFFFFFF)]),
    (
        "FONT",
        "bno2_bold_antialiasing",
        [
            (0, 2),
            (1, 0),
            (3, 1),
            (4, 0xFF0000),
            (5, 0xFFFFFF),
            (9, 20),
            (10, 20),
            (11, 1),
        ],
    ),
    ("FONT", "no2_missing_face", [(1, 2)]),
    ("TEXT", "text_outputmode_1", [(1, 1)]),
    ("TEXT", "text_outputmode_2", [(1, 2)]),
    ("TEXT", "text_outputmode_0", [(1, 0)]),
    ("CG", "cg_id_mipmap_tex", [(0, ":/W0/BGX"), (10, 1), (11, 1)]),
]


def main():
    from uc_oracle import HANDLERS, Oracle, _install_handlers

    out = {}
    for cmd, name, args in CASES:
        o = Oracle()
        _install_handlers()
        if cmd == "CG":
            ret, errors = o.run(cmd, args)
            errors = [list(e) if isinstance(e, (list, tuple)) else e for e in errors]
        else:
            cid, handler = HANDLERS[cmd]
            recs = [(kw, o.pkt_int(value), 0, 0) for kw, value in args]
            ret = o.run_handler(handler, cid, recs)
            errors = [list(e) for e in o.errors]
        out[name] = {
            "command": cmd,
            "args": [[kw, value] for kw, value in args],
            "ret": ret,
            "errors": errors,
            "gdi_calls": dict(sorted(o.gdi_calls.items())),
        }
    dst = EVIDENCE_ROOT / f"font_slot_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    if GAME:
        write_diff(
            "font_slot_vectors",
            out,
            {
                "font": HANDLERS["FONT"][1],
                "text": HANDLERS["TEXT"][1],
                "cg": HANDLERS["CG"][1],
            },
        )
    print(f"font slot and text output-mode vectors: {len(out)} cases -> {dst}")


if __name__ == "__main__":
    main()
