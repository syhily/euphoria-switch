#!/usr/bin/env python3
"""Screen COPY2 timing (CGACT[ID=':/W0/' COPY2=1 ID2=D]) on the real compositor and CGACT handler
(`uc_compositor.py` / `uc_compositor_game.py`), with every handler step recorded through its
entry address: classify (`0x40ccbc`), lookup (`0x422b61`), E/A flush (`0x426c74`), compose
(`0x421911`), dirty notify (`0x408320`), COPY2 kernel (`0x42bc48`).

A CGACT whose ID is a layer set (trailing `/`) marks the set's canvas fully dirty, flushes the
pending E/A of the whole root tree and composes the set synchronously with `in_dl = 1` before it
resolves ID2 and runs the pixel operation (handler `0x42708a..0x4270d8`); the frame-end compose
(`0x408662`) passes `in_dl = 0`. The screen copy therefore reads the composition *at the command,
after the flush*:

  scene: root ':/W0' (layer set, 4x4) with D (E=0, z -1), BG (opaque red, z 0), FG (alpha 128, z 1)
  1. compose(root)                       -> C1 = BG blended with FG (frame end, in_dl 0)
  2a. CG[ID=FG E=0]                      -> pending E only
      CGACT[ID=':/W0/' ID2=D COPY2=1]    -> flush (FG live E=0), compose -> red, D == red != C1
  2b. CGACT[ID=FG RECTPAINT=1 SET=green] -> FG pixels change now
      CGACT[ID=':/W0/' ID2=D COPY2=1]    -> compose -> green over red, D == that != C1
  3. compose(root); a second COPY2       -> D == the same composition

`--game` runs the same scene on game/euphoriaHD.exe (every hook address through game_map).
Output `screen_copy_timing_vectors{_game}.json` and `screen_copy_timing_vectors_game_diff.json`.
"""

import json
import struct
import sys

from common import EVIDENCE_ROOT
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EDX, UC_X86_REG_ESP

GAME = "--game" in sys.argv
if GAME:
    import game_map
    from uc_cgact_game import G
    from uc_compositor_game import Compositor

    CGACT = G["cgact"]
    PC, ARG_INT, ARG_STR, RESULT = G["pc"], G["arg_int"], G["arg_str"], G["result_i64"]
    CLASSIFY, LOOKUP, FLUSH, COMPOSE, DIRTY, COPY2 = (
        game_map.game_function(a)
        for a in (0x40CCBC, 0x422B61, 0x426C74, 0x421911, 0x408320, 0x42BC48)
    )
else:
    from uc_compositor import Compositor

    CGACT = 0x426FD4
    PC, ARG_INT, ARG_STR, RESULT = 0x7E04D8, 0x660280, 0x660B00, 0x793160
    CLASSIFY, LOOKUP, FLUSH, COMPOSE, DIRTY, COPY2 = (
        0x40CCBC,
        0x422B61,
        0x426C74,
        0x421911,
        0x408320,
        0x42BC48,
    )
SUFFIX = "_game" if GAME else ""
HOOKS = {
    CLASSIFY: "classify",
    LOOKUP: "lookup",
    FLUSH: "flush",
    COMPOSE: "compose",
    DIRTY: "dirty",
    COPY2: "copy2",
}

RED, BLUE, GREEN = (0, 0, 255, 255), (255, 0, 0, 255), (0, 255, 0, 255)


def run_cgact(c, args):
    """The real CGACT handler with real records (the keyword tables of command slot 2)."""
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
    c.steps = []
    c.events = []
    c.e.cdecl(CGACT, [])
    return c.e.uc.reg_read(UC_X86_REG_EAX)


def hook_steps(c):
    def step(u, a, size, ud):
        item = HOOKS[a]
        if item == "compose":
            item += f"(in_dl={u.reg_read(UC_X86_REG_EDX) & 0xFF})"
        c.steps.append(item)

    for a in HOOKS:
        c.u.hook_add(UC_HOOK_CODE, step, begin=a, end=a)


def scene():
    c = Compositor()
    c.add_node(":/W0", None, 4, 4, is_group=True)
    c.add_node("D", ":/W0", 4, 4, z=-1, e=0, pixels=[(0, 0, 0, 0)] * 16)
    c.add_node("BG", ":/W0", 4, 4, z=0, pixels=[RED] * 16)
    c.add_node("FG", ":/W0", 4, 4, z=1, alpha=128, pixels=[BLUE] * 16)
    c.mark_full_dirty(":/W0")
    for n in ("BG", "FG"):
        c.mark_full_dirty(n)
    hook_steps(c)
    return c


def case(change):
    c = scene()
    c.steps = []
    c1, _ = c.compose(":/W0")
    frame_end_steps = list(c.steps)
    root_flag_frame_end = c.img_meta(":/W0")["flag7e"]
    change(c)
    ret = run_cgact(c, [(0, b":/W0/"), (1, b"D"), (59, 1)])
    d = c.pixels("D")
    root_after = c.pixels(":/W0")
    root_flag_cgact = c.img_meta(":/W0")["flag7e"]
    steps = list(c.steps)
    jobs = list(c.events)
    c.steps = []
    c2, _ = c.compose(":/W0")
    ret2 = run_cgact(c, [(0, b":/W0/"), (1, b"D"), (59, 1)])
    d2 = c.pixels("D")
    key = [
        x
        for i, x in enumerate(steps)
        if x != "dirty" and not (x == "flush" and i and steps[i - 1] == "flush")
    ]
    return {
        "c1": c1[0],
        "copy": d[0],
        "root_after_cgact": root_after[0],
        "steps": steps,
        "key_steps": key,
        "root_flag7e_frame_end": root_flag_frame_end,
        "root_flag7e_cgact": root_flag_cgact,
        "frame_end_steps": frame_end_steps,
        "jobs_during_cgact": jobs,
        "c2": c2[0],
        "copy2": d2[0],
        "ret": ret,
        "ret2": ret2,
        "fg_live_e": c.img_meta("FG")["live_e"],
        "copy_all": d == root_after,
        "copy2_all": d2 == c2,
    }


def hide_fg(c):
    assert c.run_cg([(0, b"FG"), (1, 0)]) == 0


def repaint_fg(c):
    assert run_cgact(c, [(0, b"FG"), (5, 0x00FF00), (52, 1)]) == 0
    assert tuple(c.pixels("FG")[0]) == GREEN, c.pixels("FG")[0]


def main():
    out = {"hide_fg": case(hide_fg), "repaint_fg": case(repaint_fg)}
    for name, r in out.items():
        assert r["key_steps"] == [
            "classify",
            "lookup",
            "flush",
            "compose(in_dl=1)",
            "classify",
            "lookup",
            "copy2",
        ], (name, r["steps"])
        assert r["frame_end_steps"] == ["compose(in_dl=0)"], (
            name,
            r["frame_end_steps"],
        )
        assert r["ret"] == 0 and r["ret2"] == 0
        assert r["copy"] == r["root_after_cgact"] != r["c1"] and r["copy_all"], (
            name,
            r,
        )
        assert r["copy2"] == r["c2"] == r["copy"] and r["copy2_all"], (name, r)
        assert r["jobs_during_cgact"] and all(
            j["parent"] == ":/W0" for j in r["jobs_during_cgact"]
        ), (name, r)
    assert (
        out["hide_fg"]["fg_live_e"] == 0
    ), "the layer-set CGACT flushed pending E before composing"
    out["model"] = (
        "layer-set CGACT: flush the root tree's pending E/A, mark the set's canvas fully dirty, "
        "compose the set (in_dl=1), then resolve ID2 and run the operation; the copy is the "
        "composition at the command after the flush, not the frame-end buffer"
    )
    dst = EVIDENCE_ROOT / f"screen_copy_timing_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    if GAME:
        from uc_cmd import write_diff

        write_diff(
            "screen_copy_timing_vectors",
            out,
            {
                k: v
                for k, v in zip(
                    (
                        "classify",
                        "lookup",
                        "flush",
                        "compose",
                        "dirty",
                        "copy2",
                        "cgact",
                    ),
                    (CLASSIFY, LOOKUP, FLUSH, COMPOSE, DIRTY, COPY2, CGACT),
                )
            },
        )
    print(f"screen copy timing vectors passed -> {dst}")


if __name__ == "__main__":
    main()
