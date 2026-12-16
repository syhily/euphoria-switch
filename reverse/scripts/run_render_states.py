#!/usr/bin/env python3
"""DXDRAW presenter (`0x40d040`) render states per MODE on a fake D3D9 device: SRCBLEND/DESTBLEND/
BLENDOP, sampler and texture-stage states, FVF/declaration/shaders and the draw call
(RE-EUPHORIA.md §8.3). `--game` runs the same probe on game/euphoriaHD.exe (presenter `0x40d390`,
device global and image displacements from the generated maps). Output
`render_state_vectors{_game}.json`, `render_state_table{_game}.tsv`, `render_state_vectors_game_diff.json`.
"""

import json, struct, sys
from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_ESI, UC_X86_REG_EDI

GAME = "--game" in sys.argv
if GAME:
    import game_map
    from uc_cgact_game import GamePixels as CGAct

    PRESENTER = game_map.game_function(0x40D040)
    DEV_GLOBAL = game_map.displacement(0x40D040, 0x7E0B3C)
    ALPHA = game_map.displacement(0x40D040, 0x78)
else:
    from uc_cgact import CGAct

    PRESENTER, DEV_GLOBAL, ALPHA = 0x40D040, 0x7E0B3C, 0x78
SUFFIX = "_game" if GAME else ""


class Dev(CGAct):
    def __init__(self):
        super().__init__()
        self.states = []
        self.samplers = []
        self.stages = []
        self.draws = []
        self.fvf = []
        self.decl = []
        self.vs = []
        self.ps = []
        self.VT = 0x15000000
        self.u.mem_map(self.VT, 0x100000)
        self.TEXVT = self.VT + 0x400
        self.u.mem_map(0x15300000, 0x20000)
        self.TEX = 0x15300000
        self.DEV = 0x15310000
        self.slots = {
            0x44: 20,
            0x5C: 36,
            0x94: 12,
            0xA4: 4,
            0xA8: 4,
            0xAC: 28,
            0xE4: 12,
            0x104: 12,
            0x108: 16,
            0x10C: 16,
            0x114: 16,
            0x14C: 20,
            0x15C: 8,
            0x164: 8,
            0x170: 8,
            0x178: 16,
            0x1AC: 8,
            0x1B4: 16,
        }
        self.stubs = {}
        for i, (off, args) in enumerate(self.slots.items()):
            addr = 0x15010000 + i * 0x10
            self.u.mem_write(addr, b"\x31\xc0\xc2" + struct.pack("<H", args))
            self.e.p32(self.VT + off, addr)
            self.stubs[addr] = off
        self.u.mem_write(self.TEXVT, b"\0" * 0x100)
        self.e.p32(self.TEX, self.TEXVT)
        self.u.mem_write(self.DEV, b"\0" * 0x10)
        self.e.p32(self.DEV, self.VT)
        self.e.p32(DEV_GLOBAL, self.DEV)

    def code(self, u, a, s, d):
        if a in self.stubs:
            off = self.stubs[a]
            esp = u.reg_read(UC_X86_REG_ESP)
            if off == 0xE4:
                self.states.append((self.r32(esp + 8), self.r32(esp + 0xC)))
            elif off == 0x114:
                self.samplers.append(
                    (self.r32(esp + 8), self.r32(esp + 0xC), self.r32(esp + 0x10))
                )
            elif off == 0x10C:
                self.stages.append(
                    (self.r32(esp + 8), self.r32(esp + 0xC), self.r32(esp + 0x10))
                )
            elif off == 0x164:
                self.fvf.append(self.r32(esp + 8))
            elif off == 0x15C:
                self.decl.append(self.r32(esp + 8))
            elif off == 0x170:
                self.vs.append(hex(self.r32(esp + 8)))
            elif off == 0x1AC:
                self.ps.append(hex(self.r32(esp + 8)))
            elif off == 0x14C:
                self.draws.append(
                    (self.r32(esp + 8), self.r32(esp + 0xC), self.r32(esp + 0x14))
                )
            return
        super().code(u, a, s, d)

    def run(self, mode):
        self.setup_layer("A", 4, 4, [(i, 10 + i, 20 + i, 255) for i in range(16)])
        img = self.r32(self.LAYERS["A"] + 0x34)
        self.e.p32(img + 0xA2, 1)
        self.e.p32(img + 0xA3, 1)
        self.e.p32(img + 0xAC, 0)
        self.e.p32(img + 0x200, self.TEX)
        for off, val in (
            (0x1B0, 400),
            (0x1B4, 0),
            (0x1B8, 0),
            (0x1BC, 0),
            (0x1C0, 0),
            (0x1C4, 0),
            (0x1C8, 400),
            (0x1CC, 0),
            (ALPHA, 256),
        ):
            self.e.p32(img + off, val)
        self.u.reg_write(UC_X86_REG_ESI, img)
        self.u.reg_write(UC_X86_REG_EDI, img)
        self.e.custom(PRESENTER, img, 0, 0, [1, mode])
        return img


out = {}
expect = {
    0: (5, 6, 1),
    1: (5, 2, 1),
    2: (1, 4, 3),
    3: (1, 3, 1),
    5: (10, 2, 1),
    6: (2, 2, 5),
    7: (2, 2, 4),
    9: (10, 4, 1),
}
for mode in range(0, 10):
    d = Dev()
    d.run(mode)
    picked = {(s, v) for s, v in d.states if s in (19, 20, 171)}
    src = [v for s, v in d.states if s == 19]
    dst = [v for s, v in d.states if s == 20]
    op = [v for s, v in d.states if s == 171]
    rec = {
        "render_states": d.states,
        "samplers": d.samplers,
        "texture_stage": d.stages,
        "draws": d.draws,
        "fvf": d.fvf,
        "declaration": d.decl,
        "vertex_shader": d.vs,
        "pixel_shader": d.ps,
        "srcblend": src,
        "destblend": dst,
        "blendop": op,
    }
    out[f"mode_{mode}"] = rec
    if mode in expect:
        e = expect[mode]
        assert (src[-1], dst[-1], op[-1]) == e, (mode, src, dst, op)
with open(EVIDENCE_ROOT / f"render_state_vectors{SUFFIX}.json", "w") as f:
    json.dump(out, f, indent=2)
print(
    json.dumps(
        {
            k: {
                "src": v["srcblend"],
                "dst": v["destblend"],
                "op": v["blendop"],
                "samplers": v["samplers"],
                "fvf": v["fvf"],
                "decl": v["declaration"],
                "ps": v["pixel_shader"],
            }
            for k, v in out.items()
        },
        indent=2,
    )
)
print(f"render state vectors: {len(out)}/{len(out)} passed")

with open(EVIDENCE_ROOT / f"render_state_table{SUFFIX}.tsv", "w") as f:
    f.write("mode\tsrcblend\tdestblend\tblendop\n")
    for mode in range(10):
        r = out[f"mode_{mode}"]
        row = lambda key: str(r[key][0]) if r[key] else "-"
        f.write(f"{mode}\t{row('srcblend')}\t{row('destblend')}\t{row('blendop')}\n")
if GAME:
    sdk = json.loads((EVIDENCE_ROOT / "render_state_vectors.json").read_text())
    report = {
        k: {"identical": sdk[k] == json.loads(json.dumps(v))} for k, v in out.items()
    }
    report["identical_modes"] = sum(1 for r in report.values() if r["identical"])
    report["twins"] = {
        "presenter": hex(PRESENTER),
        "device_global": hex(DEV_GLOBAL),
        "image_alpha": hex(ALPHA),
    }
    (EVIDENCE_ROOT / "render_state_vectors_game_diff.json").write_text(
        json.dumps(report, indent=1) + "\n"
    )
    print(
        f"render state vectors game vs sdk: {report['identical_modes']}/{len(report)-2} modes identical"
    )
