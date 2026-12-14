#!/usr/bin/env python3
"""P0.2 Unicorn vectors for CGINFO[ONMOUSE/ONMOUSE2/ONMOUSE3/TRIM/SX/SY/X/Y/Z/EXIST/T/TA/MODE]."""
import json
import struct
from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP
from uc_compositor import Compositor


class CgInfoProbe(Compositor):
    def __init__(self):
        super().__init__()
        self.let_stores = []
        self.WIN0 = self.alloc(0x400, fill=0)
        # Window 0: client size 100x100, default mouse cursor at (x=15, y=26).
        self.e.p32(0x7E06E8, self.WIN0)  # window table base used by CGINFO (&DAT_007e06e8[w])
        self.e.p32(0x7E06EC, self.WIN0)
        self.e.p32(self.WIN0 + 0x0C, 100)
        self.e.p32(self.WIN0 + 0x10, 100)
        self.e.p32(self.WIN0 + 0x2AC, 15)
        self.e.p32(self.WIN0 + 0x2B0, 26)

    def _hook_code(self, u, a, size, ud):
        if a == 0x44D3C8:
            esp = u.reg_read(UC_X86_REG_ESP)
            val = struct.unpack("<q", self.u.mem_read(esp + 12, 8))[0]
            self.let_stores.append(val)
            self._ret(0)
            return
        if a in (0x45CB10, 0x40CB98):
            raise RuntimeError(f"engine error dialog hit at {hex(a)}")
        super()._hook_code(u, a, size, ud)

    def query(self, args):
        recs = bytearray()
        expr = bytearray()
        for kw, v in args:
            off = len(expr)
            if isinstance(v, bytes):
                typ = 1
                raw = v + b"\x00"
            else:
                typ = 0
                raw = b"\x4c\x08\x00" + struct.pack("<q", v)
            expr += raw
            recs += struct.pack("<BBHII", kw, 0, typ, len(raw), off)
        self.u.mem_write(self.DATA + 0x100, b"\x00" * 0x100)
        for kw, v in args:
            self.u.mem_write(self.DATA + 0x100 + kw, bytes([1 if isinstance(v, bytes) else 0]))
        self.e.p32(self.DATA + 0x500 + 4 * 4, self.DATA + 0x100)
        self.e.p32(self.DATA + 0x600 + 4 * 4, self.DATA + 0x200)
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801C, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000, bytes([len(args)]))
        self.e.p32(self.DATA + 0x4000, self.DATA + 0x2000)
        self.e.p32(self.CTX + 0x8010, 0)
        self.e.p32(0x7E04D8, 0)
        self.u.mem_write(0x660280, b"\x00" * 0x1000)
        self.u.mem_write(0x660B00, b"\x00" * 0x400)
        self.let_stores = []
        self.e.cdecl(0x437600, [])
        return self.u.reg_read(UC_X86_REG_EAX), list(self.let_stores)


def main():
    p = CgInfoProbe()
    # Tree: W (root, x=0,y=0, 100x100) -> G (group at x=10,y=20, 40x40) -> L (at local x=5,y=6, 4x4)
    # World origin of L is (15, 26), covering x=[15..18], y=[26..29].
    # Pixels of L (4x4 BGRA):
    #   (0,0) = (0x11, 0x22, 0x33, 0x00)   (transparent at top-left!)
    #   (1,1) = (0x44, 0x55, 0x66, 0x80)   (semi-transparent -> inside trim!)
    #   (2,2) = (0x77, 0x88, 0x99, 0xFF)   (opaque -> inside trim!)
    #   all other pixels = (0x00, 0x00, 0x00, 0x00)
    pixels = [[0, 0, 0, 0] for _ in range(16)]
    pixels[0 * 4 + 0] = [0x11, 0x22, 0x33, 0x00]
    pixels[1 * 4 + 1] = [0x44, 0x55, 0x66, 0x80]
    pixels[2 * 4 + 2] = [0x77, 0x88, 0x99, 0xFF]

    p.add_node("W", None, 100, 100, is_group=True, x=0, y=0)
    # Root name pointer must be NULL for the parent-walk termination `*(node+0x14) != 0` in CGINFO!
    p.e.p32(p.nodes["W"] + 0x14, 0)
    p.add_node("G", "W", 40, 40, z=5, x=10, y=20, is_group=True)
    p.add_node("L", "G", 4, 4, z=10, x=5, y=6, e=1, alpha=200, mode=1, pixels=pixels, flag7e=1, ta=128, t_param=64)

    # CGINFO keywords:
    # 0:ID 1:EXIST 2:E 3:A 4:X 5:Y 6:Z 8:T 10:TA 11:MODE 12:SX 13:SY
    # 14:ONMOUSE 15:ONMOUSE2 16:ONMOUSE3 17:COLOR 18:TRIM 20:LET 21:SET 22:SET2
    basic = {}
    for name, kw in (("EXIST", 1), ("E", 2), ("A", 3), ("X", 4), ("Y", 5), ("Z", 6), ("T", 8), ("TA", 10), ("MODE", 11), ("SX", 12), ("SY", 13)):
        r, vals = p.query([(0, b"L"), (kw, 1)])
        assert r == 0 and len(vals) == 1, (name, r, vals)
        basic[name] = vals[0]
    assert basic == {"EXIST": 1, "E": 1, "A": 200, "X": 5, "Y": 6, "Z": 10, "T": 128, "TA": 64, "MODE": 1, "SX": 4, "SY": 4}, basic

    # ONMOUSE (kw 14 = RGB B|G<<8|R<<16), ONMOUSE2 (kw 15 = Alpha), ONMOUSE3 (kw 16 = BGRA?)
    # Note: ONMOUSE takes window number (0 -> WIN0), and optional SET/SET2 override mouse coords!
    onmouse = {}
    for label, kw, extra in (
        ("onmouse_cursor_15_26_transp", 14, []),
        ("onmouse2_cursor_15_26_transp", 15, []),
        ("onmouse3_cursor_15_26_transp", 16, []),
        ("onmouse_override_16_27_semi", 14, [(21, 16), (22, 27)]),
        ("onmouse2_override_16_27_semi", 15, [(21, 16), (22, 27)]),
        ("onmouse3_override_16_27_semi", 16, [(21, 16), (22, 27)]),
        ("onmouse_override_17_28_opaque", 14, [(21, 17), (22, 28)]),
        ("onmouse2_override_17_28_opaque", 15, [(21, 17), (22, 28)]),
        ("onmouse3_override_17_28_opaque", 16, [(21, 17), (22, 28)]),
        ("onmouse_outside_layer_14_26", 14, [(21, 14), (22, 26)]),
        ("onmouse2_outside_layer_19_26", 15, [(21, 19), (22, 26)]),
        ("onmouse_outside_window_100_26", 14, [(21, 100), (22, 26)]),
        ("onmouse_neg_window_-1_26", 14, [(21, -1), (22, 26)]),
    ):
        r, vals = p.query([(0, b"L"), (kw, 0)] + extra)
        assert r == 0 and len(vals) == 1, (label, r, vals)
        onmouse[label] = {"val": vals[0], "hex": hex(vals[0])}

    # Verify hidden E=0 and A=0 behavior on ONMOUSE2 at (17, 28):
    img_l = p.r32(p.nodes["L"] + 0x34)
    p.u.mem_write(img_l + 0x81, b"\x00")  # E=0
    _, vals_e0 = p.query([(0, b"L"), (15, 0), (21, 17), (22, 28)])
    p.u.mem_write(img_l + 0x81, b"\x01")  # E=1
    p.u.mem_write(img_l + 0x78, struct.pack("<h", 0))  # A=0
    _, vals_a0 = p.query([(0, b"L"), (15, 0), (21, 17), (22, 28)])
    p.u.mem_write(img_l + 0x78, struct.pack("<h", 200))
    onmouse["onmouse2_when_E0"] = vals_e0[0]
    onmouse["onmouse2_when_A0"] = vals_a0[0]

    # TRIM (kw 18): test SET values 0..4 (returns x0, y0, x1, y1 / w / h?).
    trim = {}
    for mode in (0, 1, 2, 3, 4, 5):
        r, vals = p.query([(0, b"L"), (18, mode)])
        trim[f"trim_{mode}"] = {"ret": r, "vals": vals}

    out = {"basic_queries": basic, "onmouse": onmouse, "trim": trim}
    dst = EVIDENCE_ROOT / "p0_cginfo_vectors.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    print(f"p0 cginfo vectors -> {dst}")


if __name__ == "__main__":
    main()
