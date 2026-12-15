#!/usr/bin/env python3
"""Compositor behaviour vectors on the real CPU scene compositor (RE-EUPHORIA.md §8.2.3): Z order
and reinsertion, visibility/occluder culling, nested groups and flag7e, clipping and sub-rect
dirty, the CG handler's FILE+SX+SY rule, CPU blend modes, masked transitions, odd/1-D surfaces and
CGACT HORIZONTAL/VERTICAL/REVERSE mask ops.

`--game` runs every case on game/euphoriaHD.exe through `uc_compositor_game.py` (the address-level
twin) and writes `render_compositor_vectors_game.json` plus `render_compositor_vectors_game_diff.json`
(per key identical/different against the SDK run). The structural results (orders, events, jobs,
clipping) must be identical; pixels differ only through the 2014 runtime's per-pixel Normal kernel,
whose values the game run checks with `ppx_normal` (verified pixel-exact on `cpu_blend_grid_game.tsv`
by yu-gfx::surface::kernels).
"""
import json
import struct
import sys
from common import EVIDENCE_ROOT

GAME = "--game" in sys.argv
if GAME:
    from uc_compositor_game import Compositor
else:
    from uc_compositor import Compositor


def sat(v):
    return min(255, max(0, v))


def hi(a, b):
    return (a * b) >> 16


def ppx_normal(dst, src, a=256, carry=(0, 0, 0, 0)):
    """Game build, per-pixel-alpha Normal MMX pixel (0x401d8c / 0x4020f8), `carry` = mm3 low bytes."""
    sa = src[3]
    if a >= 256:
        words = [(dst[c] << 8) | carry[c] for c in range(4)]
        prod = [hi(words[c], 256 - sa) for c in range(4)]
        return [sat((src[c] * (sa + 1) >> 8) + prod[c]) for c in range(4)]
    e = (a * sa) >> 8
    return [sat(hi(src[c] << 8, e + 1) + hi(dst[c] << 8, (e ^ 0xFF) + 1)) for c in range(4)]


def ppx_normal_row(dst, src, a=256, width=2):
    """A width-pixel row call from an 8-byte aligned offset: the mm3 state threads pixel to pixel."""
    out, mm3 = [], (0, 0, 0, 0)
    for _ in range(width):
        px = ppx_normal(dst, src, a, mm3)
        sa = src[3]
        mm3 = (hi(dst[0] << 8, 256 - sa), 0, hi(dst[1] << 8, 256 - sa), 0)
        out.append(px)
    return out


def sat_add_cpu_mode1(dst, src, src_a, layer_a=256, has_px_alpha=True):
    """Scalar reference for CPU compositor MODE=1 (0x4149d8 / 0x414a7c / 0x401124)."""
    if has_px_alpha:
        if layer_a >= 256:
            eff = src_a + 1
        else:
            eff = (src_a * layer_a + layer_a) >> 8
    else:
        eff = layer_a
    out = []
    for c in range(3):
        s = min(dst[c] + src[c], 255)
        out.append((dst[c] + (((s - dst[c]) * eff) >> 8)) & 0xFF)
    out.append(dst[3])
    return out


def case_z_order_and_reinsert():
    c = Compositor()
    c.add_node("W", None, 2, 2, is_group=True)
    # Insert out of Z order, plus duplicates and extreme 64-bit Z.
    c.add_node("z50", "W", 2, 2, z=50, pixels=[[50, 0, 0, 255]] * 4, flag7e=1)
    c.add_node("zneg", "W", 2, 2, z=-5, pixels=[[1, 0, 0, 255]] * 4, flag7e=1)
    c.add_node("z200", "W", 2, 2, z=200, pixels=[[200, 0, 0, 255]] * 4, flag7e=1)
    c.add_node("z0", "W", 2, 2, z=0, pixels=[[10, 0, 0, 255]] * 4, flag7e=1)
    c.mark_full_dirty("W")
    px, ev = c.compose("W")
    order1 = c.sibling_order("W")
    drawn1 = [e["child"] for e in ev]
    assert drawn1 == ["zneg", "z0", "z50", "z200"], drawn1
    # SDK: MMX 2-pixel path 0x4020d4 uses alpha/256 (255/256), so 50 + ((200-50)*255>>8) = 199.
    # Game build: 0x4020f8 copies an opaque pixel exactly (255 * 256 >> 8).
    top = ppx_normal(ppx_normal([0, 0, 0, 0], [50, 0, 0, 255]), [200, 0, 0, 255]) if GAME else [199, 0, 0, 254]
    assert px[0] == top, px[0]

    # Same-Z FIFO and Z-update reinsertion (real 0x429ecc -> 0x457c44).
    c2 = Compositor()
    c2.add_node("W", None, 2, 2, is_group=True)
    c2.add_node("A", "W", 2, 2, z=10, pixels=[[10, 10, 10, 255]] * 4, flag7e=1)
    c2.add_node("B", "W", 2, 2, z=20, pixels=[[20, 20, 20, 255]] * 4, flag7e=1)
    c2.add_node("C", "W", 2, 2, z=20, pixels=[[30, 30, 30, 255]] * 4, flag7e=1)
    before_order = c2.sibling_order("W")
    assert before_order == [("A", 10), ("B", 20), ("C", 20)], before_order
    # Move A to Z=20: must land AFTER C (tail of Z=20), not before B.
    c2.change_z("A", 20)
    after_move = c2.sibling_order("W")
    assert after_move == [("B", 20), ("C", 20), ("A", 20)], after_move
    c2.mark_full_dirty("W")
    px2, ev2 = c2.compose("W")
    assert [e["child"] for e in ev2] == ["B", "C", "A"], ev2
    stacked = [0, 0, 0, 0]
    for layer in ([20, 20, 20, 255], [30, 30, 30, 255], [10, 10, 10, 255]):  # drawn order B, C, A
        stacked = ppx_normal(stacked, layer) if GAME else stacked
    assert px2[0] == (stacked if GAME else [9, 9, 9, 254]), px2[0]
    # Re-assigning B to its existing Z=20 also unlinks and moves B to tail.
    c2.change_z("B", 20)
    after_same = c2.sibling_order("W")
    assert after_same == [("C", 20), ("A", 20), ("B", 20)], after_same

    # Extreme signed 64-bit Z.
    c3 = Compositor()
    c3.add_node("W", None, 1, 1, is_group=True)
    lo = -(1 << 62)
    hi = 1 << 62
    c3.add_node("hi", "W", 1, 1, z=hi, pixels=[[3, 3, 3, 255]], flag7e=1)
    c3.add_node("lo", "W", 1, 1, z=lo, pixels=[[1, 1, 1, 255]], flag7e=1)
    c3.add_node("mid", "W", 1, 1, z=0, pixels=[[2, 2, 2, 255]], flag7e=1)
    c3.mark_full_dirty("W")
    _, ev3 = c3.compose("W")
    assert [e["child"] for e in ev3] == ["lo", "mid", "hi"]

    return {
        "ascending_order": order1,
        "ascending_drawn": drawn1,
        "before_reinsert": before_order,
        "after_z_change_to_20": after_move,
        "after_same_z_reassign": after_same,
        "top_pixel_after_reinsert": px2[0],
        "extreme_i64_drawn": [e["child"] for e in ev3],
    }


def case_visibility_and_occluder():
    # Visibility filtering: E=0, A=0, 0x0 size, TA=0 mask.
    c = Compositor()
    c.add_node("W", None, 2, 2, is_group=True)
    c.add_node("M", "W", 2, 2, z=1, e=0, pixels=[[255, 255, 255, 255]] * 4)
    c.add_node("base", "W", 2, 2, z=10, pixels=[[40, 50, 60, 255]] * 4, flag7e=1)
    c.add_node("e0", "W", 2, 2, z=20, e=0, pixels=[[1, 2, 3, 255]] * 4)
    c.add_node("a0", "W", 2, 2, z=30, alpha=0, pixels=[[4, 5, 6, 255]] * 4)
    c.add_node("zero", "W", 0, 0, z=40)
    c.add_node("ta0", "W", 2, 2, z=50, pixels=[[7, 8, 9, 255]] * 4, mask_name="M", ta=0)
    c.mark_full_dirty("W")
    px, ev = c.compose("W")
    assert [e["child"] for e in ev] == ["base"], ev
    # SDK: 0x4020d4 on 2-pixel pair with alpha=255 over cleared 0 gives floor(v*255/256).
    assert px[0] == (ppx_normal([0, 0, 0, 0], [40, 50, 60, 255]) if GAME else [39, 49, 59, 254]), px[0]

    # Occluder culling: opaque normal-mode full-cover child skips lower layers.
    c2 = Compositor()
    c2.add_node("W", None, 2, 2, is_group=True)
    c2.add_node("bottom", "W", 2, 2, z=10, pixels=[[10, 20, 30, 255]] * 4, flag7e=0)
    c2.add_node("occluder", "W", 2, 2, z=20, pixels=[[100, 110, 120, 255]] * 4, flag7e=0, alpha=256, mode=0)
    c2.add_node("top", "W", 2, 2, z=30, pixels=[[200, 210, 220, 128]] * 4, flag7e=1, alpha=256, mode=0)
    c2.mark_full_dirty("W")
    px2, ev2 = c2.compose("W")
    assert [e["child"] for e in ev2] == ["occluder", "top"], ev2

    # Non-occluder checks: flag7e=1, alpha=255, or mode=1 must NOT cull bottom.
    non_occ = {}
    for label, kw in (
        ("flag7e_1", {"flag7e": 1, "alpha": 256, "mode": 0}),
        ("alpha_255", {"flag7e": 0, "alpha": 255, "mode": 0}),
        ("mode_1", {"flag7e": 0, "alpha": 256, "mode": 1}),
    ):
        cx = Compositor()
        cx.add_node("W", None, 2, 2, is_group=True)
        cx.add_node("bottom", "W", 2, 2, z=10, pixels=[[10, 20, 30, 255]] * 4, flag7e=0)
        cx.add_node("mid", "W", 2, 2, z=20, pixels=[[100, 110, 120, 255]] * 4, **kw)
        cx.mark_full_dirty("W")
        _, evx = cx.compose("W")
        non_occ[label] = [e["child"] for e in evx]
        assert non_occ[label] == ["bottom", "mid"], (label, non_occ[label])

    return {
        "visibility_drawn": [e["child"] for e in ev],
        "occluder_drawn": [e["child"] for e in ev2],
        "occluder_pixel0": px2[0],
        "non_occluder_drawn": non_occ,
    }


def case_nested_group_and_flag7e():
    # Root 4x4 with blue bg, child group G/ at (1,1) size 2x2 containing a 1x1 red semi-transparent child at (0,0).
    c = Compositor()
    c.add_node("W", None, 4, 4, is_group=True)
    c.add_node("bg", "W", 4, 4, z=10, pixels=[[200, 50, 10, 255]] * 16, flag7e=0)
    c.add_node("G", "W", 2, 2, z=20, x=1, y=1, is_group=True, alpha=256, flag7e=1)
    c.add_node("C", "G", 1, 1, z=5, x=0, y=0, pixels=[[0, 0, 250, 128]], flag7e=1)
    c.mark_full_dirty("G")
    c.mark_full_dirty("W")
    px_w, ev = c.compose("W")
    g_meta = c.img_meta("G")
    g_px = c.pixels("G")
    # Verify post-order: C -> G first, then bg -> W, then G -> W with job 0x65 (flag7e forced to 0!).
    seq = [(e["parent"], e["child"], e["job"], e["flag7e"]) for e in ev]
    assert seq == [
        ("W", "bg", "0x65", 0),
        ("G", "C", "0x67", 1),
        ("W", "G", "0x65", 0),
    ], seq
    assert g_meta["flag7e"] == 0, g_meta
    # G[0] has C blended over cleared black (0,0,0,0); G[1..3] are black (0,0,0,0).
    # Because G is composited onto W with job 0x65 (opaque), W(2,1) becomes BLACK, NOT bg!
    assert px_w[1 * 4 + 2] == [0, 0, 0, 0], px_w[1 * 4 + 2]
    assert px_w[0] == [200, 50, 10, 255], px_w[0]

    # Group with alpha=128 modulates G onto W without double-multiplying C.
    c2 = Compositor()
    c2.add_node("W", None, 2, 2, is_group=True)
    c2.add_node("bg", "W", 2, 2, z=10, pixels=[[200, 0, 0, 255]] * 4, flag7e=0)
    c2.add_node("G", "W", 2, 2, z=20, is_group=True, alpha=128)
    c2.add_node("C", "G", 1, 1, z=5, pixels=[[0, 200, 0, 255]], flag7e=0)
    c2.mark_full_dirty("G")
    c2.mark_full_dirty("W")
    px_w2, ev2 = c2.compose("W")
    # At (0,0): G=(0,200,0,255) blended 50% over bg=(200,0,0,255) -> (~100, 100, 0).
    # At (1,0): G=(0,0,0,0) blended 50% over bg=(200,0,0,255) -> (~100, 0, 0) because G is opaque (0x65)!
    assert px_w2[1][0] in (99, 100) and px_w2[1][1] == 0, px_w2

    # Empty group (0 children) STILL clears to black and draws onto parent!
    c3 = Compositor()
    c3.add_node("W", None, 2, 2, is_group=True)
    c3.add_node("bg", "W", 2, 2, z=10, pixels=[[100, 100, 100, 255]] * 4, flag7e=0)
    c3.add_node("G", "W", 1, 1, z=20, x=0, y=0, is_group=True, alpha=256)
    c3.mark_full_dirty("G")
    c3.mark_full_dirty("W")
    px_w3, ev3 = c3.compose("W")
    assert px_w3[0] == [0, 0, 0, 0] and px_w3[1] == [100, 100, 100, 255], px_w3

    # Group with E=0: recursion STILL updates G's dirty buffer, then G is skipped on W.
    c4 = Compositor()
    c4.add_node("W", None, 2, 2, is_group=True)
    c4.add_node("bg", "W", 2, 2, z=10, pixels=[[100, 100, 100, 255]] * 4, flag7e=0)
    c4.add_node("G", "W", 2, 2, z=20, is_group=True, e=0)
    c4.add_node("C", "G", 2, 2, z=5, pixels=[[5, 6, 7, 255]] * 4, flag7e=0)
    c4.mark_full_dirty("G")
    c4.mark_full_dirty("W")
    px_w4, ev4 = c4.compose("W")
    assert [(e["parent"], e["child"]) for e in ev4] == [("W", "bg"), ("G", "C")], ev4
    assert px_w4[0] == [100, 100, 100, 255] and c4.pixels("G")[0] == [5, 6, 7, 255]

    return {
        "postorder_sequence": seq,
        "group_flag7e_after_compose": g_meta["flag7e"],
        "group_pixels": g_px,
        "root_pixels_opaque_group": px_w,
        "root_pixels_alpha128_group": px_w2,
        "empty_group_root_pixels": px_w3,
        "hidden_group_events": [(e["parent"], e["child"]) for e in ev4],
    }


def case_coords_clipping_and_subdirty():
    c = Compositor()
    c.add_node("W", None, 4, 4, is_group=True)
    c.add_node("bg", "W", 4, 4, z=1, pixels=[[10, 10, 10, 255]] * 16, flag7e=0)
    # Child group G at (1,1) size 3x3; grandchild C at local (-1,-1) size 2x2 with distinct 4 pixels.
    c.add_node("G", "W", 3, 3, z=10, x=1, y=1, is_group=True)
    c.add_node(
        "C",
        "G",
        2,
        2,
        z=5,
        x=-1,
        y=-1,
        pixels=[[1, 1, 1, 255], [2, 2, 2, 255], [3, 3, 3, 255], [4, 4, 4, 255]],
        flag7e=0,
    )
    # Overhanging bottom-right child on W at (3,3) size 2x2.
    c.add_node(
        "OV",
        "W",
        2,
        2,
        z=20,
        x=3,
        y=3,
        pixels=[[90, 91, 92, 255], [93, 94, 95, 255], [96, 97, 98, 255], [99, 100, 101, 255]],
        flag7e=0,
    )
    # Completely off-canvas children (must emit zero events).
    c.add_node("OFF1", "W", 2, 2, z=30, x=4, y=0, pixels=[[77, 77, 77, 255]] * 4)
    c.add_node("OFF2", "W", 2, 2, z=31, x=-2, y=0, pixels=[[88, 88, 88, 255]] * 4)
    c.mark_full_dirty("G")
    c.mark_full_dirty("W")
    px, ev = c.compose("W")
    # Only C's bottom-right pixel (4,4,4,255) lands at G(0,0) -> W(1,1).
    assert c.pixels("G")[0] == [4, 4, 4, 255], c.pixels("G")
    assert px[1 * 4 + 1] == [4, 4, 4, 255], px
    # Only OV's top-left pixel (90,91,92,255) lands at W(3,3).
    assert px[3 * 4 + 3] == [90, 91, 92, 255], px
    assert all(e["child"] not in ("OFF1", "OFF2") for e in ev), ev

    # Sub-rectangle dirty update: preserve untouched pixels outside dirty rect.
    c2 = Compositor()
    c2.add_node("W", None, 4, 4, is_group=True, pixels=[[55, 55, 55, 255]] * 16)
    c2.add_node("L", "W", 4, 4, z=10, pixels=[[11, 22, 33, 255]] * 16, flag7e=0)
    c2.set_dirty_rect("W", 1, 1, 2, 2)
    px2, ev2 = c2.compose("W")
    assert px2[0] == [55, 55, 55, 255]
    assert px2[1 * 4 + 1] == [11, 22, 33, 255]
    assert px2[2 * 4 + 2] == [11, 22, 33, 255]
    assert px2[3 * 4 + 3] == [55, 55, 55, 255]
    assert ev2[0]["dst_xy"] == [1, 1] and ev2[0]["wh"] == [2, 2], ev2

    return {
        "grandchild_clipped_at_G00": c.pixels("G")[0],
        "root_at_1_1": px[1 * 4 + 1],
        "overhang_at_3_3": px[3 * 4 + 3],
        "drawn_children": [e["child"] for e in ev],
        "subdirty_event": ev2[0],
        "subdirty_corners": [px2[0], px2[5], px2[10], px2[15]],
    }


def case_normal_file_sx_sy():
    # Real CG handler 0x42041c: normal image layer with FILE + SX + SY.
    c = Compositor()
    c.add_node("W", None, 4, 4, is_group=True)
    c.add_node("L", "W", 1, 1, z=10, pixels=[[9, 9, 9, 255]])

    def loader(fname):
        if fname == "img2x2":
            return 2, 2, [[10, 20, 30, 255], [40, 50, 60, 255], [70, 80, 90, 255], [100, 110, 120, 255]], 0
        if fname == "":
            return 1, 1, [[128, 128, 128, 0]], 1
        raise RuntimeError(f"unexpected file {fname}")

    c.file_loader = loader
    # Expand 2x2 -> 4x3 via CG[ID='L', SX=4, SY=3, FILE='img2x2'] (kw: 0=ID, 6=SX, 7=SY, 29=FILE)
    ret1 = c.run_cg([(0, b"L"), (6, 4), (7, 3), (29, b"img2x2")])
    assert ret1 == 0, ret1
    exp_meta = c.img_meta("L")
    exp_px = c.pixels("L")
    assert exp_meta["w"] == 4 and exp_meta["h"] == 3, exp_meta
    assert exp_px[0] == [10, 20, 30, 255] and exp_px[1] == [40, 50, 60, 255]
    assert exp_px[2] == [0, 0, 0, 255] and exp_px[3] == [0, 0, 0, 255]
    assert exp_px[4] == [70, 80, 90, 255] and exp_px[5] == [100, 110, 120, 255]
    assert exp_px[8] == [0, 0, 0, 255]

    # Crop 2x2 -> 1x1 via CG[ID='L', SX=1, SY=1, FILE='img2x2']
    ret2 = c.run_cg([(0, b"L"), (6, 1), (7, 1), (29, b"img2x2")])
    assert ret2 == 0, ret2
    crop_px = c.pixels("L")
    assert crop_px == [[10, 20, 30, 255]], crop_px

    # Empty FILE='' with SX=2, SY=2: (0,0) gets transparent grey (128,128,128,0), rest opaque black (0,0,0,255)!
    ret3 = c.run_cg([(0, b"L"), (6, 2), (7, 2), (29, b"")])
    assert ret3 == 0, ret3
    empty_sxsy_px = c.pixels("L")
    assert empty_sxsy_px == [
        [128, 128, 128, 0],
        [0, 0, 0, 255],
        [0, 0, 0, 255],
        [0, 0, 0, 255],
    ], empty_sxsy_px

    return {
        "expand_4x3": exp_px,
        "crop_1x1": crop_px,
        "empty_file_2x2": empty_sxsy_px,
    }


def case_cpu_blend_modes():
    dst_px = [200, 100, 50, 255]
    src_px = [200, 100, 100, 128]
    out = {}
    for mode in (0, 1, 2, 3, 5, 6, 7, 9):
        per_mode = {}
        for tag, flag7e, la in (
            ("opaque_a256", 0, 256),
            ("opaque_a128", 0, 128),
            ("pxalpha_a256", 1, 256),
            ("pxalpha_a128", 1, 128),
        ):
            c = Compositor()
            c.add_node("W", None, 2, 2, is_group=True)
            c.add_node("D", "W", 2, 2, z=10, pixels=[dst_px] * 4, flag7e=0)
            c.add_node("S", "W", 2, 2, z=20, pixels=[src_px] * 4, flag7e=flag7e, alpha=la, mode=mode)
            c.mark_full_dirty("W")
            px, ev = c.compose("W")
            per_mode[tag] = px[0]
        out[f"mode_{mode}"] = per_mode

    # Check exact CPU MODE=1 formulas:
    # - flag7e=0 (0x401124): min(dst + (src * layer_a >> 8), 255) — matches GPU additive!
    # - flag7e=1 (0x4149d8/0x414a7c): dst + ((min(dst + src, 255) - dst) * eff_alpha >> 8)!
    assert out["mode_1"]["opaque_a256"] == [255, 200, 150, 255]
    assert out["mode_1"]["opaque_a128"] == [255, 150, 100, 255]
    assert out["mode_1"]["pxalpha_a256"] == sat_add_cpu_mode1(dst_px, src_px, 128, 256, True)
    assert out["mode_1"]["pxalpha_a128"] == sat_add_cpu_mode1(dst_px, src_px, 128, 128, True)
    # Demonstrate divergence from D3D9 SRCALPHA/ONE/ADD on dst=(200,100,50), src=(200,100,100,128):
    # D3D9 gives min(200 + 200*0.5, 255) = 255 for B; real CPU compositor (flag7e=1) gives 227!
    assert out["mode_1"]["pxalpha_a256"][0] == 227, out["mode_1"]

    # Extreme alpha sweep on MODE=0 and MODE=1.
    alpha_sweep = {}
    for a in (0, 1, 127, 128, 254, 255, 256):
        row = {}
        for mode in (0, 1):
            c = Compositor()
            c.add_node("W", None, 1, 1, is_group=True)
            c.add_node("D", "W", 1, 1, z=10, pixels=[[200, 100, 50, 255]], flag7e=0)
            c.add_node("S", "W", 1, 1, z=20, pixels=[[200, 100, 100, 255]], flag7e=0, alpha=a, mode=mode)
            c.mark_full_dirty("W")
            px, _ = c.compose("W")
            row[f"m{mode}"] = px[0]
        alpha_sweep[str(a)] = row
    out["alpha_sweep_opaque"] = alpha_sweep
    return out


def case_mask_transition():
    # Mask gradient (0, 64, 128, 255) in B channel; verify jobs 0x66 (opaque+mask) and 0x68 (alpha+mask).
    mask_px = [[0, 0, 0, 255], [64, 64, 64, 255], [128, 128, 128, 255], [255, 255, 255, 255]]
    dst_px = [[20, 40, 60, 255]] * 4
    src_px_op = [[220, 200, 180, 255]] * 4
    src_px_al = [[220, 200, 180, 128]] * 4
    out = {}
    for tag, flag7e, src_px, ta, t_param, la in (
        ("op_ta0_t256", 0, src_px_op, 0, 256, 256),
        ("op_ta0_t0", 0, src_px_op, 0, 0, 256),
        ("op_ta0_t128_a128", 0, src_px_op, 0, 128, 128),
        ("al_ta0_t256", 1, src_px_al, 0, 256, 256),
        # Progress 0 schedules no job at all (the compositor's "TA=0 masked layer" skip); progress 1
        # with no softness is a hard threshold at mask 255.
        ("op_ta1_t256", 0, src_px_op, 1, 256, 256),
        ("al_ta1_t64_a128", 1, src_px_al, 1, 64, 128),
        ("op_ta64_t256", 0, src_px_op, 64, 256, 256),
        ("op_ta128_t256", 0, src_px_op, 128, 256, 256),
        ("op_ta128_t64", 0, src_px_op, 128, 64, 256),
        ("op_ta128_t64_a128", 0, src_px_op, 128, 64, 128),
        ("op_ta256_t256", 0, src_px_op, 256, 256, 256),
        ("al_ta128_t256", 1, src_px_al, 128, 256, 256),
        ("al_ta128_t64_a128", 1, src_px_al, 128, 64, 128),
    ):
        c = Compositor()
        c.add_node("W", None, 4, 1, is_group=True)
        c.add_node("M", "W", 4, 1, z=1, e=0, pixels=mask_px, flag7e=0)
        c.add_node("D", "W", 4, 1, z=10, pixels=dst_px, flag7e=0)
        c.add_node(
            "S",
            "W",
            4,
            1,
            z=20,
            pixels=src_px,
            flag7e=flag7e,
            alpha=la,
            mask_name="M",
            ta=ta,
            t_param=t_param,
        )
        c.mark_full_dirty("W")
        px, ev = c.compose("W")
        s_ev = [e for e in ev if e["child"] == "S"]
        out[tag] = {
            # The harness writes `ta` to img+0x7A (the transition progress, 0..256; 0 schedules no
            # job) and `t_param` to img+0x7C (the softness, 0..256).
            "params": {"flag7e": flag7e, "src_alpha": src_px[0][3], "progress": ta, "softness": t_param, "layer_a": la},
            "job": s_ev[0]["job"] if s_ev else None,
            "pixels": px,
        }
    assert out["op_ta0_t256"]["job"] is None and out["op_ta0_t256"]["pixels"] == dst_px
    assert out["op_ta256_t256"]["job"] == "0x65"
    assert out["op_ta128_t256"]["job"] == "0x66"
    assert out["al_ta128_t256"]["job"] == "0x68"
    return out


def case_mask_kernel_notes():
    """Masked jobs never write alpha; with softness 64 the opaque job 0x66 reads the mask byte of
    each colour channel, with softness 256 (threshold) and for the alpha job 0x68 only byte 0 (B)."""
    gradient = [[0, 0, 255, 255], [64, 0, 191, 255], [128, 0, 127, 255], [255, 0, 0, 255]]
    res = {}
    for tag, flag7e, sa, prog, soft, la, dpx, mask in (
        ("opaque_dst_alpha_200", 0, 255, 128, 256, 256, [20, 40, 60, 200], [[m, m, m, 255] for m in (0, 64, 128, 255)]),
        ("alpha_job_dst_alpha_200_sa128", 1, 128, 128, 256, 256, [20, 40, 60, 200], [[m, m, m, 255] for m in (0, 64, 128, 255)]),
        ("opaque_gradient_soft64", 0, 255, 128, 64, 256, [20, 40, 60, 255], gradient),
        ("opaque_gradient_soft256", 0, 255, 128, 256, 256, [20, 40, 60, 255], gradient),
        ("alpha_job_gradient_soft64", 1, 128, 128, 64, 256, [20, 40, 60, 255], gradient),
    ):
        c = Compositor()
        c.add_node("W", None, 4, 1, is_group=True)
        c.add_node("M", "W", 4, 1, z=1, e=0, pixels=mask, flag7e=0)
        c.add_node("D", "W", 4, 1, z=10, pixels=[dpx] * 4, flag7e=0)
        c.add_node("S", "W", 4, 1, z=20, pixels=[[220, 200, 180, sa]] * 4, flag7e=flag7e, alpha=la, mask_name="M", ta=prog, t_param=soft)
        c.mark_full_dirty("W")
        px, ev = c.compose("W")
        jobs = [e["job"] for e in ev if e["child"] == "S"]
        res[tag] = {"params": {"flag7e": flag7e, "src_alpha": sa, "progress": prog, "softness": soft, "layer_a": la, "dst": dpx}, "job": jobs[0] if jobs else None, "pixels": px}
    assert all(px[3] == 200 for px in res["opaque_dst_alpha_200"]["pixels"]), res["opaque_dst_alpha_200"]
    assert all(px[3] == 200 for px in res["alpha_job_dst_alpha_200_sa128"]["pixels"])
    assert res["opaque_gradient_soft64"]["pixels"][0] == [20, 40, 180, 255], res["opaque_gradient_soft64"]
    assert res["opaque_gradient_soft256"]["pixels"][0] == [20, 40, 60, 255], res["opaque_gradient_soft256"]
    assert res["alpha_job_gradient_soft64"]["pixels"][0] == [20, 40, 60, 255]
    return res


def case_odd_and_1d_surfaces():
    res = {}
    for w, h in ((1, 1), (1, 3), (3, 1), (3, 3)):
        c = Compositor()
        c.add_node("W", None, w, h, is_group=True)
        c.add_node("D", "W", w, h, z=10, pixels=[[10, 20, 30, 255]] * (w * h), flag7e=0)
        c.add_node("S", "W", w, h, z=20, pixels=[[110, 120, 130, 128]] * (w * h), flag7e=1, alpha=256)
        c.mark_full_dirty("W")
        px, ev = c.compose("W")
        res[f"{w}x{h}"] = {"count": len(px), "pixel0": px[0], "pixel_last": px[-1]}
        assert len(px) == w * h
        # SDK: 0x4020d4 MMX pair loop (w >= 2) uses alpha/256 (59,69,79,191); odd scalar tail uses
        # (alpha+1)/256 (60,70,80,255). Game build: 0x4020f8 gives (60,70,80,191) on the pair.
        pair = ppx_normal([10, 20, 30, 255], [110, 120, 130, 128]) if GAME else [59, 69, 79, 191]
        if w == 1:
            assert px[0] == [60, 70, 80, 255] and px[-1] == [60, 70, 80, 255]
        else:
            assert px[0] == pair and px[-1] == [60, 70, 80, 255], (w, h, px)
    return res


def case_cg_tid_ta_mask_pixels():
    """CG[T/TID/TA] on an opaque white layer over black with a 2x2 mask whose bytes are
    (B=230, G=11, R=b) for b in 0/64/128/255: the opaque job reads every channel byte, so the
    result is (255, 0, LUT[R]) per pixel. HORIZONTAL, then VERTICAL, then REVERSE are applied
    cumulatively to the mask layer by the real CGACT handler; progress 0 draws nothing, 256
    everything."""
    res = {}
    base = [[230, 11, b, 255] for b in (0, 64, 128, 255)]

    def run(tag, mask, progress, softness=64):
        c = Compositor()
        c.add_node("W", None, 2, 2, is_group=True)
        c.add_node("M", "W", 2, 2, z=1, e=0, pixels=mask, flag7e=0)
        c.add_node("D", "W", 2, 2, z=10, pixels=[[0, 0, 0, 255]] * 4, flag7e=0)
        c.add_node("S", "W", 2, 2, z=20, pixels=[[255, 255, 255, 255]] * 4, flag7e=0, alpha=0 if False else 256, mask_name="M", ta=progress, t_param=softness)
        c.mark_full_dirty("W")
        px, ev = c.compose("W")
        jobs = [e["job"] for e in ev if e["child"] == "S"]
        res[tag] = {"progress": progress, "softness": softness, "mask": mask, "job": jobs[0] if jobs else None, "pixels": px}

    # The ops run cumulatively on the same mask layer (as the port's capture test does); each op is
    # executed by the real CGACT handler on the previous mask pixels.
    if GAME:
        from uc_cgact_game import GamePixels as CGAct
    else:
        from uc_cgact import CGAct

    def apply(prev, kw):
        c = CGAct()
        c.setup_layer("A", 2, 2, [tuple(px) for px in prev])
        ret = c.command([(0, b"A"), (kw, 1)])
        assert ret == 0, (kw, ret)
        return [list(px) for px in c.state("A")["pixels"]]

    horizontal = apply(base, 41)
    vertical = apply(horizontal, 40)
    reverse = apply(vertical, 51)
    run("t0", base, 0)
    run("t128", base, 128)
    run("t128_horizontal", horizontal, 128)
    run("t128_vertical", vertical, 128)
    run("t128_reverse", reverse, 128)
    run("t256", base, 256)
    return res


def main():
    out = {
        "r1_z_order_and_reinsert": case_z_order_and_reinsert(),
        "r1_visibility_and_occluder": case_visibility_and_occluder(),
        "r1_r2_nested_group_and_flag7e": case_nested_group_and_flag7e(),
        "r2_coords_clipping_and_subdirty": case_coords_clipping_and_subdirty(),
        "r2_normal_file_sx_sy": case_normal_file_sx_sy(),
        "r2_cpu_blend_modes": case_cpu_blend_modes(),
        "r2_mask_transition_tid_ta": case_mask_transition(),
        "r7_odd_and_1d_surfaces": case_odd_and_1d_surfaces(),
        "r2_mask_kernel_notes": case_mask_kernel_notes(),
        "r2_cg_tid_ta_mask_pixels": case_cg_tid_ta_mask_pixels(),
    }
    suffix = "_game" if GAME else ""
    dst = EVIDENCE_ROOT / f"render_compositor_vectors{suffix}.json"
    with open(dst, "w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    print(f"render compositor vectors{suffix}: {len(out)}/{len(out)} suites passed -> {dst}")
    if GAME:
        # Compare every top-level case and every leaf with the SDK run.
        sdk = json.loads((EVIDENCE_ROOT / "render_compositor_vectors.json").read_text())
        report = {}
        for key, game_value in out.items():
            diffs = []

            def walk(path, a, b):
                a, b = json.loads(json.dumps(a)), json.loads(json.dumps(b))
                if isinstance(a, dict) and isinstance(b, dict):
                    assert a.keys() == b.keys(), (key, path)
                    for sub in a:
                        walk(f"{path}.{sub}" if path else sub, a[sub], b[sub])
                elif a != b:
                    diffs.append({"path": path, "sdk": a, "game": b})

            walk("", sdk[key], game_value)
            report[key] = {"identical": not diffs, "different_leaves": len(diffs), "leaves": diffs[:16]}
            print(f"{key}: {'identical' if not diffs else f'{len(diffs)} differing leaves'}")
        (EVIDENCE_ROOT / "render_compositor_vectors_game_diff.json").write_text(json.dumps(report, indent=1) + "\n")


if __name__ == "__main__":
    main()

