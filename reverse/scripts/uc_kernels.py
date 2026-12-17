#!/usr/bin/env python3
import struct, random, math, json, sys
import pefile
from common import SDK_EXE, new_uc
import uc_coverage
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import *

GAME = "--game" in sys.argv
if GAME:
    import game_map
    from map_sdk_to_game import GAME_EXE

    EXE = GAME_EXE
    CRT_FNS, ZEROFILL, MEMSET, FILL32, MEMCPY = (
        (0x5B4480, 0x5B4484, 0x5B4488, 0x5B448C),
        0x403228,
        0x401A88,
        0x4019A0,
        0x401780,
    )
    MISC_ZERO = (0x5977B8, 0x7E4A1C)
    BILINEAR, BILINEAR_SSE, SIZE4, SAIDO, ROTATION, GATE_WAIT = (
        game_map.game_function(a)
        for a in (0x41004C, 0x410C34, 0x4325F4, 0x42FCE8, 0x434A64, 0x41D2F8)
    )
    _bw = game_map.function_pairs(0x41004C, BILINEAR, 0x2000)
    WEIGHT_X_SITE, WEIGHT_Y_SITE = game_map.instruction(0x4108FC), game_map.instruction(
        0x410ADC
    )
    WEIGHT_X = (
        game_map.derived_displacement(_bw, 0x7A9360),
        game_map.derived_displacement(_bw, 0x799260),
    )
    MEIDO, AKARUSA, REVERSE = (
        game_map.game_function(a) for a in (0x42EF58, 0x42BDD8, 0x42FC00)
    )
else:
    EXE = SDK_EXE
    CRT_FNS, ZEROFILL, MEMSET, FILL32, MEMCPY = (
        (0x5B3480, 0x5B3484, 0x5B3488, 0x5B348C),
        0x403184,
        0x401A88,
        0x4019A0,
        0x401780,
    )
    MISC_ZERO = (0x5967B8, 0x7E0A64)
    BILINEAR, BILINEAR_SSE, SIZE4, SAIDO, ROTATION, GATE_WAIT = (
        0x41004C,
        0x410C34,
        0x4325F4,
        0x42FCE8,
        0x434A64,
        0x41D2F8,
    )
    MEIDO, AKARUSA, REVERSE = (0x42EF58, 0x42BDD8, 0x42FC00)
    WEIGHT_X_SITE, WEIGHT_Y_SITE, WEIGHT_X = 0x4108FC, 0x410ADC, (0x7A9360, 0x799260)


class Engine:
    max_instructions = 10_000_000

    def __init__(self):
        self.pe = pefile.PE(str(EXE))
        base = self.pe.OPTIONAL_HEADER.ImageBase
        image = EXE.read_bytes()
        self.uc = new_uc()
        pages = set()
        for s in self.pe.sections:
            v = base + s.VirtualAddress
            span = max(s.Misc_VirtualSize, s.SizeOfRawData)
            for p in range(
                (v // 0x1000) * 0x1000, ((v + span) // 0x1000 + 1) * 0x1000, 0x1000
            ):
                pages.add(p)
        runs = []
        for p in sorted(pages):
            if runs and p == runs[-1][1]:
                runs[-1][1] = p + 0x1000
            else:
                runs.append([p, p + 0x1000])
        for a, b in runs:
            self.uc.mem_map(a, b - a)
        for s in self.pe.sections:
            self.uc.mem_write(
                base + s.VirtualAddress,
                image[s.PointerToRawData : s.PointerToRawData + s.SizeOfRawData],
            )
        self.STACK = 0x1000000
        self.RET = 0xF000000
        self.DST = 0x10000000
        self.SRC = 0x10100000
        self.uc.mem_map(self.STACK, 0x20000)
        self.uc.mem_map(self.RET, 0x1000)
        self.uc.mem_map(self.DST, 0x100000)
        self.uc.mem_map(self.SRC, 0x100000)
        self.p32(CRT_FNS[0], ZEROFILL)
        self.p32(CRT_FNS[1], MEMSET)
        self.p32(CRT_FNS[2], FILL32)
        self.p32(CRT_FNS[3], MEMCPY)
        for a in MISC_ZERO:
            self.uc.mem_write(a, b"\0")

    def p32(self, a, v):
        self.uc.mem_write(a, struct.pack("<I", v & 0xFFFFFFFF))

    def run(self, addr, esp):
        self.uc.reg_write(UC_X86_REG_ESP, esp)
        self.uc.reg_write(UC_X86_REG_EBP, self.STACK + 0x1F000)
        self.uc.emu_start(addr, self.RET, count=self.max_instructions)
        self.truncated = self.uc.reg_read(UC_X86_REG_EIP) != self.RET

    def cdecl(self, addr, args):
        uc_coverage.record(self.uc, addr)
        esp = self.STACK + 0x1E000
        for a in reversed(args):
            esp -= 4
            self.p32(esp, a)
        esp -= 4
        self.p32(esp, self.RET)
        self.run(addr, esp)

    def custom(self, addr, eax, edx, ecx, args):
        esp = self.STACK + 0x1E000
        for a in reversed([0, 0, 0] + list(args)):
            esp -= 4
            self.p32(esp, a)
        esp -= 4
        self.p32(esp, self.RET)
        self.uc.reg_write(UC_X86_REG_EAX, eax)
        self.uc.reg_write(UC_X86_REG_EDX, edx)
        self.uc.reg_write(UC_X86_REG_ECX, ecx)
        self.run(addr, esp)

    def pixels(self, addr, n):
        return [tuple(self.uc.mem_read(addr + i * 4, 4)) for i in range(n)]

    def put(self, addr, pixels):
        self.uc.mem_write(addr, b"".join(bytes(p) for p in pixels))


def bilinear(e, src, sw, sh, dw, dh, region=None):
    if region is None:
        region = (0, 0, (sw - 1) * 100, (sh - 1) * 100)
    e.put(e.SRC, src)
    e.uc.mem_write(e.DST, b"\xcc" * (dw * dh * 4))
    x, y, x2, y2 = region
    e.cdecl(BILINEAR, [e.DST, e.SRC, x, y, x2, y2, sw, sh, dw * 100, dh * 100])
    return e.pixels(e.DST, dw * dh)


def bilinear_weights(e, p, fx, fy):
    e.put(e.SRC, p)
    e.uc.mem_write(e.DST, b"\xcc" * 4)

    def override(uc, address, size, user):
        if address == WEIGHT_X_SITE:
            uc.mem_write(WEIGHT_X[0], struct.pack("<i", fx))
            uc.mem_write(WEIGHT_X[1], struct.pack("<i", fy))
        elif address == WEIGHT_Y_SITE:
            esp = uc.reg_read(UC_X86_REG_ESP)
            uc.mem_write(esp + 0x24, struct.pack("<I", fy * 0x10001))

    h = e.uc.hook_add(UC_HOOK_CODE, override)
    try:
        e.cdecl(BILINEAR, [e.DST, e.SRC, 0, 0, 100, 100, 2, 2, 100, 100])
    finally:
        e.uc.hook_del(h)
    return e.pixels(e.DST, 1)[0]


def bilinear_thread(e, src, sw, sh, dw, dh, region=None):
    if region is None:
        region = (0, 0, (sw - 1) * 100, (sh - 1) * 100)
    e.put(e.SRC, src)
    e.uc.mem_write(e.DST, b"\xcc" * (dw * dh * 4))
    e.uc.mem_write(0x5966F4, b"\x01")

    def stop_at_dispatch(uc, address, size, user):
        if address == 0x4111B5:
            uc.emu_stop()

    h = e.uc.hook_add(UC_HOOK_CODE, stop_at_dispatch)
    x, y, x2, y2 = region
    try:
        e.custom(BILINEAR_SSE, e.DST, e.SRC, x, [y, x2, y2, sw, sh, dw * 100, dh * 100])
    finally:
        e.uc.hook_del(h)
    e.cdecl(GATE_WAIT, [0])
    return e.pixels(e.DST, dw * dh)


def candidates(p, fx, fy):
    a, b, c, d = p
    ans = []
    for ch in range(4):
        top = a[ch] * (256 - fx) + b[ch] * fx
        bot = c[ch] * (256 - fx) + d[ch] * fx
        single = ((top * (256 - fy) + bot * fy) >> 16) & 255
        split = ((top * (256 - fy) >> 16) + (bot * fy >> 16)) & 255
        h0 = top >> 8
        h1 = bot >> 8
        hsplit = ((h0 * (256 - fy) >> 8) + (h1 * fy >> 8)) & 255
        hsingle = ((h0 * (256 - fy) + h1 * fy) >> 8) & 255
        ans.append((single, split, hsplit, hsingle))
    return [tuple(x[i] for x in ans) for i in range(4)]


def size4(e, src, sw, sh, dw, dh, region=None):
    if region is None:
        region = (0, 0, sw - 1, sh - 1)
    e.put(e.SRC, src)
    e.uc.mem_write(e.DST, b"\xcc" * (dw * dh * 4))
    x, y, x2, y2 = region
    e.custom(SIZE4, e.DST, e.SRC, x, [y, x2, y2, sw, sh, dw, dh])
    return e.pixels(e.DST, dw * dh)


def saido(e, pixels, w, h, value):
    e.put(e.SRC, pixels)
    e.uc.mem_write(e.DST, b"\xcc" * (w * h * 4))
    e.custom(SAIDO, e.DST, e.SRC, 0, [0, w - 1, h - 1, w, w, w, h, value])
    return e.pixels(e.DST, w * h)


def rotation(e, pixels, w, h, angle, fill=0xCC):
    e.put(e.SRC, pixels)
    e.uc.mem_write(e.DST, bytes([fill]) * (w * h * 4))
    e.custom(ROTATION, e.DST, e.SRC, w, [h, w, h, angle])
    return e.pixels(e.DST, w * h)


def rows(p, w):
    return [p[i : i + w] for i in range(0, len(p), w)]


def show(label, p, w):
    print(label)
    for r in rows(p, w):
        print(" ", r)


if __name__ == "__main__":
    e = Engine()
    random.seed(474)
    src = []
    for i in range(16):
        src.append(
            (
                (i * 37 + 11) & 255,
                (i * 73 + 7) & 255,
                (i * 29 + 101) & 255,
                (i * 53 + 23) & 255,
            )
        )
    for sw, sh, dw, dh in [(3, 3, 5, 4), (5, 4, 3, 3), (3, 3, 3, 3), (2, 2, 3, 3)]:
        s = src[: sw * sh]
        print("\nCASE", sw, sh, "->", dw, dh)
        show("SIZE2", bilinear(e, s, sw, sh, dw, dh), dw)
        show("SIZE4", size4(e, s, sw, sh, dw, dh), dw)
    print("\nWEIGHT PROBES")
    for f in [0, 1, 127, 128, 254, 255]:
        p = src[:4]
        out = bilinear(e, p, 2, 2, 2, 1, (0, 0, 100, 0))
        print("f endpoint", f, out)
    print("\nSAIDO")
    p = [(10, 100, 250, 7), (200, 50, 0, 200), (0, 128, 255, 255), (255, 255, 255, 1)]
    for v in [0, 1, 127, 128, 129, 200, 255]:
        print(v, saido(e, p, 2, 2, v))
    print("\nROTATION nearest 3x3")
    p = src[:9]
    for a in [0, 90, 180, 270, 360, -90, 45, -45]:
        try:
            show(str(a), rotation(e, p, 3, 3, a), 3)
        except Exception as ex:
            print(a, type(ex).__name__, ex)
