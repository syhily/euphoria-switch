#!/usr/bin/env python3
"""P0 Unicorn vectors for CGACT TRANSITION2 (kw 33, kernel `0x4363f4`): four layers ID=A, ID2=B,
ID3=mask, ID4=target; SET (`r`) is the blend factor and SET2 the mask-contrast parameter, ID4's
alpha plays no role. Model (from the kernel and its LUT builder `0x436860`, verified here):

  f = 256 - min(SET, 255)                 f == 256 -> copy A;  f <= 1 -> copy B
  T[i] = min((i*SET2)/2 + (SET2/2)*f + f - 128*SET2, 255) + 1          (SET2 == 256: T[i >= SET] = 256, T[1..SET) = 0, T[0] untouched)
  per pixel: factor = T[mask byte 0]; factor <= 1 -> B; else out = B - ((B - A) * factor >> 8) per channel
                                            (arithmetic shift of a signed product), alpha copied from B

`--game` runs the same cases on game/euphoriaHD.exe (kernel through the matcher, image fields +8).
Output `p0_transition2_vectors{_game}.json` and `p0_transition2_vectors_game_diff.json`.
"""

import json
import struct
import sys

from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff

if GAME:
    import game_map
    from uc_cgact_game import GameCGAct

    KERNEL = game_map.game_function(0x4363F4)
    BUILDER = game_map.game_function(0x436860)
    FLAG = GameCGAct.FLAG
    TABLE = game_map.union_displacement(0x767060, lambda c: True)
    _Base = GameCGAct
else:
    from uc_cgact import CGAct as _Base

    KERNEL, BUILDER, FLAG, TABLE = 0x4363F4, 0x436860, 0x7E, 0x767060
SUFFIX = "_game" if GAME else ""


def w32(v):
    return ((v + 0x80000000) & 0xFFFFFFFF) - 0x80000000


def clamp(v, lo=0, hi=255):
    return max(lo, min(hi, v))


def model_lut(setv, set2):
    f = 256 - min(setv, 255)
    if f == 256:
        return [256] * 256
    if set2 == 256:
        return [0 if i < min(setv, 255) else 256 for i in range(256)]
    return [
        min(w32((i * set2) // 2 + (set2 >> 1) * f + f - 128 * set2), 255) + 1
        for i in range(256)
    ]


def model_pixel(a, b, mask_b, setv, set2):
    f = 256 - min(setv, 255)
    if f == 256:
        return tuple(a)
    if f <= 1:
        return tuple(b)
    factor = model_lut(setv, set2)[mask_b]
    if factor <= 1:
        return tuple(b)
    out = []
    for c in range(4):
        d = b[c] - a[c]
        prod = d * factor
        q = prod >> 8
        out.append((b[c] - q) & 0xFF)
    return tuple(out)


class T2(_Base):
    def __init__(self):
        super().__init__()
        self.LAYERS["D"] = 0x13030000


def run(setv, set2, mask, a=(200, 100, 50, 255), b=(50, 60, 70, 255), d_alpha=255):
    c = T2()
    c.setup_layer("A", 2, 2, [a] * 4)
    c.setup_layer("B", 2, 2, [b] * 4)
    c.setup_layer("C", 2, 2, [mask] * 4)
    c.setup_layer("D", 2, 2, [(9, 9, 9, 255)] * 4, alpha=d_alpha)
    args = [(0, b"A"), (1, b"B"), (2, b"C"), (3, b"D"), (5, setv), (33, 1)]
    if set2 is not None:
        args.append((6, set2))
    r = c.command(args)
    return (
        r,
        c.state("D"),
        c.state("A")["pixels"][0],
        c.state("B")["pixels"][0],
        c.state("C")["pixels"][0],
    )


def main():
    out = {
        "roles": {},
        "set_sweep": {},
        "set2_sweep": {},
        "mask_sweep": {},
        "grid": [],
        "grid_model": "exact",
    }
    a, b = (200, 100, 50, 255), (50, 60, 70, 255)
    r, d, pa, pb, pc = run(64, None, (128, 0, 0, 255))
    assert (
        r == 0
        and d["pixels"] == [(164, 91, 55, 255)] * 4
        and d["flag7e"] == 1
        and pa == a
        and pb == b
    ), (r, d)
    r2, d2, _, _, _ = run(64, None, (128, 0, 0, 255), d_alpha=0)
    assert d2["pixels"] == d["pixels"], "ID4 alpha plays no role"
    r3, d3, _, _, _ = run(64, None, (128, 0, 0, 255), d_alpha=128)
    assert d3["pixels"] == d["pixels"]
    r4, d4, _, _, _ = run(64, 0, (128, 0, 0, 255))
    assert d4["pixels"] == d["pixels"], "SET2=0 equals SET2 absent"
    r5, d5, _, _, _ = run(64, 64, (128, 0, 0, 255))
    assert d5["pixels"] == [(200, 100, 50, 255)] * 4
    out["roles"] = {
        "result_layer": "ID4",
        "flag_set": True,
        "A_B_mask_unchanged": True,
        "target_pixels_ignored": True,
        "id4_alpha_ignored": True,
        "set2_0_equals_absent": True,
        "set2_64_gives_A": d5["pixels"][0],
    }
    for setv in (0, 1, 2, 32, 64, 128, 200, 254, 255, 256, 300):
        _, d, _, _, _ = run(setv, None, (128, 0, 0, 255))
        out["set_sweep"][str(setv)] = d["pixels"][0]
    for set2 in (0, 1, 32, 64, 128, 200, 255, 256):
        _, d, _, _, _ = run(64, set2, (128, 0, 0, 255))
        out["set2_sweep"][str(set2)] = d["pixels"][0]
    for m in (0, 1, 32, 64, 127, 128, 200, 255):
        _, d, _, _, _ = run(64, 128, (m, 0, 0, 255))
        out["mask_sweep"][str(m)] = d["pixels"][0]
    checked = 0
    for setv in (-50, -1, 0, 1, 7, 64, 128, 199, 255, 256):
        for set2 in (None, 0, 3, 64, 128, 255, 256, 300):
            for m in (0, 5, 64, 128, 200, 255):
                for a_, b_ in (
                    (a, b),
                    ((0, 0, 0, 255), (255, 255, 255, 255)),
                    ((10, 200, 30, 128), (240, 20, 220, 7)),
                ):
                    _, d, _, _, _ = run(setv, set2, (m, 0, 0, 255), a_, b_)
                    want = model_pixel(a_, b_, m, setv, set2 if set2 is not None else 0)
                    assert d["pixels"][0] == want, (
                        setv,
                        set2,
                        m,
                        a_,
                        b_,
                        d["pixels"][0],
                        want,
                    )
                    out["grid"].append(
                        {
                            "set": setv,
                            "set2": set2,
                            "mask": m,
                            "a": list(a_),
                            "b": list(b_),
                            "out": list(d["pixels"][0]),
                        }
                    )
                    checked += 1
    out["lut"] = []
    c = T2()
    c.setup_layer("A", 2, 2, [a] * 4)
    c.setup_layer("B", 2, 2, [b] * 4)
    c.setup_layer("C", 2, 2, [(0, 0, 0, 255)] * 4)
    c.setup_layer("D", 2, 2, [(9, 9, 9, 255)] * 4)
    layers = [(0, b"A"), (1, b"B"), (2, b"C"), (3, b"D"), (33, 1)]
    for setv, set2 in (
        (1, 1),
        (1, 256),
        (64, 64),
        (64, 300),
        (128, 3),
        (200, 255),
        (-1, 64),
        (-50, 300),
    ):
        args = layers + [(5, setv)] + ([] if set2 is None else [(6, set2)])
        c.command(args)
        table = list(struct.unpack("<256i", c.u.mem_read(TABLE, 1024)))
        want = model_lut(setv, set2 if set2 is not None else 0)
        assert table == want, (setv, set2, table[:8], want[:8])
        out["lut"].append(
            {
                "set": setv,
                "set2": set2 if set2 is not None else 0,
                "entries": table[:4] + [table[i] for i in (63, 127, 199, 255)],
            }
        )
    dst = EVIDENCE_ROOT / f"p0_transition2_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    if GAME:
        write_diff(
            "p0_transition2_vectors",
            out,
            {"kernel": KERNEL, "builder": BUILDER, "table": TABLE},
        )
    print(
        f"p0 transition2 vectors: roles + 3 sweeps + {checked}-case grid passed -> {dst}"
    )


if __name__ == "__main__":
    main()
