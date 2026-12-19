#!/usr/bin/env python3
"""Reusable Unicorn command-level harness with real variable store & expression evaluator.

`--game` on the command line of a suite script selects the game build (`euphoriaHD.exe`): the
harness extends the compositor twin and every address — evaluator table, CRT hooks, variable
store, IAT slot, dummy name tables — comes from the generated maps (`game_map`), including the
evaluator functions the matchers cannot pair (the float evaluator's body changed), which are
read from the game's own startup code (`game_map.startup_eval_table`). The string-evaluator
slots mirror the SDK harness's choice (every slot -> the string evaluator) so runs compare
like with like.
"""

import struct
import sys
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP
from common import EVIDENCE_ROOT

import json

GAME = "--game" in sys.argv
if GAME:
    import game_map
    from uc_compositor_game import Compositor
    from uc_cgact_game import G

    _table = game_map.startup_eval_table()
    EVAL_TABLE = [(_table[o][0], _table[o][2]) for o in sorted(_table) if o < 0x7E066C]
    STR_EVAL = _table[0x7E067C][2]
    VARS_SLOT, FREE_IAT = game_map.displacement(
        0x421911, 0x7E04CC
    ), game_map.indirect_call_slot(0x56D210)
    OP_NEW, OP_DELETE = game_map.game_function(0x4603D0), game_map.instruction(0x4603DE)
    ERROR_DIALOGS = tuple(G["errors"]) + tuple(
        game_map.displacement(0x429F19, a)
        for a in (0x45CB40, 0x45CB70, 0x45CB9C, 0x40CB98)
    )
    ERROR_LABELS = {
        game_map.displacement(0x429F19, a): f"{a:#x}"
        for a in (0x45CB40, 0x45CB70, 0x45CB9C, 0x40CB98)
    }
    ERROR_LABELS[G["errors"][0]] = "0x45cb10"
    GETPTD, BUF_ALLOC = game_map.call_target(0x466072), game_map.call_target(
        0x4632F2, 0x4616D5
    )
    PC, ARG_INT, LVALUE_A, LVALUE_B, ARG_STR, RESULT_FLAG = (
        G["pc"],
        G["arg_int"],
        G["lvalue_a"],
        G["lvalue_b"],
        G["arg_str"],
        game_map.displacement(0x41D2F8, 0x7981C0),
    )
    CMD_NAMES, KW_NAMES = G["cmd_names"], G["kw_names"]
else:
    from uc_compositor import Compositor

    EVAL_TABLE = [
        (0x7E0630, 0x41D890),
        (0x7E0634, 0x41D890),
        (0x7E0638, 0x41D8C0),
        (0x7E063C, 0x41D890),
        (0x7E0640, 0x41D8C0),
        (0x7E0644, 0x41D914),
        (0x7E0648, 0x41D914),
        (0x7E064C, 0x41D940),
        (0x7E0650, 0x41D914),
        (0x7E0654, 0x41D940),
        (0x7E0658, 0x41D940),
        (0x7E065C, 0x41D940),
        (0x7E0660, 0x41D940),
        (0x7E0664, 0x41D940),
    ]
    STR_EVAL = 0x41D85C
    VARS_SLOT, FREE_IAT = 0x7E04CC, 0x56D210
    OP_NEW, OP_DELETE = 0x4603D0, 0x4603DE
    ERROR_DIALOGS = (0x45CB10, 0x45CB40, 0x45CB70, 0x45CB9C, 0x40CB98)
    ERROR_LABELS = {}
    GETPTD, BUF_ALLOC = 0x466072, 0x4632F2
    PC, ARG_INT, LVALUE_A, LVALUE_B, ARG_STR, RESULT_FLAG = (
        0x7E04D8,
        0x660280,
        0x6605A0,
        0x660740,
        0x660B00,
        0x7981C0,
    )
    CMD_NAMES, KW_NAMES = 0x7E04E0, 0x7E04E4
STR_EVAL_SLOTS = (
    tuple(_table[0x7E0670][0] - 4 + 4 * i for i in range(5))
    if GAME
    else tuple(0x7E066C + i * 4 for i in range(5))
)

class CmdHarness(Compositor):
    def __init__(self):
        super().__init__()
        self._hook_addresses((OP_NEW, OP_DELETE, GETPTD, BUF_ALLOC) + ERROR_DIALOGS)
        self.VARS = self.alloc(0x8000, fill=0)
        self.PTD = self.alloc(0x100, fill=0)
        free_stub = 0x0F0003C0
        self.u.mem_write(free_stub, b"\xc2\x04\x00")
        self.e.p32(FREE_IAT, free_stub)
        self.e.p32(VARS_SLOT, self.VARS)
        self.errors = []
        for off, fn in EVAL_TABLE:
            self.e.p32(off, fn)
        for i, off in enumerate(STR_EVAL_SLOTS):
            self.e.p32(off, STR_EVAL if GAME else 0x41D85C)
        cmd_names = self.alloc(0x400, fill=0)
        kw_names = self.alloc(0x400, fill=0)
        dummy_s = self.alloc(16, fill=0)
        self.u.mem_write(dummy_s, b"CMD\x00")
        for i in range(128):
            self.e.p32(cmd_names + i * 4, dummy_s)
            self.e.p32(kw_names + i * 4, cmd_names)
        self.e.p32(CMD_NAMES, cmd_names)
        self.e.p32(KW_NAMES, kw_names)

    def _hook_code(self, u, a, size, ud):
        if a == OP_NEW:
            esp = u.reg_read(UC_X86_REG_ESP)
            n = self.r32(esp + 4)
            self._ret(self.alloc(n, fill=0))
            return
        if a == OP_DELETE:
            self._ret(0)
            return
        if a in ERROR_DIALOGS:
            esp = u.reg_read(UC_X86_REG_ESP)
            self.errors.append((ERROR_LABELS.get(a, hex(a)), self.r32(esp + 4)))
            self._ret(0)
            return
        if a == GETPTD:
            self._ret(self.PTD)
            return
        if a == BUF_ALLOC:
            esp = u.reg_read(UC_X86_REG_ESP)
            self._ret(self.alloc(max(self.r32(esp + 4), 1), fill=0))
            return
        super()._hook_code(u, a, size, ud)

    def decl_var(self, slot, vtype, dims=(), init=None):
        """Declare user variable in DAT_007e04cc[slot]: vtype 1=INT, 2=FLT, 3=STR."""
        desc = self.alloc(0x40, fill=0)
        self.u.mem_write(desc, bytes([vtype, len(dims)]))
        total = 1
        for i, d in enumerate(dims):
            self.e.p32(desc + 4 + i * 4, d)
            total *= d
        self.p64(desc + 0x28, total)
        if vtype == 1:
            buf = self.alloc(max(total, 1) * 8, fill=0)
            if init:
                for i in range(total):
                    value = init[i] if i < len(init) else init[0]
                    self.p64(buf + i * 8, value)
            self.e.p32(desc + 0x30, buf)
        elif vtype == 2:
            buf = self.alloc(max(total, 1) * 8, fill=0)
            if init:
                for i in range(total):
                    value = init[i] if i < len(init) else init[0]
                    self.u.mem_write(buf + i * 8, struct.pack("<d", value))
            self.e.p32(desc + 0x34, buf)
        elif vtype == 3:
            ptrs = self.alloc(max(total, 1) * 4, fill=0)
            caps = self.alloc(max(total, 1) * 2, fill=0)
            vals = init if init else [b""] * total
            for i in range(total):
                raw = vals[i] if i < len(vals) else vals[0]
                if isinstance(raw, str):
                    raw = raw.encode("cp932")
                cap = max(len(raw) + 1, 64)
                sb = self.alloc(cap, fill=0)
                self.u.mem_write(sb, raw + b"\x00")
                self.e.p32(ptrs + i * 4, sb)
                self.u.mem_write(caps + i * 2, struct.pack("<H", cap))
            self.e.p32(desc + 0x38, ptrs)
            self.e.p32(desc + 0x3C, caps)
        self.e.p32(self.VARS + slot * 4, desc)
        return desc

    def read_var(self, slot):
        desc = self.r32(self.VARS + slot * 4)
        vtype = self.u.mem_read(desc, 1)[0]
        ndims = self.u.mem_read(desc + 1, 1)[0]
        dims = [self.r32(desc + 4 + i * 4) for i in range(ndims)]
        total = self.i64(desc + 0x28)
        if vtype == 1:
            buf = self.r32(desc + 0x30)
            vals = [self.i64(buf + i * 8) for i in range(total)]
        elif vtype == 2:
            buf = self.r32(desc + 0x34)
            vals = [
                struct.unpack("<d", self.u.mem_read(buf + i * 8, 8))[0]
                for i in range(total)
            ]
        elif vtype == 3:
            ptrs = self.r32(desc + 0x38)
            vals = []
            for i in range(total):
                p = self.r32(ptrs + i * 4)
                vals.append(
                    bytes(self.u.mem_read(p, 512)).split(b"\x00")[0] if p else b""
                )
        else:
            vals = []
        return {"type": vtype, "dims": dims, "total": total, "values": vals}

    @staticmethod
    def pkt_var(slot, scope=0x40):
        return b"\x48\x03\x00" + bytes([scope]) + struct.pack("<H", slot)

    @staticmethod
    def pkt_int(v):
        return b"\x4c\x08\x00" + struct.pack("<q", v)

    @staticmethod
    def pkt_flt(v):
        return b"\x46\x08\x00" + struct.pack("<d", v)

    @staticmethod
    def pkt_str(b):
        if isinstance(b, str):
            b = b.encode("cp932")
        quoted = b'"' + b + b'"'
        return b"\x4d" + struct.pack("<H", len(quoted)) + quoted

    def run_handler(self, addr, cmd_id, args, kw_types=None):
        """
        Execute real handler `addr` (cmd_id 1-based) through real `0x41ff31`.
        args: list of (kw, raw_expr_bytes) or (kw, raw_expr_bytes, op_byte)
        kw_types: dict kw -> 0 (int/var) | 1 (str) | 2 (float)
        """
        kw_types = kw_types or {}
        recs = bytearray()
        expr = bytearray()
        for a in args:
            kw, raw = a[0], a[1]
            op = a[2] if len(a) > 2 else 0
            vtype = a[3] if len(a) > 3 else 0
            off = len(expr)
            expr += raw
            recs += struct.pack("<BBBBII", kw, 0, vtype, op, len(raw), off)
        self.u.mem_write(self.DATA + 0x100, b"\x00" * 0x100)
        for kw, typ in kw_types.items():
            self.u.mem_write(self.DATA + 0x100 + kw, bytes([typ]))
        table_id = game_map.game_command(cmd_id) if GAME else cmd_id
        self.e.p32(self.DATA + 0x500 + table_id * 4, self.DATA + 0x100)
        self.e.p32(self.DATA + 0x600 + table_id * 4, self.DATA + 0x200)
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801C, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000, bytes([len(args)]))
        self.e.p32(self.DATA + 0x4000, self.DATA + 0x2000)
        self.e.p32(self.CTX + 0x8010, 0)
        self.e.p32(PC, 0)
        raw_arg_str = bytes(self.u.mem_read(ARG_STR, 0x400))
        for slot in range(0x100):
            arg_str = int.from_bytes(raw_arg_str[slot * 4 : slot * 4 + 4], "little")
            if arg_str:
                self.free_block(arg_str)
        self.u.mem_write(ARG_INT, b"\x00" * 0x1000)
        self.u.mem_write(LVALUE_A, b"\x00" * 0x400)
        self.u.mem_write(LVALUE_B, b"\x00" * 0x400)
        self.u.mem_write(ARG_STR, b"\x00" * 0x400)
        self.u.mem_write(RESULT_FLAG, b"\x00")
        self.errors = []
        self.e.cdecl(addr, [])
        if getattr(self.e, "truncated", False):
            raise RuntimeError("instruction budget exhausted before the handler returned")
        return self.u.reg_read(UC_X86_REG_EAX)


def handler_for(sdk_handler):
    """A command handler's address on the selected build (the game's command table twin)."""
    if GAME:
        return game_map.handler(sdk_handler)
    return sdk_handler


def write_diff(stem, out, twins=None, skip_report_keys=()):
    """Write `<stem>_game.json` + `<stem>_game_diff.json` for a finished --game suite run:
    every top-level case compared leaf by leaf with the SDK run; `skip_report_keys` maps the
    cases the game run did not execute to the reason, recorded as skipped."""
    from evidence_io import EVIDENCE_ROOT as _EVID, check_mode_enabled
    sdk = json.loads(((_EVID / f"{stem}.json")).read_text(encoding="utf-8"))
    diffs = []

    def walk(path, a, b):
        if isinstance(a, dict) and isinstance(b, dict):
            for key in a:
                walk(f"{path}.{key}" if path else key, a[key], b[key])
        elif (
            isinstance(a, list)
            and isinstance(b, list)
            and len(a) == len(b)
            and any(isinstance(x, dict) for x in a)
        ):
            for i, (x, y) in enumerate(zip(a, b)):
                walk(f"{path}.{i}", x, y)
        elif a != b:
            diffs.append({"path": path, "sdk": a, "game": b})

    skipped = dict(skip_report_keys)
    compared = 0
    for key, value in out.items():
        if key in skipped:
            continue
        if key not in sdk:
            skipped[key] = (
                value.get("skipped", "absent from the SDK run")
                if isinstance(value, dict)
                else "absent from the SDK run"
            )
            continue
        if isinstance(sdk[key], dict) and set(sdk[key]) == {"skipped"}:
            skipped[key] = sdk[key]["skipped"]
            continue
        compared += 1
        walk(key, sdk[key], json.loads(json.dumps(value, ensure_ascii=False)))
    report = {
        key: (
            {"skipped": skipped[key]}
            if key in skipped
            else {
                "identical": sdk[key]
                == json.loads(json.dumps(value, ensure_ascii=False))
            }
        )
        for key, value in out.items()
    }
    report["identical_cases"] = sum(1 for r in report.values() if r.get("identical"))
    report["compared_cases"] = compared
    report["differing_leaves"] = len(diffs)
    report["leaves"] = diffs
    if twins:
        report["twins"] = {k: hex(v) for k, v in twins.items()}
    from evidence_io import emit_text
    emit_text(f"{stem}_game_diff.json", json.dumps(report, indent=1, ensure_ascii=False) + "\n")
    print(
        f"{stem} game vs sdk: {report['identical_cases']}/{compared} cases identical, {len(diffs)} differing leaves{f', {len(skipped)} skipped' if skipped else ''}"
    )
