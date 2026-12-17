#!/usr/bin/env python3
import json, struct, sys
from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff

if GAME:
    import game_map
    import uc_let_game
    from uc_let_game import Let, let_global, union
    from uc_cgact_game import G

    G_ = lambda a: let_global(a)
    MOUSE_STATE, MOUSE_COUNTER, INP_TMP, EVALTAGS, INP_EVENT = (
        union(0x661340),
        union(0x661740),
        union(0x7989C8),
        G["evaltags"],
        union(0x793160),
    )
else:
    from uc_let import Let

    G_ = lambda a: a
    MOUSE_STATE, MOUSE_COUNTER, INP_TMP, EVALTAGS, INP_EVENT = (
        0x661340,
        0x661740,
        0x7989C8,
        0x798E60,
        0x793160,
    )
SUFFIX = "_game" if GAME else ""


class InpLet(Let):
    def __init__(self):
        super().__init__()
        self.inp_index = 0
        if GAME:
            self._hook_addresses((0xF000500,))
        self.e.p32(EVALTAGS + 0x56 * 4, 0xF000500)

    def ref(self, slot, index=None):
        if index is not None:
            self.inp_index = index
            return b"\x56\x03\x00\x40\x7a\x00"
        return super().ref(slot, index)

    def _inp_event(self):
        self.e.p32(INP_TMP, self.r32(INP_TMP) + 6)
        self.e.p32(INP_EVENT, 122)
        self.e.p32(INP_EVENT + 8, self.inp_index)
        self.e.p32(INP_EVENT + 12, 0)

    if GAME:

        def _hook_code(self, u, a, size, ud):
            if a == 0xF000500:
                self._inp_event()
                self._ret(0)
                return
            super()._hook_code(u, a, size, ud)

    else:

        def code(self, u, a, s, d):
            if a == 0xF000500:
                self._inp_event()
                self.ret(0)
                return
            super().code(u, a, s, d)


out = {}

l = Let()
assert l.run(110, l.rhs_int(0x123)) == 0
v = l.eval_int(l.ref(110))
assert v == 0x123
out["menu_int"] = {
    "written": 0x123,
    "read_back": v,
    "backing": hex(l.r32(G_(0x7E0168))),
}
l = Let()
assert l.run(110, l.rhs_float(1.9), rhs_type=2) == 0
v = l.eval_int(l.ref(110))
assert v == 1
out["menu_float_to_int"] = {"written": 1.9, "read_back": v}

for slot, name, addr in (
    (96, "window_min", G_(0x7E0698)),
    (97, "window_close", G_(0x7E069C)),
    (98, "window_caption", G_(0x7E06A0)),
    (123, "keylast", G_(0x7E0684)),
    (124, "mouselast", G_(0x7E0688)),
):
    l = Let()
    l.u.mem_write(addr, b"\x7f")
    assert l.run(slot, l.rhs_int(0)) == 0
    v = l.eval_int(l.ref(slot))
    assert v == 0
    out[name] = {"initial": 0x7F, "written": 0, "read_back": v}

for slot, name, off in ((100, "text", 0x38), (101, "text_flag", 0x3C)):
    l = Let()
    dest = l.r32(l.TXT + off)
    l.u.mem_write(dest, b"abc\0")
    l.e.p32(l.TXT + 0x68, 7)
    assert l.run(slot, l.rhs_str(b""), rhs_type=0) == 0
    value, n = l.eval_str(l.ref(slot))
    assert value == b"" and n == 0 and l.r32(l.TXT + 0x68) == 7
    out[name] = {
        "read_back": value.decode(),
        "length": n,
        "cursor_or_pointer_68": l.r32(l.TXT + 0x68),
    }

for state, rhs, expected in ((2, 3, 3), (0, 3, 0), (2, 0, 0)):
    l = Let()
    l.u.mem_write(G_(0x6658C3) + 125, b"\x05")
    l.u.mem_write(MOUSE_STATE + 5, bytes([state]))
    l.e.p32(MOUSE_COUNTER + 5 * 8, 1)
    l.e.p32(MOUSE_COUNTER + 4 + 5 * 8, 0)
    assert l.run(125, l.rhs_int(rhs)) == 0
    v = l.eval_int(l.ref(125))
    assert v == expected, (state, rhs, v)
    out[f"mouse_l_state{state}_rhs{rhs}"] = {
        "state": state,
        "rhs": rhs,
        "read_back": v,
        "counter_index": 5,
    }

l = InpLet()
l.u.mem_write(MOUSE_STATE + 1, b"\x02")
assert l.run(122, l.rhs_int(2), index=1) == 0
v = l.r32(MOUSE_COUNTER + 1 * 8)
assert v == 2
out["inp_valid_index"] = {
    "index": 1,
    "rhs": 2,
    "read_back": v,
    "lvalue": "controlled slot/index result; real LET branch and store",
}
l = InpLet()
l.e.p32(MOUSE_COUNTER, 7)
l.e.p32(MOUSE_COUNTER + 4, 0)
assert l.run(122, l.rhs_int(2), index=0) == 0
v = l.r32(MOUSE_COUNTER)
assert v == 7
out["inp_zero_index_ignored"] = {
    "index": 0,
    "before": 7,
    "rhs": 2,
    "read_back": v,
    "lvalue": "controlled slot/index result; real LET branch and store",
}

with (EVIDENCE_ROOT / f"let_command_vectors{SUFFIX}.json").open("w") as f:
    json.dump(out, f, indent=2)
print(json.dumps(out, indent=2))
if GAME:
    write_diff("let_command_vectors", out, {"let": uc_let_game.LET_HANDLER})
print(f"LET command vectors: {len(out)}/{len(out)} passed")
