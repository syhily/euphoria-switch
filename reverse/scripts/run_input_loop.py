#!/usr/bin/env python3
import json, struct, sys
from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff

if GAME:
    import uc_let_game
    from uc_let_game import Let, let_global, union

    MOUSE_COUNTER, MOUSE_STATE = union(0x661740), union(0x661340)
    BIND = let_global(0x6658C3)
    KEYLAST, MOUSELAST = let_global(0x7E0684), let_global(0x7E0688)
    INC, RESET, DEC = (
        uc_let_game.game_map.instruction(a) for a in (0x4517DC, 0x4517F4, 0x4517C4)
    )
else:
    from uc_let import Let

    MOUSE_COUNTER, MOUSE_STATE, BIND, KEYLAST, MOUSELAST = (
        0x661740,
        0x661340,
        0x6658C3,
        0x7E0684,
        0x7E0688,
    )
    INC, RESET, DEC = 0x4517DC, 0x4517F4, 0x4517C4
SUFFIX = "_game" if GAME else ""


def q64(o, a):
    return struct.unpack("<q", o.u.mem_read(a, 8))[0]


def counter(o, i):
    return q64(o, MOUSE_COUNTER + i * 8)


def cstate(o, i):
    return o.u.mem_read(MOUSE_STATE + i, 1)[0]


def bind_mouse_l(o):
    o.u.mem_write(BIND + 125, b"\x05")


o = Let()
bind_mouse_l(o)
o.u.mem_write(MOUSE_STATE + 5, bytes([2]))
o.e.p32(MOUSE_COUNTER + 5 * 8, 1)
o.e.p32(MOUSE_COUNTER + 4 + 5 * 8, 0)
assert o.run(125, o.rhs_int(3)) == 0 and o.eval_int(o.ref(125)) == 3
o.e.cdecl(INC, [5])
after_inc = o.eval_int(o.ref(125))
assert after_inc == 4 and counter(o, 5) == 4
out = {
    "let_then_event_increment": {
        "after_let": 3,
        "after_producer": after_inc,
        "counter": counter(o, 5),
        "state": cstate(o, 5),
        "producer": "0x4517dc",
    }
}

o = Let()
bind_mouse_l(o)
o.u.mem_write(MOUSE_STATE + 5, bytes([2]))
o.e.p32(MOUSE_COUNTER + 5 * 8, 7)
o.e.p32(MOUSE_COUNTER + 4 + 5 * 8, 0)
o.e.cdecl(RESET, [5])
reset = (o.eval_int(o.ref(125)), counter(o, 5), cstate(o, 5))
o.e.cdecl(DEC, [5])
dec = (o.eval_int(o.ref(125)), counter(o, 5), cstate(o, 5))
assert reset == (-1, -1, 0) and dec == (-2, -2, 0)
out["reset_then_decrement"] = {
    "after_reset": reset,
    "after_decrement": dec,
    "producers": ["0x4517f4", "0x4517c4"],
}

o = Let()
o.e.p32(KEYLAST, 0x7F)
o.e.p32(MOUSELAST, 0x7F)
o.e.cdecl(INC, [5])
lat = (o.r32(KEYLAST), o.r32(MOUSELAST))
assert lat == (0x7F, 0x7F)
out["generic_event_leaves_latches"] = {"keylast": lat[0], "mouselast": lat[1]}

o = Let()
bind_mouse_l(o)
o.u.mem_write(MOUSE_STATE + 5, b"\x00")
o.e.p32(MOUSE_COUNTER + 5 * 8, 1)
o.e.p32(MOUSE_COUNTER + 4 + 5 * 8, 0)
assert o.run(125, o.rhs_int(-5)) == 0 and o.eval_int(o.ref(125)) == -5
out["state0_negative_write"] = {
    "state": 0,
    "rhs": -5,
    "read_back": o.eval_int(o.ref(125)),
}

o = Let()
bind_mouse_l(o)
o.u.mem_write(MOUSE_STATE + 5, b"\x00")
o.e.p32(MOUSE_COUNTER + 5 * 8, 1)
o.e.p32(MOUSE_COUNTER + 4 + 5 * 8, 0)
assert o.run(125, o.rhs_int(3)) == 0 and o.eval_int(o.ref(125)) == 0
out["state0_positive_write_zeroes"] = {
    "state": 0,
    "rhs": 3,
    "read_back": o.eval_int(o.ref(125)),
}

with (EVIDENCE_ROOT / f"input_loop_vectors{SUFFIX}.json").open("w") as f:
    json.dump(out, f, indent=2)
print(json.dumps(out, indent=2))
if GAME:
    write_diff("input_loop_vectors", out, {"inc": INC, "reset": RESET, "dec": DEC})
print(f"input loop vectors: {len(out)}/{len(out)} passed")
