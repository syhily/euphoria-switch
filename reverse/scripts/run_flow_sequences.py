#!/usr/bin/env python3
import json, struct, sys
from common import EVIDENCE_ROOT
from uc_cmd import GAME, handler_for, write_diff
from unicorn.x86_const import UC_X86_REG_EBX, UC_X86_REG_EAX, UC_X86_REG_ESP
from unicorn import UcError

if GAME:
    import game_map
    from uc_let_game import Flow

    LOOP, LOOPEND, LOOPBREAK, LOOPCONT, GOSUB, RETURN, GO, IFEND, TASK = (
        handler_for(a)
        for a in (
            0x440384,
            0x440620,
            0x4404D8,
            0x440590,
            0x43DDC8,
            0x444948,
            0x43DC28,
            0x43E9CC,
            0x4484F0,
        )
    )
    LAYER_ALLOC, TASK_PROBE = game_map.game_function(0x457BAC), game_map.instruction(
        0x4486AD
    )
    _tp = game_map.operand_pairs(0x4484F0, TASK, 0x1000)
    one = lambda d: (
        _tp[d][0]
        if len(_tp.get(d, ())) == 1
        else (_ for _ in ()).throw(KeyError(f"{d:#x}: {_tp.get(d)}"))
    )
    ROOT, TASK_LIST, TASK_CUR, SCRIPTS = (
        one(0x7E04AC),
        one(0x7E04BC),
        one(0x7E04C8),
        one(0x7E04D4),
    )
else:
    from uc_flow import Flow
    from uc_scheduler import Scheduler

    LOOP, LOOPEND, LOOPBREAK, LOOPCONT, GOSUB, RETURN, GO, IFEND, TASK = (
        0x440384,
        0x440620,
        0x4404D8,
        0x440590,
        0x43DDC8,
        0x444948,
        0x43DC28,
        0x43E9CC,
        0x4484F0,
    )
    LAYER_ALLOC, TASK_PROBE, ROOT, TASK_LIST, TASK_CUR, SCRIPTS = (
        0x457BAC,
        0x4486AD,
        0x7E04AC,
        0x7E04BC,
        0x7E04C8,
        0x7E04D4,
    )
SUFFIX = "_game" if GAME else ""


class SeqFlow(Flow):
    def __init__(self):
        super().__init__()
        self.persist = 0x14000000 if not GAME else self.next_alloc
        if not GAME:
            self.errors = []
            from unicorn import UC_HOOK_CODE

            cmd_names = self.DATA + 0x2C000
            kw_names = self.DATA + 0x2C400
            dummy = self.DATA + 0x2C800
            self.u.mem_write(cmd_names, b"\0" * 0x400)
            self.u.mem_write(kw_names, b"\0" * 0x400)
            self.u.mem_write(dummy, b"CMD\0")
            for i in range(128):
                self.e.p32(cmd_names + i * 4, dummy)
                self.e.p32(kw_names + i * 4, cmd_names)
            self.e.p32(0x7E04E0, cmd_names)
            self.e.p32(0x7E04E4, kw_names)
            self.u.hook_add(
                UC_HOOK_CODE,
                lambda uc, a, sz, ud: (
                    (
                        self.errors.append(self.r32(uc.reg_read(UC_X86_REG_ESP) + 4)),
                        self.ret(0),
                    )
                    if a == 0x45CB10
                    else None
                ),
            )

    def execute(
        self,
        addr,
        cmd,
        args,
        raw_mode=False,
        pc=0x100,
        string_label=False,
        type_overrides=None,
    ):
        if GAME:
            return super().execute(
                addr, cmd, args, raw_mode, pc, string_label, type_overrides
            )
        return self._execute_sdk(
            addr, cmd, args, raw_mode, pc, string_label, type_overrides
        )

    def _execute_sdk(
        self,
        addr,
        cmd,
        args,
        raw_mode=False,
        pc=0x100,
        string_label=False,
        type_overrides=None,
    ):
        recs = bytearray()
        expr = bytearray()
        for kw, raw, typ, data in args:
            off = len(expr)
            expr += raw
            recs += struct.pack(
                "<BBHII", kw, 0, typ, len(raw) if data is None else data, off
            )
        self.u.mem_write(self.DATA + 0x100, b"\0" * 0x100)
        self.u.mem_write(self.DATA + 0x200, b"\0" * 0x100)
        if raw_mode:
            self.u.mem_write(self.DATA + 0x100, b"\x02" * 0x100)
        if string_label:
            self.u.mem_write(self.DATA + 0x100, b"\x01")
            self.e.p32(0x7E0678, 0xF000100)
        for kw, typ in (type_overrides or {}).items():
            self.u.mem_write(self.DATA + 0x100 + kw, bytes([typ]))
        self.e.p32(0x7E064C, 0x41D940)
        self.e.p32(0x7E04E8, self.DATA + 0x500)
        self.e.p32(0x7E04EC, self.DATA + 0x600)
        self.e.p32(self.DATA + 0x500 + cmd * 4, self.DATA + 0x100)
        self.e.p32(self.DATA + 0x600 + cmd * 4, self.DATA + 0x200)
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801C, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000 + pc, bytes([len(args)]))
        self.e.p32(self.DATA + 0x4000 + pc * 4, self.DATA + 0x2000)
        self.e.p32(self.CTX + 0x8010, pc)
        self.e.p32(0x7E04D8, pc)
        self.e.p32(0x56D3DC, 0xF000600)
        self.next_alloc = self.persist
        self.e.cdecl(addr, [])
        self.persist = self.next_alloc
        return self.u.reg_read(UC_X86_REG_EAX)

    def q64(self, a):
        return struct.unpack("<q", self.u.mem_read(a, 8))[0]

    def rd(self, a):
        return self.u.mem_read(a, 1)[0]

    def rd16(self, a):
        return struct.unpack("<H", self.u.mem_read(a, 2))[0]

    def loop_state(self):
        c = self.CTX
        d = self.rd(c + 0x550)
        return {
            "depth": d,
            "if_depth": self.rd(c + 0xA),
            "counter": self.q64(c + 0x790 + d * 8),
            "limit": self.q64(c + 0x990 + d * 8),
            "body": self.r32(c + 0x590 + d * 4),
            "end": self.r32(c + 0x690 + d * 4),
            "pc": self.r32(c + 0x8010),
        }


out = {}


def loop_entry(limit):
    f = SeqFlow()
    f.u.mem_write(f.CTX + 0xA, b"\x04")
    r = f.execute(
        LOOP, 41, [(0, f.i64(limit), 1, None), (0, b"", 0, 0x3000)], raw_mode=True
    )
    return f, r


f, r = loop_entry(3)
steps = [f.loop_state()]
for _ in range(3):
    f.execute(LOOPEND, 45, [])
    steps.append(f.loop_state())
assert (
    r == 0
    and steps[0]["depth"] == 1
    and steps[0]["counter"] == 1
    and steps[0]["limit"] == 3
)
assert (
    [s["counter"] for s in steps] == [1, 2, 3, 0]
    and steps[-1]["depth"] == 0
    and steps[1]["pc"] == 0x101
)
out["loop_3_full_cycle"] = {"entry_return": r, "steps": steps}

f, r = loop_entry(0)
steps = [f.loop_state()]
f.execute(LOOPEND, 45, [])
steps.append(f.loop_state())
assert steps[0]["pc"] == 0x3000 and steps[0]["counter"] == 0 and steps[1]["depth"] == 0
out["loop_0_entry_exit"] = {"steps": steps}

f, r = loop_entry(-1)
steps = [f.loop_state()]
for _ in range(3):
    f.execute(LOOPEND, 45, [])
    steps.append(f.loop_state())
assert all(s["depth"] == 1 for s in steps) and [s["counter"] for s in steps] == [
    1,
    2,
    3,
    4,
]
out["loop_minus1_infinite"] = {"steps": steps}

f, r = loop_entry(-2)
steps = [f.loop_state()]
f.execute(LOOPEND, 45, [])
steps.append(f.loop_state())
assert steps[0]["limit"] == -2 and steps[0]["counter"] == 1 and steps[1]["depth"] == 0
out["loop_minus2_one_iteration"] = {"steps": steps}

f, r = loop_entry(5)
before = f.loop_state()
f.execute(LOOPBREAK, 42, [(0, f.i64(1), 1, None)])
after = f.loop_state()
assert (
    before["depth"] == 1
    and after["pc"] == 0x3000
    and after["counter"] == 0
    and after["limit"] == 0
)
out["loopbreak_from_entry"] = {"before": before, "after": after}

f, r = loop_entry(5)
before = f.loop_state()
f.execute(LOOPCONT, 43, [(0, f.i64(1), 1, None)])
after = f.loop_state()
assert (
    before["depth"] == 1
    and after["pc"] == 0x3000
    and after["counter"] == 1
    and after["limit"] == 5
)
out["loopcontinue_from_entry"] = {"before": before, "after": after}


def gosub_flow():
    f = SeqFlow()
    f.label(script=2)
    f.u.mem_write(f.CTX + 0x8028, b"\x02\x00")
    f.e.p32(f.CTX + 0x8024, f.DATA + 0x28000)
    f.e.p32(f.DATA + 0x28000 + 0x100 * 4, 123)
    f.u.mem_write(f.CTX + 0xA, b"\x03")
    f.u.mem_write(f.CTX + 0x550, b"\x04")
    return f


f = gosub_flow()
r1 = f.execute(GOSUB, 29, [(0, b"L\0", 0, None)], string_label=True)
mid = {
    "pc": f.r32(f.CTX + 0x8010),
    "script": f.rd16(f.CTX + 0x8028),
    "gosub_depth": f.rd(f.CTX + 0x24D),
    "return_pc": f.r32(f.CTX + 0x2D0),
    "if_depth": f.rd(f.CTX + 0xA),
    "loop_depth": f.rd(f.CTX + 0x550),
}
r2 = f.execute(RETURN, 62, [(0, f.i64(0x456), 1, None)])
end = {
    "pc": f.r32(f.CTX + 0x8010),
    "script": f.rd16(f.CTX + 0x8028),
    "gosub_depth": f.rd(f.CTX + 0x24D),
    "receiver": f.q64(f.CTX + 0x42A8),
    "type_flag": f.rd(f.CTX + 0x7D3D),
}
assert (
    r1 == 0
    and r2 == 0
    and mid["pc"] == 0x4000
    and mid["gosub_depth"] == 1
    and mid["return_pc"] == 0x101
)
assert end["pc"] == 0x101 and end["gosub_depth"] == 0 and end["receiver"] == 0x456
out["gosub_return_sequence"] = {
    "gosub_return": r1,
    "return_return": r2,
    "after_gosub": mid,
    "after_return": end,
}

f = gosub_flow()
f.execute(GOSUB, 29, [(0, b"L\0", 0, None)], string_label=True)
f.label(script=3)
f.u.mem_write(f.CTX + 0x8028, b"\x02\x00")
scripts = f.DATA + 0x26200
desc = f.DATA + 0x26300
f.e.p32(SCRIPTS, scripts)
for s in (2, 3):
    f.e.p32(scripts + s * 4, desc)
for off, val in (
    (4, f.DATA + 0x27000),
    (8, f.DATA + 0x27100),
    (0xC, f.DATA + 0x27200),
    (0x10, f.DATA + 0x27300),
    (0x14, f.DATA + 0x27400),
):
    f.e.p32(desc + off, val)
rgo = f.execute(GO, 28, [(0, b"", 0, 0x10000000)])
after_go = {
    "pc": f.r32(f.CTX + 0x8010),
    "script": f.rd16(f.CTX + 0x8028),
    "if_depth": f.rd(f.CTX + 0xA),
    "loop_depth": f.rd(f.CTX + 0x550),
    "gosub_depth": f.rd(f.CTX + 0x24D),
}
rret = f.execute(RETURN, 62, [(0, f.i64(0x456), 1, None)])
after_ret = {
    "pc": f.r32(f.CTX + 0x8010),
    "script": f.rd16(f.CTX + 0x8028),
    "gosub_depth": f.rd(f.CTX + 0x24D),
    "receiver": f.q64(f.CTX + 0x42A8),
}
assert rgo == 0 and after_go["script"] == 3 and after_go["gosub_depth"] == 1
assert (
    rret == 0
    and after_ret["pc"] == 0x101
    and after_ret["script"] == 2
    and after_ret["gosub_depth"] == 0
    and after_ret["receiver"] == 0x456
)
out["gosub_go_cross_script_return"] = {
    "go_return": rgo,
    "return_return": rret,
    "after_go": after_go,
    "after_return": after_ret,
}

f = SeqFlow()
f.u.mem_write(f.CTX + 0xA, b"\x03")
f.e.p32(f.CTX + 0x8010, 0x100)
steps = []
for _ in range(3):
    f.execute(IFEND, 34, [])
    steps.append({"if_depth": f.rd(f.CTX + 0xA), "pc": hex(f.r32(f.CTX + 0x8010))})
assert [x["if_depth"] for x in steps] == [2, 1, 0] and all(
    x["pc"] == "0x100" for x in steps
)
out["ifend_pops_one_level"] = {"steps": steps}

f = SeqFlow()
f.u.mem_write(f.CTX + 0xA, b"\x00")
f.errors = []
r = f.execute(IFEND, 34, [])
errors = [f"{e[1]:#x}" for e in f.errors] if GAME else [f"{e:#x}" for e in f.errors]
assert r == 0xFFFFFFFF and errors == ["0x18bb4"], (hex(r), errors)
out["ifend_unmatched"] = {
    "return": hex(r),
    "errors": errors,
    "note": "guarded on both builds: engine error 0x18bb4, handler returns -1",
}


class TaskFlow(SeqFlow):
    if GAME:

        def _hook_code(self, u, a, size, ud):
            if a == LAYER_ALLOC:
                self._ret(self.root)
                return
            if a == TASK_PROBE:
                self.task = u.reg_read(UC_X86_REG_EBX)
            super()._hook_code(u, a, size, ud)

    else:

        def code(self, u, a, s, d):
            if a == LAYER_ALLOC:
                self.ret(self.root)
                return
            if a == TASK_PROBE:
                self.task = u.reg_read(UC_X86_REG_EBX)
            super().code(u, a, s, d)


f = TaskFlow()
root = f.DATA + 0x2A000
f.root = root
f.e.p32(ROOT, root)
f.u.mem_write(root, b"\0" * 0x100)
f.e.p32(root + 0x28, 100)
f.e.p32(root + 0x2C, 0)
f.e.p32(TASK_LIST, f.DATA + 0x29000)
f.label(script=2)
f.e.p32(TASK_CUR, 0)
scripts = f.DATA + 0x26200
desc = f.DATA + 0x26300
f.e.p32(SCRIPTS, scripts)
f.e.p32(scripts + 2 * 4, desc)
for off, val in (
    (4, f.DATA + 0x27000),
    (8, f.DATA + 0x27100),
    (0xC, f.DATA + 0x27200),
    (0x10, f.DATA + 0x27300),
    (0x14, f.DATA + 0x27400),
):
    f.e.p32(desc + off, val)
created = []


def task(tag, z=None):
    args = [(0, b"\x4d\x01\x00" + tag, 3, None), (34, b"\x4d\x01\x00L", 3, None)]
    if z is not None:
        args.append((3, f.i64(z), 1, None))
    r = f.execute(TASK, 77, args, string_label=True, type_overrides={34: 1})
    created.append({"name": tag.decode(), "z": z, "return": r})


task(b"T")
task(b"U")
task(b"V", 50)
task(b"W", 200)
task(b"X", -5)
order = []
n = f.r32(root)
for _ in range(10):
    if not n:
        break
    ctx = f.r32(n + 0x34)
    order.append(
        {
            "z": f.q64(n + 0x28),
            "ctx_minus_node": ctx - n,
            "pc": hex(f.r32(ctx + 0x8010)),
            "script": f.rd16(ctx + 0x8028),
        }
    )
    n = f.r32(n + 0xC)
assert [o["z"] for o in order] == [-5, 1, 1, 50, 200]
assert f.r32(root + 0x20) == 5
out["task_z_insertion"] = {
    "created": created,
    "head_to_tail": order,
    "count": f.r32(root + 0x20),
    "scheduler_pass_order": [o["z"] for o in reversed(order)],
    "note": "traversal is tail-to-head; this vector asserts list insertion order only",
}

cur_node = f.DATA + 0x2B000
cur_ctx = f.DATA + 0x2C000
f.u.mem_write(cur_node, b"\0" * 0x100)
f.u.mem_write(cur_ctx, b"\0" * 0x9000)
f.e.p32(cur_node + 0x34, cur_ctx)
f.e.p32(TASK_CUR, cur_node)
tint_cases = {}
for label, extra in (
    ("tint_z", [(4, f.i64(10), 1, None)]),
    (
        "tint4_z",
        [
            (4, f.i64(10), 1, None),
            (5, f.i64(20), 1, None),
            (6, f.i64(30), 1, None),
            (7, f.i64(40), 1, None),
        ],
    ),
):
    f.task = 0
    tag = b"T1" if label == "tint_z" else b"T4"
    args = [
        (0, b"\x4d\x02\x00" + tag, 3, None),
        (34, b"\x4d\x01\x00L", 3, None),
        (3, f.i64(50), 1, None),
    ] + extra
    r = f.execute(TASK, 77, args, string_label=True, type_overrides={34: 1})
    expected = [10, 20, 30, 40] if label == "tint4_z" else [10, 0, 0, 0]
    found_node = 0
    found_ctx = 0
    n = f.r32(root)
    while n:
        ctx = f.r32(n + 0x34)
        vals = [f.q64(ctx + 0x79A8 + i * 8) for i in range(4)]
        if vals == expected:
            found_node = n
            found_ctx = ctx
        n = f.r32(n + 0x0C)
    assert r == 0 and found_ctx, (label, r, expected)
    tints = [f.q64(found_ctx + 0x79A8 + i * 8) for i in range(4)]
    tint_cases[label] = {
        "return": r,
        "tints": tints,
        "z": f.q64(found_node + 0x28),
        "pc": hex(f.r32(found_ctx + 0x8010)),
        "script": f.rd16(found_ctx + 0x8028),
    }
out["task_tint_create"] = tint_cases

with (EVIDENCE_ROOT / f"flow_sequence_vectors{SUFFIX}.json").open("w") as fh:
    json.dump(out, fh, indent=2)
print(json.dumps(out, indent=2))
if GAME:
    write_diff(
        "flow_sequence_vectors",
        out,
        {
            "loop": LOOP,
            "loopend": LOOPEND,
            "loopbreak": LOOPBREAK,
            "loopcontinue": LOOPCONT,
            "gosub": GOSUB,
            "return": RETURN,
            "go": GO,
            "ifend": IFEND,
            "task": TASK,
        },
    )
print(f"flow sequence vectors: {len(out)}/{len(out)} passed")
