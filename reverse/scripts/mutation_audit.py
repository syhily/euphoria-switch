"""Mutation audit driver for the yu-ris Unicorn probe suites.

Generates byte-level mutants of the reverse-engineered engine functions,
executes each mutant under a fresh mutation_probes.Harness, and classifies
the outcome. Mutants are pure functions of the PE image bytes, so results
are deterministic across runs.
"""

import argparse
import concurrent.futures
import json
import os
import struct
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import mutation_probes as mp
from mutation_probes import ProbeAssertionError

EXE_PATHS = {
    "sdk": os.environ.get("YURIS_SDK_EXE"),
    "game": os.environ.get("YURIS_GAME_EXE"),
}


def resolve_exe_paths(sdk_exe=None, game_exe=None):
    import paths

    sdk = sdk_exe or EXE_PATHS.get("sdk")
    game = game_exe or EXE_PATHS.get("game")
    if not sdk:
        sdk = str(paths.sdk_exe_path(verify=True))
    if not game:
        game = str(paths.game_exe_path(verify=True))
    return {"sdk": sdk, "game": game}

CLAIMS_PATH = os.path.join(
    os.path.dirname(os.path.abspath(__file__)), "..", "claims", "mutation_summary.json"
)

IMM_XOR1_MNEMONICS = {"cmp", "test", "add", "sub", "and", "or", "xor", "mov", "push"}
IMM_PLUS1_WHITELIST = {0x40, 0x106, 0x61, 0x64, 0xA, 0x1, 0xFFFFFFFF}

TAG_SITES = {
    "sdk": {
        "xor_lo": 0x41F796,
        "xor_hi": 0x41F79D,
        "mod_je": 0x41F53B,
        "mod_call": 0x41F54D,
        "mod_store_lo": 0x41F552,
        "mod_store_hi": 0x41F559,
        "mod_zero_lo": 0x41F564,
        "mod_zero_hi": 0x41F56B,
    },
    "game": {
        "xor_lo": 0x41FC7A,
        "xor_hi": 0x41FC81,
        "mod_je": 0x41FA1F,
        "mod_call": 0x41FA31,
        "mod_store_lo": 0x41FA36,
        "mod_store_hi": 0x41FA3D,
        "mod_zero_lo": 0x41FA48,
        "mod_zero_hi": 0x41FA4F,
    },
}

def _eq(entries):
    out = {}
    for builds, target, kind, sdk_eip, game_eip, reason in entries:
        for build, eip in (("sdk", sdk_eip), ("game", game_eip)):
            if build in builds:
                out[f"{build}/{target}/{kind}/{eip:06x}"] = reason
    return out


EQUIVALENTS = _eq([
    (("sdk", "game"), "ser", "imm_xor1", 0x44A798, 0x44BAEC,
     "magic memcpy length 8^1=9: the 9th byte is overwritten by the following mov [ebp+8],dl store, so the length change is unobservable"),
    (("sdk", "game"), "ser", "imm_xor1", 0x44AB26, 0x44BE7A,
     "encodes nibble of ret_scripts bits 16+: ret_scripts is a 16-bit ctx field, so the extracted value is always 0 and 0&0xf == 0&0xe"),
    (("sdk", "game"), "ser", "imm_xor1", 0x44AB49, 0x44BE9D,
     "encodes nibble of ret_scripts bits 16+: ret_scripts is a 16-bit ctx field, so the extracted value is always 0 and 0&0xf == 0&0xe"),
    (("sdk", "game"), "ser", "imm_xor1", 0x44B0DE, 0x44C432,
     "encodes nibble of path-length byte 3: script names are always shorter than 2^24, so the extracted value is always 0"),
    (("sdk", "game"), "ser", "imm_xor1", 0x44B10A, 0x44C45E,
     "encodes nibble of path-length byte 2: script names are always shorter than 65536, so the extracted value is always 0"),
    (("sdk",), "decoder_range", "disp_minus1", 0x420021, 0,
     "flag-2 stale arg_int load feeds only the kind dispatcher/failure reporter; no yscfg keyword has flag 2 with a nonzero kind, so the value is never observable"),
    (("sdk",), "decoder_range", "disp_plus1", 0x420021, 0,
     "flag-2 stale arg_int load feeds only the kind dispatcher/failure reporter; no yscfg keyword has flag 2 with a nonzero kind, so the value is never observable"),
    (("sdk",), "decoder_range", "disp_minus1", 0x420028, 0,
     "flag-2 stale arg_int load: same dead-value argument as 0x420021"),
    (("sdk",), "decoder_range", "disp_plus1", 0x420028, 0,
     "flag-2 stale arg_int load: same dead-value argument as 0x420021"),
    (("sdk",), "decoder_range", "disp_minus1", 0x420031, 0,
     "flag-3 stale arg_int load feeds only the kind dispatcher/failure reporter; no yscfg keyword has flag 3 with a nonzero kind, so the value is never observable"),
    (("sdk",), "decoder_range", "disp_plus1", 0x420031, 0,
     "flag-3 stale arg_int load: same dead-value argument as 0x420031"),
    (("sdk",), "decoder_range", "disp_minus1", 0x420038, 0,
     "flag-3 stale arg_int load: same dead-value argument as 0x420031"),
    (("sdk",), "decoder_range", "disp_plus1", 0x420038, 0,
     "flag-3 stale arg_int load: same dead-value argument as 0x420031"),
    (("game",), "decoder_range", "disp_minus1", 0, 0x420505,
     "flag-2 stale arg_int load feeds only the kind dispatcher/failure reporter; no yscfg keyword has flag 2 with a nonzero kind, so the value is never observable"),
    (("game",), "decoder_range", "disp_plus1", 0, 0x420505,
     "flag-2 stale arg_int load: same dead-value argument as 0x420505"),
    (("game",), "decoder_range", "disp_minus1", 0, 0x42050C,
     "flag-2 stale arg_int load: same dead-value argument as 0x420505"),
    (("game",), "decoder_range", "disp_plus1", 0, 0x42050C,
     "flag-2 stale arg_int load: same dead-value argument as 0x420505"),
    (("game",), "decoder_range", "disp_minus1", 0, 0x420515,
     "flag-3 stale arg_int load feeds only the kind dispatcher/failure reporter; no yscfg keyword has flag 3 with a nonzero kind, so the value is never observable"),
    (("game",), "decoder_range", "disp_plus1", 0, 0x420515,
     "flag-3 stale arg_int load: same dead-value argument as 0x420515"),
    (("game",), "decoder_range", "disp_minus1", 0, 0x42051C,
     "flag-3 stale arg_int load: same dead-value argument as 0x420515"),
    (("game",), "decoder_range", "disp_plus1", 0, 0x42051C,
     "flag-3 stale arg_int load: same dead-value argument as 0x420515"),
    (("sdk", "game"), "gosub", "imm_xor1", 0x43DE03, 0x43EADF,
     "argc==1 shortcut and the general pre-scan path converge to the same clear/assign sequence; verified by the augmented suite's sentinel run over depths 0..64"),
    (("sdk", "game"), "gosub", "imm_xor1", 0x43DE0C, 0x43EAE8,
     "pre-scan start 0xa^1=0xb only re-checks kw_table[11] a second time; all scan reads are side-effect free"),
    (("sdk", "game"), "gosub", "imm_xor1", 0x43DE35, 0x43EB11,
     "scan-miss fill bound 0xb^1=0xa: position 11 never matches a decoded kw, so both bounds produce the same cleared positions 1..10"),
    (("sdk", "game"), "gosub", "imm_xor1", 0x43DE3A, 0x43EB16,
     "eax is always >=2 here (scan miss: 0xb, scan hit: position+1 >= 2), so jle is never taken for either compare immediate"),
    (("sdk", "game"), "gosub", "imm_xor1", 0x43E1DD, 0x43EEB9,
     "unreachable: the only predecessor (jle after cmp eax,1 at the scan-exit) requires eax<=1, which cannot occur"),
    (("sdk", "game"), "gosub", "jcc_flip", 0x43DE2A, 0x43EB06,
     "pre-scan early-exit: the fill and tail-clear loops are position-uniform, so scan hit order does not change the final state"),
    (("sdk", "game"), "gosub", "jcc_flip", 0x43DE33, 0x43EB0F,
     "pre-scan loop-exit: same position-uniformity argument as the jne at the scan head"),
    (("sdk", "game"), "gosub", "jcc_flip", 0x43E0AA, 0x43ED86,
     "dead strlen: label_lookup immediately hashes the pointer via its own call; the computed length in edx is never read"),
    (("sdk", "game"), "gosub", "jcc_flip", 0x43E0B2, 0x43ED8E,
     "dead strlen loop branch: same dead-length argument as the paired je"),
    (("sdk", "game"), "gosub", "jcc_flip", 0x43E15F, 0x43EE3B,
     "script-id-equal skips the loader; the loader early-returns 1 when the script is already loaded, so the skip is a pure optimization"),
    (("sdk", "game"), "gosub", "jcc_flip", 0x43E1F6, 0x43EED2,
     "kw_table[0]==0 diverts to the argc==1 shortcut, which clears positions 1..10 exactly like the fall-through fill path"),
    (("sdk", "game"), "flow_depth", "imm_xor1", 0x440398, 0x441074,
     "unreachable: kind_tab[41] is all-zero in the yscfg schema, so the LOOP decoder call can never fail and this -1 return is dead"),
    (("sdk", "game"), "flow_depth", "disp_minus1", 0x44046A, 0x441146,
     "limit==0 check read: limit64[depth] was just stored 0, and disp-1 keeps the read inside that zero qword"),
    (("sdk", "game"), "flow_depth", "disp_minus1", 0x44047C, 0x441158,
     "counter64 high-dword clear: the body just stored counter=1 (high dword already 0), so the shifted store writes 0 to bytes that are already 0"),
    (("sdk", "game"), "flow_depth", "store_skip", 0x44047C, 0x441158,
     "counter64 high-dword clear is a no-op: the body just stored counter=1, high dword already 0"),
    (("sdk", "game"), "flow_depth", "disp_minus1", 0x440491, 0x44116D,
     "limit64 high-dword clear: the slot was just stored 0 (limit==0 path), and disp-1 keeps the store inside that zero qword"),
    (("sdk", "game"), "flow_depth", "store_skip", 0x440491, 0x44116D,
     "limit64 high-dword clear is a no-op: the slot was just stored 0 (limit==0 path)"),
    (("sdk", "game"), "flow_depth", "disp_plus1", 0x44048A, 0x441166,
     "limit64 low-dword clear: the slot was just stored 0 (limit==0 path), and disp+1 keeps the store inside that zero qword"),
    (("sdk", "game"), "flow_depth", "store_skip", 0x44048A, 0x441166,
     "limit64 low-dword clear is a no-op: the slot was just stored 0 (limit==0 path)"),
])

STORE_SKIP_TARGETS = {"deser", "gosub", "flow_depth"}


def one_insn(env, va):
    from capstone import Cs, CS_ARCH_X86, CS_MODE_32

    md = Cs(CS_ARCH_X86, CS_MODE_32)
    md.detail = True
    code = env.image[va - env.image_base:va - env.image_base + 16]
    insns = list(md.disasm(code, va, count=1))
    if not insns:
        raise ProbeAssertionError(f"{env.build}: cannot disassemble at {va:#x}")
    return insns[0]


def insn_uses_esp(insn):
    from capstone.x86 import X86_OP_MEM, X86_OP_REG, X86_REG_ESP

    for op in insn.operands:
        if op.type == X86_OP_REG and op.reg == X86_REG_ESP:
            return True
        if op.type == X86_OP_MEM and (op.mem.base == X86_REG_ESP or op.mem.index == X86_REG_ESP):
            return True
    return False


def insn_imm(insn):
    from capstone.x86 import X86_OP_IMM

    for op in insn.operands:
        if op.type == X86_OP_IMM:
            return op.imm
    return None


def insn_mem_write_disp(insn):
    from capstone import CS_AC_WRITE
    from capstone.x86 import X86_OP_MEM

    for op in insn.operands:
        if op.type == X86_OP_MEM and op.access & CS_AC_WRITE and op.mem.disp != 0:
            return op.mem.disp & 0xFFFFFFFF
    return None


def sized_le(value, size):
    return int(value & ((1 << (8 * size)) - 1)).to_bytes(size, "little")


class Mutant:
    __slots__ = ("target", "kind", "eip", "patch_va", "patch_data", "hooks")

    def __init__(self, target, kind, eip, patch_va=None, patch_data=None, hooks=None):
        self.target = target
        self.kind = kind
        self.eip = eip
        self.patch_va = patch_va
        self.patch_data = patch_data
        self.hooks = hooks

    @property
    def key(self):
        return f"{self.target}/{self.kind}/{self.eip:06x}"

    def task(self, build):
        return {
            "build": build,
            "target": self.target,
            "id": f"{build}/{self.key}",
            "patch_va": self.patch_va,
            "patch_hex": self.patch_data.hex() if self.patch_data is not None else None,
            "hooks": self.hooks,
        }


def decoder_extent_disps(env):
    from capstone.x86 import X86_OP_MEM

    disps = set()
    for entry, end in env.extents("decoder_range"):
        for insn in env.disasm(entry, end):
            for op in insn.operands:
                if op.type == X86_OP_MEM:
                    d = op.mem.disp & 0xFFFFFFFF
                    if 0x650000 <= d < 0x670000:
                        disps.add(d)
    return disps


def generic_mutants(env, target):
    if target not in mp.TARGET_EXTENTS:
        return []
    out = []
    if target == "decoder_range":
        disps = decoder_extent_disps(env)
    else:
        disps = mp.TARGET_DISP[target]
    seen = set()

    def add(kind, eip, patch_va=None, patch_data=None):
        k = (kind, eip, patch_va, patch_data)
        if k in seen:
            return
        seen.add(k)
        out.append(Mutant(target, kind, eip, patch_va, patch_data))

    for entry, end in env.extents(target):
        for insn in env.disasm(entry, end):
            eip = insn.address
            op0 = insn.opcode[0]
            if 0x70 <= op0 <= 0x7F:
                add("jcc_flip", eip, eip, bytes([op0 ^ 1]))
            elif op0 == 0x0F and 0x80 <= insn.opcode[1] <= 0x8F:
                add("jcc_flip", eip, eip + 1, bytes([insn.opcode[1] ^ 1]))
            if insn.mnemonic in IMM_XOR1_MNEMONICS and insn.imm_size in (1, 2, 4) and not insn_uses_esp(insn):
                imm = insn_imm(insn)
                if imm is not None:
                    add("imm_xor1", eip, eip + insn.imm_offset, sized_le(imm ^ 1, insn.imm_size))
                    if (
                        insn.mnemonic == "cmp"
                        and (imm & 0xFFFFFFFF) in IMM_PLUS1_WHITELIST
                    ):
                        add("imm_plus1", eip, eip + insn.imm_offset, sized_le(imm + 1, insn.imm_size))
            if insn.disp_size in (1, 2, 4) and (insn.disp & 0xFFFFFFFF) in disps:
                add("disp_plus1", eip, eip + insn.disp_offset, sized_le(insn.disp + 1, insn.disp_size))
                add("disp_minus1", eip, eip + insn.disp_offset, sized_le(insn.disp - 1, insn.disp_size))
    return out


def targeted_mutants(env, target):
    from capstone.x86 import X86_REG_EBP

    out = []

    def add(kind, eip, patch_va=None, patch_data=None, hooks=None):
        out.append(Mutant(target, kind, eip, patch_va, patch_data, hooks))

    if target == "reporter_stores":
        for eip in sorted(set(env.C["stop_store_eips"])):
            size = one_insn(env, eip).size
            add("const0", eip, hooks=[{"kind": "const_edx", "eip": eip, "value": 0}])
            add("const1", eip, hooks=[{"kind": "const_edx", "eip": eip, "value": 1}])
            add("store_skip", eip, hooks=[{"kind": "skip", "eip": eip, "size": size}])
            add("modrm_src", eip, eip + 1, bytes([env.image[eip + 1 - env.image_base] ^ 0x08]))
            add("int3", eip, eip, b"\xcc")
        return out

    if target == "tag_arith":
        sites = TAG_SITES[env.build]
        for name in ("xor_lo", "xor_hi"):
            eip = sites[name]
            size = one_insn(env, eip).size
            add(f"{name}_to_and", eip, eip, b"\x21")
            add(f"{name}_to_or", eip, eip, b"\x09")
            add(f"{name}_skip", eip, hooks=[{"kind": "skip", "eip": eip, "size": size}])
            add(f"{name}_int3", eip, eip, b"\xcc")
        je = sites["mod_je"]
        add("mod_je_flip", je, je, bytes([env.image[je - env.image_base] ^ 1]))
        add("mod_je_int3", je, je, b"\xcc")
        call = sites["mod_call"]
        add("mod_call_skip", call, hooks=[{"kind": "skip", "eip": call, "size": one_insn(env, call).size}])
        for name in ("mod_store_lo", "mod_store_hi", "mod_zero_lo", "mod_zero_hi"):
            eip = sites[name]
            size = one_insn(env, eip).size
            add(f"{name}_skip", eip, hooks=[{"kind": "skip", "eip": eip, "size": size}])
            add(f"{name}_int3", eip, eip, b"\xcc")
        return out

    if target in STORE_SKIP_TARGETS:
        disps = mp.TARGET_DISP[target]
        seen = set()
        for entry, end in env.extents(target):
            for insn in env.disasm(entry, end):
                d = insn_mem_write_disp(insn)
                if d is None or d not in disps:
                    continue
                if insn.address in seen:
                    continue
                seen.add(insn.address)
                add("store_skip", insn.address, hooks=[{"kind": "skip", "eip": insn.address, "size": insn.size}])
                add("int3", insn.address, insn.address, b"\xcc")
        return out

    if target == "ser":
        from capstone import CS_AC_WRITE
        from capstone.x86 import X86_OP_MEM

        picked = 0
        for entry, end in env.extents(target):
            for insn in env.disasm(entry, end):
                if picked >= 8:
                    break
                if insn.mnemonic != "mov":
                    continue
                op = insn.operands[0]
                if (
                    op.type == X86_OP_MEM
                    and op.access & CS_AC_WRITE
                    and op.size == 1
                    and (op.mem.base == X86_REG_EBP or op.mem.index == X86_REG_EBP)
                ):
                    add("store_skip", insn.address, hooks=[{"kind": "skip", "eip": insn.address, "size": insn.size}])
                    add("int3", insn.address, insn.address, b"\xcc")
                    picked += 1
        return out

    return []


def build_mutants(env, target):
    mutants = generic_mutants(env, target) + targeted_mutants(env, target)
    by_key = {}
    for m in mutants:
        by_key.setdefault(m.key, m)
    return [by_key[k] for k in sorted(by_key)]


_ENVS = {}


def worker_init(script_dir, exe_map=None):
    sys.path.insert(0, script_dir)
    if exe_map:
        EXE_PATHS.update(exe_map)


def worker_env(build):
    if build not in _ENVS:
        import mutation_probes as mp

        _ENVS[build] = mp.BuildEnv(build, EXE_PATHS[build])
    return _ENVS[build]


class MutantWallTimeout(Exception):
    pass


def _on_alarm(signum, frame):
    raise MutantWallTimeout("per-mutant wall timeout exceeded")


def run_task(task, mode):
    import signal
    import mutation_probes as mp

    env = worker_env(task["build"])
    patch = None
    if task["patch_va"] is not None:
        patch = (task["patch_va"], bytes.fromhex(task["patch_hex"]))
    wall_s = float(task.get("wall_timeout_s") or 10.0)
    use_signal = hasattr(signal, "setitimer") and threading_main()
    try:
        h = mp.Harness(env, patch=patch, code_hooks=task["hooks"])
    except Exception as e:
        return {"id": task["id"], "status": "killed_env", "detail": str(e)[:200]}
    if use_signal:
        signal.signal(signal.SIGALRM, _on_alarm)
        signal.setitimer(signal.ITIMER_REAL, wall_s)
    try:
        mp.run_suite(h, task["target"], mode)
    except mp.ProbeAssertionError as e:
        status = "killed_loop_bound" if h.capped else "killed_assertion"
        return {"id": task["id"], "status": status, "detail": str(e)[:200]}
    except MutantWallTimeout as e:
        return {"id": task["id"], "status": "timeout", "detail": str(e)}
    except Exception as e:
        return {"id": task["id"], "status": "killed_crash", "detail": repr(e)[:200]}
    finally:
        if use_signal:
            signal.setitimer(signal.ITIMER_REAL, 0)
    return {"id": task["id"], "status": "survived", "detail": ""}


def threading_main():
    import threading

    return threading.current_thread() is threading.main_thread()


STATUS_KEYS = (
    "killed_assertion",
    "killed_loop_bound",
    "killed_env",
    "killed_crash",
    "timeout",
    "survived",
    "equivalent",
    "equivalence_broken",
)


def empty_counts():
    return {k: 0 for k in STATUS_KEYS} | {
        "mutants": 0,
        "survived_non_equivalent": 0,
        "assertion_kill_bps": 0,
        "pure_assertion_kill_bps": 0,
        "detection_bps": 0,
    }


def add_counts(dst, src):
    for k in src:
        dst[k] = dst.get(k, 0) + src[k]


def finalize_counts(counts):
    non_equiv = counts["mutants"] - counts["equivalent"]
    kills = counts["killed_assertion"] + counts["killed_loop_bound"]
    all_kills = kills + counts["killed_crash"] + counts["killed_env"]
    counts["assertion_kill_bps"] = round(10000 * kills / non_equiv) if non_equiv else 10000
    counts["pure_assertion_kill_bps"] = round(10000 * counts["killed_assertion"] / non_equiv) if non_equiv else 10000
    counts["detection_bps"] = round(10000 * all_kills / non_equiv) if non_equiv else 10000


def summarize_target(records, target_prefix_list, equiv_map):
    counts = empty_counts()
    for mid in target_prefix_list:
        rec = records[mid]
        counts["mutants"] += 1
        if mid in equiv_map:
            if rec["status"] == "survived":
                counts["equivalent"] += 1
            else:
                counts["equivalence_broken"] += 1
            continue
        status = rec["status"] if rec["status"] in STATUS_KEYS else "killed_env"
        counts[status] += 1
        if status == "survived":
            counts["survived_non_equivalent"] += 1
    finalize_counts(counts)
    return counts


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--build", choices=("sdk", "game", "both"), default="both")
    ap.add_argument("--target", choices=sorted(mp.SUITES), default=None)
    ap.add_argument("--sdk-exe", default=None, help="path to yu-ris.exe (default: paths.py resolution)")
    ap.add_argument("--game-exe", default=None, help="path to euphoriaHD.exe (default: paths.py resolution)")
    ap.add_argument("--out", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".work", "mutation"))
    ap.add_argument("--write-claims", action="store_true")
    ap.add_argument("--dummy-suite", action="store_true")
    ap.add_argument("--budget", type=float, default=10.0, help="per-mutant wall timeout budget in seconds")
    ap.add_argument("--workers", type=int, default=min(24, os.cpu_count() or 4))
    ap.add_argument("--limit", type=int, default=0)
    ap.add_argument("--skip-baseline-mutants", action="store_true", help="skip running pre-augmentation baseline suite against mutants")
    ap.add_argument("--kill-bps-floor", type=int, default=9500)
    args = ap.parse_args()

    exe_map = resolve_exe_paths(args.sdk_exe, args.game_exe)
    EXE_PATHS.update(exe_map)

    builds = ("sdk", "game") if args.build == "both" else (args.build,)
    targets = (args.target,) if args.target else tuple(sorted(mp.SUITES))
    mode = "dummy" if args.dummy_suite else "augmented"
    out_dir = os.path.abspath(args.out)
    os.makedirs(out_dir, exist_ok=True)

    t0 = time.time()
    envs = {b: mp.BuildEnv(b, exe_map[b]) for b in builds}

    claims = {
        "schema": "yu-ris-mutation-audit/v1",
        "schema_version": 1,
        "suite_mode": mode,
        "kill_bps_floor": args.kill_bps_floor,
        "baseline_ok": True,
        "unmutated_baseline_passed": True,
        "count_cap": mp.Harness(envs[builds[0]]).count_cap,
        "per_mutant_wall_budget_s": args.budget,
        "loop_bound_rule": (
            "Unicorn emu_start runs with instruction budget count_cap (2,000,000 instructions); a mutant that exhausts count_cap "
            "instead of reaching the return sentinel sets h.capped and fails the probe completion/loop assertion, classified as "
            "killed_loop_bound (separate from killed_assertion and excluded from pure_assertion_kill_bps). Per-mutant wall timer budget "
            "(seconds) catches hook-time Python stalls and is classified as timeout (not counted as an assertion kill). killed_crash "
            "counts unexpected Unicorn exceptions/faults outside ProbeAssertionError."
        ),
        "builds": {},
        "equivalents": [],
        "survivors": [],
        "totals": empty_counts(),
    }

    baseline_failures = []
    for b in builds:
        for target in targets:
            h = mp.Harness(envs[b])
            try:
                mp.run_suite(h, target, "baseline" if mode == "augmented" else mode)
                if mode == "augmented":
                    mp.run_suite(mp.Harness(envs[b]), target, "augmented")
            except Exception as e:
                baseline_failures.append(f"{b}/{target}: {e}")
    if baseline_failures:
        claims["baseline_ok"] = False
        claims["unmutated_baseline_passed"] = False
        claims["baseline_failures"] = sorted(baseline_failures)
        if args.write_claims and not args.dummy_suite:
            write_claims(claims)
        print("baseline failures:", *baseline_failures, sep="\n  ", file=sys.stderr)
        return 2

    all_mutants = {}
    for b in builds:
        for target in targets:
            for m in build_mutants(envs[b], target):
                all_mutants[f"{b}/{m.key}"] = m
    tasks = [all_mutants[mid].task(mid.split("/", 1)[0]) for mid in sorted(all_mutants)]
    for t in tasks:
        t["wall_timeout_s"] = args.budget
    if args.limit:
        tasks = tasks[: args.limit]
    task_ids = {t["id"] for t in tasks}

    script_dir = os.path.dirname(os.path.abspath(__file__))

    def run_pool(run_mode):
        out = {}
        with concurrent.futures.ProcessPoolExecutor(
            max_workers=args.workers, initializer=worker_init, initargs=(script_dir, exe_map)
        ) as pool:
            futs = {pool.submit(run_task, task, run_mode): task for task in tasks}
            for fut in concurrent.futures.as_completed(futs):
                rec = fut.result()
                out[rec["id"]] = rec
        return out

    results = run_pool(mode)
    if args.dummy_suite:
        totals = empty_counts()
        for mid, rec in results.items():
            totals["mutants"] += 1
            if rec["status"] in STATUS_KEYS:
                totals[rec["status"]] += 1
                if rec["status"] == "survived":
                    totals["survived_non_equivalent"] += 1
        finalize_counts(totals)
        print(
            f"[dummy-suite] mutants={totals['mutants']} survived={totals['survived']} "
            f"killed_assertion={totals['killed_assertion']} pure_assertion_kill_bps={totals['pure_assertion_kill_bps']} "
            f"survived_non_equivalent={totals['survived_non_equivalent']}"
        )
        return 4 if totals["survived_non_equivalent"] > 0 else 0

    pre_results = {} if args.skip_baseline_mutants else run_pool("baseline")

    for b in builds:
        b_claim = {"targets": {}, "totals": empty_counts(), "pre_augmentation_totals": empty_counts()}
        for target in targets:
            mids = [f"{b}/{m.key}" for m in build_mutants(envs[b], target) if f"{b}/{m.key}" in task_ids]
            counts = summarize_target(results, mids, set(EQUIVALENTS))
            for mid in mids:
                rec = results[mid]
                if mid in EQUIVALENTS:
                    if rec["status"] == "survived":
                        claims["equivalents"].append({"id": mid, "reason": EQUIVALENTS[mid], "status": "equivalent_proven"})
                    else:
                        claims["survivors"].append({"id": mid, "status": "equivalence_broken", "detail": rec["detail"]})
                elif rec["status"] == "survived":
                    claims["survivors"].append({"id": mid, "status": "survived_non_equivalent", "detail": rec.get("detail", "")})
            b_claim["targets"][target] = counts
            add_counts(b_claim["totals"], counts)
            if pre_results:
                pre_counts = summarize_target(pre_results, mids, set(EQUIVALENTS))
                b_claim["targets"][target]["pre_augmentation"] = pre_counts
                add_counts(b_claim["pre_augmentation_totals"], pre_counts)
        finalize_counts(b_claim["totals"])
        finalize_counts(b_claim["pre_augmentation_totals"])
        claims["builds"][b] = b_claim
        add_counts(claims["totals"], b_claim["totals"])
    finalize_counts(claims["totals"])

    if pre_results:
        base_totals = empty_counts()
        for b in builds:
            add_counts(base_totals, claims["builds"][b]["pre_augmentation_totals"])
        finalize_counts(base_totals)
        claims["baseline_totals"] = base_totals
        claims["totals_baseline"] = base_totals
        examples = []
        pre_totals = base_totals
        for b in builds:
            for target in targets:
                pre_t = claims["builds"][b]["targets"][target].get("pre_augmentation", {})
                examples_pre_killed = pre_t.get("killed_assertion", 0)
                for mid, m in sorted(all_mutants.items()):
                    if not mid.startswith(f"{b}/{target}/") or mid not in task_ids or mid in EQUIVALENTS:
                        continue
                    pre_rec = pre_results.get(mid)
                    aug_rec = results.get(mid)
                    if pre_rec and aug_rec and pre_rec["status"] == "survived" and aug_rec["status"] == "killed_assertion":
                        env = envs[b]
                        orig = b""
                        if m.patch_va is not None and m.patch_data is not None:
                            orig = env.image[m.patch_va - env.image_base : m.patch_va - env.image_base + len(m.patch_data)]
                        examples.append({
                            "mutation_id": mid,
                            "build": b,
                            "target": target,
                            "function": target,
                            "operator": m.kind,
                            "eip": f"0x{m.eip:x}",
                            "original_bytes_hex": orig.hex(),
                            "mutated_bytes_hex": m.patch_data.hex() if m.patch_data is not None else "hook",
                            "pre_augmentation_result": "survived",
                            "augmented_result": aug_rec["status"],
                            "augmented_probe_failure": aug_rec.get("detail", "")[:200],
                        })
        examples.sort(key=lambda x: x["mutation_id"])
        claims["baseline_kill_examples"] = examples[:24]
        claims["baseline_survived_to_augmented_killed_total"] = sum(
            1 for mid in all_mutants
            if mid in task_ids and mid not in EQUIVALENTS
            and pre_results.get(mid, {}).get("status") == "survived"
            and results.get(mid, {}).get("status") in ("killed_assertion", "killed_loop_bound")
        )
    else:
        claims["baseline_totals"] = None
        claims["baseline_kill_examples"] = []

    claims["equivalents"].sort(key=lambda e: e["id"])
    claims["survivors"].sort(key=lambda e: e["id"])
    claims["survived_non_equivalent_remaining"] = [s for s in claims["survivors"] if s["status"] == "survived_non_equivalent"]
    claims["target_list"] = list(targets)

    for b in builds:
        lines = []
        for mid in sorted(results):
            if not mid.startswith(f"{b}/"):
                continue
            rec = results[mid]
            m = all_mutants[mid]
            orig = b""
            if m.patch_va is not None and m.patch_data is not None:
                orig = envs[b].image[m.patch_va - envs[b].image_base : m.patch_va - envs[b].image_base + len(m.patch_data)]
            lines.append(json.dumps({
                "mutation_id": mid,
                "build": b,
                "function": m.target,
                "operator": m.kind,
                "eip": f"0x{m.eip:x}",
                "original_bytes_hex": orig.hex(),
                "mutated_bytes_hex": m.patch_data.hex() if m.patch_data is not None else "hook",
                "status": rec["status"],
                "detail": rec["detail"],
            }, sort_keys=True))
        with open(os.path.join(out_dir, f"mutation_results_{b}.jsonl"), "w") as fh:
            fh.write("\n".join(lines) + "\n")

    if args.write_claims:
        write_claims(claims)

    wall = time.time() - t0
    t = claims["totals"]
    print(f"wall {wall:.1f}s workers={args.workers} mutants={t['mutants']}")
    if pre_results:
        bt = claims["baseline_totals"]
        print(f"[pre-augmentation total] mutants={bt['mutants']} killed_assertion={bt['killed_assertion']} survived_non_equiv={bt['survived_non_equivalent']} pure_kill_bps={bt['pure_assertion_kill_bps']} detection_bps={bt['detection_bps']}")
    for b in builds:
        bt = claims["builds"][b]["totals"]
        print(
            f"[{b}] mutants={bt['mutants']} killed_assertion={bt['killed_assertion']} "
            f"killed_loop_bound={bt['killed_loop_bound']} killed_env={bt['killed_env']} "
            f"killed_crash={bt['killed_crash']} timeout={bt['timeout']} survived={bt['survived']} equivalent={bt['equivalent']} "
            f"pure_kill_bps={bt['pure_assertion_kill_bps']} detection_bps={bt['detection_bps']}"
        )
    print(
        f"[total] kill_bps={t['assertion_kill_bps']} pure_kill_bps={t['pure_assertion_kill_bps']} survived_non_equivalent={t['survived_non_equivalent']} "
        f"equivalence_broken={t['equivalence_broken']}"
    )

    if t["survived_non_equivalent"] or t["equivalence_broken"] or t["assertion_kill_bps"] < args.kill_bps_floor:
        return 3
    return 0


def write_claims(claims):
    path = os.path.abspath(CLAIMS_PATH)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as fh:
        fh.write(json.dumps(claims, sort_keys=True, indent=2) + "\n")
    print(f"claims written: {path}")


if __name__ == "__main__":
    sys.exit(main())
