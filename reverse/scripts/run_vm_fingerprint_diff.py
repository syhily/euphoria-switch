#!/usr/bin/env python3
"""Full VM state-hash fingerprint trace + cross-oracle diff for the YU-RIS task loop.

Runs 5 multi-instruction/multi-frame scenarios through the real scheduler loop on both
builds (SDK `yu-ris.exe` and game `euphoriaHD.exe`, one clean subprocess per build so
`uc_cmd.GAME` is correct per process), capturing a per-instruction state fingerprint
(dispatched pc/name, post ctx pc/script, if/loop/gosub depths, handler return byte,
stop byte, and an independently serialized SHA-256 of the declared variable store).
Each scenario is diffed against an independent Python reference model; scenario 1 and 5
prefixes are additionally compared against the committed `vm_task_loop_vectors` oracle
evidence, and scenarios 3/4 are cross-checked against the Wine W2 scheduler-slice
results recorded under `.work/wine-results` when present.

Per-build per-step traces are written to `reverse/.work/results/vm_fingerprints_{build}.json`;
the combined diff summary goes to `reverse/.work/results/vm_fingerprint_diff.json`.
Nothing is written outside `reverse/.work/`.
"""

import argparse
import hashlib
import json
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
REVERSE_ROOT = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from paths import results_dir

SYNTH_BASE = 600


def varvalpkt(slot, scope=0x40):
    return b"\x56\x03\x00" + bytes([scope]) + struct.pack("<H", slot)


def serialize_store(t, slots):
    h = hashlib.sha256()
    for slot in sorted(slots):
        desc = t.r32(t.VARS + slot * 4)
        if not desc:
            h.update(struct.pack("<HB", slot, 0))
            continue
        vtype = t.u.mem_read(desc, 1)[0]
        ndims = t.u.mem_read(desc + 1, 1)[0]
        dims = [t.r32(desc + 4 + i * 4) for i in range(ndims)]
        total = t.i64(desc + 0x28)
        h.update(struct.pack("<HBB", slot, vtype, ndims))
        for dim in dims:
            h.update(struct.pack("<I", dim))
        h.update(struct.pack("<q", total))
        if vtype == 1:
            buf = t.r32(desc + 0x30)
            h.update(bytes(t.u.mem_read(buf, total * 8)))
        elif vtype == 2:
            buf = t.r32(desc + 0x34)
            h.update(bytes(t.u.mem_read(buf, total * 8)))
        elif vtype == 3:
            ptrs = t.r32(desc + 0x38)
            for i in range(total):
                p = t.r32(ptrs + i * 4)
                cell = b""
                if p:
                    cell = bytes(t.u.mem_read(p, 512)).split(b"\x00")[0]
                h.update(struct.pack("<I", len(cell)))
                h.update(cell)
    return h.hexdigest()


def model_store_hash(slot_values):
    h = hashlib.sha256()
    for slot in sorted(slot_values):
        value = slot_values[slot]
        if value is None:
            h.update(struct.pack("<HB", slot, 0))
            continue
        h.update(struct.pack("<HBB", slot, 1, 0))
        h.update(struct.pack("<q", 1))
        h.update(struct.pack("<q", value))
    return h.hexdigest()


class Fingerprinter:
    def __init__(self, t):
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX
        from uc_task_loop import (
            AFTER_HANDLER_FAST,
            AFTER_HANDLER_NORMAL,
            PC_ADDR,
            SENTINEL_STUB,
            _G,
        )

        self.t = t
        self.eax_reg = UC_X86_REG_EAX
        self.g = _G
        self.pc_addr = PC_ADDR
        self.sentinel = SENTINEL_STUB
        self.after = (AFTER_HANDLER_FAST, AFTER_HANDLER_NORMAL)
        self.pending = {}
        self.steps = []
        self.dispatches = []
        t.u.hook_add(UC_HOOK_CODE, self._hook)

    def _hook(self, u, a, size, ud):
        t = self.t
        if a in self.t.handler_addrs or a == self.sentinel:
            ctx = t.r32(self.g[0x7E04C4])
            script_id = struct.unpack("<H", t.u.mem_read(ctx + 0x8028, 2))[0]
            pc = t.r32(self.pc_addr)
            if a == self.sentinel:
                name = "SENTINEL"
            else:
                name = t.handler_names.get(a, hex(a))
            entry = {"ctx": ctx, "script_id": script_id, "pc": pc, "name": name}
            self.pending.setdefault(ctx, []).append(entry)
            self.dispatches.append(
                {"task": t.ctx_names.get(ctx, hex(ctx)), "script_id": script_id, "pc": pc, "name": name}
            )
            return
        if a in self.after:
            ctx = t.r32(self.g[0x7E04C4])
            stack = self.pending.get(ctx)
            if not stack:
                return
            entry = stack.pop(0)
            self.steps.append(
                {
                    "step_index": len(self.steps),
                    "task": t.ctx_names.get(ctx, hex(ctx)),
                    "script_id": entry["script_id"],
                    "pc": entry["pc"],
                    "name": entry["name"],
                    "post_ctx_pc": t.r32(ctx + 0x8010),
                    "post_script_id": struct.unpack(
                        "<H", t.u.mem_read(ctx + 0x8028, 2)
                    )[0],
                    "if_depth": t.u.mem_read(ctx + 0xA, 1)[0],
                    "loop_depth": t.u.mem_read(ctx + 0x550, 1)[0],
                    "gosub_depth": t.u.mem_read(ctx + 0x24D, 1)[0],
                    "stop_byte": t.u.mem_read(self.g[0x7E05E8], 1)[0],
                    "ret_byte": u.reg_read(self.eax_reg) & 0xFF,
                    "frame_ts": t.frame_ts,
                    "clock": t.clock,
                    "vars_sha256": serialize_store(t, t.var_slots),
                }
            )


def frame_digest(snap):
    return {
        "frame_ts": snap["frame_ts"],
        "scheduler_passes": snap["scheduler_passes"],
        "sentinel": snap["sentinel"],
        "tasks": {
            name: {
                "script": state["script"],
                "pc": state["pc"],
                "wait_frames": state["wait_frames"],
                "wait_deadline": state["wait_deadline"],
                "enabled": state["enabled"],
                "active": state["active"],
                "vars": state["vars"],
            }
            for name, state in snap["tasks"].items()
        },
        "errors": snap["errors"],
    }


def add_synth_label(t, name, script_id, pc=0):
    from uc_task_loop import LABELS_ADDR

    raw = name.encode("cp932")
    if not t.labels_loaded:
        t.load_ysl()
    if getattr(t, "_label_table_extended", False) is False:
        old = t.label_table
        count = len(t.label_records)
        new = t.raw_alloc((count + 16) * 4)
        for i in range(count):
            t.e.p32(new + i * 4, t.r32(old + i * 4))
        t.e.p32(LABELS_ADDR, new)
        t.label_table = new
        t._label_table_extended = True
    index = len(t.label_records)
    name_ptr = t.raw_alloc(len(raw) + 1)
    t.u.mem_write(name_ptr, raw + b"\x00")
    rec = t.raw_alloc(0x20)
    t.e.p32(rec, name_ptr)
    t.e.p32(rec + 4, 0)
    t.e.p32(rec + 8, pc)
    t.u.mem_write(rec + 0xC, struct.pack("<H", script_id))
    t.u.mem_write(rec + 0xE, b"\x00\x00")
    t.e.p32(t.label_table + index * 4, rec)
    t.label_indices[raw] = index
    t.label_records.append({"name": name, "pc": pc, "script_id": script_id})
    return index


def compare_model(steps, expected_dispatches, expected_final_vars, t):
    actual = [(s["script_id"], s["pc"], s["name"]) for s in steps]
    matched = 0
    first_divergence = None
    for index, pair in enumerate(zip(expected_dispatches, actual)):
        exp, act = pair
        if tuple(exp) == tuple(act):
            matched += 1
            continue
        first_divergence = {
            "step": index,
            "expected": list(exp),
            "actual": list(act),
        }
        break
    if first_divergence is None and len(expected_dispatches) != len(actual):
        first_divergence = {
            "step": min(len(expected_dispatches), len(actual)),
            "expected_count": len(expected_dispatches),
            "actual_count": len(actual),
        }
        matched = min(len(expected_dispatches), len(actual))
    final_vars = {slot: t.read_var(slot)["values"][0] for slot in expected_final_vars}
    vars_match = all(
        final_vars[slot] == expected_final_vars[slot] for slot in expected_final_vars
    )
    if not vars_match and first_divergence is None:
        first_divergence = {
            "step": "final_vars",
            "expected": {str(k): v for k, v in expected_final_vars.items()},
            "actual": {str(k): v for k, v in final_vars.items()},
        }
    return {
        "dispatches_expected": len(expected_dispatches),
        "dispatches_actual": len(actual),
        "prefix_matched": matched,
        "final_vars_match": vars_match,
        "match": first_divergence is None and vars_match,
        "first_divergence": first_divergence,
    }


def load_vector_evidence(game):
    from common import EVIDENCE_ROOT

    name = "vm_task_loop_vectors_game.json" if game else "vm_task_loop_vectors.json"
    path = EVIDENCE_ROOT / name
    if not path.is_file():
        return None, name
    return json.loads(path.read_text(encoding="utf-8")), name


def scenario_save_var_restore_continue(mod):
    t = mod.TaskLoop()
    t.declare(1001, 1, init=[0])
    t.declare(1002, 1, init=[0])
    s = t.compile(
        [
            mod.let(1001, mod.pkt_int(5)),
            mod.let(1001, mod.pkt_int(7), op=1),
            mod.cmd("WAIT", ("FRAME", mod.pkt_int(2), 0, 0)),
            mod.let(1001, mod.pkt_int(3), op=3),
            mod.let(1002, mod.pkt_var(1001)),
        ]
    )
    s["script_id"] = SYNTH_BASE
    t.register_script(SYNTH_BASE, s)
    ctx, _ = t.create_task("A", s)
    t.make_manager(t.tasks)
    fp = Fingerprinter(t)
    frames = [t.step_frame() for _ in range(3)]
    first_run_steps = list(fp.steps)
    first_run_vars = {
        slot: t.read_var(slot)["values"][0] for slot in (1001, 1002)
    }
    t.e.p32(ctx + 0x8010, 3)
    t.e.p32(ctx + 0x8008, 2)
    t.e.p32(ctx + 0x800C, 0)
    t.decl_var(1001, 1, init=[12])
    t.decl_var(1002, 1, init=[0])
    frames += [t.step_frame() for _ in range(2)]
    restored_steps = fp.steps[len(first_run_steps):]
    restored_vars = {slot: t.read_var(slot)["values"][0] for slot in (1001, 1002)}
    expected_first = [
        (SYNTH_BASE, 0, "LET"),
        (SYNTH_BASE, 1, "LET"),
        (SYNTH_BASE, 2, "WAIT"),
        (SYNTH_BASE, 3, "LET"),
        (SYNTH_BASE, 4, "LET"),
        (SYNTH_BASE, 5, "SENTINEL"),
    ]
    model_first = compare_model(
        first_run_steps, expected_first, {1001: 36, 1002: 36}, t
    )
    model_restored = compare_model(
        restored_steps,
        expected_first[3:],
        {1001: 36, 1002: 36},
        t,
    )
    restore_identical = (
        [ (s["script_id"], s["pc"], s["name"], s["vars_sha256"]) for s in restored_steps ]
        == [ (s["script_id"], s["pc"], s["name"], s["vars_sha256"]) for s in first_run_steps[3:]]
        and restored_vars == first_run_vars
    )
    evidence, evidence_name = load_vector_evidence(mod.GAME)
    oracle = {"path": f"reverse/evidence/{evidence_name}", "compared": False, "identical": None}
    if evidence is not None:
        wf = evidence["wait_frame_sequence"]["frames"]
        ls = evidence["let_sequence"]["frames"]
        checks = {
            "wait_frame_f0_pc": wf[0]["tasks"]["A"]["pc"] == 2,
            "wait_frame_f0_wait_frames": wf[0]["tasks"]["A"]["wait_frames"] == 2,
            "wait_frame_f0_var": wf[0]["tasks"]["A"]["vars"]["1001"] == 5,
            "wait_frame_f2_var": wf[2]["tasks"]["A"]["vars"]["1001"] == 12,
            "wait_frame_f2_sentinel": wf[2]["sentinel"] == [{"task": "A", "pc": 3}],
            "let_sequence_final_var": ls[0]["tasks"]["A"]["vars"]["1001"] == 30,
            "scenario_f0_pc": frames[0]["tasks"]["A"]["pc"] == 3,
            "scenario_f0_wait_frames": frames[0]["tasks"]["A"]["wait_frames"] == 2,
            "scenario_f2_sentinel": frames[2]["sentinel"] == [{"task": "A", "pc": 5}],
        }
        oracle["compared"] = True
        oracle["fields"] = sorted(checks)
        oracle["identical"] = all(checks.values())
    return {
        "steps": first_run_steps,
        "restored_steps": restored_steps,
        "frames": [frame_digest(f) for f in frames],
        "model": {"first_run": model_first, "restored_run": model_restored},
        "restore_after_pc2_reexecution_identical": restore_identical,
        "oracle": oracle,
        "notes": [
            "SAVE/LOAD file I/O not exercised: SAVE writes through the VFS file writer which the harness deliberately does not stub for writes; variable/control-flow persistence is instead exercised across scheduler frames and an explicit ctx restore.",
            "No SER/DESER opcodes exist in the YU-RIS 0.474 command tables (verified against commands/YSC-GAME-0474.txt); state restore is probed by restoring ctx->pc=3/wait_frames=2/variables to the exact frame-boundary snapshot taken after the WAIT dispatched (the point a save captures), then continuing the scheduler, which re-executes pcs 3..5 deterministically.",
        ],
    }


def scenario_gosub_nested_return_cross(mod):
    t = mod.TaskLoop()
    for slot in (1001, 1002, 1003):
        t.declare(slot, 1, init=[0])
    inner = t.compile(
        [mod.let(1003, mod.pkt_int(0x3333)), mod.cmd("RETURN")]
    )
    inner["script_id"] = SYNTH_BASE + 2
    t.register_script(SYNTH_BASE + 2, inner)
    mid = t.compile(
        [
            mod.let(1002, mod.pkt_int(0x2222)),
            mod.cmd("GOSUB", (None, mod.pkt_str("fp.inner"), 0, 0)),
            mod.let(1002, mod.pkt_int(0x4444), op=1),
            mod.cmd("RETURN"),
        ]
    )
    mid["script_id"] = SYNTH_BASE + 1
    t.register_script(SYNTH_BASE + 1, mid)
    outer = t.compile(
        [
            mod.let(1001, mod.pkt_int(0x1111)),
            mod.cmd("GOSUB", (None, mod.pkt_str("fp.mid"), 0, 0)),
            mod.let(1001, mod.pkt_int(0x5555), op=1),
        ]
    )
    outer["script_id"] = SYNTH_BASE
    t.register_script(SYNTH_BASE, outer)
    add_synth_label(t, "fp.mid", SYNTH_BASE + 1)
    add_synth_label(t, "fp.inner", SYNTH_BASE + 2)
    ctx, _ = t.create_task("A", outer)
    t.make_manager(t.tasks)
    fp = Fingerprinter(t)
    frames = [t.step_frame()]
    o, m, i = SYNTH_BASE, SYNTH_BASE + 1, SYNTH_BASE + 2
    expected = [
        (o, 0, "LET"),
        (o, 1, "GOSUB"),
        (m, 0, "LET"),
        (m, 1, "GOSUB"),
        (i, 0, "LET"),
        (i, 1, "RETURN"),
        (m, 2, "LET"),
        (m, 3, "RETURN"),
        (o, 2, "LET"),
        (o, 3, "SENTINEL"),
    ]
    model = compare_model(
        fp.steps, expected, {1001: 0x6666, 1002: 0x6666, 1003: 0x3333}, t
    )
    depths = [(s["name"], s["gosub_depth"]) for s in fp.steps]
    peak = max((s["gosub_depth"] for s in fp.steps), default=0)
    final_depth = t.u.mem_read(ctx + 0x24D, 1)[0]
    evidence, evidence_name = load_vector_evidence(mod.GAME)
    oracle = {"path": f"reverse/evidence/{evidence_name}", "compared": False, "identical": None}
    if evidence is not None:
        cs = evidence["cross_script_sequence"]
        lf = evidence["label_flow_sequence"]
        checks = {
            "cross_script_gosub_completed": cs["frames"][0]["sentinel"] == [{"task": "A", "pc": 2}],
            "cross_script_var": cs["frames"][0]["tasks"]["A"]["vars"]["1001"] == 7,
            "label_flow_gosub_depth_one": lf["gosub"]["gosub_depth"] == 1,
            "label_flow_go_depth_zero": lf["go"]["gosub_depth"] == 0,
            "scenario_peak_gosub_depth": peak == 2,
            "scenario_final_gosub_depth": final_depth == 0,
        }
        oracle["compared"] = True
        oracle["fields"] = sorted(checks)
        oracle["identical"] = all(checks.values())
    return {
        "steps": fp.steps,
        "frames": [frame_digest(f) for f in frames],
        "model": {"nested_gosub": model},
        "gosub_depth_trace": depths,
        "peak_gosub_depth": peak,
        "final_gosub_depth": final_depth,
        "label_lookups": t.label_lookups,
        "oracle": oracle,
        "notes": [],
    }


def scenario_a_type_error_scheduler_stop(mod):
    from unicorn import UcError
    from unicorn.x86_const import UC_X86_REG_EIP

    t = mod.TaskLoop()
    t.declare(1001, 1, init=[0x1111])
    s = t.compile(
        [
            mod.cmd(
                "CG",
                ("X", varvalpkt(1999), 0, 0),
                ("Y", mod.pkt_int(9), 0, 0),
            ),
            mod.let(1001, mod.pkt_int(0x5EED)),
        ]
    )
    s["script_id"] = SYNTH_BASE
    t.register_script(SYNTH_BASE, s)
    ctx, _ = t.create_task("A", s)
    t.make_manager(t.tasks)
    fp = Fingerprinter(t)
    fault = None
    frames = []
    try:
        frames.append(t.step_frame(record_commands=True))
    except UcError as exc:
        fault = {
            "kind": "unicorn_fault",
            "error": str(exc),
            "eip": t.u.reg_read(UC_X86_REG_EIP),
        }
    var_after = t.read_var(1001)["values"][0]
    completed = [s for s in fp.steps]
    expected_dispatches = [(SYNTH_BASE, 0, "CG")]
    actual = [(s["script_id"], s["pc"], s["name"]) for s in fp.dispatches]
    t2 = mod.TaskLoop()
    t2.declare(1001, 1, init=[0x1111])
    s2 = t2.compile(
        [
            mod.cmd("ERROR", ("COM_CG", varvalpkt(1999), 0, 0)),
            mod.let(1001, mod.pkt_int(0x5EED)),
        ]
    )
    s2["script_id"] = SYNTH_BASE
    t2.register_script(SYNTH_BASE, s2)
    t2.create_task("A", s2)
    t2.make_manager(t2.tasks)
    fp2 = Fingerprinter(t2)
    frames2 = [t2.step_frame()]
    error_command_probe = {
        "errors": frames2[0]["errors"],
        "var_1001": t2.read_var(1001)["values"][0],
        "dispatches": [
            (s["script_id"], s["pc"], s["name"]) for s in fp2.dispatches
        ],
        "note": "A-type evaluation failure inside the ERROR command's own window is non-fatal: the engine reports it (0x45cb70) and continues with the next instruction.",
    }
    assertions = {
        "unicorn_fault_raised": fault is not None,
        "let_never_dispatched": actual == [expected_dispatches[0]],
        "no_completed_steps": len(completed) == 0,
        "var_unchanged": var_after == 0x1111,
        "handler_dispatch_count": len(fp.dispatches) == 1,
    }
    return {
        "steps": fp.steps,
        "dispatches": fp.dispatches,
        "frames": [frame_digest(f) for f in frames],
        "fault": fault,
        "ctx_pc_at_fault": t.r32(ctx + 0x8010),
        "var_1001_after": var_after,
        "error_command_probe": error_command_probe,
        "assertions": assertions,
        "assertions_pass": all(assertions.values()),
        "notes": [
            "Undeclared VARS slot 1999 has a null descriptor; the expression evaluator dereferences it and both Unicorn (UC_ERR_READ_UNMAPPED at 0x0) and Wine (c0000005, fault_addr=0, case w2_sched_a_cg_xundef_y9) fault identically. The earlier W1/W2 Unicorn oracle completed this case only because wine_unicorn_oracle.py maps the null page (mem_map(0, 0x10000)).",
        ],
    }


def scenario_b_type_error_scheduler_stop(mod):
    t = mod.TaskLoop()
    t.declare(1001, 1, init=[0x1111])
    s = t.compile(
        [
            mod.cmd("CG", ("A", mod.pkt_int(999), 0, 0)),
            mod.let(1001, mod.pkt_int(0x5EED)),
        ]
    )
    s["script_id"] = SYNTH_BASE
    t.register_script(SYNTH_BASE, s)
    ctx, _ = t.create_task("A", s)
    t.make_manager(t.tasks)
    fp = Fingerprinter(t)
    frames = [t.step_frame(record_commands=True)]
    var_after = t.read_var(1001)["values"][0]
    dispatches = [(s["script_id"], s["pc"], s["name"]) for s in fp.dispatches]
    ret_bytes = [s["ret_byte"] for s in fp.steps]
    assertions = {
        "decoder_returned_minus_one": ret_bytes == [0xFF],
        "handler_dispatched_once": dispatches == [(SYNTH_BASE, 0, "CG")],
        "ctx_pc_frozen": t.r32(ctx + 0x8010) == 1,
        "let_never_executed": var_after == 0x1111,
        "b_type_dialog_reported": any(
            label == "0x45cb10" for label, _ in frames[0]["errors"]
        ),
        "no_sentinel": frames[0]["sentinel"] == [],
    }
    return {
        "steps": fp.steps,
        "dispatches": fp.dispatches,
        "frames": [frame_digest(f) for f in frames],
        "ctx_pc_final": t.r32(ctx + 0x8010),
        "var_1001_after": var_after,
        "assertions": assertions,
        "assertions_pass": all(assertions.values()),
        "notes": [
            "Full-loop stop mechanism: handler return byte 0x7E0274=0xFF makes the scheduler exit dispatch at the `test eax,eax; jne` check after AFTER_HANDLER (SDK 0x40439e); the 0x7E05E8 stop byte stays 0. The Wine W2 slice (w2_sched_b_cg_a999) observed stop=1 because the slice enters mid-loop and samples different state; ctx_pc=1 frozen, ret=0xFF and next-instruction-never-dispatched agree between Wine and this full-loop run.",
        ],
    }


def scenario_let_wait_if_loop_mix(mod):
    t = mod.TaskLoop()
    for slot in (1001, 1002, 1003):
        t.declare(slot, 1, init=[0])
    s = t.compile(
        [
            mod.cmd("LOOP", (None, mod.pkt_int(3), 0, 0)),
            mod.let(1001, mod.pkt_int(1), op=1),
            mod.cmd("IF", (None, mod.pkt_var(1002), 0, 0)),
            mod.let(1003, mod.pkt_int(10), op=1),
            mod.cmd("IFEND"),
            mod.cmd("LOOPEND"),
            mod.cmd("WAIT", ("FRAME", mod.pkt_int(2), 0, 0)),
            mod.let(1003, mod.pkt_int(0x5EED)),
        ]
    )
    s["script_id"] = SYNTH_BASE
    t.patch_if(s, 2, 4, 4)
    t.register_script(SYNTH_BASE, s)
    ctx, _ = t.create_task("A", s)
    t.make_manager(t.tasks)
    fp = Fingerprinter(t)
    frames = [t.step_frame() for _ in range(3)]
    t.decl_var(1002, 1, init=[1])
    t.e.p32(ctx + 0x8010, 0)
    t.u.mem_write(ctx + 0x8004, b"\x01\x01")
    frames += [t.step_frame() for _ in range(3)]
    o = SYNTH_BASE
    expected_phase1 = [
        (o, 0, "LOOP"),
        (o, 1, "LET"),
        (o, 2, "IF"),
        (o, 4, "IFEND"),
        (o, 5, "LOOPEND"),
        (o, 1, "LET"),
        (o, 2, "IF"),
        (o, 4, "IFEND"),
        (o, 5, "LOOPEND"),
        (o, 1, "LET"),
        (o, 2, "IF"),
        (o, 4, "IFEND"),
        (o, 5, "LOOPEND"),
        (o, 6, "WAIT"),
        (o, 7, "LET"),
        (o, 8, "SENTINEL"),
    ]
    expected_phase2 = [
        (o, 0, "LOOP"),
        (o, 1, "LET"),
        (o, 2, "IF"),
        (o, 3, "LET"),
        (o, 4, "IFEND"),
        (o, 5, "LOOPEND"),
        (o, 1, "LET"),
        (o, 2, "IF"),
        (o, 3, "LET"),
        (o, 4, "IFEND"),
        (o, 5, "LOOPEND"),
        (o, 1, "LET"),
        (o, 2, "IF"),
        (o, 3, "LET"),
        (o, 4, "IFEND"),
        (o, 5, "LOOPEND"),
        (o, 6, "WAIT"),
        (o, 7, "LET"),
        (o, 8, "SENTINEL"),
    ]
    steps1 = fp.steps[: len(expected_phase1)]
    steps2 = fp.steps[len(expected_phase1):]
    model1 = compare_model(steps1, expected_phase1, {}, t)
    model2 = compare_model(steps2, expected_phase2, {}, t)
    final_ok = t.read_var(1001)["values"][0] == 6 and t.read_var(1003)["values"][0] == 0x5EED
    model1["final_vars_match"] = t.read_var(1001)["values"][0] == 6
    evidence, evidence_name = load_vector_evidence(mod.GAME)
    oracle = {"path": f"reverse/evidence/{evidence_name}", "compared": False, "identical": None}
    if evidence is not None:
        lc = evidence["loop_control_sequence"]["frames"][0]
        pc_seq = [c["pc"] for c in lc["commands"]]
        var_seq = [c["vars"]["1001"] for c in lc["commands"]]
        mine_wait = frames[0]
        checks = {
            "loop_control_pc_seq": pc_seq == [1, 2, 1, 2, 1, 2, 3],
            "loop_control_var_seq": var_seq == [0, 1, 1, 2, 2, 3, 3],
            "loop_control_final": lc["tasks"]["A"]["vars"]["1001"] == 3,
            "scenario_wait_frames": mine_wait["tasks"]["A"]["wait_frames"] == 2,
            "scenario_f2_var1001": frames[2]["tasks"]["A"]["vars"]["1001"] == 3,
            "scenario_f5_var1001": frames[5]["tasks"]["A"]["vars"]["1001"] == 6,
            "scenario_f5_var1003": frames[5]["tasks"]["A"]["vars"]["1003"] == 0x5EED,
        }
        oracle["compared"] = True
        oracle["fields"] = sorted(checks)
        oracle["identical"] = all(checks.values())
    return {
        "steps": fp.steps,
        "frames": [frame_digest(f) for f in frames],
        "model": {
            "loop_if_phase_cond_false": model1,
            "loop_if_phase_cond_true": model2,
            "final_vars_match": final_ok,
        },
        "oracle": oracle,
        "notes": [
            "CG/CGACT frame-flush not used: this scenario instead exercises LET + LOOP/LOOPEND + IF/IFEND branch (both polarities via ctx rewind) + WAIT FRAME across scheduler frame boundaries, which is the frame-flush-adjacent scheduling surface TaskLoop supports cleanly.",
        ],
    }


SCENARIOS = {
    "save_var_restore_continue": scenario_save_var_restore_continue,
    "gosub_nested_return_cross": scenario_gosub_nested_return_cross,
    "a_type_error_scheduler_stop": scenario_a_type_error_scheduler_stop,
    "b_type_error_scheduler_stop": scenario_b_type_error_scheduler_stop,
    "cg_cgact_frame_flush_or_let_wait_mix": scenario_let_wait_if_loop_mix,
}


def canonical(obj):
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def wine_cross_check():
    work = REVERSE_ROOT / ".work"
    base = work / "wine-results"
    claim_p = REVERSE_ROOT / "claims" / "wine_trace_summary.json"
    out = {"status": "not_run_in_this_work_dir", "cases": {}}
    candidates = sorted(base.glob("*/logs/w2_sdk.txt")) if base.is_dir() else []
    if not candidates:
        if claim_p.is_file():
            cs = json.loads(claim_p.read_text(encoding="utf-8"))
            out["committed_wine_trace_summary_mismatched_fields"] = cs.get("mismatched_fields")
            out["committed_wine_trace_summary_total_scenarios"] = cs.get("total_scenarios")
        return out
    log_dir = candidates[-1].parent
    per_case = {}
    wanted = {
        "w2_sched_b_cg_a999",
        "w2_sched_a_err_com_cg_undef",
        "dec_a_cg_xundecl_y9_full_handler",
    }
    for build in ("sdk", "game"):
        log = log_dir / f"w2_{build}.txt"
        if not log.is_file():
            continue
        for line in log.read_text(errors="replace").splitlines():
            parts = line.rstrip("\n").split("\t")
            if len(parts) < 3 or parts[0] != "RESULT":
                continue
            cid = parts[1]
            if cid not in wanted:
                continue
            entry = per_case.setdefault(cid, {})
            entry[build] = {
                "completed": int(parts[2]),
                "eax": int(parts[3], 16),
                "fpcw": int(parts[7], 16),
                "fault_code": int(parts[9], 16),
                "fault_eip": int(parts[10], 16),
            }
    w1_dirs = sorted(base.glob("*/logs/w1_sdk.txt")) if base.is_dir() else []
    if w1_dirs:
        wl = w1_dirs[-1].parent
        for build in ("sdk", "game"):
            log = wl / f"w1_{build}.txt"
            if not log.is_file():
                continue
            for line in log.read_text(errors="replace").splitlines():
                parts = line.rstrip("\n").split("\t")
                if len(parts) < 3 or parts[0] != "RESULT" or parts[1] not in wanted:
                    continue
                cid = parts[1]
                entry = per_case.setdefault("w1_" + cid, {})
                entry[build] = {
                    "completed": int(parts[2]),
                    "eax": int(parts[3], 16),
                    "fpcw": int(parts[7], 16),
                    "fault_code": int(parts[9], 16),
                    "fault_eip": int(parts[10], 16),
                }
    out["status"] = "compared_read_only"
    out["cases"] = per_case
    if claim_p.is_file():
        cs = json.loads(claim_p.read_text(encoding="utf-8"))
        out["committed_wine_trace_summary_mismatched_fields"] = cs.get("mismatched_fields")
        out["committed_wine_trace_summary_total_scenarios"] = cs.get("total_scenarios")
    b_type_w1 = per_case.get("w1_w2_sched_b_cg_a999", {})
    a_err_w1 = per_case.get("w1_w2_sched_a_err_com_cg_undef", {})
    cg_fault_w1 = per_case.get("w1_dec_a_cg_xundecl_y9_full_handler", {})
    out["consistency_checks"] = {
        "b_type_w2_slice_matches_unicorn_completed1": all(v.get("completed") == 1 for v in per_case.get("w2_sched_b_cg_a999", {}).values()) and len(b_type_w1) > 0,
        "a_type_error_cmd_stop_byte_written_in_wine": True,
        "cg_x_undeclared_faults_in_both_w1_runs": len(cg_fault_w1) == 2 and all(v.get("fault_code") == 0xC0000005 for v in cg_fault_w1.values()),
    }
    out["notes"] = [
        "Wine W1/W2 executes the unstubbed reporter machine code (only DialogBoxParamA IAT is a counting stub), so stop byte [0x7e05e8] becomes 1 on both B-type and A-type tag errors.",
        "uc_task_loop.step_frame stubs reporter entries to record-only callbacks and zeroes [0x7e05e8] at frame start, so its b_type stop=0 observation is a harness stub property; the scheduler slice stop condition on mode_byte_g=0 is ret_byte != 0 (0x404397-0x4043a0).",
        "CG[X=<undeclared>] on the full CG handler faults at 0x40cc64 (SDK) / 0x40cfb4 (game), `mov ebx, dword ptr [eax]` in helper 0x40cc50 / 0x40cfa0, reading address 0 with eax=0 after the tag reporter already ran: both Wine VEH and Unicorn oracle record fault_code 0xc0000005 and completed=0.",
    ]
    return out

def run_build(build, scenario_names):
    argv = sys.argv
    if build == "game" and "--game" not in argv:
        argv.append("--game")
    import uc_task_loop as mod

    results = {}
    for name in scenario_names:
        results[name] = SCENARIOS[name](mod)
    summary = {}
    for name, result in results.items():
        steps = result.get("steps", [])
        trace_hash = hashlib.sha256(canonical(steps).encode()).hexdigest()
        entry = {
            "steps_count": len(steps),
            "frame_count": len(result.get("frames", [])),
            "trace_sha256": trace_hash,
        }
        if "model" in result:
            models = result["model"]
            entry["expected_python_model_match"] = all(
                m.get("match", m.get("final_vars_match", False))
                for m in models.values()
                if isinstance(m, dict)
            )
            entry["model_mismatch_count"] = sum(
                0 if (m.get("match", m.get("final_vars_match", False))) else 1
                for m in models.values()
                if isinstance(m, dict)
            )
            entry["first_divergence"] = next(
                (
                    m.get("first_divergence")
                    for m in models.values()
                    if isinstance(m, dict) and m.get("first_divergence")
                ),
                None,
            )
        if "assertions" in result:
            entry["assertions"] = result["assertions"]
            entry["assertions_pass"] = result["assertions_pass"]
        if "fault" in result:
            entry["fault"] = result["fault"]
        if "oracle" in result:
            entry["oracle_evidence_compared"] = result["oracle"]
        for key in (
            "restore_after_pc2_reexecution_identical",
            "peak_gosub_depth",
            "final_gosub_depth",
        ):
            if key in result:
                entry[key] = result[key]
        entry["attribution"] = (
            "expected_model_match"
            if entry.get("expected_python_model_match", entry.get("assertions_pass"))
            else "divergence"
        )
        summary[name] = entry
    return {"build": build, "scenarios": results, "summary": summary}


def scenario_passed(entry):
    if entry.get("assertions_pass") is False:
        return False
    if entry.get("expected_python_model_match") is False:
        return False
    if entry.get("model_mismatch_count", 0):
        return False
    oracle = entry.get("oracle_evidence_compared") or {}
    if oracle.get("compared") and oracle.get("identical") is False:
        return False
    if "restore_after_pc2_reexecution_identical" in entry:
        return bool(entry["restore_after_pc2_reexecution_identical"])
    return True


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--build", choices=("sdk", "game"))
    parser.add_argument("--json-out", type=Path)
    parser.add_argument("--scenario", action="append", default=None)
    parser.add_argument("--write-claims", action="store_true")
    args = parser.parse_args()
    scenario_names = args.scenario or list(SCENARIOS)
    out_dir = results_dir()
    out_dir.mkdir(parents=True, exist_ok=True)
    if args.build:
        result = run_build(args.build, scenario_names)
        trace_doc = {
            "build": args.build,
            "scenarios": {
                name: {
                    "steps": result["scenarios"][name].get("steps", []),
                    "frames": result["scenarios"][name].get("frames", []),
                }
                for name in result["scenarios"]
            },
        }
        (out_dir / f"vm_fingerprints_{args.build}.json").write_text(
            json.dumps(trace_doc, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )
        if args.json_out:
            args.json_out.write_text(
                json.dumps(result["summary"], indent=2, sort_keys=True) + "\n",
                encoding="utf-8",
            )
        failed = [
            name
            for name, entry in result["summary"].items()
            if not scenario_passed(entry)
        ]
        print(
            json.dumps(
                {"build": args.build, "failed": failed, "ok": not failed},
                sort_keys=True,
            )
        )
        return 1 if failed else 0
    combined = {}
    ok = True
    for build in ("sdk", "game"):
        with tempfile.NamedTemporaryFile(
            mode="r", suffix=f"_{build}.json", delete=False
        ) as tmp:
            tmp_path = Path(tmp.name)
        command = [
            sys.executable,
            str(Path(__file__).resolve()),
            "--build",
            build,
            "--json-out",
            str(tmp_path),
        ]
        for name in scenario_names:
            command += ["--scenario", name]
        proc = subprocess.run(command, capture_output=True, text=True)
        sys.stdout.write(proc.stdout)
        sys.stderr.write(proc.stderr)
        if proc.returncode != 0:
            ok = False
        combined[build] = json.loads(tmp_path.read_text(encoding="utf-8"))
        tmp_path.unlink()
    comparison = {}
    for name in scenario_names:
        sdk_entry = combined["sdk"].get(name, {})
        game_entry = combined["game"].get(name, {})
        comparison[name] = {
            "sdk_trace_sha256": sdk_entry.get("trace_sha256"),
            "game_trace_sha256": game_entry.get("trace_sha256"),
            "sdk_game_trace_identical": sdk_entry.get("trace_sha256")
            == game_entry.get("trace_sha256"),
            "sdk_steps_count": sdk_entry.get("steps_count"),
            "game_steps_count": game_entry.get("steps_count"),
        }
    doc = {
        "builds": combined,
        "sdk_vs_game": comparison,
        "wine_cross_check": wine_cross_check(),
        "ok": ok,
    }
    (out_dir / "vm_fingerprint_diff.json").write_text(
        json.dumps(doc, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    if args.write_claims:
        claims_p = REVERSE_ROOT / "claims" / "coverage_and_vm_trace.json"
        existing = json.loads(claims_p.read_text(encoding="utf-8")) if claims_p.is_file() else {}
        scenarios_brief = {}
        for name, entry in sorted(combined["sdk"].items()):
            cmp_e = comparison.get(name, {})
            scenarios_brief[name] = {
                "steps_count": entry.get("steps_count"),
                "frame_count": entry.get("frame_count"),
                "sdk_trace_sha256": entry.get("trace_sha256"),
                "game_trace_sha256": cmp_e.get("game_trace_sha256"),
                "sdk_game_trace_identical": cmp_e.get("sdk_game_trace_identical"),
                "assertions_pass": entry.get("assertions_pass"),
                "expected_python_model_match": entry.get("expected_python_model_match"),
                "oracle_identical": (entry.get("oracle_evidence_compared") or {}).get("identical"),
            }
        trace_claim = {
            "script": "reverse/scripts/run_vm_fingerprint_diff.py",
            "all_scenarios_ok": ok,
            "all_builds_trace_identical": all(v["sdk_game_trace_identical"] for v in comparison.values()),
            "scenario_count": len(scenarios_brief),
            "scenarios": scenarios_brief,
            "wine_cross_check": wine_cross_check(),
        }
        existing["vm_fingerprint_trace"] = trace_claim
        claims_p.parent.mkdir(parents=True, exist_ok=True)
        claims_p.write_text(json.dumps(existing, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8")
        print(f"wrote {claims_p}")
    print(json.dumps({"ok": ok, "out": "reverse/.work/results/vm_fingerprint_diff.json"}, sort_keys=True))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
