#!/usr/bin/env python3
import json, sys
from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff
from uc_bno import BNO
from uc_text import RASTER, BLIT1, BLIT2

BG = (10, 20, 30, 40)
INK = (3, 2, 1, 255)
BACKGROUND = (0, 0, 0, 255)
out = {}

b = BNO()
r, s, n, calls = b.run()
changed = [(i, p) for i, p in enumerate(s["pixels"]) if p != BG]
assert r == 0 and n == 1 and len(calls) == 1 and len(changed) == 64
assert s["pixels"][0] == INK and all(p == BACKGROUND for p in s["pixels"][1:])
out["default_drawmode0_full_cell"] = {
    "ink_pixel": [0, INK],
    "non_ink_pixel": [1, BACKGROUND],
    "changed_count": len(changed),
    "raster_calls": n,
    "blit_calls": len(calls),
    "default_address": "0x45c1cb",
}

b = BNO(drawmode=1)
r, s, n, calls = b.run()
changed = [(i, p) for i, p in enumerate(s["pixels"]) if p != BG]
assert changed == [(0, INK)]
out["optional_drawmode1_ink_only"] = {
    "changed_pixels": changed,
    "raster_calls": n,
    "blit_calls": len(calls),
}

b = BNO()
r, s, n, calls = b.run(x=1)
assert r == 0 and n == 1 and len(calls) == 1 and s["pixels"] == [BG] * 64
out["right_edge_rejects_whole_cell"] = {
    "unchanged": True,
    "raster_calls": n,
    "blit_calls": len(calls),
}

b = BNO(drawmode=1)
r, s, n, calls = b.run(x=-1)
changed = [(i, p) for i, p in enumerate(s["pixels"]) if p != BG]
assert changed == [(0, INK)]
out["negative_x_clamped_to_zero"] = {"changed_pixels": changed, "coordinate": 0}

b = BNO()
r, s, n, calls = b.run(set_value=1)
changed = [(i, p) for i, p in enumerate(s["pixels"]) if p != BG]
assert r == 0 and n == 1 and len(calls) == 9 and len(changed) == 64
coords = [(x[1][2], x[1][3]) for x in calls]
assert coords == [
    (1, 0xFFFFFFFF),
    (1, 0),
    (1, 1),
    (0, 0xFFFFFFFF),
    (0, 0),
    (0, 1),
    (0xFFFFFFFF, 0xFFFFFFFF),
    (0xFFFFFFFF, 0),
    (0xFFFFFFFF, 1),
]
out["outline"] = {
    "raster_calls": n,
    "blit_calls": len(calls),
    "coordinates": coords,
    "changed_count": len(changed),
    "note": "Only the centred 8x8 cell fits the 8x8 destination; offset cells are rejected whole.",
}

b = BNO(drawmode=1)
r, s, n, calls = b.run(string=b"AB", w=16)
changed = [(i, p) for i, p in enumerate(s["pixels"]) if p != BG]
assert r == 0 and n == 2 and len(calls) == 2 and changed == [(0, INK), (8, INK)]
out["two_glyph_advance"] = {
    "raster_calls": n,
    "blit_calls": len(calls),
    "changed_pixels": changed,
    "advance": 8,
}

with (EVIDENCE_ROOT / f'bno_command_vectors{"_game" if GAME else ""}.json').open(
    "w"
) as f:
    json.dump(out, f, indent=2)
print(json.dumps(out, indent=2))
if GAME:
    write_diff(
        "bno_command_vectors", out, {"raster": RASTER, "blit1": BLIT1, "blit2": BLIT2}
    )
print(f"BNO command vectors: {len(out)}/{len(out)} passed")
