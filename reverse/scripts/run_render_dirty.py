#!/usr/bin/env python3
"""Dirty-rect propagation (`0x408320`) and the touch worker (`0x426b68`) on synthetic node trees:
child rect inside / overhanging / outside / negative origin, two children union, grandparent
bounds, touch marking the node and its ancestors (RE-EUPHORIA.md §8.2.3).

`--game` runs the same trees on game/euphoriaHD.exe: the function twins and every struct
displacement come from the generated maps (`game_map.py`), nothing is hand-noted. Output
`render_dirty_vectors{_game}.json` and `render_dirty_vectors_game_diff.json`.
"""

import json
import struct
import sys

from common import EVIDENCE_ROOT

GAME = "--game" in sys.argv
if GAME:
    import game_map
    from uc_cgact_game import GameEngine as Engine

    PROPAGATE, TOUCH = game_map.game_function(0x408320), game_map.game_function(
        0x426B68
    )
    D = game_map.displacements(
        0x408320,
        (0x4, 0x10, 0x28, 0x30, 0x34, 0x38, 0x40, 0x48, 0x4A, 0x60, 0x68, 0x70, 0x74),
    )
    D[0x90] = game_map.displacement(0x421904, 0x90)
else:
    from uc_kernels import Engine

    PROPAGATE, TOUCH = 0x408320, 0x426B68
    D = {
        d: d
        for d in (
            0x4,
            0x10,
            0x28,
            0x30,
            0x34,
            0x38,
            0x40,
            0x48,
            0x4A,
            0x60,
            0x68,
            0x70,
            0x74,
            0x90,
        )
    }
SUFFIX = "_game" if GAME else ""


class Dirty(Engine):
    def __init__(self):
        super().__init__()
        self.uc.mem_map(0x12000000, 0x800000)

    def layer(self, base, w, h):
        img = base + 0x1000
        buf = base + 0x2000
        self.uc.mem_write(base, b"\0" * 0x8000)
        self.p32(base + D[0x34], img)
        self.p32(img + D[0x70], w)
        self.p32(img + D[0x74], h)
        self.p32(img + D[0x90], buf)
        return img

    def i32(self, a):
        return struct.unpack("<i", self.uc.mem_read(a, 4))[0]

    def rect(self, img):
        return {
            "rect": [self.i32(img + D[o]) for o in (0x28, 0x30, 0x38, 0x40)],
            "valid": self.uc.mem_read(img + D[0x48], 1)[0],
            "subtree": self.uc.mem_read(img + D[0x4A], 1)[0],
            "count": self.i32(img + D[4]),
        }

    def propagate(self, node):
        self.custom(PROPAGATE, node, 0, 0, [])

    def touch(self, node):
        self.custom(TOUCH, node, 0, 0, [])


def scene(child=(2, 3, 4, 4), parent=(0, 0, 8, 8)):
    d = Dirty()
    pa, ch = 0x12100000, 0x12200000
    pi = d.layer(pa, *parent[2:])
    ci = d.layer(ch, *child[2:])
    d.p32(ch + D[0x10], pa)
    d.p32(pa + D[0x10], 0)
    d.p32(pi + D[0x60], parent[0])
    d.p32(pi + D[0x68], parent[1])
    d.p32(ci + D[0x60], child[0])
    d.p32(ci + D[0x68], child[1])
    return d, pa, ch, pi, ci


def run():
    out = {}

    d, pa, ch, pi, ci = scene((2, 3, 4, 4))
    d.propagate(ch)
    out["child_inside"] = d.rect(pi)
    assert (
        out["child_inside"]["rect"] == [2, 3, 5, 6]
        and out["child_inside"]["valid"] == 1
        and out["child_inside"]["subtree"] == 1
    )

    d, pa, ch, pi, ci = scene((6, 6, 4, 4))
    d.propagate(ch)
    out["overhang_not_clipped"] = d.rect(pi)
    assert out["overhang_not_clipped"]["rect"] == [6, 6, 9, 9]

    d, pa, ch, pi, ci = scene((8, 0, 4, 4))
    d.propagate(ch)
    out["outside_start_skipped"] = d.rect(pi)
    assert out["outside_start_skipped"]["valid"] == 0 and out["outside_start_skipped"][
        "rect"
    ] == [0, 0, 0, 0]

    d, pa, ch, pi, ci = scene((-2, 1, 4, 4))
    d.propagate(ch)
    out["negative_origin_kept"] = d.rect(pi)
    assert out["negative_origin_kept"]["rect"] == [-2, 1, 1, 4]

    d, pa, ch, pi, ci = scene((2, 3, 4, 4))
    ch2 = 0x12300000
    ci2 = d.layer(ch2, 2, 2)
    d.p32(ch2 + D[0x10], pa)
    d.p32(ci2 + D[0x60], 1)
    d.p32(ci2 + D[0x68], 5)
    d.propagate(ch2)
    d.propagate(ch)
    out["two_children_union"] = d.rect(pi)
    assert out["two_children_union"]["rect"] == [1, 3, 5, 6]

    d = Dirty()
    gp = 0x12100000
    pa = 0x12200000
    ch = 0x12300000
    gi = d.layer(gp, 32, 32)
    pi = d.layer(pa, 16, 16)
    ci = d.layer(ch, 4, 4)
    d.p32(pa + D[0x10], gp)
    d.p32(gp + D[0x10], 0)
    d.p32(ch + D[0x10], pa)
    d.p32(pi + D[0x60], 2)
    d.p32(pi + D[0x68], 3)
    d.p32(ci + D[0x60], 1)
    d.p32(ci + D[0x68], 1)
    d.propagate(ch)
    out["ancestor_uses_own_bounds"] = {"parent": d.rect(pi), "grandparent": d.rect(gi)}
    assert out["ancestor_uses_own_bounds"]["parent"]["rect"] == [1, 1, 4, 4]
    assert out["ancestor_uses_own_bounds"]["grandparent"]["rect"] == [2, 3, 17, 18]

    d = Dirty()
    gp = 0x12100000
    pa = 0x12200000
    ch = 0x12300000
    gi = d.layer(gp, 32, 32)
    pi = d.layer(pa, 16, 16)
    ci = d.layer(ch, 4, 4)
    d.p32(pa + D[0x10], gp)
    d.p32(gp + D[0x10], 0)
    d.p32(ch + D[0x10], pa)
    d.p32(pi + D[0x60], 100)
    d.p32(pi + D[0x68], 50)
    d.p32(ci + D[0x60], 2)
    d.p32(ci + D[0x68], 3)
    d.propagate(ch)
    out["ancestor_outside_skipped"] = {"parent": d.rect(pi), "grandparent": d.rect(gi)}
    assert out["ancestor_outside_skipped"]["grandparent"]["valid"] == 0

    d = Dirty()
    pa = 0x12100000
    ch = 0x12200000
    pi = d.layer(pa, 8, 8)
    ci = d.layer(ch, 4, 4)
    d.p32(pa, ch)
    d.p32(ch + D[0x10], pa)
    d.p32(pa + D[0x10], 0)
    d.touch(pa)
    out["touch_marks_node_and_ancestors"] = {"parent": d.rect(pi), "child": d.rect(ci)}
    assert (
        out["touch_marks_node_and_ancestors"]["parent"]["subtree"] == 1
        and out["touch_marks_node_and_ancestors"]["child"]["subtree"] == 0
    )
    return out


def main():
    out = run()
    if GAME:
        out["twins"] = {
            "propagate": f"{PROPAGATE:#x}",
            "touch": f"{TOUCH:#x}",
            "displacements": {f"{k:#x}": f"{v:#x}" for k, v in sorted(D.items())},
        }
    with open(EVIDENCE_ROOT / f"render_dirty_vectors{SUFFIX}.json", "w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    print(f"render dirty vectors{SUFFIX}: {len(out)}/{len(out)} passed")
    if GAME:
        sdk = json.loads((EVIDENCE_ROOT / "render_dirty_vectors.json").read_text())
        report = {
            key: {"identical": sdk[key] == json.loads(json.dumps(value))}
            for key, value in out.items()
            if key != "twins"
        }
        report["identical_cases"] = sum(1 for r in report.values() if r["identical"])
        (EVIDENCE_ROOT / "render_dirty_vectors_game_diff.json").write_text(
            json.dumps(report, indent=1) + "\n"
        )
        print(
            f"dirty vectors game vs sdk: {report['identical_cases']}/{len(report) - 1} identical"
        )


if __name__ == "__main__":
    main()
