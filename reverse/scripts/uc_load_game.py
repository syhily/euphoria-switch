#!/usr/bin/env python3
"""Game-build twin of the `uc_load.Load` harness (LOAD command suite): the same file-I/O stubs,
with every stub address the LOAD handler's own call order pairs (`game_map.handler_callees`),
and the 2014 image layout (+8 from X on; the buffer pointer and the +0x99 flag stay)."""

import struct
from unicorn.x86_const import UC_X86_REG_ESP
import game_map
from uc_let_game import Flow, LET_HANDLER, let_global, union
from uc_cgact_game import GamePixels

LOAD_HANDLER = game_map.handler(0x43F52C)
_CALLEES = game_map.handler_callees(0x43F52C)
(
    EXISTS,
    PATH_RESOLVER,
    CRT_A,
    CRT_B,
    FREE,
    RELEASE,
    Z_INSERT,
    TOUCH,
    FOPEN,
    FSEEK,
    FREAD,
    DECOMPRESS,
    PAYLOAD,
    MALLOC,
    LAYER_ALLOC,
    NEW_LAYER,
    IMAGE_CTOR,
    REALLOC,
) = (
    _CALLEES[a]
    for a in (
        0x4516C4,
        0x45646C,
        0x4605E1,
        0x4603E9,
        0x45FF58,
        0x4374F8,
        0x457C44,
        0x426B58,
        0x45FBF2,
        0x45FC05,
        0x45FCBE,
        0x4827B0,
        0x482864,
        0x45F17C,
        0x457BAC,
        0x403230,
        0x45C78C,
        0x45F4C8,
    )
)
LAYER_ROOT = union(0x7E04A4)
W, H, ALPHA, E, BUF, FLAG = (
    GamePixels.W,
    GamePixels.H,
    GamePixels.ALPHA,
    GamePixels.E,
    GamePixels.BUF,
    GamePixels.FLAG,
)
LIVE_A, LIVE_E, PEND_E, PEND_E_FLAG, PEND_A, PEND_A_FLAG = (
    GamePixels.LIVE_A,
    GamePixels.LIVE_E,
    GamePixels.PEND_E,
    GamePixels.PEND_E_FLAG,
    GamePixels.PEND_A,
    GamePixels.PEND_A_FLAG,
)


class Load(Flow):
    def __init__(self, payload, image=False):
        super().__init__()
        from uc_cmd import STR_EVAL_SLOTS

        self._hook_addresses(
            (
                EXISTS,
                PATH_RESOLVER,
                CRT_A,
                CRT_B,
                FREE,
                RELEASE,
                Z_INSERT,
                TOUCH,
                FOPEN,
                FSEEK,
                FREAD,
                DECOMPRESS,
                PAYLOAD,
                MALLOC,
                LAYER_ALLOC,
                NEW_LAYER,
                IMAGE_CTOR,
                REALLOC,
            )
        )
        for slot in STR_EVAL_SLOTS:
            self.e.p32(slot, 0xF000100)
        self.payload = payload
        self.pos = 0
        self.file = bytearray(0x31)
        self.file[0:4] = b"YSSD"
        struct.pack_into("<I", self.file, 4, 0x138)
        struct.pack_into("<I", self.file, 0xC, 0x20)
        self.file[0x24] = 1 if image else 0
        struct.pack_into("<II", self.file, 0x28, 1, len(payload))
        self.file[0x30] = 0
        self.new_layer = self.DATA + 0x2B000
        self.new_img = self.DATA + 0x2C000
        self.LAYERS = {"A": self.DATA + 0x2D000, "B": self.DATA + 0x2E000}

    def _hook_code(self, u, a, size, ud):
        esp = u.reg_read(UC_X86_REG_ESP)
        if a in (EXISTS, FOPEN):
            self._ret(1)
            return
        if a in (PATH_RESOLVER, CRT_B, FREE, RELEASE, Z_INSERT, TOUCH):
            self._ret(0)
            return
        if a == FSEEK:
            off, origin = self.r32(esp + 8), self.r32(esp + 12)
            self.pos = (
                off
                if origin == 0
                else self.pos + off if origin == 1 else len(self.file) - off
            )
            self._ret(0)
            return
        if a == FREAD:
            dst, size, count = self.r32(esp + 4), self.r32(esp + 8), self.r32(esp + 12)
            n = size * count
            u.mem_write(dst, bytes(self.file[self.pos : self.pos + n]))
            self.pos += n
            self._ret(count)
            return
        if a == DECOMPRESS:
            dst, lens = self.r32(esp + 4), self.r32(esp + 8)
            u.mem_write(dst, self.payload)
            self.e.p32(lens, len(self.payload))
            self._ret(0)
            return
        if a == PAYLOAD:
            self._ret(0x123)
            return
        if a == LAYER_ALLOC:
            self._ret(self.DATA + 0x2A000)
            return
        if a == NEW_LAYER:
            u.mem_write(self.new_layer, b"\0" * 0x38)
            self._ret(self.new_layer)
            return
        if a == IMAGE_CTOR:
            u.mem_write(self.new_img, b"\0" * 0x600)
            self.e.p32(self.new_layer + 0x34, self.new_img)
            self.e.p32(self.new_img + ALPHA, 256)
            u.mem_write(self.new_img + E, b"\x01")
            self._ret(self.new_img)
            return
        super()._hook_code(u, a, size, ud)

    def setup_layer(self, name, w, h, pixels, alpha=256):
        layer = self.LAYERS[name]
        img = layer + 0x1000
        buf = layer + 0x2000
        self.u.mem_write(layer, b"\0" * 0x8000)
        self.e.p32(layer + 0x34, img)
        self.e.p32(img + W, w)
        self.e.p32(img + H, h)
        self.e.p32(img + BUF, buf)
        self.u.mem_write(img + ALPHA, struct.pack("<H", alpha))
        self.u.mem_write(img + E, b"\x01")
        self.u.mem_write(buf, b"".join(bytes(x) for x in pixels))
        return img, buf

    def state(self, name):
        img = self.r32(self.LAYERS[name] + 0x34)
        w, h, p = self.r32(img + W), self.r32(img + H), self.r32(img + BUF)
        return {
            "w": w,
            "h": h,
            "ptr": hex(p),
            "pixels": [tuple(self.u.mem_read(p + i * 4, 4)) for i in range(w * h)],
            "flag7e": self.u.mem_read(img + FLAG, 1)[0],
        }

    def load(self, args):
        return self.execute(LOAD_HANDLER, 40, args, type_overrides={0: 1, 3: 1})
