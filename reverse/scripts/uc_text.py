#!/usr/bin/env python3
import struct, json, sys
from unicorn import UC_HOOK_CODE, UC_HOOK_MEM_UNMAPPED
from unicorn.x86_const import *
from uc_kernels import Engine

GAME = "--game" in sys.argv
if GAME:
    import game_map

    I = game_map.iat_slot
    one = lambda a: game_map.union_displacement(a, lambda c: True)
    (
        BUF_PTR,
        PITCH,
        TEXT_EN,
        WIDTAB,
        LEAD,
        METW,
        METH,
        GDI_FLAG,
        A40,
        WINTAB,
        TEXT_CTX,
    ) = (
        one(a)
        for a in (
            0x7E07A4,
            0x7E07C4,
            0x5B353C,
            0x78DC40,
            0x5960A0,
            0x7E0848,
            0x7E0868,
            0x59608C,
            0x7E0A40,
            0x7E06EC,
            0x7E0584,
        )
    )
    F740, F784, F764, F7E8, F808 = (
        one(a) for a in (0x7E0740, 0x7E0784, 0x7E0764, 0x7E07E8, 0x7E0808)
    )
    FONT_SETUP, RASTER, PROP, FACE, CH_FN, CF78, TEXT_STEP, BLIT1, BLIT2, DIRTY = (
        game_map.game_function(a)
        for a in (
            0x43D819,
            0x43D4C8,
            0x4036BC,
            0x4036E4,
            0x403694,
            0x45CF78,
            0x404AFC,
            0x405D88,
            0x4078F0,
            0x408320,
        )
    )
    TEXT_STEP_ENTRY = game_map.call_target(0x4047B0, 0x404598)
    _cg = game_map.function_pairs(0x426FD4, game_map.game_function(0x426FD4), 0x2000)
    FONT_FIELDS = {
        a: game_map.derived_displacement(_cg, a)
        for a in (
            0x5B3540,
            0x5B3560,
            0x5B3580,
            0x5B35A0,
            0x5B35C0,
            0x5B35E0,
            0x5B35E8,
            0x5B35F8,
        )
    }
    FONT_FIELDS[0x5B35F0] = one(0x5B35F0)
    IMG_W, IMG_H = 0x78, 0x7C
    PATTERN_BUF = 0x1400F000
else:
    I = lambda a: a
    (
        BUF_PTR,
        PITCH,
        TEXT_EN,
        WIDTAB,
        LEAD,
        METW,
        METH,
        GDI_FLAG,
        A40,
        WINTAB,
        TEXT_CTX,
    ) = (
        0x7E07A4,
        0x7E07C4,
        0x5B353C,
        0x78DC40,
        0x5960A0,
        0x7E0848,
        0x7E0868,
        0x59608C,
        0x7E0A40,
        0x7E06EC,
        0x7E0584,
    )
    F740, F784, F764, F7E8, F808 = (0x7E0740, 0x7E0784, 0x7E0764, 0x7E07E8, 0x7E0808)
    (
        FONT_SETUP,
        RASTER,
        PROP,
        FACE,
        CH_FN,
        CF78,
        TEXT_STEP_ENTRY,
        TEXT_STEP,
        BLIT1,
        BLIT2,
        DIRTY,
    ) = (
        0x43D819,
        0x43D4C8,
        0x4036BC,
        0x4036E4,
        0x403694,
        0x45CF78,
        0x4047B0,
        0x404AFC,
        0x405D88,
        0x4078F0,
        0x408320,
    )
    FONT_FIELDS = {
        a: a
        for a in (
            0x5B3540,
            0x5B3560,
            0x5B3580,
            0x5B35A0,
            0x5B35C0,
            0x5B35E0,
            0x5B35E8,
            0x5B35F8,
        )
    }
    IMG_W, IMG_H = 0x70, 0x74


class TextEngine:
    def __init__(self):
        self.e = Engine()
        self.u = self.e.uc
        self.u.mem_map(0x12000000, 0x200000)
        self.u.mem_map(0x13000000, 0x100000)
        self.BUF = 0x12000000
        self.CH = 0x12010000
        self.LAYER = 0x12020000
        self.IMG = 0x12021000
        self.PIX = 0x12022000
        self.TXT = 0x12030000
        self.ARR = 0x12040000
        if not GAME:
            self.e.p32(0x5B3480, 0x403184)
            self.e.p32(0x5B3484, 0x401A88)
            self.e.p32(0x5B348C, 0x401780)
        self.e.p32(BUF_PTR, self.BUF)
        self.e.p32(PITCH, 2)
        self.u.mem_write(TEXT_EN, b"\0" * 4)
        self.e.p32(I(0x56D024), 0xF000200)
        self.e.p32(I(0x56D034), 0xF000300)
        self.proportional = 0
        self.pattern = b"\xff" * 32
        self.textout = 0
        self.dirty = 0
        self.trace = []
        self.real_gdi = False
        self.face = 1
        self.gdi = []
        for off, stub in (
            (0x56D050, 0xF000400),
            (0x56D054, 0xF000410),
            (0x56D35C, 0xF000420),
            (0x56D03C, 0xF000430),
            (0x56D028, 0xF000440),
            (0x56D360, 0xF000450),
            (0x56D038, 0xF000460),
            (0x56D030, 0xF000470),
            (0x56D064, 0xF000480),
        ):
            self.e.p32(I(off), stub)
        self.u.hook_add(UC_HOOK_CODE, self.code)
        self.u.hook_add(UC_HOOK_MEM_UNMAPPED, self.bad)

    def r32(self, a):
        return struct.unpack("<I", self.u.mem_read(a, 4))[0]

    def ret(self, v=0, extra=0):
        esp = self.u.reg_read(UC_X86_REG_ESP)
        dst = self.r32(esp)
        self.u.reg_write(UC_X86_REG_ESP, esp + 4 + extra)
        self.u.reg_write(UC_X86_REG_EIP, dst)
        self.u.reg_write(UC_X86_REG_EAX, v & 0xFFFFFFFF)

    def bad(self, u, t, a, s, v, d):
        print("FAULT", t, hex(a), "eip", hex(u.reg_read(UC_X86_REG_EIP)))
        return False

    def code(self, u, a, s, d):
        if a == FONT_SETUP and not self.real_gdi:
            self.ret(0)
        elif a == PROP:
            self.ret(self.proportional)
        elif a == FACE:
            self.ret(self.face)
        elif a == CH_FN:
            self.ret(self.CH)
        elif a in (CF78,):
            self.ret(0)
        elif a == 0xF000200:
            self.ret(0, 8)
        elif a == 0xF000300:
            self.textout += 1
            self.u.mem_write(self.BUF, self.pattern)
            self.ret(1, 20)
        elif a == 0xF000400:
            self.gdi.append("DeleteObject")
            self.ret(1, 4)
        elif a == 0xF000410:
            self.gdi.append("DeleteDC")
            self.ret(1, 4)
        elif a == 0xF000420:
            self.gdi.append("GetDC")
            self.ret(100, 4)
        elif a == 0xF000430:
            esp = u.reg_read(UC_X86_REG_ESP)
            self.e.p32(self.r32(esp + 16), self.BUF)
            self.gdi.append("CreateDIBSection")
            self.ret(200, 24)
        elif a == 0xF000440:
            self.gdi.append("CreateCompatibleDC")
            self.ret(300, 4)
        elif a == 0xF000450:
            self.gdi.append("ReleaseDC")
            self.ret(1, 8)
        elif a == 0xF000460:
            self.gdi.append("CreateFontIndirectA")
            self.ret(400, 4)
        elif a == 0xF000470:
            self.gdi.append("SetBkMode")
            self.ret(1, 8)
        elif a == 0xF000480:
            self.gdi.append("SetTextColor")
            self.ret(1, 8)
        elif a == DIRTY:
            self.dirty += 1
            self.ret(0)

    def prepare(self, width=16, height=20, bold=0, face=1):
        self.real_gdi = True
        self.face = face
        self.u.mem_write(self.CH, b"FACE\0")
        self.u.mem_write(GDI_FLAG, b"\x01")
        self.e.p32(F740, self.ARR + 0x500)
        self.e.p32(F784, self.ARR + 0x600)
        self.e.p32(WINTAB, self.ARR + 0x700)
        self.e.p32(self.ARR + 0x700 + 0x2A4, 1)
        self.e.p32(F764, 0)
        self.e.p32(F7E8, 0)
        self.e.p32(F808, 0)
        self.gdi = []

        def call(w, h, b):
            self.gdi = []
            self.e.custom(FONT_SETUP, w, h, b, [w, h, 0, 0])
            return self.e.uc.reg_read(UC_X86_REG_EAX), list(self.gdi)

        first = call(width, height, bold)
        hit = call(width, height, bold)
        changed = call(width, height, 1 - bold)
        self.real_gdi = False
        return first, hit, changed

    def metric(self, ch=b"A", reqw=16, reqh=20, prop=0, pattern=None, double=False):
        self.proportional = prop
        self.pattern = pattern if pattern is not None else b"\xff" * (reqw * reqw // 8)
        self.u.mem_write(self.CH, ch + b"\0")
        self.e.p32(WIDTAB + reqw * 4, reqw)
        self.e.p32(PITCH, reqw // 8)
        self.u.mem_write(LEAD + ch[0], bytes([1 if double else 0]))
        outw = self.ARR
        outh = self.ARR + 4
        self.e.custom(RASTER, self.CH, reqw, reqh, [0, 0, outw, outh])
        return (
            self.r32(outw),
            self.r32(outh),
            self.r32(METW),
            self.r32(METH),
            self.textout,
        )

    def setup_text(self, codes, w=4, h=4, fill=(9, 8, 7, 6)):
        self.u.mem_write(self.LAYER, b"\0" * 0x1000)
        self.u.mem_write(self.TXT, b"\0" * 0x1000)
        self.e.p32(self.LAYER + 0x34, self.IMG)
        self.e.p32(self.IMG + IMG_W, w)
        self.e.p32(self.IMG + IMG_H, h)
        self.e.p32(self.IMG + 0x90, self.PIX)
        self.u.mem_write(self.PIX, bytes(fill) * (w * h))
        self.e.p32(self.TXT, self.LAYER)
        self.e.p32(TEXT_CTX, self.TXT)
        self.u.mem_write(self.ARR, codes)
        self.e.p32(self.TXT + 0x3C, self.ARR)
        self.e.p32(self.TXT + 0x64, len(codes))
        self.e.p32(self.TXT + 0x6C, 0)
        self.e.p32(self.TXT + 0x38, self.ARR + 0x100)
        self.e.p32(self.TXT + 0x68, self.ARR + 0x100)
        self.e.p32(self.TXT + 0x60, self.ARR + 0x100)
        self.e.p32(self.TXT + 0x40, self.ARR + 0x200)
        self.e.p32(self.TXT + 0x44, self.ARR + 0x300)
        self.e.p32(self.TXT + 0x48, self.ARR + 0x400)
        self.u.mem_write(self.ARR + 0x200, b"\x04\0" * 16)
        self.u.mem_write(self.ARR + 0x300, b"\x06\0" * 16)
        self.u.mem_write(self.ARR + 0x400, b"\0" * 32)
        self.u.mem_write(A40, b"\0" * 4)
        self.dirty = 0

    def run_step(self):
        self.e.cdecl(TEXT_STEP_ENTRY, [])

    def pixels(self, w, h):
        return [tuple(self.u.mem_read(self.PIX + i * 4, 4)) for i in range(w * h)]


if __name__ == "__main__":
    t = TextEngine()
    out = {}
    out["fixed_half"] = t.metric(b"A", 16, 20, 0)
    out["fixed_full"] = t.metric(b"\x81", 16, 20, 0, double=True)
    p = bytearray(b"\xff" * 32)
    p[0] = 0x7F
    p[1] = 0x7F
    out["proportional_ink"] = t.metric(b"A", 16, 20, 1, bytes(p))
    out["proportional_blank"] = t.metric(b" ", 16, 20, 1, b"\xff" * 32)
    print(out)
