#!/usr/bin/env python3
"""Reusable Unicorn command-level harness with real variable store & expression evaluator."""
import struct
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP
from uc_compositor import Compositor


class CmdHarness(Compositor):
    def __init__(self):
        super().__init__()
        self.VARS = self.alloc(0x8000, fill=0)  # up to 8192 variable slots
        self.PTD = self.alloc(0x100, fill=0)    # MSVC CRT per-thread data (_getptd)
        free_stub = 0x0F0003C0                   # CRT free() IAT slot (callee cleans one arg)
        self.u.mem_write(free_stub, b"\xc2\x04\x00")
        self.e.p32(0x56D210, free_stub)
        self.e.p32(0x7E04CC, self.VARS)
        self.errors = []
        # Real startup evaluator table (decomp.c:35687-35697).
        for off, fn in (
            (0x7E0630, 0x41D890),
            (0x7E0634, 0x41D890),
            (0x7E0638, 0x41D8C0),
            (0x7E063C, 0x41D890),
            (0x7E0640, 0x41D8C0),
            (0x7E0644, 0x41D914),
            (0x7E0648, 0x41D914),
            (0x7E064C, 0x41D940),
            (0x7E0650, 0x41D914),
            (0x7E0654, 0x41D940),
            (0x7E0658, 0x41D940),
            (0x7E065C, 0x41D940),
            (0x7E0660, 0x41D940),
            (0x7E0664, 0x41D940),
        ):
            self.e.p32(off, fn)
        for i in range(5):
            self.e.p32(0x7E066C + i * 4, 0x41D85C)
        # Initialize 0x7e04e0/0x7e04e4 dummy command/keyword name pointers so error paths don't fault.
        cmd_names = self.alloc(0x400, fill=0)
        kw_names = self.alloc(0x400, fill=0)
        dummy_s = self.alloc(16, fill=0)
        self.u.mem_write(dummy_s, b"CMD\x00")
        for i in range(128):
            self.e.p32(cmd_names + i * 4, dummy_s)
            self.e.p32(kw_names + i * 4, cmd_names)
        self.e.p32(0x7E04E0, cmd_names)
        self.e.p32(0x7E04E4, kw_names)

    def _hook_code(self, u, a, size, ud):
        if a == 0x4603D0:  # operator new(size)
            esp = u.reg_read(UC_X86_REG_ESP)
            n = self.r32(esp + 4)
            self._ret(self.alloc(n, fill=0))
            return
        if a == 0x4603DE:  # operator delete(ptr)
            self._ret(0)
            return
        if a in (0x45CB10, 0x45CB40, 0x45CB70, 0x45CB9C, 0x40CB98):
            esp = u.reg_read(UC_X86_REG_ESP)
            self.errors.append((hex(a), self.r32(esp + 4)))
            self._ret(0)
            return
        if a == 0x466072:  # MSVC CRT _getptd()
            self._ret(self.PTD)
            return
        if a == 0x4632F2:  # MSVC CRT buffer allocator used by 0x4616d5 (size in [esp+4])
            esp = u.reg_read(UC_X86_REG_ESP)
            self._ret(self.alloc(max(self.r32(esp + 4), 1), fill=0))
            return
        super()._hook_code(u, a, size, ud)

    def decl_var(self, slot, vtype, dims=(), init=None):
        """Declare user variable in DAT_007e04cc[slot]: vtype 1=INT, 2=FLT, 3=STR."""
        desc = self.alloc(0x40, fill=0)
        self.u.mem_write(desc, bytes([vtype, len(dims)]))
        total = 1
        for i, d in enumerate(dims):
            self.e.p32(desc + 4 + i * 4, d)
            total *= d
        self.p64(desc + 0x28, total)
        if vtype == 1:
            buf = self.alloc(max(total, 1) * 8, fill=0)
            if init is not None:
                for i, v in enumerate(init):
                    self.p64(buf + i * 8, v)
            self.e.p32(desc + 0x30, buf)
        elif vtype == 2:
            buf = self.alloc(max(total, 1) * 8, fill=0)
            if init is not None:
                for i, v in enumerate(init):
                    self.u.mem_write(buf + i * 8, struct.pack("<d", v))
            self.e.p32(desc + 0x34, buf)
        elif vtype == 3:
            ptrs = self.alloc(max(total, 1) * 4, fill=0)
            caps = self.alloc(max(total, 1) * 2, fill=0)
            vals = init if init is not None else [b""] * total
            for i in range(total):
                raw = vals[i] if i < len(vals) else b""
                if isinstance(raw, str):
                    raw = raw.encode("cp932")
                cap = max(len(raw) + 1, 64)
                sb = self.alloc(cap, fill=0)
                self.u.mem_write(sb, raw + b"\x00")
                self.e.p32(ptrs + i * 4, sb)
                self.u.mem_write(caps + i * 2, struct.pack("<H", cap))
            self.e.p32(desc + 0x38, ptrs)
            self.e.p32(desc + 0x3C, caps)
        self.e.p32(self.VARS + slot * 4, desc)
        return desc

    def read_var(self, slot):
        desc = self.r32(self.VARS + slot * 4)
        vtype = self.u.mem_read(desc, 1)[0]
        ndims = self.u.mem_read(desc + 1, 1)[0]
        dims = [self.r32(desc + 4 + i * 4) for i in range(ndims)]
        total = self.i64(desc + 0x28)
        if vtype == 1:
            buf = self.r32(desc + 0x30)
            vals = [self.i64(buf + i * 8) for i in range(total)]
        elif vtype == 2:
            buf = self.r32(desc + 0x34)
            vals = [struct.unpack("<d", self.u.mem_read(buf + i * 8, 8))[0] for i in range(total)]
        elif vtype == 3:
            ptrs = self.r32(desc + 0x38)
            vals = []
            for i in range(total):
                p = self.r32(ptrs + i * 4)
                vals.append(bytes(self.u.mem_read(p, 512)).split(b"\x00")[0] if p else b"")
        else:
            vals = []
        return {"type": vtype, "dims": dims, "total": total, "values": vals}

    @staticmethod
    def pkt_var(slot, scope=0x40):
        return b"\x48\x03\x00" + bytes([scope]) + struct.pack("<H", slot)

    @staticmethod
    def pkt_int(v):
        return b"\x4c\x08\x00" + struct.pack("<q", v)

    @staticmethod
    def pkt_flt(v):
        return b"\x46\x08\x00" + struct.pack("<d", v)

    @staticmethod
    def pkt_str(b):
        if isinstance(b, str):
            b = b.encode("cp932")
        quoted = b'"' + b + b'"'
        return b"\x4d" + struct.pack("<H", len(quoted)) + quoted

    def run_handler(self, addr, cmd_id, args, kw_types=None):
        """
        Execute real handler `addr` (cmd_id 1-based) through real `0x41ff31`.
        args: list of (kw, raw_expr_bytes) or (kw, raw_expr_bytes, op_byte)
        kw_types: dict kw -> 0 (int/var) | 1 (str) | 2 (float)
        """
        kw_types = kw_types or {}
        recs = bytearray()
        expr = bytearray()
        for a in args:
            kw, raw = a[0], a[1]
            op = a[2] if len(a) > 2 else 0
            vtype = a[3] if len(a) > 3 else 0
            off = len(expr)
            expr += raw
            # 12-byte record: {kw u8, unused u8, val_type u8, op u8, len u32, off u32}
            recs += struct.pack("<BBBBII", kw, 0, vtype, op, len(raw), off)
        self.u.mem_write(self.DATA + 0x100, b"\x00" * 0x100)
        for kw, typ in kw_types.items():
            self.u.mem_write(self.DATA + 0x100 + kw, bytes([typ]))
        self.e.p32(self.DATA + 0x500 + cmd_id * 4, self.DATA + 0x100)
        self.e.p32(self.DATA + 0x600 + cmd_id * 4, self.DATA + 0x200)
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
        self.u.mem_write(0x6605A0, b"\x00" * 0x400)
        self.u.mem_write(0x660740, b"\x00" * 0x400)
        self.u.mem_write(0x660B00, b"\x00" * 0x400)
        self.u.mem_write(0x7981C0, b"\x00")
        self.errors = []
        self.e.cdecl(addr, [])
        return self.u.reg_read(UC_X86_REG_EAX)
