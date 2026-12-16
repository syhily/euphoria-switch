#!/usr/bin/env python3
import struct, pefile
from common import SDK_EXE, new_uc
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import *


def run(src, w, h, deltas, set99=False):
    pe = pefile.PE(str(SDK_EXE))
    BASE = pe.OPTIONAL_HEADER.ImageBase
    IMG = SDK_EXE.read_bytes()
    uc = new_uc()
    pages = set()
    for s in pe.sections:
        v = BASE + s.VirtualAddress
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
        uc.mem_map(a, b - a)
    for s in pe.sections:
        uc.mem_write(
            BASE + s.VirtualAddress,
            IMG[s.PointerToRawData : s.PointerToRawData + s.SizeOfRawData],
        )
    STACK = 0x100000
    uc.mem_map(STACK, 0x20000)
    TOP = STACK + 0x20000 - 0x1000
    RET = 0xF000000
    uc.mem_map(RET, 0x1000)
    LAYER = 0x10000000
    IMG = 0x10001000
    OLD = 0x10002000
    NEW = 0x10003000
    uc.mem_map(LAYER, 0x10000)

    def p32(a, v):
        uc.mem_write(a, struct.pack("<I", v & 0xFFFFFFFF))

    def ret(eax=0):
        esp = uc.reg_read(UC_X86_REG_ESP)
        dst = struct.unpack("<I", uc.mem_read(esp, 4))[0]
        uc.reg_write(UC_X86_REG_ESP, esp + 4)
        uc.reg_write(UC_X86_REG_EIP, dst)
        uc.reg_write(UC_X86_REG_EAX, eax)

    def code(uc, a, size, user):
        if a == 0x408320 or a == 0x45F3DF:
            ret()
        elif a == 0x45F17C:
            ret(NEW)

    uc.hook_add(UC_HOOK_CODE, code)
    p32(0x5B3488, 0x4019A0)
    p32(0x5B348C, 0x401780)
    uc.mem_write(OLD, b"".join(bytes(p) for p in src))
    p32(LAYER + 0x34, IMG)
    p32(IMG + 0x70, w)
    p32(IMG + 0x74, h)
    p32(IMG + 0x90, OLD)
    if set99:
        uc.mem_write(IMG + 0x99, b"\x01")
    x, x2, y, y2 = deltas
    args = [0, 0, 0, x, x2, y, y2]
    esp = TOP
    for a in reversed(args):
        esp -= 4
        p32(esp, a)
    esp -= 4
    p32(esp, RET)
    uc.reg_write(UC_X86_REG_ESP, esp)
    uc.reg_write(UC_X86_REG_EBP, TOP)
    uc.reg_write(UC_X86_REG_EAX, LAYER)
    uc.reg_write(UC_X86_REG_EDX, LAYER)
    uc.reg_write(UC_X86_REG_ECX, 0)
    uc.emu_start(0x437019, RET, count=1000000)
    nw, nh = struct.unpack("<II", uc.mem_read(IMG + 0x70, 8))
    out = [tuple(uc.mem_read(NEW + i * 4, 4)) for i in range(nw * nh)]
    return (
        out,
        nw,
        nh,
        struct.unpack("<I", uc.mem_read(IMG + 0x90, 4))[0],
        uc.mem_read(IMG + 0x99, 1)[0],
    )


def ref(src, w, h, d):
    x, x2, y, y2 = d
    nw = w + x + x2
    nh = h + y + y2
    out = [(128, 128, 128, 0)] * (nw * nh)
    sx0 = max(-x, 0)
    sy0 = max(-y, 0)
    dx0 = max(x, 0)
    dy0 = max(y, 0)
    sx1 = min(w - 1 + x2, w - 1)
    sy1 = min(h - 1 + y2, h - 1)
    for sy in range(sy0, sy1 + 1):
        for sx in range(sx0, sx1 + 1):
            out[(dy0 + sy - sy0) * nw + dx0 + sx - sx0] = src[sy * w + sx]
    return out, nw, nh


src = [(i, 10 + i, 20 + i, 30 + i) for i in range(16)]
cases = [
    ("right/bottom", src[:4], 2, 2, (0, 2, 0, 1)),
    ("left/top", src[:4], 2, 2, (1, 0, 1, 0)),
    ("crop left/top", src[:9], 3, 3, (-1, 0, -1, 0)),
    ("crop right/bottom", src[:9], 3, 3, (0, -1, 0, -1)),
    ("mixed", src, 4, 4, (1, -2, -1, 1)),
    ("zero", src[:4], 2, 2, (0, 0, 0, 0)),
]
for name, s, w, h, d in cases:
    out, nw, nh, ptr, flag = run(s, w, h, d, True)
    expected, ew, eh = ref(s, w, h, d)
    print(
        name,
        "size",
        nw,
        nh,
        "match",
        out == expected and (nw, nh) == (ew, eh),
        "ptr",
        hex(ptr),
        "flag99",
        flag,
        "pixels",
        out,
    )
