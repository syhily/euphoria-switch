#!/usr/bin/env python3
import struct
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EDX
from uc_cgact import CGAct


class Let(CGAct):
    def __init__(self):
        super().__init__()
        self.vars = self.DATA + 0x8000
        self.desc = self.DATA + 0x9000
        self.e.p32(0x7E04CC, self.vars)
        for slot in range(526):
            d = self.desc + slot * 0x38
            self.e.p32(self.vars + slot * 4, d)
            self.u.mem_write(d, b"\0" * 0x38)
            self.u.mem_write(d, bytes([3 if slot in (100, 101) else 1]))
        self.TXT = self.DATA + 0x10000
        self.e.p32(0x7E0584, self.TXT)
        self.e.p32(self.TXT + 0x38, self.DATA + 0x11000)
        self.e.p32(self.TXT + 0x3C, self.DATA + 0x12000)
        for i in range(5):
            self.e.p32(0x7E066C + i * 4, 0x41D85C)
        d = self.DATA + 0x25000
        self.u.mem_write(d, b"\0" * 0x38)
        self.u.mem_write(d, b"\x01\x01")
        self.e.p32(self.vars + 1000 * 4, d)
        self.e.p32(d + 4, 1024)
        self.e.p32(d + 0x30, self.DATA + 0x22000)

    def ref(self, slot, index=None):
        raw = (
            bytes([0x56 if index is not None else 0x48])
            + b"\x03\x00"
            + bytes([0x40])
            + struct.pack("<H", slot)
        )
        if index is not None:
            self.u.mem_write(self.DATA + 0x22000, struct.pack("<q", index) * 1024)
            raw += (
                b"\x56\x03\x00\x40"
                + struct.pack("<H", 1000)
                + b"\x42\x01\x00\x01"
                + b"\x29\x01\x00\x00"
                + b"\x29\x01\x00\x00"
            )
        return raw

    def rhs_int(self, v):
        return b"\x4c\x08\x00" + struct.pack("<q", v)

    def rhs_float(self, v):
        return b"\x46\x08\x00" + struct.pack("<d", v)

    def rhs_str(self, s):
        return b"\x4d" + struct.pack("<H", len(s)) + s

    def eval_int(self, raw):
        self.u.mem_write(self.DATA + 0x20000, raw)
        self.e.cdecl(0x41D890, [self.DATA + 0x20000, len(raw)])
        v = self.u.reg_read(UC_X86_REG_EAX) | (self.u.reg_read(UC_X86_REG_EDX) << 32)
        return v - (1 << 64) if v >> 63 else v

    def eval_str(self, raw):
        dest = self.DATA + 0x21000
        self.u.mem_write(self.DATA + 0x20000, raw)
        self.e.cdecl(0x41D85C, [dest, self.DATA + 0x20000, len(raw)])
        return self.cstr(dest), self.u.reg_read(UC_X86_REG_EAX)

    def run(self, slot, rhs, rhs_type=1, index=None):
        left = self.ref(slot, index)
        recs = bytearray()
        expr = bytearray()
        for raw, typ in ((left, 1), (rhs, rhs_type)):
            off = len(expr)
            expr += raw
            recs += struct.pack("<BBHII", 0, 0, typ, len(raw), off)
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801C, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000, b"\x02")
        self.e.p32(self.DATA + 0x4000, self.DATA + 0x2000)
        self.e.p32(0x7E04D8, 0)
        self.next_alloc = 0x14000000
        self.e.cdecl(0x43ED98, [])
        return self.u.reg_read(UC_X86_REG_EAX)

    def cstr(self, a):
        return bytes(self.u.mem_read(a, 4096)).split(b"\0")[0]
