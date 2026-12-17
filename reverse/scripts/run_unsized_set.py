#!/usr/bin/env python3
"""Unsized layer sets and the implicit-layer-set question (RE-EUPHORIA.md §7.1, GOAL-2.0.md).

The engine creates a layer set only when `CG[ID='G/' ...]` carries `Z`, `SX` and `SY` (either
axis may be 0). A set created with SX=0 or SY=0 owns no canvas (`img` w/h 0, no buffer) and is
never composed — the compositor skips it like a 0x0 image layer, E and A notwithstanding, so none
of its children reaches the screen. A sized set composes its children into its canvas (children
outside it are clipped away) and then covers its parent with that canvas as an opaque surface.
`CGINFO[SX/SY]` of an unsized set reports 0 / 0; `CGACT[ID='G/' ID2=D COPY2=1]` from it leaves D
alone. A child command whose parent set does not exist (or is an image layer) is rejected with
errors 0x18786 and creates nothing: the engine never creates an implicit parent set, so no
implicit set without SX/SY can be drawn. `CG` on a group with FILE or RID is rejected (0x18ba0).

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
from uc_oracle import Oracle

if GAME:
    import game_map
LOOKUP = game_map.game_function(0x422B61) if GAME else 0x422B61
SUFFIX = "_game" if GAME else ""
RED, GREEN = (0, 0, 255, 255), (0, 255, 0, 255)
GREEN_RGBA, RED_RGBA = (0, 255, 0, 255), (255, 0, 0, 255)


def cg_oracle(viewport=(4, 4)):
    o = Oracle(viewport=viewport)

    def loader(name):
        if name == "bg":
            return 4, 4, [GREEN] * 16, 0
        if name == "red":
            return 2, 2, [RED] * 4, 0
        return 1, 1, [(128, 128, 128, 0)], 0

    o.file_loader = loader
    return o


def layer_summary(o, name=":/W0/G"):
    row = o.layers().get(name)
    if row is None:
        return {"exists": False}
    return {
        "exists": True,
        "kind": row[0],
        "z": row[1],
        "w": row[9],
        "h": row[10],
    }


def pixel_counts(px):
    counts = {"green": 0, "red": 0, "transparent": 0, "other": 0}
    for i in range(0, len(px), 4):
        pixel = tuple(px[i : i + 4])
        if pixel == GREEN_RGBA:
            counts["green"] += 1
        elif pixel == RED_RGBA:
            counts["red"] += 1
        elif pixel == (0, 0, 0, 0):
            counts["transparent"] += 1
        else:
            counts["other"] += 1
    return counts


def case_group_creation():
    out = {}
    cases = {
        "no_params": [],
        "z_only": [(5, 1)],
        "sx_sy_no_z": [(6, 2), (7, 2)],
        "z_sx_no_sy": [(5, 1), (6, 2)],
        "z_sy_no_sx": [(5, 1), (7, 2)],
        "z_sx_sy": [(5, 1), (6, 2), (7, 2)],
        "z_sx0_sy0": [(5, 1), (6, 0), (7, 0)],
        "z_sx0_sy2": [(5, 1), (6, 0), (7, 2)],
        "z_sx2_sy0": [(5, 1), (6, 2), (7, 0)],
    }
    for name, extra in cases.items():
        o = cg_oracle()
        ret, errs = o.run("CG", [(0, "G/")] + extra)
        out[name] = {
            "ret": ret,
            "errors": errs,
            "group": layer_summary(o),
        }
    return out


def case_group_rejected():
    out = {}
    for name, file_args in (
        ("file_empty", [(29, "")]),
        ("file_image", [(29, "red")]),
        ("rid", [(30, "red")]),
    ):
        o = cg_oracle()
        ret, errs = o.run(
            "CG", [(0, "G/"), (5, 1), (6, 2), (7, 2)] + file_args
        )
        out[name] = {
            "ret": ret,
            "errors": errs,
            "group": layer_summary(o),
        }
    return out


def case_missing_parent():
    out = {}
    o = cg_oracle()
    ret, errs = o.run("CG", [(0, "G/A"), (29, ""), (5, 1), (1, 1), (2, 256)])
    out["missing_set_with_z"] = {
        "ret": ret,
        "errors": errs,
        "layers": len(o.layers()) - 1,
    }
    o = cg_oracle()
    ret, errs = o.run("CG", [(0, "G"), (29, "red"), (5, 1), (1, 1)])
    o2_ret, o2_errs = o.run(
        "CG", [(0, "G/A"), (29, ""), (5, 1), (1, 1), (2, 256)]
    )
    out["parent_is_image"] = {
        "parent_create_ret": ret,
        "parent_create_errors": errs,
        "ret": o2_ret,
        "errors": o2_errs,
        "child_exists": ":/W0/G/A" in o.layers(),
    }
    return out


def case_created_cases():
    out = {}

    def run_scene(group_args, child_args=None):
        o = cg_oracle()
        steps = [
            ("BG", [(0, "BG"), (29, "bg"), (5, 0), (1, 1), (2, 256)]),
            ("G/", group_args),
        ]
        if child_args is not None:
            steps.append(("G/A", child_args))
        results = {}
        for label, args in steps:
            ret, errs = o.run("CG", args)
            results[label] = {"ret": ret, "errors": errs}
        child = layer_summary(o, ":/W0/G/A")
        w, h, px = o.compose_surface()
        return {
            "runs": results,
            "group": layer_summary(o),
            "child": child,
            "pixels": pixel_counts(px),
            "size": [w, h],
        }

    group_base = [(0, "G/"), (5, 5), (1, 1), (2, 256), (3, 1), (4, 1)]
    child = [(0, "G/A"), (29, "red"), (5, 1), (1, 1), (2, 256), (3, 0), (4, 0)]
    out["0x0"] = run_scene(group_base + [(6, 0), (7, 0)], child)
    out["0x2"] = run_scene(group_base + [(6, 0), (7, 2)], child)
    out["2x0"] = run_scene(group_base + [(6, 2), (7, 0)], child)
    out["2x2"] = run_scene(group_base + [(6, 2), (7, 2)], child)
    out["2x2_empty"] = run_scene(group_base + [(6, 2), (7, 2)])
    out["no_sx_sy"] = run_scene(group_base)

    o = cg_oracle()
    o.run("CG", [(0, "G/"), (5, 1), (6, 0), (7, 0), (1, 1)])
    queries = {}
    for name, slot in (("sx", 12), ("sy", 13)):
        ret, errs, value = o.run_query("CGINFO", [(0, "G"), (slot, 1)])
        queries[name] = {"ret": ret, "errors": errs, "value": value}
    out["created_cginfo"] = queries
    return out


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
    out["cg_group_creation"] = case_group_creation()
    group_creation = out["cg_group_creation"]
    for name in ("no_params", "z_only", "sx_sy_no_z", "z_sx_no_sy", "z_sy_no_sx"):
        assert group_creation[name] == {
            "ret": 0,
            "errors": [],
            "group": {"exists": False},
        }, (name, group_creation[name])
    for name, width, height in (
        ("z_sx_sy", 2, 2),
        ("z_sx0_sy0", 0, 0),
        ("z_sx0_sy2", 0, 2),
        ("z_sx2_sy0", 2, 0),
    ):
        result = group_creation[name]
        assert result["ret"] == 0 and result["errors"] == [], (name, result)
        assert result["group"]["exists"] and result["group"]["kind"] == "group", result
        assert result["group"]["w"] == width and result["group"]["h"] == height, result
    out["cg_group_rejected"] = case_group_rejected()
    for name, result in out["cg_group_rejected"].items():
        assert result["ret"] == 0xFFFFFFFF and result["errors"] == [101280], (
            name,
            result,
        )
        assert result["group"] == {"exists": False}, (name, result)
    out["child_missing_parent"] = case_missing_parent()
    missing = out["child_missing_parent"]
    assert missing["missing_set_with_z"] == {
        "ret": 0xFFFFFFFF,
        "errors": [100230, 100230],
        "layers": 0,
    }, missing
    assert missing["parent_is_image"]["parent_create_ret"] == 0, missing
    assert missing["parent_is_image"]["ret"] == 0xFFFFFFFF, missing
    assert missing["parent_is_image"]["errors"] == [100230, 100230], missing
    assert not missing["parent_is_image"]["child_exists"], missing
    out["cg_created_cases"] = case_created_cases()
    created = out["cg_created_cases"]
    for name, width, height in (
        ("0x0", 0, 0),
        ("0x2", 0, 2),
        ("2x0", 2, 0),
    ):
        result = created[name]
        assert result["group"]["exists"], (name, result)
        assert (result["group"]["w"], result["group"]["h"]) == (width, height), (
            name,
            result,
        )
        assert result["child"]["exists"], (name, result)
        assert result["pixels"] == {
            "green": 16,
            "red": 0,
            "transparent": 0,
            "other": 0,
        }, (name, result)
    assert created["2x2"]["child"]["exists"], created["2x2"]
    assert created["2x2"]["pixels"] == {
        "green": 12,
        "red": 4,
        "transparent": 0,
        "other": 0,
    }, created["2x2"]
    assert created["2x2_empty"]["child"] == {"exists": False}, created["2x2_empty"]
    assert created["2x2_empty"]["pixels"] == {
        "green": 12,
        "red": 0,
        "transparent": 4,
        "other": 0,
    }, created["2x2_empty"]
    assert created["no_sx_sy"]["group"] == {"exists": False}, created["no_sx_sy"]
    assert created["no_sx_sy"]["child"] == {"exists": False}, created["no_sx_sy"]
    assert created["no_sx_sy"]["pixels"] == {
        "green": 16,
        "red": 0,
        "transparent": 0,
        "other": 0,
    }, created["no_sx_sy"]
    for name in ("sx", "sy"):
        assert created["created_cginfo"][name] == {
            "ret": 0,
            "errors": [],
            "value": 0,
        }, created["created_cginfo"]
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
