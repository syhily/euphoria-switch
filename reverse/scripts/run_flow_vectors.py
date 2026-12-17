#!/usr/bin/env python3
import json, struct, sys
from common import EVIDENCE_ROOT
from uc_cmd import GAME, handler_for, write_diff
from unicorn.x86_const import UC_X86_REG_EBX

if GAME:
    import game_map
    from uc_let_game import Flow

    LOOP, IFBREAK, IFCONT, LOOPBREAK, LOOPCONT, WAIT, GO, GOSUB, RETURN, TASK = (
        handler_for(a)
        for a in (
            0x440384,
            0x43E8C0,
            0x43E948,
            0x4404D8,
            0x440590,
            0x44E460,
            0x43DC28,
            0x43DDC8,
            0x444948,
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
    TASK_LIST, TASK_CUR, SCRIPTS = one(0x7E04BC), one(0x7E04C8), one(0x7E04D4)
else:
    from uc_flow import Flow

    LOOP, IFBREAK, IFCONT, LOOPBREAK, LOOPCONT, WAIT, GO, GOSUB, RETURN, TASK = (
        0x440384,
        0x43E8C0,
        0x43E948,
        0x4404D8,
        0x440590,
        0x44E460,
        0x43DC28,
        0x43DDC8,
        0x444948,
        0x4484F0,
    )
    LAYER_ALLOC, TASK_PROBE, TASK_LIST, TASK_CUR, SCRIPTS = (
        0x457BAC,
        0x4486AD,
        0x7E04BC,
        0x7E04C8,
        0x7E04D4,
    )
SUFFIX = "_game" if GAME else ""


class TaskFlow(Flow):
    def __init__(self):
        super().__init__()
        if GAME:
            self._hook_addresses((LAYER_ALLOC, TASK_PROBE))

    def _task_hooks(self, u, a):
        if a == LAYER_ALLOC:
            self._ret(self.DATA + 0x2A000)
            return True
        if a == TASK_PROBE:
            self.task = u.reg_read(UC_X86_REG_EBX)
        return False

    if GAME:

        def _hook_code(self, u, a, size, ud):
            if self._task_hooks(u, a):
                return
            super()._hook_code(u, a, size, ud)

    else:

        def code(self, u, a, s, d):
            if a == LAYER_ALLOC:
                self.ret(self.DATA + 0x2A000)
                return
            if a == TASK_PROBE:
                self.task = u.reg_read(UC_X86_REG_EBX)
            super().code(u, a, s, d)


out = {}
for limit in (3, 0, -2):
    f = Flow()
    f.u.mem_write(f.CTX + 0xA, b"\x04")
    r = f.execute(
        LOOP, 41, [(0, f.i64(limit), 1, None), (0, b"", 0, 0x3000)], raw_mode=True
    )
    s = f.state()
    s.update(
        counter=f.q64(f.CTX + 0x798),
        limit=f.q64(f.CTX + 0x998),
        body=f.r32(f.CTX + 0x594),
        exit=f.r32(f.CTX + 0x694),
        if_snapshot=f.u.mem_read(f.CTX + 0x551, 1)[0],
        return_code=r,
    )
    assert (
        s["loop_depth"] == 1
        and s["counter"] == (0 if limit == 0 else 1)
        and s["limit"] == limit
        and s["body"] == 0x101
        and s["exit"] == 0x3000
        and s["if_snapshot"] == 4
    )
    assert s["pc"] == (0x3000 if limit == 0 else 0x100)
    out[f"loop_{limit}"] = s

for addr, name in ((IFBREAK, "ifbreak"), (IFCONT, "ifcontinue")):
    f = Flow()
    f.u.mem_write(f.CTX + 0xA, b"\x03")
    f.u.mem_write(f.CTX + 0x550, b"\x07")
    f.e.p32(f.CTX + 0x150, 0x2222)
    f.e.p32(f.CTX + 0x50, 0x1111)
    f.u.mem_write(f.CTX + 0xC, b"\x05")
    r = f.execute(addr, 32 if name == "ifbreak" else 33, [(0, f.i64(2), 1, None)])
    s = f.state()
    expected_depth = 2 if name == "ifbreak" else 1
    expected_pc = 0x2222 if name == "ifbreak" else 0x1111
    assert s == {"pc": expected_pc, "if_depth": expected_depth, "loop_depth": 5}, s
    out[name + "_n2"] = s
    f = Flow()
    f.u.mem_write(f.CTX + 0xA, b"\x03")
    f.e.p32(f.CTX + 0x8010, 0x100)
    r = f.execute(addr, 32 if name == "ifbreak" else 33, [(0, f.i64(0), 1, None)])
    assert f.state() == {"pc": 0x100, "if_depth": 3, "loop_depth": 0}
    out[name + "_n0"] = f.state()

for addr, name, cmd in ((LOOPBREAK, "loopbreak", 42), (LOOPCONT, "loopcontinue", 43)):
    f = Flow()
    f.u.mem_write(f.CTX + 0x550, b"\x02")
    f.u.mem_write(f.CTX + 0xA, b"\x07")
    f.u.mem_write(f.CTX + 0x552, b"\x05")
    f.e.p32(f.CTX + 0x698, 0x3000)
    f.e.p32(f.CTX + 0x7A0, 4)
    f.e.p32(f.CTX + 0x9A0, 9)
    r = f.execute(addr, cmd, [(0, f.i64(1), 1, None)])
    s = f.state()
    s.update(counter=f.q64(f.CTX + 0x7A0), limit=f.q64(f.CTX + 0x9A0))
    assert s["pc"] == 0x3000 and s["loop_depth"] == 2 and s["if_depth"] == 5
    if name == "loopbreak":
        assert s["counter"] == 0 and s["limit"] == 0
    else:
        assert s["counter"] == 4 and s["limit"] == 9
    out[name] = s
    f = Flow()
    f.u.mem_write(f.CTX + 0x550, b"\x02")
    r = f.execute(addr, cmd, [(0, f.i64(0), 1, None)])
    assert f.state() == {"pc": 0x100, "if_depth": 0, "loop_depth": 2}
    out[name + "_n0"] = f.state()

f = Flow()
r = f.execute(WAIT, 86, [(0, f.i64(3), 1, None)])
assert r == 0xFFFFFFFF and f.r32(f.CTX + 0x8008) == 3
out["wait_frame"] = {"return": hex(r), "frames": f.r32(f.CTX + 0x8008)}
f = Flow()
r = f.execute(WAIT, 86, [(0, f.i64(0), 1, None)])
assert r == 0 and f.r32(f.CTX + 0x8008) == 0
out["wait_zero"] = {"return": r, "frames": 0}
f = Flow()
r = f.execute(WAIT, 86, [(1, f.i64(5), 1, None)])
assert r == 0xFFFFFFFF and f.r32(f.CTX + 0x800C) == 1005
out["wait_time"] = {"return": hex(r), "now": 1000, "deadline": f.r32(f.CTX + 0x800C)}

f = Flow()
f.label(script=2)
f.u.mem_write(f.CTX + 0x8028, b"\x02\x00")
f.u.mem_write(f.CTX + 0x24D, b"\x01")
f.u.mem_write(f.CTX + 0x24E, b"\x02")
f.u.mem_write(f.CTX + 0x28E, b"\x03")
r = f.execute(GO, 28, [(0, b"", 0, 0x10000000)])
s = f.state()
assert s == {"pc": 0x4000, "if_depth": 6, "loop_depth": 8}, s
out["go_same_script_in_gosub"] = s
f = Flow()
f.label(script=3)
f.u.mem_write(f.CTX + 0x8028, b"\x02\x00")
scripts = f.DATA + 0x26200
desc = f.DATA + 0x26300
f.e.p32(SCRIPTS, scripts)
f.e.p32(scripts + 3 * 4, desc)
for off, val in (
    (4, f.DATA + 0x27000),
    (8, f.DATA + 0x27100),
    (0xC, f.DATA + 0x27200),
    (0x10, f.DATA + 0x27300),
    (0x14, f.DATA + 0x27400),
):
    f.e.p32(desc + off, val)
r = f.execute(GO, 28, [(0, b"", 0, 0x10000000)])
s = f.state()
assert s == {"pc": 0x4000, "if_depth": 4, "loop_depth": 5}
assert (
    f.u.mem_read(f.CTX + 0x8028, 2) == b"\x03\x00"
    and f.r32(f.CTX + 0x8014) == f.DATA + 0x27000
    and f.r32(f.CTX + 0x8024) == f.DATA + 0x27400
)
out["go_cross_script"] = dict(s, script=3, script_tables_reloaded=True)

f = Flow()
f.label(script=2)
f.u.mem_write(f.CTX + 0x8028, b"\x02\x00")
f.u.mem_write(f.CTX + 0xA, b"\x03")
f.u.mem_write(f.CTX + 0x550, b"\x04")
f.e.p32(f.CTX + 0x8024, f.DATA + 0x28000)
f.e.p32(f.DATA + 0x28000 + 0x100 * 4, 123)
r = f.execute(GOSUB, 29, [(0, b"L\0", 0, None)], string_label=True)
s = f.state()
assert r == 0 and s == {"pc": 0x4000, "if_depth": 3, "loop_depth": 4}
assert (
    f.u.mem_read(f.CTX + 0x24D, 1)[0] == 1
    and f.r32(f.CTX + 0x2D0) == 0x101
    and f.u.mem_read(f.CTX + 0x3D0, 2) == b"\x02\x00"
    and f.r32(f.CTX + 0x450) == 123
)
out["gosub_no_params"] = dict(
    s,
    gosub_depth=1,
    return_pc=0x101,
    return_script=2,
    line=123,
    if_snapshot=3,
    loop_snapshot=4,
)
f = Flow()
f.label(script=2)
f.u.mem_write(f.CTX + 0x8028, b"\x02\x00")
f.e.p32(f.CTX + 0x8024, f.DATA + 0x28000)
args = [
    (0, b"L\0", 0, None),
    (1, f.i64(0x123), 1, None),
    (12, b"\x46\x08\x00" + struct.pack("<d", 1.25), 2, None),
    (23, b"hello\0", 3, None),
]
r = f.execute(GOSUB, 29, args, string_label=True, type_overrides={12: 2, 23: 1})
sp = f.r32(f.CTX + 0x37D8)
assert (
    f.q64(f.CTX + 0xC00) == 0x123
    and struct.unpack("<d", f.u.mem_read(f.CTX + 0x2208, 8))[0] == 1.25
    and (lambda c: c if isinstance(c, bytes) else c.encode())(f.cstr(sp)) == b"hello"
)
assert f.u.mem_read(f.CTX + 0x7A88, 3) == b"\x01\x01\x01"
out["gosub_typed_params"] = {
    "pint1": 0x123,
    "pflt2": 1.25,
    "pstr3": "hello",
    "type_flags_1_to_3": [1, 1, 1],
    "frame": 1,
}
gosub_params = {}
for name, spec, int_pos, flt_pos in (
    ("mixed_ten", "ifisiffffi", [1, 3, 5, 10], [2, 6, 7, 8, 9]),
    ("strings_then_ints", "sssiiiiii", [4, 5, 6, 7, 8, 9], []),
):
    f = Flow()
    f.label(script=2)
    f.u.mem_write(f.CTX + 0x8028, b"\x02\x00")
    f.e.p32(f.CTX + 0x8024, f.DATA + 0x28000)
    args, types = [], {}
    for pos, kind in enumerate(spec, start=1):
        kw = {"i": 1, "f": 11, "s": 21}[kind] + pos - 1
        if kind == "i":
            args.append((kw, f.i64(0x100 * pos + 7), 1, None))
        elif kind == "f":
            args.append((kw, b"\x46\x08\x00" + struct.pack("<d", pos + 0.5), 2, None))
            types[kw] = 2
        else:
            args.append((kw, b"s%d\0" % pos, 3, None))
            types[kw] = 1
    r = f.execute(
        GOSUB, 29, [(0, b"L\0", 0, None)] + args, string_label=True, type_overrides=types
    )
    ints = {str(p): f.q64(f.CTX + 0xC00 + (p - 1) * 8) for p in int_pos}
    flts = {
        str(p): struct.unpack("<d", f.u.mem_read(f.CTX + 0x2200 + (p - 1) * 8, 8))[0]
        for p in flt_pos
    }
    assert r == 0 and all(v == 0x100 * int(k) + 7 for k, v in ints.items()), (
        name,
        r,
        ints,
    )
    assert all(v == float(k) + 0.5 for k, v in flts.items()), (name, flts)
    gosub_params[name] = {"int_at_position": ints, "float_at_position": flts}
out["gosub_positional_params_up_to_ten"] = gosub_params
f = Flow()
f.u.mem_write(f.CTX + 0x24D, b"\x01")
f.e.p32(f.CTX + 0x2D0, 0x2222)
f.u.mem_write(f.CTX + 0x3D0, b"\x02\x00")
f.u.mem_write(f.CTX + 0x8028, b"\x02\x00")
f.u.mem_write(f.CTX + 0xA, b"\x07")
f.u.mem_write(f.CTX + 0x550, b"\x08")
r = f.execute(RETURN, 62, [(0, f.i64(0x456), 1, None)])
assert f.q64(f.CTX + 0x42A8) == 0x456 and f.u.mem_read(f.CTX + 0x7D3D, 1)[0] == 1
assert (
    f.state() == {"pc": 0x2222, "if_depth": 7, "loop_depth": 8}
    and f.u.mem_read(f.CTX + 0x24D, 1)[0] == 0
)
out["return_rint1"] = {
    "receiver_rint1": 0x456,
    "type_flag1": 1,
    "gosub_depth": 0,
    "pc": 0x2222,
    "if_depth": 7,
    "loop_depth": 8,
}
f = TaskFlow()
f.task = 0
f.label(script=2)
f.e.p32(TASK_CUR, 0)
f.e.p32(TASK_LIST, f.DATA + 0x29000)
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
r = f.execute(
    TASK,
    77,
    [(0, b"\x4d\x01\x00T", 3, None), (34, b"\x4d\x01\x00L", 3, None)],
    string_label=True,
    type_overrides={34: 1},
)
assert r == 0 and f.task
assert (
    f.r32(f.task + 0x8010) == 0x4000
    and f.u.mem_read(f.task + 0x8028, 2) == b"\x02\x00"
    and f.r32(f.task + 0x8014) == f.DATA + 0x27000
    and f.r32(f.task + 0x8024) == f.DATA + 0x27400
)
out["task_create"] = {
    "return": 0,
    "pc": 0x4000,
    "script": 2,
    "script_tables_reloaded": True,
    "resource_lookup": "stub; real node/task construction",
}
with (EVIDENCE_ROOT / f"flow_command_vectors{SUFFIX}.json").open("w") as f:
    json.dump(out, f, indent=2)
print(json.dumps(out, indent=2))
if GAME:
    write_diff(
        "flow_command_vectors",
        out,
        {
            "loop": LOOP,
            "ifbreak": IFBREAK,
            "ifcontinue": IFCONT,
            "loopbreak": LOOPBREAK,
            "loopcontinue": LOOPCONT,
            "wait": WAIT,
            "go": GO,
            "gosub": GOSUB,
            "return": RETURN,
            "task": TASK,
        },
    )
print(f"flow entry vectors: {len(out)}/{len(out)} passed")
