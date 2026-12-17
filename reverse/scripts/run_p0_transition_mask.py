#!/usr/bin/env python3
"""P0.1 Unicorn differential for 0.474 CG[T/TID/TA] mask transitions & CG[MID] channel: the LUT the
compositor builds (`0x767060`) against the integer reference for every T x TA x A, the masked jobs
`0x66`/`0x68` per-channel reads, and the image constructor's defaults plus CG[MID]'s byte-0 copy.

`--game` runs the same cases on game/euphoriaHD.exe through the compositor twin (LUT `0x768e00`,
the masked kernel's operand pair; ctor `0x45e9c4`; image fields +8). Output
`p0_transition_mask_vectors{_game}.json` and `p0_transition_mask_vectors_game_diff.json`.
"""

import json
import struct
import sys
from common import EVIDENCE_ROOT

GAME = "--game" in sys.argv
if GAME:
    import game_map
    from uc_compositor_game import Compositor

    LUT = game_map.displacement(0x402F40, 0x767060)
    CTOR = game_map.game_function(0x45C7D4)
    LIVE_A, T, TA, FLAG, LIVE_E, W, H = 0x80, 0x82, 0x84, 0x86, 0x89, 0x78, 0x7C
    for sdk, game in (
        (0x78, LIVE_A),
        (0x7A, T),
        (0x7C, TA),
        (0x7E, FLAG),
        (0x81, LIVE_E),
        (0x70, W),
        (0x74, H),
    ):
        assert game_map.paired(0x421911, sdk, game) or game_map.paired(
            0x42041C, sdk, game
        ), (hex(sdk), hex(game))
else:
    from uc_compositor import Compositor

    LUT, CTOR = 0x767060, 0x45C7D4
    LIVE_A, T, TA, FLAG, LIVE_E, W, H = 0x78, 0x7A, 0x7C, 0x7E, 0x81, 0x70, 0x74
SUFFIX = "_game" if GAME else ""


def expected_lut(t, ta, layer_a):
    """Exact integer reference for 0x421911 LUT construction at 0x767060."""
    lut = [0] * 256
    if ta == 256:
        cut = 256 - t
        for m in range(256):
            raw = 0 if m < cut else 256
            lut[m] = (raw * layer_a) >> 8
    else:
        for m in range(256):
            v = ((m * ta) >> 1) + (ta >> 1) * t - 128 * ta + t
            if v > 255:
                v = 255
            raw = v + 1
            lut[m] = (raw * layer_a) >> 8
    return lut


def case_lut_and_polarity():
    mask_grad = [[m, 0, 255 - m, 255] for m in range(4)]
    results = {}
    checked_entries = 0
    for t in (1, 64, 128, 192, 255):
        for ta in (0, 1, 16, 64, 128, 255, 256):
            for la in (128, 256):
                c = Compositor()
                c.add_node("W", None, 4, 1, is_group=True)
                c.add_node(
                    "M",
                    "W",
                    4,
                    1,
                    z=1,
                    e=0,
                    pixels=[
                        [0, 0, 255, 255],
                        [64, 0, 191, 255],
                        [128, 0, 127, 255],
                        [255, 0, 0, 255],
                    ],
                )
                c.add_node(
                    "D", "W", 4, 1, z=10, pixels=[[20, 40, 60, 255]] * 4, flag7e=0
                )
                c.add_node(
                    "S",
                    "W",
                    4,
                    1,
                    z=20,
                    pixels=[[220, 200, 180, 255]] * 4,
                    flag7e=0,
                    alpha=la,
                    mask_name="M",
                    ta=t,
                    t_param=ta,
                )
                c.mark_full_dirty("W")
                px, _ = c.compose("W")
                actual_lut = list(struct.unpack("<256i", c.u.mem_read(LUT, 1024)))
                ref_lut = expected_lut(t, ta, la)
                assert actual_lut == ref_lut, (t, ta, la, actual_lut[:8], ref_lut[:8])
                checked_entries += 256
                if (t, ta, la) in (
                    (128, 0, 256),
                    (128, 64, 256),
                    (128, 128, 256),
                    (128, 256, 256),
                    (64, 64, 256),
                    (192, 64, 256),
                    (128, 64, 128),
                ):
                    results[f"t{t}_ta{ta}_a{la}"] = {
                        "lut_samples_0_64_128_255": [
                            actual_lut[0],
                            actual_lut[64],
                            actual_lut[128],
                            actual_lut[255],
                        ],
                        "pixels_b_0_64_128_255": px,
                    }

    p_check = results["t128_ta64_a256"]["pixels_b_0_64_128_255"]
    assert p_check[0] == [20, 40, 180, 255], p_check
    assert p_check[3] == [220, 40, 60, 255], p_check
    p_ta0 = results["t128_ta0_a256"]["pixels_b_0_64_128_255"]
    assert all(
        px[0] in (120, 121) and px[1] in (120, 121) and px[2] == 120 for px in p_ta0
    ), p_ta0

    c_al = Compositor()
    c_al.add_node("W", None, 4, 1, is_group=True)
    c_al.add_node(
        "M",
        "W",
        4,
        1,
        z=1,
        e=0,
        pixels=[
            [0, 0, 255, 255],
            [64, 0, 191, 255],
            [128, 0, 127, 255],
            [255, 0, 0, 255],
        ],
    )
    c_al.add_node("D", "W", 4, 1, z=10, pixels=[[20, 40, 60, 255]] * 4, flag7e=0)
    c_al.add_node(
        "S",
        "W",
        4,
        1,
        z=20,
        pixels=[[220, 200, 180, 255]] * 4,
        flag7e=1,
        alpha=256,
        mask_name="M",
        ta=128,
        t_param=64,
    )
    c_al.mark_full_dirty("W")
    px_al, _ = c_al.compose("W")
    assert px_al[0] == [20, 40, 60, 255], px_al
    assert px_al[3] == [219, 199, 179, 255], px_al
    results["job_0x68_flag7e1_b_channel_only"] = px_al
    return {"total_lut_entries_verified": checked_entries, "samples": results}


def case_kernel_edges():
    mask_grad = [
        [0, 0, 255, 255],
        [64, 0, 191, 255],
        [128, 0, 127, 255],
        [255, 0, 0, 255],
    ]
    cases = (
        ("t128_ta65_a256_op", 128, 65, 256, 0, 255, 255),
        ("t128_ta65_a128_op", 128, 65, 128, 0, 255, 255),
        ("t128_ta65_a256_op_alpha", 128, 65, 256, 0, 128, 200),
        ("t128_ta65_a256_al", 128, 65, 256, 1, 255, 255),
        ("t128_ta65_a128_al", 128, 65, 128, 1, 128, 255),
        ("t192_ta65_a256_op", 192, 65, 256, 0, 255, 255),
    )
    out = {}
    for tag, t, ta, la, flag7e, sa, dst_a in cases:
        c = Compositor()
        c.add_node("W", None, 4, 1, is_group=True)
        c.add_node("M", "W", 4, 1, z=1, e=0, pixels=mask_grad)
        c.add_node(
            "D", "W", 4, 1, z=10, pixels=[[20, 40, 60, dst_a]] * 4, flag7e=0
        )
        c.add_node(
            "S",
            "W",
            4,
            1,
            z=20,
            pixels=[[220, 200, 180, sa]] * 4,
            flag7e=flag7e,
            alpha=la,
            mask_name="M",
            ta=t,
            t_param=ta,
        )
        c.mark_full_dirty("W")
        px, ev = c.compose("W")
        jobs = [e["job"] for e in ev if e["child"] == "S"]
        job = jobs[0] if jobs else None
        assert job == ("0x68" if flag7e else "0x66"), (tag, job)
        out[tag] = {
            "params": {
                "progress": t,
                "softness": ta,
                "layer_a": la,
                "flag7e": flag7e,
                "src_alpha": sa,
                "dst_alpha": dst_a,
            },
            "job": job,
            "mask": mask_grad,
            "dst": [20, 40, 60, dst_a],
            "src": [220, 200, 180, sa],
            "pixels": px,
        }
    return out


def case_mid_channel_and_ctor_defaults():
    c = Compositor()
    node = c.alloc(0x40, fill=0)
    c.e.cdecl(CTOR, [node])
    img = c.r32(node + 0x34)
    defaults = {
        "live_e": c.u.mem_read(img + LIVE_E, 1)[0],
        "live_a": struct.unpack("<h", c.u.mem_read(img + LIVE_A, 2))[0],
        "t_7a": struct.unpack("<h", c.u.mem_read(img + T, 2))[0],
        "ta_7c": struct.unpack("<h", c.u.mem_read(img + TA, 2))[0],
        "flag7e": c.u.mem_read(img + FLAG, 1)[0],
        "w": c.i32(img + W),
        "h": c.i32(img + H),
    }
    assert defaults == {
        "live_e": 1,
        "live_a": 256,
        "t_7a": 256,
        "ta_7c": 0,
        "flag7e": 0,
        "w": 1,
        "h": 1,
    }, defaults

    c.add_node("W", None, 2, 2, is_group=True)
    c.add_node(
        "L", "W", 2, 1, z=10, pixels=[[10, 20, 30, 255], [40, 50, 60, 255]], flag7e=0
    )
    c.add_node(
        "M",
        "W",
        2,
        1,
        z=1,
        e=0,
        pixels=[[0x33, 0x77, 0xBB, 0xFF], [0x00, 0xFF, 0xFF, 0xFF]],
        flag7e=0,
    )
    ret = c.run_cg([(0, b"L"), (31, b"M")])
    assert ret == 0, ret
    px = c.pixels("L")
    assert px == [[10, 20, 30, 0x33], [40, 50, 60, 0x00]], px
    assert c.img_meta("L")["flag7e"] == 1
    return {
        "ctor_defaults": defaults,
        "mid_result_bgra": px,
        "mid_sets_flag7e": c.img_meta("L")["flag7e"],
    }


def main():
    out = {
        "lut_and_polarity": case_lut_and_polarity(),
        "kernel_edges": case_kernel_edges(),
        "mid_channel_and_ctor_defaults": case_mid_channel_and_ctor_defaults(),
    }
    dst = EVIDENCE_ROOT / f"p0_transition_mask_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    if GAME:
        sdk = json.loads(
            (EVIDENCE_ROOT / "p0_transition_mask_vectors.json").read_text()
        )
        report = {
            k: {"identical": sdk[k] == json.loads(json.dumps(v))}
            for k, v in out.items()
        }
        report["identical_cases"] = sum(1 for r in report.values() if r["identical"])
        report["twins"] = {"lut": hex(LUT), "image_ctor": hex(CTOR)}
        (EVIDENCE_ROOT / "p0_transition_mask_vectors_game_diff.json").write_text(
            json.dumps(report, indent=1) + "\n"
        )
        print(
            f"p0 transition/mask vectors game vs sdk: {report['identical_cases']}/{len(report) - 2} identical"
        )
    print(json.dumps(out, indent=2))
    print(
        f"p0 transition/mask vectors: 3/3 suites passed ({out['lut_and_polarity']['total_lut_entries_verified']} LUT entries exact) -> {dst}"
    )


if __name__ == "__main__":
    main()
