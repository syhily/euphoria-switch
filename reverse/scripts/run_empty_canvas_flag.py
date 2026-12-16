#!/usr/bin/env python3
"""A `FILE=''` canvas composites as an opaque surface in the engine: the real CG handler creates the
layer through the engine's own `FILE=''` path (flag7e stays clear — no alpha channel), and the
compositor then draws it with job 0x65, the per-pixel copy / layer-alpha blend that ignores the
pixel alpha. Pixel (0,0) of such a canvas is `(128,128,128,0)`: over a green background it lands as
grey (A=256: `(128,128,128,0)` copied verbatim; A=128: `(64,192,64,128)`, the layer alpha applied to
the grey), whereas an alpha-aware surface (flag7e=1, job 0x67) leaves the background there.

    python reverse/scripts/run_empty_canvas_flag.py [--game]

Scene: root `:/W0` (4x4 set), `BG` (opaque green, z 0), `L` created by
`CG[ID=L FILE='' SX=2 SY=2 Z=1 X=0 Y=0 E=1]` (the canvas: (0,0) grey alpha 0, the rest opaque
black). Cases: A=256 and A=128 with the engine's flag, then the same layer with flag7e set by hand
for contrast. Output `reverse/evidence/empty_canvas_flag_vectors{_game}.json` + the game diff.
"""

import json
import sys

from common import EVIDENCE_ROOT
from uc_oracle import BUF, FLAG, GAME, HANDLERS, H, Oracle, W

SUFFIX = "_game" if GAME else ""
GREEN = (0, 255, 0, 255)


def find(o, name):
    node = o.r32(o.root)
    while node and o.cstr(o.r32(node + 0x14)) != name:
        node = o.r32(node + 0x0C)
    return node


def scene(alpha):
    o = Oracle()
    o.add_node("BG", ":/W0", 4, 4, z=0, pixels=[GREEN] * 16)
    args = [(0, "L"), (29, ""), (6, 2), (7, 2), (5, 1), (3, 0), (4, 0), (1, 1)]
    if alpha != 256:
        args.append((2, alpha))
    ret, errs = o.run("CG", args)
    assert ret == 0 and not errs, (ret, errs)
    node = find(o, "L")
    o.nodes["L"] = node
    o.node_names[node] = "L"
    img = o.r32(node + 0x34)
    o.img_names[img] = "L"
    return o, img


def compose(o):
    o.flush()  # the frame loop applies pending E/A before it composes
    o.mark_full_dirty(":/W0")
    o.mark_full_dirty("BG")
    o.mark_full_dirty("L")
    px, events = o.compose(":/W0")
    jobs = [[e["job"], e["flag7e"], e["alpha"], e["child"]] for e in events]
    return [list(p) for p in px[:4]], jobs


def main():
    out = {}
    for alpha in (256, 128):
        o, img = scene(alpha)
        buf = o.r32(img + BUF)
        canvas = [tuple(o.u.mem_read(buf + i * 4, 4)) for i in range(4)]
        px, jobs = compose(o)
        out[f"engine_flag_a{alpha}"] = {
            "flag7e": o.u.mem_read(img + FLAG, 1)[0],
            "canvas_wh": [o.i32(img + W), o.i32(img + H)],
            "canvas_0_0": list(canvas[0]),
            "canvas_other": list(canvas[1]),
            "jobs": jobs,
            "pixels": px,
        }
        o.u.mem_write(img + FLAG, b"\x01")
        px, jobs = compose(o)
        out[f"aware_flag_a{alpha}"] = {"jobs": jobs, "pixels": px}
    e256, e128 = out["engine_flag_a256"], out["engine_flag_a128"]
    assert e256["flag7e"] == 0 and e256["canvas_wh"] == [2, 2], e256
    assert e256["canvas_0_0"] == [128, 128, 128, 0], e256
    assert e256["canvas_other"] == [0, 0, 0, 255], e256
    assert e256["pixels"][0] == [128, 128, 128, 0], e256
    assert e128["pixels"][0] == [64, 192, 64, 128], e128
    assert [j[0] for j in e256["jobs"] if j[3] == "L"] == ["0x65"], e256
    assert [j[0] for j in e128["jobs"] if j[3] == "L"] == ["0x65"], e128
    assert [j[0] for j in out["aware_flag_a256"]["jobs"] if j[3] == "L"] == [
        "0x67"
    ], out
    # the alpha-aware job over green: the 2014 kernel leaves the destination exactly (255), the
    # 0.474 one a +-1 residue (254) — the known build difference of the 0x67 kernel
    aware = (0, 255, 0, 255) if GAME else (0, 254, 0, 254)
    assert tuple(out["aware_flag_a256"]["pixels"][0]) == aware, out
    assert tuple(out["aware_flag_a128"]["pixels"][0]) == aware, out
    out["rule"] = (
        "FILE='' leaves flag7e clear: the compositor draws the canvas with job 0x65 (per-pixel copy / "
        "layer-alpha blend); pixel (0,0) (128,128,128,0) lands as opaque grey over the background"
    )
    dst = EVIDENCE_ROOT / f"empty_canvas_flag_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=1))
    if GAME:
        from uc_cmd import write_diff

        write_diff("empty_canvas_flag_vectors", out, {"cg": HANDLERS["CG"][1]})
    print(f"empty canvas flag vectors passed -> {dst}")


if __name__ == "__main__":
    main()
