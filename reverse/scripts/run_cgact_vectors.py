#!/usr/bin/env python3
import json, struct, sys
from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_ESP
from uc_cmd import GAME, write_diff

if GAME:
    import game_map
    from uc_cgact_game import GamePixels, G

    PROBES = {
        game_map.instruction(x): x for x in (0x4273E9, 0x4274C7, 0x427589, 0x42764A)
    }
    OP_LABELS = {
        game_map.game_function(x): f"{x:#x}"
        for x in (0x429F19, 0x430838, 0x42BA64, 0x435AC4, 0x43605C, 0x437019)
    }

    class CGAct(GamePixels):
        def __init__(self):
            super().__init__()
            self.e.p32(G["gate"], 0)

        def code(self, u, a, size, ud):
            if a in PROBES:
                esp = u.reg_read(UC_X86_REG_ESP)
                self.coords[PROBES[a]] = [
                    struct.unpack("<i", u.mem_read(esp + off, 4))[0]
                    for off in (0x5C, 0x88, 0x4C, 0x58)
                ]
            super().code(u, a, size, ud)

    def labelled(item):
        return (OP_LABELS.get(int(item[0], 16), item[0]),) + item[1:]

else:
    from uc_cgact import CGAct

    def labelled(item):
        return item


P = [(10, 20, 30, 40), (50, 60, 70, 80), (90, 100, 110, 120), (130, 140, 150, 160)]
Q = [(1, 2, 3, 4), (5, 6, 7, 8), (9, 10, 11, 12), (13, 14, 15, 16)]
out = {}


def coords(c):
    return [c.coords[a] for a in (0x4273E9, 0x4274C7, 0x427589, 0x42764A)]


def op_labels(c):
    return [labelled(x)[0] for x in c.op_trace]


c = CGAct()
c.setup_layer("A", 2, 2, P)
r = c.command([(0, b"A"), (8, -5), (9, 99), (10, -7), (11, 88)])
assert r == 0 and c.lookup_names == ["A"]
assert coords(c)[-1] == [0, 1, 0, 1], coords(c)
out["clamp_without_operation"] = {
    "coordinate_snapshots": coords(c),
    "lookups": c.lookup_names,
}

c.setup_layer("A", 2, 2, P)
c.setup_layer("B", 2, 2, Q)
r = c.command([(0, b"A"), (1, b"B"), (8, -5), (9, 99), (10, -7), (11, 88), (31, 1)])
assert r == 0
assert coords(c)[-1] == [-5, 99, -7, 88], coords(c)
assert c.state("A")["pixels"] == P
out["raw_reversed_region_with_operation"] = {
    "coordinate_snapshots": coords(c),
    "pixels": c.state("A")["pixels"],
    "flag7e": c.state("A")["flag7e"],
}
assert c.state("A")["flag7e"] == 0

c.setup_layer("A", 2, 2, P)
c.setup_layer("B", 2, 2, Q)
r = c.command([(0, b"A"), (1, b"B"), (59, 1)])
a, b = c.state("A"), c.state("B")
assert r == 0 and c.lookup_names == ["A", "B"], c.lookup_names
assert b["pixels"] == P and a["pixels"] == P, (a, b)
assert a["ptr"] != b["ptr"]
out["copy2_id_to_id2"] = {
    "lookups": c.lookup_names,
    "source_pixels": a["pixels"],
    "target_pixels": b["pixels"],
    "source_ptr": a["ptr"],
    "target_ptr": b["ptr"],
    "operation_trace": [labelled(x) for x in c.op_trace],
}

c.setup_layer("A", 2, 2, P)
r = c.command([(0, b"A"), (5, 0x00808080), (20, 1), (12, 4), (13, 4), (28, 1), (54, 1)])
s = c.state("A")
ops = op_labels(c)
assert r == 0 and c.lookup_names == ["A"]
assert ops == ["0x430838"], ops
assert s["w"] == 4 and s["h"] == 4 and s["pixels"] != [(128, 128, 128, 0)] * 16
out["size_is_terminal"] = {
    "operations": ops,
    "final_ptr": s["ptr"],
    "size": [4, 4],
    "pixels": s["pixels"],
    "lookups": c.lookup_names,
}

c.setup_layer("A", 2, 2, P)
r = c.command([(0, b"A"), (5, 0x00808080), (28, 1), (54, 1)])
s = c.state("A")
ops = op_labels(c)
ptrs = [x[-1] for x in c.op_trace]
assert r == 0 and ops == ["0x429f19"], ops
assert ptrs[0] != s["ptr"] and s["pixels"] == P
out["meido_is_terminal_over_rectpaint"] = {
    "operations": ops,
    "source_buffer_at_dispatch": hex(ptrs[0]),
    "final_ptr": s["ptr"],
    "pixels": s["pixels"],
    "lookups": c.lookup_names,
}

c.setup_layer("A", 2, 2, P)
c.setup_layer("B", 2, 2, Q)
r = c.command([(0, b"A"), (5, 0x00010203), (8, 1), (9, 1), (10, 0), (11, 0), (54, 1)])
s = c.state("A")
assert r == 0 and s["pixels"] == P and s["flag7e"] == 1
out["rectpaint3_reversed_region"] = {
    "pixels": s["pixels"],
    "flag7e": s["flag7e"],
    "operations": op_labels(c),
}

FLAG = 0x86 if GAME else 0x7E
for name, source_flag, target_flag in (
    ("size_flag_copy_set", 1, 0),
    ("size_flag_copy_clear", 0, 1),
):
    c = CGAct()
    ia, _ = c.setup_layer("A", 2, 2, P)
    ib, _ = c.setup_layer("B", 2, 2, Q)
    c.u.mem_write(ia + FLAG, bytes([source_flag]))
    c.u.mem_write(ib + FLAG, bytes([target_flag]))
    r = c.command([(0, b"A"), (1, b"B"), (12, 4), (13, 4), (20, 1)])
    s = c.state("B")
    assert r == 0 and s["w"] == 4 and s["h"] == 4 and s["flag7e"] == source_flag, (
        name,
        s,
    )
    out[name] = {
        "source_flag7e": source_flag,
        "target_flag7e": s["flag7e"],
        "size": [s["w"], s["h"]],
    }

json.dump(
    out,
    (EVIDENCE_ROOT / f'cgact_command_vectors{"_game" if GAME else ""}.json').open("w"),
    indent=2,
)
print(json.dumps(out, indent=2))
if GAME:
    write_diff(
        "cgact_command_vectors",
        out,
        {
            "cgact": game_map.game_function(0x426FD4),
            "lookup": game_map.game_function(0x422B61),
            "dispatcher": game_map.game_function(0x429F19),
            "size": game_map.game_function(0x430838),
        },
    )
print(f"CGACT command vectors: {len(out)}/{len(out)} passed")
