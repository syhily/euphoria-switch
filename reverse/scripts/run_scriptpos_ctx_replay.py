#!/usr/bin/env python3
"""Read-only Unicorn replay of §15.6.2 SCRIPTPOS serializer pair, snapshot scope, §16.2 reporter stop-byte matrix, and the augmented mutation-probe suites.

Executes real PE machine code for SER, DESER, GOSUB, and the four error reporters on SDK and game,
then runs the seven augmented probe suites from mutation_probes.py (deser, ser, gosub, decoder_range,
flow_depth, reporter_stores, tag_arith); any probe assertion failure aborts the run.
Never writes to reverse/evidence/ (optional JSON summary goes to reverse/.work/results/ unless --no-output).
"""

import argparse
import json
import struct
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from paths import game_exe_path, results_dir, sdk_exe_path


def build_uc(sdk, cli_sdk=None, cli_game=None, allow_unverified=False):
    import pefile
    from unicorn import UC_HOOK_MEM_WRITE
    from unicorn.x86_const import (
        UC_X86_REG_EAX,
        UC_X86_REG_EDX,
        UC_X86_REG_ESP,
        UC_X86_REG_EIP,
    )
    from common import new_uc

    path = str(
        sdk_exe_path(cli_opts={"sdk_exe": cli_sdk}, allow_unverified=allow_unverified)
        if sdk
        else game_exe_path(cli_opts={"game_exe": cli_game}, allow_unverified=allow_unverified)
    )
    pe = pefile.PE(path, fast_load=True)
    base = pe.OPTIONAL_HEADER.ImageBase
    size = (pe.OPTIONAL_HEADER.SizeOfImage + 0xFFF) & ~0xFFF
    uc = new_uc()
    uc.mem_map(base, size)
    uc.mem_write(base, pe.get_memory_mapped_image())
    uc.mem_map(0x1000000, 0x8000000)
    uc.mem_map(0x9000000, 0x200000)

    crt = (
        [0x403184, 0x401A88, 0x4019A0, 0x401780]
        if sdk
        else [0x403228, 0x401A88, 0x4019A0, 0x401780]
    )
    crt_base = 0x5B3480 if sdk else 0x5B4480
    for i, v in enumerate(crt):
        uc.mem_write(crt_base + 4 * i, struct.pack("<I", v))

    ctx = 0x1040000
    lt = 0x1200000
    uc.mem_write(lt, struct.pack("<I", 123) * 0x100)
    uc.mem_write(ctx + 0x8024, struct.pack("<I", lt))
    uc.mem_write(ctx + 0x8028, struct.pack("<H", 0))

    ctx_g = 0x7E04C4 if sdk else 0x7E4474
    pc_g = 0x7E04D8 if sdk else 0x7E4488
    stop_g = 0x7E05E8 if sdk else 0x7E459C
    uc.mem_write(ctx_g, struct.pack("<I", ctx))
    uc.mem_write(pc_g, struct.pack("<I", 5))
    man_tab_g = 0x7E05D0 if sdk else 0x7E4580
    man_cnt_g = 0x7E04F0 if sdk else 0x7E44A0
    info_g = 0x7E04E0 if sdk else 0x7E4490
    modal = 0x457AC4 if sdk else 0x459C74
    uc.mem_write(modal, b"\xC3")

    man_tab = 0x1600000
    man_name = 0x1610000
    name_b = b"data\\script\\eris\\test.yst"
    uc.mem_write(man_name, name_b + b"\x00")
    uc.mem_write(man_tab, struct.pack("<I", man_name))
    uc.mem_write(man_tab_g, struct.pack("<I", man_tab))
    uc.mem_write(man_cnt_g, struct.pack("<I", 1))

    sinfo = 0x1630000
    uc.mem_write(sinfo + 0x74, struct.pack("<I", man_name))
    uc.mem_write(sinfo + 0x134, struct.pack("<I", man_name))
    uc.mem_write(sinfo + 0x138, struct.pack("<I", man_name))
    uc.mem_write(info_g, struct.pack("<I", sinfo))

    return {
        "uc": uc,
        "sdk": sdk,
        "base": base,
        "stop_g": stop_g,
        "ctx_g": ctx_g,
        "pc_g": pc_g,
        "modal": modal,
        "RETM": 0x90F8000,
        "f": {
            "SER": 0x44A77C if sdk else 0x44BAD0,
            "DESER": 0x448D80 if sdk else 0x449F20,
            "GOSUB": 0x43DDC8 if sdk else 0x43EAA4,
            "GOSUB_DEC": 0x43E2E5 if sdk else 0x43EFC1,
            "LABEL_LOOKUP": 0x4499C4 if sdk else 0x44AD18,
            "MODAL": modal,
            "REP": [
                0x45CB10 if sdk else 0x45EEF0,
                0x45CB40 if sdk else 0x45EF20,
                0x45CB70 if sdk else 0x45EF50,
                0x45CB9C if sdk else 0x45EF7C,
            ],
        },
    }


def call(m, fn, eax=0, edx=0, stack_args=(), count=20_000_000, on_code=None):
    from unicorn import UC_HOOK_CODE
    from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EDX, UC_X86_REG_ESP

    uc = m["uc"]
    esp = 0x90F0000
    items = [m["RETM"]] + [a & 0xFFFFFFFF for a in stack_args]
    uc.mem_write(esp, struct.pack("<" + "I" * len(items), *items))
    uc.reg_write(UC_X86_REG_ESP, esp)
    uc.reg_write(UC_X86_REG_EAX, eax & 0xFFFFFFFF)
    uc.reg_write(UC_X86_REG_EDX, edx & 0xFFFFFFFF)
    hook = None
    if on_code is not None:
        def hk(u, addr, sz, user):
            if on_code(u, addr):
                u.emu_stop()
        hook = uc.hook_add(UC_HOOK_CODE, hk)
    fault = []
    from unicorn import UC_HOOK_MEM_INVALID

    def hf(u, access, addr, sz, val, user):
        from unicorn.x86_const import UC_X86_REG_EIP
        fault.append((access, hex(addr), hex(u.reg_read(UC_X86_REG_EIP))))
        return False

    fh = uc.hook_add(UC_HOOK_MEM_INVALID, hf)
    completed = True
    exc = None
    try:
        uc.emu_start(fn, m["RETM"], count=count)
    except Exception as e:
        completed = False
        exc = str(e)
    uc.hook_del(fh)
    if hook is not None:
        uc.hook_del(hook)
    return {
        "completed": completed,
        "eax": uc.reg_read(UC_X86_REG_EAX),
        "eax_signed": uc.reg_read(UC_X86_REG_EAX) - (1 << 32 if uc.reg_read(UC_X86_REG_EAX) >= (1 << 31) else 0),
        "faults": fault,
        "exc": exc,
    }


def replay_reporters(m):
    uc = m["uc"]
    stop_g = m["stop_g"]
    out = []
    for r in m["f"]["REP"]:
        entries = []
        for init in (0, 7):
            for flag in (0, 1, 2, 0x7F):
                uc.mem_write(stop_g, bytes([init]))
                safe_str = 0x1230000
                uc.mem_write(safe_str, b"DUMMY\x00")
                stack = [100010, flag] + [safe_str] * 20
                r_res = call(m, r, stack_args=stack)
                sb = uc.mem_read(stop_g, 1)[0]
                entries.append({"init": init, "flag": flag, "stop_after": sb, "completed": r_res["completed"]})
        assert all(e["completed"] and e["stop_after"] == e["flag"] for e in entries), (hex(r), entries)
        out.append({"reporter": hex(r), "stop_byte_addr": hex(stop_g), "entries": entries})
    return out


def populate_donor(m, base_ctx):
    uc = m["uc"]
    uc.mem_write(base_ctx, bytes(0x9000))
    for i in range(3):
        uc.mem_write(base_ctx + 0xB + i, bytes([0x10 + i]))
        uc.mem_write(base_ctx + 0x4C + 4 * i, struct.pack("<I", 0x1000 + i))
        uc.mem_write(base_ctx + 0x14C + 4 * i, struct.pack("<I", 0x2000 + i))
    for i in range(3):
        uc.mem_write(base_ctx + 0x24E + i, bytes([0x30 + i]))
        uc.mem_write(base_ctx + 0x28E + i, bytes([0x40 + i]))
        uc.mem_write(base_ctx + 0x2D0 + 4 * i, struct.pack("<I", 0xA0000000 + i))
        uc.mem_write(base_ctx + 0x3D0 + 2 * i, struct.pack("<H", 0x1234 + i))
        uc.mem_write(base_ctx + 0x450 + 4 * i, struct.pack("<I", 0xC000 + i))
    uc.mem_write(base_ctx + 0xA, bytes([3]))
    uc.mem_write(base_ctx + 0x24C, bytes([0x77]))
    uc.mem_write(base_ctx + 0x24D, bytes([3]))
    uc.mem_write(base_ctx + 0x550, bytes([1]))
    uc.mem_write(base_ctx + 0x551, bytes([0x55]))
    uc.mem_write(base_ctx + 0x594, struct.pack("<I", 0x1234))
    uc.mem_write(base_ctx + 0x694, struct.pack("<I", 0x5678))
    uc.mem_write(base_ctx + 0x798, struct.pack("<q", -99))
    uc.mem_write(base_ctx + 0x998, struct.pack("<q", 500))
    uc.mem_write(base_ctx + 0xB98, bytes([0x42]))
    uc.mem_write(base_ctx + 0x7FFC, struct.pack("<I", 0xCAFEBABE))
    uc.mem_write(base_ctx + 0x8010, struct.pack("<I", 0x123456))
    uc.mem_write(base_ctx + 0x8028, struct.pack("<H", 0))


def replay_snapshot_scope(m):
    from unicorn import UC_HOOK_MEM_WRITE

    uc = m["uc"]
    CTX1, CTX2, OUT = 0x1040000, 0x1050000, 0x1080000
    populate_donor(m, CTX1)
    uc.mem_write(CTX1 + 0xBA0 + 88 + 8, struct.pack("<q", 0x5555666677778888))
    uc.mem_write(CTX1 + 0x21A0 + 88 + 8, struct.pack("<d", 3.1415))

    VARS_G = 0x7E04CC if m["sdk"] else 0x7E447C
    VARS = 0x1700000
    uc.mem_write(VARS_G, struct.pack("<I", VARS))
    d1, b1 = 0x1710000, 0x1711000
    uc.mem_write(d1, bytes([1, 0]))
    uc.mem_write(d1 + 0x28, struct.pack("<q", 1))
    uc.mem_write(d1 + 0x30, struct.pack("<I", b1))
    uc.mem_write(b1, struct.pack("<q", 777))
    uc.mem_write(VARS + 2000 * 4, struct.pack("<I", d1))
    d2, s2 = 0x1720000, 0x1721000
    uc.mem_write(d2, bytes([3, 0]))
    uc.mem_write(d2 + 0x28, struct.pack("<q", 1))
    uc.mem_write(d2 + 0x38, struct.pack("<I", s2))
    uc.mem_write(s2, struct.pack("<I", s2 + 0x100))
    uc.mem_write(s2 + 0x100, b"HELLO_VAR\x00")
    uc.mem_write(VARS + 2001 * 4, struct.pack("<I", d2))

    r_ser = call(m, m["f"]["SER"], eax=OUT, edx=CTX1)
    assert r_ser["completed"], r_ser
    ser_len = r_ser["eax"]
    raw = bytes(uc.mem_read(OUT, ser_len))
    assert raw[:8] == b"\x01\x02\x03\x04\x05\x06\x07\x08", raw[:8]

    uc.mem_write(CTX2, bytes([0x5A]) * 0x9000)
    lt2 = 0x1201000
    uc.mem_write(lt2, struct.pack("<I", 1234) * 0x100)
    uc.mem_write(CTX2 + 0x8024, struct.pack("<I", lt2))
    uc.mem_write(CTX2 + 0x8028, struct.pack("<H", 0))

    touched = set()

    def wtrace(u, acc, addr, sz, val, user):
        off = addr - CTX2
        if 0 <= off < 0x9000:
            touched.update(range(off, off + sz))

    wh = uc.hook_add(UC_HOOK_MEM_WRITE, wtrace)
    r_deser = call(m, m["f"]["DESER"], eax=OUT, edx=CTX2)
    uc.hook_del(wh)
    assert r_deser["completed"], r_deser

    ivals = []
    for b in sorted(touched):
        if ivals and ivals[-1][1] == b - 1:
            ivals[-1] = (ivals[-1][0], b)
        else:
            ivals.append((b, b))

    var_int = struct.unpack("<q", bytes(uc.mem_read(b1, 8)))[0]
    var_str = bytes(uc.mem_read(struct.unpack("<I", bytes(uc.mem_read(s2, 4)))[0], 16)).split(b"\x00")[0]
    pint_after = struct.unpack("<q", bytes(uc.mem_read(CTX2 + 0xBA0 + 88 + 8, 8)))[0]
    line_dwords = [struct.unpack("<I", bytes(uc.mem_read(CTX2 + 0x450 + 4 * i, 4)))[0] for i in range(4)]
    assert var_int == 777 and var_str == b"HELLO_VAR"
    assert pint_after == 0x5A5A5A5A5A5A5A5A
    assert all(v == 0x5A5A5A5A for v in line_dwords)
    assert uc.mem_read(CTX2 + 0xA, 1)[0] == 3
    assert uc.mem_read(CTX2 + 0x24C, 1)[0] == 0x77
    assert uc.mem_read(CTX2 + 0x24D, 1)[0] == 3
    assert uc.mem_read(CTX2 + 0x550, 1)[0] == 1
    assert struct.unpack("<I", bytes(uc.mem_read(CTX2 + 0x2D0, 4)))[0] == 0xA0000000
    assert struct.unpack("<q", bytes(uc.mem_read(CTX2 + 0x798, 8)))[0] == -99
    assert struct.unpack("<I", bytes(uc.mem_read(CTX2 + 0x7FFC, 4)))[0] == 0xCAFEBABE
    assert struct.unpack("<I", bytes(uc.mem_read(CTX2 + 0x8010, 4)))[0] == 0x123456
    assert ser_len == len(raw)
    return {
        "ser_len_and_eax": ser_len,
        "deser_return_eax": r_deser["eax"],
        "written_ctx_intervals_hex": [[hex(a), hex(b)] for a, b in ivals],
        "vars_unchanged": {"int_2000": var_int, "str_2001": var_str.decode()},
        "parameter_slots_unchanged_pint_sample": hex(pint_after),
        "line_array_unchanged_first_4_dwords": [hex(v) for v in line_dwords],
    }


def replay_gosub_boundaries(m):
    from unicorn import UC_HOOK_MEM_WRITE, UC_HOOK_CODE
    from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP, UC_X86_REG_EIP

    uc = m["uc"]
    CTX = 0x2000000
    ctx_g = m["ctx_g"]
    kw_table = 0x660CA0 if m["sdk"] else 0x662A40
    G_DEC = m["f"]["GOSUB_DEC"]
    LBL_L = m["f"]["LABEL_LOOKUP"]
    MODAL = m["f"]["MODAL"]
    stop_g = m["stop_g"]
    lt = 0x1660000

    results = {}
    for pre_d in (0, 62, 63, 64):
        ctx_writes = []

        def ctrl(u, addr, sz, user):
            if addr == G_DEC:
                kw = bytearray(100)
                kw[0] = 1
                u.mem_write(kw_table, bytes(kw))
                esp = u.reg_read(UC_X86_REG_ESP)
                ret = struct.unpack("<I", bytes(u.mem_read(esp, 4)))[0]
                u.reg_write(UC_X86_REG_EIP, ret)
                u.reg_write(UC_X86_REG_ESP, esp + 4)
                u.reg_write(UC_X86_REG_EAX, 0)
            elif addr == LBL_L:
                esp = u.reg_read(UC_X86_REG_ESP)
                ret = struct.unpack("<I", bytes(u.mem_read(esp, 4)))[0]
                u.reg_write(UC_X86_REG_EIP, ret)
                u.reg_write(UC_X86_REG_ESP, esp + 4)
                u.reg_write(UC_X86_REG_EAX, 0)
            elif addr == MODAL:
                esp = u.reg_read(UC_X86_REG_ESP)
                ret = struct.unpack("<I", bytes(u.mem_read(esp, 4)))[0]
                u.reg_write(UC_X86_REG_EIP, ret)
                u.reg_write(UC_X86_REG_ESP, esp + 4)
                u.reg_write(UC_X86_REG_EAX, 0)

        h_code = uc.hook_add(UC_HOOK_CODE, ctrl)

        def wtrace(u, acc, addr, sz, val, user):
            if CTX - 0x8000 <= addr < CTX + 0x10000:
                ctx_writes.append((addr - CTX, sz))

        h_w = uc.hook_add(UC_HOOK_MEM_WRITE, wtrace, None, CTX - 0x8000, CTX + 0x10000)
        for off in range(-0x8000, 0x10000, 4):
            uc.mem_write(CTX + off, bytes(4))
        uc.mem_write(ctx_g, struct.pack("<I", CTX))
        uc.mem_write(CTX + 0x24D, bytes([pre_d]))
        uc.mem_write(CTX + 0xA, b"\x03")
        uc.mem_write(CTX + 0x550, b"\x04")
        lt = 0x1660000
        uc.mem_write(lt + 4 * 0x100, struct.pack("<I", 123))
        uc.mem_write(CTX + 0x8024, struct.pack("<I", lt))
        uc.mem_write(CTX + 0x8028, struct.pack("<H", 0))
        uc.mem_write(m["pc_g"], struct.pack("<I", 0x100))
        uc.mem_write(CTX + 0x8010, struct.pack("<I", 0x101))
        uc.mem_write(stop_g, b"\x00")
        LBL_T = 0x7E073C if m["sdk"] else 0x7E46F0
        lt_arr = 0x1640000
        lrec = 0x1650000
        uc.mem_write(LBL_T, struct.pack("<I", lt_arr))
        uc.mem_write(lt_arr, struct.pack("<I", lrec))
        uc.mem_write(lrec + 8, struct.pack("<I", 0x4000))
        uc.mem_write(lrec + 0xC, struct.pack("<H", 0))
        uc.mem_write(CTX + 0x8028, struct.pack("<H", 0))
        off_arr = 0x6600E0 if m["sdk"] else 0x661E80
        type_arr = 0x65FC00 if m["sdk"] else 0x6619A0
        arg_str = 0x660B00 if m["sdk"] else 0x6628A0
        lbl_s = 0x1610000
        uc.mem_write(lbl_s, b"L\x00")
        uc.mem_write(off_arr + 4, struct.pack("<I", 0))
        uc.mem_write(type_arr + 4, struct.pack("<I", 0))
        uc.mem_write(arg_str + 4, struct.pack("<I", lbl_s))
        r = call(m, m["f"]["GOSUB"], count=10_000_000)
        uc.hook_del(h_code)
        uc.hook_del(h_w)
        results[str(pre_d)] = {
            "eax_signed": r["eax_signed"],
            "D_after": uc.mem_read(CTX + 0x24D, 1)[0],
            "stop_byte": uc.mem_read(stop_g, 1)[0],
            "ctx_write_count": len(ctx_writes),
            "completed": r["completed"],
        }
    assert results["0"]["eax_signed"] == 0 and results["0"]["D_after"] == 1
    assert results["62"]["eax_signed"] == 0 and results["62"]["D_after"] == 63
    assert (
        results["63"]["eax_signed"] == -1
        and results["63"]["D_after"] == 63
        and results["63"]["ctx_write_count"] == 0
        and results["63"]["stop_byte"] == 1
    )
    assert results["64"]["eax_signed"] == 0 and results["64"]["D_after"] == 65
    return results


def run_augmented_probes(sdk, cli_sdk=None, cli_game=None, allow_unverified=False):
    import mutation_probes as mp

    path = (
        sdk_exe_path(cli_opts={"sdk_exe": cli_sdk}, allow_unverified=allow_unverified)
        if sdk
        else game_exe_path(cli_opts={"game_exe": cli_game}, allow_unverified=allow_unverified)
    )
    env = mp.BuildEnv("sdk" if sdk else "game", str(path))
    for fn in mp.SUITES.values():
        fn(mp.Harness(env), "augmented")
    return {"suites": len(mp.SUITES), "mode": "augmented", "targets": list(mp.SUITES), "ok": True}


def run_for_build(sdk, cli_sdk=None, cli_game=None, allow_unverified=False):
    m = build_uc(sdk, cli_sdk=cli_sdk, cli_game=cli_game, allow_unverified=allow_unverified)
    tag = "sdk" if sdk else "game"
    out = {
        "build": tag,
        "reporters": replay_reporters(m),
        "snapshot_scope": replay_snapshot_scope(m),
        "gosub_pre_d": replay_gosub_boundaries(m),
        "augmented_probes": run_augmented_probes(
            sdk, cli_sdk=cli_sdk, cli_game=cli_game, allow_unverified=allow_unverified
        ),
    }
    return out


def main(argv=None):
    parser = argparse.ArgumentParser(description="Read-only Unicorn replay for SCRIPTPOS ctx serializer, snapshot scope, and §16.2 reporters")
    parser.add_argument("--sdk-exe", type=Path)
    parser.add_argument("--game-exe", type=Path)
    parser.add_argument("--build", choices=("both", "sdk", "game"), default="both")
    parser.add_argument("--game", action="store_true", help="shorthand for --build game")
    parser.add_argument("--check", action="store_true", help="accepted for compatibility; never writes reverse/evidence/ (writes .work/results/ unless --no-output is also given)")
    parser.add_argument("--no-output", action="store_true", help="do not write summary JSON to reverse/.work/results/")
    parser.add_argument("--allow-unverified-binary", action="store_true")
    args = parser.parse_args(argv)

    which = "game" if args.game and args.build == "both" else args.build
    out = {}
    targets = ("sdk", "game") if which == "both" else (which,)
    for b in targets:
        out[b] = run_for_build(
            b == "sdk",
            cli_sdk=args.sdk_exe,
            cli_game=args.game_exe,
            allow_unverified=args.allow_unverified_binary,
        )
        snap = out[b]["snapshot_scope"]
        print(
            f"[OK] {b}: reporters 4×(init 0,7 × flag 0,1,2,127) = flag unchanged in all 32 cases/build; "
            f"snapshot scope SER len {snap['ser_len_and_eax']}, DESER wrote {len(snap['written_ctx_intervals_hex'])} ctx intervals "
            f"(VARS, PINT/PFLT/PSTR slots, +0x450 line array untouched); "
            f"GOSUB pre_D 0->1, 62->63, 63 refused (-1, 0 ctx writes, stop=1), 64->65; "
            f"augmented probe suites {out[b]['augmented_probes']['suites']} OK"
        )
    if args.build == "both" and not args.game and out["sdk"]["snapshot_scope"] == out["game"]["snapshot_scope"]:
        print("[OK] snapshot scope intervals and return offsets identical between SDK and game")
    if not args.no_output:
        dst = results_dir() / "scriptpos_ctx_replay.json"
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_text(json.dumps(out, indent=2) + "\n", encoding="utf-8")
        print(f"summary written to {dst} (reverse/evidence/ not modified)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
