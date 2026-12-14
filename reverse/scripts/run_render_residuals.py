#!/usr/bin/env python3
import json
import struct
import zlib
from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EDX, UC_X86_REG_ESP
from uc_compositor import Compositor


class ResidualProbe(Compositor):
    def __init__(self):
        super().__init__()
        self.let_stores = []

    def _hook_code(self, u, a, size, ud):
        if a == 0x44D3C8:
            # Shared LET store helper called by CGINFO at 0x437c2d:
            # caller writes [esp+8]=lo, [esp+0xc]=hi before call -> [esp+0xc..0x14] at entry.
            esp = u.reg_read(UC_X86_REG_ESP)
            val = struct.unpack("<q", self.u.mem_read(esp + 12, 8))[0]
            self.let_stores.append(val)
            self._ret(0)
            return
        if a == 0x45CB10 or a == 0x40CB98:
            raise RuntimeError(f"engine error dialog hit at {hex(a)}")
        super()._hook_code(u, a, size, ud)

    def run_cginfo(self, args):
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
        # CGINFO is cmd 4 (1-based) in SDK table.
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


def case_cginfo_color():
    p = ResidualProbe()
    # 2x2 layer at (x=10, y=20) with distinct BGRA pixels.
    pixels = [
        [0x11, 0x22, 0x33, 0xFF],  # (0,0) -> B|G<<8|R<<16 = 0x332211
        [0x44, 0x55, 0x66, 0x80],  # (1,0) -> 0x665544
        [0x80, 0x80, 0x80, 0x00],  # (0,1) transparent grey -> 0x808080
        [0xAA, 0xBB, 0xCC, 0x01],  # (1,1) -> 0xCCBBAA
    ]
    p.add_node("W", None, 100, 100, is_group=True)
    p.add_node("L", "W", 2, 2, z=10, x=10, y=20, pixels=pixels, flag7e=1)

    # CGINFO keywords: 0=ID, 17=COLOR, 20=LET, 21=SET (x), 22=SET2 (y)
    probes = {
        "in_0_0": (0, 0),
        "in_1_0": (1, 0),
        "in_0_1_transparent_grey": (0, 1),
        "in_1_1": (1, 1),
        "oob_neg_x": (-1, 0),
        "oob_neg_y": (0, -1),
        "oob_x_eq_w": (2, 0),
        "oob_y_eq_h": (0, 2),
        "world_offset_10_20": (10, 20),
    }
    res = {}
    for label, (qx, qy) in probes.items():
        ret, vals = p.run_cginfo([(0, b"L"), (17, 1), (21, qx), (22, qy)])
        assert ret == 0 and len(vals) == 1, (label, ret, vals)
        res[label] = {"query": [qx, qy], "value": vals[0], "hex": hex(vals[0])}

    assert res["in_0_0"]["value"] == 0x332211, res
    assert res["in_1_0"]["value"] == 0x665544, res
    assert res["in_0_1_transparent_grey"]["value"] == 0x808080, res
    assert res["in_1_1"]["value"] == 0xCCBBAA, res
    assert res["oob_neg_x"]["value"] == -1, res
    assert res["oob_neg_y"]["value"] == -1, res
    assert res["oob_x_eq_w"]["value"] == -1, res
    assert res["oob_y_eq_h"]["value"] == -1, res
    # Layer coordinates are local (0..w-1, 0..h-1), NOT world-offset by x=10,y=20.
    assert res["world_offset_10_20"]["value"] == -1, res
    return res


def case_save_thumbnail():
    out = {}
    for label, w, h in (("tiny_2x2", 2, 2), ("euphoria_112x84", 112, 84)):
        p = ResidualProbe()
        pixels = [[(i * 7 + 1) & 255, (i * 13 + 3) & 255, (i * 29 + 5) & 255, (i * 3 + 128) & 255] for i in range(w * h)]
        _, img = p.add_node("THUMB", None, w, h, z=10, x=7, y=9, alpha=200, pixels=pixels, flag7e=1)

        # Allocate slot 0 output buffer at DAT_007d9c20[0], cursor DAT_007dad20[0] = 0.
        slot_buf = p.alloc(w * h * 4 * 2 + 0x2000, fill=0)
        p.e.p32(0x7D9C20, slot_buf)
        p.e.p32(0x7DAD20, 0)

        # Real 0x445b34(EAX=slot=0, EDX=1 (thumbnail), ECX=0, [esp+0x18]=img)
        p.call_reg(0x445B34, eax=0, edx=1, ecx=0, stack_args=(0, 0, 0, 0, 0, img, 0))
        written = p.r32(0x7DAD20)
        raw_slot = bytes(p.u.mem_read(slot_buf, written))
        # Layout written by 0x445b34:
        # +0: type=1, +1: flag=1, +2: 0, +3: 0, +4: u32 comp_size, +8: u32 raw_size, +12: zlib stream
        hdr_bytes = list(raw_slot[:4])
        comp_len, uncomp_len = struct.unpack("<II", raw_slot[4:12])
        zstream = raw_slot[12 : 12 + comp_len]
        inflated = zlib.decompress(zstream)
        img_hdr_sz, pix_sz = struct.unpack("<II", inflated[:8])
        hdr_copy = inflated[8 : 8 + 0x600]
        pix_copy = inflated[0x608 : 0x608 + pix_sz]

        expected_pix = b"".join(bytes(px) for px in pixels)
        assert hdr_bytes == [1, 1, 0, 0], hdr_bytes
        assert img_hdr_sz == 0x600 and pix_sz == w * h * 4
        assert uncomp_len == 0x608 + w * h * 4
        assert len(inflated) == uncomp_len
        assert written == 12 + comp_len
        assert pix_copy == expected_pix
        # Verify 0x600 image header preserves w/h/x/y/alpha verbatim.
        hdr_w, hdr_h = struct.unpack("<II", hdr_copy[0x70:0x78])
        hdr_x, hdr_y = struct.unpack("<qq", hdr_copy[0x60:0x70])
        hdr_a = struct.unpack("<h", hdr_copy[0x78:0x7A])[0]
        assert (hdr_w, hdr_h, hdr_x, hdr_y, hdr_a) == (w, h, 7, 9, 200)

        out[label] = {
            "dims": [w, h],
            "slot_header_4b": hdr_bytes,
            "uncompressed_len": uncomp_len,
            "compressed_len": comp_len,
            "total_slot_bytes": written,
            "inner_header_size": img_hdr_sz,
            "inner_pixel_bytes": pix_sz,
            "header_fields": {"w": hdr_w, "h": hdr_h, "x": hdr_x, "y": hdr_y, "alpha": hdr_a},
            "pixels_byte_identical": pix_copy == expected_pix,
            "first_pixel": list(pix_copy[:4]),
            "last_pixel": list(pix_copy[-4:]),
        }
    return out


def main():
    out = {
        "r6_cginfo_color": case_cginfo_color(),
        "r6_save_thumbnail": case_save_thumbnail(),
    }
    dst = EVIDENCE_ROOT / "render_residual_vectors.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    print(f"render residual vectors: {len(out)}/{len(out)} suites passed -> {dst}")


if __name__ == "__main__":
    main()
