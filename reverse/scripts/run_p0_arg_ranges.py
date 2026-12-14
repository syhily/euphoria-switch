#!/usr/bin/env python3
"""P0 Unicorn vectors for the argument decoder's keyword range validation (0x41ff31) and
float-typed integer keywords (truncation toward zero).

Every keyword of every command carries a range *kind* byte in `ysc.ybn` (the port's `ParamDecl.kind`).
`0x41ff31` evaluates each integer keyword through `*(0x7e0630 + type*4)` and, before the handler runs,
checks the int64 result against the kind:

  kind 1..2   : value >= min[kind] (0 / 1; no upper bound)   -> error 0x18a92  (tables 0x5965a0 / 0x596600)
  kind 3..24  : min[kind] <= value <= max[kind]               -> error 0x18a88
  kind 25     : value + 1 <= 0x1000000                        -> error 0x18a9c
  kind 26     : value <= 0xFFFFFF                             -> error 0x18aa6
  kind 27     : value <= main window client width - 1         -> error 0x18a88
  kind 28     : value <= main window client height - 1        -> error 0x18a88

Runtime ranges (tables read after the real startup init): 1: >=0, 2: >=1, 3: 0..1, 4: 0..2, 5: 0..3, 6: 1..3,
7: 0..4, 8: 0..8, 9: 1..8, 10: 0..15, 11: 0..18, 12: 0..256, 13: 1..256, 14: 0..512, 15: 0..1024, 16: 1..1024,
17: 128..1024, 18: 0..2048, 19: 1..2048, 20: 0..8192, 21: 1..8192, 22: 16..8192, 23: 128..8192.

An error makes the decoder return -1 (the command is skipped); the handler never runs.

Suite status: the CG, WAIT and VARACT cases below were confirmed under Unicorn before the SDK
workspace (`/tmp/yure`) was lost; the DIALOG / SOUND / FPS / FONT / LOAD kinds are [S] only until
`yu-ris.exe` (SHA-256 828bdccc...) is restored and this file is re-run end to end.
"""
import json
import struct

from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP

from common import EVIDENCE_ROOT
from uc_cmd import CmdHarness
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP
from uc_cg import CG

CG_KINDS = {1: 3, 2: 12, 5: 2, 6: 20, 7: 20, 8: 21, 9: 21, 10: 10, 11: 3, 12: 3, 13: 3, 23: 12, 24: 25, 25: 5, 27: 12, 28: 3, 33: 12, 35: 12, 36: 11, 37: 3}
WAIT_KINDS = {0: 1, 1: 1}
VARACT_KINDS = {4: 2, 5: 2, 13: 2, 14: 1, 15: 1}


class CgRangeHarness(CG):
    def __init__(self):
        super().__init__()
        self.errors = []
        self.e.p32(0x5B34EC, 0)
        self.e.p32(0x5B34F0, 0)
        self.e.cdecl(0x403254, [])
        # Real startup evaluator table (decomp.c:35687-35697); the CGACT base only installs 0x41d890.
        for off, fn in (
            (0x7E0630, 0x41D890), (0x7E0634, 0x41D890), (0x7E0638, 0x41D8C0), (0x7E063C, 0x41D890),
            (0x7E0640, 0x41D8C0), (0x7E0644, 0x41D914), (0x7E0648, 0x41D914), (0x7E064C, 0x41D940),
            (0x7E0650, 0x41D914), (0x7E0654, 0x41D940), (0x7E0658, 0x41D940), (0x7E065C, 0x41D940),
            (0x7E0660, 0x41D940), (0x7E0664, 0x41D940),
        ):
            self.e.p32(off, fn)
        self.setup_layer("A", 4, 4, [(1, 2, 3, 4)] * 16)
        self.set_ea("A", e=1, a=256)
        root = self.DATA + 0x2E100
        self.e.p32(root, self.LAYERS["A"])
        self.e.p32(0x7E04A4, root)
        # Error reporting (0x45cb10 callers) dereferences the command/keyword name tables.
        cmd_names = self.DATA + 0x26000
        kw_names = self.DATA + 0x26400
        dummy_s = self.DATA + 0x26800
        self.u.mem_write(cmd_names, b"\0" * 0x400)
        self.u.mem_write(kw_names, b"\0" * 0x400)
        self.u.mem_write(dummy_s, b"CG\x00")
        for i in range(128):
            self.e.p32(cmd_names + i * 4, dummy_s)
            self.e.p32(kw_names + i * 4, cmd_names)
        self.e.p32(0x7E04E0, cmd_names)
        self.e.p32(0x7E04E4, kw_names)
        self.u.mem_write(self.DATA + 0x200, b"\0" * 0x100)
        for kw, kind in CG_KINDS.items():
            self.u.mem_write(self.DATA + 0x200 + kw, bytes([kind]))
        self.e.p32(self.DATA + 0x600 + 1 * 4, self.DATA + 0x200)
        self.img = self.r32(self.LAYERS["A"] + 0x34)

    def run_cmd(self, addr, cmd, args):
        # Same record layout as uc_cg.run_cmd, but the keyword *type* table follows the real YSCD
        # definition: only `ID` (kw 0) is a string keyword; explicit 4-tuples carry a type byte.
        recs = bytearray()
        expr = bytearray()
        for a in args:
            kw, v = a[0], a[1]
            op = a[2] if len(a) > 3 else 0
            off = len(expr)
            if len(a) > 3 and a[3] is not None:
                typ = a[3]
                raw = v if isinstance(v, bytes) else b"\x4c\x08\x00" + struct.pack("<q", v)
            elif isinstance(v, bytes):
                typ = 1
                raw = v + b"\0"
            else:
                typ = 0
                raw = b"\x4c\x08\x00" + struct.pack("<q", v)
            expr += raw
            recs += struct.pack("<BBHII", kw, op, typ, len(raw), off)
        self.u.mem_write(self.DATA + 0x100, b"\0" * 0x100)
        self.u.mem_write(self.DATA + 0x100, b"\x01")  # kw 0 = ID is a string keyword
        self.e.p32(self.DATA + 0x500 + cmd * 4, self.DATA + 0x100)
        self.e.p32(self.DATA + 0x600 + cmd * 4, self.DATA + 0x200)
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801c, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000, bytes([len(args)]))
        self.e.p32(self.DATA + 0x4000, self.DATA + 0x2000)
        self.e.p32(self.CTX + 0x8010, 0)
        self.e.p32(0x7E04D8, 0)
        self.u.mem_write(0x660280, b"\0" * 0x1000)
        self.u.mem_write(0x660B00, b"\0" * 0x400)
        self.lookup_names = []
        self.calls = []
        self.next_alloc = 0x14000000
        self.e.cdecl(addr, [])
        return self.u.reg_read(UC_X86_REG_EAX)

    def code(self, u, a, s, d):
        if a == 0x429Ecc:
            # CG[Z=...] unlink + tail reinsertion needs a real sibling list (§8.2); only the
            # decoder's range check is under test here.
            self.ret(0)
            return
        if a == 0x45CB10:
            esp = u.reg_read(UC_X86_REG_ESP)
            self.errors.append(self.r32(esp + 4))
            self.ret(0)
            return
        super().code(u, a, s, d)

    def fields(self):
        img = self.img
        i32 = lambda off: struct.unpack("<i", self.u.mem_read(img + off, 4))[0]
        u16 = lambda off: struct.unpack("<H", self.u.mem_read(img + off, 2))[0]
        return {"x": i32(0x60), "y": i32(0x68), "pendA": u16(0x84)}

    def cg(self, kw, raw, typ, op=0):
        self.errors = []
        ret = self.run_cmd(0x42041C, 1, [(0, b"A\0"), (kw, raw, op, typ)])
        return {"ret": ret, **self.fields(), "errors": [hex(e) for e in self.errors]}


def flt(v):
    return b"\x46\x08\x00" + struct.pack("<d", v)


def i64(v):
    return b"\x4c\x08\x00" + struct.pack("<q", v)


def case_cg():
    c = CgRangeHarness()
    out = {"float_args": {}, "range": {}}
    for kw, name, val in (
        (3, "X", 28.7), (3, "X", -28.7), (3, "X", 0.999), (3, "X", -0.999), (3, "X", 2.5e9), (3, "X", -2.5e9),
        (4, "Y", 7.5), (2, "A", 100.6), (2, "A", 256.9), (2, "A", 256.0), (5, "Z", 10.5),
    ):
        r = c.cg(kw, flt(val), 2)
        out["float_args"][f"{name}={val}"] = r
    assert out["float_args"]["X=28.7"]["x"] == 28
    assert out["float_args"]["X=-28.7"]["x"] == -28
    assert out["float_args"]["X=0.999"]["x"] == 0
    assert out["float_args"]["X=-0.999"]["x"] == 0
    assert out["float_args"]["Y=7.5"]["y"] == 7
    assert out["float_args"]["A=100.6"]["pendA"] == 100 and not out["float_args"]["A=100.6"]["errors"]
    assert out["float_args"]["A=256.9"]["pendA"] == 256 and not out["float_args"]["A=256.9"]["errors"]
    assert out["float_args"]["Z=10.5"]["errors"] == [] and out["float_args"]["Z=10.5"]["ret"] == 0
    for kw, name, val, err in (
        (2, "A", 256, None), (2, "A", 0, None), (2, "A", 257, 0x18A88), (2, "A", -1, 0x18A88), (2, "A", 300, 0x18A88),
        (5, "Z", 1, None), (5, "Z", 0, 0x18A92), (5, "Z", -5, 0x18A92), (5, "Z", 10000000, None),
        (36, "MODE", 18, None), (36, "MODE", 19, 0x18A88), (36, "MODE", -1, 0x18A88),
        (1, "E", 0, None), (1, "E", 1, None), (1, "E", 2, 0x18A88), (1, "E", -1, 0x18A88),
        (6, "SX", 8193, 0x18A88),
        (3, "X", 9999, None), (3, "X", -500, None), (4, "Y", -500, None),
    ):
        r = c.cg(kw, i64(val), 0)
        out["range"][f"{name}={val}"] = r
        want = [] if err is None else [hex(err)]
        assert r["errors"] == want, (name, val, r)
        if err is None:
            assert r["ret"] == 0
        else:
            assert r["ret"] == 0xFFFFFFFF, (name, val, r)
    # SX=8192 passes the decoder (kind 20: 0..8192) and then reaches the handler, which rejects SX on a
    # normal (non layer-set) image with its own 0x18794: the two layers are independent.
    r = c.cg(6, i64(8192), 0)
    assert r["errors"] == ["0x18794"], r
    out["range"]["SX=8192 (decoder accepts, handler rejects 0x18794)"] = r
    # An out-of-range argument skips the whole command: a valid X in the same command is not applied.
    r = c.cg(3, i64(77), 0)
    assert r["x"] == 77
    c.errors = []
    ret = c.run_cmd(0x42041C, 1, [(0, b"A\0"), (3, 77 + 1), (2, 999)])
    skipped = {"ret": ret, **c.fields(), "errors": [hex(e) for e in c.errors]}
    assert skipped["x"] == 77 and skipped["errors"] == ["0x18a88"] and skipped["pendA"] == 0, skipped
    out["range"]["X=78,A=999 (whole command skipped)"] = skipped
    return out


def install_kinds(h, cmd_id, kinds):
    h.u.mem_write(h.DATA + 0x200, b"\0" * 0x100)
    for kw, kind in kinds.items():
        h.u.mem_write(h.DATA + 0x200 + kw, bytes([kind]))


def case_commands():
    out = {}
    # WAIT (cmd 86, 0x44e460): FRAME kind 1 (>= 0, no upper bound)
    for val in (0, 3, 2147483647, -1):
        h = CmdHarness()
        install_kinds(h, 86, WAIT_KINDS)
        r = h.run_handler(0x44E460, 86, [(0, h.pkt_int(val))])
        out[f"WAIT FRAME={val}"] = {"ret": r, "errors": [hex(e[1]) for e in h.errors]}
    assert out["WAIT FRAME=-1"] == {"ret": 0xFFFFFFFF, "errors": ["0x18a92"]}
    assert out["WAIT FRAME=2147483647"]["errors"] == []
    assert out["WAIT FRAME=3"]["ret"] == 0xFFFFFFFF and out["WAIT FRAME=3"]["errors"] == []

    # VARACT (SDK cmd 84, 0x44c094): PUSH/POP kind 1 (>= 0), POS/LENGTH/DIMSIZE kind 2 (>= 1)
    for kw, name, val in ((14, "PUSH", 0), (14, "PUSH", -1), (15, "POP", 0), (15, "POP", -1), (4, "POS", 1), (4, "POS", 0), (13, "DIMSIZE", 0)):
        h = CmdHarness()
        install_kinds(h, 84, VARACT_KINDS)
        h.decl_var(1300, 1, dims=(4,), init=[0, 0, 0, 0])
        h.decl_var(1301, 3, dims=(2,), init=[b"abcd", b"efgh"])
        args = [(0, h.pkt_var(1301 if kw in (4, 5) else 1300))]
        if kw in (4, 5):
            args.append((3, h.pkt_int(1)))
        args.append((kw, h.pkt_int(val)))
        r = h.run_handler(0x44C094, 84, args)
        out[f"VARACT {name}={val}"] = {"ret": r, "errors": [hex(e[1]) for e in h.errors]}
    for k in ("PUSH=-1", "POP=-1", "POS=0", "DIMSIZE=0"):
        assert out[f"VARACT {k}"]["errors"] == ["0x18a92"], (k, out[f"VARACT {k}"])
    assert out["VARACT PUSH=0"]["errors"] == [] and out["VARACT POS=1"]["errors"] == []

    return out


def main():
    out = {
        "cg": case_cg(),
        "commands": case_commands(),
    }
    dst = EVIDENCE_ROOT / "p0_arg_range_vectors.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    print(f"p0 arg range vectors: 2/2 suites passed -> {dst}")


if __name__ == "__main__":
    main()
