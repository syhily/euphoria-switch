#!/usr/bin/env python3
"""E/A sequences on the real CG / CGACT / CGINFO / CGEND handlers and the frame flush
(RE-EUPHORIA.md §7): CGINFO reads the live E/A while a normal CGACT leaves the pending values
alone; relative `A+=30` is based on the live alpha; a group CGACT flushes before the operation;
COPY keeps the target's pending E and takes the source's live alpha; FILE rebind and resize keep
the pending values; the CG `A` operator matrix; CGEND's release path; `A`/`Z` on a missing layer.

`--game` runs the same scenarios on game/euphoriaHD.exe: the CGINFO handler (only the dispatcher
reaches it) is derived as the function after the mapped release function's `ret`, the CGEND
handler as an instruction of the mapped CG sub-dispatcher, the CGINFO value-read site as an
instruction of its mapped function (`game_map.instruction` / `following_function`); every
global and slot is an operand pair. Output `ea_sequence_vectors{_game}.json` and
`ea_sequence_vectors_game_diff.json`.
"""

import json, struct, sys
from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EDX, UC_X86_REG_ESP

GAME = "--game" in sys.argv
if GAME:
    import game_map
    from uc_cgact_game import GamePixels as CG, G

    CG_HANDLER, CGEND, CGINFO, INIT = (
        game_map.game_function(0x42041C),
        game_map.instruction(0x437400),
        game_map.following_function(0x4374F8)[1],
        G["init"],
    )
    INFO_READ = game_map.instruction(0x44D3C8)
    SSE_SLOT, SSE_SLOT2 = game_map.displacement(
        0x437374, 0x5B34EC
    ), game_map.displacement(0x437374, 0x5B34F0)
    PC, CMD_NAMES, REC_STRS, ARG_INT, ARG_STR = (
        G["pc"],
        G["cmd_names"],
        G["rec_strs"],
        G["arg_int"],
        G["arg_str"],
    )
else:
    from uc_cg import CG

    CG_HANDLER, CGEND, CGINFO, INIT = 0x42041C, 0x437400, 0x437600, 0x403254
    INFO_READ = 0x44D3C8
    SSE_SLOT, SSE_SLOT2 = 0x5B34EC, 0x5B34F0
    PC, CMD_NAMES, REC_STRS, ARG_INT, ARG_STR = (
        0x7E04D8,
        0x7E04E0,
        0x7E04A4,
        0x660280,
        0x660B00,
    )
SUFFIX = "_game" if GAME else ""


class Full(CG):
    def __init__(self):
        super().__init__()
        self.e.p32(SSE_SLOT, 0)
        self.e.p32(SSE_SLOT2, 0)
        self.e.cdecl(INIT, [])


class Info(Full):
    def __init__(self):
        super().__init__()
        self.info_calls = []

    def code(self, u, a, s, d):
        if a == INFO_READ:
            esp = u.reg_read(UC_X86_REG_ESP)
            self.info_calls.append(
                {
                    "slot": u.reg_read(UC_X86_REG_EAX),
                    "index": u.reg_read(UC_X86_REG_EDX),
                    "value": self.r32(esp + 0xC) | (self.r32(esp + 0x10) << 32),
                    "value_signed": struct.unpack(
                        "<q",
                        struct.pack("<II", self.r32(esp + 0xC), self.r32(esp + 0x10)),
                    )[0],
                }
            )
            self.ret(0)
            return
        super().code(u, a, s, d)

    def info_raw(self, name, kw):
        recs = bytearray()
        expr = bytearray()
        args = [
            (0, name.encode() + b"\0", 1),
            (kw, b"\x4c\x08\x00" + struct.pack("<q", 0), 0),
            (20, b"\x48\x03\x00\x40\x05\x00", 1),
        ]
        for k, raw, typ in args:
            off = len(expr)
            expr += raw
            recs += struct.pack("<BBHII", k, 0, typ, len(raw), off)
        self.u.mem_write(self.DATA + 0x100, b"\0" * 0x100)
        for k, raw, typ in args:
            self.u.mem_write(self.DATA + 0x100 + k, bytes([1]))
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.DATA + 0x500 + 4 * 4, self.DATA + 0x100)
        self.e.p32(self.DATA + 0x600 + 4 * 4, self.DATA + 0x200)
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801C, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000, b"\x03")
        self.e.p32(self.DATA + 0x4000, self.DATA + 0x2000)
        self.e.p32(self.CTX + 0x8010, 0)
        self.e.p32(PC, 0)
        self.u.mem_write(ARG_INT, b"\0" * 0x1000)
        self.u.mem_write(ARG_STR, b"\0" * 0x400)
        self.lookup_names = []
        self.info_calls = []
        self.e.cdecl(CGINFO, [])
        return {
            "return": self.e.uc.reg_read(UC_X86_REG_EAX),
            "hits": list(self.info_calls),
        }

    def info(self, name, kw):
        r = self.info_raw(name, kw)
        assert len(r["hits"]) == 1, r
        return r["hits"][0]["value_signed"]


out = {}


def snap(c, n):
    return c.ea(n)


c = Info()
c.setup_layer("A", 2, 2, [(1, 2, 3, 4)] * 4)
c.set_ea("A", e=1, a=256)
c.run_cmd(CG_HANDLER, 1, [(0, b"A\0"), (2, 128), (1, 0)])
pending = c.ea("A")
assert (
    pending["pending_a"] == 128
    and pending["pending_e"] == 0
    and pending["pending_a_flag"] == 1
    and pending["pending_e_flag"] == 1
)
assert c.info("A", 2) == 1 and c.info("A", 3) == 256
c.command([(0, b"A"), (5, 0x00008080), (54, 1)])
assert c.ea("A")["live_e"] == 1 and c.info("A", 2) == 1 and c.info("A", 3) == 256
before_flush = {"live_e": c.info("A", 2), "live_a": c.info("A", 3), "ea": c.ea("A")}
c.flush(c.LAYERS["A"])
after_flush = {"live_e": c.info("A", 2), "live_a": c.info("A", 3), "ea": c.ea("A")}
assert (
    after_flush["live_e"] == 0
    and after_flush["live_a"] == 128
    and after_flush["ea"]["pending_e_flag"] == 0
    and after_flush["ea"]["pending_a_flag"] == 0
)
out["cg_cginfo_cgact_flush"] = {
    "pending": pending,
    "before_flush": before_flush,
    "after_flush": after_flush,
    "flush_order": c.flush_order,
}

c = Info()
c.setup_layer("A", 2, 2, [(1, 2, 3, 4)] * 4)
c.set_ea("A", e=1, a=200)
for _ in range(2):
    c.run_cmd(CG_HANDLER, 1, [(0, b"A\0"), (2, 30, 0, 0x100)])
rel = c.ea("A")
before = c.info("A", 3)
assert rel["pending_a"] == 230 and rel["live_a"] == 200 and before == 200
c.flush(c.LAYERS["A"])
out["relative_alpha_uses_live"] = {
    "after_two_writes": rel,
    "cginfo_before_flush": before,
    "after_flush": c.ea("A"),
}


def tree(c):
    root = c.DATA + 0x2E100
    c.e.p32(root, c.LAYERS["A"])
    c.e.p32(REC_STRS, root)
    c.e.p32(c.LAYERS["A"] + 0, c.LAYERS["B"])
    c.u.mem_write(c.LAYERS["A"] + 0x30, b"\x01")
    c.e.p32(c.LAYERS["B"] + 0xC, c.LAYERS["C"])
    c.u.mem_write(c.LAYERS["B"] + 0x30, b"\0")
    c.e.p32(c.LAYERS["A"] + 0xC, 0)
    c.u.mem_write(c.LAYERS["C"] + 0x30, b"\0")
    c.e.p32(c.LAYERS["C"] + 0xC, 0)
    return root


c = Info()
for n in ("A", "B", "C"):
    c.setup_layer(n, 2, 2, [(1, 2, 3, 4)] * 4)
c.set_ea("A", e=1, a=200, pe=0, pef=1, pa=64, paf=1)
c.set_ea("B", e=1, a=200, pe=0, pef=1, pa=64, paf=1)
c.set_ea("C", e=1, a=200, pe=0, pef=1, pa=32, paf=1)
tree(c)
c.e.p32(CMD_NAMES, c.DATA + 0x2F000)
c.command([(0, b"A/"), (54, 1)])
grp = {
    "flush_order": c.flush_order,
    "A": c.ea("A"),
    "B": c.ea("B"),
    "C": c.ea("C"),
    "info_B": [c.info("B", 2), c.info("B", 3)],
    "info_C": [c.info("C", 2), c.info("C", 3)],
}
assert (
    grp["flush_order"][:3] == ["A", "B", "C"]
    and grp["B"]["live_e"] == 0
    and grp["C"]["live_e"] == 0
)
assert grp["info_B"] == [0, 64] and grp["info_C"] == [0, 32]
out["group_cgact_flushes_before_operation"] = grp

c = Info()
c.setup_layer("A", 2, 2, [(1, 2, 3, 4)] * 4)
c.setup_layer("B", 2, 2, [(9, 9, 9, 9)] * 4)
for i, n in enumerate(("A", "B")):
    img = c.r32(c.LAYERS[n] + 0x34)
    for off in (0x4C, 0x1F8):
        buf = c.DATA + 0xB000 + i * 0x100 + (off & 0xFF)
        c.u.mem_write(buf, b"\0")
        c.e.p32(img + off, buf)
c.set_ea("A", e=1, a=200)
c.set_ea("B", e=1, a=256, pe=0, pef=1, pa=0, paf=0)
c.command([(0, b"A"), (1, b"B"), (58, 1)])
cp = {
    "A": c.ea("A"),
    "B": c.ea("B"),
    "info_B": [c.info("B", 2), c.info("B", 3)],
    "A_pixels": c.state("A")["pixels"],
    "B_pixels": c.state("B")["pixels"],
}
assert (
    cp["B"]["pending_e"] == 0
    and cp["B"]["pending_e_flag"] == 1
    and cp["info_B"][1] == 200
    and cp["B_pixels"] == cp["A_pixels"]
)
out["copy_keeps_target_pending_e"] = cp

c = Info()
c.setup_layer("A", 2, 2, [(1, 2, 3, 4)] * 4)
c.set_ea("A", e=1, a=200)
c.run_cmd(CG_HANDLER, 1, [(0, b"A\0"), (2, 128)])
old = c.state("A")
c.e.p32(CMD_NAMES, c.DATA + 0x2F000)
c.run_cmd(CG_HANDLER, 1, [(0, b"A\0"), (29, b"x\0")])
after = c.state("A")
assert (
    after["pixels"] == [(0x21,) * 4] * 4
    and c.ea("A")["pending_a"] == 128
    and c.info("A", 3) == 200
)
out["file_rebind_keeps_pending"] = {
    "old_pixels": old["pixels"],
    "new_pixels": after["pixels"],
    "pending": c.ea("A"),
    "live_a": c.info("A", 3),
}

c = Info()
c.setup_layer("A", 2, 2, [(1, 2, 3, 4)] * 4)
c.set_ea("A", e=1, a=200)
c.run_cmd(CG_HANDLER, 1, [(0, b"A\0"), (2, 128)])
c.command([(0, b"A"), (8, 1), (10, 1), (9, 1), (11, 1), (37, 1)])
assert (
    c.state("A")["w"] == 4 and c.ea("A")["pending_a"] == 128 and c.info("A", 3) == 200
)
out["resize_keeps_pending"] = {
    "size": [c.state("A")["w"], c.state("A")["h"]],
    "pending": c.ea("A"),
    "live_a": c.info("A", 3),
}

ops = []
for op in (0, 1, 2, 3, 4):
    c = Info()
    c.setup_layer("A", 2, 2, [(1, 2, 3, 4)] * 4)
    c.set_ea("A", e=1, a=200)
    c.run_cmd(CG_HANDLER, 1, [(0, b"A\0"), (2, 30, 0, op << 8)])
    ops.append(
        {
            "operator": op,
            "pending_a": c.ea("A")["pending_a"],
            "flag": c.ea("A")["pending_a_flag"],
        }
    )
assert [x["pending_a"] for x in ops] == [30, 230, 170, 256, 6] and all(
    x["flag"] == 1 for x in ops
)
out["cg_alpha_operator_matrix"] = {
    "live_a": 200,
    "rhs": 30,
    "operators": ops,
    "note": "operator is record byte 3; op3 clamps to 256",
}

c = Info()
c.setup_layer("A", 2, 2, [(1, 2, 3, 4)] * 4)
img = c.r32(c.LAYERS["A"] + 0x34)
c.e.p32(img + 0x50, 1)
r = c.run_cmd(CGEND, 3, [(0, b"A\0")])
rel = [(hex(a), hex(b)) for a, b in c.releases]
assert (
    r == 0
    and c.lookup_names == ["A"]
    and rel == [(hex(c.LAYERS["A"]), hex(img))]
    and c.u.mem_read(img + 0x50, 8) == b"\0" * 8
)
out["cgend_id_release_path"] = {
    "return": r,
    "lookups": c.lookup_names,
    "releases": rel,
    "refcount_after": 0,
    "note": "real ID decode and release entry; the free path inside 0x4374f8 is stubbed",
}

c = Info()
c.e.p32(REC_STRS, 0)
c.e.p32(CMD_NAMES, c.DATA + 0x2F000)
missing = []
for args in (
    [(0, b"X\0"), (2, 0)],
    [(0, b"X\0"), (2, 0), (5, 1)],
    [(0, b"X\0"), (5, 1)],
):
    c.file_rebinds = []
    c.lookup_names = []
    r = c.run_cmd(CG_HANDLER, 1, args)
    missing.append(
        {
            "args": [a[0] for a in args],
            "return": r,
            "lookups": c.lookup_names,
            "loads": len(c.file_rebinds),
        }
    )
assert all(
    m["return"] == 0 and m["loads"] == 0 and m["lookups"] == ["X"] for m in missing
)
out["cg_missing_layer_no_creation"] = {
    "cases": missing,
    "note": "A and Z do not create a node without FILE/RID; no loader call",
}

with open(EVIDENCE_ROOT / f"ea_sequence_vectors{SUFFIX}.json", "w") as f:
    json.dump(out, f, indent=2)
print(json.dumps(out, indent=2))
print(f"EA sequence vectors{SUFFIX}: {len(out)}/{len(out)} passed")
if GAME:
    sdk = json.loads((EVIDENCE_ROOT / "ea_sequence_vectors.json").read_text())
    report = {
        k: {"identical": sdk[k] == json.loads(json.dumps(v))} for k, v in out.items()
    }
    report["identical_cases"] = sum(1 for r in report.values() if r["identical"])
    report["twins"] = {
        "cg_handler": hex(CG_HANDLER),
        "cgend": hex(CGEND),
        "cginfo": hex(CGINFO),
        "info_read": hex(INFO_READ),
        "sse_slots": [hex(SSE_SLOT), hex(SSE_SLOT2)],
    }
    (EVIDENCE_ROOT / "ea_sequence_vectors_game_diff.json").write_text(
        json.dumps(report, indent=1) + "\n"
    )
    print(
        f"EA sequence vectors game vs sdk: {report['identical_cases']}/{len(report)-2} identical"
    )
