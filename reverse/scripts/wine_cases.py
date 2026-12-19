"""Build shared Wine/Unicorn case inputs and run the Unicorn reference oracle.

Generates deterministic memory-patch inputs from ysc.ybn and PE constants (never runs Unicorn
or Wine when generating patches, and never touches reverse/evidence/). Unicorn reference mode
executes the real PE machine code with the exact same memory patches and equivalent IAT stub
semantics (DialogBoxParamA ret 20 / ShowCursor ret 4, return 1, counters at fixed arena VAs).
"""

import argparse
import hashlib
import json
import struct
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from paths import extracted_ysbin, game_exe_path, sdk_exe_path, work_root

ARENA_BASE = 0x10000000
ARENA_SIZE = 0x08000000
SCRATCH_BASE = 0x18000000
SCRATCH_SIZE = 0x01000000
COUNTS_ADDR = 0x10F00000

IAT_COUNTER_CODE = {
    "DialogBoxParamA": 1,
    "ShowCursor": 1,
}

def parse_ysc_cmds(path):
    b = Path(path).read_bytes()
    assert b[:4] == b"YSCM"
    import struct as _st
    count = _st.unpack_from("<I", b, 8)[0]
    at = 0x10
    cmds = []
    for _ in range(count):
        end = b.index(b"\x00", at)
        name = b[at:end].decode("ascii")
        argc = b[end + 1]
        p = end + 2
        args = []
        for _ in range(argc):
            ae = b.index(b"\x00", p)
            aname = b[p:ae].decode("ascii", "replace")
            args.append((aname, b[ae + 1], b[ae + 2]))
            p = ae + 3
        cmds.append((name, args))
        at = p
    return cmds

def build_consts(is_game):
    if is_game:
        return {
            "build": "game",
            "crt_base": 0x5B4480,
            "crts": [0x403228, 0x401A88, 0x4019A0, 0x401780],
            "heap_g": 0x7E8F8C,
            "ctx_g": 0x7E4474,
            "node_g": 0x7E4478,
            "pc_g": 0x7E4488,
            "argc_g": 0x7E448C,
            "ts_lo": 0x7E40F8,
            "ts_hi": 0x7E40FC,
            "stop_g": 0x7E459C,
            "ret_byte_g": 0x7E4214,
            "mode_byte_g": 0x7E42DC,
            "mode_5967_g": 0x597700,
            "msg_mode_g": 0x7E4228,
            "modal_guard": 0x5C6C24,
            "modal_fn": 0x459C74,
            "msg_buf": 0x789980,
            "cmd_names_g": 0x7E4490,
            "kw_names_g": 0x7E4494,
            "flag_tab_g": 0x7E4498,
            "kind_tab_g": 0x7E449C,
            "man_tab_g": 0x7E4580,
            "man_cnt_g": 0x7E44A0,
            "vars_g": 0x7E447C,
            "label_tab_g": 0x7E46F0,
            "tag_tab": 0x79AC00,
            "temp_str_tab": 0x798F60,
            "tag_init": 0x45CFB0,
            "int_eval": 0x41DD74,
            "int_eval2": 0x41DDA4,
            "flt_eval": 0x41DE24,
            "flt_eval2": 0x41DDF8,
            "flt_extra": 0x41DDF8,
            "int_stack0": 0x794F60,
            "str_eval3": 0x41DC28,
            "str_eval4": 0x41DD40,
            "eval_tab_g": 0x7E45E4,
            "str_tab_g": 0x7E4620,
            "kw_table": 0x662A40,
            "arg_int": 0x662020,
            "arg_str": 0x6628A0,
            "kw_arr": 0x661800,
            "type_arr": 0x6619A0,
            "op_arr": 0x661E80,
            "len_arr": 0x661B40,
            "off_arr": 0x661CE0,
            "lvalue_a": 0x662340,
            "lvalue_b": 0x6624E0,
            "lvalue_flag": 0x662680,
            "lvalue_src_a": 0x794F00,
            "lvalue_src_b": 0x794F08,
            "lvalue_src_flag": 0x794F11,
            "dec": 0x420415,
            "ser": 0x44BAD0,
            "deser": 0x449F20,
            "gosub": 0x43EAA4,
            "gosub_dec": 0x43EFC1,
            "if_handler": 0x43F49C,
            "ifblend": 0x43F55C,
            "error_handler": 0x45CA6C,
            "cg_handler": 0x420900,
            "sched": 0x4042B8,
            "reps": [0x45EEF0, 0x45EF20, 0x45EF50, 0x45EF7C],
            "stop_store_eips": [0x45F040, 0x45F09A, 0x45F040, 0x45F09A],
            "iat_dialog": 0x57033C,
            "iat_sc": 0x57031C,
            "malloc": 0x46155C,
            "realloc": 0x4618A8,
            "free": 0x4617BF,
        }
    return {
        "build": "sdk",
        "crt_base": 0x5B3480,
        "crts": [0x403184, 0x401A88, 0x4019A0, 0x401780],
        "heap_g": 0x7E4FCC,
        "ctx_g": 0x7E04C4,
        "node_g": 0x7E04C8,
        "pc_g": 0x7E04D8,
        "argc_g": 0x7E04DC,
        "ts_lo": 0x7E0158,
        "ts_hi": 0x7E015C,
        "stop_g": 0x7E05E8,
        "ret_byte_g": 0x7E0274,
        "mode_byte_g": 0x7E033C,
        "mode_5967_g": 0x596700,
        "msg_mode_g": 0x7E0288,
        "modal_guard": 0x5C5024,
        "modal_fn": 0x457AC4,
        "msg_buf": 0x787BE0,
        "cmd_names_g": 0x7E04E0,
        "kw_names_g": 0x7E04E4,
        "flag_tab_g": 0x7E04E8,
        "kind_tab_g": 0x7E04EC,
        "man_tab_g": 0x7E05D0,
        "man_cnt_g": 0x7E04F0,
        "vars_g": 0x7E04CC,
        "label_tab_g": 0x7E073C,
        "tag_tab": 0x798E60,
        "temp_str_tab": 0x7971C0,
        "tag_init": 0x45AF90,
        "int_eval": 0x41D890,
        "int_eval2": 0x41D8C0,
        "flt_eval": 0x41D940,
        "flt_eval2": 0x41D914,
        "flt_extra": 0x41D914,
        "int_stack0": 0x7931C0,
        "str_eval3": 0x41D744,
        "str_eval4": 0x41D85C,
        "eval_tab_g": 0x7E0630,
        "str_tab_g": 0x7E066C,
        "kw_table": 0x660CA0,
        "arg_int": 0x660280,
        "arg_str": 0x660B00,
        "kw_arr": 0x65FA60,
        "type_arr": 0x65FC00,
        "op_arr": 0x6600E0,
        "len_arr": 0x65FDA0,
        "off_arr": 0x65FF40,
        "lvalue_a": 0x6605A0,
        "lvalue_b": 0x660740,
        "lvalue_flag": 0x6608E0,
        "lvalue_src_a": 0x793160,
        "lvalue_src_b": 0x793168,
        "lvalue_src_flag": 0x793171,
        "dec": 0x41FF31,
        "ser": 0x44A77C,
        "deser": 0x448D80,
        "gosub": 0x43DDC8,
        "gosub_dec": 0x43E2E5,
        "if_handler": 0x43E7C0,
        "ifblend": 0x43E880,
        "error_handler": 0x45AA4C,
        "cg_handler": 0x42041C,
        "sched": 0x404208,
        "reps": [0x45CB10, 0x45CB40, 0x45CB70, 0x45CB9C],
        "stop_store_eips": [0x45CC60, 0x45CCBA, 0x45CC60, 0x45CCBA],
        "iat_dialog": 0x56D334,
        "iat_sc": 0x56D314,
        "malloc": 0x45F17C,
        "realloc": 0x45F4C8,
        "free": 0x45F3DF,
    }

class PatchSet:
    def __init__(self):
        self._ops = []

    def write(self, addr, data):
        data = bytes(data)
        if data:
            self._ops.append((int(addr) & 0xFFFFFFFF, data))

    def u32(self, addr, v):
        self.write(addr, struct.pack("<I", v & 0xFFFFFFFF))

    def u16(self, addr, v):
        self.write(addr, struct.pack("<H", v & 0xFFFF))

    def u8(self, addr, v):
        self.write(addr, bytes([v & 0xFF]))

    def fill(self, addr, val, size):
        self.write(addr, bytes([val & 0xFF]) * size)

def i64pkt(v):
    v &= 0xFFFFFFFFFFFFFFFF
    if v >= (1 << 63):
        v -= (1 << 64)
    return bytes([0x4C, 8, 0]) + struct.pack("<q", v)

def f64pkt(v):
    return bytes([0x46, 8, 0]) + struct.pack("<d", v)

def i8pkt(v):
    return bytes([0x42, 1, 0]) + struct.pack("<b", v)

def strpkt(s):
    if isinstance(s, str):
        s = s.encode("cp932")
    raw = b'"' + s + b'"'
    return bytes([0x4D]) + struct.pack("<H", len(raw)) + raw

def varvalpkt(slot, scope=0x40):
    return bytes([0x48, 3, 0, scope]) + struct.pack("<H", slot)

def enc8(b):
    return bytes([0x61 + ((b >> 4) & 0xF), 0x61 + (b & 0xF)])

def enc32(v):
    return b"".join(enc8((v >> (8 * k)) & 0xFF) for k in (3, 2, 1, 0))

def make_build_inputs(is_game, ysbin_dir):
    C = build_consts(is_game)
    cmds = parse_ysc_cmds(Path(ysbin_dir) / "ysc.ybn")

    common = PatchSet()
    common.u32(C["crt_base"] + 4 * 0, C["crts"][0])
    common.u32(C["crt_base"] + 4 * 1, C["crts"][1])
    common.u32(C["crt_base"] + 4 * 2, C["crts"][2])
    common.u32(C["crt_base"] + 4 * 3, C["crts"][3])
    common.u32(C["heap_g"], 0x50000000)

    ev = [
        C["int_eval"], C["int_eval"], C["int_eval2"], C["int_eval"], C["int_eval2"],
        C["flt_extra"], C["flt_extra"], C["flt_eval"], C["flt_extra"], C["flt_eval"],
        C["flt_eval"], C["flt_eval"], C["flt_eval"], C["flt_eval"], C["flt_eval"],
    ]
    for i, v in enumerate(ev):
        common.u32(C["eval_tab_g"] + 4 * i, v)
    for i in range(5):
        common.u32(C["str_tab_g"] + 4 * i, C["str_eval4"])
    common.u32(C["str_tab_g"] + 4 * 1, C["str_eval3"])
    common.u32(C["str_tab_g"] + 4 * 2, C["str_eval3"])
    common.u32(C["str_tab_g"] + 4 * 3, C["str_eval3"])
    common.u32(C["str_tab_g"] + 4 * 4, C["str_eval4"])
    common.u32((0x7E0670 if not is_game else 0x7E4624), C["str_eval3"])
    common.u32((0x7E0674 if not is_game else 0x7E4628), C["str_eval3"])
    common.u32((0x7E0678 if not is_game else 0x7E462C), C["str_eval3"])
    common.u32((0x7E067C if not is_game else 0x7E4630), C["str_eval4"])

    for i in range(256):
        common.u32(C["temp_str_tab"] + 4 * i, 0x11100000 + i * 0x1000)

    common.u32(C["lvalue_src_a"], 0x11223300)
    common.u32(C["lvalue_src_b"], 0x44556600)
    common.u8(C["lvalue_src_flag"], 0x77)

    if is_game:
        ftab_base, ktab_base = C["flag_tab_g"], C["kind_tab_g"]
        ftab_arr = 0x10180000
        ktab_arr = 0x10190000
        fdata = 0x101A0000
        kdata = 0x101B0000
        for ci, (nm, args) in enumerate(cmds):
            fb = fdata + ci * 0x100
            kb = kdata + ci * 0x100
            common.write(fb, bytes(a[1] for a in args).ljust(256, b"\x00"))
            common.write(kb, bytes(a[2] for a in args).ljust(256, b"\x00"))
            common.u32(ftab_arr + 4 * ci, fb)
            common.u32(ktab_arr + 4 * ci, kb)
        common.u32(ftab_base, ftab_arr)
        common.u32(ktab_base, ktab_arr)
    else:
        ftab_base, ktab_base = C["flag_tab_g"], C["kind_tab_g"]
        ftab_arr = 0x10180000
        ktab_arr = 0x10190000
        fdata = 0x101A0000
        kdata = 0x101B0000
        for ci in range(104):
            nm, args = cmds[ci]
            sdk_ci = ci if ci < 77 else (ci - 1 if ci not in (77, 99) else 98)
            if ci == 99:
                sdk_ci = 98
            fb = fdata + ci * 0x100
            kb = kdata + ci * 0x100
            common.write(fb, bytes(a[1] for a in args).ljust(256, b"\x00"))
            common.write(kb, bytes(a[2] for a in args).ljust(256, b"\x00"))
            if sdk_ci < 104:
                common.u32(ftab_arr + 4 * sdk_ci, fb)
                common.u32(ktab_arr + 4 * sdk_ci, kb)
        common.u32(ftab_base, ftab_arr)
        common.u32(ktab_base, ktab_arr)

    cn_tab = 0x101C0000
    kn_tab = 0x101D0000
    kw_ptr_pool = 0x101E0000
    str_pool = 0x10200000
    pos = str_pool
    for ci in range(108):
        nm, args = cmds[ci] if ci < len(cmds) else ("CMD", [])
        b = nm.encode("cp932") + b"\x00"
        common.write(pos, b)
        common.u32(cn_tab + 4 * ci, pos)
        pos += ((len(b) + 3) & ~3) + 4
        kps = kw_ptr_pool + ci * 4 * 128
        for ki in range(128):
            an = args[ki][0] if ki < len(args) else "KW"
            ab = an.encode("cp932") + b"\x00"
            common.write(pos, ab)
            common.u32(kps + 4 * ki, pos)
            pos += ((len(ab) + 3) & ~3) + 4
        common.u32(kn_tab + 4 * ci, kps)
    common.u32(C["cmd_names_g"], cn_tab)
    common.u32(C["kw_names_g"], kn_tab)
    common.u32(cn_tab + 0x74, str_pool)
    common.u32(cn_tab + 0x134, str_pool)
    common.u32(cn_tab + 0x138, str_pool)

    man_tab = 0x10300000
    man_str0 = 0x10300100
    man_str1 = 0x10300200
    common.write(man_str0, b"data\\script\\eris\\test.yst\x00")
    common.write(man_str1, b"data\\script\\eris\\other.yst\x00")
    common.u32(man_tab, man_str0)
    common.u32(man_tab + 4, man_str1)
    common.u32(C["man_tab_g"], man_tab)
    common.u32(C["man_cnt_g"], 2)

    vars_tbl = 0x10310000
    common.u32(C["vars_g"], vars_tbl)
    cg_prefix_str = 0x10339000
    common.write(cg_prefix_str, b"CGPREF\0")
    common.u32(0x7E4464 if is_game else 0x7E04B4, cg_prefix_str)
    vdesc = 0x10338000
    common.fill(vdesc, 0, 0x40)
    common.u8(vdesc, 0)

    lbl_arr = 0x10340000
    lbl_name = 0x10342000
    common.write(lbl_name, b"MAIN_LABEL\x00")
    for li in range(16):
        rec = 0x10350000 + li * 0x40
        common.u32(lbl_arr + 4 * li, rec)
        common.u32(rec, lbl_name)
        common.u32(rec + 4, 0x12345678 + li)
        common.u32(rec + 8, 0x4000 + li * 0x100)
        common.u16(rec + 0xC, 0)
        common.u8(rec + 0xE, 2)
        common.u8(rec + 0xF, 3)
    common.u32(C["label_tab_g"], lbl_arr)

    common.u8(C["mode_5967_g"], 1)
    common.u8(C["msg_mode_g"], 1)
    common.u8(C["mode_byte_g"], 0)
    common.u32(C["ts_lo"], 0x99990000)
    common.u32(C["ts_hi"], 0)

    cases = []

    def add_case(cid, fn, eax=0, edx=0, ecx=0, stack=(), patches=None, reads=None, use_stub=1, reset_arena=1):
        cases.append({
            "id": cid,
            "fn": fn,
            "eax": eax & 0xFFFFFFFF,
            "edx": edx & 0xFFFFFFFF,
            "ecx": ecx & 0xFFFFFFFF,
            "stack": [x & 0xFFFFFFFF for x in stack],
            "patches": (patches._ops if isinstance(patches, PatchSet) else [x for x in patches if isinstance(x, tuple)]),
            "reads": list(reads or []),
            "use_stub": use_stub,
            "reset_arena": reset_arena,
        })

    safe_str = 0x10400000
    for ri, rep in enumerate(C["reps"]):
        for init in (0, 7):
            for flag in (0, 1, 2, 127):
                p = PatchSet()
                p.u8(C["stop_g"], init)
                p.u8(C["modal_guard"], 0)
                p.fill(C["msg_buf"], 0, 256)
                p.write(safe_str, b"DUMMY\x00")
                ctx_rep = 0x10410000 + ri * 0x10000
                lt_rep = 0x10418000 + ri * 0x10000
                for li in range(16):
                    p.u32(lt_rep + 4 * li, 200 + li)
                p.u32(ctx_rep + 0x8024, lt_rep)
                p.u16(ctx_rep + 0x8028, 0)
                p.u32(C["ctx_g"], ctx_rep)
                p.u32(C["pc_g"], 7)
                stack = [0x18A88, flag] + [safe_str] * 12
                reads = [
                    (C["stop_g"], 1),
                    (C["msg_buf"], 256),
                    (0x7E0700 if not is_game else 0x7E46B4, 8),
                ]
                add_case(
                    f"reporter_{ri}_init{init}_flag{flag}",
                    rep, stack=stack, patches=p, reads=reads, use_stub=1, reset_arena=0,
                )

    ctx1, ctx2, outb = 0x10500000, 0x10510000, 0x10600000
    lt = 0x10520000
    lp = PatchSet()
    lp.fill(lt, 0, 0x1000)
    for li in range(256):
        lp.u32(lt + 4 * li, 1000 + li * 3)
    dp = PatchSet()
    donor = bytearray(b"\x5A" * 0x9000)
    for i in range(3):
        donor[0xB + i] = 0x11 + i * 0x13
        struct.pack_into("<I", donor, 0x4C + 4 * i, [0x11223344, 0x55667788, 0x99AABBCC][i])
        struct.pack_into("<I", donor, 0x14C + 4 * i, [0xDEADBEEF, 0x12345678, 0xCAFEBABE][i])
    donor[0xA] = 3
    donor[0x24C] = 0x85
    donor[0x24D] = 4
    for i in range(4):
        donor[0x24E + i] = 0x31 + i
        donor[0x28E + i] = 0x41 + i * 3
        struct.pack_into("<I", donor, 0x2D0 + 4 * i, (0xDEADBEEF, 0x01020304, 0x89ABCDEF, 0xFEDCBA98)[i])
        struct.pack_into("<H", donor, 0x3D0 + 2 * i, (0x1234, 0xBEEF, 0x00FF, 0xABCD)[i])
    donor[0x550] = 2
    donor[0x551] = 0x61
    donor[0x552] = 0x72
    struct.pack_into("<I", donor, 0x594, 0x12345678)
    struct.pack_into("<I", donor, 0x598, 0x9ABCDEF0)
    struct.pack_into("<I", donor, 0x694, 0xCAFEBABE)
    struct.pack_into("<I", donor, 0x698, 0x0BADF00D)
    struct.pack_into("<Q", donor, 0x798, 0x1122334480000001)
    struct.pack_into("<Q", donor, 0x7A0, 0xFFFFFFFF80000002)
    struct.pack_into("<Q", donor, 0x998, 0x000000007FFFFFFF)
    struct.pack_into("<Q", donor, 0x9A0, 0x8000000000000000)
    donor[0xB98] = 0x42
    struct.pack_into("<I", donor, 0x7FFC, 0xA1B2C3D4)
    struct.pack_into("<I", donor, 0x8010, 0x01020305)
    struct.pack_into("<H", donor, 0x8028, 1)
    struct.pack_into("<I", donor, 0x8024, lt)
    dp.write(ctx1, bytes(donor))

    line_patch = bytearray(0x400)
    for li in range(256):
        struct.pack_into("<I", line_patch, 4 * li, 1000 + li * 3)
    lp_only = PatchSet()
    lp_only.write(lt, bytes(line_patch))

    def encode_snapshot_from_donor():
        out = bytearray(b"\x01\x02\x03\x04\x05\x06\x07\x08")
        d = donor
        out += enc8(d[0xA])
        for i in range(d[0xA]):
            out += enc8(d[0xB + i])
            out += enc32(struct.unpack_from("<I", d, 0x4C + 4 * i)[0])
            out += enc32(struct.unpack_from("<I", d, 0x14C + 4 * i)[0])
        out += enc8(d[0x24C])
        out += enc8(d[0x24D])
        for i in range(d[0x24D]):
            out += enc8(d[0x24E + i])
            out += enc8(d[0x28E + i])
            out += enc32(struct.unpack_from("<I", d, 0x2D0 + 4 * i)[0])
            out += enc16_via_u32(struct.unpack_from("<H", d, 0x3D0 + 2 * i)[0])
        out += enc8(d[0x550])
        for i in range(d[0x550]):
            out += enc8(d[0x551 + i])
            out += enc32(struct.unpack_from("<I", d, 0x594 + 4 * i)[0])
            out += enc32(struct.unpack_from("<I", d, 0x694 + 4 * i)[0])
            out += enc32(struct.unpack_from("<I", d, 0x798 + 8 * i)[0] & 0xFFFFFFFF)
            out += enc32(struct.unpack_from("<I", d, 0x998 + 8 * i)[0] & 0xFFFFFFFF)
        out += enc8(d[0xB98])
        out += enc32(struct.unpack_from("<I", d, 0x7FFC)[0])
        out += enc32(struct.unpack_from("<I", d, 0x8010)[0])
        name_b = b"data\\script\\eris\\other.yst"
        out += enc32(len(name_b))
        out += name_b
        return bytes(out)

    def enc16_via_u32(u16v):
        return enc32(u16v)

    snap_python = encode_snapshot_from_donor()

    for tag_name, mod_off, mod_bytes in (
        ("normal", None, None),
        ("null_ctx", "ctx", 0),
        ("long_name_clamp", "name", (0x250, b"x")),
    ):
        p = PatchSet()
        p.write(ctx1, bytes(donor))
        p.write(lt, bytes(line_patch))
        if tag_name == "long_name_clamp":
            long_name = b"data\\script\\eris\\" + b"Q" * 580
            p.u32(man_tab + 4, man_str1)
            p.write(man_str1, long_name + b"\x00")
            sbuf = bytearray(encode_snapshot_from_donor())
            tail_str_len = len(b"data\\script\\eris\\other.yst")
            l_at = len(sbuf) - tail_str_len - 8
            sbuf = sbuf[:l_at] + enc32(0x250) + long_name[:600]
            p.write(ctx1, bytes(donor))
            p.write(outb, b"")
            reads = [(outb, 0), (ctx2, 0x20), (C["stop_g"], 1)]
            t_ctx2 = bytearray(b"\x5A" * 0x9000)
            struct.pack_into("<I", t_ctx2, 0x8024, lt)
            struct.pack_into("<H", t_ctx2, 0x8028, 7)
            p.write(ctx2, bytes(t_ctx2))
            p.write(safe_str, b"")
            add_case("deser_L_clamp_0x250", C["deser"], eax=0x10430000, edx=ctx2,
                     patches=[(a, b) for a, b in p._ops] + [(0x10430000, bytes(sbuf)), (ctx1, bytes(donor))],
                     reads=[(C["stop_g"], 1), (ctx2 + 0x8028, 2), (ctx2 + 0xA, 1), (ctx2 + 0x24D, 1)],
                     use_stub=1, reset_arena=1)
            continue
        if tag_name == "null_ctx":
            reads = [(C["stop_g"], 1)]
            add_case("deser_null_ctx", C["deser"], eax=0x10430000, edx=0,
                     patches=[(0x10430000, snap_python)], reads=reads, use_stub=1, reset_arena=1)
            continue

        p.write(outb, b"\x5A" * 0x1000)
        reads = [(outb, 2048)]
        add_case("ser_normal", C["ser"], eax=outb, edx=ctx1, patches=p, reads=reads, use_stub=1, reset_arena=1)

        for cid_full, mutate in (
            ("deser_match1", lambda b: b),
            ("deser_magic_bad", lambda b: b"XX" + b[2:]),
            ("deser_unmatched_path", lambda b: b[:-len(b"data\\script\\eris\\other.yst")] + b"data\\script\\eris\\missing.yst"),
            ("deser_null_str", "NULL"),
        ):
            p2 = PatchSet()
            t_ctx2 = bytearray(b"\x5A" * 0x9000)
            struct.pack_into("<I", t_ctx2, 0x8024, lt)
            struct.pack_into("<H", t_ctx2, 0x8028, 9)
            p2.write(ctx2, bytes(t_ctx2))
            p2.write(lt, bytes(line_patch))
            p2.u8(C["stop_g"], 0)
            p2.u8(C["modal_guard"], 0)
            p2.fill(C["msg_buf"], 0, 256)
            addr_arg = 0 if mutate == "NULL" else 0x10430000
            body = b"" if mutate == "NULL" else mutate(snap_python)
            ops = list(p2._ops) + ([(0x10430000, body)] if body else [])
            add_case(
                cid_full, C["deser"], eax=addr_arg, edx=ctx2, patches=ops,
                reads=[(C["stop_g"], 1), (ctx2, 0x20), (ctx2 + 0x4C, 12), (ctx2 + 0x24C, 4),
                       (ctx2 + 0x2D0, 16), (ctx2 + 0x3D0, 8), (ctx2 + 0x798, 16), (ctx2 + 0x998, 16),
                       (ctx2 + 0x7FFC, 4), (ctx2 + 0x8010, 4), (ctx2 + 0x8028, 2), (C["msg_buf"], 256)],
                use_stub=1, reset_arena=1,
            )

    label_pkt = strpkt(b"MAIN_LABEL")
    for pre_d in (0, 1, 62, 63, 64):
        p = PatchSet()
        ctxg = 0x10700000
        buf = bytearray(b"\x5A" * 0x9000)
        for off in range(0x37A0, 0x7A7C):
            buf[off] = 0
        for li in range(64):
            struct.pack_into("<I", buf, 0x450 + 4 * li, 0x77700000 + li)
        buf[0x24D] = pre_d
        buf[0xA] = 6
        buf[0x550] = 8
        struct.pack_into("<I", buf, 0x8024, lt)
        struct.pack_into("<H", buf, 0x8028, 0)
        struct.pack_into("<I", buf, 0x8010, 0x5555)
        e1 = i64pkt(0x11223344)
        e2 = i64pkt(-77)
        pool_b = label_pkt + e1 + e2
        wins = (
            struct.pack("<BBBBII", 0, 0, 1, 0, len(label_pkt), 0)
            + struct.pack("<BBBBII", 1, 0, 1, 0, len(e1), len(label_pkt))
            + struct.pack("<BBBBII", 2, 0, 1, 0, len(e2), len(label_pkt) + len(e1))
        )
        p.write(0x10710000, pool_b)
        p.write(0x10712000, wins)
        p.write(0x10713000, b"\x03")
        p.u32(C["pc_g"], 0)
        p.write(0x10713000, b"\x03\x00\x00\x00")
        p.u32(0x10713100, 0x10712000)
        struct.pack_into("<I", buf, 0x8018, 0x10713000)
        struct.pack_into("<I", buf, 0x801C, 0x10713100)
        struct.pack_into("<I", buf, 0x8020, 0x10710000)
        p.write(ctxg, bytes(buf))
        p.u32(C["ctx_g"], ctxg)
        p.u8(C["stop_g"], 0)
        p.u8(C["modal_guard"], 0)
        p.u32(C["int_stack0"], 0)
        p.u32(C["int_stack0"] + 4, 0)
        ai_ops = []
        for s in range(1, 16):
            ai_ops.append((C["arg_int"] + 8 * s, struct.pack("<q", 0x1234567800000000 + s)))
            ai_ops.append((C["arg_str"] + 4 * s, struct.pack("<I", 0)))
        pwrite_extra = ops = list(p._ops) + ai_ops
        reads = [
            (ctxg + 0x24C, 4),
            (ctxg + 0x2D0 + pre_d * 4 if pre_d < 64 else ctxg + 0x2D0, 16),
            (ctxg + 0x3D0, 8),
            (ctxg + 0x24E + pre_d if pre_d < 64 else ctxg + 0x24E, 4),
            (ctxg + 0x28E + pre_d if pre_d < 64 else ctxg + 0x28E, 4),
            (ctxg + 0x8010, 4),
            (C["stop_g"], 1),
            (C["arg_int"] + 8, 32),
            (ctxg + 0xBA0 + 88 * (pre_d + 1) + 8, 16) if 0 <= pre_d < 62 else (ctxg + 0xBA0 + 8, 8),
            (ctxg + 0x7A7C + 11 * (pre_d + 1) + 1, 4) if 0 <= pre_d < 62 else (ctxg + 0x7A7C, 8),
        ]
        add_case(f"gosub_pre_{pre_d}", C["gosub"], patches=ops, reads=reads, use_stub=1, reset_arena=1)

    ctxd = 0x10800000
    argca = 0x10810000
    parra = 0x10811000
    winb = 0x10812000
    poolp = 0x10813000
    for tag_name, wins_spec, preset_stack0, cmd_arg in (
        ("dec_b_first_ok_second_fail_third_after", [(27, i64pkt(5)), (2, i64pkt(999)), (33, i64pkt(7))], 0x3333, 1),
        ("dec_b_first_fails", [(2, i64pkt(999)), (27, i64pkt(7))], 0x3333, 1),
        ("dec_a_x_undecl_y9_cg", [(3, varvalpkt(1999)), (4, i8pkt(9))], 0x20202020, 1),
        ("dec_a_err_com_cg_undef", [(2, varvalpkt(1999)), (1, i8pkt(1))], 0, 13),
    ):
        p = PatchSet()
        expr_b = b"".join(raw for _, raw in wins_spec)
        off = 0
        wbytes = bytearray()
        for kw, raw in wins_spec:
            wbytes += struct.pack("<BBBBII", kw, 0, 1, 0, len(raw), off)
            off += len(raw)
        p.write(poolp, expr_b)
        p.write(winb, bytes(wbytes))
        p.write(argca, bytes([len(wins_spec), 0, 0, 0]))
        p.u32(parra, winb)
        buf = bytearray(b"\x00" * 0x9000)
        struct.pack_into("<I", buf, 0x8018, argca)
        struct.pack_into("<I", buf, 0x801C, parra)
        struct.pack_into("<I", buf, 0x8020, poolp)
        struct.pack_into("<I", buf, 0x8024, lt)
        struct.pack_into("<H", buf, 0x8028, 0)
        p.write(ctxd, bytes(buf))
        p.u32(C["ctx_g"], ctxd)
        p.u32(C["pc_g"], 0)
        p.u8(C["stop_g"], 0)
        p.u8(C["modal_guard"], 0)
        p.u32(C["int_stack0"], preset_stack0)
        p.u32(C["int_stack0"] + 4, 0)
        p.fill(C["msg_buf"], 0, 160)
        ai_prefill = []
        for s in range(1, 6):
            ai_prefill.append((C["arg_int"] + 8 * s, struct.pack("<q", 0x7777888800000000 + s)))
        for arr in (C["kw_arr"], C["type_arr"], C["op_arr"], C["len_arr"], C["off_arr"]):
            for s in range(1, 6):
                ai_prefill.append((arr + 4 * s, struct.pack("<I", 0x5A5A0000 + s)))
        ops = list(p._ops) + ai_prefill
        add_case(tag_name, C["dec"], eax=cmd_arg, patches=ops,
                 reads=[(C["arg_int"], 48), (C["kw_table"], 64), (C["kw_arr"], 20), (C["len_arr"], 20),
                        (C["stop_g"], 1), (C["modal_guard"], 1), (C["msg_buf"], 160)],
                 use_stub=1, reset_arena=1)

    for a, b in ((5, 1), (-1, 0x55), (0x7F, -3)):
        expr = i8pkt(a) + i8pkt(b) + bytes([0x5E, 1, 0, 0])
        p = PatchSet()
        p.write(0x10820000, expr)
        p.u32(C["int_stack0"], 0)
        p.u32(C["int_stack0"] + 4, 0)
        add_case(f"tag94_xor_{a & 0xff}_{b & 0xff}", C["int_eval"], stack=[0x10820000, len(expr)], patches=p,
                 reads=[(C["int_stack0"], 8)], use_stub=1, reset_arena=1)

    def make_sched_case(cid, pc0_handler, pc1_handler, pc0_wins, pool_bytes, preset_stack0, extra_ctx_depth=5, body_mark=None):
        mgr, node, ctx_t = 0x16000000, 0x16010000, 0x16020000
        group_hdr, arr0, arr1 = 0x16030000, 0x16040000, 0x16050000
        argc_a, parr = 0x16060000, 0x16070000
        pool = 0x16080000
        pw0, pw1 = 0x16081000, 0x16082000
        p = PatchSet()
        p.u32(mgr, node)
        p.u32(mgr + 0x20, 1)
        p.u32(node + 0xC, 0)
        p.u8(node + 0x30, 0)
        p.u32(node + 0x34, ctx_t)
        p.u32(group_hdr, arr0)
        p.u32(group_hdr + 4, arr1)
        for i in range(16):
            p.u32(arr1 + 4 * i, pc0_handler if i == 0 else pc1_handler)
        p.u32(ctx_t + 0x8014, group_hdr)
        p.u32(ctx_t + 0x8018, argc_a)
        p.u32(ctx_t + 0x801C, parr)
        p.u32(ctx_t + 0x8020, pool)
        lt2 = 0x16090000
        for i in range(64):
            p.u32(lt2 + 4 * i, 100 + i)
        p.u32(ctx_t + 0x8024, lt2)
        p.u16(ctx_t + 0x8028, 0)
        p.write(pool, pool_bytes)
        wbytes = bytearray()
        off = 0
        for kw, raw, typ in pc0_wins:
            wbytes += struct.pack("<BBBBII", kw, 0, typ, 0, len(raw), off)
            off += len(raw)
        p.write(pw0, bytes(wbytes))
        p.u32(parr + 0, pw0)
        p.u8(argc_a + 0, len(pc0_wins))
        p.u32(parr + 4, pw1)
        p.u8(argc_a + 1, 0)
        p.u32(ctx_t, 0x11110000)
        p.u32(ctx_t + 4, 0)
        p.u32(ctx_t + 0x8010, 0)
        p.u8(ctx_t + 0x8004, 1)
        p.u8(ctx_t + 0x8005, 1)
        p.u8(ctx_t + 0xA, extra_ctx_depth)
        p.u8(ctx_t + 0x24D, 3)
        p.u8(ctx_t + 0x550, 2)
        for i in range(64):
            p.u32(ctx_t + 0x4C + 4 * i, 0xEEEE0000 + i)
            p.u32(ctx_t + 0x14C + 4 * i, 0xBBBB0000 + i)
        p.u32(C["ctx_g"], ctx_t)
        p.u32(C["pc_g"], 0)
        p.u8(C["stop_g"], 0)
        p.u8(C["modal_guard"], 0)
        p.u32(C["int_stack0"], preset_stack0)
        p.u32(C["int_stack0"] + 4, 0)
        for s_idx in range(0, 40):
            sb = 0x160A0000 + s_idx * 0x100
            p.write(sb, f"S{s_idx}\0".encode())
            p.u32(C["arg_str"] + 4 * s_idx, sb)
            p.u64(C["arg_int"] + 8 * s_idx, 0x1234000000000000 + s_idx * 0x111)
        win_st = 0x160C0000
        for k in range(64):
            p.u32(win_st + 4 * k, 0x200)
        p.u32(0x7E46A0 if is_game else 0x7E06EC, win_st)
        p.fill(C["msg_buf"], 0, 256)
        p.u32(C["modal_guard"], 0)
        reads_extra = []
        if body_mark is not None:
            p.u8(body_mark, 0x5A)
            reads_extra.append((body_mark, 1))
        reads = [
            (ctx_t + 0x8010, 4),
            (C["pc_g"], 4),
            (C["stop_g"], 1),
            (C["ret_byte_g"], 1),
            (C["arg_str"], 32),
            (C["arg_int"], 64),
            (C["kw_table"], 40),
            (ctx_t + 0xA, 1),
            (ctx_t + 0x24D, 1),
            (ctx_t + 0x550, 1),
        ] + reads_extra
        add_case(cid, 0x4042B4 if is_game else 0x404204, stack=[mgr], patches=p, reads=reads, use_stub=1, reset_arena=1)

    def u64helper(self, addr, v):
        self.write(addr, struct.pack("<Q", v & 0xFFFFFFFFFFFFFFFF))
    PatchSet.u64 = u64helper

    make_sched_case(
        "w2_sched_b_cg_a999", C["cg_handler"], C["ifblend"],
        [(2, i64pkt(999), 1), (3, i64pkt(7), 1)], i64pkt(999) + i64pkt(7), 0x3333,
    )
    dec_a_template = next(c for c in cases if c["id"] == "dec_a_x_undecl_y9_cg")
    ctx_dec = next(a - 0x10 for a, _ in dec_a_template["patches"] if a + 4 <= C["ctx_g"] and False) if False else 0x16020000
    sched_b_template = next(c for c in cases if c["id"] == "w2_sched_b_cg_a999")
    for a, d in sched_b_template["reads"][0:1]:
        ctx_t = a - 0x8010
    cg_case = dict(dec_a_template)
    cg_case["id"] = "dec_a_cg_xundecl_y9_full_handler"
    cg_case["fn"] = C["cg_handler"]
    cg_case["reads"] = list(dec_a_template["reads"])
    cases.append(cg_case)

    error_mark_addr = 0x6677E1 if is_game else 0x665A41
    make_sched_case(
        "w2_sched_a_err_com_cg_undef", C["error_handler"], C["ifblend"],
        [(2, varvalpkt(1999), 1)], varvalpkt(1999), 1, body_mark=error_mark_addr,
    )

    return C, common, cases

def write_case_file(path, common, cases, is_game):
    blocks = []
    common_blocks = merge_ordered(common)
    lines = [f"CASES {len(cases)} COMMON {len(common_blocks)} GAME {1 if is_game else 0}\n"]
    for addr, data in common_blocks:
        lines.append(f"{addr:x} {len(data):x}\n{data.hex()}\n")
    for c in cases:
        cblocks = merge_ordered_from_ops(c["patches"])
        lines.append(
            f"CASE {c['id']} {c['fn']:x} {c['eax']:x} {c['edx']:x} {c['ecx']:x} "
            f"{len(c['stack'])} {len(cblocks)} {len(c['reads'])} {c['use_stub']} {c['reset_arena']}\n"
        )
        if c["stack"]:
            lines.append(" ".join(f"{x:x}" for x in c["stack"]) + "\n")
        else:
            lines.append("\n")
        for addr, data in cblocks:
            lines.append(f"{addr:x} {len(data):x}\n{data.hex()}\n")
        for addr, size in c["reads"]:
            lines.append(f"READ {addr:x} {size:x}\n")
    Path(path).write_text("".join(lines), encoding="ascii")

def merge_ordered_from_ops(ops):
    blocks = []
    for addr, data in sorted(ops, key=lambda kv: kv[0]):
        data = bytes(data)
        if not data:
            continue
        if blocks and addr <= blocks[-1][1]:
            end, buf = blocks[-1][1], bytearray(blocks[-1][2])
            start = blocks[-1][0]
            new_end = max(end, addr + len(data))
            if new_end > len(buf) + start:
                buf.extend(b"\x00" * (new_end - start - len(buf)))
            for i, b in enumerate(data):
                buf[addr - start + i] = b
            blocks[-1] = [start, new_end, bytes(buf)]
        else:
            blocks.append([addr, addr + len(data), data])
    return [(s, bytes(b)) for s, e, b in blocks]

def merge_ordered(ps):
    return merge_ordered_from_ops(ps._ops)

def run_unicorn_build(is_game, exe_path, common, cases):
    from wine_unicorn_oracle import run_unicorn_cases
    return run_unicorn_cases(is_game, exe_path, merge_ordered(common), cases)

def main(argv=None):
    parser = argparse.ArgumentParser(description="Generate shared Wine case inputs and run Unicorn oracle")
    parser.add_argument("--build", choices=("both", "sdk", "game"), default="both")
    parser.add_argument("--sdk-exe", type=Path)
    parser.add_argument("--game-exe", type=Path)
    parser.add_argument("--out-dir", type=Path)
    parser.add_argument("--skip-unicorn", action="store_true")
    args = parser.parse_args(argv)

    out_dir = args.out_dir or (work_root() / "wine-inputs")
    out_dir.mkdir(parents=True, exist_ok=True)
    ysbin = extracted_ysbin()
    targets = ("sdk", "game") if args.build == "both" else (args.build,)
    for b in targets:
        is_game = b == "game"
        C, common, cases = make_build_inputs(is_game, ysbin)
        inp = out_dir / f"cases_{b}.txt"
        write_case_file(inp, common, cases, is_game)
        print(f"wrote {inp} with {len(cases)} cases ({len(merge_ordered(common))} common patch blocks)")
        if not args.skip_unicorn:
            exe = game_exe_path(cli_opts={"game_exe": args.game_exe}) if is_game else sdk_exe_path(cli_opts={"sdk_exe": args.sdk_exe})
            uc_res = run_unicorn_build(is_game, exe, common, cases)
            out_json = out_dir / f"unicorn_{b}.json"
            out_json.write_text(json.dumps({"build": b, "engine": "unicorn", "cases": uc_res}, indent=2, sort_keys=True) + "\n", encoding="utf-8")
            completed = sum(v["completed"] for v in uc_res.values())
            print(f"Unicorn {b}: {completed}/{len(uc_res)} completed -> {out_json}")
    return 0

if __name__ == "__main__":
    sys.exit(main())
