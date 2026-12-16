import math
from uc_kernels import Engine, rotation


def tr(a, b):
    return abs(a) // abs(b) * (1 if (a < 0) == (b < 0) else -1)


def ref(src, w, h, angle):
    a = angle % 360 if angle >= 0 else -((-angle) % 360)
    if a < 0:
        return None
    th = a * 3.1415926535 / 180
    co = math.cos(th)
    si = math.sin(th)
    s = math.trunc(65536 * si)
    c = math.trunc(65536 * co)
    cx = w // 2
    cy = h // 2
    if a == 0:
        return src[:]
    if a == 180:
        return [src[(h - 1 - y) * w + (w - 1 - x)] for y in range(h) for x in range(w)]
    p0 = [math.trunc(cx - co * cx + si * cy), math.trunc(cy - si * cx - co * cy)]
    p1 = [
        math.trunc((w - cx - 1) * co + cx + si * cy),
        math.trunc((w - cx - 1) * si + cy - co * cy),
    ]
    p2 = [
        math.trunc((w - cx - 1) * co + cx - si * (h - cy - 1)),
        math.trunc((w - cx - 1) * si + cy + co * (h - cy - 1)),
    ]
    p3 = [
        math.trunc(cx - co * cx - si * (h - cy - 1)),
        math.trunc(cy - si * cx + co * (h - cy - 1)),
    ]

    def A(q):
        return q[0] + 1 + tr((h - q[1]) * (-s), c)

    def B(q):
        return q[0] + 1 + tr((-q[1] * c + h * c), s)

    def C(q):
        return q[0] + 2 + tr((h - q[1]) * (-s), c)

    def D(q):
        return q[0] + 2 + tr((-q[1] * c + h * c), s)

    out = bytearray([204]) * (w * h * 4 + 4 * w + 64)
    source = bytearray().join(bytes(p) for p in src)
    bx = cx * 65536 + s * cy - c * cx
    by = cy * 65536 - cx * s - cy * c
    for y in range(h):
        if a in (90, 270):
            start = max(w // 2 - h // 2, 0)
            end = min(w // 2 + h // 2, w - 1)
            pair = []
        elif a < 90:
            start = max(C(p0), D(p2))
            end = min(B(p0), A(p2))
            pair = [p0, p2]
        elif a < 180:
            start = max(C(p1), D(p3))
            end = min(B(p1), A(p3))
            pair = [p1, p3]
        elif a < 270:
            start = max(D(p0), C(p2))
            end = min(A(p0), B(p2))
            pair = [p0, p2]
        else:
            start = max(D(p1), C(p3))
            end = min(A(p1), B(p3))
            pair = [p1, p3]
        start = max(start, 0)
        end = min(end, w - 1)
        row = y * w * 4
        cur = row + start * 4
        out[row:cur] = b"\0" * (start * 4)
        for x in range(start, end):
            sx = (bx + c * x) >> 16
            sy = (by + s * x) >> 16
            if 0 <= sx < w and 0 <= sy < h:
                out[cur : cur + 4] = source[(sy * w + sx) * 4 : (sy * w + sx + 1) * 4]
            cur += 4
        out[cur : cur + (w - end) * 4] = b"\0" * ((w - end) * 4)
        bx -= s
        by += c
        for p in pair:
            p[1] += 1
    return [tuple(out[i : i + 4]) for i in range(0, w * h * 4, 4)]


if __name__ == "__main__":
    from run_rotation_vectors import SIZES, ANGLES, source

    for w, h in SIZES:
        src = source(w, h)
        for a in ANGLES:
            actual = rotation(Engine(), src, w, h, a, fill=204)
            expected = ref(src, w, h, a)
            if expected is None:
                dif = (
                    []
                    if all(x == (204, 204, 204, 204) for x in actual)
                    else ["negative wrote"]
                )
            else:
                dif = [
                    (i, actual[i], expected[i])
                    for i in range(w * h)
                    if actual[i] != expected[i]
                ]
            if dif:
                print("BAD", w, h, a, len(dif), dif[:3])
