#!/usr/bin/env python3
"""Integer reference of the YU-RIS 0.474 CPU compositor blend kernels (RE-EUPHORIA.md §8.2).

Every per-pixel number the compositor can produce for one source pixel over one destination
pixel, derived from the kernel disassembly and pinned by `cpu_blend_grid.tsv` / `cpu_blend_rows.tsv`
(run_cpu_blend_grid.py). The port's yu-gfx::surface::composite mirrors this file.

Layer kinds (node +0x7E flag7e, +0x78 alpha A as a signed 16-bit raw value):
  opaque (flag7e = 0)   -> table 0x787560, slot A>>8: kernel(dst, src, A, count)
  per-pixel (flag7e = 1) -> table 0x787600, slot A>>8: kernel(dst, src, A, count)
A == 0 never schedules a job at all.  A >= 256 selects the "full effect" slot.

Row shape (every kernel is called once per row with count = width*4):
  head  : Normal kernels only - scalar pixels until the dst pointer is 8-byte aligned
  main  : MMX over pixel pairs from the (aligned) row start
  tail  : scalar pixel when count % 8 == 4
The scalar and MMX paths round differently, so a pixel's result depends on its path.
"""
import csv
import json
import sys
from pathlib import Path

EVIDENCE = Path(__file__).resolve().parents[1] / "evidence"

SAT = lambda v: 0 if v < 0 else (255 if v > 255 else v)
HI = lambda a, b: (a * b) >> 16  # pmulhuw


def table(mode, d, s):
    """64K lookup tables (built at start-up): multiply/screen/exclusion floor, lighten/darken min/max."""
    p = d * s // 255
    if mode == 3:
        return p
    if mode == 5:
        return d + s - p
    if mode == 6:
        return max(d, s)
    if mode == 7:
        return min(d, s)
    if mode == 8:
        return abs(d - s)
    if mode == 9:
        return d + s - 2 * p
    if mode == 4:
        return 0 if (d, s) == (0, 0) else (255 if d == 0 else min(255, s * 255 // d))
    raise ValueError(mode)


def scalar_lerp(d, t, eff):
    return d + ((t - d) * eff >> 8)  # sarl


def mmx_normal_opaque(d, s, a):
    """0x4012a8: A<128 -> d+((s-d)*A>>8); A==128 -> pavgb (d+s+1)>>1; A>128 -> s+((d-s)*(256-A)>>8)."""
    if a < 128:
        return d + ((s - d) * a >> 8)
    if a == 128:
        return (d + s + 1) >> 1
    return s + ((d - s) * (256 - a) >> 8)


def mmx_normal_pixel(d, s, sa, a):
    """0x4020d4 (A>=256) / 0x401d8c (A<256): all four channels; src RED leaks into each through the
    packed factor (sa<<8)|R.  A<256 first folds the layer alpha into e = (A*sa)>>8 and shifts the
    source words by 8 instead."""
    r = s[2]
    if a >= 256:
        f = (sa << 8) | r
        return [SAT(HI(s[c], f) + HI(d[c], f ^ 0xFF00)) for c in range(4)]
    e = (a * sa) >> 8
    return [SAT(HI(s[c] << 8, e) + HI(d[c] << 8, e ^ 0xFF)) for c in range(4)]


def screen_full_mmx(d, s, carry):
    """0x402840: out = sat(d + max(0, s - P)) with P = hi16(word * s); word = (d<<8)|lo(prev P)
    for B and R (mm0/mm2 hold the previous pair's products), (d<<8) for G and A."""
    prev = carry if carry is not None else [0, 0, 0, 0]
    words = [(d[0] << 8) | (prev[0] & 0xFF), d[1] << 8, (d[2] << 8) | (prev[1] & 0xFF), d[3] << 8]
    prod = [HI(words[c], s[c]) for c in range(4)]
    out = [SAT(d[c] + max(0, s[c] - prod[c])) for c in range(4)]
    return out, prod


def blend(mode, d, s, a, flag7e, mmx, carry=None):
    """d, s: [B, G, R, A]; a: raw layer alpha; flag7e: layer kind; mmx: pixel takes the MMX path;
    carry: Screen full-effect pair state ([P0, P1] 4-word lists) that the MMX loop never clears."""
    if a <= 0:
        return list(d)
    full = a >= 256
    sa = s[3]
    if mode == 0:
        if not flag7e:
            if full:
                return list(s)  # 0x401780: copy all four bytes
            return [mmx_normal_opaque(d[c], s[c], a) if mmx else d[c] + ((s[c] - d[c]) * a >> 8) for c in range(4)]
        if mmx:
            return mmx_normal_pixel(d, s, sa, a)
        eff = (sa + 1) if full else (((sa * a) >> 8 & 0xFF) + 1)
        out = list(d)
        for c in range(3):
            out[c] = d[c] + ((s[c] - d[c]) * eff >> 8)
        return out
    if mode == 1:  # Add: table 0x665c60[d+s] = min(d+s,255)
        if not flag7e:
            if full:
                return [SAT(d[c] + s[c]) for c in range(4)]
            if mmx:
                return [SAT(d[c] + (s[c] * a >> 8)) for c in range(4)]
            return [scalar_lerp(d[c], min(255, d[c] + s[c]), a) for c in range(4)]
        eff = (sa + 1) if full else ((sa + 1) * a >> 8)
        return [scalar_lerp(d[c], min(255, d[c] + s[c]), eff) for c in range(3)] + [d[3]]
    if mode == 2:  # Subtract: src - dst clamped at zero (MMX full: psubusb)
        t = [max(0, s[c] - d[c]) for c in range(4)]
        if not flag7e:
            eff = 256 if full else a
            return [scalar_lerp(d[c], t[c], eff) for c in range(4)]
        eff = (sa + 1) if full else ((sa + 1) * a >> 8)
        return [scalar_lerp(d[c], t[c], eff) for c in range(3)] + [d[3]]
    if mode == 3:  # Multiply: MMX full effect is d*(s+1)>>8 (pmulhuw, +1 bias), alpha included
        if not flag7e:
            if full:
                return [d[c] * (s[c] + 1) >> 8 for c in range(4)]
            return [scalar_lerp(d[c], table(3, d[c], s[c]), a) for c in range(4)]
        eff = (sa + 1) if full else ((sa + 1) * a >> 8)
        return [scalar_lerp(d[c], table(3, d[c], s[c]), eff) for c in range(3)] + [d[3]]
    if mode == 5:  # Screen
        if not flag7e:
            if full:
                if not mmx:
                    return [table(5, d[c], s[c]) for c in range(4)]
                return screen_full_mmx(d, s, carry)[0]
            return [scalar_lerp(d[c], table(5, d[c], s[c]), a) for c in range(4)]
        eff = (sa + 1) if full else ((sa + 1) * a >> 8)
        return [scalar_lerp(d[c], table(5, d[c], s[c]), eff) for c in range(3)] + [d[3]]
    if mode in (4, 6, 7, 8, 9):  # Divide / Lighten / Darken (full: pmaxub/pminub) / Difference / Exclusion: byte loops, alpha included
        if not flag7e:
            eff = 256 if full else a
            if mode == 8 and not full:
                # 0x415acc scales the delta through a 16-bit table (0x5ce67e): truncation toward zero,
                # unlike the sarl of every other scalar kernel.
                return [d[c] + int((table(mode, d[c], s[c]) - d[c]) * a / 256) for c in range(4)]
            return [scalar_lerp(d[c], table(mode, d[c], s[c]), eff) for c in range(4)]
        eff = (sa + 1) if full else ((sa + 1) * a >> 8)
        return [scalar_lerp(d[c], table(mode, d[c], s[c]), eff) for c in range(3)] + [d[3]]
    raise ValueError(mode)


def row_paths(dst_off, count, head):
    """Per pixel: True when the MMX path is taken. dst_off = byte offset of the row from an 8-aligned
    base.  head=True (Normal kernels 0x4012a8/0x401d8c/0x4020d4): scalar pixels until the dst pointer is
    8-byte aligned.  head=False (every other MMX kernel): pairs start at the row start.  Both end
    with a scalar pixel when count % 8 == 4."""
    paths = []
    p, n = dst_off, count
    while n > 0:
        if (head and p % 8) or n < 8:
            paths.append(False)
            p += 4
            n -= 4
        else:
            paths.extend((True, True))
            p += 8
            n -= 8
    return paths


def blend_row(mode, dst, src, a, flag7e, dst_off):
    """Apply `blend` over one kernel call (a row): dst/src are pixel lists, dst_off the byte offset
    of the row from the 8-aligned buffer base.  Returns the output pixel list."""
    paths = row_paths(dst_off, len(dst) * 4, head=(mode == 0))
    out = []
    carry = [[0, 0, 0, 0], [0, 0, 0, 0]]
    slot = 0
    for d, s, mmx in zip(dst, src, paths):
        if mode == 5 and a >= 256 and not flag7e and mmx:
            o, prod = screen_full_mmx(d, s, carry[slot])
            carry[slot] = prod
        else:
            o = blend(mode, d, s, a, flag7e, mmx)
        if mmx:
            slot ^= 1
        out.append(list(o))
    return out


def load_tsv(name):
    raw = list(csv.reader(open(EVIDENCE / name), delimiter="\t"))
    return [list(map(int, r)) for r in raw[1:]]


def check_grid():
    """Every cell of cpu_blend_grid.tsv (2x2 group: MMX path for every pixel) must reproduce."""
    rows = load_tsv("cpu_blend_grid.tsv")
    bad = 0
    for r in rows:
        mode, dst, src, a, sa, f7e, *out = r
        got = blend(mode, [dst] * 3 + [255], [src] * 3 + [sa], a, f7e, True)
        if got != out:
            bad += 1
            if bad <= 10:
                print("grid mismatch", r, got)
    print(f"cpu_blend_grid: {bad} mismatches of {len(rows)}")
    return bad


def check_rows():
    """Every row of cpu_blend_rows.tsv (7x5 group, 5x4 source at (1,1)) must reproduce through
    blend_row, i.e. head/tail scalar pixels and the Screen pair carry included."""
    rows = load_tsv("cpu_blend_rows.tsv")
    meta = json.load(open(EVIDENCE / "cpu_blend_rows.json"))
    W, H = meta["group"]
    SW, SH, SX, SY = meta["src"]
    cells = {}
    for mode, a, f7e, x, y, *rest in rows:
        cells.setdefault((mode, a, f7e), {}).setdefault(y, {})[x] = rest
    bad = n = 0
    for (mode, a, f7e), by_y in sorted(cells.items()):
        for y, pxs in by_y.items():
            xs = list(range(SX, SX + SW))
            got = blend_row(mode, [pxs[x][:4] for x in xs], [pxs[x][4:8] for x in xs], a, f7e, (y * W + SX) * 4)
            for x, g in zip(xs, got):
                n += 1
                if g != pxs[x][8:12]:
                    bad += 1
                    if bad <= 10:
                        print("rows mismatch", (mode, a, f7e, x, y), pxs[x][8:12], g)
    print(f"cpu_blend_rows: {bad} mismatches of {n}")
    return bad


def check_capture():
    """cpu_blend_capture.tsv: the yu-engine blend scenario. 4-wide rows take the MMX path, the 1-wide
    rows are scalar tail pixels (count 4 < 8)."""
    rows = load_tsv("cpu_blend_capture.tsv")
    bad = n = 0
    for w, mode, a, f7e, x, *rest in rows:
        d, s, out = rest[0:4], rest[4:8], rest[8:12]
        got = blend_row(mode, [d], [s], a, f7e, 0)[0] if w == 1 else blend(mode, d, s, a, f7e, True)
        n += 1
        if got != out:
            bad += 1
            if bad <= 10:
                print("capture mismatch", (w, mode, a, f7e, x), out, got)
    print(f"cpu_blend_capture: {bad} mismatches of {n}")
    return bad


if __name__ == "__main__":
    sys.exit(1 if check_grid() + check_rows() + check_capture() else 0)
