#!/usr/bin/env python3
"""Function-level Unicorn emulation of IF (0x43e7c0) and RETURN (0x444948) on the real 0.474 SDK code."""

import struct, json, pefile
from common import SDK_EXE, EVAL_TAGS, new_uc
from unicorn import UC_HOOK_MEM_FETCH_UNMAPPED, UC_HOOK_CODE
from collections import deque

last = deque(maxlen=5)
from unicorn.x86_const import (
    UC_X86_REG_ESP,
    UC_X86_REG_EBP,
    UC_X86_REG_EAX,
    UC_X86_REG_EIP,
)

pe = pefile.PE(str(SDK_EXE))
BASE = pe.OPTIONAL_HEADER.ImageBase
IMG = SDK_EXE.read_bytes()
uc = new_uc()
pages = set()
for s in pe.sections:
    v = BASE + s.VirtualAddress
    span = max(s.Misc_VirtualSize, s.SizeOfRawData)
    for p in range((v // 0x1000) * 0x1000, ((v + span) // 0x1000 + 1) * 0x1000, 0x1000):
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
    v = BASE + s.VirtualAddress
    uc.mem_write(v, IMG[s.PointerToRawData : s.PointerToRawData + s.SizeOfRawData])


def _tr(u, a, sz, ud):
    last.append(hex(a))


uc.hook_add(UC_HOOK_CODE, _tr)


def _bad(u, t, a, sz, v, ud):
    print("  fault fetch @", hex(a), "eip=", hex(u.reg_read(UC_X86_REG_EIP)))
    return False


uc.hook_add(UC_HOOK_MEM_FETCH_UNMAPPED, _bad)
STACK = 0x100000
uc.mem_map(STACK, 0x20000)
TOP = STACK + 0x20000 - 0x1000
RET = 0x0F000000
uc.mem_map(RET, 0x1000)
CTX = 0x10000000
uc.mem_map(CTX, 0x20000)
uc.mem_write(0x7E04C4, struct.pack("<I", CTX))
DATA = 0x12000000
uc.mem_map(DATA, 0x10000)
disp = {
    1: 0x41D890,
    2: 0x41D8C0,
    3: 0x41D890,
    4: 0x41D8C0,
    6: 0x41D914,
    7: 0x41D940,
    8: 0x41D914,
    9: 0x41D940,
    11: 0x41D940,
    12: 0x41D940,
    13: 0x41D940,
    14: 0x41D940,
    16: 0x41D744,
    17: 0x41D744,
    18: 0x41D744,
    19: 0x41D85C,
}
for t, a in disp.items():
    uc.mem_write(0x7E0630 + t * 4, struct.pack("<I", a))
for t, a in json.load(EVAL_TAGS.open()).items():
    uc.mem_write(0x798E60 + int(t) * 4, struct.pack("<I", a))


def w32(a, v):
    uc.mem_write(a, struct.pack("<I", v & 0xFFFFFFFF))


w32(0x5B3480, 0x401CCC)
w32(0x5B348C, 0x401780)


def r32(a):
    return struct.unpack("<I", uc.mem_read(a, 4))[0]


def call(addr, args=(), stop=RET):
    esp = TOP - 4 - 4 * len(args)
    for i, a in enumerate(args):
        w32(esp + 4 + 4 * i, a)
    w32(esp, RET)
    uc.reg_write(UC_X86_REG_ESP, esp)
    uc.reg_write(UC_X86_REG_EBP, TOP)
    uc.emu_start(addr, stop, count=500000)
    return uc.reg_read(UC_X86_REG_EAX)


def expr_int64(v):
    return bytes([0x4C]) + struct.pack("<H", 8) + struct.pack("<q", v)


uc.mem_write(DATA + 0x1000, expr_int64(7))
call(0x41D890, [DATA + 0x1000, 11])
print("probe eval INT64(7) =", struct.unpack("<q", uc.mem_read(0x7931C0, 8))[0])


def rec_if(else_pc, endif_pc, elen):
    r = bytearray(0x20)
    r[2] = 1
    struct.pack_into("<II", r, 4, elen, 0)
    struct.pack_into("<II", r, 0x10, else_pc, 0)
    struct.pack_into("<I", r, 0x1C, endif_pc)
    return bytes(r)


def setup(pc, rec, expr):
    uc.mem_write(CTX, b"\0" * 0x20000)
    w32(CTX + 0x8018, DATA + 0x100)
    w32(CTX + 0x801C, DATA + 0x200)
    w32(CTX + 0x8020, DATA + 0x1000)
    w32(CTX + 0x8024, DATA + 0x1800)
    uc.mem_write(DATA + 0x100 + pc, bytes([0]))
    w32(DATA + 0x200 + pc * 4, DATA + 0x300)
    uc.mem_write(DATA + 0x300, rec)
    uc.mem_write(DATA + 0x1000, expr)
    w32(CTX + 0x8010, pc)
    w32(0x7E04D8, pc)


print("== IF: cond in {0, 1, -5}, else=0x2000, endif=0x3000, loop_depth=2 ==")
for cond in (0, 1, -5):
    setup(0x10, rec_if(0x2000, 0x3000, 11), expr_int64(cond))
    uc.mem_write(CTX + 0x550, bytes([2]))
    ret = call(0x43E7C0)
    print(
        f"  cond={cond:3d}: ret={ret:#x} pc={r32(CTX+0x8010):#x} if_depth={uc.mem_read(CTX+0xa,1)[0]} if_pc[0]={r32(CTX+0x4c):#x} endif[0]={r32(CTX+0x14c):#x} loop_snap[0]={uc.mem_read(CTX+0xb,1)[0]}"
    )
print("== IFEND ==")
ret = call(0x43E9CC)
print(f"  ret={ret:#x} if_depth={uc.mem_read(CTX+0xa,1)[0]}")
print("== RETURN: frame depth 1, ret pc 0x2222, same script 5, argc 0 ==")
setup(0x40, bytes(0x20), b"")
uc.mem_write(CTX + 0x24D, bytes([1]))
w32(CTX + 0x2D0, 0x2222)
uc.mem_write(CTX + 0x3D0, struct.pack("<H", 5))
uc.mem_write(CTX + 0x8028, struct.pack("<H", 5))

try:
    ret = call(0x444948, stop=0x444C8D)
except Exception as e:
    print("trace:", list(last))
print("  last ins:", list(last))
print(
    f'  reached task-destroy @0x444c8d; gosub_depth={uc.mem_read(CTX+0x24d,1)[0]} pc={r32(CTX+0x8010):#x} script={struct.unpack("<H", uc.mem_read(CTX+0x8028,2))[0]}'
)
print("== RETURN with depth 0 (no frame) ==")
ret = call(0x444948)
print(
    f"  ret={ret:#x} gosub_depth={uc.mem_read(CTX+0x24d,1)[0]} pc={r32(CTX+0x8010):#x}"
)
