#!/usr/bin/env python3
import struct, json
from collections import deque
from common import EVAL_TAGS
from unicorn import UC_HOOK_CODE, UC_HOOK_MEM_UNMAPPED
from unicorn.x86_const import *
from uc_kernels import Engine


class CGAct:
    def __init__(self):
        self.e = Engine()
        self.u = self.e.uc
        self.e.p32(0x7E04C4, 0x12000000)
        self.u.mem_map(0x12000000, 0x200000)
        self.u.mem_map(0x13000000, 0x100000)
        self.u.mem_map(0x14000000, 0x100000)
        self.CTX = 0x12000000
        self.DATA = 0x12100000
        self.LAYERS = {"A": 0x13000000, "B": 0x13010000, "C": 0x13020000}
        self.e.p32(0x5B3480, 0x403184)
        self.e.p32(0x5B3484, 0x401A88)
        self.e.p32(0x5B3488, 0x4019A0)
        self.e.p32(0x5B348C, 0x401780)
        for dst, fn in (
            (0x5B34D0, 0x4025E4),
            (0x5B34D4, 0x402514),
            (0x5B34D8, 0x402444),
            (0x5B34DC, 0x402340),
        ):
            self.e.p32(dst, fn)
        self.e.cdecl(0x453650, [])
        esp = self.e.STACK + 0x1E000
        self.e.p32(esp, self.e.RET)
        self.e.run(0x458CD5, esp)
        self.u.mem_write(0x5966F4, b"\0")
        for i in range(10):
            self.e.p32(0x7E0630 + i * 4, 0x41D890)
        for i in range(5):
            self.e.p32(0x7E066C + i * 4, 0xF000100)
        for t, a in json.load(EVAL_TAGS.open()).items():
            self.e.p32(0x798E60 + int(t) * 4, a)
        self.e.p32(0x7E04E8, self.DATA + 0x500)
        self.e.p32(0x7E04EC, self.DATA + 0x600)
        self.e.p32(self.DATA + 0x500 + 2 * 4, self.DATA + 0x100)
        self.e.p32(self.DATA + 0x600 + 2 * 4, self.DATA + 0x200)
        self.u.mem_write(self.DATA + 0x100, b"\0" * 0x200)
        self.e.p32(0x7E04B4, self.DATA + 0x300)
        self.trace = deque(maxlen=20)
        self.calls = []
        self.op_trace = []
        self.coords = {}
        self.next_alloc = 0x14000000
        self.lookup_names = []
        self.u.hook_add(UC_HOOK_CODE, self.code)
        self.u.hook_add(UC_HOOK_MEM_UNMAPPED, self.bad)

    def r32(self, a):
        return struct.unpack("<I", self.u.mem_read(a, 4))[0]

    def cstr(self, a):
        return bytes(self.u.mem_read(a, 256)).split(b"\0")[0].decode("ascii", "replace")

    def ret(self, eax=0):
        esp = self.u.reg_read(UC_X86_REG_ESP)
        dst = self.r32(esp)
        self.u.reg_write(UC_X86_REG_ESP, esp + 4)
        self.u.reg_write(UC_X86_REG_EIP, dst)
        self.u.reg_write(UC_X86_REG_EAX, eax)

    def bad(self, u, t, a, sz, v, ud):
        print(
            "FAULT",
            t,
            hex(a),
            "eip",
            hex(u.reg_read(UC_X86_REG_EIP)),
            "trace",
            list(self.trace),
            "strs",
            hex(self.r32(0x660B00)),
            hex(self.r32(0x660B04)),
            "kw0",
            self.u.mem_read(0x660CA0, 1)[0],
        )
        return False

    def code(self, u, a, size, ud):
        self.trace.append(hex(a))
        if a in (0x4273E9, 0x4274C7, 0x427589, 0x42764A):
            esp = u.reg_read(UC_X86_REG_ESP)
            self.coords[a] = [
                struct.unpack("<i", self.u.mem_read(esp + off, 4))[0]
                for off in (0x5C, 0x88, 0x4C, 0x58)
            ]
        if a == 0xF000100:
            esp = u.reg_read(UC_X86_REG_ESP)
            dst = self.r32(esp + 4)
            src = self.r32(esp + 8)
            n = self.r32(esp + 12)
            b = bytes(u.mem_read(src, n))
            u.mem_write(dst, b + b"\0")
            self.ret(n)
        elif a == 0x422B61:
            name = self.cstr(u.reg_read(UC_X86_REG_EDX))
            self.lookup_names.append(name)
            self.ret(self.LAYERS.get(name, 0))
        elif a == 0x45F17C:
            esp = u.reg_read(UC_X86_REG_ESP)
            n = self.r32(esp + 4)
            p = self.next_alloc
            self.next_alloc = (self.next_alloc + max(n, 1) + 15) & ~15
            u.mem_write(p, bytes([getattr(self, "malloc_fill", 0xCC)]) * max(n, 1))
            self.calls.append(("malloc", n, p))
            self.ret(p)
        elif a in (0x45F3DF, 0x408320):
            self.ret()
        elif a in (0x429F19, 0x430838, 0x42BA64, 0x435AC4, 0x43605C, 0x437019):
            img = self.r32(self.LAYERS["A"] + 0x34)
            current = self.r32(img + 0x90)
            item = (
                hex(a),
                u.reg_read(UC_X86_REG_EAX),
                u.reg_read(UC_X86_REG_EDX),
                u.reg_read(UC_X86_REG_ECX),
                current,
            )
            self.calls.append(item)
            self.op_trace.append(item)

    def setup_layer(self, name, w, h, pixels, alpha=256):
        l = self.LAYERS[name]
        img = l + 0x1000
        buf = l + 0x2000
        self.u.mem_write(l, b"\0" * 0x8000)
        self.e.p32(l + 0x34, img)
        self.e.p32(img + 0x70, w)
        self.e.p32(img + 0x74, h)
        self.e.p32(img + 0x90, buf)
        self.u.mem_write(img + 0x78, struct.pack("<H", alpha))
        self.u.mem_write(img + 0x81, b"\x01")
        self.u.mem_write(buf, b"".join(bytes(x) for x in pixels))
        return img, buf

    def command(self, args, pc=0):
        recs = bytearray()
        expr = bytearray()
        for kw, v in args:
            off = len(expr)
            if isinstance(v, bytes):
                typ = 1
                raw = v + b"\0"
            else:
                typ = 1
                raw = b"\x4c\x08\x00" + struct.pack("<q", v)
            expr += raw
            recs += struct.pack("<BBHII", kw, 0, typ, len(raw), off)
        self.u.mem_write(self.DATA + 0x100, b"\0" * 0x100)
        for kw, v in args:
            self.u.mem_write(
                self.DATA + 0x100 + kw,
                bytes([1 if isinstance(v, bytes) else (2 if kw in (5, 6) else 0)]),
            )
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801C, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000 + pc, bytes([len(args)]))
        self.e.p32(self.DATA + 0x4000 + pc * 4, self.DATA + 0x2000)
        self.e.p32(self.CTX + 0x8010, pc)
        self.e.p32(0x7E04D8, pc)
        self.u.mem_write(0x660280, b"\0" * 0x1000)
        self.u.mem_write(0x660B00, b"\0" * 0x400)
        self.u.mem_write(0x793160, b"\0" * 32)
        self.calls = []
        self.op_trace = []
        self.coords = {}
        self.lookup_names = []
        self.trace.clear()
        self.next_alloc = 0x14000000
        self.e.cdecl(0x426FD4, [])
        return self.e.uc.reg_read(UC_X86_REG_EAX)

    def state(self, name):
        img = self.r32(self.LAYERS[name] + 0x34)
        w = self.r32(img + 0x70)
        h = self.r32(img + 0x74)
        p = self.r32(img + 0x90)
        return {
            "w": w,
            "h": h,
            "ptr": hex(p),
            "pixels": [tuple(self.u.mem_read(p + i * 4, 4)) for i in range(w * h)],
            "flag7e": self.u.mem_read(img + 0x7E, 1)[0],
        }


if __name__ == "__main__":
    c = CGAct()
    c.setup_layer("A", 2, 2, [(10, 20, 30, 40)] * 4)
    try:
        r = c.command([(0, b"A"), (5, 0x00010203), (54, 1)])
    except Exception:
        print("calls before error", c.calls)
        raise
    print(
        "ret", hex(r), "lookup", c.lookup_names, "calls", c.calls, "state", c.state("A")
    )
