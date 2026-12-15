#!/usr/bin/env python3
"""P0 Unicorn vectors for the 0.474 control-flow and LET semantics that the merged
RE-EUPHORIA.md walkthrough corrected (§6, §15.3a):

  LOOPEND (0x440620)  only limit -1 is infinite; any other limit pops once counter >= limit,
                      so limit <= -2 runs the body exactly once; the continue path resets the IF
                      depth to the loop's entry snapshot, the pop path leaves it alone.
  IFBREAK / IFCONTINUE reset the LOOP depth to the target IF's entry snapshot.
  ELSE (0x439418)     conditional branch; IFBLEND (0x43e880) unconditional jump to ENDIF; neither pops.
  RETURN (0x444948)   without a GOSUB frame the task is unlinked (TASKEND helper 0x449f14), -1.
  LET (0x43ed98)      operator table 0x7e09f8 (int) / 0x7e0a1c (float): /= 0 and %= 0 write nothing;
                      float = += -= *= /= are IEEE double (x87 control word 0x027F, see
                      run_p0_fpcw.py); float %= &= |= ^= operate on both operands truncated to
                      int64 and a divisor that truncates to zero (0.1 %= 0.2) raises #DE.
"""
import json
import math
import struct
import sys

from unicorn import UC_HOOK_INTR
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP, UC_X86_REG_FPCW

from common import EVIDENCE_ROOT
from uc_cmd import GAME, handler_for, write_diff
if GAME:
    import game_map
    from uc_let_game import Flow, Let, LET_HANDLER
    # The LET operator tables as the game's own initialiser writes them; the TASKEND unlink
    # helper and the task-list pointers through the maps / the TASK handler's operands.
    OP_TABLE = game_map.startup_op_table()
    TASKEND = game_map.game_function(0x449F14)
    _tp = game_map.operand_pairs(0x4484F0, handler_for(0x4484F0), 0x1000)
    TASK_CUR, TASK_LIST = _tp[0x7E04C8][0], _tp[0x7E04BC][0]
    LOOPEND, IFBREAK, IFCONT, ELSE, IFBLEND, IFEND, RETURN = (handler_for(a) for a in (0x440620, 0x43E8C0, 0x43E948, 0x439418, 0x43E880, 0x43E9CC, 0x444948))
else:
    from uc_flow import Flow
    from uc_let import Let
    OP_TABLE, TASKEND, LET_HANDLER = None, 0x449F14, 0x43ED98
    TASK_CUR, TASK_LIST = 0x7E04C8, 0x7E04BC
    LOOPEND, IFBREAK, IFCONT, ELSE, IFBLEND, IFEND, RETURN = (0x440620, 0x43E8C0, 0x43E948, 0x439418, 0x43E880, 0x43E9CC, 0x444948)
SUFFIX = "_game" if GAME else ""

INT_OPS = (0x41F7C0, 0x41F810, 0x41F860, 0x41F8B0, 0x41F90C, 0x41F978, 0x41F9E4, 0x41FA34, 0x41FA84)
FLT_OPS = (0x41FAD4, 0x41FB24, 0x41FB70, 0x41FBBC, 0x41FC08, 0x41FC68, 0x41FD24, 0x41FDC8, 0x41FE6C)


def codes(f):
    """The engine error codes a probe recorded (the game harness stores (label, code) pairs)."""
    return [e[1] if isinstance(e, tuple) else e for e in f.errors]


class ProbeFlow(Flow):
    def __init__(self):
        super().__init__()
        self.errors = []
        self.unlinks = []
        if not GAME:
            # The engine-error reporters dereference the command / keyword name tables.
            cmd_names = self.DATA + 0x2A000
            kw_names = self.DATA + 0x2A400
            dummy = self.DATA + 0x2A800
            self.u.mem_write(cmd_names, b"\0" * 0x400)
            self.u.mem_write(kw_names, b"\0" * 0x400)
            self.u.mem_write(dummy, b"CMD\x00")
            for i in range(128):
                self.e.p32(cmd_names + i * 4, dummy)
                self.e.p32(kw_names + i * 4, cmd_names)
            self.e.p32(0x7E04E0, cmd_names)
            self.e.p32(0x7E04E4, kw_names)

    def _unlink(self, u, a):
        if a == TASKEND:  # TASKEND / frame-less RETURN: unlink the task node (node in EAX)
            self.unlinks.append(u.reg_read(UC_X86_REG_EAX))
            (self._ret if GAME else self.ret)(0)
            return True
        return False

    if GAME:
        def _hook_code(self, u, a, size, ud):
            if self._unlink(u, a):
                return
            super()._hook_code(u, a, size, ud)
    else:
        def code(self, u, a, s, d):
            if a in (0x45CB10, 0x45CB40, 0x45CB70, 0x45CB9C, 0x40CB98):
                esp = u.reg_read(UC_X86_REG_ESP)
                self.errors.append(self.r32(esp + 4))
                self.ret(0)
                return
            if self._unlink(u, a):
                return
            super().code(u, a, s, d)


class LetOps(Let):
    """LET on user variables with the real int (0x7e09f8) and float (0x7e0a1c) operator tables."""

    def __init__(self):
        super().__init__()
        if GAME:
            for _slot, (g_slot, _s_fn, g_fn) in OP_TABLE.items():
                self.e.p32(g_slot, g_fn)
        else:
            for i, fn in enumerate(INT_OPS):
                self.e.p32(0x7E09F8 + i * 4, fn)
            for i, fn in enumerate(FLT_OPS):
                self.e.p32(0x7E0A1C + i * 4, fn)
            # A float target evaluates the right-hand side through the float evaluator table
            # `*(0x7e0658 + type*4)` (0x41d940, result in st0).
            for off in (0x7E0658, 0x7E065C, 0x7E0660, 0x7E0664):
                self.e.p32(off, 0x41D940)
        self.slots = {}
        self.intr = []
        self.u.hook_add(UC_HOOK_INTR, self._intr)
    def _intr(self, u, intno, ud):
        self.intr.append((intno, hex(u.reg_read(UC_X86_REG_EIP))))

    def decl(self, slot, vtype, init):
        d = self.DATA + 0x30000 + (slot - 1100) * 0x40
        buf = self.DATA + 0x38000 + (slot - 1100) * 0x400
        self.u.mem_write(d, b"\0" * 0x40)
        self.u.mem_write(d, bytes([vtype, 0]))
        self.u.mem_write(d + 0x28, struct.pack("<q", 1))
        self.e.p32(self.vars + slot * 4, d)
        if vtype == 1:
            self.e.p32(d + 0x30, buf)
            self.u.mem_write(buf, struct.pack("<q", init))
        else:
            self.e.p32(d + 0x34, buf)
            self.u.mem_write(buf, struct.pack("<d", init))
        self.slots[slot] = (vtype, buf)

    def value(self, slot):
        vtype, buf = self.slots[slot]
        raw = bytes(self.u.mem_read(buf, 8))
        return struct.unpack("<q", raw)[0] if vtype == 1 else struct.unpack("<d", raw)[0]

    def run_op(self, slot, rhs, rhs_type, op):
        left = self.ref(slot)
        recs = bytearray()
        expr = bytearray()
        for raw, typ, o in ((left, 1, op), (rhs, rhs_type, 0)):
            off = len(expr)
            expr += raw
            recs += struct.pack("<BBBBII", 0, 0, typ, o, len(raw), off)
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801c, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000, b"\x02")
        self.e.p32(self.DATA + 0x4000, self.DATA + 0x2000)
        if GAME:
            from uc_cmd import PC

            self.e.p32(PC, 0)
        else:
            self.e.p32(0x7E04D8, 0)
            self.next_alloc = 0x14000000
        self.e.cdecl(LET_HANDLER, [])
        return self.u.reg_read(UC_X86_REG_EAX)


def case_loopend():
    out = {}
    # LOOP #1: body pc 0x101, end pc 0x3000, counter 1, IF-depth snapshot 3, current IF depth 7.
    for limit, expect_continue in ((-1, True), (3, True), (-2, False), (-3, False), (-100, False), (1, False), (0, False)):
        f = ProbeFlow()
        f.u.mem_write(f.CTX + 0x550, b"\x01")
        f.u.mem_write(f.CTX + 0x0A, b"\x07")
        f.u.mem_write(f.CTX + 0x551, b"\x03")
        f.e.p32(f.CTX + 0x594, 0x101)
        f.e.p32(f.CTX + 0x694, 0x3000)
        f.u.mem_write(f.CTX + 0x798, struct.pack("<q", 1))
        f.u.mem_write(f.CTX + 0x998, struct.pack("<q", limit))
        r = f.execute(LOOPEND, 44, [])
        s = f.state()
        s.update(
            counter=f.q64(f.CTX + 0x798),
            limit=f.q64(f.CTX + 0x998),
            body=f.r32(f.CTX + 0x594),
            ret=r,
        )
        if expect_continue:
            assert s == {"pc": 0x101, "if_depth": 3, "loop_depth": 1, "counter": 2, "limit": limit, "body": 0x101, "ret": 0}, s
        else:
            assert s == {"pc": 0x100, "if_depth": 7, "loop_depth": 0, "counter": 0, "limit": 0, "body": 0, "ret": 0}, s
        out[f"loopend_limit_{limit}_counter_1"] = s

    # counter 3 == limit 3 pops; counter 2 continues to 3.
    for counter, expect_continue in ((3, False), (2, True)):
        f = ProbeFlow()
        f.u.mem_write(f.CTX + 0x550, b"\x01")
        f.u.mem_write(f.CTX + 0x551, b"\x03")
        f.u.mem_write(f.CTX + 0x0A, b"\x03")
        f.e.p32(f.CTX + 0x594, 0x101)
        f.e.p32(f.CTX + 0x694, 0x3000)
        f.u.mem_write(f.CTX + 0x798, struct.pack("<q", counter))
        f.u.mem_write(f.CTX + 0x998, struct.pack("<q", 3))
        f.execute(LOOPEND, 44, [])
        s = f.state()
        s["counter"] = f.q64(f.CTX + 0x798)
        if expect_continue:
            assert s == {"pc": 0x101, "if_depth": 3, "loop_depth": 1, "counter": 3}, s
        else:
            assert s == {"pc": 0x100, "if_depth": 3, "loop_depth": 0, "counter": 0}, s
        out[f"loopend_limit_3_counter_{counter}"] = s
    return out


def case_if_break_else_blend():
    out = {}
    # IFBREAK n=2 from IF depth 3 with LOOP depth 7: loop depth becomes snapshot[2] = 5.
    for addr, cmd, name, want_pc, want_if in ((IFBREAK, 32, "ifbreak", 0x2222, 2), (IFCONT, 33, "ifcontinue", 0x1111, 1)):
        f = ProbeFlow()
        f.u.mem_write(f.CTX + 0x0A, b"\x03")
        f.u.mem_write(f.CTX + 0x550, b"\x07")
        f.u.mem_write(f.CTX + 0x0C, b"\x05")  # snapshot of IF #2
        f.e.p32(f.CTX + 0x150, 0x2222)  # endif_pc[2]
        f.e.p32(f.CTX + 0x50, 0x1111)  # if_pc[2]
        r = f.execute(addr, cmd, [(0, f.i64(2), 1, None)])
        s = f.state()
        assert s == {"pc": want_pc, "if_depth": want_if, "loop_depth": 5}, s
        out[f"{name}_n2"] = s

    # ELSE (cmd 11, 0x439418): two records [condition][else target]; nothing is popped.
    for cond, else_pc, want_pc in ((1, 0x2000, 0x100), (0, 0x2000, 0x2000), (0, 0, 0x3333), (-5, 0, 0x100 + 0)):
        if cond == -5:
            continue
        f = ProbeFlow()
        f.u.mem_write(f.CTX + 0x0A, b"\x03")
        f.e.p32(f.CTX + 0x154, 0x3333)  # endif_pc[3]
        r = f.execute(ELSE, 11, [(0, f.i64(cond), 1, None), (0, b"", 0, else_pc)])
        s = f.state()
        assert s == {"pc": want_pc, "if_depth": 3, "loop_depth": 0}, s
        out[f"else_cond_{cond}_target_{hex(else_pc)}"] = s
    # ELSE with argc 0 is a no-op.
    f = ProbeFlow()
    f.u.mem_write(f.CTX + 0x0A, b"\x03")
    r = f.execute(ELSE, 11, [])
    assert f.state() == {"pc": 0x100, "if_depth": 3, "loop_depth": 0} and r == 0
    out["else_no_args"] = f.state()

    # IFBLEND (cmd 31, 0x43e880): pc = endif_pc[depth], IF depth unchanged.
    f = ProbeFlow()
    f.u.mem_write(f.CTX + 0x0A, b"\x03")
    f.e.p32(f.CTX + 0x154, 0x3333)
    r = f.execute(IFBLEND, 31, [])
    assert r == 0 and f.state() == {"pc": 0x3333, "if_depth": 3, "loop_depth": 0}
    out["ifblend"] = f.state()
    f = ProbeFlow()
    r = f.execute(IFBLEND, 31, [])
    assert r == 0xFFFFFFFF and [hex(e) for e in codes(f)] == ["0x18bb4"]
    out["ifblend_depth0"] = {"ret": hex(r), "errors": [hex(e) for e in codes(f)]}

    # IFEND at depth 0 is an error path in this build too (0x43e9ef), not a silent pop.
    f = ProbeFlow()
    r = f.execute(IFEND, 34, [])
    out["ifend_depth0"] = {"ret": hex(r), "errors": [hex(e) for e in codes(f)], "unlinks": [hex(x) for x in f.unlinks]}
    return out


def case_return_without_frame():
    out = {}
    # ctx+8 == 0: the task node is unlinked through the TASKEND helper and -1 is returned.
    f = ProbeFlow()
    f.e.p32(TASK_CUR, 0x12345678)
    f.e.p32(TASK_LIST, f.DATA + 0x29000)
    f.u.mem_write(f.CTX + 0x08, b"\x00")
    r = f.execute(RETURN, 62, [])
    assert r == 0xFFFFFFFF and f.unlinks == [0x12345678], (hex(r), [hex(x) for x in f.unlinks])
    out["no_frame_task_unlinked"] = {"ret": hex(r), "unlinked_node": hex(f.unlinks[0])}
    # ctx+8 != 0: engine error, no unlink.
    f = ProbeFlow()
    f.e.p32(TASK_CUR, 0x12345678)
    f.e.p32(TASK_LIST, f.DATA + 0x29000)
    f.u.mem_write(f.CTX + 0x08, b"\x01")
    r = f.execute(RETURN, 62, [])
    out["no_frame_ctx8_set"] = {"ret": hex(r), "errors": [hex(e) for e in codes(f)], "unlinks": [hex(x) for x in f.unlinks]}
    # With a frame the task stays linked and the IF/LOOP depths are not restored.
    f = ProbeFlow()
    f.e.p32(TASK_CUR, 0x12345678)
    f.e.p32(TASK_LIST, f.DATA + 0x29000)
    f.u.mem_write(f.CTX + 0x24D, b"\x01")
    f.e.p32(f.CTX + 0x2D0, 0x2222)
    f.u.mem_write(f.CTX + 0x3D0, b"\x02\x00")
    f.u.mem_write(f.CTX + 0x8028, b"\x02\x00")
    f.u.mem_write(f.CTX + 0x0A, b"\x07")
    f.u.mem_write(f.CTX + 0x550, b"\x08")
    f.execute(RETURN, 62, [])
    assert f.state() == {"pc": 0x2222, "if_depth": 7, "loop_depth": 8} and not f.unlinks
    out["with_frame_depths_kept"] = dict(f.state(), unlinked=False)
    return out


def case_let_ops():
    out = {"int": {}, "float": {}, "int_target_float_rhs": {}}
    names = {0: "=", 1: "+=", 2: "-=", 3: "*=", 4: "/=", 5: "%=", 6: "&=", 7: "|=", 8: "^="}
    for op in range(9):
        row = {}
        for init, rhs in ((100, 7), (100, 0), (100, -3), (-7, 2), (13, -1)):
            l = LetOps()
            l.decl(1100, 1, init)
            r = l.run_op(1100, l.rhs_int(rhs), 1, op)
            row[f"{init} {names[op]} {rhs}"] = {"value": l.value(1100), "ret": r}
        out["int"][names[op]] = row
    def i64(v):
        return (v + (1 << 63)) % (1 << 64) - (1 << 63)

    def ref(op, a, b):
        # Plain int64 operator semantics; a zero divisor writes nothing (0x41f90c / 0x41f978).
        if op in (4, 5) and b == 0:
            return a
        q = abs(a) // abs(b) if b else 0
        r = abs(a) - q * abs(b) if b else 0
        return {
            0: lambda: b,
            1: lambda: i64(a + b),
            2: lambda: i64(a - b),
            3: lambda: i64(a * b),
            4: lambda: i64(-q if (a < 0) != (b < 0) else q),
            5: lambda: i64(-r if a < 0 else r),
            6: lambda: a & b,
            7: lambda: a | b,
            8: lambda: a ^ b,
        }[op]()

    for op in range(9):
        for init, rhs in ((100, 7), (100, 0), (100, -3), (-7, 2), (13, -1)):
            got = out["int"][names[op]][f"{init} {names[op]} {rhs}"]["value"]
            assert got == ref(op, init, rhs), (names[op], init, rhs, got, ref(op, init, rhs))
    # Float targets (table 0x7e0a1c) under the real x87 control word: = += -= *= /= are IEEE
    # double; %= &= |= ^= are int64 operations on both operands truncated toward zero, stored as
    # double. A zero divisor (the double, before truncation) writes nothing for /= and %=; a
    # divisor that truncates to zero (0.1 %= 0.2) reaches `idiv` and raises #DE (int 0).
    float_pairs = (
        (100.5, 7.0), (100.5, 0.0), (7.5, 2.5), (-7.9, 2.9), (1.0, 4.0), (-7.9, -2.9), (0.1, 0.2),
        (123456789.0, 1.0), (5.0, -3.0), (-5.0, -3.0), (2.5, 7.0), (-2.5, 7.0), (10000000000.0, 7.0),
    )

    def ref_float(op, a, b):
        if op in (4, 5) and b == 0.0:
            return a
        if op == 5 and math.trunc(b) == 0:
            return "fault"
        if op <= 4:
            return {0: lambda: b, 1: lambda: a + b, 2: lambda: a - b, 3: lambda: a * b, 4: lambda: a / b}[op]()
        ta, tb = math.trunc(a), math.trunc(b)
        return float(i64({5: lambda: ta - int(ta / tb) * tb, 6: lambda: ta & tb, 7: lambda: ta | tb, 8: lambda: ta ^ tb}[op]()))

    for op in range(9):
        row = {}
        for init, rhs in float_pairs:
            l = LetOps()
            l.decl(1101, 2, init)
            l.intr.clear()
            r = l.run_op(1101, l.rhs_float(rhs), 2, op)
            entry = {"value": l.value(1101), "ret": r}
            if l.intr:
                # The intr hook receives the fault; without a handler the process would die here.
                entry = {"fault": list(l.intr), "value": l.value(1101)}
            row[f"{init} {names[op]} {rhs}"] = entry
        out["float"][names[op]] = row
    for op in range(9):
        for init, rhs in float_pairs:
            got = out["float"][names[op]][f"{init} {names[op]} {rhs}"]
            want = ref_float(op, init, rhs)
            if want == "fault":
                assert got.get("fault", [None])[0][0] == 0 and got["value"] == init, (names[op], init, rhs, got)
            else:
                assert got["value"] == want, (names[op], init, rhs, got, want)
    fault = out["float"]["%="]["0.1 %= 0.2"]["fault"]
    assert fault[0][0] == 0 and fault[1][0] == 8  # #DE in the CRT remainder helper, then the vectorless double fault
    for op in range(1, 6):
        l = LetOps()
        l.decl(1102, 1, 10)
        l.run_op(1102, l.rhs_float(2.7), 2, op)
        out["int_target_float_rhs"][names[op]] = l.value(1102)
    # An INT target meets the truncated RHS: 2.7 -> 2 before the 0x7e09f8 int64 operators run.
    assert out["int_target_float_rhs"] == {"+=": 12, "-=": 8, "*=": 20, "/=": 5, "%=": 0}, out["int_target_float_rhs"]
    return out


def main():
    out = {
        "loopend": case_loopend(),
        "if_break_else_ifblend": case_if_break_else_blend(),
        "return_without_frame": case_return_without_frame(),
        "let_ops": case_let_ops(),
    }
    dst = EVIDENCE_ROOT / f"p0_flow_let_ops_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    if GAME:
        write_diff("p0_flow_let_ops_vectors", out, {"loopend": LOOPEND, "else": ELSE, "ifblend": IFBLEND, "ifend": IFEND, "return": RETURN, "let": LET_HANDLER, "taskend_unlink": TASKEND, "int_op_table": min(v[0] for v in OP_TABLE.values()), "flt_op_table": OP_TABLE[0x7E0A1C][0]})
    print(f"p0 flow/let ops vectors: 4/4 suites passed -> {dst}")


if __name__ == "__main__":
    main()
