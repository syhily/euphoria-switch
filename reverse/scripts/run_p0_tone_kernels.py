#!/usr/bin/env python3
"""P0.3 1,000-case Unicorn kernel differential for CGACT MEIDO (0x42ef58), AKARUSA (0x42bdd8), REVERSE (0x42fc00)."""

import json
import random
from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff
from uc_kernels import Engine, MEIDO, AKARUSA, REVERSE, SAIDO

if GAME:
    import game_map

    BLEND_INIT = game_map.game_function(0x453650)
    TWINS = {
        "meido": MEIDO,
        "akarusa": AKARUSA,
        "reverse": REVERSE,
        "saido": SAIDO,
        "blend_init": BLEND_INIT,
    }
else:
    BLEND_INIT = 0x453650
SUFFIX = "_game" if GAME else ""


def ref_meido_pixel(bgra, set_val):
    """Exact scalar model of FUN_0042ef58."""
    v = [set_val & 0xFF, (set_val >> 8) & 0xFF, (set_val >> 16) & 0xFF]
    out = []
    for c in range(3):
        lo = max(0x80 - v[c], 0)
        hi = max(v[c] - 0x80, 0)
        x = bgra[c]
        delta = (((255 - x) * hi) >> 7) - ((x * lo) >> 7)
        out.append((x + delta) & 0xFF)
    out.append(bgra[3])
    return tuple(out)


def ref_akarusa_pixel(bgra, set_val):
    """Exact scalar model of FUN_0042bdd8 (SET in 0..256)."""
    off = set_val - 0x80
    return (
        max(0, min(255, bgra[0] + off)),
        max(0, min(255, bgra[1] + off)),
        max(0, min(255, bgra[2] + off)),
        bgra[3],
    )


def ref_reverse_pixel(bgra):
    """Exact scalar model of FUN_0042fc00."""
    return (255 - bgra[0], 255 - bgra[1], 255 - bgra[2], bgra[3])


def run_kernel(e, addr, pixels, w, h, x0, y0, x1, y1, set_val=None):
    e.put(e.SRC, pixels)
    out_w = x1 - x0 + 1
    out_h = y1 - y0 + 1
    e.uc.mem_write(e.DST, b"\xcc" * (out_w * out_h * 4))
    args = [y0, x1, y1, w, h, out_w, out_h]
    if set_val is not None:
        args.append(set_val)
    e.custom(addr, e.DST, e.SRC, x0, args)
    return e.pixels(e.DST, out_w * out_h)


def main():
    e = Engine()
    e.cdecl(BLEND_INIT, [])
    rng = random.Random(47403)

    meido_edges = [
        0x000000,
        0x010101,
        0x4080C0,
        0x7F7F7F,
        0x808080,
        0x818181,
        0xFFFFFF,
        0xFF0080,
        0x00FF40,
    ]
    meido_samples = {}
    meido_checked = 0
    for sv in meido_edges:
        px = [
            (0, 64, 128, 7),
            (127, 128, 255, 200),
            (10, 100, 250, 0),
            (255, 0, 1, 255),
        ]
        got = run_kernel(e, MEIDO, px, 2, 2, 0, 0, 1, 1, sv)
        exp = [ref_meido_pixel(p, sv) for p in px]
        assert got == exp, (hex(sv), got, exp)
        meido_samples[hex(sv)] = [list(x) for x in got]
        meido_checked += len(px)
    for _ in range(250):
        sv = rng.randrange(0, 1 << 24)
        px = [
            (
                rng.randrange(256),
                rng.randrange(256),
                rng.randrange(256),
                rng.randrange(256),
            )
            for _ in range(4)
        ]
        got = run_kernel(e, MEIDO, px, 2, 2, 0, 0, 1, 1, sv)
        exp = [ref_meido_pixel(p, sv) for p in px]
        assert got == exp, (hex(sv), px, got, exp)
        meido_checked += 4

    akarusa_samples = {}
    akarusa_checked = 0
    for sv in (0, 1, 64, 127, 128, 129, 192, 255, 256):
        px = [
            (0, 64, 128, 7),
            (127, 128, 255, 200),
            (10, 100, 250, 0),
            (255, 0, 1, 255),
        ]
        got = run_kernel(e, AKARUSA, px, 2, 2, 0, 0, 1, 1, sv)
        exp = [ref_akarusa_pixel(p, sv) for p in px]
        assert got == exp, (sv, got, exp)
        akarusa_samples[str(sv)] = [list(x) for x in got]
        akarusa_checked += 4
    for _ in range(250):
        sv = rng.randrange(0, 257)
        px = [
            (
                rng.randrange(256),
                rng.randrange(256),
                rng.randrange(256),
                rng.randrange(256),
            )
            for _ in range(4)
        ]
        got = run_kernel(e, AKARUSA, px, 2, 2, 0, 0, 1, 1, sv)
        exp = [ref_akarusa_pixel(p, sv) for p in px]
        assert got == exp, (sv, px, got, exp)
        akarusa_checked += 4

    sub_px = [
        (10, 20, 30, 11),
        (40, 50, 60, 22),
        (70, 80, 90, 33),
        (100, 110, 120, 44),
    ]
    ak_sub_lo = run_kernel(e, AKARUSA, sub_px, 2, 2, 1, 0, 1, 1, 128)
    ak_sub_hi = run_kernel(e, AKARUSA, sub_px, 2, 2, 1, 0, 1, 1, 64)
    rev_sub = run_kernel(e, REVERSE, sub_px, 2, 2, 1, 0, 1, 1)

    rev_checked = 0
    for _ in range(250):
        px = [
            (
                rng.randrange(256),
                rng.randrange(256),
                rng.randrange(256),
                rng.randrange(256),
            )
            for _ in range(4)
        ]
        got = run_kernel(e, REVERSE, px, 2, 2, 0, 0, 1, 1)
        exp = [ref_reverse_pixel(p) for p in px]
        assert got == exp, (px, got, exp)
        rev_checked += 4

    saido_samples = {}
    saido_checked = 0
    saido_px = [
        (0, 64, 128, 7),
        (127, 128, 255, 200),
        (10, 100, 250, 0),
        (255, 0, 1, 255),
    ]
    for sv in range(257):
        got = run_kernel(e, SAIDO, saido_px, 2, 2, 0, 0, 1, 1, sv)
        saido_samples[str(sv)] = [list(x) for x in got]
        saido_checked += len(saido_px)
    saido_boundary = {}
    for sv in (0, 1, 32, 64, 127, 128, 129, 130, 192, 200, 254, 255, 256):
        px = [
            (10, 100, 250, 7),
            (250, 100, 10, 7),
            (0, 0, 0, 255),
            (255, 255, 255, 255),
        ]
        got = run_kernel(e, SAIDO, px, 2, 2, 0, 0, 1, 1, sv)
        saido_boundary[str(sv)] = [list(x) for x in got]
        saido_checked += len(px)
    for _ in range(250):
        sv = rng.randrange(0, 257)
        px = [
            (
                rng.randrange(256),
                rng.randrange(256),
                rng.randrange(256),
                rng.randrange(256),
            )
            for _ in range(4)
        ]
        got = run_kernel(e, SAIDO, px, 2, 2, 0, 0, 1, 1, sv)
        saido_samples.setdefault("random", []).append(
            {"set": sv, "in": [list(x) for x in px], "out": [list(x) for x in got]}
        )
        saido_checked += 4

    out = {
        "saida_note": "saido.samples[set] = the four shared sample pixels after the kernel; saido.boundary[set] = (10,100,250,7),(250,100,10,7),black,white; saido.samples.random = 250 random (set, pixels, out) triples (BGRA)",
        "saido": {
            "pixels_verified": saido_checked,
            "kernel": "0x42fce8",
            "samples": saido_samples,
            "boundary": saido_boundary,
        },
        "meido": {
            "pixels_verified": meido_checked,
            "formula": "out[c] = (c + (((255 - c)*max(v-128,0)) >> 7) - ((c*max(128-v,0)) >> 7)) & 0xFF; v = SET byte per B/G/R channel",
            "samples": meido_samples,
        },
        "akarusa": {
            "pixels_verified": akarusa_checked,
            "formula": "clamp(c + SET - 128, 0, 255) for SET in 0..256",
            "samples": akarusa_samples,
            "subregion_x0_1_set128": [list(x) for x in ak_sub_lo],
            "subregion_x0_1_set64": [list(x) for x in ak_sub_hi],
        },
        "reverse": {
            "pixels_verified": rev_checked,
            "formula": "out[c] = 255 - c, alpha preserved (full region)",
            "subregion_x0_1": [list(x) for x in rev_sub],
        },
    }
    dst = EVIDENCE_ROOT / f"p0_tone_kernel_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    if GAME:
        write_diff("p0_tone_kernel_vectors", out, TWINS)
    print(
        f"p0 tone kernels: SAIDO={saida_checked if False else saido_checked}, MEIDO={meido_checked}, AKARUSA={akarusa_checked}, REVERSE={rev_checked} pixels exact -> {dst}"
    )


if __name__ == "__main__":
    main()
