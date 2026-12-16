#!/usr/bin/env python3
import struct, json, sys
from unicorn.x86_const import UC_X86_REG_ESP

GAME = "--game" in sys.argv
if GAME:
    from uc_cgact_game import GameCGAct
    from uc_text import (
        RASTER,
        BLIT1,
        BLIT2,
        TEXT_EN,
        BUF_PTR,
        PITCH,
        WIDTAB,
        FONT_FIELDS,
        PATTERN_BUF,
    )

    _Base = GameCGAct
else:
    from uc_cgact import CGAct
    from uc_text import RASTER, BLIT1, BLIT2, TEXT_EN, BUF_PTR, PITCH, WIDTAB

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
            0x5B35F0,
            0x5B35F8,
        )
    }
    PATTERN_BUF = 0x1400F000
    _Base = CGAct


class BNO(_Base):
    def __init__(self, pattern=b"\x7f" + b"\xff" * 7, outline=0, drawmode=0):
        super().__init__()
        self.pattern = pattern
        self.raster = 0
        self.blit = []
        self.e.p32(TEXT_EN, 1)
        self.e.p32(BUF_PTR + 4, PATTERN_BUF)
        self.e.p32(PITCH + 4, 8)
        self.e.p32(WIDTAB + 8 * 4, 8)
        for a in (0x5B35A0, 0x5B35C0):
            self.e.p32(FONT_FIELDS[a] + 4, 0x00010203)
        for a in (0x5B3540, 0x5B3560, 0x5B3580):
            self.e.p32(FONT_FIELDS[a] + 4, 8)
        self.u.mem_write(FONT_FIELDS[0x5B35E0] + 1, b"\0")
        self.u.mem_write(FONT_FIELDS[0x5B35E8] + 1, b"\0")
        self.u.mem_write(FONT_FIELDS[0x5B35F0] + 1, b"\0")
        self.u.mem_write(FONT_FIELDS[0x5B35F8] + 1, bytes([drawmode]))

    def _probe(self, u, a):
        if a == RASTER:
            self.raster += 1
            esp = u.reg_read(UC_X86_REG_ESP)
            wp = self.r32(esp + 0x18)
            hp = self.r32(esp + 0x1C)
            if wp:
                self.e.p32(wp, 8)
            if hp:
                self.e.p32(hp, 8)
            u.mem_write(PATTERN_BUF, self.pattern)
            return True
        if a in (BLIT1, BLIT2):
            esp = u.reg_read(UC_X86_REG_ESP)
            self.blit.append(
                (
                    a,
                    [self.r32(esp + o) for o in (0x18, 0x1C, 0x24, 0x28, 0x30)],
                    bytes(u.mem_read(PATTERN_BUF, 8)).hex(),
                )
            )
        return False

    if GAME:

        def code(self, u, a, size, ud):
            if self._probe(u, a):
                self.ret(0)
                return
            super().code(u, a, size, ud)

    else:

        def code(self, u, a, s, d):
            if self._probe(u, a):
                self.ret(0)
                return
            super().code(u, a, s, d)

    def run(self, x=0, y=0, string=b"A", set_value=None, w=8):
        self.setup_layer("A", w, 8, [(10, 20, 30, 40)] * (w * 8))
        self.raster = 0
        self.blit = []
        args = [(0, b"A"), (7, string), (8, x), (9, y), (56, 1), (57, 1)]
        if set_value is not None:
            args.append((5, set_value))
        r = self.command(args)
        return r, self.state("A"), self.raster, self.blit


if __name__ == "__main__":
    b = BNO()
    print(b.run())
