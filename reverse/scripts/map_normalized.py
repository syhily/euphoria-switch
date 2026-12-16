#!/usr/bin/env python3
"""Second-tier SDK -> game function matcher.

`map_sdk_to_game.py` pairs functions whose bytes match with only relocation targets wildcarded.
Functions whose *body* changed between the 2012 SDK and the 2014 game build (different register
allocation, an extra instruction, a different call) get no match there. This matcher compares
the normalized disassembly instead — mnemonic + operand kinds, with every absolute address in the
image range and every relative call/jump target treated as a wildcard — and searches the game
.text for the unique function with the same normalized shape. Relative call targets of the pair
are then paired by instruction index (`map_calls.pair`), so each harness gets a generator-backed
game address and a per-function call map instead of a hand note.

Output: reverse/evidence/sdk_game_map_normalized.json
"""

import json
import sys

from capstone import CS_ARCH_X86, CS_MODE_32, Cs
from capstone.x86 import X86_OP_IMM, X86_OP_MEM

from common import EVIDENCE_ROOT, SDK_EXE
from map_sdk_to_game import GAME_EXE
from map_sdk_to_game import Image, function_bytes

IMAGE_LO, IMAGE_HI = 0x400000, 0x800000


def is_abs(v):
    return v is not None and IMAGE_LO <= (v & 0xFFFFFFFF) < IMAGE_HI


PREFIX_INSTRS = 160
KEY_INSTRS = 64


def shape(img, va, n, prefix=PREFIX_INSTRS):
    """(normalized instructions, relative call/jmp targets, absolute operands) of a function.

    Only the first `prefix` instructions take part: a function's extent is ambiguous (several
    code regions, tail jumps), but its entry prologue and body start are a stable fingerprint.
    """
    md = Cs(CS_ARCH_X86, CS_MODE_32)
    md.detail = True
    insns, calls, absolute = [], [], {}
    for index, ins in enumerate(md.disasm(img.bytes(va, n), va)):
        if index >= prefix:
            break
        ops = []
        flow = ins.group(1) in ("call", "jmp") or ins.mnemonic.startswith("j")
        for op in ins.operands:
            if op.type == X86_OP_IMM:
                imm = op.imm & 0xFFFFFFFF
                if flow:
                    calls.append((index, imm))
                    ops.append(("imm", None))
                elif is_abs(imm):
                    absolute.setdefault(index, []).append(imm)
                    ops.append(("imm", None))
                else:
                    ops.append(("imm", imm))
            elif op.type == X86_OP_MEM:
                disp = op.mem.disp & 0xFFFFFFFF if op.mem.disp else None
                if disp is not None:
                    absolute.setdefault(index, []).append(disp)
                ops.append(("mem", op.mem.base, op.mem.index, op.mem.scale, None))
            else:
                ops.append(("reg", op.reg))
        insns.append((ins.mnemonic, tuple(ops)))
    return insns, calls, absolute


def function_starts(img):
    """Candidate function starts: every rel32 call target plus every instruction boundary that
    follows a `ret`/`jmp` and alignment padding (table-dispatched handlers and eval entries are
    never called directly, so only the second rule finds them)."""
    md = Cs(CS_ARCH_X86, CS_MODE_32)
    md.detail = True
    starts = set()
    data = img.img
    base = img.base
    off = img.text_va - base
    end = off + len(img.text)
    prev = None
    for ins in md.disasm(data[off:end], img.text_va):
        if (
            ins.mnemonic == "call"
            and ins.operands
            and ins.operands[0].type == X86_OP_IMM
        ):
            starts.add(ins.operands[0].imm)
        if prev is not None and (
            prev.mnemonic.startswith("ret") or prev.mnemonic == "jmp"
        ):
            j = ins.address
            k = j - base
            while k < end and data[k] in (0xCC, 0x90, 0x00):
                k += 1
            if (
                k > j - base
                and ((base + k) % 16 == 0 or k - (j - base) >= 16)
                and base + k < img.text_va + len(img.text)
            ):
                starts.add(base + k)
            elif k == j - base and (
                ins.mnemonic == "push"
                or (ins.mnemonic == "sub" and "esp" in ins.op_str)
            ):
                starts.add(ins.address)
        prev = ins
    return starts


def game_function_index(game):
    """Every candidate function start of the game .text -> its prefix shape."""
    starts = function_starts(game)
    index = {}
    for start in sorted(starts):
        insns, calls, absolute = shape(game, start, 0x1000)
        index.setdefault(tuple(insns[:KEY_INSTRS]), []).append(
            (start, insns, calls, absolute)
        )
    return index


_SHAPES = {}


def sibling_prefix(prefix, sdk):
    if not _SHAPES:
        for v in _WANTED:
            code = function_bytes(sdk, v)
            _SHAPES[v] = tuple(shape(sdk, v, len(code))[0][:24])
    return [v for v, sh in _SHAPES.items() if sh == prefix]


_WANTED = []


def main(argv):
    sdk, game = Image(SDK_EXE), Image(GAME_EXE)
    wanted = (
        [int(a, 16) for a in argv]
        if argv
        else [
            0x421911,
            0x453650,
            0x408320,
            0x426B68,
            0x457C44,
            0x426C74,
            0x422B61,
            0x403254,
            0x402F40,
            0x4148F8,
            0x402A48,
            0x40D040,
            0x414760,
            0x421ECD,
            0x429ECC,
            0x437600,
            0x42041C,
            0x435AC4,
            0x43605C,
            0x437019,
            0x40CA40,
            0x40FC74,
            0x41004C,
            0x410C34,
            0x430838,
            0x434A64,
            0x41D2F8,
            0x41D5EC,
            0x41CFFC,
            0x41CF04,
            0x41CDC4,
            0x41CCCC,
            0x41CB9C,
            0x429F19,
            0x421904,
            0x426C70,
            0x45F17C,
            0x45F4C8,
            0x426FD4,
            0x41D890,
            0x41D8C0,
            0x41D940,
            0x4374F8,
            0x45F3DF,
            0x40CCBC,
            0x42306C,
            0x41FF31,
            0x404208,
            0x404598,
            0x43D104,
            0x450130,
            0x437600,
            0x440714,
            0x440D50,
            0x4484F0,
            0x44E460,
            0x44E138,
            0x450780,
            0x43C830,
            0x403660,
            0x403788,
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
    )
    seen, order = set(), []
    for va in wanted:
        if va not in seen:
            seen.add(va)
            order.append(va)
    _WANTED.extend(order)
    for v in order:
        code = function_bytes(sdk, v)
        _SHAPES[v] = tuple(shape(sdk, v, len(code))[0][:24])
    index = game_function_index(game)
    out = {}
    for va in order:
        insns, s_calls, s_abs = shape(sdk, va, 0x1000)
        rec = {"prefix_instructions": len(insns)}
        hits = []
        for start, g_insns, g_calls, g_abs in index.get(tuple(insns[:KEY_INSTRS]), []):
            part = next(
                (i for i, (a, b) in enumerate(zip(insns, g_insns)) if a != b),
                min(len(insns), len(g_insns)),
            )
            hits.append((start, g_insns, g_calls, g_abs, part))
        if len(hits) != 1:
            keyed = {}
            for key, entries in index.items():
                keyed.setdefault(key[:24], []).extend(entries)
            pref = []
            for start, g_insns, g_calls, g_abs in keyed.get(tuple(insns)[:24], []):
                part = next(
                    (i for i, (a, b) in enumerate(zip(insns, g_insns)) if a != b),
                    min(len(insns), len(g_insns)),
                )
                pref.append((start, g_insns, g_calls, g_abs, part))
            siblings = [
                v
                for v in order
                if v != va and v in sibling_prefix(tuple(insns)[:24], sdk)
            ]
            if 1 < len(pref) == len(siblings) + 1 and len(insns) >= 24:
                rank = sorted([va] + siblings).index(va)
                gva = sorted(h[0] for h in pref)[rank]
                rec.update(
                    {
                        "game": f"{gva:#x}",
                        "prefix": 24,
                        "paired_by": "order",
                        "candidates": sorted({hex(h[0]) for h in pref}),
                    }
                )
                print(
                    f"{va:#x} -> {gva:#x} (order pairing among {len(pref)} same-prologue functions)"
                )
                out[f"{va:#x}"] = rec
                continue
            if len(pref) == 1 and len(insns) >= 24:
                gva, g_insns, g_calls, g_abs, part = pref[0]
                calls = (
                    {
                        f"{s:#x}": f"{g:#x}"
                        for (_, s), (_, g) in zip(s_calls, g_calls)
                        if s <= part and g <= part
                    }
                    if len(s_calls) == len(g_calls)
                    else {
                        f"{s:#x}": f"{g:#x}"
                        for (si, s), (gi, g) in zip(s_calls, g_calls)
                        if si == gi and si <= part
                    }
                )
                operands = {}
                for i, values in s_abs.items():
                    if i >= part:
                        continue
                    for k, v in enumerate(values):
                        if i in g_abs and k < len(g_abs[i]):
                            operands[f"{v:#x}"] = f"{g_abs[i][k]:#x}"
                rec.update(
                    {
                        "game": f"{gva:#x}",
                        "diverges_after": part,
                        "prefix": 24,
                        "identical": part >= len(insns),
                        "calls": calls,
                        "operands": operands,
                    }
                )
                print(
                    f"{va:#x} -> {gva:#x} (prefix pairing, shapes part after {part} instructions)"
                )
                out[f"{va:#x}"] = rec
                continue
            rec.update(
                {
                    "game": None,
                    "matches": len(hits),
                    "prefix_matches": sorted({hex(h[0]) for h in pref}),
                }
            )
            print(
                f"{va:#x}: no unique shape match ({len(hits)} exact, {len(pref)} prefix)"
            )
        else:
            gva, g_insns, g_calls, g_abs, part = hits[0]
            rec["identical"] = part >= len(insns)
            if not rec["identical"]:
                rec["diverges_after"] = part
            calls = (
                {f"{s:#x}": f"{g:#x}" for (_, s), (_, g) in zip(s_calls, g_calls)}
                if len(s_calls) == len(g_calls)
                else None
            )
            operands = {}
            for i, values in s_abs.items():
                if i >= part:
                    continue
                for k, v in enumerate(values):
                    if i in g_abs and k < len(g_abs[i]):
                        operands[f"{v:#x}"] = f"{g_abs[i][k]:#x}"
            rec.update({"game": f"{gva:#x}", "calls": calls, "operands": operands})
            print(
                f"{va:#x} -> {gva:#x} ({len(insns)} instrs, calls={len(calls) if calls else None}, operands={len(operands)})"
            )
        out[f"{va:#x}"] = rec
    dst = EVIDENCE_ROOT / "sdk_game_map_normalized.json"
    dst.write_text(json.dumps(out, indent=1, sort_keys=True) + "\n")
    print(f"-> {dst}")


if __name__ == "__main__":
    main(sys.argv[1:])
