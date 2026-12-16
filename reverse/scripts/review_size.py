#!/usr/bin/env python3
import random
from uc_kernels import Engine, bilinear, bilinear_thread, bilinear_weights, candidates
from unicorn import UC_HOOK_CODE


def nearest(e, src, sw, sh, dw, dh, region=None):
    if region is None:
        region = (0, 0, sw - 1, sh - 1)
    x, y, x2, y2 = region
    e.put(e.SRC, src)
    e.uc.mem_write(e.DST, b"\xcc" * (dw * dh * 4))
    e.uc.mem_write(0x5966F4, b"\x01")

    def stop(uc, a, size, user):
        if a == 0x40FF8F:
            uc.emu_stop()

    h = e.uc.hook_add(UC_HOOK_CODE, stop)
    try:
        e.custom(0x40FC74, e.DST, e.SRC, x, [y, x2, y2, sw, sh, dw, dh])
    finally:
        e.uc.hook_del(h)
    e.custom(0x41D5EC, 0, 0, 0, [])
    return e.pixels(e.DST, dw * dh)


def trunc(a, b):
    return abs(a) // abs(b) * (1 if (a < 0) == (b < 0) else -1)


def nearest_ref(src, sw, sh, dw, dh, r):
    x, y, x2, y2 = r
    sx = trunc(((x2 - x + 1) << 16), dw)
    sy = trunc(((y2 - y + 1) << 16), dh)
    out = []
    for j in range(dh):
        yy = y + ((j * sy) >> 16)
        for i in range(dw):
            xx = x + ((i * sx) >> 16)
            out.append(
                src[yy * sw + xx] if 0 <= xx < sw and 0 <= yy < sh else (0, 0, 0, 0)
            )
    return out


e = Engine()
random.seed(474)
bad = 0
for case in [(2, 2, 3, 3), (3, 3, 5, 4), (5, 4, 3, 3), (4, 4, 3, 5), (5, 5, 5, 5)]:
    sw, sh, dw, dh = case
    src = [(i, 10 + i, 20 + i, 30 + i) for i in range(sw * sh)]
    r = (0, 0, sw - 1, sh - 1)
    a = nearest(e, src, sw, sh, dw, dh, r)
    b = nearest_ref(src, sw, sh, dw, dh, r)
    print("nearest", case, "match", a == b, "actual", a)
for r in [(-1, 0, 1, 1), (0, -1, 1, 1), (0, 0, 2, 1), (0, 0, 1, 2)]:
    src = [
        (10, 20, 30, 40),
        (50, 60, 70, 80),
        (90, 100, 110, 120),
        (130, 140, 150, 160),
    ]
    a = nearest(e, src, 2, 2, 3, 3, r)
    b = nearest_ref(src, 2, 2, 3, 3, r)
    print("nearest region", r, "match", a == b, "actual", a)
for i in range(50):
    sw = random.randint(1, 7)
    sh = random.randint(1, 7)
    dw = random.randint(1, 8)
    dh = random.randint(1, 8)
    x = random.randint(-2, 2)
    y = random.randint(-2, 2)
    x2 = x + random.randint(0, sw + 2)
    y2 = y + random.randint(0, sh + 2)
    src = [tuple(random.randrange(256) for _ in range(4)) for j in range(sw * sh)]
    r = (x, y, x2, y2)
    a = nearest(e, src, sw, sh, dw, dh, r)
    b = nearest_ref(src, sw, sh, dw, dh, r)
    if a != b:
        bad += 1
        print("NEAREST BAD", sw, sh, dw, dh, r, a, b)
        break
print("nearest random bad", bad)
p = [(10, 20, 30, 40), (50, 60, 70, 80), (90, 100, 110, 120), (130, 140, 150, 160)]
bad = 0
for fx in [0, 1, 127, 128, 254, 255]:
    for fy in [0, 1, 127, 128, 254, 255]:
        a = bilinear_weights(e, p, fx, fy)
        b = candidates(p, fx, fy)[3]
        if a != b:
            bad += 1
            print("BILINEAR WEIGHT BAD", fx, fy, a, b)
print("bilinear weight bad", bad)
for case in [(3, 3, 5, 4), (5, 4, 3, 3), (3, 3, 3, 3)]:
    sw, sh, dw, dh = case
    src = [
        (
            (i * 37 + 11) & 255,
            (i * 73 + 7) & 255,
            (i * 29 + 101) & 255,
            (i * 53 + 23) & 255,
        )
        for i in range(sw * sh)
    ]
    a = bilinear(e, src, sw, sh, dw, dh)
    b = bilinear_thread(e, src, sw, sh, dw, dh)
    print(
        "bilinear",
        case,
        "direct",
        a,
        "thread",
        b,
        "different",
        [i for i in range(len(a)) if a[i] != b[i]],
    )
for name, r in [
    ("left", (-100, 0, 100, 0)),
    ("right", (0, 0, 200, 0)),
    ("top", (0, -100, 0, 100)),
    ("bottom", (0, 0, 0, 200)),
]:
    dw, dh = (3, 1) if name in ("left", "right") else (1, 3)
    print(
        "bilinear",
        name,
        bilinear(e, p, 2, 2, dw, dh, r),
        bilinear_thread(e, p, 2, 2, dw, dh, r),
    )
