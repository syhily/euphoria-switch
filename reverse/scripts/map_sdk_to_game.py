#!/usr/bin/env python3
"""Map SDK function addresses to the game build (euphoriaHD.exe) by masked byte matching.

For every SDK address the Unicorn harnesses rely on, the function body (up to the `int3`
padding or the next known function) is turned into a regular expression in which every
relocated byte is a wildcard: `call/jcc rel32` displacements and absolute `imm32`/`disp32`
operands. The game `.text` is searched for a unique match; the match is then verified by
disassembling both copies and comparing the normalized instruction sequences. For every
absolute operand the game counterpart is recorded as well, which is how the harness data
addresses (engine globals) are derived instead of being guessed.

Output: reverse/evidence/sdk_game_map.json {sdk: {"game": 0x.., "len": n, "operands": {sdk_abs: game_abs}}}
"""

import json
import re
import struct

import pefile
from capstone import CS_ARCH_X86, CS_MODE_32, CS_OPT_SYNTAX_INTEL, Cs
from capstone.x86 import X86_OP_IMM, X86_OP_MEM

from common import EVIDENCE_ROOT, REVERSE_ROOT, SDK_EXE

from paths import game_exe_path as _game_exe_path
GAME_EXE = _game_exe_path(verify=False)

SDK_FUNCTIONS = [
    0x401780,
    0x4019A0,
    0x401A88,
    0x403184,
    0x403254,
    0x408320,
    0x41D890,
    0x41D8C0,
    0x41D940,
    0x422B61,
    0x426FD4,
    0x429F19,
    0x42BA64,
    0x430838,
    0x435AC4,
    0x43605C,
    0x437019,
    0x453650,
    0x458CD5,
    0x45F17C,
    0x45F3DF,
    0x40CCBC,
    0x42306C,
    0x4374F8,
    0x426C70,
    0x40FC74,
    0x41004C,
    0x410C34,
    0x40CA40,
    0x41D5EC,
    0x41D2F8,
    0x41CFFC,
    0x41CF04,
    0x41CDC4,
    0x41CCCC,
    0x41CB9C,
    0x41CB08,
    0x436228,
    0x434A64,
    0x4025E4,
    0x402514,
    0x402444,
    0x402340,
    0x45CB10,
    0x402F40,
    0x4148F8,
    0x402A48,
    0x40D040,
    0x457C44,
    0x429ECC,
    0x42041C,
    0x437600,
    0x435AC4,
    0x43605C,
    0x437019,
    0x421911,
    0x408320,
    0x426B68,
    0x426C74,
    0x453650,
    0x449F14,
    0x437374,
    0x44D3C8,
    0x4599F8,
    0x445B34,
    0x45C7D4,
    0x41208C,
    0x408618,
    0x412644,
    0x412748,
    0x40F424,
    0x412858,
    0x412864,
    0x403F2C,
    0x466072,
    0x4632F2,
    0x4616D5,
    0x4603D0,
    0x44E4F0,
    0x458458,
    0x458500,
    0x44D3C8,
    0x44C094,
    0x44D9E0,
    0x43DBA0,
    0x43EA14,
    0x443374,
    0x44449C,
    0x449F8C,
    0x451414,
    0x438B9C,
    0x41C418,
    0x43BA95,
    0x45646C,
    0x44FBAC,
    0x44FC24,
    0x44FFCD,
    0x453578,
    0x450040,
    0x482864,
    0x41360C,
    0x44F3E8,
    0x44F7A4,
    0x450B54,
    0x450CA0,
    0x450CC8,
    0x44FDB0,
    0x4587BD,
    0x45858E,
    0x458989,
    0x412A6C,
    0x412DD0,
    0x42BC48,
    0x410C34,
    0x41004C,
    0x41CFFC,
    0x42B528,
    0x42BA64,
    0x42EF58,
    0x42BDD8,
    0x42FC00,
    0x42FCE8,
    0x4325F4,
    0x437D30,
    0x426AF0,
    0x433699,
    0x4363F4,
    0x436860,
    0x436758,
    0x457BAC,
    0x4486AD,
    0x4495BD,
    0x4499C4,
    0x4517DC,
    0x4517F4,
    0x4517C4,
    0x4517AE,
    0x43D4C8,
    0x405D88,
    0x4078F0,
    0x404AFC,
    0x43D819,
    0x4036BC,
    0x4036E4,
    0x403694,
    0x45CF78,
    0x4134C0,
    0x414614,
    0x4146FC,
    0x418A18,
    0x41A118,
    0x41A698,
    0x41ABBE,
    0x41AEC0,
    0x41B090,
    0x41B170,
    0x41BCD0,
    0x41BF1C,
    0x41C588,
    0x41C984,
    0x41FF31,
    0x423C28,
    0x426FD4,
    0x429910,
    0x429ABF,
    0x437D30,
    0x438916,
    0x438F1A,
    0x4392F8,
    0x439378,
    0x43C6C0,
    0x43C830,
    0x43D0EF,
    0x43E2E5,
    0x43ED84,
    0x4400B1,
    0x4400FD,
    0x440714,
    0x443B7C,
    0x4440D4,
    0x444294,
    0x444400,
    0x44515A,
    0x44E0AA,
    0x44E4F0,
    0x44F3E8,
    0x44F7A4,
    0x4500B0,
    0x450379,
    0x450B54,
    0x450CA0,
    0x450CC8,
    0x4513F0,
    0x453415,
    0x4544AC,
    0x454F5C,
    0x455404,
    0x455BB0,
    0x456834,
    0x457580,
    0x457B34,
    0x45B9DC,
    0x45BA8C,
    0x45BAB4,
    0x45BB8C,
    0x45CDFC,
]


class Image:
    def __init__(self, path):
        self.pe = pefile.PE(str(path), fast_load=True)
        self.base = self.pe.OPTIONAL_HEADER.ImageBase
        self.img = self.pe.get_memory_mapped_image()
        text = next(s for s in self.pe.sections if s.Name.startswith(b".text"))
        self.text_va = self.base + text.VirtualAddress
        self.text = self.img[
            text.VirtualAddress : text.VirtualAddress + text.SizeOfRawData
        ]

    def bytes(self, va, n):
        return self.img[va - self.base : va - self.base + n]


_CALL_TARGETS = {}


def call_targets(img):
    """Every rel32 call target of the image (the compiler's function starts)."""
    key = id(img)
    if key not in _CALL_TARGETS:
        md = Cs(CS_ARCH_X86, CS_MODE_32)
        md.detail = True
        starts = set()
        for ins in md.disasm(img.text, img.text_va):
            if (
                ins.mnemonic == "call"
                and ins.operands
                and ins.operands[0].type == X86_OP_IMM
            ):
                starts.add(ins.operands[0].imm)
        _CALL_TARGETS[key] = starts
    return _CALL_TARGETS[key]


def function_bytes(img, va, limit=0x4000):
    """Bytes of the function at `va`.

    The function ends after a `ret` or an unconditional `jmp` whose following bytes are
    alignment padding (`cc` / `90` / `00`) reaching a 16-byte boundary or at least 16 bytes.
    Boundaries are found on instruction boundaries (linear disassembly): a raw byte scan for
    `c3` also hits displacement bytes such as the `c3 00 00 00` of a `je`, which used to cut the
    mask kernel `0x402f40` after 70 bytes."""
    data = img.img
    off = va - img.base
    md = Cs(CS_ARCH_X86, CS_MODE_32)
    md.detail = True
    starts = set(call_targets(img))
    for ins in md.disasm(data[off : off + limit], va):
        if not (ins.mnemonic.startswith("ret") or ins.mnemonic == "jmp"):
            continue
        j = ins.address + ins.size - img.base
        if img.base + j in starts:
            return data[off:j]
        k = j
        while k < len(data) and data[k] in (0xCC, 0x90, 0x00):
            k += 1
        if k > j and ((img.base + k) % 16 == 0 or k - j >= 16 or k >= len(data)):
            return data[off:j]
    return data[off : off + limit]


def is_branch(ins):
    """A control transfer whose target is relocated between the builds (`ins.group` is a bool in
    Capstone's x86 detail, so a group membership test never identified calls)."""
    return ins.mnemonic in ("call", "jmp") or ins.mnemonic.startswith("j")


def masked_pattern(code):
    """Regex over `code` with relocation targets wildcarded."""
    md = Cs(CS_ARCH_X86, CS_MODE_32)
    md.detail = True
    out = bytearray()
    i = 0
    for ins in md.disasm(code, 0):
        size = ins.size
        mask = [True] * size
        if is_branch(ins):
            op = ins.operands[0]
            if op.type == X86_OP_IMM and ins.bytes[0] not in (0xEB,):
                rel = 1 if size <= 2 else 4
                for k in range(size - rel, size):
                    mask[k] = False
        for op in ins.operands:
            if op.type == X86_OP_IMM and not is_branch(ins):
                if ins.mnemonic in (
                    "push",
                    "mov",
                    "cmp",
                    "add",
                    "sub",
                    "and",
                    "or",
                    "xor",
                    "test",
                    "imul",
                    "lea",
                    "shl",
                    "shr",
                    "sar",
                ):
                    imm = op.imm & 0xFFFFFFFF
                    if 0x400000 <= imm < 0x800000:
                        for k in range(size - 4, size):
                            mask[k] = False
            if (
                op.type == X86_OP_MEM
                and op.mem.disp
                and 0x400000 <= (op.mem.disp & 0xFFFFFFFF) < 0x800000
                and not op.mem.base
            ):
                for k in range(size - 4, size):
                    mask[k] = False
        out += b"".join(
            re.escape(bytes([b])) if m else b"." for b, m in zip(ins.bytes, mask)
        )
        i += size
    if i < len(code):
        out += re.escape(code[i:])
    return re.compile(bytes(out), re.DOTALL), i


def normalized(img, va, n):
    md = Cs(CS_ARCH_X86, CS_MODE_32)
    md.syntax = CS_OPT_SYNTAX_INTEL
    md.detail = True
    out = []
    for ins in md.disasm(img.bytes(va, n), va):
        ops = []
        for op in ins.operands:
            if op.type == X86_OP_IMM:
                ops.append(
                    ("imm", op.imm & 0xFFFFFFFF)
                    if 0x400000 <= (op.imm & 0xFFFFFFFF) < 0x800000
                    and not is_branch(ins)
                    else ("imm", None)
                )
            elif op.type == X86_OP_MEM:
                ops.append(
                    (
                        "mem",
                        op.mem.base,
                        op.mem.index,
                        op.mem.scale,
                        (
                            (op.mem.disp & 0xFFFFFFFF)
                            if op.mem.disp and not op.mem.base
                            else None
                        ),
                    )
                )
            else:
                ops.append(("reg", op.reg))
        out.append((ins.mnemonic, ops))
    return out


def absolute_operands(va, code):
    """Absolute operand values by instruction index (for the data-address map). Direct call
    targets count as operands too, as in the normalized matcher's shape."""
    md = Cs(CS_ARCH_X86, CS_MODE_32)
    md.detail = True
    result = {}
    for index, ins in enumerate(md.disasm(code, va)):
        for op in ins.operands:
            if (
                op.type == X86_OP_MEM
                and op.mem.disp
                and not op.mem.base
                and 0x400000 <= (op.mem.disp & 0xFFFFFFFF) < 0x800000
            ):
                result.setdefault(index, []).append(op.mem.disp & 0xFFFFFFFF)
            if (
                op.type == X86_OP_IMM
                and 0x400000 <= (op.imm & 0xFFFFFFFF) < 0x800000
                and not ins.mnemonic.startswith("j")
            ):
                result.setdefault(index, []).append(op.imm & 0xFFFFFFFF)
    return result


def main():
    sdk = Image(SDK_EXE)
    game = Image(GAME_EXE)
    out = {}
    for va in sorted(SDK_FUNCTIONS):
        code = function_bytes(sdk, va)
        pattern, covered = masked_pattern(code)
        hits = [m.start() for m in pattern.finditer(game.text)]
        limit = None
        if len(hits) != 1:
            short = code[:48]
            pattern, _ = masked_pattern(short)
            hits = [m.start() for m in pattern.finditer(game.text)]
            if len(hits) != 1:
                print(f"{va:#x}: no unique match ({len(hits)})")
                out[f"{va:#x}"] = {"game": None, "matches": len(hits)}
                continue
            limit = len(normalized(sdk, va, len(short)))
        gva = game.text_va + hits[0]
        gcode = game.bytes(gva, len(code))
        s_norm, g_norm = normalized(sdk, va, len(code)), normalized(
            game, gva, len(code)
        )
        part = next(
            (i for i, (a, b) in enumerate(zip(s_norm, g_norm)) if a != b),
            min(len(s_norm), len(g_norm)),
        )
        identical = limit is None and part >= len(s_norm) == len(g_norm)
        operands = {}
        s_abs, g_abs = absolute_operands(va, code), absolute_operands(gva, gcode)
        for index, values in s_abs.items():
            if index >= part or (limit is not None and index >= limit):
                continue
            for k, value in enumerate(values):
                if index in g_abs and k < len(g_abs[index]):
                    operands[f"{value:#x}"] = f"{g_abs[index][k]:#x}"
        rec = {
            "game": f"{gva:#x}",
            "bytes": len(code),
            "identical": identical,
            "operands": operands,
        }
        if limit is not None:
            rec["prefix"] = limit
        elif not identical:
            rec["diverges_after"] = part
        out[f"{va:#x}"] = rec
        print(
            f"{va:#x} -> {gva:#x} ({len(code)} bytes, identical={identical}, operands={len(operands)}{', prefix' if limit is not None else ''})"
        )
    dst = EVIDENCE_ROOT / "sdk_game_map.json"
    dst.write_text(json.dumps(out, indent=1, sort_keys=True) + "\n")
    print(f"-> {dst}")


if __name__ == "__main__":
    main()
