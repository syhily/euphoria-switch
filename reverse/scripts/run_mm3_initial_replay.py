#!/usr/bin/env python3
"""Read-only Unicorn replay for §8.4's initial `mm1` dependency in the TA != 256 MMX blend kernel.

Runs real kernel machine code (SDK `0x402f40` / game `0x402fe4`) on both builds with physical `mm1`
preset to controlled 64-bit values, verifies `mm1` is unmodified at the first `punpcklbw mm1, mm3`
(SDK `0x402fec` / game twin from capstone), and checks exact 32-byte outputs for deterministic probes.
Never writes to reverse/evidence/.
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


def run_kernel_with_mm1(uc, kfn, punpck_addr, dst_bytes, src_bytes, mask_bytes, T, ta, mm1_init):
    from unicorn import UC_HOOK_CODE
    from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_ST1

    DST, SRC, MASK = 0x1200000, 0x1210000, 0x1220000
    retm = 0x90F8000
    n = len(dst_bytes)
    uc.mem_write(DST, dst_bytes)
    uc.mem_write(SRC, src_bytes)
    uc.mem_write(MASK, mask_bytes)
    uc.reg_write(UC_X86_REG_ST1, mm1_init & 0xFFFFFFFFFFFFFFFF)

    seen_mm1 = []

    def hk(u, addr, sz, user):
        if addr == punpck_addr and len(seen_mm1) < 1:
            seen_mm1.append(u.reg_read(UC_X86_REG_ST1))

    h = uc.hook_add(UC_HOOK_CODE, hk)
    esp = 0x90F0000
    uc.mem_write(esp, struct.pack("<7I", retm, DST, SRC, MASK, T, ta, n))
    uc.reg_write(UC_X86_REG_ESP, esp)
    uc.emu_start(kfn, retm, count=200000)
    uc.hook_del(h)
    assert seen_mm1 and seen_mm1[0] == mm1_init, f"mm1 changed before first punpcklbw: {seen_mm1} vs {mm1_init:#x}"
    return bytes(uc.mem_read(DST, n))


def replay_for_build(sdk, cli_sdk=None, cli_game=None, allow_unverified=False):
    import pefile
    import capstone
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

    crt = [0x403184, 0x401A88, 0x4019A0, 0x401780] if sdk else [0x403228, 0x401A88, 0x4019A0, 0x401780]
    slot0 = 0x5B3480 if sdk else 0x5B4480
    for i, v in enumerate(crt):
        uc.mem_write(slot0 + 4 * i, struct.pack("<I", v))

    kfn = 0x402F40 if sdk else 0x402FE4
    tsec = next(s for s in pe.sections if s.Name.startswith(b".text"))
    tv = base + tsec.VirtualAddress
    td = tsec.get_data()
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    punpck_addr = next(
        ins.address
        for ins in md.disasm(td[kfn - tv : kfn + 0x100 - tv], kfn)
        if ins.mnemonic == "punpcklbw" and ins.op_str == "mm1, mm3"
    )

    dst32 = bytes(range(16, 48))
    src32 = bytes(range(100, 132))
    mask32 = bytes(range(10, 42))

    probes = {}
    for ta in (0, 65, 128, 255):
        per = {}
        for label, m1 in (("zero", 0), ("all_ones", 0xFFFFFFFFFFFFFFFF), ("seq", 0x0102030405060708)):
            out = run_kernel_with_mm1(uc, kfn, punpck_addr, dst32, src32, mask32, 128, ta, m1)
            per[label] = out.hex()
        probes[str(ta)] = per

    expected_ta0_zero = "3a3b3c3d3e3f404142444446464748494a4c4c4e4e4f5051525454565658585a"
    expected_ta0_ones = "3a3c3c3e3e3f404142444446464748494a4c4c4e4e4f5051525454565658585a"
    assert probes["0"]["zero"] == expected_ta0_zero, probes["0"]["zero"]
    assert probes["0"]["all_ones"] == expected_ta0_ones, probes["0"]["all_ones"]
    for ta in ("65", "128", "255"):
        assert probes[ta]["zero"] == probes[ta]["all_ones"] == probes[ta]["seq"], (ta, probes[ta])

    mm1_init = 0x1122334455667788
    src_dword = 0xA1B2C3D4
    SRC = 0x1210000
    uc.mem_write(SRC, struct.pack("<I", src_dword))
    scratch = 0x1400000
    punpck_bytes = td[punpck_addr - tv : punpck_addr - tv + 3]
    uc.mem_write(scratch, punpck_bytes + b'\x90' * 64)
    from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_ST0, UC_X86_REG_ST1

    uc.reg_write(UC_X86_REG_ESP, 0x90F0000)
    uc.reg_write(UC_X86_REG_ST1, mm1_init)
    uc.reg_write(UC_X86_REG_ST0 + 3, src_dword)
    uc.emu_start(scratch, scratch + len(punpck_bytes), count=10)
    interleaved = uc.reg_read(UC_X86_REG_ST1)
    assert interleaved == 0xA155B266C377D488, f"unexpected punpcklbw result {interleaved:#x}"

    return {
        "kernel": hex(kfn),
        "punpcklbw_mm1_mm3": hex(punpck_addr),
        "mm1_passthrough_to_first_punpcklbw": True,
        "punpcklbw_interleave_example": hex(interleaved),
        "probes": probes,
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description="Read-only replay of initial mm1 dependence in §8.4 TA MMX kernel")
    parser.add_argument("--sdk-exe", type=Path)
    parser.add_argument("--game-exe", type=Path)
    parser.add_argument("--build", choices=("both", "sdk", "game"), default="both")
    parser.add_argument("--game", action="store_true")
    parser.add_argument("--check", action="store_true", help="accepted for compatibility; never writes reverse/evidence/ (writes .work/results/ unless --no-output is also given)")
    parser.add_argument("--no-output", action="store_true")
    parser.add_argument("--allow-unverified-binary", action="store_true")
    args = parser.parse_args(argv)

    which = "game" if (args.game and args.build == "both") else args.build
    targets = ("sdk", "game") if which == "both" else (which,)
    out = {}
    for b in targets:
        out[b] = replay_for_build(
            b == "sdk",
            cli_sdk=args.sdk_exe,
            cli_game=args.game_exe,
            allow_unverified=args.allow_unverified_binary,
        )
        print(
            f"[OK] {b}: kernel {out[b]['kernel']} preserves initial mm1 to first punpcklbw at "
            f"{out[b]['punpcklbw_mm1_mm3']}; TA=0 mm1=0 vs mm1=ones differs at byte offsets 1,3 "
            f"(exact 32-byte hex verified); TA in {{65,128,255}} identical across mm1 choices for probe inputs"
        )
    if "sdk" in out and "game" in out:
        assert out["sdk"]["probes"] == out["game"]["probes"], "SDK and game mm1 probe outputs differ"
        print("[OK] SDK and game mm1 probe outputs are byte-identical")
    if not args.no_output:
        dst = results_dir() / "mm3_initial_replay.json"
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_text(json.dumps(out, indent=2) + "\n", encoding="utf-8")
        print(f"summary written to {dst}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
