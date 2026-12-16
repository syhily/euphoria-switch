#!/usr/bin/env python3
import struct
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EAX
from uc_flow import Flow


class Load(Flow):
    def __init__(self, payload, image=False):
        super().__init__()
        self.payload = payload
        self.pos = 0
        self.file = bytearray(0x31)
        for i in range(5):
            self.e.p32(0x7E066C + i * 4, 0xF000100)
        self.file[0:4] = b"YSSD"
        struct.pack_into("<I", self.file, 4, 0x138)
        struct.pack_into("<I", self.file, 0xC, 0x20)
        self.file[0x24] = 1 if image else 0
        struct.pack_into("<II", self.file, 0x28, 1, len(payload))
        self.file[0x30] = 0
        self.new_layer = self.DATA + 0x2B000
        self.new_img = self.DATA + 0x2C000

    def code(self, u, a, s, d):
        esp = u.reg_read(UC_X86_REG_ESP)
        if a in (0x4516C4,):
            self.ret(1)
            return
        if a in (0x45646C, 0x4605E1, 0x4603E9, 0x45FF58, 0x4374F8, 0x457C44, 0x426B58):
            self.ret(0)
            return
        if a == 0x45FBF2:
            self.ret(1)
            return
        if a == 0x45FC05:
            off = self.r32(esp + 8)
            origin = self.r32(esp + 12)
            self.pos = (
                off
                if origin == 0
                else self.pos + off if origin == 1 else len(self.file) - off
            )
            self.ret(0)
            return
        if a == 0x45FCBE:
            dst = self.r32(esp + 4)
            size = self.r32(esp + 8)
            count = self.r32(esp + 12)
            n = size * count
            u.mem_write(dst, bytes(self.file[self.pos : self.pos + n]))
            self.pos += n
            self.ret(count)
            return
        if a == 0x4827B0:
            dst = self.r32(esp + 4)
            lens = self.r32(esp + 8)
            u.mem_write(dst, self.payload)
            self.e.p32(lens, len(self.payload))
            self.ret(0)
            return
        if a == 0x482864:
            self.ret(0x123)
            return
        if a == 0x457BAC:
            self.ret(self.DATA + 0x2A000)
            return
        if a == 0x403230:
            u.mem_write(self.new_layer, b"\0" * 0x38)
            self.ret(self.new_layer)
            return
        if a == 0x45C78C:
            u.mem_write(self.new_img, b"\0" * 0x600)
            self.e.p32(self.new_layer + 0x34, self.new_img)
            self.e.p32(self.new_img + 0x78, 256)
            u.mem_write(self.new_img + 0x81, b"\x01")
            self.ret(self.new_img)
            return
        super().code(u, a, s, d)

    def load(self, args):
        return self.execute(0x43F52C, 40, args, type_overrides={0: 1, 3: 1})
