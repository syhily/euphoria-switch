#!/usr/bin/env python3
import struct
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EDX
from uc_cgact import CGAct


class CG(CGAct):
    def __init__(self):
        super().__init__()
        self.u.mem_map(0x14400000, 0x10000)
        self.flush_order = []
        self.file_rebinds = []
        self.releases = []

    def extra(self, u, a, s, d):
        if a == 0x408320:
            e = u.reg_read(UC_X86_REG_EAX)
            name = next((n for n, p in self.LAYERS.items() if p == e), hex(e))
            self.flush_order.append(name)
            self.ret(0)
            return True
        if a == 0x42306C:
            self.file_rebinds.append(u.reg_read(UC_X86_REG_EAX))
            img = u.reg_read(UC_X86_REG_EAX)
            buf = 0x14400000 + len(self.file_rebinds) * 0x100
            u.mem_write(buf, b"\x21" * 16)
            self.e.p32(img + 0x70, 2)
            self.e.p32(img + 0x74, 2)
            self.e.p32(img + 0x90, buf)
            self.ret(0)
            return True
        if a == 0x4374F8:
            obj = u.reg_read(UC_X86_REG_EAX)
            img = self.r32(obj + 0x34) if obj in self.LAYERS.values() else obj
            self.releases.append((obj, img))
            rc = struct.unpack("<Q", u.mem_read(img + 0x50, 8))[0] - 1
            u.mem_write(img + 0x50, struct.pack("<Q", rc & 0xFFFFFFFFFFFFFFFF))
            self.ret(0)
            return True
        return False

    def code(self, u, a, s, d):
        if a == 0x40CCBC and bytes(u.mem_read(u.reg_read(UC_X86_REG_EDX), 2)) == b"A/":
            u.mem_write(u.reg_read(UC_X86_REG_EAX), b"A\0")
            self.ret(1)
            return
        if self.extra(u, a, s, d):
            return
        super().code(u, a, s, d)

    def ea(self, name):
        img = self.r32(self.LAYERS[name] + 0x34)
        return {
            "live_e": self.u.mem_read(img + 0x81, 1)[0],
            "pending_e": self.u.mem_read(img + 0x82, 1)[0],
            "pending_e_flag": self.u.mem_read(img + 0x83, 1)[0],
            "live_a": struct.unpack("<H", self.u.mem_read(img + 0x78, 2))[0],
            "pending_a": struct.unpack("<H", self.u.mem_read(img + 0x84, 2))[0],
            "pending_a_flag": self.u.mem_read(img + 0x86, 1)[0],
        }

    def set_ea(self, name, e=1, a=256, pe=0, pa=0, pef=0, paf=0):
        img = self.r32(self.LAYERS[name] + 0x34)
        self.u.mem_write(img + 0x81, bytes([e]))
        self.u.mem_write(img + 0x78, struct.pack("<H", a))
        self.u.mem_write(img + 0x82, bytes([pe]))
        self.u.mem_write(img + 0x84, struct.pack("<H", pa))
        self.u.mem_write(img + 0x83, bytes([pef]))
        self.u.mem_write(img + 0x86, bytes([paf]))

    def run_cmd(self, addr, cmd, args):
        recs = bytearray()
        expr = bytearray()
        for a in args:
            kw, v = a[0], a[1]
            op = a[2] if len(a) > 2 else 0
            off = len(expr)
            if len(a) > 3 and a[3] is not None:
                typ = a[3]
                raw = (
                    v
                    if isinstance(v, bytes)
                    else b"\x4c\x08\x00" + struct.pack("<q", v)
                )
            elif isinstance(v, bytes):
                typ = 1
                raw = v + b"\0"
            else:
                typ = 0
                raw = b"\x4c\x08\x00" + struct.pack("<q", v)
            expr += raw
            recs += struct.pack("<BBHII", kw, op, typ, len(raw), off)
        self.u.mem_write(self.DATA + 0x100, b"\0" * 0x100)
        for a in args:
            self.u.mem_write(
                self.DATA + 0x100 + a[0], bytes([1 if isinstance(a[1], bytes) else 0])
            )
        self.e.p32(self.DATA + 0x500 + cmd * 4, self.DATA + 0x100)
        self.e.p32(self.DATA + 0x600 + cmd * 4, self.DATA + 0x200)
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801C, self.DATA + 0x4000)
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

    def flush(self, root):
        first = root if root in self.LAYERS.values() else self.r32(root)
        self.flush_order = []
        self.e.cdecl(0x426C70, [first])
