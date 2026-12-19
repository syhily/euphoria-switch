#!/usr/bin/env python3
"""Z3 SMT equivalence proofs for formulas recovered from the YU-RIS 0.474 engine binaries.

Proves BitVec equivalence between instruction-level machine-code models and their closed-form
simplifications for: SCRIPTPOS save-field decodes (val8 / u32 / u16 in DESER), LOOP counter/limit
i64 low-32 serialization with `cdq` restore, GOSUB pre_D depth judgment and the four parameter
slot effective-address chains, the scalar CPU blend head of the Normal opaque kernel, and the
tag 94 integer XOR handler. Every proposition carries a mutated negative control whose negation
must be SAT; the returned model must falsify the negative control's stated claim both when
substituted back into the Z3 formula and when re-evaluated in pure Python.

x86 notes (external ISA semantics encoded in the models):
- `sar` is an arithmetic (sign-preserving) shift; Python `>>` on negative ints matches it.
- `movsx` sign-extends, `movzx` zero-extends; `dec r32` subtracts 1 mod 2^32;
  `add r32, -0x61` subtracts 0x61 mod 2^32.
- `lea edx, [eax + eax + 2]` computes 2*eax + 2 (each unscaled register operand contributes x1).
- `cdq` replicates EAX bit 31 into every EDX bit, so EDX:EAX is the 64-bit sign extension.
- `imul r32, r32` keeps only the low 32 bits of the product.
- Z3 `div` on Ints is Euclidean, so for positive divisor 256 it matches `sar 8` exactly.

Z3 `FloatingPoint` is IEEE-754 binary64; the engine's x87 runs with control word 0x027F
(53-bit precision control, 80-bit extended stack registers), so FP theory is used here only
for IEEE-754 byte-pattern checks, never to claim x87 equivalence.
"""

import argparse
import json
import os
import random
import struct
import sys
import time
from pathlib import Path

import z3
from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from capstone.x86_const import X86_OP_IMM, X86_OP_MEM, X86_OP_REG

SCRIPT_DIR = Path(__file__).resolve().parent
REVERSE_ROOT = SCRIPT_DIR.parent
DEFAULT_OUT = REVERSE_ROOT / ".work" / "results" / "smt_summary.json"
CLAIMS_OUT = REVERSE_ROOT / "claims" / "smt_summary.json"

CTX_GLOBAL_VA = 0x7E04C4
BASE = 0x61
MASK32 = 0xFFFFFFFF

EMBEDDED_CODE = {
    "deser_val8": (0x448DBD, "0fb67d090fb675084ec1e6048d543e9f0fbeda"),
    "deser_u32": (
        0x448E13,
        "0fb654290983c29f0fbefa0fb654290883c29f0fbed2c1e20403fa"
        "0fb654290783c29f0fbed2c1e20803fa0fb654290683c29f0fbed2c1e20c03fa"
        "0fb654290583c29f0fbed2c1e21003fa0fb654290483c29f0fbed2c1e21403fa"
        "0fb654290383c29fc1e21803fa0fb65429024ac1e21c03fa",
    ),
    "deser_u16": (
        0x449046,
        "0fb654291383c29f0fbef20fb654291283c29f0fbed2c1e20403f2"
        "0fb654291183c29fc1e20803f20fb65429104ac1e20c03f2",
    ),
    "loop_cdq_store": (
        0x449279,
        "03c2998b9c24080100008bb4240c0100008984f3980700008994f39c070000",
    ),
    "blend_scalar_head": (0x4012D1, "0fb60e0fb61b2bd90fafdac1fb0803cb880e"),
    "tag94_xor": (
        0x41F785,
        "0fb7ca8b04cdc03179008b14cdc43179003104cdb83179003114cdbc317900",
    ),
    "gosub_esp8_chain": (0x43DE48, "8d5409028d5c0a0103d203d203d3"),
    "gosub_pint_chain": (0x43DE7C, "8d54000203d22bd703d203d22bd703d203d203d2"),
    "gosub_pstr_chain": (0x43DEDD, "8d74090203f62bf703f603f62bf703f603f6"),
    "gosub_pint_full": (
        0x43DE7C,
        "8d54000203d22bd703d203d22bd703d203d203d203d6"
        "8b04cd800266008b0ccd840266008984eaa00b0000",
    ),
    "gosub_pflt_full": (
        0x43DFB1,
        "8d54000203d22bd703d203d22bd703d203d203d203d1dd9ceaa0210000",
    ),
    "gosub_pstr_full": (
        0x43DEDD,
        "8d74090203f62bf703f603f62bf703f603f60335c4047e008d841ea0370000",
    ),
}

X87_BOUNDARY_NOTES = [
    "Z3 FloatingPoint is IEEE-754 binary64; the engine x87 unit runs with control word 0x027F "
    "(53-bit precision control, 80-bit extended-precision stack registers), so this script does "
    "NOT claim full x87 equivalence from FP theory.",
    "x87-produced values are validated separately by Unicorn execution with FPCW=0x027F and by "
    "native Wine runs (reverse/scripts/run_p0_fpcw.py and the compositor vector runners).",
]


class CheckFailed(Exception):
    pass


def py_sx8(v):
    return v - 256 if v >= 128 else v


def py_mc_val8(c0, c1):
    esi = ((c0 - 1) & MASK32) << 4 & MASK32
    return (esi + c1 - BASE) & MASK32 & 0xFF


def py_closed_val8(c0, c1, base=BASE):
    return ((((c0 - base) << 4) + (c1 - base)) & MASK32) & 0xFF


def py_mc_u32(s):
    acc = py_sx8((s[7] - BASE) & 0xFF) & MASK32
    for k in range(1, 6):
        acc = (acc + ((py_sx8((s[7 - k] - BASE) & 0xFF) << (4 * k)) & MASK32)) & MASK32
    acc = (acc + (((s[1] - BASE) & MASK32) << 24 & MASK32)) & MASK32
    acc = (acc + (((s[0] - 1) & MASK32) << 28 & MASK32)) & MASK32
    return acc


def py_closed_u32(s, shift_override=None):
    v = 0
    for k in range(8):
        term = (s[7 - k] - BASE) & 0xFF
        if k <= 5:
            term = py_sx8(term)
        shift = (shift_override or {}).get(k, 4 * k)
        v = (v + ((term & MASK32) << shift & MASK32)) & MASK32
    return v


def py_closed_u32_be(s, base=BASE):
    v = 0
    for c in s:
        v = ((v << 4) | ((c - base) & 0xFF)) & MASK32
    return v


def py_mc_u16(t):
    esi = py_sx8((t[3] - BASE) & 0xFF) & MASK32
    esi = (esi + ((py_sx8((t[2] - BASE) & 0xFF) << 4) & MASK32)) & MASK32
    esi = (esi + (((t[1] - BASE) & MASK32) << 8 & MASK32)) & MASK32
    esi = (esi + (((t[0] - 1) & MASK32) << 12 & MASK32)) & MASK32
    return esi & 0xFFFF


def py_closed_u16_exact(t, k3_shift=12):
    v = (
        py_sx8((t[3] - BASE) & 0xFF)
        + (py_sx8((t[2] - BASE) & 0xFF) << 4)
        + (((t[1] - BASE) & 0xFF) << 8)
        + (((t[0] - 1) & 0xFF) << k3_shift)
    )
    return v & 0xFFFF


def py_closed_u16_be(t):
    v = 0
    for c in t:
        v = ((v << 4) | ((c - BASE) & 0xFF)) & 0xFFFF
    return v


def py_mc_blend(d, s, a):
    ebx = ((s - d) * a) & MASK32
    if ebx >= 0x80000000:
        ebx -= 0x100000000
    return (d + (ebx >> 8)) & 0xFF


def py_closed_blend(d, s, a, shift=8):
    return (d + ((s - d) * a >> shift)) & 0xFF


def py_cdq_restore(lo32):
    hi = 0xFFFFFFFF if lo32 & 0x80000000 else 0
    return (hi << 32) | lo32


def py_chain_int_flt(p):
    d = (p + 1) & MASK32
    edx = (2 * p + 2) & MASK32
    for op in ("dbl", "sub", "dbl", "dbl", "sub", "dbl", "dbl", "dbl"):
        edx = (2 * edx) & MASK32 if op == "dbl" else (edx - d) & MASK32
    return edx


def py_chain_str(p):
    d = (p + 1) & MASK32
    esi = (2 * p + 2) & MASK32
    for op in ("dbl", "sub", "dbl", "dbl", "sub", "dbl", "dbl"):
        esi = (2 * esi) & MASK32 if op == "dbl" else (esi - d) & MASK32
    return esi


def py_chain_esp8(p):
    edx = (2 * p + 2) & MASK32
    ebx = (edx + p + 1) & MASK32
    edx = (2 * edx) & MASK32
    edx = (2 * edx) & MASK32
    return (edx + ebx) & MASK32


def zx(b):
    return z3.ZeroExt(24, b)


def mc_val8(c0, c1):
    esi = (zx(c0) - 1) << 4
    edx = esi + zx(c1) - BASE
    return z3.Extract(7, 0, edx)


def closed_val8(c0, c1, base=BASE):
    return z3.Extract(7, 0, ((zx(c0) - base) << 4) + (zx(c1) - base))


def mc_u32(s):
    acc = z3.SignExt(24, z3.Extract(7, 0, zx(s[7]) - BASE))
    for k in range(1, 6):
        acc = acc + (z3.SignExt(24, z3.Extract(7, 0, zx(s[7 - k]) - BASE)) << (4 * k))
    acc = acc + ((zx(s[1]) - BASE) << 24)
    acc = acc + ((zx(s[0]) - 1) << 28)
    return acc


def closed_u32_exact(s, shift_override=None):
    v = z3.BitVecVal(0, 32)
    for k in range(8):
        raw = z3.Extract(7, 0, zx(s[7 - k]) - BASE)
        if k == 7:
            raw = z3.Extract(7, 0, zx(s[0]) - 1)
        term = z3.SignExt(24, raw) if k <= 5 else z3.Concat(z3.BitVecVal(0, 24), raw)
        shift = (shift_override or {}).get(k, 4 * k)
        v = v + (term << shift)
    return v


def closed_be(chars, base=BASE):
    v = z3.BitVecVal(0, 32)
    for c in chars:
        v = (v << 4) | (zx(c) - base)
    return v


def mc_u16(t):
    esi = z3.SignExt(24, z3.Extract(7, 0, zx(t[3]) - BASE))
    esi = esi + (z3.SignExt(24, z3.Extract(7, 0, zx(t[2]) - BASE)) << 4)
    esi = esi + ((zx(t[1]) - BASE) << 8)
    esi = esi + ((zx(t[0]) - 1) << 12)
    return z3.Extract(15, 0, esi)


def closed_u16_exact(t, k3_shift=12):
    v = (
        z3.SignExt(24, z3.Extract(7, 0, zx(t[3]) - BASE))
        + (z3.SignExt(24, z3.Extract(7, 0, zx(t[2]) - BASE)) << 4)
        + (z3.Concat(z3.BitVecVal(0, 24), z3.Extract(7, 0, zx(t[1]) - BASE)) << 8)
        + (z3.Concat(z3.BitVecVal(0, 24), z3.Extract(7, 0, zx(t[0]) - 1)) << k3_shift)
    )
    return z3.Extract(15, 0, v)


def mc_cdq_restore(orig):
    lo = z3.Extract(31, 0, orig)
    hi = z3.If(z3.Extract(31, 31, orig) == 1, z3.BitVecVal(0xFFFFFFFF, 32), z3.BitVecVal(0, 32))
    return z3.Concat(hi, lo)


def mc_blend_head(d, s, a):
    ebx = (zx(s) - zx(d)) * zx(a)
    return z3.Extract(7, 0, zx(d) + (ebx >> 8))


def closed_blend_ref(d, s, a, shift=8):
    d64 = z3.ZeroExt(56, d)
    s64 = z3.ZeroExt(56, s)
    a64 = z3.ZeroExt(56, a)
    ref = d64 + ((s64 - d64) * a64 >> shift)
    return z3.Extract(7, 0, ref)


def mc_tag94_xor(a, b):
    lo = z3.Extract(31, 0, a) ^ z3.Extract(31, 0, b)
    hi = z3.Extract(63, 32, a) ^ z3.Extract(63, 32, b)
    return z3.Concat(hi, lo)


def solve(domain, claim, vars_=None):
    solver = z3.Solver()
    for c in domain:
        solver.add(c)
    solver.add(z3.Not(claim))
    result = str(solver.check())
    model = None
    if result == "sat" and vars_ is not None:
        m = solver.model()
        model = {
            v.decl().name(): m.eval(v, model_completion=True).as_long()
            for v in sorted(vars_, key=lambda x: x.decl().name())
        }
    return result, model


def z3_falsifies(claim, vars_, concrete):
    pairs = [(v, z3.BitVecVal(concrete[v.decl().name()], v.size())) for v in vars_]
    return z3.is_false(z3.simplify(z3.substitute(claim, *pairs)))


def run_proof(name, category, input_domain, domain, claim, neg_domain, neg_claim, vars_, py_neg_claim, extra=None):
    started = time.perf_counter()
    record = {"name": name, "category": category, "input_domain": input_domain}
    status, model = solve(domain, claim, vars_)
    record["status"] = status
    ok = status == "unsat"
    if status == "sat":
        record["main_check_counterexample_model"] = model
        record["negative_control_status"] = "skipped"
        record["negative_control_model"] = None
        elapsed_ms = int((time.perf_counter() - started) * 1000)
        return record, elapsed_ms, False
    neg_status, neg_model = solve(neg_domain, neg_claim, vars_)
    record["negative_control_status"] = neg_status
    record["negative_control_model"] = neg_model
    if neg_status != "sat":
        return record, int((time.perf_counter() - started) * 1000), False
    if not z3_falsifies(neg_claim, vars_, neg_model):
        raise CheckFailed(f"{name}: negative-control model does not falsify its claim (z3 eval)")
    if py_neg_claim(neg_model):
        raise CheckFailed(f"{name}: negative-control model does not falsify its claim (python eval)")
    if extra:
        record.update(extra)
    elapsed_ms = int((time.perf_counter() - started) * 1000)
    return record, elapsed_ms, ok


def simulate_chain(region_name, init_regs, result_reg=None):
    start_va, code_hex = EMBEDDED_CODE[region_name]
    md = Cs(CS_ARCH_X86, CS_MODE_32)
    md.detail = True
    regs = dict(init_regs)
    store_ea = None
    for insn in md.disasm(bytes.fromhex(code_hex), start_va):
        ops = insn.operands
        mn = insn.mnemonic

        def mem_value(mem):
            base = regs[insn.reg_name(mem.base)] if mem.base else z3.BitVecVal(0, 32)
            index = regs[insn.reg_name(mem.index)] * mem.scale if mem.index else z3.BitVecVal(0, 32)
            return base + index + mem.disp

        if mn == "lea" and ops[0].type == X86_OP_REG and ops[1].type == X86_OP_MEM:
            regs[insn.reg_name(ops[0].reg)] = mem_value(ops[1].mem)
        elif mn in ("add", "sub") and ops[0].type == X86_OP_REG:
            dst = insn.reg_name(ops[0].reg)
            if ops[1].type == X86_OP_REG:
                val = regs[insn.reg_name(ops[1].reg)]
            elif ops[1].type == X86_OP_MEM and not ops[1].mem.base and not ops[1].mem.index and ops[1].mem.disp == CTX_GLOBAL_VA:
                val = regs["__ctx__"]
            else:
                raise CheckFailed(f"{region_name}: unsupported operand at 0x{insn.address:x}")
            regs[dst] = regs[dst] + val if mn == "add" else regs[dst] - val
        elif mn == "mov" and ops[0].type == X86_OP_REG and ops[1].type == X86_OP_IMM:
            regs[insn.reg_name(ops[0].reg)] = z3.BitVecVal(ops[1].imm & MASK32, 32)
        elif mn == "mov" and ops[0].type == X86_OP_REG and ops[1].type == X86_OP_REG:
            regs[insn.reg_name(ops[0].reg)] = regs[insn.reg_name(ops[1].reg)]
        elif mn == "mov" and ops[0].type == X86_OP_REG and ops[1].type == X86_OP_MEM:
            continue
        elif (mn == "mov" and ops[0].type == X86_OP_MEM) or (mn == "fstp" and ops[0].type == X86_OP_MEM):
            store_ea = mem_value(ops[0].mem)
            break
        else:
            raise CheckFailed(f"{region_name}: unhandled instruction {mn} at 0x{insn.address:x}")
    if result_reg is not None:
        return regs[result_reg]
    if store_ea is None:
        raise CheckFailed(f"{region_name}: no store address derived")
    return store_ea


def affine_parts(ea, ctx, named_vars):
    def at(**vals):
        pairs = [(v, z3.BitVecVal(vals.get(v.decl().name(), 0), 32)) for v in named_vars]
        pairs.append((ctx, z3.BitVecVal(0, 32)))
        return z3.simplify(z3.substitute(ea, *pairs)).as_long()

    const = at()
    coeffs = {}
    for v in named_vars:
        coeffs[v.decl().name()] = (at(**{v.decl().name(): 1}) - const) & MASK32
    return const, coeffs


GOSUB_SLOTS = {
    "pint": {"region": "gosub_pint_full", "base": 0xBA0, "per_depth": 88, "per_pos": 8, "store_va": "0x43dea0"},
    "pflt": {"region": "gosub_pflt_full", "base": 0x21A0, "per_depth": 88, "per_pos": 8, "store_va": "0x43dfc7"},
    "pstr": {"region": "gosub_pstr_full", "base": 0x37A0, "per_depth": 44, "per_pos": 4, "store_va": "0x43def5"},
    "flag": {"region": "gosub_esp8_chain", "base": 0x7A7C, "per_depth": 11, "per_pos": 1, "store_va": "0x43deb2"},
}


def prop_gosub_ea(kind, _faults):
    spec = GOSUB_SLOTS[kind]
    p = z3.BitVec("pre_d", 32)
    pos = z3.BitVec("pos", 32)
    ctx = z3.BitVec("ctx", 32)
    d_new = p + 1
    init = {
        "eax": p,
        "ecx": ctx if kind == "pflt" else p,
        "edx": z3.BitVecVal(0, 32),
        "ebx": 4 * pos,
        "ebp": pos,
        "esi": ctx,
        "edi": d_new,
        "__ctx__": ctx,
    }
    if kind == "flag":
        edx = simulate_chain(spec["region"], init, result_reg="edx")
        ea = ctx + edx + pos + spec["base"]
    elif kind == "pstr":
        ea = simulate_chain(spec["region"], init, result_reg="eax")
    else:
        ea = simulate_chain(spec["region"], init)
    expected = ctx + spec["base"] + spec["per_depth"] * d_new + spec["per_pos"] * pos
    mutated = ctx + spec["base"] + (spec["per_depth"] + 1) * d_new + spec["per_pos"] * pos
    claim = ea == expected
    neg_claim = ea == mutated
    const, coeffs = affine_parts(ea, ctx, [p, pos])
    derived_base = (const - coeffs["pre_d"]) & MASK32
    derived_formula = f"ctx + 0x{derived_base:x} + {coeffs['pre_d']}*D_new + {coeffs['pos']}*pos"

    def py_neg_claim(m):
        d = (m["pre_d"] + 1) & MASK32
        if kind == "flag":
            chain = py_chain_esp8(m["pre_d"])
        elif kind == "pstr":
            chain = py_chain_str(m["pre_d"])
        else:
            chain = py_chain_int_flt(m["pre_d"])
        ea_py = (m["ctx"] + chain + spec["per_pos"] * m["pos"] + spec["base"]) & MASK32
        mutated_py = (m["ctx"] + spec["base"] + (spec["per_depth"] + 1) * d + spec["per_pos"] * m["pos"]) & MASK32
        return ea_py == mutated_py

    extra = {
        "machine_code_address": spec["store_va"],
        "derived_formula": derived_formula,
        "documented_formula": f"ctx + 0x{spec['base']:x} + {spec['per_depth']}*D_new + {spec['per_pos']}*pos",
        "strides": {"per_depth": coeffs["pre_d"], "per_pos": coeffs["pos"]},
    }
    return run_proof(
        f"gosub_ea_{kind}",
        "gosub_ea",
        "pre_d, pos, ctx unconstrained 32-bit (exact mod 2^32); D_new = pre_d + 1; ebx = 4*pos at position pos (ebx=4 before the loop, +4 per iteration at 0x43dfda)",
        [],
        claim,
        [],
        neg_claim,
        [p, pos, ctx],
        py_neg_claim,
        extra,
    )


def prop_val8(faults):
    c0, c1 = z3.BitVecs("c0 c1", 8)
    base = 0x62 if "val8_base" in faults else BASE
    claim = mc_val8(c0, c1) == closed_val8(c0, c1, base)
    neg_claim = mc_val8(c0, c1) == closed_val8(c0, c1, 0x62)
    py_neg_claim = lambda m: py_mc_val8(m["c0"], m["c1"]) == py_closed_val8(m["c0"], m["c1"], 0x62)
    mismatches = sum(
        1 for a in range(256) for b in range(256) if py_mc_val8(a, b) != py_closed_val8(a, b)
    )
    extra = {
        "machine_code_address": "0x448dbd",
        "enumerated_inputs": 65536,
        "python_mismatches": mismatches,
    }
    record, ms, ok = run_proof(
        "scriptpos_val8_mc_vs_closed",
        "scriptpos",
        "c0, c1 unconstrained 8-bit (all 256x256 pairs)",
        [],
        claim,
        [],
        neg_claim,
        [c0, c1],
        py_neg_claim,
        extra,
    )
    if base != BASE:
        record["fault_injected"] = "val8_base: closed-form base 0x61 replaced by 0x62 in the main claim"
    if mismatches != 0:
        raise CheckFailed(f"scriptpos_val8_mc_vs_closed: python enumeration found {mismatches} mismatches")
    return record, ms, ok


def prop_u32_k7(_faults):
    s0 = z3.BitVec("s0", 8)
    claim = ((zx(s0) - 1) << 28) == ((zx(s0) - BASE) << 28)
    neg_claim = ((zx(s0) - 1) << 24) == ((zx(s0) - BASE) << 24)
    py_neg_claim = lambda m: ((((m["s0"] - 1) & MASK32) << 24) & MASK32) == (
        (((m["s0"] - BASE) & MASK32) << 24) & MASK32
    )
    return run_proof(
        "scriptpos_u32_k7_dec_vs_sub61",
        "scriptpos",
        "s0 unconstrained 8-bit; shl 28 keeps only bits 0..3 of the operand and 0x61 mod 16 == 1",
        [],
        claim,
        [],
        neg_claim,
        [s0],
        py_neg_claim,
        {"machine_code_address": "0x448e7b"},
    )


def prop_u32_exact(_faults):
    s = z3.BitVecs(" ".join(f"s{k}" for k in range(8)), 8)
    names = [f"s{k}" for k in range(8)]
    claim = mc_u32(s) == closed_u32_exact(s)
    neg_claim = mc_u32(s) == closed_u32_exact(s, shift_override={5: 21})
    py_neg_claim = lambda m: py_mc_u32([m[n] for n in names]) == py_closed_u32(
        [m[n] for n in names], shift_override={5: 21}
    )
    return run_proof(
        "scriptpos_u32_exact_mc_vs_closed_8bit",
        "scriptpos",
        "s[0..7] unconstrained 8-bit (all 256^8 tuples); exact movsx/movzx placement and dec vs add -0x61 per instruction",
        [],
        claim,
        [],
        neg_claim,
        s,
        py_neg_claim,
        {"machine_code_address": "0x448e13"},
    )


def prop_u32_be(_faults):
    s = z3.BitVecs(" ".join(f"s{k}" for k in range(8)), 8)
    names = [f"s{k}" for k in range(8)]
    legal = [z3.UGE(c, 0x61) for c in s] + [z3.ULE(c, 0x70) for c in s]
    dropped_upper = [z3.UGE(c, 0x61) for c in s]
    claim = mc_u32(s) == closed_be(s)
    py_neg_claim = lambda m: py_mc_u32([m[n] for n in names]) == py_closed_u32_be([m[n] for n in names])
    record, ms, ok = run_proof(
        "scriptpos_u32_bigendian_on_legal_domain",
        "scriptpos",
        "s[k] in 'a'..'p' (0x61..0x70) for all 8 chars; plain big-endian nibble assembly holds ONLY on this domain, not for arbitrary bytes",
        legal,
        claim,
        dropped_upper,
        claim,
        s,
        py_neg_claim,
        {"machine_code_address": "0x448e13"},
    )
    base62_status, base62_model = solve(legal, mc_u32(s) == closed_be(s, 0x62), s)
    record["extra_refutations"] = [
        {
            "claim": "big-endian nibble assembly with encoding base 0x62 instead of 0x61, still on the legal 'a'..'p' domain",
            "status": base62_status,
            "model": base62_model,
        }
    ]
    if base62_status != "sat":
        raise CheckFailed("scriptpos_u32_bigendian_on_legal_domain: base-0x62 refutation was not sat")
    return record, ms, ok


def prop_u16_exact(_faults):
    t = z3.BitVecs(" ".join(f"t{k}" for k in range(4)), 8)
    names = [f"t{k}" for k in range(4)]
    claim = mc_u16(t) == closed_u16_exact(t)
    neg_claim = mc_u16(t) == closed_u16_exact(t, k3_shift=13)
    py_neg_claim = lambda m: py_mc_u16([m[n] for n in names]) == py_closed_u16_exact(
        [m[n] for n in names], k3_shift=13
    )
    return run_proof(
        "scriptpos_u16_exact_mc_vs_closed_8bit",
        "scriptpos",
        "t[0..3] unconstrained 8-bit (all 256^4 tuples); ret_script decode at 0x449046-0x449087 (0x44903a is not an instruction boundary)",
        [],
        claim,
        [],
        neg_claim,
        t,
        py_neg_claim,
        {"machine_code_address": "0x449046"},
    )


def prop_u16_be(_faults):
    t = z3.BitVecs(" ".join(f"t{k}" for k in range(4)), 8)
    names = [f"t{k}" for k in range(4)]
    legal = [z3.UGE(c, 0x61) for c in t] + [z3.ULE(c, 0x70) for c in t]
    dropped_upper = [z3.UGE(c, 0x61) for c in t]
    claim = mc_u16(t) == z3.Extract(15, 0, closed_be(t))
    py_neg_claim = lambda m: py_mc_u16([m[n] for n in names]) == py_closed_u16_be([m[n] for n in names])
    return run_proof(
        "scriptpos_u16_bigendian_on_legal_domain",
        "scriptpos",
        "t[k] in 'a'..'p' (0x61..0x70) for all 4 chars; negative control drops the upper bound",
        legal,
        claim,
        dropped_upper,
        claim,
        t,
        py_neg_claim,
        {"machine_code_address": "0x449046"},
    )


def prop_loop_cdq(_faults):
    orig = z3.BitVec("orig", 64)
    restored = mc_cdq_restore(orig)
    claim = restored == z3.SignExt(32, z3.Extract(31, 0, orig))
    neg_claim = restored == z3.ZeroExt(32, z3.Extract(31, 0, orig))
    py_neg_claim = lambda m: py_cdq_restore(m["orig"] & MASK32) == (m["orig"] & MASK32)
    record, ms, ok = run_proof(
        "loop_counter_low32_cdq_signext",
        "loop_serialize",
        "orig unconstrained 64-bit; SER 0x44ad99 serializes only the low dword, DESER cdq at 0x44927b (counter) / 0x44930b (limit) restores it",
        [],
        claim,
        [],
        neg_claim,
        [orig],
        py_neg_claim,
        {"machine_code_address": "0x44ad99/0x44927b/0x44930b"},
    )
    lo_sign = z3.Extract(31, 31, orig) == 1
    hi = z3.Extract(63, 32, orig)
    mismatch_domain = [lo_sign, hi != 0xFFFFFFFF]
    preserved_status, _ = solve(mismatch_domain, restored != orig)
    record["mismatch_class_status"] = preserved_status
    if preserved_status != "unsat":
        raise CheckFailed("loop_counter_low32_cdq_signext: expected unsat for restored == orig under high-dword mismatch")
    cx_status, cx = solve(mismatch_domain, z3.BoolVal(False), [orig])
    record["counterexample_search_status"] = cx_status
    if cx_status != "sat" or cx is None:
        raise CheckFailed("loop_counter_low32_cdq_signext: boundary counterexample search was not sat")
    py_restored = py_cdq_restore(cx["orig"] & MASK32)
    if py_restored == cx["orig"]:
        raise CheckFailed("loop_counter_low32_cdq_signext: boundary counterexample does not lose its original value")
    record["counterexample"] = {
        "orig": cx["orig"],
        "lo32": cx["orig"] & MASK32,
        "restored": py_restored,
        "orig_equals_restored": False,
    }
    return record, ms, ok


def prop_gosub_p1(_faults):
    pre = z3.BitVec("pre_d", 8)
    d_int = z3.BV2Int(z3.SignExt(24, pre) + 1, True)
    claim = z3.And(d_int >= 1, d_int <= 63)
    py_neg_claim = lambda m: 1 <= m["pre_d"] + 1 <= 63
    return run_proof(
        "gosub_pre_d_range_1_63",
        "gosub_depth",
        "pre_d in 0..62 unsigned 8-bit; d_new = movsx(pre_d) + 1 (lea edi, [ecx+1] at 0x43ddf0)",
        [z3.ULE(pre, 62)],
        claim,
        [z3.ULE(pre, 63)],
        claim,
        [pre],
        py_neg_claim,
        {"machine_code_address": "0x43dde9"},
    )


def prop_gosub_p2(_faults):
    pre = z3.BitVec("pre_d", 8)
    d_new = z3.SignExt(24, pre) + 1
    claim = d_new == 64
    neg_claim = d_new == 63
    py_neg_claim = lambda m: m["pre_d"] + 1 == 63
    return run_proof(
        "gosub_pre_d_63_gives_64",
        "gosub_depth",
        "pre_d == 63 exactly; cmp edi, 0x40 + je at 0x43ddf3 rejects the push with zero ctx writes",
        [pre == 63],
        claim,
        [pre == 63],
        neg_claim,
        [pre],
        py_neg_claim,
        {"machine_code_address": "0x43ddf3"},
    )


def prop_gosub_p3(_faults):
    pre = z3.BitVec("pre_d", 8)
    d_new = z3.SignExt(24, pre) + 1
    claim = (d_new == 64) == (pre == 63)
    neg_claim = (d_new == 65) == (pre == 63)
    py_neg_claim = lambda m: (m["pre_d"] + 1 == 65) == (m["pre_d"] == 63)
    return run_proof(
        "gosub_pre_d_threshold_unique",
        "gosub_depth",
        "pre_d unconstrained 8-bit (0..255, including negative int8); 63 is the UNIQUE byte with movsx(pre_d)+1 == 64",
        [],
        claim,
        [],
        neg_claim,
        [pre],
        py_neg_claim,
        {"machine_code_address": "0x43ddf3"},
    )


def prop_blend(_faults):
    d, s, a = z3.BitVecs("d s a", 8)
    claim = mc_blend_head(d, s, a) == closed_blend_ref(d, s, a)
    neg_claim = mc_blend_head(d, s, a) == closed_blend_ref(d, s, a, shift=7)
    py_neg_claim = lambda m: py_mc_blend(m["d"], m["s"], m["a"]) == py_closed_blend(m["d"], m["s"], m["a"], shift=7)
    rng = random.Random(0xB1EAD)
    samples = 100000
    mismatches = sum(
        1
        for _ in range(samples)
        if py_mc_blend(dv := rng.randrange(256), sv := rng.randrange(256), av := rng.randrange(256))
        != py_closed_blend(dv, sv, av)
    )
    extra = {
        "machine_code_address": "0x4012d1",
        "python_samples": samples,
        "python_mismatches": mismatches,
    }
    record, ms, ok = run_proof(
        "blend_normal_opaque_scalar_head",
        "cpu_blend",
        "d, s, a unconstrained 8-bit; scalar head of Normal opaque kernel 0x4012a8: movzx/movzx/sub/imul/sar 8/add/store cl",
        [],
        claim,
        [],
        neg_claim,
        [d, s, a],
        py_neg_claim,
        extra,
    )
    if mismatches != 0:
        raise CheckFailed(f"blend_normal_opaque_scalar_head: {mismatches} python sample mismatches")
    return record, ms, ok


def prop_tag94(_faults):
    a, b = z3.BitVecs("a b", 64)
    claim = mc_tag94_xor(a, b) == (a ^ b)
    neg_claim = mc_tag94_xor(a, b) == (a & b)
    py_neg_claim = lambda m: (m["a"] ^ m["b"]) == (m["a"] & m["b"])
    return run_proof(
        "tag94_xor_i64",
        "eval_tag",
        "a, b unconstrained 64-bit; handler 0x41f760 XORs both dwords of the two i64 stack operands",
        [],
        claim,
        [],
        neg_claim,
        [a, b],
        py_neg_claim,
        {"machine_code_address": "0x41f796"},
    )


def unicorn_spot_checks(trials=64):
    from unicorn import Uc, UC_ARCH_X86, UC_MODE_32
    from unicorn.x86_const import (
        UC_X86_REG_EAX,
        UC_X86_REG_EBP,
        UC_X86_REG_EBX,
        UC_X86_REG_ECX,
        UC_X86_REG_EDI,
        UC_X86_REG_EDX,
        UC_X86_REG_ESI,
        UC_X86_REG_ESP,
    )

    rng = random.Random(0x5952)
    report = {}
    total_mismatches = 0

    def fresh_uc(extra_maps=()):
        uc = Uc(UC_ARCH_X86, UC_MODE_32)
        uc.mem_map(0x400000, 0x200000)
        uc.mem_map(0x100000, 0x100000)
        uc.mem_map(0x10000, 0x10000)
        for base, size in extra_maps:
            uc.mem_map(base, size)
        uc.reg_write(UC_X86_REG_ESP, 0x18000)
        return uc

    def load(name):
        va, code_hex = EMBEDDED_CODE[name]
        return va, bytes.fromhex(code_hex)

    BUF = 0x100000

    mism = 0
    for _ in range(trials):
        c0, c1 = rng.randrange(256), rng.randrange(256)
        uc = fresh_uc()
        va, code = load("deser_val8")
        uc.mem_write(va, code)
        uc.reg_write(UC_X86_REG_EBP, BUF)
        uc.mem_write(BUF + 8, bytes([c0, c1]))
        uc.emu_start(va, va + len(code))
        mism += (uc.reg_read(UC_X86_REG_EBX) & 0xFF) != py_closed_val8(c0, c1)
    report["deser_val8"] = {"trials": trials, "mismatches": mism}
    total_mismatches += mism

    mism = 0
    for _ in range(trials):
        s = [rng.randrange(256) for _ in range(8)]
        uc = fresh_uc()
        va, code = load("deser_u32")
        uc.mem_write(va, code)
        uc.reg_write(UC_X86_REG_EBP, BUF)
        uc.reg_write(UC_X86_REG_ECX, 0)
        uc.mem_write(BUF + 2, bytes(s))
        uc.emu_start(va, va + len(code))
        mism += uc.reg_read(UC_X86_REG_EDI) != py_mc_u32(s)
    report["deser_u32"] = {"trials": trials, "mismatches": mism}
    total_mismatches += mism

    mism = 0
    for _ in range(trials):
        t = [rng.randrange(256) for _ in range(4)]
        uc = fresh_uc()
        va, code = load("deser_u16")
        uc.mem_write(va, code)
        uc.reg_write(UC_X86_REG_EBP, BUF)
        uc.reg_write(UC_X86_REG_ECX, 0)
        uc.mem_write(BUF + 0x10, bytes(t))
        uc.emu_start(va, va + len(code))
        mism += (uc.reg_read(UC_X86_REG_ESI) & 0xFFFF) != py_mc_u16(t)
    report["deser_u16"] = {"trials": trials, "mismatches": mism}
    total_mismatches += mism

    DST, SRC = 0x100000, 0x110000
    mism = 0
    for _ in range(trials):
        d, s, a = rng.randrange(256), rng.randrange(256), rng.randrange(256)
        uc = fresh_uc()
        va, code = load("blend_scalar_head")
        uc.mem_write(va, code)
        uc.mem_write(DST, bytes([d]))
        uc.mem_write(SRC, bytes([s]))
        uc.reg_write(UC_X86_REG_ESI, DST)
        uc.reg_write(UC_X86_REG_EBX, SRC)
        uc.reg_write(UC_X86_REG_EDX, a)
        uc.emu_start(va, va + len(code))
        mism += int.from_bytes(uc.mem_read(DST, 1), "little") != py_closed_blend(d, s, a)
    report["blend_scalar_head"] = {"trials": trials, "mismatches": mism}
    total_mismatches += mism

    mism = 0
    for _ in range(trials):
        a64, b64 = rng.randrange(1 << 64), rng.randrange(1 << 64)
        uc = fresh_uc(extra_maps=[(0x793000, 0x1000)])
        va, code = load("tag94_xor")
        uc.mem_write(va, code)
        k = 3
        uc.reg_write(UC_X86_REG_EDX, k)
        uc.mem_write(0x7931C0 + 8 * k, b64.to_bytes(8, "little"))
        uc.mem_write(0x7931B8 + 8 * k, a64.to_bytes(8, "little"))
        uc.emu_start(va, va + len(code))
        got = int.from_bytes(uc.mem_read(0x7931B8 + 8 * k, 8), "little")
        mism += got != (a64 ^ b64)
    report["tag94_xor"] = {"trials": trials, "mismatches": mism}
    total_mismatches += mism

    mism = 0
    for _ in range(trials):
        lo32 = rng.randrange(1 << 32)
        uc = fresh_uc()
        va, code = load("loop_cdq_store")
        uc.mem_write(va, code)
        esp = 0x18000
        uc.mem_write(esp + 0x108, BUF.to_bytes(4, "little"))
        uc.mem_write(esp + 0x10C, (2).to_bytes(4, "little"))
        uc.reg_write(UC_X86_REG_EAX, lo32)
        uc.reg_write(UC_X86_REG_EDX, 0)
        uc.emu_start(va, va + len(code))
        got = int.from_bytes(uc.mem_read(BUF + 2 * 8 + 0x798, 8), "little")
        mism += got != py_cdq_restore(lo32)
    report["loop_cdq_store"] = {"trials": trials, "mismatches": mism}
    total_mismatches += mism

    for region, reg_out, chain_py in (
        ("gosub_pint_chain", UC_X86_REG_EDX, py_chain_int_flt),
        ("gosub_pstr_chain", UC_X86_REG_ESI, py_chain_str),
        ("gosub_esp8_chain", UC_X86_REG_EDX, py_chain_esp8),
    ):
        mism = 0
        for _ in range(trials):
            p = rng.randrange(1 << 32)
            uc = fresh_uc()
            va, code = load(region)
            uc.mem_write(va, code)
            uc.reg_write(UC_X86_REG_EAX, p)
            uc.reg_write(UC_X86_REG_ECX, p)
            uc.reg_write(UC_X86_REG_EDI, (p + 1) & MASK32)
            uc.emu_start(va, va + len(code))
            mism += uc.reg_read(reg_out) != chain_py(p)
        report[region] = {"trials": trials, "mismatches": mism}
        total_mismatches += mism

    report["total_mismatches"] = total_mismatches
    return report


def bit_pattern_checks():
    checks = []
    h128 = struct.pack("<d", 1.28).hex()
    checks.append(
        {
            "name": "ieee754_double_1_28_le_bytes",
            "kind": "bit_pattern",
            "expected_hex": "7b14ae47e17af43f",
            "actual_hex": h128,
            "status": "pass" if h128 == "7b14ae47e17af43f" else "fail",
        }
    )
    h1 = struct.pack("<d", 1.0).hex()
    checks.append(
        {
            "name": "ieee754_double_1_0_le_bytes",
            "kind": "bit_pattern",
            "expected_hex": "000000000000f03f",
            "actual_hex": h1,
            "status": "pass" if h1 == "000000000000f03f" else "fail",
        }
    )
    fp = z3.simplify(z3.fpToIEEEBV(z3.FPVal(1.28, z3.Float64())))
    fp_ok = z3.is_bv_value(fp) and fp.as_long() == 0x3FF47AE147AE147B
    checks.append(
        {
            "name": "z3_fp_binary64_1_28_ieee_bits",
            "kind": "bit_pattern",
            "expected_hex": "3ff47ae147ae147b",
            "actual_hex": f"{fp.as_long():016x}" if z3.is_bv_value(fp) else "non-constant",
            "status": "pass" if fp_ok else "fail",
        }
    )
    wrong = "7b14ae47e17af440"
    checks.append(
        {
            "name": "ieee754_negative_control_wrong_bytes",
            "kind": "bit_pattern",
            "expected_hex": wrong,
            "actual_hex": h128,
            "status": "mismatch_detected" if h128 != wrong else "fail",
        }
    )
    return checks


def known_false_counterexamples():
    s = z3.BitVecs(" ".join(f"s{k}" for k in range(8)), 8)
    status, model = solve([], mc_u32(s) == closed_be(s), s)
    if status != "sat":
        raise CheckFailed("known_false: unrestricted big-endian claim was not refuted")
    vals = [model[f"s{k}"] for k in range(8)]
    if py_mc_u32(vals) == py_closed_u32_be(vals):
        raise CheckFailed("known_false: model does not refute the unrestricted big-endian claim in python")
    return [
        {
            "claim": "naive unrestricted claim: SCRIPTPOS u32 decode equals plain big-endian nibble assembly for ALL 8-bit bytes",
            "status": "sat",
            "model": model,
            "note": "intentional refutation: movsx sign extension and shl-28 truncation diverge from plain big-endian outside 'a'..'p'; equality holds only on the legal domain",
        }
    ]


def binary_checks(sdk_exe, game_exe):
    import pefile

    results = []
    for label, path in (("sdk", sdk_exe), ("game", game_exe)):
        if not path:
            continue
        pe = pefile.PE(str(path), fast_load=True)
        image_base = pe.OPTIONAL_HEADER.ImageBase
        if label == "sdk":
            for name, (va, code_hex) in sorted(EMBEDDED_CODE.items()):
                off = pe.get_offset_from_rva(va - image_base)
                actual = pe.__data__[off : off + len(bytes.fromhex(code_hex))].hex()
                results.append({"binary": label, "region": name, "va": f"0x{va:x}", "match": actual == code_hex})
        else:
            results.append({"binary": label, "note": "embedded regions are SDK VAs; game twin addresses differ and are not byte-compared here"})
    mismatches = [r for r in results if r.get("match") is False]
    if mismatches:
        raise CheckFailed(f"binary byte mismatches: {mismatches}")
    return results


PROPOSITIONS = {
    "scriptpos_val8_mc_vs_closed": prop_val8,
    "scriptpos_u32_k7_dec_vs_sub61": prop_u32_k7,
    "scriptpos_u32_exact_mc_vs_closed_8bit": prop_u32_exact,
    "scriptpos_u32_bigendian_on_legal_domain": prop_u32_be,
    "scriptpos_u16_exact_mc_vs_closed_8bit": prop_u16_exact,
    "scriptpos_u16_bigendian_on_legal_domain": prop_u16_be,
    "loop_counter_low32_cdq_signext": prop_loop_cdq,
    "gosub_pre_d_range_1_63": prop_gosub_p1,
    "gosub_pre_d_63_gives_64": prop_gosub_p2,
    "gosub_pre_d_threshold_unique": prop_gosub_p3,
    "gosub_ea_pint": lambda f: prop_gosub_ea("pint", f),
    "gosub_ea_pflt": lambda f: prop_gosub_ea("pflt", f),
    "gosub_ea_pstr": lambda f: prop_gosub_ea("pstr", f),
    "gosub_ea_flag": lambda f: prop_gosub_ea("flag", f),
    "blend_normal_opaque_scalar_head": prop_blend,
    "tag94_xor_i64": prop_tag94,
}


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Z3 SMT equivalence proofs for YU-RIS reverse-engineered formulas (no game binaries needed by default)."
    )
    parser.add_argument("--with-binaries", action="store_true", help="also byte-verify the embedded instruction regions against the SDK PE via pefile")
    parser.add_argument("--write-claims", action="store_true", help="also write the deterministic claims JSON to reverse/claims/smt_summary.json")
    parser.add_argument("--out", default=str(DEFAULT_OUT), help="results JSON path (default: reverse/.work/results/smt_summary.json)")
    parser.add_argument("--only", default=None, help="run only propositions whose name contains this substring")
    parser.add_argument("--sdk-exe", default=os.environ.get("YURIS_SDK_EXE"), help="path to yu-ris.exe (only used with --with-binaries)")
    parser.add_argument("--game-exe", default=os.environ.get("YURIS_GAME_EXE"), help="path to euphoriaHD.exe (only used with --with-binaries)")
    parser.add_argument(
        "--fault",
        default=os.environ.get("SMT_FAULT", ""),
        help="comma-separated deliberate faults for negative testing: 'val8_base' (or '1') changes the val8 closed-form base 0x61 to 0x62 in the MAIN claim so the proof returns sat and the script exits non-zero",
    )
    args = parser.parse_args(argv)

    faults = {f.strip() for f in args.fault.split(",") if f.strip()}
    if "1" in faults:
        faults.add("val8_base")

    records = []
    work_records = []
    failures = []
    for name, fn in PROPOSITIONS.items():
        if args.only and args.only not in name:
            continue
        record, elapsed_ms, ok = fn(faults)
        work_records.append(dict(record, elapsed_ms=elapsed_ms))
        records.append(record)
        status = record["status"]
        neg = record["negative_control_status"]
        line = f"{'OK' if ok else 'FAIL'} {name} status={status} neg={neg} ({elapsed_ms} ms)"
        print(line)
        if not ok:
            failures.append(name)

    bit_checks = bit_pattern_checks()
    for check in bit_checks:
        ok = check["status"] in ("pass", "mismatch_detected")
        print(f"{'OK' if ok else 'FAIL'} {check['name']} status={check['status']}")
        if not ok:
            failures.append(check["name"])

    known_false = known_false_counterexamples()

    uc_report = unicorn_spot_checks()
    uc_ok = uc_report["total_mismatches"] == 0
    print(f"{'OK' if uc_ok else 'FAIL'} unicorn_spot_checks total_mismatches={uc_report['total_mismatches']}")
    if not uc_ok:
        failures.append("unicorn_spot_checks")

    bin_report = []
    if args.with_binaries:
        bin_report = binary_checks(args.sdk_exe, args.game_exe)
        bin_ok = all(r.get("match", True) for r in bin_report)
        print(f"{'OK' if bin_ok else 'FAIL'} binary_checks regions={sum(1 for r in bin_report if 'match' in r)}")
        if not bin_ok:
            failures.append("binary_checks")

    enum_mismatches = sum(r.get("python_mismatches", 0) for r in records)
    summary = {
        "total_propositions": len(records),
        "unsat_count": sum(1 for r in records if r["status"] == "unsat"),
        "negative_control_sat_count": sum(1 for r in records if r["negative_control_status"] == "sat"),
        "python_enumeration_mismatches": enum_mismatches,
        "bit_pattern_checks_passed": sum(1 for c in bit_checks if c["status"] in ("pass", "mismatch_detected")),
        "all_passed": not failures,
    }

    claims_obj = {
        "propositions": records,
        "bit_pattern_checks": bit_checks,
        "known_false_claim_counterexamples": known_false,
        "x87_boundary_notes": X87_BOUNDARY_NOTES,
        "summary": summary,
    }
    work_obj = dict(claims_obj)
    work_obj["propositions"] = work_records
    work_obj["unicorn_spot_checks"] = uc_report
    if bin_report:
        work_obj["binary_checks"] = bin_report

    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(work_obj, sort_keys=True, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {out_path}")

    if args.write_claims:
        CLAIMS_OUT.parent.mkdir(parents=True, exist_ok=True)
        CLAIMS_OUT.write_text(json.dumps(claims_obj, sort_keys=True, indent=2) + "\n", encoding="utf-8")
        print(f"wrote {CLAIMS_OUT}")

    print(
        f"summary: {summary['unsat_count']}/{summary['total_propositions']} unsat, "
        f"{summary['negative_control_sat_count']} negative controls sat, "
        f"{summary['python_enumeration_mismatches']} python mismatches, "
        f"all_passed={summary['all_passed']}"
    )
    return 0 if not failures else 1


if __name__ == "__main__":
    sys.exit(main())
