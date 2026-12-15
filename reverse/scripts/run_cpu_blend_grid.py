#!/usr/bin/env python3
"""CPU compositor blend grid (RE-EUPHORIA.md §8.2): every blend mode Euphoria uses on a full
(dst, src, layer alpha, pixel alpha, flag7e) grid, executed on the real compositor (0x421911) with
the real worker/blend kernels. Output: reverse/evidence/cpu_blend_grid.json (flattened by
flatten_evidence.py) — the data the per-mode integer formulas in yu-gfx::surface::composite are
fitted and pinned against.

Each compose draws an opaque grey dst (alpha 255) at z=10 and a grey src at z=20 with the given
alpha/flag7e/mode on a 2x2 group; the recorded value is output pixel 0 (BGRA as the engine stores it).
One Compositor instance is reused: the src pixels/alpha/flag7e/mode are rewritten in place and every
node re-marked dirty before each compose (`--check N` re-runs N spread-out cells on a fresh instance
and requires identical output, so reuse cannot hide state).
"""
import json
import random
import struct
import sys

from common import EVIDENCE_ROOT

GAME = "--game" in sys.argv
if GAME:
    # Game build (game/euphoriaHD.exe): the address-for-address twin with the +8 image layout.
    from uc_cgact_game import G, GamePixels
    from uc_compositor_game import ALPHA, BUF, FLAG, MODE, W, Compositor

    DIRTY = G["dirty"]
    TRANSITION_FN_SLOT = 0x5B44A0  # twin of 0x5b34a0 (paired operand of the transition dispatcher)
    TRANSITION_KERNEL = 0x402AEC   # twin of 0x402a48 (identical body)
    # Per-pixel-alpha Normal kernel for A >= 256: a clean rewrite (the SDK's 0x4020d4 is not its
    # shape). Its `punpcklbw mm3, mm0` zero-extends the destination words over the *previous*
    # pixel's products left in mm3, so the first pixel of every call reads whatever the previous
    # kernel call left there; the harness records that entry state (low 32 bits) per compose.
    MM3_KERNEL = 0x4020F8
    SUFFIX = "_game"
else:
    from uc_cgact import CGAct
    from uc_compositor import Compositor

    W, ALPHA, FLAG, MODE, BUF = 0x70, 0x78, 0x7E, 0x7F, 0x90
    DIRTY = 0x408320
    TRANSITION_FN_SLOT = 0x5B34A0
    TRANSITION_KERNEL = 0x402A48
    SUFFIX = ""

MODES = (0, 1, 2, 3, 4, 5, 6, 7, 8, 9)
VALUES = (0, 32, 64, 100, 128, 150, 200, 255)
ALPHAS = (0, 1, 64, 127, 128, 129, 192, 255, 256)
PIXEL_ALPHAS = (64, 255)

# Row-shaped probe: 7x5 group, 5x4 coloured source at (1,1).  Odd width leaves a scalar tail
# pixel on every row and the odd x offset flips the 8-byte alignment of the row start from row
# to row, so both the MMX and the scalar head/tail paths of every kernel are exercised, with
# source red / pixel alpha / destination alpha varying per pixel.
ROWS_W, ROWS_H = 7, 5
ROWS_SRC_W, ROWS_SRC_H, ROWS_SRC_X, ROWS_SRC_Y = 5, 4, 1, 1
ROWS_ALPHAS = (128, 200, 256)


def dst_pixel(x, y):
    return [(x * 37 + y * 11) & 255, (x * 53 + y * 29) & 255, (x * 97 + y * 13) & 255, 255 if (x + y) % 3 else 200]


def src_pixel(x, y):
    return [(x * 71 + y * 3) & 255, (x * 19 + y * 47) & 255, (x * 139 + y * 23) & 255, (x * 61 + y * 17) & 255]


def cells():
    for mode in MODES:
        for dst in VALUES:
            for src in VALUES:
                for alpha in ALPHAS:
                    for sa in PIXEL_ALPHAS:
                        for flag7e in (0, 1):
                            yield (mode, dst, src, alpha, sa, flag7e)


def fresh_compose(cell):
    mode, dst, src, alpha, sa, flag7e = cell
    c = Compositor()
    c.add_node("W", None, 2, 2, is_group=True)
    c.add_node("D", "W", 2, 2, z=10, pixels=[(dst, dst, dst, 255)] * 4, flag7e=0)
    c.add_node("S", "W", 2, 2, z=20, pixels=[(src, src, src, sa)] * 4, flag7e=flag7e, alpha=alpha, mode=mode)
    c.mark_full_dirty("W")
    px, _ = c.compose("W")
    return list(px[0])


class Mm3Entry:
    """mm3 (low 32 bits) at the first entry of MM3_KERNEL after each `reset()`; -1 when the kernel
    never ran. Installed once per Compositor/CGAct instance (game build only)."""

    def __init__(self, c):
        self.value = None
        self.hits = 0
        self.hook = None
        if not GAME:
            return
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_FP3

        # Unicorn 2 has no MMX register access (`UC_X86_REG_MM3` is a no-op); mm3 aliases the
        # low 64 bits of the x87 physical register R3, exposed as `UC_X86_REG_FP3` (low64, high16).
        def on_entry(uc, address, size, _):
            self.hits += 1
            if self.value is None:
                self.value = uc.reg_read(UC_X86_REG_FP3)[0] & 0xFFFFFFFF

        self.hook = c.u.hook_add(UC_HOOK_CODE, on_entry, begin=MM3_KERNEL, end=MM3_KERNEL)

    def reset(self):
        self.value = None
        self.hits = 0

    def take(self):
        return -1 if self.value is None else self.value


def run(cells_to_run, check=0):
    c = Compositor()
    mm3 = Mm3Entry(c)
    c.add_node("W", None, 2, 2, is_group=True)
    c.add_node("D", "W", 2, 2, z=10, pixels=[(0, 0, 0, 255)] * 4, flag7e=0)
    s_node, s_img = c.add_node("S", "W", 2, 2, z=20, pixels=[(0, 0, 0, 255)] * 4, flag7e=0, alpha=256, mode=0)
    d_node = c.nodes["D"]
    d_buf = c.r32(c.r32(d_node + 0x34) + 0x90)
    s_buf = c.r32(s_img + 0x90)
    results = []
    others = []  # output pixels 1..3 of the 2x2 group (renderer-level consumer, game build)
    entries = []
    for cell in cells_to_run:
        mode, dst, src, alpha, sa, flag7e = cell
        c.u.mem_write(d_buf, bytes([dst, dst, dst, 255]) * 4)
        c.u.mem_write(s_buf, bytes([src, src, src, sa]) * 4)
        c.u.mem_write(s_img + ALPHA, struct.pack("<h", alpha))
        c.u.mem_write(s_img + FLAG, bytes([flag7e, mode]))
        for name in ("D", "S"):
            c.mark_full_dirty(name)
        # Real CG update path: the changed layer's dirty rect is propagated to its ancestors
        # (0x408320) and the window is then re-presented over its full dirty rect.
        for node in (d_node, s_node):
            c.call_reg(DIRTY, eax=node)
        c.mark_full_dirty("W")
        mm3.reset()
        px, _ = c.compose("W")
        results.append([*cell, *px[0]])
        others.append([channel for pixel in px[1:4] for channel in pixel])
        entries.append([*cell, mm3.take()])
    if check:
        rng = random.Random(474)
        picked = rng.sample(results, min(check, len(results)))
        for row in picked:
            expect = fresh_compose(row[:6])
            if expect != row[6:]:
                raise SystemExit(f"reuse diverges on {row[:6]}: reused {row[6:]} fresh {expect}")
        print(f"reuse check: {len(picked)} cells identical on a fresh instance")
    return results, entries, others


def run_rows():
    """One Compositor; the source pixels/alpha/flag7e/mode are rewritten per cell like `run`."""
    c = Compositor()
    c.add_node("W", None, ROWS_W, ROWS_H, is_group=True)
    c.add_node(
        "D",
        "W",
        ROWS_W,
        ROWS_H,
        z=10,
        pixels=[dst_pixel(x, y) for y in range(ROWS_H) for x in range(ROWS_W)],
        flag7e=0,
    )
    s_node, s_img = c.add_node(
        "S",
        "W",
        ROWS_SRC_W,
        ROWS_SRC_H,
        z=20,
        x=ROWS_SRC_X,
        y=ROWS_SRC_Y,
        pixels=[src_pixel(x, y) for y in range(ROWS_SRC_H) for x in range(ROWS_SRC_W)],
        flag7e=0,
        alpha=256,
        mode=0,
    )
    s_buf = c.r32(s_img + 0x90)
    d_node = c.nodes["D"]
    base = c.r32(c.r32(c.nodes["W"] + 0x34) + 0x90)
    assert base % 8 == 0, "group buffer must start 8-byte aligned for the row-parity model"
    rows = []
    entries = []
    mm3 = Mm3Entry(c)
    for mode in MODES:
        for alpha in ROWS_ALPHAS:
            for flag7e in (0, 1):
                c.u.mem_write(s_img + ALPHA, struct.pack("<h", alpha))
                c.u.mem_write(s_img + FLAG, bytes([flag7e, mode]))
                for name in ("D", "S"):
                    c.mark_full_dirty(name)
                for node in (d_node, s_node):
                    c.call_reg(DIRTY, eax=node)
                c.mark_full_dirty("W")
                mm3.reset()
                px, _ = c.compose("W")
                entries.append([mode, alpha, flag7e, mm3.take()])
                for y in range(ROWS_SRC_Y, ROWS_SRC_Y + ROWS_SRC_H):
                    for x in range(ROWS_SRC_X, ROWS_SRC_X + ROWS_SRC_W):
                        out = px[y * ROWS_W + x]
                        rows.append([mode, alpha, flag7e, x, y, *dst_pixel(x, y), *src_pixel(x - ROWS_SRC_X, y - ROWS_SRC_Y), *out])
    return rows, entries


def run_capture():
    """The yu-engine `check_blend_pixels` scenario: a 4x1 patch [180, 90, 90, a] with a in
    (0, 85, 128, 255) over a [60, 120, 180, 255] 4x1 window for MODE 0/1/2/5 at A = 256 / 85 and both
    layer kinds, plus the 1x1 opaque patch [180, 90, 90, 255] at A = 0 / 85."""
    c = Compositor()
    c.add_node("W", None, 4, 1, is_group=True)
    d_node, d_img = c.add_node("D", "W", 4, 1, z=10, pixels=[(60, 120, 180, 255)] * 4, flag7e=0)
    s_node, s_img = c.add_node("S", "W", 4, 1, z=20, pixels=[(0, 0, 0, 255)] * 4, flag7e=0, alpha=256, mode=0)
    d_buf = c.r32(d_img + 0x90)
    s_buf = c.r32(s_img + 0x90)
    patch = [(180, 90, 90, a) for a in (0, 85, 128, 255)]
    rows = []
    entries = []
    mm3 = Mm3Entry(c)
    cases = [(w, src, mode, alpha, flag7e) for w, src in ((4, patch), (1, [(180, 90, 90, 255)]))
             for mode in ((0, 1, 2, 5) if w == 4 else (0, 1, 2))
             for alpha in ((256, 85) if w == 4 else (0, 85))
             for flag7e in ((0, 1) if w == 4 else (0, 1))]
    for w, src, mode, alpha, flag7e in cases:
        c.e.p32(s_img + W, w)
        c.u.mem_write(d_buf, b"".join(bytes(p) for p in [(60, 120, 180, 255)] * w))
        c.u.mem_write(s_buf, b"".join(bytes(p) for p in src))
        c.u.mem_write(s_img + ALPHA, struct.pack("<h", alpha))
        c.u.mem_write(s_img + FLAG, bytes([flag7e, mode]))
        for name in ("D", "S"):
            c.mark_full_dirty(name)
        for node in (d_node, s_node):
            c.call_reg(DIRTY, eax=node)
        c.mark_full_dirty("W")
        mm3.reset()
        px, _ = c.compose("W")
        entries.append([w, mode, alpha, flag7e, mm3.take()])
        for x in range(w):
            rows.append([w, mode, alpha, flag7e, x, 60, 120, 180, 255, *src[x], *px[x]])
    return rows, entries


def run_transition():
    """CGACT[ID=A ID2=B ID3=C TRANSITION SET=t] on the real handler (kernel `0x402a48`, w = t + 1):
    A = red, B = blue, C = [17, 23, 31]; t sweeps 0..256 for 1x1 (scalar tail), 2x1 (one MMX pair)
    and 3x1 (pair + tail) targets. Rows: width, t, then every output pixel."""
    rows = []
    # pair 0: opaque red over blue (every T); pair 1: translucent pixels, so the alpha channel is
    # blended like the colour channels (selected T around the branches)
    pairs = [
        (0, [(0, 0, 255, 255)] * 3, [(255, 0, 0, 255)] * 3, range(257)),
        (1, [(1, 3, 5, 10)] * 3, [(200, 100, 50, 20)] * 3, (0, 1, 63, 127, 128, 129, 200, 255, 256)),
    ]
    for pair, a_pixels, b_pixels, t_values in pairs:
        for width in (1, 2, 3):
            for t in t_values:
                c = GamePixels() if GAME else CGAct()
                c.e.p32(TRANSITION_FN_SLOT, TRANSITION_KERNEL)
                c.setup_layer("A", width, 1, a_pixels[:width])
                c.setup_layer("B", width, 1, b_pixels[:width])
                c.setup_layer("C", width, 1, [(17, 23, 31, 255)] * width)
                c.command([(0, b"A"), (1, b"B"), (2, b"C"), (32, 1), (5, t)])
                out = c.state("C")["pixels"]
                rows.append([pair, width, t, *[channel for px in out for channel in px]])
    return rows


def main():
    check = 0
    if len(sys.argv) > 2 and sys.argv[1] == "--check":
        check = int(sys.argv[2])
    rows, grid_entries, grid_others = run(list(cells()), check)
    out = {
        "modes": list(MODES),
        "values": list(VALUES),
        "alphas": list(ALPHAS),
        "pixel_alphas": list(PIXEL_ALPHAS),
        "cells": rows,
    }
    dst = EVIDENCE_ROOT / f"cpu_blend_grid{SUFFIX}.json"
    dst.write_text(json.dumps(out, separators=(",", ":")) + "\n")
    # Compact row form read by yu-gfx (composite.rs::tests::blend_modes_match_0474_compositor_grid):
    # mode dst src alpha pixel_alpha flag7e r g b a
    tsv = EVIDENCE_ROOT / f"cpu_blend_grid{SUFFIX}.tsv"
    # mode dst src alpha pixel_alpha flag7e r g b a [| output pixels 1..3 of the group, b g r a each
    # (game build: the renderer-level consumer compares all four; the SDK kernel gives four equal
    # pixels so its file keeps the ten columns)]
    lines = ["\t".join(map(str, row + extra)) for row, extra in zip(rows, grid_others if GAME else [()] * len(rows))]
    tsv.write_text("mode\tdst\tsrc\talpha\tpixel_alpha\tflag7e\tr\tg\tb\ta\n" + "".join(line + "\n" for line in lines))
    print(f"-> {dst}: {len(rows)} cells; {tsv}")

    rowset, rows_entries = run_rows()
    rows_json = {
        "group": [ROWS_W, ROWS_H],
        "src": [ROWS_SRC_W, ROWS_SRC_H, ROWS_SRC_X, ROWS_SRC_Y],
        "alphas": list(ROWS_ALPHAS),
        "dst_base_mod8": 0,
        "rows": rowset,
    }
    dst = EVIDENCE_ROOT / f"cpu_blend_rows{SUFFIX}.json"
    dst.write_text(json.dumps(rows_json, separators=(",", ":")) + "\n")
    # mode alpha flag7e x y | dst b g r a | src b g r a | out b g r a   (pixels as the engine stores them)
    tsv = EVIDENCE_ROOT / f"cpu_blend_rows{SUFFIX}.tsv"
    tsv.write_text("mode\talpha\tflag7e\tx\ty\tdb\tdg\tdr\tda\tsb\tsg\tsr\tsa\tr\tg\tb\ta\n" + "".join("\t".join(map(str, row)) + "\n" for row in rowset))
    print(f"-> {dst}: {len(rowset)} pixel rows; {tsv}")

    capture, capture_entries = run_capture()
    dst = EVIDENCE_ROOT / f"cpu_blend_capture{SUFFIX}.json"
    dst.write_text(json.dumps({"rows": capture}, separators=(",", ":")) + "\n")
    # width mode alpha flag7e x | dst b g r a | src b g r a | out b g r a
    tsv = EVIDENCE_ROOT / f"cpu_blend_capture{SUFFIX}.tsv"
    tsv.write_text("width\tmode\talpha\tflag7e\tx\tdb\tdg\tdr\tda\tsb\tsg\tsr\tsa\tr\tg\tb\ta\n" + "".join("\t".join(map(str, row)) + "\n" for row in capture))
    print(f"-> {dst}: {len(capture)} rows; {tsv}")

    if GAME:
        # mm3 at the entry of the first 0x4020f8 call of every compose (the kernel zero-extends
        # the destination words over it): the port starts each job from this state. Keys follow
        # the probe order: grid cell / (mode, alpha, flag7e) / (width, mode, alpha, flag7e).
        dst = EVIDENCE_ROOT / "cpu_blend_mm3_game.json"
        dst.write_text(json.dumps({
            "kernel": f"{MM3_KERNEL:#x}",
            "grid": grid_entries,
            "rows": rows_entries,
            "capture": capture_entries,
        }, separators=(",", ":")) + "\n")
        print(f"-> {dst}: {sum(1 for e in grid_entries if e[-1] >= 0)} grid / "
              f"{sum(1 for e in rows_entries if e[-1] >= 0)} rows / "
              f"{sum(1 for e in capture_entries if e[-1] >= 0)} capture composes entered the kernel")

    transition = run_transition()
    dst = EVIDENCE_ROOT / f"cpu_blend_transition{SUFFIX}.json"
    dst.write_text(json.dumps({"rows": transition}, separators=(",", ":")) + "\n")
    # pair width t | pixel 0 b g r a | pixel 1 .. | pixel 2 ..   (pair 0: opaque red/blue,
    # pair 1: [1,3,5,10] over [200,100,50,20])
    tsv = EVIDENCE_ROOT / f"cpu_blend_transition{SUFFIX}.tsv"
    tsv.write_text("pair\twidth\tt\tpixels\n" + "".join(f"{r[0]}\t{r[1]}\t{r[2]}\t{','.join(map(str, r[3:]))}\n" for r in transition))
    print(f"-> {dst}: {len(transition)} rows; {tsv}")

    if GAME:
        # Compare every game-build output with the SDK run it mirrors.
        report = {}
        for stem, key in (("cpu_blend_grid", "cells"), ("cpu_blend_rows", "rows"), ("cpu_blend_capture", "rows"), ("cpu_blend_transition", "rows")):
            sdk = json.loads((EVIDENCE_ROOT / f"{stem}.json").read_text())[key]
            game_rows = {stem: rows, "cpu_blend_rows": rowset, "cpu_blend_capture": capture, "cpu_blend_transition": transition}[stem]
            diffs = [{"sdk": a, "game": b} for a, b in zip(sdk, game_rows) if a != b]
            report[stem] = {"sdk_rows": len(sdk), "game_rows": len(game_rows), "identical": len(sdk) - len(diffs), "different": len(diffs), "first_differences": diffs[:8]}
            print(f"{stem}: {len(sdk) - len(diffs)}/{len(sdk)} identical, {len(diffs)} different")
        (EVIDENCE_ROOT / "cpu_blend_grid_game_diff.json").write_text(json.dumps(report, indent=1) + "\n")


if __name__ == "__main__":
    main()
