#!/usr/bin/env python3
"""How a sized layer set's canvas evolves across frames in the real CPU compositor
(RE-EUPHORIA.md §8.3): frame 1 baseline, then per case a state change through the real
handlers (CG with pending E/A, the root-tree flush, the real `0x426b68` touch helper, and the
real CGACT handler for RECTPAINT/SIZE), a real frame-end compose (`0x421904` / `0x421ec0`,
`in_dl=0`), and the real frame-end dirty clear (`0x412864` / `0x412bbc`) between frames.

Scene: root `:/W0` 8x8 group prefilled (100,100,100,255); sibling `BG` 8x8 opaque green
(0,255,0,255), z=-1; sized set `G` (`G/`) 4x4 at X=1,Y=1,z=0, alpha 256; opaque 4x4 child `C`
of `G` at X=0,Y=0,z=0, red (0,0,255,255, BGRA), flag7e=0. Each frame record stores the group's
dirty rect/flags (+0x28..+0x48, +0x4a) before compose, G's 4x4 canvas pixels, the 8x8 root
pixels, and the compositor job trace. Output
`group_canvas_history_vectors{_game}.json` and `group_canvas_history_vectors_game_diff.json`.
"""

import json
import struct
import sys

from common import EVIDENCE_ROOT

GAME = "--game" in sys.argv
SUFFIX = "_game" if GAME else ""

if GAME:
    import game_map
    from uc_cgact_game import G
    from uc_compositor_game import Compositor

    TOUCH = game_map.game_function(0x426B68)
    CLEAR = game_map.game_function(0x412864)
    CGACT = G["cgact"]
    PC, ARG_INT, ARG_STR, RESULT = (
        G["pc"],
        G["arg_int"],
        G["arg_str"],
        G["result_i64"],
    )
else:
    from uc_compositor import Compositor

    TOUCH, CLEAR, CGACT = 0x426B68, 0x412864, 0x426FD4
    PC, ARG_INT, ARG_STR, RESULT = 0x7E04D8, 0x660280, 0x660B00, 0x793160

GRAY = [100, 100, 100, 255]
GREEN = [0, 255, 0, 255]
RED = [0, 0, 255, 255]
BG_PAINT = 0x00102030
SCENE = {
    "root": {
        "id": ":/W0",
        "w": 8,
        "h": 8,
        "is_group": True,
        "prefill_bgra": GRAY,
        "flag7e": 0,
    },
    "BG": {
        "parent": ":/W0",
        "w": 8,
        "h": 8,
        "x": 0,
        "y": 0,
        "z": -1,
        "fill_bgra": GREEN,
        "alpha": 256,
        "flag7e": 0,
        "mode": 0,
    },
    "G": {
        "id": "G/",
        "parent": ":/W0",
        "w": 4,
        "h": 4,
        "x": 1,
        "y": 1,
        "z": 0,
        "is_group": True,
        "alpha": 256,
        "flag7e": 0,
    },
    "C": {
        "parent": "G",
        "w": 4,
        "h": 4,
        "x": 0,
        "y": 0,
        "z": 0,
        "fill_bgra": RED,
        "alpha": 256,
        "flag7e": 0,
        "mode": 0,
    },
}


def run_cgact(c, args):
    """Run the real CGACT handler with real records (keyword table slot 2)."""
    recs = bytearray()
    expr = bytearray()
    for kw, v in args:
        off = len(expr)
        raw = (
            v + b"\0"
            if isinstance(v, bytes)
            else b"\x4c\x08\x00" + struct.pack("<q", v)
        )
        expr += raw
        recs += struct.pack("<BBHII", kw, 0, 1, len(raw), off)
    c.u.mem_write(c.DATA + 0x100, b"\0" * 0x100)
    for kw, v in args:
        c.u.mem_write(
            c.DATA + 0x100 + kw,
            bytes([1 if isinstance(v, bytes) else (2 if kw in (5, 6) else 0)]),
        )
    c.u.mem_write(c.DATA + 0x1000, bytes(expr))
    c.u.mem_write(c.DATA + 0x2000, bytes(recs))
    c.e.p32(c.DATA + 0x500 + 2 * 4, c.DATA + 0x100)
    c.e.p32(c.DATA + 0x600 + 2 * 4, c.DATA + 0x200)
    c.e.p32(c.CTX + 0x8018, c.DATA + 0x3000)
    c.e.p32(c.CTX + 0x801C, c.DATA + 0x4000)
    c.e.p32(c.CTX + 0x8020, c.DATA + 0x1000)
    c.u.mem_write(c.DATA + 0x3000, bytes([len(args)]))
    c.e.p32(c.DATA + 0x4000, c.DATA + 0x2000)
    c.e.p32(c.CTX + 0x8010, 0)
    c.e.p32(PC, 0)
    c.u.mem_write(ARG_INT, b"\0" * 0x1000)
    c.u.mem_write(ARG_STR, b"\0" * 0x400)
    c.u.mem_write(RESULT, b"\0" * 32)
    c.e.cdecl(CGACT, [])
    from unicorn.x86_const import UC_X86_REG_EAX

    return c.u.reg_read(UC_X86_REG_EAX)


def touch(c, name):
    """Real dirty helper 0x426b68: mark the node and its ancestors dirty."""
    c.e.custom(TOUCH, c.nodes[name], 0, 0, [])


def clear_dirty(c):
    """Real frame-end recursive dirty-state clear 0x412864."""
    c.e.custom(CLEAR, c.nodes[":/W0"], 0, 0, [])


def make_scene(with_c=True):
    c = Compositor()
    c.add_node(
        ":/W0",
        None,
        8,
        8,
        is_group=True,
        pixels=[GRAY] * 64,
        flag7e=0,
    )
    c.add_node(
        "BG",
        ":/W0",
        8,
        8,
        z=-1,
        pixels=[GREEN] * 64,
        flag7e=0,
    )
    c.add_node(
        "G",
        ":/W0",
        4,
        4,
        z=0,
        x=1,
        y=1,
        is_group=True,
        alpha=256,
        flag7e=0,
    )
    if with_c:
        c.add_node(
            "C",
            "G",
            4,
            4,
            z=0,
            x=0,
            y=0,
            pixels=[RED] * 16,
            flag7e=0,
        )
    c.mark_full_dirty("G")
    c.mark_full_dirty(":/W0")
    return c


def dirty_fields(c, name):
    img = c.r32(c.nodes[name] + 0x34)
    return {
        "rect": [c.i64(img + off) for off in (0x28, 0x30, 0x38, 0x40)],
        "valid": c.u.mem_read(img + 0x48, 1)[0],
        "subtree": c.u.mem_read(img + 0x4A, 1)[0],
        "count": c.r32(img + 4),
    }


def simplify_jobs(events):
    keys = ("job", "parent", "child", "src_xy", "dst_xy", "wh", "alpha", "flag7e")
    return [{k: event[k] for k in keys} for event in events]


def compose_frame(c, frame):
    group_dirty = dirty_fields(c, "G")
    root_dirty = dirty_fields(c, ":/W0")
    root_px, events = c.compose(":/W0", in_dl=0)
    record = {
        "frame": frame,
        "canvas_pixels": c.pixels("G"),
        "root_pixels": root_px,
        "dirty": group_dirty,
        "root_dirty": root_dirty,
        "jobs": simplify_jobs(events),
    }
    clear_dirty(c)
    return record


def fresh_frames(with_c=True):
    c = make_scene(with_c)
    return c, [compose_frame(c, 1)]


def frame2(c, frames, action):
    action()
    c.flush_ea(":/W0")
    frames.append(compose_frame(c, 2))


def case_hide_child():
    c, frames = fresh_frames()

    def change():
        assert c.run_cg([(0, b"C"), (1, 0)]) == 0

    frame2(c, frames, change)
    return frames


def case_move_child():
    c, frames = fresh_frames()

    def change():
        assert c.run_cg([(0, b"C"), (3, 2), (4, 2)]) == 0

    frame2(c, frames, change)
    return frames


def case_shrink_child():
    c, frames = fresh_frames()

    def change():
        assert run_cgact(c, [(0, b"C"), (12, 2), (13, 2), (20, 1)]) == 0
        meta = c.img_meta("C")
        assert meta["w"] == 2 and meta["h"] == 2, meta

    frame2(c, frames, change)
    return frames


def case_hide_then_show():
    c, frames = fresh_frames()
    assert c.run_cg([(0, b"C"), (1, 0)]) == 0
    c.flush_ea(":/W0")
    frames.append(compose_frame(c, 2))
    assert c.run_cg([(0, b"C"), (1, 1)]) == 0
    c.flush_ea(":/W0")
    frames.append(compose_frame(c, 3))
    return frames


def case_empty_from_start():
    c = make_scene(with_c=False)
    frames = [compose_frame(c, 1)]
    frames.append(compose_frame(c, 2))
    return frames


def case_sibling_dirty_only():
    c, frames = fresh_frames()

    def change():
        assert run_cgact(c, [(0, b"BG"), (5, BG_PAINT), (52, 1)]) == 0

    frame2(c, frames, change)
    assert frames[1]["canvas_pixels"] == frames[0]["canvas_pixels"]
    return frames


def case_group_hidden_children_shown():
    c, frames = fresh_frames()
    assert c.run_cg([(0, b"G/"), (1, 0)]) == 0
    c.flush_ea(":/W0")
    touch(c, "C")
    frames.append(compose_frame(c, 2))
    assert c.run_cg([(0, b"G/"), (1, 1)]) == 0
    c.flush_ea(":/W0")
    frames.append(compose_frame(c, 3))
    return frames


def case_child_alpha():
    c, frames = fresh_frames()

    def change():
        assert c.run_cg([(0, b"C"), (2, 128)]) == 0

    frame2(c, frames, change)
    return frames


MODEL = (
    "When a group's dirty rect is valid, 0x421911 clamps it to the group canvas and zeroes that "
    "rectangle before redrawing visible children, so old child regions become zeros (black), "
    "never stale pixels; a child change propagates its old+new bounds to the group (here the 4x4 "
    "child covers the whole 4x4 set). When the group's own dirty flag is clear it is not "
    "recomposed (no child jobs) and keeps its previous canvas: a sibling-only dirty redraws the "
    "parent and reuses the cached group canvas; a hidden E=0 group skips parent compositing but "
    "still refreshes its dirty children when dirtied (0x426b68), and its retained canvas is "
    "reused when shown again."
)


def main():
    cases = {
        "hide_child": case_hide_child,
        "move_child": case_move_child,
        "shrink_child": case_shrink_child,
        "hide_then_show": case_hide_then_show,
        "empty_from_start": case_empty_from_start,
        "sibling_dirty_only": case_sibling_dirty_only,
        "group_hidden_children_shown": case_group_hidden_children_shown,
        "child_alpha": case_child_alpha,
    }
    out = {"model": MODEL, "scene": SCENE}
    for name, run in cases.items():
        frames = run()
        out[name] = {"frames": frames}
        print(
            f"{name}: "
            + ", ".join(
                f"f{r['frame']} dirtyG={r['dirty']['rect']}/v{r['dirty']['valid']}"
                f"/s{r['dirty']['subtree']} jobs={len(r['jobs'])} "
                f"G0={r['canvas_pixels'][0]} R0={r['root_pixels'][0]}"
                for r in frames
            )
        )
    dst = EVIDENCE_ROOT / f"group_canvas_history_vectors{SUFFIX}.json"
    dst.write_text(json.dumps(out, indent=2) + "\n")
    print(f"group canvas history vectors{SUFFIX}: {len(cases)} cases -> {dst}")
    if GAME:
        from uc_cmd import write_diff

        write_diff(
            "group_canvas_history_vectors",
            out,
            {"touch": TOUCH, "clear": CLEAR, "cgact": CGACT},
        )


if __name__ == "__main__":
    main()
