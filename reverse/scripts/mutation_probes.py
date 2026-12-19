#!/usr/bin/env python3
"""Unicorn probe suites for mutation testing of the yu-ris serializer, decoder, and flow handlers.

Pure Unicorn harness isolated from repo state: every Harness builds a fresh Uc with a fresh
copy of the PE image plus the shared schema/eval environment derived from ysc.ybn.
Never writes reverse/evidence/ and never touches the on-disk executables.
"""

import struct
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from wine_cases import (
    ARENA_BASE,
    ARENA_SIZE,
    COUNTS_ADDR,
    PatchSet,
    build_consts,
    enc8,
    enc32,
    i8pkt,
    i64pkt,
    merge_ordered,
    parse_ysc_cmds,
    strpkt,
)

STACK_BASE = 0x2C000000
STACK_SIZE = 0x20000
STUB_REGION = 0x2D000000
HEAP_STATE = STUB_REGION + 0x8000
HEAP_ARENA = 0x1B000000
END_SENTINEL = 0x2E200000

CTX = 0x12000000
CTX2 = 0x12010000
LT = 0x12020000
POOL = 0x12030000
WINS = 0x12032000
ARGC_ARR = 0x12034000
PARR = 0x12035000
SNAP = 0x12040000
OUTB = 0x12050000
PSTR_BUFS = 0x12060000
MAN_CUSTOM = 0x12070000
MAN_CUSTOM_TAB = 0x1207F000
EXPR = 0x12080000
SAFE_STR = 0x12081000

PFLT_STUB = STUB_REGION + 0x700
PFLT_CONST = STUB_REGION + 0x800

DECODER_EXTRAS = {
    "sdk": {
        "arg_flt": 0x660960,
        "kw_after": 0x660D04,
        "jump_tab": 0x56D7BC,
        "env_struct": 0x7E06EC,
        "min_tab": 0x5965A0,
        "max_tab": 0x596600,
        "gosub_dec": 0x43E2E5,
    },
    "game": {
        "arg_flt": 0x662700,
        "kw_after": 0x662AA4,
        "jump_tab": 0x5707BC,
        "env_struct": 0x7E46A0,
        "min_tab": 0x5975A0,
        "max_tab": 0x597600,
        "gosub_dec": 0x43EFC1,
    },
}

CTX_SIZE = 0x9000
MAGIC = b"\x01\x02\x03\x04\x05\x06\x07\x08"

TARGET_EXTENTS = {
    "deser": {"sdk": (0x448D80, 0x4495B8), "game": (0x449F20, 0x44A758)},
    "ser": {"sdk": (0x44A77C, 0x44B1B4), "game": (0x44BAD0, 0x44C508)},
    "gosub": {"sdk": (0x43DDC8, 0x43E234), "game": (0x43EAA4, 0x43EF10)},
    "decoder_range": {"sdk": (0x41FF31, 0x42041C), "game": (0x420415, 0x420900)},
    "flow_depth": {
        "sdk": ((0x43E7C0, 0x43E880), (0x440384, 0x4404D8)),
        "game": ((0x43F49C, 0x43F55C), (0x441060, 0x4411B4)),
    },
}

CTX_DISP_DESER = {
    0xA, 0xB, 0x4C, 0x14C, 0x24C, 0x24D, 0x24E, 0x28E, 0x2D0, 0x3D0, 0x550, 0x551,
    0x594, 0x694, 0x798, 0x998, 0xB98, 0x7FFC, 0x8010, 0x8028,
}
CTX_DISP_SER = {
    0xA, 0xB, 0x4C, 0x14C, 0x24C, 0x24D, 0x24E, 0x28E, 0x2D0, 0x3D0, 0x550, 0x551,
    0x594, 0x694, 0x798, 0x998, 0xB98, 0x7FFC, 0x8010, 0x8028,
}
CTX_DISP_GOSUB = {0xBA0, 0x2D0, 0x3D0, 0x450, 0x24E, 0x28E, 0x24D, 0x8010, 0x37A0, 0x21A0, 0x7A7C}
CTX_DISP_FLOW = {
    0xA, 0xB, 0x4C, 0x14C, 0x550, 0x551, 0x594, 0x694, 0x790, 0x794, 0x798, 0x990,
    0x994, 0x998, 0x8010, 0x1C, 0x10,
}
GLOBAL_DISP_DECODER = {
    0x660CA0, 0x65FA60, 0x65FC00, 0x6600E0, 0x65FDA0, 0x65FF40, 0x660280, 0x660284,
    0x660B00, 0x660960,
}

TARGET_DISP = {
    "deser": CTX_DISP_DESER,
    "ser": CTX_DISP_SER,
    "gosub": CTX_DISP_GOSUB,
    "decoder_range": GLOBAL_DISP_DECODER,
    "flow_depth": CTX_DISP_FLOW,
}


class ProbeAssertionError(Exception):
    pass


def s8(v):
    return v - 256 if v >= 128 else v


def u32(v):
    return v & 0xFFFFFFFF


def s64(lo, hi):
    v = (hi << 32) | lo
    return v - (1 << 64) if v >= (1 << 63) else v


def c_rem(a, b):
    q = abs(a) // abs(b)
    if (a < 0) != (b < 0):
        q = -q
    return a - q * b


def win(kw, typ, op, length, off):
    return struct.pack("<BBBBII", kw, 0, typ, op, length, off)


def dec8(snap, off):
    v = ((snap[off] - 0x61) << 4) | (snap[off + 1] - 0x61)
    return v & 0xFF, off + 2


def dec32(snap, off):
    v = 0
    for k in (3, 2, 1, 0):
        b, off = dec8(snap, off)
        v |= b << (8 * k)
    return v, off


def donor_fields(if_d, gosub_d, loop_d, path, seed=0):
    f = {
        "if_d": if_d,
        "if_snaps": [(0x11 + 0x13 * i + seed) & 0xFF for i in range(if_d)],
        "if_pcs": [u32(0x11223344 + 0x11111111 * i + seed) for i in range(if_d)],
        "endif_pcs": [u32(0xDEADBEEF - 0x01010101 * i + seed) for i in range(if_d)],
        "b24c": (0x85 + seed) & 0xFF,
        "gosub_d": gosub_d,
        "g_if": [(0x31 + i + seed) & 0xFF for i in range(gosub_d)],
        "g_loop": [(0x41 + 3 * i + seed) & 0xFF for i in range(gosub_d)],
        "ret_pcs": [(0xDEADBEEF, 0x01020304, 0x89ABCDEF, 0xFEDCBA98)[i % 4] for i in range(gosub_d)],
        "ret_scripts": [(0x1234, 0xBEEF, 0x00FF, 0xABCD)[i % 4] for i in range(gosub_d)],
        "loop_d": loop_d,
        "l_if": [(0x61 + 2 * i + seed) & 0xFF for i in range(loop_d)],
        "body": [u32(0x12345678 + 0x22222222 * i + seed) for i in range(loop_d)],
        "exit": [u32(0xCAFEBABE - 0x33333333 * i + seed) for i in range(loop_d)],
        "counters": [(0x80000001, 0x00000002, 0xFFFFFFFE, 0x7F7F7F7F)[i % 4] for i in range(loop_d)],
        "limits": [(0x7FFFFFFF, 0x80000000, 0x00010001, 0xDEAD0000)[i % 4] for i in range(loop_d)],
        "b98": (0x42 + seed) & 0xFF,
        "v7ffc": u32(0xA1B2C3D4 + seed),
        "pc8010": u32(0x01020305 + seed),
        "path": path,
    }
    return f


def python_ser(f):
    out = bytearray(MAGIC)
    out += enc8(f["if_d"])
    for i in range(max(s8(f["if_d"]), 0)):
        out += enc8(f["if_snaps"][i])
        out += enc32(f["if_pcs"][i])
        out += enc32(f["endif_pcs"][i])
    out += enc8(f["b24c"])
    out += enc8(f["gosub_d"])
    for i in range(max(s8(f["gosub_d"]), 0)):
        out += enc8(f["g_if"][i])
        out += enc8(f["g_loop"][i])
        out += enc32(f["ret_pcs"][i])
        out += enc32(f["ret_scripts"][i])
    out += enc8(f["loop_d"])
    for i in range(max(s8(f["loop_d"]), 0)):
        out += enc8(f["l_if"][i])
        out += enc32(f["body"][i])
        out += enc32(f["exit"][i])
        out += enc32(f["counters"][i] & 0xFFFFFFFF)
        out += enc32(f["limits"][i] & 0xFFFFFFFF)
    out += enc8(f["b98"])
    out += enc32(f["v7ffc"])
    out += enc32(f["pc8010"])
    out += enc32(len(f["path"]))
    out += f["path"]
    return bytes(out)


def python_deser(snap):
    if snap[:8] != MAGIC:
        raise ValueError("magic mismatch")
    fields = {
        "if_snaps": [], "if_pcs": [], "endif_pcs": [], "g_if": [], "g_loop": [],
        "ret_pcs": [], "ret_scripts": [], "l_if": [], "body": [], "exit": [],
        "counters": [], "limits": [],
    }
    off = 8
    fields["if_d"], off = dec8(snap, off)
    for _ in range(max(s8(fields["if_d"]), 0)):
        v, off = dec8(snap, off)
        fields["if_snaps"].append(v)
        v, off = dec32(snap, off)
        fields["if_pcs"].append(v)
        v, off = dec32(snap, off)
        fields["endif_pcs"].append(v)
    fields["b24c"], off = dec8(snap, off)
    fields["gosub_d"], off = dec8(snap, off)
    for _ in range(max(s8(fields["gosub_d"]), 0)):
        v, off = dec8(snap, off)
        fields["g_if"].append(v)
        v, off = dec8(snap, off)
        fields["g_loop"].append(v)
        v, off = dec32(snap, off)
        fields["ret_pcs"].append(v)
        off += 4
        hi, off = dec8(snap, off)
        lo, off = dec8(snap, off)
        fields["ret_scripts"].append((hi << 8) | lo)
    fields["loop_d"], off = dec8(snap, off)
    for _ in range(max(s8(fields["loop_d"]), 0)):
        v, off = dec8(snap, off)
        fields["l_if"].append(v)
        v, off = dec32(snap, off)
        fields["body"].append(v)
        v, off = dec32(snap, off)
        fields["exit"].append(v)
        v, off = dec32(snap, off)
        fields["counters"].append(v)
        v, off = dec32(snap, off)
        fields["limits"].append(v)
    fields["b98"], off = dec8(snap, off)
    fields["v7ffc"], off = dec32(snap, off)
    fields["pc8010"], off = dec32(snap, off)
    path_len, off = dec32(snap, off)
    clamped = min(path_len, 0x106) if s32(path_len) > 0x106 else path_len
    fields["path"] = bytes(snap[off:off + clamped])
    fields["end_off"] = off + clamped
    fields["raw_path_len"] = path_len
    return fields


def s32(v):
    return v - (1 << 32) if v >= (1 << 31) else v


def machine_heap_alloc():
    return b"".join([
        b"\x8b\x4c\x24\x0c",
        b"\x8b\xc1",
        b"\x83\xc0\x1f",
        b"\x83\xe0\xf0",
        b"\x50",
        b"\x8b\x15" + struct.pack("<I", HEAP_STATE),
        b"\x01\xc2",
        b"\x89\x15" + struct.pack("<I", HEAP_STATE),
        b"\x58",
        b"\x8b\x15" + struct.pack("<I", HEAP_STATE),
        b"\x29\xc2",
        b"\x89\x0a",
        b"\x8d\x42\x10",
        b"\xc2\x0c\x00",
    ])


def machine_heap_realloc(heap_alloc_va):
    buf = bytearray(b"".join([b"\x51\x53\x56\x57", b"\x8b\x74\x24\x1c", b"\x8b\x44\x24\x20", b"\x85\xf6"]))
    jnz_at = len(buf)
    buf += b"\x75\x00"
    buf += b"\x50"
    call1_off = len(buf)
    buf += b"\xe8\x00\x00\x00\x00"
    jmp_end = len(buf)
    buf += b"\xeb\x00"
    has_old_label = len(buf)
    buf += b"\x50"
    call2_off = len(buf)
    buf += b"\xe8\x00\x00\x00\x00"
    buf += b"\x89\xc7"
    buf += b"\x8b\x4e\xf0"
    buf += b"\x3b\x4c\x24\x20"
    buf += b"\x76\x03"
    buf += b"\x8b\x4c\x24\x20"
    buf += b"\x57"
    buf += b"\xf3\xa4"
    buf += b"\x5f"
    buf += b"\x89\xf8"
    end_label = len(buf)
    buf += b"\x5f\x5e\x5b\x59"
    buf += b"\xc2\x10\x00"
    buf[jnz_at + 1] = has_old_label - (jnz_at + 2)
    buf[jmp_end + 1] = end_label - (jmp_end + 2)
    for coff in (call1_off, call2_off):
        rel = heap_alloc_va - (STUB_REGION + 0x200 + coff + 5)
        buf[coff + 1:coff + 5] = struct.pack("<i", rel)
    return bytes(buf)


def make_common_ops(is_game, ysbin_dir):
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

    ftab_base, ktab_base = C["flag_tab_g"], C["kind_tab_g"]
    ftab_arr = 0x10180000
    ktab_arr = 0x10190000
    fdata = 0x101A0000
    kdata = 0x101B0000
    if is_game:
        for ci, (nm, args) in enumerate(cmds):
            fb = fdata + ci * 0x100
            kb = kdata + ci * 0x100
            common.write(fb, bytes(a[1] for a in args).ljust(256, b"\x00"))
            common.write(kb, bytes(a[2] for a in args).ljust(256, b"\x00"))
            common.u32(ftab_arr + 4 * ci, fb)
            common.u32(ktab_arr + 4 * ci, kb)
    else:
        # ysc cmd numbers match the SDK build up to 76; afterwards the SDK skips
        # the two game-only commands 77 and 99.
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
    return merge_ordered(common)


class BuildEnv:
    def __init__(self, build, exe_path, ysbin_dir=None):
        import pefile

        if build not in ("sdk", "game"):
            raise ValueError(build)
        self.build = build
        self.is_game = build == "game"
        pe = pefile.PE(str(exe_path), fast_load=True)
        self.image_base = pe.OPTIONAL_HEADER.ImageBase
        self.image_size = (pe.OPTIONAL_HEADER.SizeOfImage + 0xFFF) & ~0xFFF
        self.image = bytes(pe.get_memory_mapped_image())
        self.iat = {}
        pe.parse_data_directories(directories=[pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_IMPORT"]])
        for entry in pe.DIRECTORY_ENTRY_IMPORT:
            for imp in entry.imports:
                nm = imp.name.decode() if imp.name else ""
                if nm in ("HeapAlloc", "HeapReAlloc", "HeapFree", "GetProcessHeap", "DialogBoxParamA", "ShowCursor"):
                    self.iat[nm] = imp.address
        self.C = build_consts(self.is_game)
        if ysbin_dir is None:
            from paths import extracted_ysbin

            ysbin_dir = extracted_ysbin()
        self.common_ops = make_common_ops(self.is_game, ysbin_dir)

    def disasm(self, entry, end):
        from capstone import Cs, CS_ARCH_X86, CS_MODE_32

        md = Cs(CS_ARCH_X86, CS_MODE_32)
        md.detail = True
        code = self.image[entry - self.image_base:end - self.image_base]
        insns = list(md.disasm(code, entry))
        if not insns or insns[-1].address + insns[-1].size != end:
            raise ProbeAssertionError(
                f"{self.build}: disassembly of {entry:#x}..{end:#x} ended at {insns[-1].address:#x}"
            )
        return insns

    def extents(self, target):
        e = TARGET_EXTENTS[target][self.build]
        if isinstance(e[0], tuple):
            return list(e)
        return [e]


class CallResult:
    __slots__ = ("completed", "eax", "edx", "exc", "fault")

    def __init__(self, completed, eax, edx, exc, fault):
        self.completed = completed
        self.eax = eax
        self.edx = edx
        self.exc = exc
        self.fault = fault


class Harness:
    def __init__(self, env, patch=None, code_hooks=None, count_cap=2_000_000):
        from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_FPCW

        self.env = env
        self.C = env.C
        self.count_cap = count_cap
        self.capped = 0
        uc = Uc(UC_ARCH_X86, UC_MODE_32)
        self.uc = uc
        uc.reg_write(UC_X86_REG_FPCW, 0x027F)
        img = bytearray(env.image)
        if patch is not None:
            va, data = patch
            off = va - env.image_base
            img[off:off + len(data)] = data
        uc.mem_map(env.image_base, env.image_size)
        uc.mem_write(env.image_base, bytes(img))
        uc.mem_map(ARENA_BASE, ARENA_SIZE)
        uc.mem_map(STACK_BASE, STACK_SIZE)
        uc.mem_map(STUB_REGION, 0x10000)
        uc.mem_map(HEAP_ARENA, 0x2000000)
        uc.mem_map(END_SENTINEL, 0x1000)
        uc.mem_map(0, 0x10000)
        uc.mem_write(0, struct.pack("<I", 0xFFFFFFFF))
        uc.mem_write(END_SENTINEL, b"\xcc")
        uc.mem_write(HEAP_STATE, struct.pack("<I", HEAP_ARENA))

        heap_alloc_va = STUB_REGION + 0x100
        uc.mem_write(heap_alloc_va, machine_heap_alloc())
        uc.mem_write(STUB_REGION + 0x200, machine_heap_realloc(heap_alloc_va))
        uc.mem_write(STUB_REGION + 0x300, b"\xb8\x01\x00\x00\x00\xc2\x08\x00")
        uc.mem_write(STUB_REGION + 0x400, b"\xb8\x00\x00\x34\x12\xc3")
        dlg_stub = STUB_REGION + 0x500
        sc_stub = STUB_REGION + 0x600
        uc.mem_write(
            dlg_stub,
            b"\xff\x05" + struct.pack("<I", COUNTS_ADDR)
            + b"\x8b\x44\x24\x04\xa3" + struct.pack("<I", COUNTS_ADDR + 8)
            + b"\xb8\x01\x00\x00\x00\xc2\x14\x00",
        )
        uc.mem_write(
            sc_stub,
            b"\xff\x05" + struct.pack("<I", COUNTS_ADDR + 4) + b"\xb8\x01\x00\x00\x00\xc2\x04\x00",
        )
        iat_targets = {
            "HeapAlloc": heap_alloc_va,
            "HeapReAlloc": STUB_REGION + 0x200,
            "HeapFree": STUB_REGION + 0x300,
            "GetProcessHeap": STUB_REGION + 0x400,
            "DialogBoxParamA": dlg_stub,
            "ShowCursor": sc_stub,
        }
        for nm, va in iat_targets.items():
            if nm in env.iat:
                uc.mem_write(env.iat[nm], struct.pack("<I", va))

        uc.mem_write(PFLT_STUB, b"\xdd\x05" + struct.pack("<I", PFLT_CONST) + b"\xc3")
        uc.mem_write(PFLT_CONST, struct.pack("<d", 3.25))

        for addr, data in env.common_ops:
            uc.mem_write(addr, data)

        pflt_g = 0x7E4600 if env.is_game else 0x7E064C
        uc.mem_write(pflt_g, struct.pack("<I", PFLT_STUB))
        uc.mem_write(self.C["heap_g"], struct.pack("<I", 0x12340000))

        def on_end(u, address, size, user):
            if address == END_SENTINEL:
                u.emu_stop()

        uc.hook_add(UC_HOOK_CODE, on_end, None, END_SENTINEL, END_SENTINEL)

        if code_hooks:
            from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_EDX

            hook_map = {}
            for spec in code_hooks:
                hook_map[spec["eip"]] = spec

            def on_mut(u, address, size, user):
                spec = hook_map.get(address)
                if spec is None:
                    return
                if spec["kind"] == "skip":
                    u.reg_write(UC_X86_REG_EIP, address + spec["size"])
                elif spec["kind"] == "const_edx":
                    u.reg_write(UC_X86_REG_EDX, spec["value"] & 0xFFFFFFFF)

            uc.hook_add(UC_HOOK_CODE, on_mut)

        r = self.call(self.C["tag_init"], stack=[1])
        if not r.completed:
            raise ProbeAssertionError(f"tag_init failed: {r.exc} {r.fault}")

    def w(self, addr, data):
        self.uc.mem_write(addr, bytes(data))

    def w32(self, addr, v):
        self.w(addr, struct.pack("<I", v & 0xFFFFFFFF))

    def w16(self, addr, v):
        self.w(addr, struct.pack("<H", v & 0xFFFF))

    def w8(self, addr, v):
        self.w(addr, bytes([v & 0xFF]))

    def w64(self, addr, v):
        self.w(addr, struct.pack("<Q", v & 0xFFFFFFFFFFFFFFFF))

    def r(self, addr, size):
        return bytes(self.uc.mem_read(addr, size))

    def r32(self, addr):
        return struct.unpack("<I", self.r(addr, 4))[0]

    def r16(self, addr):
        return struct.unpack("<H", self.r(addr, 2))[0]

    def r8(self, addr):
        return self.r(addr, 1)[0]

    def r64(self, addr):
        return struct.unpack("<Q", self.r(addr, 8))[0]

    def stop_byte(self):
        return self.r8(self.C["stop_g"])

    def dlg_calls(self):
        return self.r32(COUNTS_ADDR)

    def reset_counters(self):
        self.w(COUNTS_ADDR, struct.pack("<3I", 0, 0, 0))

    def call(self, fn, eax=0, edx=0, stack=(), count=None):
        from unicorn import UC_HOOK_MEM_INVALID
        from unicorn.x86_const import (
            UC_X86_REG_EAX,
            UC_X86_REG_EDX,
            UC_X86_REG_EIP,
            UC_X86_REG_ESP,
            UC_X86_REG_FPCW,
        )

        uc = self.uc
        uc.mem_write(STACK_BASE, b"\x00" * 0x18000)
        uc.mem_write(END_SENTINEL, b"\xcc")
        esp = STACK_BASE + 0x8000
        items = [END_SENTINEL] + [a & 0xFFFFFFFF for a in stack]
        uc.mem_write(esp, struct.pack("<" + "I" * len(items), *items))
        uc.reg_write(UC_X86_REG_ESP, esp)
        uc.reg_write(UC_X86_REG_EAX, eax & 0xFFFFFFFF)
        uc.reg_write(UC_X86_REG_EDX, edx & 0xFFFFFFFF)
        uc.reg_write(UC_X86_REG_FPCW, 0x027F)
        faults = []

        def on_invalid(u, access, address, size, value, user):
            faults.append((access, address, u.reg_read(UC_X86_REG_EIP)))
            return False

        fh = uc.hook_add(UC_HOOK_MEM_INVALID, on_invalid)
        exc = None
        try:
            uc.emu_start(fn, END_SENTINEL, count=count or self.count_cap)
        except Exception as e:
            exc = str(e)
        uc.hook_del(fh)
        if exc is None and not faults and uc.reg_read(UC_X86_REG_EIP) != END_SENTINEL:
            self.capped += 1
        completed = exc is None and not faults and uc.reg_read(UC_X86_REG_EIP) == END_SENTINEL
        return CallResult(completed, uc.reg_read(UC_X86_REG_EAX), uc.reg_read(UC_X86_REG_EDX), exc, faults[:1])

    def ctx_writes_watch(self, lo, hi):
        from unicorn import UC_HOOK_MEM_WRITE

        hits = []

        def on_write(u, access, address, size, value, user):
            hits.append((address, size))

        handle = self.uc.hook_add(UC_HOOK_MEM_WRITE, on_write, None, lo, hi)
        return hits, handle

    def args_watch(self, eips, nargs=2):
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP

        wanted = set(eips)
        recs = []

        def on_code(u, address, size, user):
            if address not in wanted:
                return
            esp = u.reg_read(UC_X86_REG_ESP)
            args = struct.unpack(f"<{nargs}I", u.mem_read(esp + 4, 4 * nargs))
            recs.append((address,) + args)

        handle = self.uc.hook_add(UC_HOOK_CODE, on_code, None, min(eips), max(eips))
        return recs, handle

    def eax_watch(self, eips):
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX

        wanted = set(eips)
        recs = []

        def on_code(u, address, size, user):
            if address in wanted:
                recs.append((address, u.reg_read(UC_X86_REG_EAX)))

        handle = self.uc.hook_add(UC_HOOK_CODE, on_code, None, min(eips), max(eips))
        return recs, handle

    def unwatch(self, handle):
        self.uc.hook_del(handle)


def check(cond, msg):
    if not cond:
        raise ProbeAssertionError(msg)


def setup_ctx_common(h, ctx, pre_d_gosub=0, if_d=6, loop_d=8, script_id=0, pc_sentinel=0x55555555):
    buf = bytearray(b"\x5A" * CTX_SIZE)
    struct.pack_into("<I", buf, 0x8024, LT)
    struct.pack_into("<H", buf, 0x8028, script_id)
    struct.pack_into("<I", buf, 0x8010, pc_sentinel)
    buf[0xA] = if_d & 0xFF
    buf[0x24D] = pre_d_gosub & 0xFF
    buf[0x550] = loop_d & 0xFF
    h.w(ctx, bytes(buf))
    h.w(LT, struct.pack("<512I", *[(0x40000000 + i * 7) & 0xFFFFFFFF for i in range(512)]))


def write_windows(h, specs, pc=0):
    pool = bytearray()
    wb = bytearray()
    for kw, typ, op, raw in specs:
        wb += win(kw, typ, op, len(raw), len(pool))
        pool += raw
    h.w(POOL, bytes(pool))
    h.w(WINS, bytes(wb))
    h.w8(ARGC_ARR + pc, len(specs))
    h.w32(PARR + 4 * pc, WINS)


def prep_decoder_globals(h, arg_int_sentinel=True, kw_prefill=None):
    C = h.C
    if kw_prefill is not None:
        h.w(C["kw_table"], bytes([kw_prefill]) * 100)
    if arg_int_sentinel:
        for s in range(1, 16):
            h.w64(C["arg_int"] + 8 * s, 0x5150000000000000 + s)
            h.w32(C["arg_str"] + 4 * s, 0)
    for arr in (C["kw_arr"], C["type_arr"], C["op_arr"], C["len_arr"], C["off_arr"]):
        for s in range(1, 6):
            h.w32(arr + 4 * s, 0x5A5A0000 + s)


def suite_reporter_stores(h, mode="augmented", store_index=None):
    C = h.C
    reps = list(enumerate(C["reps"]))
    if store_index is not None:
        reps = [(i, r) for i, r in reps if C["stop_store_eips"][i] == C["stop_store_eips"][store_index]]
    inits = (0, 7) if mode == "augmented" else (0,)
    flags = (0, 1, 2, 127) if mode == "augmented" else (1,)
    for ri, rep in reps:
        for init in inits:
            for flag in flags:
                h.w8(C["stop_g"], init)
                h.w8(C["modal_guard"], 0)
                h.w(C["msg_buf"], b"\x00" * 256)
                h.w(SAFE_STR, b"DUMMY\x00")
                setup_ctx_common(h, CTX)
                h.w32(C["ctx_g"], CTX)
                h.w32(C["pc_g"], 7)
                h.reset_counters()
                r = h.call(rep, stack=[0x18A88, flag] + [SAFE_STR] * 12)
                check(r.completed, f"reporter {ri} init {init} flag {flag} did not complete: {r.exc} {r.fault}")
                got = h.stop_byte()
                check(
                    got == flag,
                    f"reporter {ri} init {init} flag {flag}: stop={got:#x} expected {flag:#x}",
                )


def suite_tag_arith(h, mode="augmented"):
    C = h.C

    def ev(expr):
        h.w(EXPR, expr)
        h.w32(C["int_stack0"], 0)
        h.w32(C["int_stack0"] + 4, 0)
        r = h.call(C["int_eval"], stack=[EXPR, len(expr)])
        check(r.completed, f"INT_EVAL did not complete: {r.exc} {r.fault}")
        return r.eax, r.edx

    def expect(a, b, tag, want, label):
        expr = i64pkt(a) + i64pkt(b) + bytes([tag, 1, 0, 0])
        lo, hi = ev(expr)
        got = s64(lo, hi)
        check(got == want, f"{label}: got {got:#x} expected {want:#x}")

    expect(5, 1, 0x5E, 5 ^ 1, "xor small")
    expect(37, 5, 0x25, 2, "mod small")
    if mode == "augmented":
        a, b = 0x1234567887654321, 0x00000001FFFFFFFF
        expect(a, b, 0x5E, a ^ b, "xor high dwords")
        expect(-1, 0x55, 0x5E, (-1) ^ 0x55, "xor sign")
        expect(0x7F, -3, 0x5E, 0x7F ^ (-3), "xor mixed sign")
        expect(
            0xFF00FF00FF00FF00 - (1 << 64),
            0x0F0F0F0F0F0F0F0F,
            0x5E,
            -(1 << 64) + 0xF00FF00FF00FF00F,
            "xor overlapping high bits",
        )
        expect(100, 7, 0x25, 2, "mod 100 7")
        expect(-37, 5, 0x25, c_rem(-37, 5), "mod negative")
        expect(37, 0, 0x25, 0, "mod by zero")
        expect(-37, 0, 0x25, 0, "mod by zero negative dividend")
        expect(-(1 << 40), 3, 0x25, c_rem(-(1 << 40), 3), "mod 64-bit negative")
        expect(3, 4, 0x2B, 7, "add small")
        expect(a, b, 0x2B, (a + b) - (1 << 64) if a + b >= (1 << 63) else a + b, "add high dwords")
        expect(-(1 << 62), -(1 << 62), 0x2B, -(1 << 63), "add overflow wrap")


def write_donor_ctx(h, ctx, f, script_id):
    buf = bytearray(b"\x5A" * CTX_SIZE)
    buf[0xA] = f["if_d"]
    for i in range(max(s8(f["if_d"]), 0)):
        buf[0xB + i] = f["if_snaps"][i]
        struct.pack_into("<I", buf, 0x4C + 4 * i, f["if_pcs"][i])
        struct.pack_into("<I", buf, 0x14C + 4 * i, f["endif_pcs"][i])
    buf[0x24C] = f["b24c"]
    buf[0x24D] = f["gosub_d"]
    for i in range(max(s8(f["gosub_d"]), 0)):
        buf[0x24E + i] = f["g_if"][i]
        buf[0x28E + i] = f["g_loop"][i]
        struct.pack_into("<I", buf, 0x2D0 + 4 * i, f["ret_pcs"][i])
        struct.pack_into("<H", buf, 0x3D0 + 2 * i, f["ret_scripts"][i])
    buf[0x550] = f["loop_d"]
    for i in range(max(s8(f["loop_d"]), 0)):
        buf[0x551 + i] = f["l_if"][i]
        struct.pack_into("<I", buf, 0x594 + 4 * i, f["body"][i])
        struct.pack_into("<I", buf, 0x694 + 4 * i, f["exit"][i])
        struct.pack_into("<Q", buf, 0x798 + 8 * i, f["counters"][i])
        struct.pack_into("<Q", buf, 0x998 + 8 * i, f["limits"][i])
    buf[0xB98] = f["b98"]
    struct.pack_into("<I", buf, 0x7FFC, f["v7ffc"])
    struct.pack_into("<I", buf, 0x8010, f["pc8010"])
    struct.pack_into("<H", buf, 0x8028, script_id)
    struct.pack_into("<I", buf, 0x8024, LT)
    h.w(ctx, bytes(buf))
    h.w(LT, struct.pack("<512I", *[(0x40000000 + i * 7) & 0xFFFFFFFF for i in range(512)]))


def assert_deser_fields(h, ctx, f, label):
    def fail(what, got, want):
        raise ProbeAssertionError(f"{label}: {what} got {got!r} expected {want!r}")

    n_if = max(s8(f["if_d"]), 0)
    n_g = max(s8(f["gosub_d"]), 0)
    n_l = max(s8(f["loop_d"]), 0)
    if h.r8(ctx + 0xA) != f["if_d"]:
        fail("if_d", h.r8(ctx + 0xA), f["if_d"])
    for i in range(n_if):
        if h.r8(ctx + 0xB + i) != f["if_snaps"][i]:
            fail(f"if_snap[{i}]", h.r8(ctx + 0xB + i), f["if_snaps"][i])
        if h.r32(ctx + 0x4C + 4 * i) != f["if_pcs"][i]:
            fail(f"if_pc[{i}]", hex(h.r32(ctx + 0x4C + 4 * i)), hex(f["if_pcs"][i]))
        if h.r32(ctx + 0x14C + 4 * i) != f["endif_pcs"][i]:
            fail(f"endif_pc[{i}]", hex(h.r32(ctx + 0x14C + 4 * i)), hex(f["endif_pcs"][i]))
    if h.r8(ctx + 0x24C) != f["b24c"]:
        fail("b24c", h.r8(ctx + 0x24C), f["b24c"])
    if h.r8(ctx + 0x24D) != f["gosub_d"]:
        fail("gosub_d", h.r8(ctx + 0x24D), f["gosub_d"])
    for i in range(n_g):
        if h.r8(ctx + 0x24E + i) != f["g_if"][i]:
            fail(f"g_if[{i}]", h.r8(ctx + 0x24E + i), f["g_if"][i])
        if h.r8(ctx + 0x28E + i) != f["g_loop"][i]:
            fail(f"g_loop[{i}]", h.r8(ctx + 0x28E + i), f["g_loop"][i])
        if h.r32(ctx + 0x2D0 + 4 * i) != f["ret_pcs"][i]:
            fail(f"ret_pc[{i}]", hex(h.r32(ctx + 0x2D0 + 4 * i)), hex(f["ret_pcs"][i]))
        if h.r16(ctx + 0x3D0 + 2 * i) != f["ret_scripts"][i]:
            fail(f"ret_script[{i}]", hex(h.r16(ctx + 0x3D0 + 2 * i)), hex(f["ret_scripts"][i]))
    if h.r8(ctx + 0x550) != f["loop_d"]:
        fail("loop_d", h.r8(ctx + 0x550), f["loop_d"])
    for i in range(n_l):
        if h.r8(ctx + 0x551 + i) != f["l_if"][i]:
            fail(f"l_if[{i}]", h.r8(ctx + 0x551 + i), f["l_if"][i])
        if h.r32(ctx + 0x594 + 4 * i) != f["body"][i]:
            fail(f"body[{i}]", hex(h.r32(ctx + 0x594 + 4 * i)), hex(f["body"][i]))
        if h.r32(ctx + 0x694 + 4 * i) != f["exit"][i]:
            fail(f"exit[{i}]", hex(h.r32(ctx + 0x694 + 4 * i)), hex(f["exit"][i]))
        want_counter = f["counters"][i] & 0xFFFFFFFF
        want_counter |= 0xFFFFFFFF00000000 if want_counter & 0x80000000 else 0
        if h.r64(ctx + 0x798 + 8 * i) != want_counter:
            fail(f"counter[{i}]", hex(h.r64(ctx + 0x798 + 8 * i)), hex(want_counter))
        want_limit = f["limits"][i] & 0xFFFFFFFF
        want_limit |= 0xFFFFFFFF00000000 if want_limit & 0x80000000 else 0
        if h.r64(ctx + 0x998 + 8 * i) != want_limit:
            fail(f"limit[{i}]", hex(h.r64(ctx + 0x998 + 8 * i)), hex(want_limit))
    if h.r8(ctx + 0xB98) != f["b98"]:
        fail("b98", h.r8(ctx + 0xB98), f["b98"])
    if h.r32(ctx + 0x7FFC) != f["v7ffc"]:
        fail("v7ffc", hex(h.r32(ctx + 0x7FFC)), hex(f["v7ffc"]))
    if h.r32(ctx + 0x8010) != f["pc8010"]:
        fail("pc8010", hex(h.r32(ctx + 0x8010)), hex(f["pc8010"]))


def ser_vectors(mode):
    if mode == "baseline":
        f = donor_fields(1, 1, 1, b"data\\script\\eris\\test.yst")
        f["if_snaps"] = [0x10]
        f["if_pcs"] = [0x1000]
        f["endif_pcs"] = [0x2000]
        f["g_if"] = [0x30]
        f["g_loop"] = [0x40]
        f["ret_pcs"] = [0xA0000000]
        f["ret_scripts"] = [0x1234]
        f["l_if"] = [0x55]
        f["body"] = [0x1234]
        f["exit"] = [0x5678]
        f["counters"] = [0]
        f["limits"] = [500]
        f["b24c"] = 0x77
        return [(f, 0)]
    out = []
    out.append((donor_fields(0, 0, 0, b"data\\script\\eris\\test.yst", seed=1), 0))
    out.append((donor_fields(3, 4, 2, b"data\\script\\eris\\other.yst", seed=2), 1))
    out.append((donor_fields(2, 5, 3, b"data\\script\\eris\\test.yst", seed=3), 0))
    out.append((donor_fields(5, 2, 7, b"data\\script\\eris\\other.yst", seed=4), 1))
    neg = donor_fields(0, 0, 0, b"data\\script\\eris\\test.yst", seed=5)
    neg["if_d"] = 0x85
    out.append((neg, 0))
    odd = donor_fields(3, 3, 3, b"data\\script\\eris\\other.yst", seed=6)
    odd["if_snaps"] = [0xB1, 0x33, 0xF5]
    odd["if_pcs"] = [0xB1B3B5B7, 0xC1C3C5C7, 0xD1D3D5D7]
    odd["endif_pcs"] = [0xE1E3E5E7, 0xF1F3F5F7, 0x81838587]
    odd["b24c"] = 0xB3
    odd["g_if"] = [0xA1, 0xA3, 0xA5]
    odd["g_loop"] = [0xB5, 0xB7, 0xB9]
    odd["ret_pcs"] = [0x91939597, 0xA1A3A5A7, 0xB1B3B5B9]
    odd["ret_scripts"] = [0xB1B3, 0xC5C7, 0xD3D5]
    odd["l_if"] = [0xC1, 0xC3, 0xC5]
    odd["body"] = [0xD1D3D5D7, 0xE1E3E5E7, 0xF1F3F5F7]
    odd["exit"] = [0x83858789, 0x93959799, 0xA3A5A7A9]
    odd["counters"] = [0xB3B5B7B9, 0xC3C5C7C9, 0xD3D5D7D9]
    odd["limits"] = [0xE3E5E7E9, 0xF3F5F7F9, 0x8587898B]
    odd["b98"] = 0xD7
    odd["v7ffc"] = 0xCBCDCFCF
    odd["pc8010"] = 0xDBDDDFF1
    out.append((odd, 1))
    return out


def suite_ser(h, mode="augmented"):
    C = h.C
    h.w8(C["stop_g"], 0)
    for vi, (f, script_id) in enumerate(ser_vectors(mode)):
        write_donor_ctx(h, CTX, f, script_id)
        h.w(OUTB, b"\x5A" * 0x4000)
        r = h.call(C["ser"], eax=OUTB, edx=CTX)
        check(r.completed, f"ser vector {vi} did not complete: {r.exc} {r.fault}")
        want = python_ser(f)
        check(r.eax == len(want), f"ser vector {vi}: eax={r.eax:#x} expected len {len(want):#x}")
        got = h.r(OUTB, len(want) + 16)
        check(got[: len(want)] == want, f"ser vector {vi}: output bytes mismatch")
        check(
            got[len(want):] == b"\x5A" * 16,
            f"ser vector {vi}: bytes past end overwritten",
        )
    if mode != "baseline":
        long_name = b"data\\script\\eris\\" + b"L" * 290 + b".yst"
        set_custom_manifest(h, [long_name])
        f = donor_fields(0, 0, 0, long_name, seed=7)
        write_donor_ctx(h, CTX, f, 0)
        h.w(OUTB, b"\x5A" * 0x4000)
        r = h.call(C["ser"], eax=OUTB, edx=CTX)
        want = python_ser(f)
        check(r.completed and r.eax == len(want), f"ser long-name: eax={r.eax:#x} expected {len(want):#x}")
        check(h.r(OUTB, len(want)) == want, "ser long-name: output bytes mismatch")
        restore_manifest(h)
    r = h.call(C["ser"], eax=0, edx=CTX)
    check(r.completed and r.eax == 0xFFFFFFFF, f"ser null out: eax={r.eax:#x} completed={r.completed}")
    r = h.call(C["ser"], eax=OUTB, edx=0)
    check(r.completed and r.eax == 0xFFFFFFFF, f"ser null ctx: eax={r.eax:#x} completed={r.completed}")


def deser_valid_vectors(mode):
    if mode == "baseline":
        f = donor_fields(1, 1, 1, b"data\\script\\eris\\test.yst")
        return [(f, 0, None)]
    out = []
    out.append((donor_fields(0, 0, 0, b"data\\script\\eris\\test.yst", seed=1), 0, None))
    out.append((donor_fields(3, 4, 2, b"data\\script\\eris\\other.yst", seed=2), 1, None))
    out.append((donor_fields(2, 5, 3, b"data\\script\\eris\\test.yst", seed=3), 0, None))
    out.append((donor_fields(16, 0, 4, b"data\\script\\eris\\other.yst", seed=4), 1, None))
    return out


def set_custom_manifest(h, entries):
    for i, name in enumerate(entries):
        h.w(MAN_CUSTOM + i * 0x1000, name + b"\x00")
        h.w32(MAN_CUSTOM_TAB + 4 * i, MAN_CUSTOM + i * 0x1000)
    h.w32(h.C["man_tab_g"], MAN_CUSTOM_TAB)
    h.w32(h.C["man_cnt_g"], len(entries))


def restore_manifest(h):
    h.w32(h.C["man_tab_g"], 0x10300000)
    h.w32(h.C["man_cnt_g"], 2)


def suite_deser(h, mode="augmented"):
    C = h.C
    for vi, (f, script_id, _) in enumerate(deser_valid_vectors(mode)):
        snap = python_ser(f)
        h.w(SNAP, snap)
        h.w(CTX2, b"\x5A" * CTX_SIZE)
        h.w32(CTX2 + 0x8024, LT)
        h.w16(CTX2 + 0x8028, 9)
        h.w8(C["stop_g"], 0)
        h.w8(C["modal_guard"], 0)
        h.reset_counters()
        r = h.call(C["deser"], eax=SNAP, edx=CTX2)
        check(r.completed, f"deser vector {vi} did not complete: {r.exc} {r.fault}")
        want = python_deser(snap)
        check(
            r.eax == want["end_off"],
            f"deser vector {vi}: eax={r.eax:#x} expected end {want['end_off']:#x}",
        )
        assert_deser_fields(h, CTX2, f, f"deser vector {vi}")
        check(h.r16(CTX2 + 0x8028) == script_id, f"deser vector {vi}: script_id={h.r16(CTX2 + 0x8028)} expected {script_id}")
        check(h.stop_byte() == 0, f"deser vector {vi}: stop={h.stop_byte()} expected 0")

    if mode == "augmented":
        base_f = donor_fields(1, 1, 1, b"", seed=9)
        long_name = b"data\\script\\eris\\" + b"Q" * 580
        for raw_len, match_len, match_idx in (
            (0x105, 0x105, 1),
            (0x106, 0x106, 1),
            (0x107, 0x106, 1),
            (0x250, 0x106, 1),
        ):
            path = long_name[:raw_len]
            f = donor_fields(1, 1, 1, path, seed=7)
            snap = python_ser(f)
            h.w(SNAP, snap)
            h.w(CTX2, b"\x5A" * CTX_SIZE)
            h.w32(CTX2 + 0x8024, LT)
            h.w16(CTX2 + 0x8028, 9)
            h.w8(C["stop_g"], 0)
            h.w8(C["modal_guard"], 0)
            h.reset_counters()
            set_custom_manifest(h, [b"data\\script\\eris\\decoy.yst", long_name[:match_len]])
            r = h.call(C["deser"], eax=SNAP, edx=CTX2)
            restore_manifest(h)
            check(r.completed, f"deser L={raw_len:#x} did not complete: {r.exc} {r.fault}")
            want = python_deser(snap)
            check(
                r.eax == want["end_off"],
                f"deser L={raw_len:#x}: eax={r.eax:#x} expected end {want['end_off']:#x}",
            )
            check(
                h.r16(CTX2 + 0x8028) == match_idx,
                f"deser L={raw_len:#x}: script_id={h.r16(CTX2 + 0x8028)} expected {match_idx}",
            )
            check(h.stop_byte() == 0, f"deser L={raw_len:#x}: stop={h.stop_byte()} expected 0")
            assert_deser_fields(h, CTX2, f, f"deser L={raw_len:#x}")

        for mi in (0, 7):
            f = donor_fields(2, 2, 1, b"data\\script\\eris\\test.yst", seed=11)
            snap = bytearray(python_ser(f))
            snap[mi] ^= 0xFF
            h.w(SNAP, bytes(snap))
            h.w(CTX2, b"\x5A" * CTX_SIZE)
            h.w32(CTX2 + 0x8024, LT)
            h.w16(CTX2 + 0x8028, 9)
            h.w8(C["stop_g"], 0)
            h.w8(C["modal_guard"], 0)
            h.reset_counters()
            hits, handle = h.ctx_writes_watch(CTX2, CTX2 + CTX_SIZE)
            recs, rhandle = h.args_watch(C["reps"])
            r = h.call(C["deser"], eax=SNAP, edx=CTX2)
            h.unwatch(handle)
            h.unwatch(rhandle)
            check(r.completed, f"deser magic[{mi}] did not complete: {r.exc} {r.fault}")
            check(r.eax == 0, f"deser magic[{mi}]: eax={r.eax:#x} expected 0")
            check(h.stop_byte() == 1, f"deser magic[{mi}]: stop={h.stop_byte()} expected 1")
            check(not hits, f"deser magic[{mi}]: {len(hits)} unexpected ctx writes")
            check(recs == [(C["reps"][3], 0xDBBA0, 1)], f"deser magic[{mi}]: reporter args {recs}")

        f = donor_fields(2, 2, 1, b"data\\script\\eris\\missing.yst", seed=13)
        snap = python_ser(f)
        h.w(SNAP, snap)
        h.w(CTX2, b"\x5A" * CTX_SIZE)
        h.w32(CTX2 + 0x8024, LT)
        h.w16(CTX2 + 0x8028, 9)
        h.w8(C["stop_g"], 0)
        h.w8(C["modal_guard"], 0)
        h.reset_counters()
        recs, rhandle = h.args_watch(C["reps"])
        r = h.call(C["deser"], eax=SNAP, edx=CTX2)
        h.unwatch(rhandle)
        check(r.completed, f"deser miss did not complete: {r.exc} {r.fault}")
        check(r.eax == 0, f"deser miss: eax={r.eax:#x} expected 0")
        check(h.stop_byte() == 1, f"deser miss: stop={h.stop_byte()} expected 1")
        check(h.r16(CTX2 + 0x8028) == 9, f"deser miss: script_id={h.r16(CTX2 + 0x8028)} expected unchanged 9")
        check(recs == [(C["reps"][1], 0x18EF2, 1)], f"deser miss: reporter args {recs}")
        assert_deser_fields(h, CTX2, f, "deser miss")

    f0 = donor_fields(1, 1, 1, b"data\\script\\eris\\test.yst")
    snap0 = python_ser(f0)
    h.w(SNAP, snap0)
    h.w(CTX2, b"\x5A" * CTX_SIZE)
    r = h.call(C["deser"], eax=0, edx=CTX2)
    check(r.completed and r.eax == 0xFFFFFFFF, f"deser null str: eax={r.eax:#x} completed={r.completed}")
    check(h.r(CTX2, CTX_SIZE) == b"\x5A" * CTX_SIZE, "deser null str: ctx modified")
    r = h.call(C["deser"], eax=SNAP, edx=0)
    check(r.completed and r.eax == 0xFFFFFFFF, f"deser null ctx: eax={r.eax:#x} completed={r.completed}")


def pint_slot(ctx, d_new, pos):
    return ctx + 0xBA0 + 88 * d_new + 8 * pos


def pflt_slot(ctx, d_new, pos):
    return ctx + 0x21A0 + 88 * d_new + 8 * pos


def pstr_slot(ctx, d_new, pos):
    return ctx + 0x37A0 + 44 * d_new + 4 * pos


def flag_slot(ctx, d_new, pos):
    return ctx + 0x7A7C + 11 * d_new + pos


def gosub_setup(h, pre_d, pc, if_d=6, loop_d=8):
    setup_ctx_common(h, CTX, pre_d_gosub=pre_d, if_d=if_d, loop_d=loop_d)
    h.w(CTX + 0x37A0, b"\x00" * (44 * 66 + 44))
    for ri, row in enumerate((pre_d + 1, pre_d + 2)):
        for pos in range(11):
            buf = PSTR_BUFS + 0x100 * (ri * 11 + pos)
            h.w32(pstr_slot(CTX, row, pos), buf)
            h.w(buf, b"\xAA" * 32)
    h.w32(CTX + 0x8018, ARGC_ARR)
    h.w32(CTX + 0x801C, PARR)
    h.w32(CTX + 0x8020, POOL)
    h.w32(h.C["ctx_g"], CTX)
    h.w32(h.C["pc_g"], pc)
    h.w8(h.C["stop_g"], 0)
    h.w8(h.C["modal_guard"], 0)
    h.reset_counters()
    prep_decoder_globals(h)


def assert_gosub_pstr(h, label, skip_positions=()):
    check(h.r(PSTR_BUFS, 32) == b"\xAA" * 32, f"{label}: pstr pos0 buffer clobbered")
    for pos in range(1, 11):
        if pos in skip_positions:
            continue
        check(h.r8(PSTR_BUFS + 0x100 * pos) == 0,
              f"{label}: pstr pos{pos} buffer[0]={h.r8(PSTR_BUFS + 0x100 * pos):#x} expected 0")
    for pos in range(11):
        check(h.r(PSTR_BUFS + 0x100 * (11 + pos), 32) == b"\xAA" * 32,
              f"{label}: next-depth pstr pos{pos} buffer clobbered")


def assert_gosub_success(h, pre_d, pc, target_pc, label):
    if_d, loop_d = 6, 8
    check(h.r8(CTX + 0x24D) == (pre_d + 1) & 0xFF, f"{label}: D_after={h.r8(CTX + 0x24D)} expected {pre_d + 1}")
    check(h.r32(CTX + 0x2D0 + 4 * pre_d) == (pc + 1) & 0xFFFFFFFF,
          f"{label}: ret_pc={h.r32(CTX + 0x2D0 + 4 * pre_d):#x} expected {(pc + 1) & 0xFFFFFFFF:#x}")
    check(h.r16(CTX + 0x3D0 + 2 * pre_d) == 0, f"{label}: ret_script={h.r16(CTX + 0x3D0 + 2 * pre_d)} expected 0")
    want_line = (0x40000000 + pc * 7) & 0xFFFFFFFF
    check(h.r32(CTX + 0x450 + 4 * pre_d) == want_line,
          f"{label}: line={h.r32(CTX + 0x450 + 4 * pre_d):#x} expected {want_line:#x}")
    check(h.r8(CTX + 0x24E + pre_d) == if_d, f"{label}: if_snap={h.r8(CTX + 0x24E + pre_d)} expected {if_d}")
    want_loop_snap = loop_d
    if 0x450 + 4 * pre_d == 0x550:
        # yu-ris line[] store at pre_d=64 aliases the loop-depth counter at
        # ctx+0x550, and the loop snapshot reads the counter after that store.
        want_loop_snap = want_line & 0xFF
    check(h.r8(CTX + 0x28E + pre_d) == want_loop_snap,
          f"{label}: loop_snap={h.r8(CTX + 0x28E + pre_d)} expected {want_loop_snap}")
    check(h.r32(CTX + 0x8010) == target_pc, f"{label}: pc={h.r32(CTX + 0x8010):#x} expected {target_pc:#x}")
    check(h.stop_byte() == 0, f"{label}: stop={h.stop_byte()} expected 0")


def suite_gosub(h, mode="augmented"):
    C = h.C
    X = DECODER_EXTRAS[h.env.build]
    lbl_pkt = strpkt(b"MAIN_LABEL")

    if mode == "baseline":
        pc = 0x37
        gosub_setup(h, 0, pc)
        write_windows(h, [(0, 1, 0, lbl_pkt), (1, 1, 0, i64pkt(7))], pc=pc)
        r = h.call(C["gosub"])
        check(r.completed and r.eax == 0, f"gosub baseline: eax={r.eax:#x} {r.exc} {r.fault}")
        check(h.r8(CTX + 0x24D) == 1, "gosub baseline: D_after != 1")
        check(h.r32(CTX + 0x2D0) == pc + 1, "gosub baseline: ret_pc wrong")
        check(h.r32(CTX + 0x8010) == 0x4100, "gosub baseline: target wrong")
        return

    for pre_d, pc in ((0, 0x37), (1, 0x1A5), (2, 0x99), (15, 0x100), (62, 3), (63, 0x77), (64, 0x55)):
        gosub_setup(h, pre_d, pc)
        write_windows(h, [(0, 1, 0, lbl_pkt)], pc=pc)
        hits, handle = h.ctx_writes_watch(CTX, CTX + CTX_SIZE)
        recs, handle2 = h.args_watch(C["reps"], nargs=5)
        r = h.call(C["gosub"])
        h.unwatch(handle)
        h.unwatch(handle2)
        label = f"gosub pre_d={pre_d}"
        if pre_d == 63:
            check(r.completed, f"{label} did not complete: {r.exc} {r.fault}")
            check(r.eax == 0xFFFFFFFF, f"{label}: eax={r.eax:#x} expected -1")
            check(h.r8(CTX + 0x24D) == 63, f"{label}: D changed to {h.r8(CTX + 0x24D)}")
            check(not hits, f"{label}: {len(hits)} unexpected ctx writes")
            check(h.stop_byte() == 1, f"{label}: stop={h.stop_byte()} expected 1")
            check(h.dlg_calls() == 1, f"{label}: dlg={h.dlg_calls()} expected 1")
            name74 = h.r32(h.r32(C["cmd_names_g"]) + 0x74)
            check(recs == [(C["reps"][0], 0x18CE0, 1, name74, name74, 0x40)],
                  f"{label}: reporter args {recs}")
        else:
            check(r.completed and r.eax == 0, f"{label}: eax={r.eax:#x} {r.exc} {r.fault}")
            assert_gosub_success(h, pre_d, pc, 0x4100, label)
            assert_gosub_pstr(h, label)

    pc = 0x42
    gosub_setup(h, 0, pc)
    write_windows(h, [(0, 1, 0, lbl_pkt), (3, 1, 0, i64pkt(0x1122334455667788))], pc=pc)
    r = h.call(C["gosub"])
    check(r.completed and r.eax == 0, f"gosub param single PINT: eax={r.eax:#x} {r.exc} {r.fault}")
    for pos in (1, 2):
        check(h.r64(pint_slot(CTX, 1, pos)) == 0, f"gosub param: pos{pos} PINT not cleared: {h.r64(pint_slot(CTX, 1, pos)):#x}")
        check(h.r64(pflt_slot(CTX, 1, pos)) == 0, f"gosub param: pos{pos} PFLT not cleared")
        check(h.r8(flag_slot(CTX, 1, pos)) == 0, f"gosub param: pos{pos} flag={h.r8(flag_slot(CTX, 1, pos))} expected 0")
    check(h.r64(pint_slot(CTX, 1, 3)) == 0x1122334455667788,
          f"gosub param: pos3 PINT={h.r64(pint_slot(CTX, 1, 3)):#x}")
    check(h.r64(pflt_slot(CTX, 1, 3)) == 0x5A5A5A5A5A5A5A5A, "gosub param: pos3 PFLT slot touched")
    check(h.r8(flag_slot(CTX, 1, 3)) == 1, f"gosub param: pos3 flag={h.r8(flag_slot(CTX, 1, 3))} expected 1")
    for pos in range(4, 11):
        check(h.r64(pint_slot(CTX, 1, pos)) == 0, f"gosub param: tail pos{pos} PINT not cleared")
        check(h.r64(pflt_slot(CTX, 1, pos)) == 0, f"gosub param: tail pos{pos} PFLT not cleared")
        check(h.r8(flag_slot(CTX, 1, pos)) == 0, f"gosub param: tail pos{pos} flag not cleared")
    assert_gosub_success(h, 0, pc, 0x4100, "gosub param single PINT")
    assert_gosub_pstr(h, "gosub param single PINT", skip_positions={3})

    pc = 0x47
    gosub_setup(h, 0, pc)
    write_windows(h, [(0, 1, 0, lbl_pkt), (1, 1, 0, i64pkt(0x1111)), (2, 1, 0, i64pkt(0x2222))], pc=pc)
    eax_recs, handle = h.eax_watch([X["gosub_dec"]])
    r = h.call(C["gosub"])
    h.unwatch(handle)
    check(r.completed and r.eax == 0, f"gosub consec PINT: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.r64(pint_slot(CTX, 1, 1)) == 0x1111,
          f"gosub consec: pos1 PINT={h.r64(pint_slot(CTX, 1, 1)):#x} expected 0x1111")
    check(h.r64(pint_slot(CTX, 1, 2)) == 0x2222,
          f"gosub consec: pos2 PINT={h.r64(pint_slot(CTX, 1, 2)):#x} expected 0x2222")
    check(h.r8(flag_slot(CTX, 1, 1)) == 1 and h.r8(flag_slot(CTX, 1, 2)) == 1, "gosub consec: flags wrong")
    check(h.r64(pint_slot(CTX, 1, 3)) == 0, "gosub consec: pos3 not cleared")
    check(eax_recs == [(X["gosub_dec"], 0x1D)], f"gosub consec: decoder eax {eax_recs} expected 0x1d")
    assert_gosub_success(h, 0, pc, 0x4100, "gosub consec PINT")
    assert_gosub_pstr(h, "gosub consec PINT", skip_positions={1, 2})

    pc = 0x48
    gosub_setup(h, 0, pc)
    write_windows(h, [(0, 1, 0, lbl_pkt)] + [(k, 1, 0, i64pkt(k)) for k in range(1, 11)], pc=pc)
    r = h.call(C["gosub"])
    check(r.completed and r.eax == 0, f"gosub ten args: eax={r.eax:#x} {r.exc} {r.fault}")
    for k in range(1, 11):
        check(h.r64(pint_slot(CTX, 1, k)) == k,
              f"gosub ten args: pos{k} PINT={h.r64(pint_slot(CTX, 1, k)):#x} expected {k:#x}")
        check(h.r8(flag_slot(CTX, 1, k)) == 1, f"gosub ten args: pos{k} flag != 1")
    check(h.r8(flag_slot(CTX, 2, 0)) == 0x5A, "gosub ten args: pos11 flag clobbered")
    check(h.r64(pint_slot(CTX, 2, 0)) == 0x5A5A5A5A5A5A5A5A, "gosub ten args: pos11 PINT clobbered")
    check(h.r64(pflt_slot(CTX, 2, 0)) == 0x5A5A5A5A5A5A5A5A, "gosub ten args: pos11 PFLT clobbered")
    assert_gosub_success(h, 0, pc, 0x4100, "gosub ten args")
    assert_gosub_pstr(h, "gosub ten args", skip_positions=set(range(1, 11)))

    pc = 0x49
    gosub_setup(h, 0, pc)
    write_windows(h, [(0, 1, 0, lbl_pkt), (22, 1, 0, strpkt(b"SECOND_STR"))], pc=pc)
    r = h.call(C["gosub"])
    check(r.completed and r.eax == 0, f"gosub PSTR pos2: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.r32(pstr_slot(CTX, 1, 2)) == PSTR_BUFS + 0x200,
          f"gosub PSTR pos2: slot ptr={h.r32(pstr_slot(CTX, 1, 2)):#x}")
    check(h.r(PSTR_BUFS + 0x200, 11) == b"SECOND_STR\x00",
          f"gosub PSTR pos2: content {h.r(PSTR_BUFS + 0x200, 11)!r}")
    check(h.r8(flag_slot(CTX, 1, 2)) == 1, "gosub PSTR pos2: flag != 1")
    check(h.r8(PSTR_BUFS + 0x100) == 0, "gosub PSTR pos2: pos1 buffer not cleared")
    assert_gosub_success(h, 0, pc, 0x4100, "gosub PSTR pos2")
    assert_gosub_pstr(h, "gosub PSTR pos2", skip_positions={2})

    pc = 0x43
    gosub_setup(h, 0, pc)
    write_windows(
        h,
        [(0, 1, 0, lbl_pkt), (11, 2, 0, b"3.25"), (1, 1, 0, i64pkt(0x1111222233334444))],
        pc=pc,
    )
    r = h.call(C["gosub"])
    check(r.completed and r.eax == 0, f"gosub group priority: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.r64(pint_slot(CTX, 1, 1)) == 0x1111222233334444,
          f"gosub priority: pos1 PINT={h.r64(pint_slot(CTX, 1, 1)):#x} expected arg_int[3]")
    check(h.r64(pflt_slot(CTX, 1, 1)) == 0x5A5A5A5A5A5A5A5A, "gosub priority: pos1 PFLT slot touched")
    check(h.r8(flag_slot(CTX, 1, 1)) == 1, "gosub priority: pos1 flag != 1")
    check(h.r64(pint_slot(CTX, 1, 2)) == 0, "gosub priority: pos2 PINT not cleared")
    check(h.r8(flag_slot(CTX, 1, 2)) == 0, "gosub priority: pos2 flag != 0")
    assert_gosub_success(h, 0, pc, 0x4100, "gosub group priority")
    assert_gosub_pstr(h, "gosub group priority", skip_positions={1})

    pc = 0x44
    gosub_setup(h, 0, pc)
    write_windows(h, [(0, 1, 0, lbl_pkt), (11, 2, 0, b"3.25")], pc=pc)
    r = h.call(C["gosub"])
    check(r.completed and r.eax == 0, f"gosub PFLT: eax={r.eax:#x} {r.exc} {r.fault}")
    got_flt = h.r64(pflt_slot(CTX, 1, 1))
    check(got_flt == struct.unpack("<Q", struct.pack("<d", 3.25))[0],
          f"gosub PFLT: pos1 PFLT={got_flt:#x} expected 3.25 bits")
    check(h.r8(flag_slot(CTX, 1, 1)) == 1, "gosub PFLT: pos1 flag != 1")
    assert_gosub_pstr(h, "gosub PFLT", skip_positions={1})

    pc = 0x45
    gosub_setup(h, 0, pc)
    dst_buf = PSTR_BUFS + 0x2000
    h.w(dst_buf, b"X" * 100 + b"\x00")
    h.w32(pstr_slot(CTX, 1, 1), dst_buf)
    write_windows(h, [(0, 1, 0, lbl_pkt), (21, 1, 0, strpkt(b"HELLO"))], pc=pc)
    r = h.call(C["gosub"])
    check(r.completed and r.eax == 0, f"gosub PSTR: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.r32(pstr_slot(CTX, 1, 1)) == dst_buf, "gosub PSTR: slot pointer changed")
    want_str = b"HELLO\x00" + b"X" * 94 + b"\x00"
    check(h.r(dst_buf, 101) == want_str, f"gosub PSTR: buffer content {h.r(dst_buf, 16)!r}")
    check(h.r8(flag_slot(CTX, 1, 1)) == 1, "gosub PSTR: pos1 flag != 1")
    assert_gosub_success(h, 0, pc, 0x4100, "gosub PSTR")
    assert_gosub_pstr(h, "gosub PSTR", skip_positions={1})

    pc = 0x46
    gosub_setup(h, 0, pc)
    h.w32(C["label_tab_g"] - 4, 0)
    write_windows(h, [(0, 0, 0, strpkt(b"MISSING_LABEL")), (1, 1, 0, i64pkt(0xABCDEF0123456789 & 0xFFFFFFFFFFFFFFFF))], pc=pc)
    recs, handle = h.args_watch(C["reps"], nargs=3)
    r = h.call(C["gosub"])
    h.unwatch(handle)
    check(r.completed, f"gosub label miss did not complete: {r.exc} {r.fault}")
    check(r.eax == 0xFFFFFFFF, f"gosub label miss: eax={r.eax:#x} expected -1")
    check(h.stop_byte() == 1, "gosub label miss: stop != 1")
    check(h.r8(CTX + 0x24D) == 0, "gosub label miss: D changed")
    check(h.r64(pint_slot(CTX, 1, 1)) == 0xABCDEF0123456789, "gosub label miss: param slot not written")
    check(len(recs) == 1 and recs[0][0] == C["reps"][0] and recs[0][1] == 0x1A694 and recs[0][2] == 1,
          f"gosub label miss: reporter args {recs}")
    check(h.r(recs[0][3], 14) == b"MISSING_LABEL\x00", f"gosub label miss: arg3 {h.r(recs[0][3], 14)!r}")


def suite_decoder_range(h, mode="augmented"):
    C = h.C
    X = DECODER_EXTRAS[h.env.build]
    ENV_BLK = EXPR + 0x2000

    def setup(windows, cmd, stack0=0):
        setup_ctx_common(h, CTX)
        h.w32(CTX + 0x8018, ARGC_ARR)
        h.w32(CTX + 0x801C, PARR)
        h.w32(CTX + 0x8020, POOL)
        h.w32(C["ctx_g"], CTX)
        h.w32(C["pc_g"], 0)
        h.w8(C["stop_g"], 0)
        h.w8(C["modal_guard"], 0)
        h.reset_counters()
        write_windows(h, windows, pc=0)
        h.w(C["kw_table"], b"\x55" * 100)
        h.w32(X["kw_after"], 0x5A5A5A5A)
        for s in range(1, 6):
            h.w64(C["arg_int"] + 8 * s, 0x7777888800000000 + s)
            h.w32(C["arg_str"] + 4 * s, 0)
            h.w32(X["arg_flt"] + 4 * s, 0x5A5A0000 + s)
            h.w32(C["lvalue_a"] + 4 * s, 0x5A5A1000 + s)
            h.w32(C["lvalue_b"] + 4 * s, 0x5A5A2000 + s)
            h.w8(C["lvalue_flag"] + s, 0x5A)
        for arr in (C["kw_arr"], C["type_arr"], C["op_arr"], C["len_arr"], C["off_arr"]):
            for s in range(1, 6):
                h.w32(arr + 4 * s, 0x5A5A0000 + s)
        h.w32(C["int_stack0"], stack0)
        h.w32(C["int_stack0"] + 4, 0)
        h.w32(X["env_struct"], ENV_BLK)
        h.w32(ENV_BLK + 0xC, 0x1234)
        h.w32(ENV_BLK + 0x10, 0x5678)
        h.w32(C["lvalue_src_a"], 0x11223300)
        h.w32(C["lvalue_src_b"], 0x44556600)
        h.w8(C["lvalue_src_flag"], 0x77)

    def assert_undisturbed(n, label):
        check(h.r32(X["kw_after"]) == 0x5A5A5A5A, f"{label}: kw_after overwritten")
        for s in range(n + 1, 6):
            for arr in (C["kw_arr"], C["type_arr"], C["op_arr"], C["len_arr"], C["off_arr"]):
                check(h.r32(arr + 4 * s) == 0x5A5A0000 + s, f"{label}: slot {s} arr clobbered")
            check(h.r64(C["arg_int"] + 8 * s) == 0x7777888800000000 + s, f"{label}: slot {s} arg_int clobbered")
            check(h.r32(C["arg_str"] + 4 * s) == 0, f"{label}: slot {s} arg_str clobbered")
            check(h.r32(X["arg_flt"] + 4 * s) == 0x5A5A0000 + s, f"{label}: slot {s} arg_flt clobbered")
            check(h.r32(C["lvalue_a"] + 4 * s) == 0x5A5A1000 + s, f"{label}: slot {s} lvalue_a clobbered")
            check(h.r32(C["lvalue_b"] + 4 * s) == 0x5A5A2000 + s, f"{label}: slot {s} lvalue_b clobbered")
            check(h.r8(C["lvalue_flag"] + s) == 0x5A, f"{label}: slot {s} lvalue_flag clobbered")

    def assert_kw_table(want, label):
        got = [h.r8(C["kw_table"] + i) for i in range(100)]
        for i, v in enumerate(got):
            check(v == want.get(i, 0), f"{label}: kw_table[{i}]={v} expected {want.get(i, 0)}")

    def cmd_name(cmd):
        return h.r32(h.r32(C["cmd_names_g"]) + 4 * cmd)

    def kw_name(cmd, kw):
        return h.r32(h.r32(h.r32(C["kw_names_g"]) + 4 * cmd) + 4 * kw)

    def kind_fail(cmd, kw, value, want_msg, extra, label):
        setup([(kw, 1, 0, i64pkt(value))], cmd)
        recs, handle = h.args_watch(C["reps"], nargs=8)
        r = h.call(C["dec"], eax=cmd)
        h.unwatch(handle)
        check(r.completed, f"{label}: did not complete: {r.exc} {r.fault}")
        check(r.eax == 0xFFFFFFFF, f"{label}: eax={r.eax:#x} expected -1")
        check(h.stop_byte() == 1, f"{label}: stop != 1")
        check(h.dlg_calls() == 1, f"{label}: dlg={h.dlg_calls()}")
        want = [(C["reps"][0], want_msg, 1, cmd_name(cmd), kw_name(cmd, kw)) + extra]
        check(len(recs) == 1, f"{label}: reporter calls {recs} expected 1")
        got = [rec[: len(want[0])] for rec in recs]
        check(got == want, f"{label}: reporter args {recs} expected {want}")
        assert_undisturbed(1, label)
        assert_kw_table({kw: 1}, label)

    def kind_ok(cmd, kw, value, label):
        setup([(kw, 1, 0, i64pkt(value))], cmd)
        r = h.call(C["dec"], eax=cmd)
        check(r.completed and r.eax == 0, f"{label}: eax={r.eax:#x} {r.exc} {r.fault}")
        check(h.stop_byte() == 0, f"{label}: stop != 0")
        check(h.r64(C["arg_int"] + 8) == value & 0xFFFFFFFFFFFFFFFF, f"{label}: arg_int[1] wrong")
        assert_undisturbed(1, label)
        assert_kw_table({kw: 1}, label)

    if mode == "baseline":
        setup([(2, 1, 0, i64pkt(999))], 1)
        r = h.call(C["dec"], eax=1)
        check(r.completed and r.eax == 0xFFFFFFFF, f"dec baseline: eax={r.eax:#x} {r.exc} {r.fault}")
        check(h.stop_byte() == 1, "dec baseline: stop != 1")
        return

    setup([(27, 1, 0, i64pkt(5)), (2, 1, 0, i64pkt(999)), (33, 1, 0, i64pkt(7))], 1)
    r = h.call(C["dec"], eax=1)
    check(r.completed and r.eax == 0xFFFFFFFF, f"dec B1: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.r64(C["arg_int"] + 8) == 5, f"dec B1: arg_int[1]={h.r64(C['arg_int'] + 8):#x} expected 5")
    check(h.r64(C["arg_int"] + 16) == 999, f"dec B1: arg_int[2]={h.r64(C['arg_int'] + 16):#x} expected 999")
    check(h.r64(C["arg_int"] + 24) == 0x7777888800000003, "dec B1: arg_int[3] sentinel changed")
    check(h.r8(C["kw_table"] + 27) == 1, f"dec B1: kw_table[27]={h.r8(C['kw_table'] + 27)} expected 1")
    check(h.r8(C["kw_table"] + 2) == 2, f"dec B1: kw_table[2]={h.r8(C['kw_table'] + 2)} expected 2")
    check(h.r8(C["kw_table"] + 33) == 0, f"dec B1: kw_table[33]={h.r8(C['kw_table'] + 33)} expected 0")
    check(h.r8(C["kw_table"] + 95) == 0, "dec B1: kw_table not fully zeroed")
    check(h.r32(C["kw_arr"] + 4) == 27, "dec B1: kw_arr[1] != 27")
    check(h.r32(C["kw_arr"] + 8) == 2, "dec B1: kw_arr[2] != 2")
    check(h.r32(C["kw_arr"] + 12) == 0x5A5A0003, "dec B1: kw_arr[3] sentinel changed")
    check(h.stop_byte() == 1, "dec B1: stop != 1")
    check(h.dlg_calls() == 1, f"dec B1: dlg_calls={h.dlg_calls()} expected 1")

    setup([(2, 1, 0, i64pkt(999)), (27, 1, 0, i64pkt(7))], 1)
    r = h.call(C["dec"], eax=1)
    check(r.completed and r.eax == 0xFFFFFFFF, f"dec B2: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.r64(C["arg_int"] + 8) == 999, "dec B2: arg_int[1] != 999")
    check(h.r64(C["arg_int"] + 16) == 0x7777888800000002, "dec B2: arg_int[2] sentinel changed")
    check(h.r8(C["kw_table"] + 27) == 0, "dec B2: kw_table[27] != 0")
    check(h.r8(C["kw_table"] + 95) == 0, "dec B2: kw_table not fully zeroed")
    check(h.stop_byte() == 1, "dec B2: stop != 1")

    for value, want_ok in ((0, True), (1, True), (256, True), (-1, False), (257, False)):
        setup([(2, 1, 0, i64pkt(value))], 1)
        r = h.call(C["dec"], eax=1)
        label = f"dec kind12 value {value}"
        check(r.completed, f"{label} did not complete: {r.exc} {r.fault}")
        if want_ok:
            check(r.eax == 0, f"{label}: eax={r.eax:#x} expected 0")
            check(h.stop_byte() == 0, f"{label}: stop != 0")
            check(h.r64(C["arg_int"] + 8) == value & 0xFFFFFFFFFFFFFFFF, f"{label}: arg_int[1] wrong")
        else:
            check(r.eax == 0xFFFFFFFF, f"{label}: eax={r.eax:#x} expected -1")
            check(h.stop_byte() == 1, f"{label}: stop != 1")
            check(h.dlg_calls() == 1, f"{label}: dlg_calls={h.dlg_calls()} expected 1")

    for value, want_ok in ((0, True), (1, True), (-1, False), (2, False)):
        setup([(0, 1, 0, i64pkt(value))], 13)
        r = h.call(C["dec"], eax=13)
        label = f"dec kind3 value {value}"
        check(r.completed, f"{label} did not complete: {r.exc} {r.fault}")
        if want_ok:
            check(r.eax == 0, f"{label}: eax={r.eax:#x} expected 0")
            check(h.stop_byte() == 0, f"{label}: stop != 0")
        else:
            check(r.eax == 0xFFFFFFFF, f"{label}: eax={r.eax:#x} expected -1")
            check(h.stop_byte() == 1, f"{label}: stop != 1")

    setup([(3, 1, 0, bytes([0x48, 3, 0, 0x40]) + struct.pack("<H", 1999)), (4, 1, 0, i8pkt(9))], 1, stack0=0x20202020)
    r = h.call(C["dec"], eax=1)
    check(r.completed, f"dec A-type: did not complete: {r.exc} {r.fault}")
    check(r.eax == 0, f"dec A-type: eax={r.eax:#x} expected 0")
    check(h.r64(C["arg_int"] + 8) == 0x20202020,
          f"dec A-type: arg_int[1]={h.r64(C['arg_int'] + 8):#x} expected stack sentinel 0x20202020")
    check(h.r64(C["arg_int"] + 16) == 9, f"dec A-type: arg_int[2]={h.r64(C['arg_int'] + 16):#x} expected 9")
    check(h.stop_byte() == 1, "dec A-type: stop != 1")
    check(h.dlg_calls() == 1, f"dec A-type: dlg_calls={h.dlg_calls()} expected 1")

    setup([(3, 1, 0, i64pkt(0x1BADB002)), (0, 1, 0, strpkt(b"HELLO_STR"))], 1)
    heap0 = h.r32(HEAP_STATE)
    r = h.call(C["dec"], eax=1)
    check(r.completed and r.eax == 0, f"dec full-state: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.stop_byte() == 0 and h.dlg_calls() == 0, "dec full-state: stop/dlg set")
    check(h.r32(C["kw_arr"] + 4) == 3 and h.r32(C["kw_arr"] + 8) == 0, "dec full-state: kw_arr wrong")
    for s, want_len, want_off in ((1, 0xB, 0), (2, 0xE, 0xB)):
        check(h.r32(C["type_arr"] + 4 * s) == 1, f"dec full-state: type_arr[{s}] wrong")
        check(h.r32(C["op_arr"] + 4 * s) == 0, f"dec full-state: op_arr[{s}] wrong")
        check(h.r32(C["len_arr"] + 4 * s) == want_len, f"dec full-state: len_arr[{s}] wrong")
        check(h.r32(C["off_arr"] + 4 * s) == want_off, f"dec full-state: off_arr[{s}] wrong")
    check(h.r64(C["arg_int"] + 8) == 0x1BADB002, "dec full-state: arg_int[1] wrong")
    check(h.r64(C["arg_int"] + 16) == 0x7777888800000002, "dec full-state: arg_int[2] changed")
    str_ptr = heap0 + 0x10
    check(h.r32(C["arg_str"] + 4) == 0, "dec full-state: arg_str[1] changed")
    check(h.r32(C["arg_str"] + 8) == str_ptr, f"dec full-state: arg_str[2]={h.r32(C['arg_str'] + 8):#x} expected {str_ptr:#x}")
    check(h.r(str_ptr, 10) == b"HELLO_STR\x00", f"dec full-state: string content {h.r(str_ptr, 10)!r}")
    for s in (1, 2):
        check(h.r32(C["lvalue_a"] + 4 * s) == 0x11223300, f"dec full-state: lvalue_a[{s}] wrong")
        check(h.r32(C["lvalue_b"] + 4 * s) == 0x44556600, f"dec full-state: lvalue_b[{s}] wrong")
        check(h.r8(C["lvalue_flag"] + s) == 0, f"dec full-state: lvalue_flag[{s}] wrong")
        check(h.r32(X["arg_flt"] + 4 * s) == 0x5A5A0000 + s, f"dec full-state: arg_flt[{s}] changed")
    assert_undisturbed(2, "dec full-state")
    assert_kw_table({3: 1, 0: 2}, "dec full-state")

    setup([(0, 1, 0, strpkt(b"FIRST")), (26, 1, 0, strpkt(b"SECOND!"))], 1)
    heap0 = h.r32(HEAP_STATE)
    r = h.call(C["dec"], eax=1)
    check(r.completed and r.eax == 0, f"dec two-str: eax={r.eax:#x} {r.exc} {r.fault}")
    p1, p2 = heap0 + 0x10, heap0 + 0x1020
    check(h.r32(C["arg_str"] + 4) == p1, f"dec two-str: arg_str[1]={h.r32(C['arg_str'] + 4):#x} expected {p1:#x}")
    check(h.r32(C["arg_str"] + 8) == p2, f"dec two-str: arg_str[2]={h.r32(C['arg_str'] + 8):#x} expected {p2:#x}")
    check(h.r(p1, 6) == b"FIRST\x00", "dec two-str: first string wrong")
    check(h.r(p2, 8) == b"SECOND!\x00", "dec two-str: second string wrong")
    assert_kw_table({0: 1, 26: 2}, "dec two-str")

    write_windows(h, [(0, 1, 0, strpkt(b"THIRD"))], pc=0)
    h.w8(C["stop_g"], 0)
    h.w32(C["pc_g"], 0)
    h.reset_counters()
    heap0 = h.r32(HEAP_STATE)
    r = h.call(C["dec"], eax=1)
    check(r.completed and r.eax == 0, f"dec str-reuse: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.r32(C["arg_str"] + 4) == p1, f"dec str-reuse: arg_str[1]={h.r32(C['arg_str'] + 4):#x} expected reused {p1:#x}")
    check(h.r(p1, 6) == b"THIRD\x00", "dec str-reuse: content wrong")
    check(h.r32(HEAP_STATE) == heap0, "dec str-reuse: unexpected heap alloc")

    setup([(5, 1, 0, i64pkt(424242))], 2)
    r = h.call(C["dec"], eax=2)
    check(r.completed and r.eax == 0, f"dec flag2: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.stop_byte() == 0 and h.dlg_calls() == 0, "dec flag2: stop/dlg set")
    check(h.r32(X["arg_flt"] + 4) == POOL, f"dec flag2: arg_flt[1]={h.r32(X['arg_flt'] + 4):#x} expected {POOL:#x}")
    check(h.r64(C["arg_int"] + 8) == 0x7777888800000001, "dec flag2: arg_int[1] changed")
    check(h.r32(C["lvalue_a"] + 4) == 0x5A5A1001, "dec flag2: lvalue_a[1] changed")
    check(h.r8(C["lvalue_flag"] + 1) == 0x5A, "dec flag2: lvalue_flag[1] changed")
    assert_undisturbed(1, "dec flag2")
    assert_kw_table({5: 1}, "dec flag2")

    setup([(0, 1, 0, i64pkt(777))], 20)
    r = h.call(C["dec"], eax=20)
    check(r.completed and r.eax == 0, f"dec flag3: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.stop_byte() == 0 and h.dlg_calls() == 0, "dec flag3: stop/dlg set")
    check(h.r64(C["arg_int"] + 8) == 0x7777888800000001, "dec flag3: arg_int[1] changed")
    check(h.r32(X["arg_flt"] + 4) == 0x5A5A0001, "dec flag3: arg_flt[1] changed")
    check(h.r32(C["lvalue_a"] + 4) == 0x5A5A1001, "dec flag3: lvalue_a[1] changed")
    assert_undisturbed(1, "dec flag3")
    assert_kw_table({0: 1}, "dec flag3")

    setup([(2, 1, 0, strpkt(b"RNG_CHK"))], 51)
    h.w64(C["arg_int"] + 8, 1)
    r = h.call(C["dec"], eax=51)
    check(r.completed and r.eax == 0, f"dec str-kind3 ok: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.stop_byte() == 0 and h.dlg_calls() == 0, "dec str-kind3 ok: stop/dlg set")
    sp = h.r32(C["arg_str"] + 4)
    check(sp and h.r(sp, 8) == b"RNG_CHK\x00", f"dec str-kind3 ok: string at {sp:#x} wrong")
    check(h.r64(C["arg_int"] + 8) == 1, "dec str-kind3 ok: arg_int[1] changed")

    for stale, extra, tag in ((2, (2, 0, 0, 1), "lo"), (0x0100000000000002, (2, 0x01000000, 0, 1), "hi")):
        setup([(2, 1, 0, strpkt(b"RNG_CHK"))], 51)
        h.w64(C["arg_int"] + 8, stale)
        recs, handle = h.args_watch(C["reps"], nargs=8)
        r = h.call(C["dec"], eax=51)
        h.unwatch(handle)
        label = f"dec str-kind3 {tag} fail"
        check(r.completed, f"{label}: did not complete: {r.exc} {r.fault}")
        check(r.eax == 0xFFFFFFFF, f"{label}: eax={r.eax:#x} expected -1")
        check(h.stop_byte() == 1 and h.dlg_calls() == 1, f"{label}: stop/dlg wrong")
        want = [(C["reps"][0], 0x18A88, 1, cmd_name(51), kw_name(51, 2)) + extra]
        got = [rec[: len(want[0])] for rec in recs]
        check(got == want, f"{label}: reporter args {recs} expected {want}")

    v64 = lambda v: v & 0xFFFFFFFF
    min1 = s32(h.r32(X["min_tab"] + 4))
    kind_fail(22, 0, min1 - 1, 0x18A92, (v64(min1 - 1), 0xFFFFFFFF if min1 - 1 < 0 else 0, min1), "dec kind1 below")
    kind_ok(22, 0, min1, "dec kind1 min ok")
    min2 = s32(h.r32(X["min_tab"] + 8))
    kind_fail(1, 5, min2 - 1, 0x18A92, (v64(min2 - 1), 0xFFFFFFFF if min2 - 1 < 0 else 0, min2), "dec kind2 below")
    kind_ok(1, 5, min2, "dec kind2 min ok")
    kind_fail(1, 2, 257, 0x18A88, (257, 0, 0, 0x100), "dec kind12 above")
    kind_fail(21, 5, 0x1000000, 0x18A9C, (0x1000000, 0), "dec kind24 above")
    kind_ok(21, 5, 0xFFFFFF, "dec kind24 max ok")
    kind_ok(21, 5, -1, "dec kind24 neg ok")
    kind_fail(1, 24, 0x1000000, 0x18AA6, (0x1000000, 0), "dec kind25 above")
    kind_ok(1, 24, 0xFFFFFF, "dec kind25 max ok")
    kind_fail(55, 5, 0x1234, 0x18A88, (0x1234, 0, 0, 0x1233), "dec kind26 at limit")
    kind_ok(55, 5, 0x1233, "dec kind26 below ok")
    kind_fail(55, 6, 0x5678, 0x18A88, (0x5678, 0, 0, 0x5677), "dec kind27 at limit")
    kind_ok(55, 6, 0x5677, "dec kind27 below ok")
    k28 = 88 if h.env.is_game else 87
    kind_fail(k28, 0, -1, 0x18B64, (0xFFFFFFFF, 0xFFFFFFFF), "dec kind28 neg")
    kind_fail(k28, 0, 4, 0x18B5A, (4, 0, 3), "dec kind28 high")
    kind_ok(k28, 0, 3, "dec kind28 max ok")
    kind_ok(k28, 0, 0, "dec kind28 zero ok")


def suite_flow_depth(h, mode="augmented"):
    C = h.C

    def setup_if(pre_d, cond, else_pc=0x2222, endif_pc=0x3333, pc=5):
        setup_ctx_common(h, CTX, if_d=pre_d, loop_d=0x21)
        h.w32(CTX + 0x8018, ARGC_ARR)
        h.w32(CTX + 0x801C, PARR)
        h.w32(CTX + 0x8020, POOL)
        h.w32(C["ctx_g"], CTX)
        h.w32(C["pc_g"], pc)
        h.w8(C["stop_g"], 0)
        h.w8(C["modal_guard"], 0)
        h.reset_counters()
        raw = i64pkt(cond)
        wb = win(0, 1, 0, len(raw), 0) + win(0, 0, 0, else_pc, 0) + win(0, 0, 0, endif_pc, 0)
        h.w(POOL, raw)
        h.w(WINS, wb)
        h.w8(ARGC_ARR + pc, 3)
        h.w32(PARR + 4 * pc, WINS)

    def setup_loop(pre_d, limit, exit_pc=0x4444, pc=9):
        setup_ctx_common(h, CTX, if_d=0x13, loop_d=pre_d)
        h.w32(CTX + 0x8018, ARGC_ARR)
        h.w32(CTX + 0x801C, PARR)
        h.w32(CTX + 0x8020, POOL)
        h.w32(C["ctx_g"], CTX)
        h.w32(C["pc_g"], pc)
        h.w8(C["stop_g"], 0)
        h.w8(C["modal_guard"], 0)
        h.reset_counters()
        raw = i64pkt(limit)
        h.w(POOL, raw)
        h.w(WINS, win(0, 1, 0, len(raw), 0))
        h.w8(ARGC_ARR + pc, 1)
        h.w32(PARR + 4 * pc, WINS)
        prep_decoder_globals(h)
        h.w32(C["len_arr"] + 8, exit_pc)

    if mode == "baseline":
        setup_if(0, 1)
        r = h.call(C["if_handler"])
        check(r.completed and r.eax == 0, f"if baseline: eax={r.eax:#x} {r.exc} {r.fault}")
        check(h.r8(CTX + 0xA) == 1, "if baseline: depth != 1")
        setup_loop(0, 3)
        r = h.call(C["loop_handler"] if "loop_handler" in C else 0x441060 if h.env.is_game else 0x440384)
        check(r.completed and r.eax == 0, f"loop baseline: eax={r.eax:#x} {r.exc} {r.fault}")
        check(h.r8(CTX + 0x550) == 1, "loop baseline: depth != 1")
        return

    loop_fn = 0x441060 if h.env.is_game else 0x440384

    for pre_d in (0, 1, 62):
        setup_if(pre_d, 1)
        r = h.call(C["if_handler"])
        label = f"if pre={pre_d}"
        check(r.completed and r.eax == 0, f"{label}: eax={r.eax:#x} {r.exc} {r.fault}")
        check(h.r8(CTX + 0xA) == pre_d + 1, f"{label}: depth={h.r8(CTX + 0xA)} expected {pre_d + 1}")
        check(h.r32(CTX + 0x4C + 4 * pre_d) == 5, f"{label}: if_pc={h.r32(CTX + 0x4C + 4 * pre_d):#x} expected 5")
        check(h.r8(CTX + 0xB + pre_d) == 0x21, f"{label}: if_snap={h.r8(CTX + 0xB + pre_d):#x} expected 0x21")
        check(h.r32(CTX + 0x14C + 4 * pre_d) == 0x3333, f"{label}: endif={h.r32(CTX + 0x14C + 4 * pre_d):#x}")
        check(h.r32(CTX + 0x8010) == 0x55555555, f"{label}: pc changed to {h.r32(CTX + 0x8010):#x}")
        if pre_d == 0:
            check(h.r32(CTX + 0x4C + 4) == 0x5A5A5A5A, "if pre=0: slot 1 clobbered")

    setup_if(0, 0)
    r = h.call(C["if_handler"])
    check(r.completed and r.eax == 0, f"if cond0: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.r32(CTX + 0x8010) == 0x2222, f"if cond0: pc={h.r32(CTX + 0x8010):#x} expected else 0x2222")

    setup_if(0, 0, else_pc=0)
    r = h.call(C["if_handler"])
    check(r.completed and r.eax == 0, f"if cond0 no-else: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.r32(CTX + 0x8010) == 0x3333, f"if cond0 no-else: pc={h.r32(CTX + 0x8010):#x} expected endif 0x3333")

    setup_if(63, 1)
    recs, handle = h.args_watch(C["reps"], nargs=5)
    r = h.call(C["if_handler"])
    h.unwatch(handle)
    check(r.completed and r.eax == 0xFFFFFFFF, f"if pre=63: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.r8(CTX + 0xA) == 64, f"if pre=63: depth={h.r8(CTX + 0xA)} expected 64")
    check(h.r32(CTX + 0x4C + 4 * 63) == 5, "if pre=63: slot 63 if_pc not written")
    check(h.r32(CTX + 0x14C + 4 * 63) == 0x3333, "if pre=63: slot 63 endif not written")
    check(h.stop_byte() == 1, "if pre=63: stop != 1")
    check(h.dlg_calls() == 1, f"if pre=63: dlg_calls={h.dlg_calls()} expected 1")
    name78 = h.r32(h.r32(C["cmd_names_g"]) + 0x78)
    check(recs == [(C["reps"][0], 0x18CE0, 1, name78, name78, 0x40)], f"if pre=63: reporter args {recs}")

    for pre_d in (0, 62):
        setup_loop(pre_d, 3)
        eax_recs, handle = h.eax_watch([C["dec"]])
        r = h.call(loop_fn)
        h.unwatch(handle)
        label = f"loop pre={pre_d}"
        check(r.completed and r.eax == 0, f"{label}: eax={r.eax:#x} {r.exc} {r.fault}")
        check(h.r8(CTX + 0x550) == pre_d + 1, f"{label}: depth={h.r8(CTX + 0x550)} expected {pre_d + 1}")
        check(h.r32(CTX + 0x594 + 4 * pre_d) == 10, f"{label}: body={h.r32(CTX + 0x594 + 4 * pre_d):#x} expected 10")
        check(h.r8(CTX + 0x551 + pre_d) == 0x13, f"{label}: if_snap={h.r8(CTX + 0x551 + pre_d):#x} expected 0x13")
        check(h.r32(CTX + 0x694 + 4 * pre_d) == 0x4444, f"{label}: exit={h.r32(CTX + 0x694 + 4 * pre_d):#x}")
        check(h.r64(CTX + 0x798 + 8 * pre_d) == 1, f"{label}: counter={h.r64(CTX + 0x798 + 8 * pre_d):#x} expected 1")
        check(h.r64(CTX + 0x998 + 8 * pre_d) == 3, f"{label}: limit={h.r64(CTX + 0x998 + 8 * pre_d):#x} expected 3")
        check(h.r32(CTX + 0x8010) == 0x55555555, f"{label}: pc changed")
        check(eax_recs == [(C["dec"], 0x29)], f"{label}: decoder eax {eax_recs} expected 0x29")

    setup_loop(0, 0)
    r = h.call(loop_fn)
    check(r.completed and r.eax == 0, f"loop limit0: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.r8(CTX + 0x550) == 1, "loop limit0: depth != 1")
    check(h.r32(CTX + 0x8010) == 0x4444, f"loop limit0: pc={h.r32(CTX + 0x8010):#x} expected exit 0x4444")
    check(h.r64(CTX + 0x798) == 0, "loop limit0: counter not zeroed")
    check(h.r64(CTX + 0x998) == 0, "loop limit0: limit not zeroed")
    check(h.r64(CTX + 0x7A0) == 0x5A5A5A5A5A5A5A5A, "loop limit0: counter slot 1 clobbered")
    check(h.r64(CTX + 0x9A0) == 0x5A5A5A5A5A5A5A5A, "loop limit0: limit slot 1 clobbered")
    check(h.r64(CTX + 0xA28) == 0x5A5A5A5A5A5A5A5A, "loop limit0: limit slot 18 clobbered")
    check(h.r64(CTX + 0xC60) == 0x5A5A5A5A5A5A5A5A, "loop limit0: limit slot 89 clobbered")
    check(h.r8(CTX + 0x797) == 0x5A, "loop limit0: byte 0x797 clobbered")
    check(h.r8(CTX + 0x997) == 0x5A, "loop limit0: byte 0x997 clobbered")

    setup_loop(63, 3)
    recs, handle = h.args_watch(C["reps"], nargs=5)
    r = h.call(loop_fn)
    h.unwatch(handle)
    check(r.completed and r.eax == 0xFFFFFFFF, f"loop pre=63: eax={r.eax:#x} {r.exc} {r.fault}")
    check(h.r8(CTX + 0x550) == 64, f"loop pre=63: depth={h.r8(CTX + 0x550)} expected 64")
    check(h.r32(CTX + 0x594 + 4 * 63) == 10, "loop pre=63: slot 63 body not written")
    check(h.r64(CTX + 0x798 + 8 * 63) == 1, "loop pre=63: slot 63 counter not written")
    check(h.stop_byte() == 1, "loop pre=63: stop != 1")
    check(h.dlg_calls() == 1, f"loop pre=63: dlg_calls={h.dlg_calls()} expected 1")
    nameA4 = h.r32(h.r32(C["cmd_names_g"]) + 0xA4)
    check(recs == [(C["reps"][0], 0x18CE0, 1, nameA4, nameA4, 0x40)], f"loop pre=63: reporter args {recs}")


SUITES = {
    "deser": suite_deser,
    "ser": suite_ser,
    "gosub": suite_gosub,
    "decoder_range": suite_decoder_range,
    "flow_depth": suite_flow_depth,
    "reporter_stores": suite_reporter_stores,
    "tag_arith": suite_tag_arith,
}


def run_suite(h, target, mode="augmented"):
    if mode == "dummy":
        C = h.C
        h.w8(C["stop_g"], 0)
        h.w8(C["modal_guard"], 0)
        h.w(SAFE_STR, b"DUMMY\x00")
        setup_ctx_common(h, CTX)
        h.w32(C["ctx_g"], CTX)
        h.w32(C["pc_g"], 7)
        h.reset_counters()
        r = h.call(C["reps"][0], stack=[0x18A88, 1] + [SAFE_STR] * 12)
        check(r.completed, f"dummy: reporter did not complete: {r.exc} {r.fault}")
        return
    SUITES[target](h, mode)
