#!/usr/bin/env python3
import json, sys
from common import EVIDENCE_ROOT
from unicorn import UcError
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EDX, UC_X86_REG_ECX
from uc_cmd import GAME, handler_for, write_diff
from uc_bno import BNO

if GAME:
    import game_map
    from uc_cgact_game import GamePixels as _Pixels, G

    class Full(_Pixels):
        def __init__(self):
            super().__init__()
            self.e.p32(G["sw2"], 0)
            self.e.p32(G["cpu_sse"], 0)
            self.e.p32(G["sw1"], 1)
            self.e.p32(G["gate"], 0)

        def code(self, u, a, size, ud):
            if a == GAME_KERNEL:
                self.op_trace.append(
                    (
                        "0x402a48",
                        self.u.reg_read(UC_X86_REG_EAX),
                        self.u.reg_read(UC_X86_REG_EDX),
                        self.u.reg_read(UC_X86_REG_ECX),
                        0,
                    )
                )
            super().code(u, a, size, ud)

    GAME_KERNEL = game_map.game_function(0x402A48)
    CG_HANDLER = handler_for(0x42041C)
    W, H, BUF, FLAG = _Pixels.W, _Pixels.H, _Pixels.BUF, _Pixels.FLAG
    OP_LABELS = {
        game_map.game_function(x): f"{x:#x}"
        for x in (0x429F19, 0x430838, 0x42BA64, 0x435AC4, 0x43605C, 0x437019)
    }

    def labelled(item):
        return (OP_LABELS.get(int(item[0], 16), item[0]),) + item[1:]

    GATE = G["gate"]
    CMD_NAMES = G["cmd_names"]
else:
    from uc_cg import CG

    class Full(CG):
        def __init__(self):
            super().__init__()
            self.e.p32(0x5B34EC, 0)
            self.e.p32(0x5B34F0, 0)
            self.e.cdecl(0x403254, [])
            self.e.p32(0x5B34EC, 0)
            self.e.p32(0x59604C, 1)

        def code(self, u, a, size, ud):
            if a == 0x402A48:
                self.op_trace.append(
                    (
                        "0x402a48",
                        self.u.reg_read(UC_X86_REG_EAX),
                        self.u.reg_read(UC_X86_REG_EDX),
                        self.u.reg_read(UC_X86_REG_ECX),
                        0,
                    )
                )
            super().code(u, a, size, ud)

    W, H, BUF, FLAG = 0x70, 0x74, 0x90, 0x7E
    GATE, CMD_NAMES = 0x5966F4, 0x7E04E0
    CG_HANDLER = 0x42041C

    def labelled(item):
        return item


def state(c, n):
    s = c.state(n)
    return {
        "w": s["w"],
        "h": s["h"],
        "ptr": s["ptr"],
        "flag": s["flag7e"],
        "pixels": s["pixels"],
    }


def raw_state(c, n):
    img = c.r32(c.LAYERS[n] + 0x34)
    return {
        "w": c.r32(img + W),
        "h": c.r32(img + H),
        "ptr": hex(c.r32(img + BUF)),
        "flag": c.u.mem_read(img + FLAG, 1)[0],
    }


def ops(c):
    return [
        {
            "kernel": labelled(x)[0],
            "eax": hex(x[1]),
            "edx": hex(x[2]),
            "ecx": hex(x[3]),
            "src_buf": hex(x[4]),
        }
        for x in c.op_trace
    ]


out = {}

P4 = [(i, 10 + i, 20 + i, 200 + i) for i in range(16)]
Q4 = [(50, 60, 70, 255)] * 16

c = Full()
c.setup_layer("A", 2, 2, [(10, 20, 30, 40)] * 4)
c.setup_layer("B", 2, 2, [(1, 2, 3, 4)] * 4)
r = c.command([(0, b"A"), (1, b"B"), (59, 1)])
a, b = state(c, "A"), state(c, "B")
assert r == 0 and b["pixels"] == a["pixels"] and b["ptr"] != a["ptr"]
out["copy2_full"] = {
    "return": r,
    "A": a,
    "B": b,
    "lookups": c.lookup_names,
    "operations": ops(c),
}

c = Full()
c.setup_layer("A", 4, 4, P4)
c.setup_layer("B", 4, 4, Q4)
r = c.command([(0, b"A"), (1, b"B"), (8, 1), (9, 1), (10, 2), (11, 2), (59, 1)])
a, b = state(c, "A"), state(c, "B")
assert b["w"] == 2 and b["h"] == 2 and b["pixels"] == [P4[5], P4[6], P4[9], P4[10]]
out["copy2_cropped_resizes_target"] = {
    "return": r,
    "A": a,
    "B": b,
    "lookups": c.lookup_names,
    "operations": ops(c),
}

for reg in ((2, 2, 1, 1), (3, 3, 1, 1)):
    c = Full()
    c.setup_layer("A", 4, 4, P4)
    c.setup_layer("B", 4, 4, Q4)
    r = c.command(
        [
            (0, b"A"),
            (1, b"B"),
            (8, reg[0]),
            (9, reg[1]),
            (10, reg[2]),
            (11, reg[3]),
            (59, 1),
        ]
    )
    b = raw_state(c, "B")
    out[f"copy2_reversed_{reg[0]}_{reg[2]}"] = {
        "return": r,
        "region": reg,
        "w": b["w"],
        "h": b["h"],
        "ptr": b["ptr"],
        "operation": ops(c),
        "note": "degenerate dimensions; no guard",
    }

c = Full()
c.setup_layer("A", 2, 2, [(10, 20, 30, 40)] * 4)
c.setup_layer("B", 2, 2, [(1, 2, 3, 4)] * 4)
c.command([(0, b"A"), (1, b"B"), (59, 1)])
before = state(c, "B")
a_img = c.r32(c.LAYERS["A"] + 0x34)
a_buf = c.r32(a_img + 0x90)
c.u.mem_write(a_buf, b"\xee" * 16)
after = state(c, "B")
assert before["pixels"] == after["pixels"] and after["ptr"] != hex(a_buf)
out["copy2_survives_source_rewrite"] = {
    "before": before,
    "after_source_overwrite": after,
    "source_buffer": hex(a_buf),
    "operations": ops(c),
}

c = Full()
c.setup_layer("A", 2, 2, [(10, 20, 30, 40)] * 4)
c.setup_layer("B", 2, 2, [(1, 2, 3, 4)] * 4)
c.e.p32(CMD_NAMES, c.DATA + 0x2F000)
c.command([(0, b"A"), (1, b"B"), (59, 1)])
before = state(c, "B")
c.run_cmd(CG_HANDLER, 1, [(0, b"A\0"), (29, b"x\0")])
after = state(c, "B")
assert before["pixels"] == after["pixels"] and c.file_rebinds
out["copy2_survives_file_rebind"] = {
    "before": before,
    "after_rebind": after,
    "rebinds": [hex(x) for x in c.file_rebinds],
    "operations": ops(c),
}

c = Full()
c.setup_layer(
    "A", 2, 2, [(1, 1, 1, 255), (2, 2, 2, 255), (3, 3, 3, 255), (4, 4, 4, 255)]
)
r = c.command([(0, b"A"), (8, 1), (10, 1), (9, 1), (11, 1), (37, 1)])
s = state(c, "A")
assert (
    s["w"] == 4
    and s["h"] == 4
    and s["pixels"][5] == (1, 1, 1, 255)
    and s["pixels"][0] == (128, 128, 128, 0)
)
out["resize_expand_all_sides"] = {"return": r, "state": s, "operations": ops(c)}

c = Full()
c.setup_layer("A", 4, 4, P4)
r = c.command([(0, b"A"), (8, -1), (10, 1), (9, 0), (11, 0), (37, 1)])
s = state(c, "A")
assert (
    s["w"] == 4
    and s["h"] == 4
    and s["pixels"][0] == P4[1]
    and s["pixels"][3] == (128, 128, 128, 0)
)
out["resize_left_crop_shift"] = {"return": r, "state": s, "operations": ops(c)}

c = Full()
c.setup_layer("A", 4, 4, P4)
r = c.command([(0, b"A"), (8, 0), (10, 0), (9, -1), (11, 1), (37, 1)])
s = state(c, "A")
assert (
    s["w"] == 4
    and s["h"] == 4
    and s["pixels"][0] == P4[4]
    and s["pixels"][12] == (128, 128, 128, 0)
)
out["resize_top_crop_shift"] = {"return": r, "state": s, "operations": ops(c)}

c = Full()
c.setup_layer("A", 4, 4, P4)
r = c.command([(0, b"A"), (8, 0), (10, -1), (9, 0), (11, 1), (37, 1)])
s = state(c, "A")
assert s["w"] == 3 and s["h"] == 5 and s["pixels"][0] == P4[0]
out["resize_right_crop_bottom_expand"] = {"return": r, "state": s, "operations": ops(c)}

c = Full()
c.setup_layer("A", 4, 4, P4)
r = c.command([(0, b"A"), (8, -1), (10, 1), (9, -1), (11, 1), (37, 1)])
s = state(c, "A")
assert (
    s["w"] == 4
    and s["h"] == 4
    and s["pixels"][0] == P4[5]
    and s["pixels"][3] == (128, 128, 128, 0)
)
out["resize_diagonal_shift"] = {"return": r, "state": s, "operations": ops(c)}

c = Full()
c.setup_layer(
    "A", 2, 2, [(1, 1, 1, 255), (2, 2, 2, 255), (3, 3, 3, 255), (4, 4, 4, 255)]
)
r = c.command([(0, b"A"), (12, 4), (13, 4), (21, 1), (54, 1)])
s = state(c, "A")
assert s["w"] == 4 and s["h"] == 4 and s["ptr"] != "0x13002000"
out["size2_self"] = {
    "return": r,
    "state": s,
    "operations": ops(c),
    "lookups": c.lookup_names,
}

c = Full()
c.setup_layer(
    "A", 2, 2, [(1, 1, 1, 255), (2, 2, 2, 255), (3, 3, 3, 255), (4, 4, 4, 255)]
)
c.setup_layer("B", 2, 2, Q4[:4])
r = c.command([(0, b"A"), (1, b"B"), (12, 4), (13, 4), (21, 1), (54, 1)])
a, b = state(c, "A"), state(c, "B")
assert b["w"] == 4 and b["h"] == 4 and b["pixels"][0] == (1, 1, 1, 255)
out["size2_id_to_id2"] = {
    "return": r,
    "A": a,
    "B": b,
    "operations": ops(c),
    "lookups": c.lookup_names,
}

c = Full()
c.setup_layer("A", 4, 4, P4)
c.setup_layer("B", 4, 4, Q4)
before = hex(c.r32(c.r32(c.LAYERS["B"] + 0x34) + 0x90))
r = c.command([(0, b"A"), (1, b"B"), (12, 4), (13, 4), (21, 1), (54, 1)])
b = state(c, "B")
after = hex(c.r32(c.r32(c.LAYERS["B"] + 0x34) + 0x90))
assert before == after and b["pixels"] == P4
out["size2_id2_same_dimensions_reuse"] = {
    "return": r,
    "ptr_before": before,
    "ptr_after": after,
    "B": b,
    "operations": ops(c),
}

c = Full()
c.setup_layer("A", 4, 4, P4)
c.setup_layer("B", 4, 4, Q4)
ib = c.r32(c.LAYERS["B"] + 0x34)
c.u.mem_write(ib + 0x99, b"\x01")
before = hex(c.r32(ib + 0x90))
r = c.command([(0, b"A"), (1, b"B"), (12, 2), (13, 2), (21, 1), (54, 1)])
after = hex(c.r32(ib + 0x90))
b = state(c, "B")
assert (
    before == after
    and b["w"] == 2
    and b["h"] == 2
    and b["pixels"] == [P4[0], P4[3], P4[12], P4[15]]
)
out["size2_remalloc_reuse"] = {
    "return": r,
    "ptr_before": before,
    "ptr_after": after,
    "B": b,
    "operations": ops(c),
}

for kw, name in ((20, "size"), (23, "size4")):
    c = Full()
    c.setup_layer("A", 2, 2, [(1, 1, 1, 255)] * 4)
    c.setup_layer("B", 2, 2, Q4[:4])
    r = c.command([(0, b"A"), (1, b"B"), (12, 4), (13, 4), (kw, 4), (54, 1)])
    b = state(c, "B")
    assert b["w"] == 4 and b["h"] == 4 and b["pixels"][0] == (204, 204, 204, 204)
    out[name + "_worker_gated"] = {
        "return": r,
        "B": b,
        "operations": ops(c),
        "gate_5966f4": c.r32(GATE),
        "note": "setup returns before the kernel when 0x5966f4==0; allocation/dimensions still change",
    }

c = Full()
c.setup_layer("A", 4, 4, [(200, 100, 50, 255)] * 16)
c.setup_layer("B", 4, 4, Q4)
r = c.command([(0, b"A"), (1, b"B"), (8, 1), (9, 1), (31, 1)])
b = state(c, "B")
changed = [i for i, (x, y) in enumerate(zip(b["pixels"], Q4)) if x != y]
assert changed == [5, 6, 7, 9, 10, 11, 13, 14, 15] and b["pixels"][5] == (
    200,
    100,
    50,
    255,
)
out["merge2_region_to_edges"] = {
    "return": r,
    "changed_indices": changed,
    "region": "X/Y to target right/bottom; X2/Y2 ignored",
    "B": b,
    "operations": ops(c),
    "lookups": c.lookup_names,
}

c = Full()
c.setup_layer("A", 2, 2, [(0, 0, 0, 0)] * 4)
c.setup_layer("B", 2, 2, Q4[:4])
r = c.command([(0, b"A"), (1, b"B"), (8, 0), (9, 0), (10, 1), (11, 1), (31, 1)])
assert state(c, "B")["pixels"] == Q4[:4]
out["merge2_transparent_source"] = {
    "return": r,
    "B": state(c, "B"),
    "operations": ops(c),
}

c = Full()
c.setup_layer("A", 4, 4, [(200, 100, 50, 128)] * 16)
c.setup_layer("B", 4, 4, [(50, 60, 70, 128)] * 16)
r = c.command([(0, b"A"), (1, b"B"), (8, 0), (9, 0), (10, 0), (11, 0), (31, 1)])
p = state(c, "B")["pixels"][0]
assert p == (149, 86, 56, 192), p
out["merge2_target_alpha_prescale"] = {"return": r, "pixel": p, "operations": ops(c)}

c = Full()
c.setup_layer("A", 4, 4, [(200, 100, 50, 255)] * 16)
c.setup_layer("B", 4, 4, Q4)
r = c.command([(0, b"A"), (1, b"B"), (8, 1), (9, 1), (30, 1)])
b = state(c, "B")
changd = [i for i, (x, y) in enumerate(zip(b["pixels"], Q4)) if x != y]
assert changd == [5, 6, 7, 9, 10, 11, 13, 14, 15]
out["merge_region_to_edges"] = {
    "return": r,
    "changed_indices": changd,
    "B": b,
    "operations": ops(c),
}

c = Full()
c.setup_layer("A", 4, 4, Q4)
r = c.command([(0, b"A"), (5, 0x00020304), (8, 1), (9, 1), (10, 2), (11, 2), (52, 1)])
s = state(c, "A")
assert (
    r == 0
    and s["pixels"][5] == (4, 3, 2, 255)
    and s["pixels"][0] == Q4[0]
    and s["flag"] == 0
)
out["rectpaint_fill_rgb255"] = {"return": r, "state": s, "operations": ops(c)}

c = Full()
c.setup_layer("A", 4, 4, Q4)
r = c.command([(0, b"A"), (5, 0x00020304), (8, 2), (9, 2), (10, 1), (11, 1), (52, 1)])
s = state(c, "A")
assert s["pixels"] == Q4 and s["flag"] == 0
out["rectpaint_reversed_region"] = {"return": r, "state": s, "operations": ops(c)}

c = Full()
c.setup_layer("A", 4, 4, [(10, 20, 30, 40)] * 16)
r = c.command([(0, b"A"), (5, 0x00000080), (8, 1), (9, 1), (10, 2), (11, 2), (53, 1)])
s = state(c, "A")
assert s["pixels"][5] == (10, 20, 30, 128) and s["flag"] == 1
out["rectpaint2_alpha_only"] = {"return": r, "state": s, "operations": ops(c)}

c = Full()
c.setup_layer("A", 4, 4, [(10, 20, 30, 40)] * 16)
r = c.command([(0, b"A"), (5, 0x00020304), (8, 1), (9, 1), (10, 2), (11, 2), (54, 1)])
s = state(c, "A")
assert s["pixels"][5] == (4, 3, 2, 0) and s["flag"] == 1
out["rectpaint3_rgb_alpha0"] = {"return": r, "state": s, "operations": ops(c)}

for kw, name in ((53, "rectpaint2"), (54, "rectpaint3")):
    c = Full()
    c.setup_layer("A", 4, 4, [(10, 20, 30, 40)] * 16)
    r = c.command(
        [(0, b"A"), (5, 0x00000080), (8, 2), (9, 2), (10, 1), (11, 1), (kw, 1)]
    )
    s = state(c, "A")
    assert s["pixels"] == [(10, 20, 30, 40)] * 16 and s["flag"] == 1
    out[name + "_reversed_region"] = {"return": r, "state": s, "operations": ops(c)}

factors = {}
for setv in (63, 127, 200):
    c = Full()
    c.setup_layer("A", 2, 2, [(0, 0, 0, 255)] * 4)
    c.setup_layer("B", 2, 2, [(255, 255, 255, 255)] * 4)
    c.setup_layer("C", 2, 2, [(9, 9, 9, 255)] * 4)
    c.command([(0, b"A"), (1, b"B"), (2, b"C"), (5, setv), (32, 1)])
    factors[setv] = state(c, "C")["pixels"][0][0]
assert factors == {63: 63, 127: 128, 200: 200}, factors
out["transition_factor_branches"] = {
    "set_to_output": factors,
    "note": "63 uses pmulhw, 127 selects f=128 pavgb, 200 uses the 256-f weight",
}

c = Full()
c.setup_layer("A", 2, 2, [(0, 0, 255, 255)] * 4)
c.setup_layer("B", 2, 2, [(255, 0, 0, 255)] * 4)
c.setup_layer("C", 2, 2, [(9, 9, 9, 255)] * 4)
r = c.command([(0, b"A"), (1, b"B"), (2, b"C"), (5, 127), (32, 1)])
assert (
    r == 0
    and state(c, "C")["pixels"][0] == (128, 0, 128, 255)
    and state(c, "A")["pixels"][0] == (0, 0, 255, 255)
    and state(c, "B")["pixels"][0] == (255, 0, 0, 255)
)
out["transition_id_id2_target"] = {
    "return": r,
    "A": state(c, "A"),
    "B": state(c, "B"),
    "target": state(c, "C"),
    "lookups": c.lookup_names,
    "operations": ops(c),
    "note": "SET=127 gives f=128, pavgb path -> 128/0/128",
}

c = Full()
c.setup_layer("A", 2, 2, [(0, 0, 255, 255)] * 4)
c.setup_layer("B", 2, 2, [(255, 0, 0, 255)] * 4)
try:
    c.command([(0, b"A"), (1, b"B"), (2, b"C"), (5, 127), (32, 1)])
    fault = None
except UcError as e:
    fault = str(e)
assert (
    fault is not None
    and state(c, "A")["pixels"] == [(0, 0, 255, 255)] * 4
    and state(c, "B")["pixels"] == [(255, 0, 0, 255)] * 4
)
out["transition_missing_target_faults"] = {
    "fault": fault,
    "lookups": c.lookup_names,
    "note": "ID3 target must already exist; the handler dereferences the null layer",
}

P9 = [
    (1, 11, 21, 31),
    (2, 12, 22, 32),
    (3, 13, 23, 33),
    (4, 14, 24, 34),
    (5, 15, 25, 35),
    (6, 16, 26, 36),
    (7, 17, 27, 37),
    (8, 18, 28, 38),
    (9, 19, 29, 39),
]
c = Full()
c.setup_layer("A", 3, 3, P9)
r = c.command([(0, b"A"), (5, 90), (25, 1)])
assert [p[0] for p in state(c, "A")["pixels"]] == [3, 6, 0, 2, 5, 0, 1, 4, 0]
out["rotation_90"] = {"return": r, "state": state(c, "A"), "operations": ops(c)}

c = Full()
c.setup_layer("A", 2, 2, [(10, 100, 250, 7)] * 4)
r = c.command([(0, b"A"), (5, 0x00808080), (28, 1)])
s = state(c, "A")
assert s["pixels"][0] == (10, 100, 250, 7) and s["ptr"] != "0x13002000"
out["meido_neutral"] = {"return": r, "state": s, "operations": ops(c)}

c = Full()
c.setup_layer("A", 2, 2, [(10, 100, 250, 7)] * 4)
r = c.command([(0, b"A"), (5, 32), (27, 1)])
s = state(c, "A")
assert s["pixels"][0] == (92, 115, 152, 7)
out["saido_32"] = {"return": r, "state": s, "operations": ops(c)}

c = Full()
c.setup_layer("A", 2, 2, [(10, 100, 250, 7)] * 4)
r = c.command([(0, b"A"), (5, 200), (38, 1)])
s = state(c, "A")
assert s["pixels"][0] == (82, 172, 255, 7)
out["akarusa_200"] = {"return": r, "state": s, "operations": ops(c)}

c = Full()
c.setup_layer("A", 2, 2, [(10, 100, 250, 7)] * 4)
r = c.command([(0, b"A"), (51, 1)])
s = state(c, "A")
assert s["pixels"][0] == (245, 155, 5, 7)
out["reverse"] = {"return": r, "state": s, "operations": ops(c)}

c = Full()
c.setup_layer("A", 2, 2, [(1, 1, 1, 255)] * 4)
c.setup_layer("B", 2, 2, [(9, 9, 9, 9)] * 4)
r = c.command([(0, b"A"), (1, b"B"), (12, 4), (13, 4), (20, 4), (31, 1), (59, 1)])
o = ops(c)
assert [x["kernel"] for x in o] == ["0x430838"]
out["priority_size_over_merge_copy"] = {
    "return": r,
    "operations": o,
    "lookups": c.lookup_names,
}

b = BNO()
r, s, n, blit = b.run()
changed = sum(p != ((10, 20, 30, 40)) for p in s["pixels"])
out["text_bno_default"] = {
    "return": r,
    "ink": s["pixels"][0],
    "background": s["pixels"][1],
    "changed": changed,
    "raster_calls": n,
    "blit_calls": len(blit),
}

b = BNO()
b.setup_layer("A", 24, 8, [(10, 20, 30, 40)] * 192)
b.raster = 0
b.blit = []
r = b.command([(0, b"A"), (7, b"AB"), (8, 0), (9, 0), (56, 1), (57, 1)])
s = b.state("A")
changed = [i for i, p in enumerate(s["pixels"]) if p != (10, 20, 30, 40)]
assert (
    len(changed) == 128
    and all(i % 24 < 16 for i in changed)
    and s["pixels"][0] == (3, 2, 1, 255)
    and s["pixels"][8] == (3, 2, 1, 255)
    and s["pixels"][16] == (10, 20, 30, 40)
)
out["text_two_glyphs"] = {
    "return": r,
    "changed_count": len(changed),
    "ink_at_0": s["pixels"][0],
    "ink_at_8": s["pixels"][8],
    "unchanged_at_16": s["pixels"][16],
    "raster_calls": b.raster,
    "blit_calls": len(b.blit),
}

b = BNO()
b.setup_layer("A", 8, 8, [(10, 20, 30, 40)] * 64)
b.setup_layer("B", 8, 8, [(10, 20, 30, 40)] * 64)
b.raster = 0
b.blit = []
r = b.command([(0, b"B"), (7, b"A"), (8, 0), (9, 0), (56, 1), (57, 1)])
assert (
    r == 0
    and b.state("A")["pixels"] == [(10, 20, 30, 40)] * 64
    and b.state("B")["pixels"][0] == (3, 2, 1, 255)
)
out["text_id_switch_layer"] = {
    "return": r,
    "A_changed": False,
    "B_first": b.state("B")["pixels"][0],
    "raster_calls": b.raster,
    "blit_calls": len(b.blit),
    "note": "TEXT selects the ID layer; other layers keep their pixels",
}

b = BNO()
b.setup_layer("A", 16, 8, [(10, 20, 30, 40)] * 128)
b.raster = 0
b.blit = []
r = b.command([(0, b"A"), (7, b"A"), (8, 0), (9, 0), (56, 1), (57, 1), (5, 1)])
s = b.state("A")
changed = [i for i, p in enumerate(s["pixels"]) if p != (10, 20, 30, 40)]
assert (
    r == 0
    and s["pixels"][0] == (3, 2, 1, 255)
    and s["pixels"][8] == (0, 0, 0, 255)
    and len(changed) == 72
    and b.raster == 1
    and len(b.blit) == 9
), (r, s["pixels"][:9], len(changed), b.raster, len(b.blit))
out["text_after_image"] = {
    "return": r,
    "set": 1,
    "ink": s["pixels"][0],
    "outline_at_8": s["pixels"][8],
    "changed_count": len(changed),
    "raster_calls": b.raster,
    "blit_calls": len(b.blit),
}

b = BNO()
b.setup_layer("A", 8, 8, [(10, 20, 30, 40)] * 64)
b.raster = 0
b.blit = []
r = b.command([(0, b"A"), (7, b"A"), (8, 8), (9, 0), (56, 1), (57, 1)])
assert b.state("A")["pixels"] == [(10, 20, 30, 40)] * 64 and b.raster == 1
out["text_out_of_bounds_rejected"] = {
    "return": r,
    "pixels_unchanged": True,
    "raster_calls": b.raster,
    "blit_calls": len(b.blit),
}

with (EVIDENCE_ROOT / f'cgact_matrix_vectors{"_game" if GAME else ""}.json').open(
    "w"
) as f:
    json.dump(out, f, indent=2)
print(json.dumps(out, indent=2))
if GAME:
    write_diff(
        "cgact_matrix_vectors",
        out,
        {
            "cg_handler": CG_HANDLER,
            "size": game_map.game_function(0x430838),
            "kernel": GAME_KERNEL,
        },
    )
print(f"CGACT matrix vectors: {len(out)}/{len(out)} passed")
