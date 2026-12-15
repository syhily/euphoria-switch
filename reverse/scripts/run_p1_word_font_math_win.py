#!/usr/bin/env python3
"""P1.3 & P1.4 Unicorn vectors for WORD (0x450780), FONTINFO (0x43d104), MATH (0x440714), MATH3D (0x440d50), WINDOWINFO (0x450130)."""
from uc_cmd import CmdHarness
import json
import math
import struct
import sys
from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_ESP
from uc_cmd import CmdHarness, GAME, handler_for, write_diff

if GAME:
    import game_map

    WORD, FONTINFO, MATH, MATH3D, WINDOWINFO = (handler_for(a) for a in (0x450780, 0x43D104, 0x440714, 0x440D50, 0x450130))
    _wi = game_map.function_pairs(0x450130, WINDOWINFO, 0x800)
    TEXT_CTX, HWND_TABLE, WIN_TABLE = (int(_wi[k][0], 16) for k in ("0x7e0584", "0x7e0494", "0x7e06ec"))
    HWND_TABLE_LAST = HWND_TABLE + 4  # [1] of the window-number -> slot table
    FULLSCREEN, FULLSCREEN2 = int(_wi["0x7e0360"][0], 16), int(_wi["0x7e0364"][0], 16)
    MT_STATE, MT_INDEX = (game_map.union_displacement(a, lambda c: c >= 0x500000) for a in (0x5C5040, 0x5966D8))
    FONT_NUM = None  # 0x7e0594 has no pair: the handler does not read it (the suite sets it speculatively)
else:
    WORD, FONTINFO, MATH, MATH3D, WINDOWINFO = 0x450780, 0x43D104, 0x440714, 0x440D50, 0x450130
    TEXT_CTX, HWND_TABLE, HWND_TABLE_LAST, WIN_TABLE = 0x7E0584, 0x7E0494, 0x7E0498, 0x7E06EC
    FULLSCREEN, FULLSCREEN2 = 0x7E0360, 0x7E0364
    MT_STATE, MT_INDEX = 0x5C5040, 0x5966D8
    FONT_NUM = 0x7E0594
SUFFIX = "_game" if GAME else ""


def case_word_style_snapshot():
    # WORD (cmd 90 in SDK / 91 in game, 0x450780) has ZERO inline tag parsing:
    # copies raw bytes into text_ctx+0x38 and snapshots font style arrays per char using 0x5960a0 lead table.
    h = CmdHarness()
    ctx = h.alloc(0x100, fill=0)
    h.e.p32(TEXT_CTX, ctx)
    text_buf = h.alloc(0x2400, fill=0)
    flag_buf = h.alloc(0x2400, fill=0)
    sx_arr = h.alloc(0x2000, fill=0)
    sy_arr = h.alloc(0x2000, fill=0)
    pitch_arr = h.alloc(0x2000, fill=0)
    col_arr = h.alloc(0x4000, fill=0)
    col2_arr = h.alloc(0x4000, fill=0)
    grad_arr = h.alloc(0x1000, fill=0)
    bold_arr = h.alloc(0x1000, fill=0)
    aa_arr = h.alloc(0x1000, fill=0)

    h.e.p32(ctx + 0x04, 24)        # pitch
    h.e.p32(ctx + 0x20, 20)        # font SX
    h.e.p32(ctx + 0x24, 22)        # font SY
    h.e.p32(ctx + 0x28, 0x112233)  # COLOR
    h.e.p32(ctx + 0x2C, 0x445566)  # COLOR2
    h.u.mem_write(ctx + 0x30, bytes([2, 1, 3]))  # gradation=2, bold=1, aa=3
    h.e.p32(ctx + 0x38, text_buf)
    h.e.p32(ctx + 0x3C, flag_buf)
    h.e.p32(ctx + 0x40, sx_arr)
    h.e.p32(ctx + 0x44, sy_arr)
    h.e.p32(ctx + 0x48, pitch_arr)
    h.e.p32(ctx + 0x4C, col_arr)
    h.e.p32(ctx + 0x50, col2_arr)
    h.e.p32(ctx + 0x54, grad_arr)
    h.e.p32(ctx + 0x58, bold_arr)
    h.e.p32(ctx + 0x5C, aa_arr)
    h.e.p32(ctx + 0x60, 0)         # byte_len
    h.e.p32(ctx + 0x64, 0)         # char_len

    # Pass raw bytes including literal "\[r]" to prove WORD does NOT strip/parse tags!
    raw_msg = "Aあ\\rB".encode("cp932")  # A(1) あ(2) \(1) r(1) B(1) -> 5 chars, 6 bytes
    # WORD uses raw arg bytes directly from ctx+0x8020 + 0x65ff44, len at 0x65fda4 (via 0x41ff31 kw 0).
    ret = h.run_handler(WORD, 90, [(0, raw_msg)], kw_types={0: 2})
    assert ret == 0, ret
    byte_len = h.r32(ctx + 0x60)
    char_len = h.r32(ctx + 0x64)
    stored_text = bytes(h.u.mem_read(text_buf, byte_len))
    flags = bytes(h.u.mem_read(flag_buf, char_len)).decode("ascii")
    pitches = list(struct.unpack(f"<{char_len}H", h.u.mem_read(pitch_arr, char_len * 2)))
    sxs = list(struct.unpack(f"<{char_len}H", h.u.mem_read(sx_arr, char_len * 2)))
    sys_ = list(struct.unpack(f"<{char_len}H", h.u.mem_read(sy_arr, char_len * 2)))
    cols = list(struct.unpack(f"<{char_len}I", h.u.mem_read(col_arr, char_len * 4)))
    assert stored_text == raw_msg, (stored_text, raw_msg)
    assert flags == "12111", flags
    assert pitches == [12, 24, 12, 12, 12], pitches
    assert sxs == [20] * 5 and sys_ == [22] * 5 and cols == [0x112233] * 5

    # Buffer limit: byte_len + len - 1 >= 0x1ffe triggers error 0x18e70 and returns -1.
    h.e.p32(ctx + 0x60, 0x1FFA)
    ret_ov = h.run_handler(WORD, 90, [(0, b"123456")], kw_types={0: 2})
    assert ret_ov == 0xFFFFFFFF and h.errors == [("0x45cb70", 0x18E70)], (ret_ov, h.errors)
    return {
        "stored_bytes_hex": stored_text.hex(),
        "flags": flags,
        "pitches": pitches,
        "overflow_error": [hex(ret_ov), h.errors[0][1]],
    }


def case_fontinfo():
    # FONTINFO (cmd 22, 0x43d104): 0:NO 1:NAME 2:ANTIALIASING 3:COLOR 4:COLOR2 5:GRADATION
    # 6:ROTATION 7:DRAWMODE 8:SX 9:SY 10:BOLD 11:NUM 12:PITCH 13:LANG 14:X 15:Y 16:SET 17:SETSTR 18:LET
    h = CmdHarness()
    ctx = h.alloc(0x100, fill=0)
    h.e.p32(TEXT_CTX, ctx)
    h.e.p32(ctx + 0x20, 24)         # SX
    h.e.p32(ctx + 0x24, 26)         # SY
    h.e.p32(ctx + 0x28, 0xABCDEF)   # COLOR
    h.e.p32(ctx + 0x2C, 0x123456)   # COLOR2
    h.u.mem_write(ctx + 0x34, b"\x01")  # ANTIALIASING
    if FONT_NUM is not None:  # enumerated font NUM (if stored there; we observe whatever real handler reads!)
        h.e.p32(FONT_NUM, 42)
    h.decl_var(1060, 1, dims=(), init=[-1])

    out = {}
    for name, kw in (("ANTIALIASING", 2), ("COLOR", 3), ("COLOR2", 4), ("SX", 8), ("SY", 9)):
        h.decl_var(1060, 1, dims=(), init=[-1])
        r = h.run_handler(FONTINFO, 22, [(kw, h.pkt_int(1)), (18, h.pkt_var(1060))])
        out[name] = {"ret": r, "val": h.read_var(1060)["values"][0]}
    assert out["COLOR"]["val"] == 0xABCDEF
    assert out["COLOR2"]["val"] == 0x123456
    assert out["SX"]["val"] == 24 and out["SY"]["val"] == 26
    assert out["ANTIALIASING"]["val"] == 1
    return out


def case_math_and_math3d():
    # MATH (cmd 46, 0x440714) kw: 0:LET 1:SET 2:SET2 3:SETSTR 4:SIN 5:ASIN 6:SINH 7:COS 8:ACOS 9:COSH
    # 10:TAN 11:ATAN 12:ATAN2 13:TANH 14:FABS 15:ABS 16:LOG 17:LOG10 18:SQRT 19:POW 20:RND 21:CRC
    h = CmdHarness()
    h.decl_var(1070, 2, dims=(), init=[0.0])  # FLT target
    h.decl_var(1071, 1, dims=(), init=[0])    # INT target

    # Test SIN(pi/2), COS(pi), SQRT(9.0), POW(2.0, 5.0), ATAN2(1.0, 1.0)
    # Note: 12-byte arg record val_type=2 selects 0x7e064c (0x41d940 float evaluator).
    m_res = {}
    for label, args, slot in (
        ("sin_pi_2", [(0, h.pkt_var(1070)), (1, h.pkt_flt(math.pi / 2), 0, 2), (4, h.pkt_int(1))], 1070),
        ("cos_pi", [(0, h.pkt_var(1070)), (1, h.pkt_flt(math.pi), 0, 2), (7, h.pkt_int(1))], 1070),
        ("sqrt_9", [(0, h.pkt_var(1070)), (1, h.pkt_flt(9.0), 0, 2), (14, h.pkt_int(1))], 1070),
        ("pow_2_5", [(0, h.pkt_var(1070)), (1, h.pkt_flt(2.0), 0, 2), (2, h.pkt_flt(5.0), 0, 2), (19, h.pkt_int(1))], 1070),
        ("atan2_1_1", [(0, h.pkt_var(1070)), (1, h.pkt_flt(1.0), 0, 2), (2, h.pkt_flt(1.0), 0, 2), (12, h.pkt_int(1))], 1070),
    ):
        r = h.run_handler(MATH, 46, args, kw_types={1: 2, 2: 2})
        m_res[label] = {"ret": r, "val": round(h.read_var(slot)["values"][0], 12)}
    assert abs(m_res["sin_pi_2"]["val"] - 1.0) < 1e-9, m_res
    assert abs(m_res["cos_pi"]["val"] - (-1.0)) < 1e-9, m_res
    assert abs(m_res["sqrt_9"]["val"] - 3.0) < 1e-9, m_res
    assert abs(m_res["pow_2_5"]["val"] - 32.0) < 1e-9, m_res
    assert abs(m_res["atan2_1_1"]["val"] - math.pi / 4) < 1e-9, m_res

    # Test RND (kw 20) with deterministic MT19937 seed!
    # Seed MT19937 state at 0x5c5040 (index at 0x5966d8) via real init function or direct state.
    # First check MT19937 seed 5489 standard vector: first u32 = 3499211612 (0xd091bb5c)!
    mt = [0] * 624
    mt[0] = 5489
    for i in range(1, 624):
        mt[i] = (1812433253 * (mt[i - 1] ^ (mt[i - 1] >> 30)) + i) & 0xFFFFFFFF
    h.u.mem_write(MT_STATE, struct.pack("<624I", *mt))
    h.e.p32(MT_INDEX, 624)
    # RND[SET=10, SET2=20] (inclusive [10, 20], range=11) -> 10 + (3499211612 % 11)
    h.run_handler(MATH, 46, [(0, h.pkt_var(1071)), (1, h.pkt_int(10), 0, 1), (2, h.pkt_int(20), 0, 1), (20, h.pkt_int(1))], kw_types={1: 2, 2: 2})
    rnd1 = h.read_var(1071)["values"][0]
    exp_rnd1 = 10 + (3499211612 % 11)
    assert rnd1 == exp_rnd1, (rnd1, exp_rnd1)
    # Reversed bounds SET=20, SET2=10 -> automatically swaps to [10, 20]!
    h.u.mem_write(MT_STATE, struct.pack("<624I", *mt))
    h.e.p32(MT_INDEX, 624)
    h.run_handler(MATH, 46, [(0, h.pkt_var(1071)), (1, h.pkt_int(20), 0, 1), (2, h.pkt_int(10), 0, 1), (20, h.pkt_int(1))], kw_types={1: 2, 2: 2})
    rnd_rev = h.read_var(1071)["values"][0]
    assert rnd_rev == exp_rnd1, (rnd_rev, exp_rnd1)
    m_res["rnd_mt19937_seed5489_10_20"] = rnd1
    m_res["rnd_reversed_20_10"] = rnd_rev

    # MATH3D (cmd 47, 0x440d50) kw: 0:INT, 1:FLT
    # INT[0..6]: [unused, cam_id(1), obj_id(2), rel_flag(0), mode(0), screen_w(1024), screen_h(768)]
    # FLT[0..35]: camera/object positions, pivot, scale, outputs written to FLT[31..34]!
    # Test perspective scale 2^((cam_z - obj_z)/100) with cam_z=100, obj_z=0 -> scale = 2.0!
    h.decl_var(1080, 1, dims=(16,), init=[0, 1, 2, 0, 0, 1024, 768, 0] + [0] * 8)
    flt_in = [0.0] * 40
    flt_in[1] = 0.0     # cam_x
    flt_in[2] = 0.0     # cam_y
    flt_in[3] = 100.0   # cam_z (local_138 / dVar1)
    flt_in[10] = 100.0  # obj_x (local_128)
    flt_in[11] = 50.0   # obj_y (local_120)
    flt_in[12] = 0.0    # obj_z (local_130)
    flt_in[16] = 100.0  # scale_x (%)
    flt_in[17] = 100.0  # scale_y (%)
    flt_in[20] = 100.0  # pos_scale_x (% -> /100 = 1.0)
    flt_in[21] = 100.0  # pos_scale_y (% -> /100 = 1.0)
    h.decl_var(1081, 2, dims=(40,), init=flt_in)
    r3d = h.run_handler(MATH3D, 47, [(0, h.pkt_var(1080)), (1, h.pkt_var(1081))])
    flt_out = h.read_var(1081)["values"]
    m_res["math3d_ret"] = r3d
    m_res["math3d_out_31_34"] = [round(v, 6) for v in flt_out[31:35]]
    return m_res


def case_windowinfo():
    # WINDOWINFO (cmd 89, 0x450130):
    # 0:NO 1:LET 2:EXIST 3:A 4:E 5:ACTIVE 6:CAPTION 7:X 8:Y 9:Z 10:SX 11:SY 12:WSX 13:WSY 14:DISPLAYNO 15:FULLSCREEN 16:FULLSCREEN2
    h = CmdHarness()
    win0 = h.alloc(0x400, fill=0)
    # 0x7e0494[no] maps window number -> slot index (-1 = absent)
    h.e.p32(HWND_TABLE, 0)
    h.e.p32(HWND_TABLE_LAST, 0xFFFFFFFF)
    h.e.p32(WIN_TABLE, win0)
    h.e.p32(win0 + 0x04, 100)       # X
    h.e.p32(win0 + 0x08, 200)       # Y
    h.e.p32(win0 + 0x0C, 1024)      # SX (client width)
    h.e.p32(win0 + 0x10, 768)       # SY (client height)
    h.u.mem_write(win0 + 0x18, b"\x01")  # E
    h.u.mem_write(win0 + 0x14, struct.pack("<H", 256))  # A
    h.u.mem_write(win0 + 0x2A8, b"\x01")  # ACTIVE
    h.u.mem_write(FULLSCREEN, b"\x00")      # FULLSCREEN
    h.u.mem_write(FULLSCREEN2, b"\x01")      # FULLSCREEN2

    res = {}
    for label, no, kw in (
        ("exist_win0", 0, 2),
        ("exist_win1_missing", 1, 2),
        ("e_win0", 0, 4),
        ("active_win0", 0, 5),
        ("sx_win0", 0, 10),
        ("sy_win0", 0, 11),
        ("fullscreen_win0", 0, 15),
        ("fullscreen2_win0", 0, 16),
    ):
        h.decl_var(1090, 1, dims=(), init=[-99])
        r = h.run_handler(WINDOWINFO, 89, [(0, h.pkt_int(no)), (1, h.pkt_var(1090)), (kw, h.pkt_int(1))])
        res[label] = {"ret": r, "val": h.read_var(1090)["values"][0]}
    assert res["exist_win0"]["val"] == 1
    assert res["exist_win1_missing"]["val"] == 0
    assert res["sx_win0"]["val"] == 1024 and res["sy_win0"]["val"] == 768
    assert res["fullscreen_win0"]["val"] == 0 and res["fullscreen2_win0"]["val"] == 1
    return res


def main():
    out = {
        "p1_3_word_style_snapshot": case_word_style_snapshot(),
        "p1_3_fontinfo": case_fontinfo(),
        "p1_4_math_and_math3d": case_math_and_math3d(),
        "p1_4_windowinfo": case_windowinfo(),
    }
    dst = EVIDENCE_ROOT / f"p1_word_font_math_win_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    print(f"p1 word/font/math/window vectors{SUFFIX}: 4/4 suites passed -> {dst}")
    if GAME:
        write_diff("p1_word_font_math_win_vectors", out, {"word": WORD, "fontinfo": FONTINFO, "math": MATH, "math3d": MATH3D, "windowinfo": WINDOWINFO})


if __name__ == "__main__":
    main()
