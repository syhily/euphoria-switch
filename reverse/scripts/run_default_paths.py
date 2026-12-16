#!/usr/bin/env python3
import json, sys
from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff

if GAME:
    import game_map
    from uc_cgact_game import GameCGAct, G

    class CGAct(GameCGAct):
        pass

    PATHS = {
        game_map.game_function(0x410C34): "0x410c34",
        game_map.game_function(0x41004C): "0x41004c",
        game_map.same_address(0x40171C): "0x40171c",
        game_map.same_address(0x4016D8): "0x4016d8",
    }
    CPU_SSE, SW1, SW2, GATE, PAVGB, INIT, SIZE4 = (
        G["cpu_sse"],
        G["sw1"],
        G["sw2"],
        G["gate"],
        G["pavgb"],
        G["init"],
        game_map.game_function(0x41CFFC),
    )
    JOB = game_map.function_pairs(0x41CFFC, SIZE4, 0x800)
    _dec = game_map.function_pairs(0x41FF31, game_map.game_function(0x41FF31), 0x1000)
    MIN_TABLES = tuple(
        game_map.derived_displacement(_dec, b) for b in (0x5965A0, 0x596600)
    )
else:
    from uc_cgact import CGAct

    PATHS = {
        0x410C34: "0x410c34",
        0x41004C: "0x41004c",
        0x40171C: "0x40171c",
        0x4016D8: "0x4016d8",
    }
    CPU_SSE, SW1, SW2, GATE, PAVGB, INIT, SIZE4 = (
        0x5B34EC,
        0x59604C,
        0x596050,
        0x5966F4,
        0x5B34CC,
        0x403254,
        0x41CFFC,
    )
    JOB = None
    MIN_TABLES = (0x5965A0, 0x596600)


class PathProbe(CGAct):
    def __init__(self):
        super().__init__()
        for base in MIN_TABLES:
            for i in range(256):
                self.e.p32(base + i * 4, 0x7FFFFFFF)

    def code(self, u, a, s, d):
        if a in PATHS:
            self.path.append(PATHS[a])
            self.ret(0)
            return
        super().code(u, a, s, d)


def size2(feature):
    c = PathProbe()
    c.path = []
    c.u.mem_write(CPU_SSE, bytes([feature]))
    c.u.mem_write(SW1, b"\x01")
    c.u.mem_write(GATE, b"\x01")
    c.setup_layer("A", 2, 2, [(1, 2, 3, 4)] * 4)
    c.setup_layer("B", 4, 4, [(1, 2, 3, 4)] * 16)
    c.command([(0, b"A"), (1, b"B"), (21, 1), (12, 4), (13, 4)])
    return c.path


def size4(kernel):
    c = PathProbe()
    c.path = []
    c.e.p32(PAVGB, kernel)
    for addr, val in (
        (0x791468, 0),
        (0x79146C, 2),
        (0x791478, 1),
        (0x79147C, 1),
        (0x791488, 4),
        (0x791490, 2),
        (0x791494, 4),
        (0x791498, 0x10000000),
        (0x79149C, 0x10100000),
    ):
        c.e.p32(game_map.derived_displacement(JOB, addr) if GAME else addr, val)
    c.e.custom(SIZE4, 0, 0, 0, [])
    return c.path


def level(cfg):
    c = PathProbe()
    for addr, val in cfg:
        c.e.p32(addr, val)
    c.e.cdecl(INIT, [])
    return hex(c.r32(PAVGB))


levels = {
    "level1": level(((SW1, 0), (SW2, 0))),
    "level2": level(((SW1, 1), (SW2, 0))),
    "level3": level(((SW1, 1), (SW2, 1))),
}
assert levels == {
    "level1": "0x40171c",
    "level2": "0x4016d8",
    "level3": "0x4016d8",
}, levels
out = {
    "startup_cpu_levels": levels,
    "size2_cpu_feature_0": size2(0),
    "size2_cpu_feature_1": size2(1),
    "size4_divide_pointer": size4(0x40171C),
    "size4_pavgb_pointer": size4(0x4016D8),
}
assert out["size2_cpu_feature_0"] == ["0x41004c"]
assert out["size2_cpu_feature_1"] == ["0x410c34"]
assert set(out["size4_divide_pointer"]) == {"0x40171c"}
assert set(out["size4_pavgb_pointer"]) == {"0x4016d8"}
with (EVIDENCE_ROOT / f'default_paths{"_game" if GAME else ""}.json').open("w") as f:
    json.dump(out, f, indent=2)
print(json.dumps(out, indent=2))
if GAME:
    write_diff(
        "default_paths",
        out,
        {
            "size2_sse": game_map.game_function(0x410C34),
            "size2_plain": game_map.game_function(0x41004C),
            "size4_worker": SIZE4,
            "pavgb": PAVGB,
        },
    )
print(f"default-path vectors: {len(out)}/{len(out)} passed")
