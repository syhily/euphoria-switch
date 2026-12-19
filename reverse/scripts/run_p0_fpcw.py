#!/usr/bin/env python3
"""x87 control word of the running engine, static + Unicorn (RE-EUPHORIA.md §15.7).

Unicorn resets the x87 control word to 0: 24-bit precision control and every exception
unmasked. Under that word every x87 result of the SDK is rounded to float, `fsincos`
collapses sin(45) and cos(45) onto one value, and a pending unmasked exception can abort
the next FPU instruction. The real process never runs engine code with that word:

  WinMainCRTStartup -> __xi_a[0] (CRT FP initializer) -> _control87(_PC_53, _MCW_PC); fnclex
  library regions (shader compiler, COM media object) -> _controlfp(0, _MCW_PC) = _PC_64,
      saved and restored around their own code; CRT _CI* helpers force 53/64-bit internally
      and restore; nothing loads _PC_24 and there is no FNINIT outside the CRT.

So engine arithmetic is x87 with 53-bit (or 64-bit) precision control, i.e. IEEE double for
every value that lives in a `double`, which is what the Rust port implements. This suite
records the instruction inventory of both binaries, emulates the CRT helpers to read the
resulting control word, and shows the artifact on the evaluator and the rotation kernel.
"""

import json
import re
import struct
import sys

import pefile
from capstone import CS_ARCH_X86, CS_MODE_32, CS_OPT_SYNTAX_INTEL, Cs
from capstone.x86 import X86_OP_IMM, X86_OP_REG
from unicorn import UC_HOOK_CODE, UcError
from unicorn.x86_const import (
    UC_X86_REG_EAX,
    UC_X86_REG_EBX,
    UC_X86_REG_ESP,
    UC_X86_REG_FPCW,
    UC_X86_REG_FPSW,
    UC_X86_REG_FPTAG,
)

from common import EVIDENCE_ROOT, REVERSE_ROOT, SDK_EXE, X87_CW_RUNTIME, new_uc

from paths import game_exe_path as _game_exe_path
GAME_EXE = _game_exe_path(verify=False)
GAME = "--game" in sys.argv
if GAME:
    import game_map
    from uc_cgact_game import G

    FLOAT_EVAL = game_map.startup_eval_table()[0x7E064C][2]
    ROTATION = G["rotation"]
    ROT_PROBES = {
        game_map.instruction(0x434AFA): "fixed_point_sin",
        game_map.instruction(0x434B87): "corner_k0",
    }
else:
    from uc_kernels import Engine, rotation

    FLOAT_EVAL, ROTATION, ROT_PROBES = (
        0x41D940,
        0x434A64,
        {0x434AFA: "fixed_point_sin", 0x434B87: "corner_k0"},
    )
CW_INSTRUCTIONS = (
    "fldcw",
    "fninit",
    "fnclex",
    "fclex",
    "fnsave",
    "frstor",
    "fnstenv",
    "fldenv",
    "fnstcw",
    "fxsave",
    "fxrstor",
)
CONTROLFP_PROLOGUE = bytes.fromhex("8b44240825fffff7ff50ff742408e8")
PC53_HELPER = bytes.fromhex("6800000300" "6800000100" "e8")
FPCW_RESET = 0x037F
FPCW_UNICORN = 0x0000
PC_FIELD = 0x0300
PC_NAMES = {0: "_PC_64", 1: "_PC_53", 2: "_PC_24", 3: "reserved"}
WORDS = (
    ("unicorn_reset_word_0x0000", FPCW_UNICORN),
    ("crt_word_0x027f", X87_CW_RUNTIME),
    ("library_word_0x037f", FPCW_RESET),
)


class Image:
    """Bare PE image in Unicorn with a stack, a return trampoline and an IAT stub page."""

    def __init__(self, path):
        self.pe = pefile.PE(str(path), fast_load=True)
        self.base = self.pe.OPTIONAL_HEADER.ImageBase
        self.img = self.pe.get_memory_mapped_image()
        self.u = new_uc()
        self.u.mem_map(self.base, (len(self.img) + 0xFFF) & ~0xFFF)
        self.u.mem_write(self.base, self.img)
        self.STACK = 0x1000000
        self.RET = 0xF000000
        self.STUB = 0xF001000
        self.u.mem_map(self.STACK, 0x20000)
        self.u.mem_map(self.RET, 0x2000)
        self.u.mem_write(self.RET, b"\xc3")

    def cdecl(self, addr, args):
        esp = self.STACK + 0x1E000
        for a in reversed(args):
            esp -= 4
            self.u.mem_write(esp, struct.pack("<I", a & 0xFFFFFFFF))
        esp -= 4
        self.u.mem_write(esp, struct.pack("<I", self.RET))
        self.u.reg_write(UC_X86_REG_ESP, esp)
        self.u.emu_start(addr, self.RET, count=1000000)
        return self.u.reg_read(UC_X86_REG_EAX)

    def cw(self):
        return self.u.reg_read(UC_X86_REG_FPCW)

    def set_cw(self, value):
        self.u.reg_write(UC_X86_REG_FPCW, value)


def scan(path):
    pe = pefile.PE(str(path), fast_load=True)
    base = pe.OPTIONAL_HEADER.ImageBase
    img = pe.get_memory_mapped_image()
    text = next(s for s in pe.sections if s.Name.startswith(b".text"))
    va = base + text.VirtualAddress
    code = img[text.VirtualAddress : text.VirtualAddress + text.SizeOfRawData]
    md = Cs(CS_ARCH_X86, CS_MODE_32)
    md.syntax = CS_OPT_SYNTAX_INTEL
    md.detail = True
    md.skipdata = True
    insns = [i for i in md.disasm(code, va) if i.id != 0]
    pos_of = {ins.address: k for k, ins in enumerate(insns)}

    def section_of(a):
        for s in pe.sections:
            if (
                s.VirtualAddress
                <= a - base
                < s.VirtualAddress + max(s.Misc_VirtualSize, s.SizeOfRawData)
            ):
                return s.Name.rstrip(b"\0").decode()
        return "?"

    def read16(a):
        return struct.unpack_from("<H", img, a - base)[0]

    def read32(a):
        return struct.unpack_from("<I", img, a - base)[0]

    def imm_call(ins):
        return (
            ins.mnemonic == "call"
            and ins.operands
            and ins.operands[0].type == X86_OP_IMM
        )

    def callers_of(target):
        return [ins for ins in insns if imm_call(ins) and ins.operands[0].imm == target]

    def push_args(call):
        """The last two `push`es before a cdecl call (the one next to the call is the first argument);
        a register that an earlier `xor r,r` / `mov r,imm` in the same basic block zeroed is resolved.
        """
        k = pos_of[call.address] - 1
        pushes = []
        window = []
        while (
            k >= 0
            and call.address - insns[k].address <= 64
            and insns[k].mnemonic not in ("call", "ret", "jmp")
        ):
            p = insns[k]
            window.append(p)
            if p.mnemonic == "push" and p.operands:
                op = p.operands[0]
                if op.type == X86_OP_IMM:
                    pushes.append((len(window) - 1, "imm", op.imm & 0xFFFFFFFF, p))
                elif op.type == X86_OP_REG:
                    pushes.append((len(window) - 1, "reg", op.reg, p))
                else:
                    pushes.append((len(window) - 1, "mem", p.op_str, p))
            if len(pushes) == 2:
                break
            k -= 1
        if len(pushes) < 2:
            return None

        def resolve(entry):
            idx, kind, value, push = entry
            if kind == "imm":
                return value
            if kind == "mem":
                return f"mem:{value}"
            for q in reversed(window[:idx]):
                ops = q.operands
                if (
                    q.mnemonic == "xor"
                    and len(ops) == 2
                    and all(o.type == X86_OP_REG for o in ops)
                    and ops[0].reg == value
                    and ops[1].reg == value
                ):
                    return 0
                if (
                    q.mnemonic == "mov"
                    and len(ops) == 2
                    and ops[0].type == X86_OP_REG
                    and ops[0].reg == value
                    and ops[1].type == X86_OP_IMM
                ):
                    return ops[1].imm & 0xFFFFFFFF
                if (
                    q.mnemonic == "pop"
                    and ops
                    and ops[0].type == X86_OP_REG
                    and ops[0].reg == value
                ):
                    break
            return f"reg:{push.reg_name(value)}"

        return resolve(pushes[0]), resolve(pushes[1])

    out = {
        "image_base": hex(base),
        "text": [hex(va), hex(va + len(code))],
        "instructions": len(insns),
    }
    inventory = {}
    sites = {}
    fldcw_frame = 0
    fldcw_absolute = []
    for ins in insns:
        if ins.mnemonic not in CW_INSTRUCTIONS:
            continue
        inventory[ins.mnemonic] = inventory.get(ins.mnemonic, 0) + 1
        sites.setdefault(ins.mnemonic, []).append(hex(ins.address))
        if ins.mnemonic == "fldcw":
            m = re.fullmatch(r"word ptr \[(0x[0-9a-f]+)\]", ins.op_str)
            if m:
                target = int(m.group(1), 16)
                fldcw_absolute.append(
                    {
                        "at": hex(ins.address),
                        "word": hex(target),
                        "value": hex(read16(target)),
                        "section": section_of(target),
                    }
                )
            else:
                fldcw_frame += 1
    out["instruction_counts"] = inventory
    out["rare_instruction_sites"] = {
        m: sites[m]
        for m in (
            "fninit",
            "fxsave",
            "fxrstor",
            "fnsave",
            "frstor",
            "fnstenv",
            "fldenv",
            "fnclex",
            "fclex",
        )
        if m in sites
    }
    out["fldcw_frame_slot"] = fldcw_frame
    out["fldcw_absolute"] = fldcw_absolute
    out["state_resets"] = inventory.get("fninit", 0) + inventory.get("fxrstor", 0)
    out["paired_restores"] = {
        "fnsave": len(sites.get("fnsave", [])),
        "frstor": len(sites.get("frstor", [])),
        "fnstenv": len(sites.get("fnstenv", [])),
        "fldenv": len(sites.get("fldenv", [])),
    }
    assert (
        out["paired_restores"]["fnsave"] == out["paired_restores"]["frstor"]
        and out["paired_restores"]["fnstenv"] == out["paired_restores"]["fldenv"]
    )

    entries = []
    pos = code.find(CONTROLFP_PROLOGUE)
    while pos >= 0:
        entry = va + pos
        sites = []
        for call in callers_of(entry):
            site = {"at": hex(call.address), "section": section_of(call.address)}
            args = push_args(call)
            if args:
                new, mask = args
                site.update(
                    new=hex(new) if isinstance(new, int) else new,
                    mask=hex(mask) if isinstance(mask, int) else mask,
                )
                if isinstance(new, int) and mask & 0x30000:
                    site["precision_control"] = PC_NAMES[(new & mask) >> 16 & 3]
            sites.append(site)
        entries.append({"entry": hex(entry), "sites": sites})
        pos = code.find(CONTROLFP_PROLOGUE, pos + 1)
    out["controlfp_entries"] = entries
    out["pc24_sites"] = [
        s for e in entries for s in e["sites"] if s.get("precision_control") == "_PC_24"
    ]

    helper_pos = code.find(PC53_HELPER)
    assert helper_pos >= 0
    helper = va + helper_pos
    callers = callers_of(helper)
    assert len(callers) == 1
    leaf_call = callers[0]
    k = pos_of[leaf_call.address]
    while insns[k - 1].mnemonic not in ("ret", "int3"):
        k -= 1
    leaf = insns[k].address
    leaf_ops = [
        f"{i.mnemonic} {i.op_str}" for i in insns[k : pos_of[leaf_call.address] + 3]
    ]
    assert leaf_ops[-2].startswith("fnclex") and leaf_ops[-1].startswith(
        "ret"
    ), leaf_ops
    refs = []
    pat = struct.pack("<I", leaf)
    p = img.find(pat)
    while p >= 0:
        refs.append((base + p, section_of(base + p)))
        p = img.find(pat, p + 1)
    assert len(refs) == 1 and refs[0][1] == ".data", refs
    xi_a = refs[0][0]
    sig = b"\xa1" + struct.pack("<I", xi_a) + b"\x85\xc0\x74\x02\xff\xd0"
    assert code.find(sig) >= 0
    iat_slots = []
    wrapper = None
    for op in leaf_ops:
        if not op.startswith("call 0x") or int(op[5:], 16) == helper:
            continue
        candidate = int(op[5:], 16)
        slots = []
        for ins in insns[pos_of[candidate] : pos_of[candidate] + 16]:
            m = re.fullmatch(r"dword ptr \[(0x[0-9a-f]+)\]", ins.op_str)
            if ins.mnemonic == "call" and m:
                slots.append(int(m.group(1), 16))
            if ins.mnemonic == "ret" and slots:
                break
        if len(slots) >= 2:
            wrapper, iat_slots = candidate, slots[:2]
            break
    assert wrapper is not None, leaf_ops
    out["crt_fp_initializer"] = {
        "leaf": hex(leaf),
        "leaf_code": leaf_ops,
        "pc53_helper": hex(helper),
        "xi_a": hex(xi_a),
        "xi_table": [hex(read32(xi_a + 4 * k)) for k in range(3)],
        "startup_call": hex(va + code.find(sig) + 9),
        "processor_feature_probe": {
            "wrapper": hex(wrapper),
            "iat_slots": [hex(x) for x in iat_slots],
        },
    }
    return out


KERNEL32_STUBS = (b"\xb8\x01\x00\x00\x00\xc2\x04\x00", b"\x31\xc0\xc2\x08\x00")


def crt_initializer(image, leaf, iat_slots):
    """Run the CRT FP initializer leaf and read the control/status words it leaves behind."""
    for k, body in enumerate(KERNEL32_STUBS):
        stub = image.STUB + 16 * k
        image.u.mem_write(stub, body)
        image.u.mem_write(iat_slots[k], struct.pack("<I", stub))
    image.u.reg_write(UC_X86_REG_FPSW, 0)
    image.u.reg_write(UC_X86_REG_FPTAG, 0xFFFF)
    image.cdecl(leaf, [])
    fpsw = image.u.reg_read(UC_X86_REG_FPSW)
    assert fpsw & 0xFF == 0, hex(fpsw)
    return {
        "fpcw": hex(image.cw()),
        "fpcw_canonical": hex(canonical(image.cw())),
        "fpsw": hex(fpsw),
    }


def canonical(cw):
    """Control word with reserved bit 6 forced to 1 as FNINIT and real hardware leave it (0x037F/0x027F)."""
    return cw | 0x40


def controlfp_table(image, entry, pairs):
    table = {}
    for new, mask in sorted(pairs):
        image.set_cw(X87_CW_RUNTIME)
        image.cdecl(entry, [new, mask])
        table[f"{new:#x},{mask:#x}"] = hex(canonical(image.cw()))
    image.set_cw(X87_CW_RUNTIME)
    queried = image.cdecl(entry, [0, 0])
    image.set_cw(FPCW_RESET)
    image.cdecl(entry, [queried, 0xB001F])
    table["query_then_restore_0xb001f"] = {
        "queried": hex(queried),
        "fpcw": hex(canonical(image.cw())),
    }
    return table


EXPRESSIONS = {
    "0.1+0.2": (0.1, b"\x2b", 0.2),
    "123456789.0*1.0": (123456789.0, b"\x2a", 1.0),
    "1.0/3.0": (1.0, b"\x2f", 3.0),
    "-7.9-2.9": (-7.9, b"\x2d", 2.9),
    "0.1*0.2": (0.1, b"\x2a", 0.2),
    "123456789.0+1.0": (123456789.0, b"\x2b", 1.0),
}
OPERATORS = {
    b"\x2b": lambda a, b: a + b,
    b"\x2d": lambda a, b: a - b,
    b"\x2a": lambda a, b: a * b,
    b"\x2f": lambda a, b: a / b,
}


def expression_cases(cw):
    """The real float evaluator on postfix packets (operand, operand, operator) under one word."""
    from uc_cmd import CmdHarness

    harness = CmdHarness()
    harness.u.reg_write(UC_X86_REG_FPCW, cw)
    scratch = harness.alloc(16, fill=0)
    stub = harness.alloc(16, fill=0)
    harness.u.mem_write(stub, b"\xdd\x1d" + struct.pack("<I", scratch) + b"\xc3")
    out = {}
    for name, (a, op, b) in EXPRESSIONS.items():
        raw = (
            b"\x46\x08\x00"
            + struct.pack("<d", a)
            + b"\x46\x08\x00"
            + struct.pack("<d", b)
            + op
            + b"\x01\x00\x00"
        )
        try:
            harness.u.mem_write(harness.DATA + 0x1000, raw)
            harness.e.cdecl(FLOAT_EVAL, [harness.DATA + 0x1000, len(raw)])
            harness.e.cdecl(stub, [])
            out[name] = repr(struct.unpack("<d", harness.u.mem_read(scratch, 8))[0])
        except UcError as error:
            out[name] = f"UcError: {error}"
    return out


def rotation_case(cw):
    from uc_cmd import CmdHarness

    engine = CmdHarness()
    engine.u.reg_write(UC_X86_REG_FPCW, cw)
    probe = {}

    def hook(u, address, size, ud):
        if address in ROT_PROBES:
            if ROT_PROBES[address] == "fixed_point_sin":
                probe["fixed_point_sin"] = struct.unpack(
                    "<i", u.mem_read(u.reg_read(UC_X86_REG_ESP) + 0xC, 4)
                )[0]
            else:
                probe["corner_k0"] = struct.unpack(
                    "<i", struct.pack("<I", u.reg_read(UC_X86_REG_EAX) & 0xFFFFFFFF)
                )[0]

    engine.u.hook_add(UC_HOOK_CODE, hook)
    source = [(i + 1, i + 11, i + 21, i + 31) for i in range(16)]
    src, dst = engine.alloc(16 * 4, fill=0), engine.alloc(16 * 4, fill=0)
    engine.u.mem_write(src, b"".join(bytes(p) for p in source))
    engine.u.mem_write(dst, bytes([204]) * (16 * 4))
    engine.e.custom(ROTATION, dst, src, 4, [4, 4, 4, 45])
    pixels = [tuple(engine.u.mem_read(dst + i * 4, 4)) for i in range(16)]
    drawn = [
        i for i, p in enumerate(pixels) if p not in ((0, 0, 0, 0), (204, 204, 204, 204))
    ]
    return {
        "source_pixels_drawn": drawn,
        "zero_pixels": sum(1 for p in pixels if p == (0, 0, 0, 0)),
        **probe,
    }


def main():
    if GAME:
        main_game()
        return
    sdk = scan(SDK_EXE)
    game = scan(GAME_EXE)
    for binary in (sdk, game):
        assert binary["state_resets"] == 0, binary["state_resets"]
        assert binary["pc24_sites"] == [], binary["pc24_sites"]
        assert all(
            site["value"] == "0x27f" for site in binary["fldcw_absolute"]
        ), binary["fldcw_absolute"]
        assert (
            binary["fldcw_frame_slot"] + len(binary["fldcw_absolute"])
            == binary["instruction_counts"]["fldcw"]
        )
        pcs = sorted(
            {
                s["precision_control"]
                for e in binary["controlfp_entries"]
                for s in e["sites"]
                if "precision_control" in s
            }
        )
        assert "_PC_53" in pcs and "_PC_64" in pcs, pcs
    pairs = {(0xFFFFFFFF, 0x8001F)}
    for site in [
        s
        for e in sdk["controlfp_entries"] + game["controlfp_entries"]
        for s in e["sites"]
    ]:
        if (
            "new" in site
            and isinstance(site["new"], str)
            and site["new"].startswith("0x")
            and site["mask"].startswith("0x")
        ):
            pairs.add((int(site["new"], 16), int(site["mask"], 16)))

    sdk_image = Image(SDK_EXE)
    game_image = Image(GAME_EXE)
    controlfp = int(sdk["controlfp_entries"][0]["entry"], 16)
    dynamic = {
        "crt_fp_initializer_from_reset_word": crt_initializer(
            sdk_image,
            int(sdk["crt_fp_initializer"]["leaf"], 16),
            [
                int(x, 16)
                for x in sdk["crt_fp_initializer"]["processor_feature_probe"][
                    "iat_slots"
                ]
            ],
        ),
        "game_crt_fp_initializer_from_reset_word": crt_initializer(
            game_image,
            int(game["crt_fp_initializer"]["leaf"], 16),
            [
                int(x, 16)
                for x in game["crt_fp_initializer"]["processor_feature_probe"][
                    "iat_slots"
                ]
            ],
        ),
        "controlfp_from_0x027f": controlfp_table(sdk_image, controlfp, pairs),
        "expression_evaluator": {},
        "rotation_kernel_4x4_45": {},
    }
    for key in (
        "crt_fp_initializer_from_reset_word",
        "game_crt_fp_initializer_from_reset_word",
    ):
        assert dynamic[key]["fpcw_canonical"] == "0x27f", dynamic[key]
    sdk_leaf = int(sdk["crt_fp_initializer"]["leaf"], 16)
    sdk_iat = [
        int(x, 16)
        for x in sdk["crt_fp_initializer"]["processor_feature_probe"]["iat_slots"]
    ]
    for label, start in (
        ("from_reset_word", FPCW_RESET),
        ("from_unicorn_word", FPCW_UNICORN),
    ):
        image = Image(SDK_EXE)
        image.set_cw(start)
        image.u.reg_write(UC_X86_REG_FPSW, 0xFFFF)
        dynamic[f"crt_fp_initializer_{label}"] = crt_initializer(
            image, sdk_leaf, sdk_iat
        )
    assert dynamic["crt_fp_initializer_from_reset_word"]["fpcw_canonical"] == "0x27f"
    assert dynamic["crt_fp_initializer_from_unicorn_word"]["fpcw"] == "0x200"
    table = dynamic["controlfp_from_0x027f"]
    assert (
        table["0x0,0x30000"] == "0x37f" and table["0x10000,0x30000"] == "0x27f"
    ), table
    assert table["query_then_restore_0xb001f"]["fpcw"] == "0x27f", table
    assert all(int(v, 16) & PC_FIELD for k, v in table.items() if "," in k), table
    assert all(
        int(site["value"], 16) & PC_FIELD
        for site in sdk["fldcw_absolute"] + game["fldcw_absolute"]
    )

    expected = {name: OPERATORS[op](a, b) for name, (a, op, b) in EXPRESSIONS.items()}
    for label, cw in WORDS:
        values = expression_cases(cw)
        dynamic["expression_evaluator"][label] = values
        if cw != FPCW_UNICORN:
            assert {k: float(v) for k, v in values.items()} == expected, (label, values)
    artifact = dynamic["expression_evaluator"]["unicorn_reset_word_0x0000"]
    assert (
        float(artifact["0.1+0.2"])
        == struct.unpack("<f", struct.pack("<f", expected["0.1+0.2"]))[0]
    )
    assert float(artifact["123456789.0*1.0"]) == 123456792.0
    dynamic["expression_evaluator"]["ieee_double"] = {
        k: repr(v) for k, v in expected.items()
    }

    for label, cw in WORDS:
        dynamic["rotation_kernel_4x4_45"][label] = rotation_case(cw)
    rot = dynamic["rotation_kernel_4x4_45"]
    assert rot["unicorn_reset_word_0x0000"]["source_pixels_drawn"] == [], rot
    assert rot["crt_word_0x027f"] == rot["library_word_0x037f"], rot
    assert rot["crt_word_0x027f"]["source_pixels_drawn"] == [14], rot

    out = {
        "unicorn_default_fpcw": hex(new_uc().reg_read(UC_X86_REG_FPCW)),
        "harness_fpcw": hex(X87_CW_RUNTIME),
        "sdk_yu_ris_exe": sdk,
        "game_euphoriaHD_exe": game,
        "dynamic": dynamic,
    }
    dst = EVIDENCE_ROOT / "p0_fpcw_vectors.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(f"x87 control word vectors -> {dst}")


def main_game():
    """The dynamic part on the game build; the static inventory of both binaries is the SDK run's."""
    expected = {name: OPERATORS[op](a, b) for name, (a, op, b) in EXPRESSIONS.items()}
    dynamic = {
        "expression_evaluator": {},
        "rotation_kernel_4x4_45": {},
        "twins": {
            "float_evaluator": hex(FLOAT_EVAL),
            "rotation_kernel": hex(ROTATION),
            "rotation_probes": {hex(k): v for k, v in ROT_PROBES.items()},
        },
    }
    for label, cw in WORDS:
        dynamic["expression_evaluator"][label] = expression_cases(cw)
        if cw != FPCW_UNICORN:
            assert {
                k: float(v) for k, v in dynamic["expression_evaluator"][label].items()
            } == expected, (label, dynamic["expression_evaluator"][label])
    artifact = dynamic["expression_evaluator"]["unicorn_reset_word_0x0000"]
    assert (
        float(artifact["0.1+0.2"])
        == struct.unpack("<f", struct.pack("<f", expected["0.1+0.2"]))[0]
    )
    assert float(artifact["123456789.0*1.0"]) == 123456792.0
    dynamic["expression_evaluator"]["ieee_double"] = {
        k: repr(v) for k, v in expected.items()
    }
    for label, cw in WORDS:
        dynamic["rotation_kernel_4x4_45"][label] = rotation_case(cw)
    rot = dynamic["rotation_kernel_4x4_45"]
    assert rot["unicorn_reset_word_0x0000"]["source_pixels_drawn"] == [], rot
    assert rot["crt_word_0x027f"] == rot["library_word_0x037f"], rot
    assert rot["crt_word_0x027f"]["source_pixels_drawn"] == [14], rot
    out = {"game_euphoriaHD_exe": dynamic}
    with open(EVIDENCE_ROOT / "p0_fpcw_game.json", "w") as f:
        json.dump(out, f, indent=2)
    sdk = json.loads((EVIDENCE_ROOT / "p0_fpcw_vectors.json").read_text())["dynamic"]
    report = {
        section: {"identical": sdk[section] == json.loads(json.dumps(dynamic[section]))}
        for section in ("expression_evaluator", "rotation_kernel_4x4_45")
    }
    report["twins"] = dynamic["twins"]
    with open(EVIDENCE_ROOT / "p0_fpcw_game_diff.json", "w") as f:
        json.dump(report, f, indent=1)
    print(
        f"x87 control word vectors (game) -> {EVIDENCE_ROOT / 'p0_fpcw_game.json'}; identical: "
        + ", ".join(
            f"{k}={v['identical']}"
            for k, v in report.items()
            if isinstance(v, dict) and "identical" in v
        )
    )


if __name__ == "__main__":
    main()
