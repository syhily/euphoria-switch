#!/usr/bin/env python3
import struct, json
from pathlib import Path
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_EAX
from common import SDK_EXE, EVIDENCE_ROOT, new_uc

pe = __import__("pefile").PE(str(SDK_EXE))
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
    uc.mem_write(
        BASE + s.VirtualAddress,
        IMG[s.PointerToRawData : s.PointerToRawData + s.SizeOfRawData],
    )
STACK = 0x100000
uc.mem_map(STACK, 0x20000)
TOP = STACK + 0x20000 - 0x1000
RET = 0x0F000000
uc.mem_map(RET, 0x1000)
DEST = 0x10000000
SRC = 0x10100000
uc.mem_map(DEST, 0x10000)
uc.mem_map(SRC, 0x10000)


def call(addr, args):
    esp = TOP
    for a in reversed(args):
        esp -= 4
        uc.mem_write(esp, struct.pack("<I", a & 0xFFFFFFFF))
    esp -= 4
    uc.mem_write(esp, struct.pack("<I", RET))
    uc.reg_write(UC_X86_REG_ESP, esp)
    uc.reg_write(UC_X86_REG_EBP, TOP)
    uc.emu_start(addr, RET, count=2000000)


call(0x453650, [])
esp = TOP - 0x100
uc.mem_write(esp, struct.pack("<I", RET))
uc.reg_write(UC_X86_REG_ESP, esp)
uc.emu_start(0x458CD5, 0x458D50, count=50000000)


def t1(d, s):
    return struct.unpack("<H", uc.mem_read(0x60EA7E + (d << 10) + s * 2, 2))[0]


def t2(a, s):
    return struct.unpack("<H", uc.mem_read(0x767460 + (a << 9) + s * 2, 2))[0]


def i32(v):
    v &= 0xFFFFFFFF
    return v - (1 << 32) if v >> 31 else v


def run_kernel(kernel, dst, src, S):
    uc.mem_write(DEST, bytes(dst))
    uc.mem_write(SRC, bytes(src))
    call(kernel, [DEST, SRC, S, 4])
    return tuple(uc.mem_read(DEST, 4))


def model(dst, src, S):
    Ad, As = dst[3], src[3]
    aout = (Ad + (((As - t1(Ad, As)) * S) >> 8)) & 255
    w = t2(aout, As) * S
    out = []
    for i in range(3):
        delta = src[i] - dst[i]
        math = ((delta * w) >> 16) + dst[i]
        wrapped = (i32(delta * w) >> 16) + dst[i]
        out.append((math & 255, wrapped & 255))
    return {"aout": aout, "t2": t2(aout, As), "w": w, "models": out}


cases = []
for S, dst, src in (
    (256, (1, 2, 3, 1), (255, 254, 253, 255)),
    (4096, (1, 2, 3, 1), (255, 254, 253, 255)),
    (65535, (2, 2, 2, 2), (255, 254, 253, 1)),
):
    official = run_kernel(0x402514, dst, src, S)
    m = model(dst, src, S)
    cases.append(
        {
            "S": S,
            "dst": dst,
            "src": src,
            "official": official,
            "model": m,
            "matches_wrapped": all(official[i] == m["models"][i][1] for i in range(3)),
            "matches_math": all(official[i] == m["models"][i][0] for i in range(3)),
        }
    )
for c in cases:
    assert c["matches_math"] and c["matches_wrapped"], c
assert max(abs(c["src"][0] - c["dst"][0]) * c["model"]["w"] for c in cases) > 2**31


def run_dual(dst, src, D, S):
    uc.mem_write(DEST, bytes(dst))
    uc.mem_write(SRC, bytes(src))
    call(0x402340, [DEST, SRC, D, S, 4])
    return tuple(uc.mem_read(DEST, 4))


dual = run_dual((50, 60, 70, 255), (200, 100, 50, 255), 256, 256)
out = {"scalar_alpha": cases, "dual_probe": dual}
with (EVIDENCE_ROOT / "merge_overflow_vectors.json").open("w") as f:
    json.dump(out, f, indent=2)
print(json.dumps(out, indent=2))
print("MERGE overflow vectors completed")
