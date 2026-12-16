#!/usr/bin/env python3
"""Boundary vectors on the real CG / CGACT handlers: RESIZE crops and shifts, ROTATION on a
non-square canvas, SIZE2 degenerate sizes, RECTPAINT clipping and transparency-flag boundaries,
COPY2 same-layer / overhang / 1x1 / reversed-degenerate (RE-EUPHORIA.md §7, §8).

`--game` runs the same cases on game/euphoriaHD.exe through `uc_cgact_game.GamePixels`
(CPUID/pavgb slots, init and the yscfg switch from the generated maps). Output
`render_boundary_vectors{_game}.json` and `render_boundary_vectors_game_diff.json`.
"""

import json, sys
from common import EVIDENCE_ROOT
from unicorn import UcError

GAME = "--game" in sys.argv
if GAME:
    import game_map
    from uc_cgact_game import GamePixels as CG, G

    SSE_SLOT, SSE_SLOT2, INIT, SW1 = (
        game_map.displacement(0x437374, 0x5B34EC),
        game_map.displacement(0x437374, 0x5B34F0),
        G["init"],
        G["sw1"],
    )
    IMG_W, IMG_H = CG.W, CG.H
else:
    from uc_cg import CG

    SSE_SLOT, SSE_SLOT2, INIT, SW1 = 0x5B34EC, 0x5B34F0, 0x403254, 0x59604C
    IMG_W, IMG_H = 0x70, 0x74
SUFFIX = "_game" if GAME else ""


class Full(CG):
    def __init__(self):
        super().__init__()
        self.e.p32(SSE_SLOT, 0)
        self.e.p32(SSE_SLOT2, 0)
        self.e.cdecl(INIT, [])
        self.e.p32(SSE_SLOT, 0)
        self.e.p32(SW1, 1)


def pix(w, h):
    return [(i, 10 + i, 20 + i, 200 + i) for i in range(w * h)]


def state(c, n):
    s = c.state(n)
    return {
        "w": s["w"],
        "h": s["h"],
        "ptr": s["ptr"],
        "flag": s["flag7e"],
        "pixels": s["pixels"],
    }


out = {}

cases = [
    ((-1, -1, -1, -1), 1, 1, [(4, 14, 24, 204)]),
    (
        (-1, 0, -1, 0),
        2,
        2,
        [(4, 14, 24, 204), (5, 15, 25, 205), (7, 17, 27, 207), (8, 18, 28, 208)],
    ),
    (
        (1, -1, 1, -1),
        3,
        3,
        [(128, 128, 128, 0)] * 4
        + [(0, 10, 20, 200), (1, 11, 21, 201)]
        + [(128, 128, 128, 0), (3, 13, 23, 203), (4, 14, 24, 204)],
    ),
    (
        (2, -2, 0, 0),
        3,
        3,
        [(128, 128, 128, 0)] * 2
        + [(0, 10, 20, 200)]
        + [(128, 128, 128, 0)] * 2
        + [(3, 13, 23, 203)]
        + [(128, 128, 128, 0)] * 2
        + [(6, 16, 26, 206)],
    ),
]
for d, w, h, expected in cases:
    c = Full()
    c.setup_layer("A", 3, 3, pix(3, 3))
    r = c.command([(0, b"A"), (8, d[0]), (10, d[1]), (9, d[2]), (11, d[3]), (37, 1)])
    s = state(c, "A")
    assert r == 0 and s["w"] == w and s["h"] == h and s["pixels"] == expected, (d, s)
    out[f"resize_{d[0]}_{d[1]}_{d[2]}_{d[3]}"] = {"deltas": d, "state": s}

c = Full()
c.setup_layer("A", 2, 3, pix(2, 3))
c.command([(0, b"A"), (5, 90), (25, 1)])
s = state(c, "A")
assert (
    s["w"] == 2 and s["h"] == 3 and [p[0] for p in s["pixels"]] == [204, 0, 1, 0, 0, 0]
)
out["rotation_90_non_square"] = {
    "state": s,
    "note": "2x3 canvas unchanged; untouched bytes are allocator fill",
}
c = Full()
c.setup_layer("A", 2, 3, pix(2, 3))
c.command([(0, b"A"), (5, 180), (25, 1)])
s = state(c, "A")
assert [p[0] for p in s["pixels"]] == [5, 4, 3, 2, 1, 0]
out["rotation_180_non_square"] = {"state": s}
c = Full()
c.setup_layer("A", 2, 3, pix(2, 3))
c.command([(0, b"A"), (5, 270), (25, 1)])
s = state(c, "A")
assert [p[0] for p in s["pixels"]] == [4, 0, 5, 0, 204, 0]
out["rotation_270_non_square"] = {"state": s}

for sw, sh, dw, dh, expected in (
    (1, 1, 2, 2, [(0, 10, 20, 200)] * 4),
    (2, 2, 1, 1, [(0, 10, 20, 200)]),
    (2, 2, 2, 2, pix(2, 2)),
    (1, 1, 1, 1, [(0, 10, 20, 200)]),
):
    c = Full()
    c.setup_layer("A", sw, sh, pix(sw, sh))
    r = c.command([(0, b"A"), (12, dw), (13, dh), (21, 1), (54, 1)])
    s = state(c, "A")
    assert r == 0 and s["w"] == dw and s["h"] == dh and s["pixels"] == expected, (
        sw,
        sh,
        dw,
        dh,
        s,
    )
    out[f"size2_{sw}x{sh}_to_{dw}x{dh}"] = {"state": s}

P = pix(4, 4)
for kw, reg, setv, chg, flag in (
    (52, (2, 2, 9, 9), 0x00020304, [10, 11, 14, 15], 0),
    (52, (-1, -1, 2, 2), 0x00020304, [0, 1, 2, 4, 5, 6, 8, 9, 10], 0),
    (53, (2, 2, 9, 9), 0x00000080, [10, 11, 14, 15], 1),
    (53, (2, 2, 1, 1), 0x00000080, [], 1),
    (54, (-1, -1, 2, 2), 0x00020304, [0, 1, 2, 4, 5, 6, 8, 9, 10], 1),
    (53, (0, 0, 3, 3), 0x000000FF, list(range(16)), 0),
):
    c = Full()
    c.setup_layer("A", 4, 4, P)
    r = c.command(
        [(0, b"A"), (5, setv)]
        + [(8, reg[0]), (9, reg[1]), (10, reg[2]), (11, reg[3])]
        + [(kw, 1)]
    )
    s = state(c, "A")
    changed = [i for i, (x, y) in enumerate(zip(s["pixels"], P)) if x != y]
    assert r == 0 and changed == chg and s["flag"] == flag, (
        kw,
        reg,
        setv,
        changed,
        s["flag"],
    )
    out[f"rectpaint{kw}_{reg[0]}_{reg[1]}_{reg[2]}_{reg[3]}_set{setv:06x}"] = {
        "changed": changed,
        "flag": flag,
    }

c = Full()
c.setup_layer("A", 4, 4, P)
c.command([(0, b"A"), (1, b"A"), (8, 2), (9, 2), (10, 3), (11, 3), (59, 1)])
s = state(c, "A")
assert s["w"] == 2 and s["h"] == 2 and s["pixels"] == [P[10], P[11], P[14], P[15]]
out["copy2_same_layer_region"] = {"state": s}
c = Full()
c.setup_layer("A", 4, 4, P)
c.setup_layer("B", 4, 4, [(9, 9, 9, 9)] * 16)
c.command([(0, b"A"), (1, b"B"), (8, 2), (9, 2), (10, 9), (11, 9), (59, 1)])
s = state(c, "B")
assert s["w"] == 2 and s["h"] == 2 and s["pixels"] == [P[10], P[11], P[14], P[15]]
out["copy2_overhang_clips_to_source"] = {"state": s}
c = Full()
c.setup_layer("A", 1, 1, [(7, 8, 9, 10)])
c.setup_layer("B", 1, 1, [(1, 2, 3, 4)])
c.command([(0, b"A"), (1, b"B"), (59, 1)])
s = state(c, "B")
assert s["pixels"] == [(7, 8, 9, 10)]
out["copy2_1x1"] = {"state": s}
c = Full()
c.setup_layer("A", 4, 4, P)
c.setup_layer("B", 4, 4, [(9, 9, 9, 9)] * 16)
try:
    c.command([(0, b"A"), (1, b"B"), (8, 3), (9, 3), (10, 0), (11, 0), (59, 1)])
    img = c.r32(c.LAYERS["B"] + 0x34)
    res = {"fault": None, "w": c.r32(img + IMG_W), "h": c.r32(img + IMG_H)}
except UcError as e:
    res = {"fault": str(e)}
out["copy2_reversed_degenerate"] = res

with open(EVIDENCE_ROOT / f"render_boundary_vectors{SUFFIX}.json", "w") as f:
    json.dump(out, f, indent=2)
print(json.dumps(out, indent=2))
print(f"render boundary vectors{SUFFIX}: {len(out)}/{len(out)} passed")
if GAME:
    sdk = json.loads((EVIDENCE_ROOT / "render_boundary_vectors.json").read_text())
    report = {
        k: {"identical": sdk[k] == json.loads(json.dumps(v))} for k, v in out.items()
    }
    report["identical_cases"] = sum(1 for r in report.values() if r["identical"])
    (EVIDENCE_ROOT / "render_boundary_vectors_game_diff.json").write_text(
        json.dumps(report, indent=1) + "\n"
    )
    print(
        f"render boundary vectors game vs sdk: {report['identical_cases']}/{len(report)-1} identical"
    )
