#!/usr/bin/env python3
"""A layer set without a canvas (`CG[ID='G/' ...]` created without SX/SY: `img` w/h 0, no buffer) is
never composed — the compositor skips it like a 0x0 image layer, E and A notwithstanding, so none of
its children reaches the screen. A sized set composes its children into its own canvas (children
outside the canvas are clipped away) and then covers its parent with that canvas as an opaque
surface. `CGINFO[SX/SY]` of an unsized set reports 0 / 0; `CGACT[ID='G/' ID2=D COPY2=1]` from it
leaves D alone; `CG[ID='G/A' FILE='']` with `G/` missing is rejected (errors 0x18786, 0x18790) and
creates nothing.

Scene: root `:/W0` (4x4 set) with `BG` (opaque green, z 0), the set `G` (z 5) and `A` (opaque red
2x2) inside `G`. `--game` runs the same scene on game/euphoriaHD.exe.
Output `unsized_set_vectors{_game}.json` and `unsized_set_vectors_game_diff.json`.
"""

import json
import sys

from common import EVIDENCE_ROOT

GAME = "--game" in sys.argv
if GAME:
    from uc_compositor_game import Compositor
else:
    from uc_compositor import Compositor
from run_p0_cginfo import CGINFO, CgInfoProbe
from run_p3_decoder_table import PUSH_I64, str_literal
from run_screen_copy_timing import run_cgact
from uc_cmd import CmdHarness, handler_for

if GAME:
    import game_map
LOOKUP = game_map.game_function(0x422B61) if GAME else 0x422B61
SUFFIX = "_game" if GAME else ""
RED, GREEN = (0, 0, 255, 255), (0, 255, 0, 255)


def scene(set_w, set_h, child_x=0, child_y=0, set_e=1, set_a=256, with_dest=False):
    c = Compositor()
    c.add_node(":/W0", None, 4, 4, is_group=True)
    c.add_node("G", ":/W0", set_w, set_h, is_group=True, z=5, e=set_e, alpha=set_a)
    c.add_node("A", "G", 2, 2, z=1, x=child_x, y=child_y, pixels=[RED] * 4)
    c.add_node("BG", ":/W0", 4, 4, z=0, pixels=[GREEN] * 16)
    if with_dest:
        c.add_node("D", ":/W0", 2, 2, z=-1, e=0, pixels=[(0, 0, 0, 0)] * 4)
    for n in (":/W0", "G", "A", "BG") + (("D",) if with_dest else ()):
        c.mark_full_dirty(n)
    return c


def compose_case(**kw):
    c = scene(
        kw.get("set_w", 0),
        kw.get("set_h", 0),
        kw.get("child_x", 0),
        kw.get("child_y", 0),
        kw.get("set_e", 1),
        kw.get("set_a", 256),
    )
    px, events = c.compose(":/W0")
    counts = {
        "red": sum(1 for p in px if tuple(p) == RED),
        "green": sum(1 for p in px if tuple(p) == GREEN),
    }
    counts["other"] = 16 - counts["red"] - counts["green"]
    return {
        "pixels": counts,
        "jobs": [
            {
                "job": e["job"],
                "parent": e["parent"],
                "child": e["child"],
                "dst_xy": e["dst_xy"],
                "wh": e["wh"],
            }
            for e in events
        ],
        "set_meta": {"w": c.img_meta("G")["w"], "h": c.img_meta("G")["h"]},
    }


def main():
    out = {
        "unsized": compose_case(),
        "explicit_0x0": compose_case(set_w=0, set_h=0),
        "unsized_e0": compose_case(set_e=0),
        "unsized_a128": compose_case(set_a=128),
        "sized_4x4": compose_case(set_w=4, set_h=4),
        "sized_2x2_child_1_1": compose_case(set_w=2, set_h=2, child_x=1, child_y=1),
        "sized_2x2_child_outside": compose_case(set_w=2, set_h=2, child_x=3, child_y=3),
    }
    for name in ("unsized", "explicit_0x0", "unsized_e0", "unsized_a128"):
        r = out[name]
        assert r["pixels"] == {"red": 0, "green": 16, "other": 0}, (name, r)
        assert [j["child"] for j in r["jobs"]] == ["BG"], (name, r["jobs"])
    assert out["sized_4x4"]["pixels"] == {"red": 4, "green": 0, "other": 12}
    assert [j["child"] for j in out["sized_4x4"]["jobs"]] == ["A", "G"]
    assert out["sized_2x2_child_1_1"]["pixels"] == {"red": 1, "green": 12, "other": 3}
    assert [j["child"] for j in out["sized_2x2_child_1_1"]["jobs"]] == ["BG", "A", "G"]
    assert out["sized_2x2_child_outside"]["pixels"] == {
        "red": 0,
        "green": 12,
        "other": 4,
    }
    assert [j["child"] for j in out["sized_2x2_child_outside"]["jobs"]] == ["BG", "G"]

    info = CgInfoProbe()
    info.add_node("W", None, 4, 4, is_group=True)
    info.e.p32(info.nodes["W"] + 0x14, 0)
    info.add_node("G", "W", 0, 0, is_group=True, z=5)
    info.add_node("S", "W", 2, 3, is_group=True, z=6)
    out["cginfo"] = {}
    for name, layer, kind in (
        ("unsized_sx", "G", 12),
        ("unsized_sy", "G", 13),
        ("sized_sx", "S", 12),
        ("sized_sy", "S", 13),
    ):
        ret, stores = info.query([(0, layer.encode()), (kind, 1)])
        out["cginfo"][name] = {"ret": ret, "let": stores}
    assert out["cginfo"]["unsized_sx"]["let"] == [0] and out["cginfo"]["unsized_sy"][
        "let"
    ] == [0], out["cginfo"]
    assert out["cginfo"]["sized_sx"]["let"] == [2] and out["cginfo"]["sized_sy"][
        "let"
    ] == [3], out["cginfo"]

    c = scene(0, 0, with_dest=True)
    c.compose(":/W0")
    ret = run_cgact(c, [(0, b"G/"), (1, b"D"), (59, 1)])
    d = c.img_meta("D")
    out["copy2_from_unsized"] = {
        "ret": ret,
        "d_w": d["w"],
        "d_h": d["h"],
        "d_pixels": c.pixels("D")[:1],
    }

    class RealLookup(CmdHarness):
        def _hook_code(self, u, a, size, ud):
            if a == LOOKUP:
                self.trace.append(hex(a))
                return
            super()._hook_code(u, a, size, ud)

    h = RealLookup()
    h.add_node(":/W0", None, 4, 4, is_group=True)
    h.mark_full_dirty(":/W0")
    ret = h.run_handler(
        handler_for(0x42041C),
        1,
        [(0, str_literal(b"G/A")), (29, str_literal(b""))],
        kw_types={0: 1, 29: 1},
    )
    out["child_of_missing_set"] = {
        "ret": ret,
        "errors": [e[1] for e in h.errors],
        "root_children": len(h.sibling_order(":/W0")),
    }
    assert (
        out["child_of_missing_set"]["ret"] == 0xFFFFFFFF
        and out["child_of_missing_set"]["root_children"] == 0
    ), out["child_of_missing_set"]
    dst = EVIDENCE_ROOT / f"unsized_set_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    if GAME:
        from uc_cmd import write_diff

        write_diff(
            "unsized_set_vectors",
            out,
            {"cginfo": CGINFO, "lookup": LOOKUP, "cg": handler_for(0x42041C)},
        )
    print(f"unsized set vectors passed -> {dst}")


if __name__ == "__main__":
    main()
