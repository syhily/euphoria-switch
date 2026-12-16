#!/usr/bin/env python3
"""Golden from the real 0.474 kernels + diff against a Python port of yu-gfx merge.rs."""

import sys, struct, pefile, json
from common import SDK_EXE, EVIDENCE_ROOT, new_uc
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_EAX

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
STACK = 0x100000
uc.mem_map(STACK, 0x20000)
TOP = STACK + 0x20000 - 0x1000
RET = 0x0F000000
uc.mem_map(RET, 0x1000)
DEST = 0x10000000
SRC = 0x10100000
uc.mem_map(DEST, 0x10000)
uc.mem_map(SRC, 0x10000)
esp = TOP - 4
uc.mem_write(esp, struct.pack("<I", RET))
uc.reg_write(UC_X86_REG_ESP, esp)
uc.reg_write(UC_X86_REG_EBP, TOP)
uc.emu_start(0x453650, RET, count=50000000)
esp = TOP - 0x100
uc.mem_write(esp, struct.pack("<I", RET))
uc.reg_write(UC_X86_REG_ESP, esp)
uc.emu_start(0x458CD5, 0x458D50, count=50000000)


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


def run(kernel, dst, src, args=()):
    uc.mem_write(DEST, bytes(dst) * 2)
    uc.mem_write(SRC, bytes(src) * 2)
    call(kernel, [DEST, SRC, *args, 8])
    return bytes(uc.mem_read(DEST, 4))


T1 = 0x60EA7E
T2 = 0x767460


def t1(d, s):
    return struct.unpack("<H", uc.mem_read(T1 + (d << 10) + s * 2, 2))[0]


def t2(a, s):
    return struct.unpack("<H", uc.mem_read(T2 + (a << 9) + s * 2, 2))[0]


print(
    "T1[255,255]=",
    t1(255, 255),
    "T1[200,100]=",
    t1(200, 100),
    "T1[1,1]=",
    t1(1, 1),
    "T1[255,1]=",
    t1(255, 1),
    "T1[1,255]=",
    t1(1, 255),
)
print(
    "T2[255,255]=",
    t2(255, 255),
    "T2[1,255]=",
    t2(1, 255),
    "T2[128,255]=",
    t2(128, 255),
    "T2[0,5]=",
    t2(0, 5),
    "T2[2,1]=",
    t2(2, 1),
)


def t_tbl(la, ua):
    return (la * ua) // 255


def u_tbl(a, j):
    return (j * 256 // a) if a >= 1 else 0


def ours_merge(lp, up, src_la=256):
    la, ua = lp[3], up[3]
    if ua == 0:
        return lp
    t = t_tbl(la, ua)
    w = ((ua - t) * src_la) >> 8
    a_out = max(0, min(255, la + w))
    uw = u_tbl(a_out, ua)
    prod = uw * src_la
    out = []
    for c in range(3):
        delta = up[c] - lp[c]
        v = lp[c] + ((delta * prod) >> 16)
        out.append(max(0, min(255, v)))
    return (*out, a_out)


def cdiv(a, b):
    q = abs(a) // abs(b)
    return q if (a < 0) == (b < 0) else -q


def ours_merge2(lp, up, src_la=256, dst_la=256):
    la, ua = lp[3], up[3]
    a1 = (la * dst_la) >> 8
    t = ((ua + 1) * a1) >> 8
    w = (((ua) - t) * src_la) >> 8
    a_out = max(0, min(255, a1 + w))
    den = a_out + 1
    out = []
    for c in range(3):
        delta = ((up[c] - lp[c]) * src_la) >> 8
        v = lp[c] + cdiv(delta * ua, den)
        out.append(max(0, min(255, v)))
    return (*out, a_out)


alphas = [0, 1, 2, 3, 7, 63, 64, 100, 127, 128, 129, 200, 254, 255]
colors = [
    ((50, 60, 70), (200, 100, 50)),
    ((0, 0, 0), (255, 255, 255)),
    ((255, 255, 255), (0, 0, 0)),
    ((10, 10, 10), (11, 11, 11)),
    ((123, 45, 200), (9, 250, 100)),
]
rows = []
mism = 0
total = 0
for dc, sc in colors:
    for ad in alphas:
        for as_ in alphas:
            dst = (*dc, ad)
            src = (*sc, as_)
            r = tuple(run(0x4025E4, dst, src))
            o = ours_merge(dst, src)
            total += 1
            if r != o:
                mism += 1
            rows.append(("MERGE", dst, src, r, o, r == o))
print(f"MERGE: {total} cases, mismatches vs ours: {mism}")
byclass = {}
for k, d, s, r, o, ok in rows:
    if not ok:
        cls = "alpha" if r[3] != o[3] else "color"
        byclass.setdefault(cls, []).append((d, s, r, o))
for cls, lst in byclass.items():
    print(f"  {cls}: {len(lst)}; samples:")
    for x in lst[:8]:
        print("    dst", x[0], "src", x[1], "official", x[2], "ours", x[3])
m2 = []
mism2 = 0
total2 = 0
for dc, sc in colors:
    for ad in alphas:
        for as_ in alphas:
            for D, S in [
                (256, 256),
                (256, 128),
                (128, 256),
                (128, 128),
                (200, 100),
                (100, 200),
            ]:
                dst = (*dc, ad)
                src = (*sc, as_)
                r = tuple(run(0x402340, dst, src, args=(D, S)))
                o = ours_merge2(dst, src, S, D)
                total2 += 1
                if r != o:
                    mism2 += 1
                    m2.append(("dual", dst, src, D, S, r, o))
            for D in [256, 200, 128, 64, 1]:
                r = tuple(run(0x402444, dst, src, args=(D,)))
                o = ours_merge2(dst, src, 256, D)
                total2 += 1
                if r != o:
                    mism2 += 1
                    m2.append(("dst-only", dst, src, D, 256, r, o))
            for S in [256, 200, 128, 64, 1]:
                r = tuple(run(0x402514, dst, src, args=(S,)))
                o = ours_merge(dst, src, S)
                total2 += 1
                if r != o:
                    mism2 += 1
                    m2.append(("MERGE-alpha", dst, src, 256, S, r, o))
print(f"MERGE2 (0x402444, D,S): {total2} cases, mismatches vs ours: {mism2}")


def cls(x):
    k, d, sr, D, S, r, o = x
    return (k, "alpha" if r[3] != o[3] else "color", "Ad0" if d[3] == 0 else "Ad>0")


from collections import Counter

print(Counter(cls(x) for x in m2))
from collections import Counter

print(Counter(x[0] for x in m2))
for x in [y for y in m2 if y[0] != "MERGE-alpha"][:10] + [
    y for y in m2 if y[0] == "MERGE-alpha"
][:6]:
    print(
        "   ",
        x[0],
        "dst",
        x[1],
        "src",
        x[2],
        "D",
        x[3],
        "S",
        x[4],
        "official",
        x[5],
        "ours",
        x[6],
    )
with (EVIDENCE_ROOT / "merge_golden.tsv").open("w") as f:
    f.write("kernel\tpath\tdst_rgba\tsrc_rgba\tD\tS\tofficial_rgba\tours_rgba\tmatch\n")
    for k, d, sr, r, o, ok in rows:
        f.write(f"0x4025e4\tMERGE(S=256)\t{d}\t{sr}\t256\t256\t{r}\t{o}\t{int(ok)}\n")
    for k, d, sr, D, S, r, o in m2:
        kp = {"dual": "0x402340", "dst-only": "0x402444", "MERGE-alpha": "0x402514"}[k]
        f.write(f"{kp}\t{k}\t{d}\t{sr}\t{D}\t{S}\t{r}\t{o}\t0\n")
json.dump(
    {
        "merge_mismatch": mism,
        "merge_total": total,
        "merge2_mismatch": mism2,
        "merge2_total": total2,
        "merge2_samples": [
            (k, list(a), list(b), c, d, list(e), list(f))
            for k, a, b, c, d, e, f in m2[:60]
        ],
        "merge_samples": [
            (list(d), list(s), list(r), list(o)) for k, d, s, r, o, ok in rows if not ok
        ][:40],
    },
    (EVIDENCE_ROOT / "merge_golden.json").open("w"),
    indent=1,
)
