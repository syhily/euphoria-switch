#!/usr/bin/env python3
"""P0.1 Unicorn differential for 0.474 CG[T/TID/TA] mask transitions & CG[MID] channel."""
import json
import struct
from common import EVIDENCE_ROOT
from uc_compositor import Compositor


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
    # Sweep T x TA x A and compare all 256 entries of 0x767060 against scalar formula.
    mask_grad = [[m, 0, 255 - m, 255] for m in range(4)]  # B != R to prove B-channel selection
    results = {}
    checked_entries = 0
    for t in (1, 64, 128, 192, 255):
        for ta in (0, 1, 16, 64, 128, 255, 256):
            for la in (128, 256):
                c = Compositor()
                c.add_node("W", None, 4, 1, is_group=True)
                c.add_node("M", "W", 4, 1, z=1, e=0, pixels=[[0, 0, 255, 255], [64, 0, 191, 255], [128, 0, 127, 255], [255, 0, 0, 255]])
                c.add_node("D", "W", 4, 1, z=10, pixels=[[20, 40, 60, 255]] * 4, flag7e=0)
                c.add_node("S", "W", 4, 1, z=20, pixels=[[220, 200, 180, 255]] * 4, flag7e=0, alpha=la, mask_name="M", ta=t, t_param=ta)
                c.mark_full_dirty("W")
                px, _ = c.compose("W")
                actual_lut = list(struct.unpack("<256i", c.u.mem_read(0x767060, 1024)))
                ref_lut = expected_lut(t, ta, la)
                assert actual_lut == ref_lut, (t, ta, la, actual_lut[:8], ref_lut[:8])
                checked_entries += 256
                if (t, ta, la) in ((128, 0, 256), (128, 64, 256), (128, 128, 256), (128, 256, 256), (64, 64, 256), (192, 64, 256), (128, 64, 128)):
                    results[f"t{t}_ta{ta}_a{la}"] = {
                        "lut_samples_0_64_128_255": [actual_lut[0], actual_lut[64], actual_lut[128], actual_lut[255]],
                        "pixels_b_0_64_128_255": px,
                    }

    # Explicit polarity + channel check at T=128, TA=64, A=256:
    # Job 0x66 (flag7e=0, 0x402f40) applies LUT[mask[c]] per channel (B/G/R independently!):
    #   pixel 0 mask BGRA=(0,0,255,255) -> B=dst(20), G=dst(40), R=src(180)!
    #   pixel 3 mask BGRA=(255,0,0,255) -> B=src(220), G=dst(40), R=dst(60)!
    p_check = results["t128_ta64_a256"]["pixels_b_0_64_128_255"]
    assert p_check[0] == [20, 40, 180, 255], p_check
    assert p_check[3] == [220, 40, 60, 255], p_check
    # Explicit TA=0 uniform fade check at T=128, A=256: all 4 pixels fade ~50% (120/121) regardless of mask!
    p_ta0 = results["t128_ta0_a256"]["pixels_b_0_64_128_255"]
    assert all(px[0] in (120, 121) and px[1] in (120, 121) and px[2] == 120 for px in p_ta0), p_ta0

    # Job 0x68 (flag7e=1, 0x4148f8): reads ONLY mask byte 0 (Blue channel) for all RGB channels!
    c_al = Compositor()
    c_al.add_node("W", None, 4, 1, is_group=True)
    c_al.add_node("M", "W", 4, 1, z=1, e=0, pixels=[[0, 0, 255, 255], [64, 0, 191, 255], [128, 0, 127, 255], [255, 0, 0, 255]])
    c_al.add_node("D", "W", 4, 1, z=10, pixels=[[20, 40, 60, 255]] * 4, flag7e=0)
    c_al.add_node("S", "W", 4, 1, z=20, pixels=[[220, 200, 180, 255]] * 4, flag7e=1, alpha=256, mask_name="M", ta=128, t_param=64)
    c_al.mark_full_dirty("W")
    px_al, _ = c_al.compose("W")
    # pixel 0 (B=0, R=255): all 3 channels stay dst [20, 40, 60] (proves B-only!)
    # pixel 3 (B=255, R=0): all 3 channels reveal src [219, 199, 179] (src_a=255 -> 255/256; proves high-mask-first polarity!)
    assert px_al[0] == [20, 40, 60, 255], px_al
    assert px_al[3] == [219, 199, 179, 255], px_al
    results["job_0x68_flag7e1_b_channel_only"] = px_al
    return {"total_lut_entries_verified": checked_entries, "samples": results}


def case_mid_channel_and_ctor_defaults():
    # Verify real 0x45c7d4 image ctor defaults and real CG[MID=...] byte-0 (B channel) copy.
    c = Compositor()
    node = c.alloc(0x40, fill=0)
    c.e.cdecl(0x45C7D4, [node])
    img = c.r32(node + 0x34)
    defaults = {
        "live_e": c.u.mem_read(img + 0x81, 1)[0],
        "live_a": struct.unpack("<h", c.u.mem_read(img + 0x78, 2))[0],
        "t_7a": struct.unpack("<h", c.u.mem_read(img + 0x7A, 2))[0],
        "ta_7c": struct.unpack("<h", c.u.mem_read(img + 0x7C, 2))[0],
        "flag7e": c.u.mem_read(img + 0x7E, 1)[0],
        "w": c.i32(img + 0x70),
        "h": c.i32(img + 0x74),
    }
    assert defaults == {"live_e": 1, "live_a": 256, "t_7a": 256, "ta_7c": 0, "flag7e": 0, "w": 1, "h": 1}, defaults

    # Real CG[ID='L' MID='M'] (kw 0=ID, 31=MID): mask has B=0x33, G=0x77, R=0xBB, A=0xFF.
    c.add_node("W", None, 2, 2, is_group=True)
    c.add_node("L", "W", 2, 1, z=10, pixels=[[10, 20, 30, 255], [40, 50, 60, 255]], flag7e=0)
    c.add_node("M", "W", 2, 1, z=1, e=0, pixels=[[0x33, 0x77, 0xBB, 0xFF], [0x00, 0xFF, 0xFF, 0xFF]], flag7e=0)
    ret = c.run_cg([(0, b"L"), (31, b"M")])
    assert ret == 0, ret
    px = c.pixels("L")
    # Alpha becomes mask's byte 0 (Blue channel: 0x33 and 0x00), NOT Red (0xBB / 0xFF)!
    assert px == [[10, 20, 30, 0x33], [40, 50, 60, 0x00]], px
    assert c.img_meta("L")["flag7e"] == 1
    return {"ctor_defaults": defaults, "mid_result_bgra": px, "mid_sets_flag7e": c.img_meta("L")["flag7e"]}


def main():
    out = {
        "lut_and_polarity": case_lut_and_polarity(),
        "mid_channel_and_ctor_defaults": case_mid_channel_and_ctor_defaults(),
    }
    dst = EVIDENCE_ROOT / "p0_transition_mask_vectors.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    print(f"p0 transition/mask vectors: 2/2 suites passed ({out['lut_and_polarity']['total_lut_entries_verified']} LUT entries exact) -> {dst}")


if __name__ == "__main__":
    main()
