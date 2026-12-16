#!/usr/bin/env python3
"""Transparency flag (`img + 0x7e`) after each RECTPAINT variant, on the real CGACT handler
(`0x42ba64` via `0x426fd4`, uc_cgact.CGAct): RECTPAINT (colour) leaves the flag alone, RECTPAINT2
with alpha 255 clears it when the whole layer is covered and sets it for a partial region,
RECTPAINT2 with alpha < 255 and RECTPAINT3 sets it unless SET's alpha byte is 255 (fully opaque), which
clears it. Output: evidence/rectpaint_flag_vectors.json
(consumed by yu-gfx state.rs tests through <name>.flat.tsv)."""

import json
import sys

from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff

if GAME:
    import game_map
    from uc_cgact_game import GameCGAct

    class CGAct(GameCGAct):
        pass

    FLAG = GameCGAct.FLAG
else:
    from uc_cgact import CGAct

    FLAG = 0x7E

RECTPAINT, RECTPAINT2, RECTPAINT3, SET = 52, 53, 54, 5
X, Y, X2, Y2 = 8, 9, 10, 11


def probe(action, initial, set_value, region):
    c = CGAct()
    img, _ = c.setup_layer("A", 2, 2, [(10, 20, 30, 40)] * 4)
    c.u.mem_write(img + FLAG, bytes([initial]))
    args = [(0, b"A"), (action, 1), (SET, set_value)] + [
        (kw, v) for kw, v in zip((X, Y, X2, Y2), region) if v is not None
    ]
    ret = c.command(args)
    state = c.state("A")
    return {
        "action": {
            RECTPAINT: "RECTPAINT",
            RECTPAINT2: "RECTPAINT2",
            RECTPAINT3: "RECTPAINT3",
        }[action],
        "set": set_value,
        "region": [-1 if v is None else v for v in region],
        "initial_flag": initial,
        "ret": ret,
        "flag": state["flag7e"],
        "pixel0": list(state["pixels"][0]),
    }


def main():
    whole = (None, None, None, None)
    partial = (0, 0, 0, 0)
    cases = []
    for initial in (0, 1):
        cases.append(probe(RECTPAINT, initial, 0xFF0C2436, whole))
        cases.append(probe(RECTPAINT2, initial, 255, whole))
        cases.append(probe(RECTPAINT2, initial, 255, partial))
        cases.append(probe(RECTPAINT2, initial, 128, whole))
        cases.append(probe(RECTPAINT2, initial, 0, whole))
        cases.append(probe(RECTPAINT3, initial, 0x0C2436, whole))
        cases.append(probe(RECTPAINT3, initial, 0xFF0C2436, whole))
    out = {"cases": cases}
    dst = EVIDENCE_ROOT / f"rectpaint_flag_vectors{'_game' if GAME else ''}.json"
    dst.write_text(json.dumps(out, indent=2) + "\n")
    if GAME:
        write_diff(
            "rectpaint_flag_vectors",
            out,
            {"rectpaint": game_map.game_function(0x42BA64)},
        )
    print(f"-> {dst}: {len(cases)} cases")
    for case in cases:
        print(
            f"  {case['action']:10s} set={case['set']:<10} region={case['region']} flag {case['initial_flag']} -> {case['flag']}"
        )


if __name__ == "__main__":
    main()
