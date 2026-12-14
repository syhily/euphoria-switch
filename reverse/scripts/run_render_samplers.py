#!/usr/bin/env python3
import json
import struct
from common import EVIDENCE_ROOT
from uc_cgact import CGAct
from unicorn.x86_const import UC_X86_REG_ESP

SAMP_NAMES = {1: "ADDRESSU", 2: "ADDRESSV", 5: "MAGFILTER", 6: "MINFILTER", 7: "MIPFILTER"}
FILTER_NAMES = {0: "NONE", 1: "POINT", 2: "LINEAR", 3: "ANISOTROPIC"}
ADDR_NAMES = {1: "WRAP", 2: "MIRROR", 3: "CLAMP"}


class SamplerDev(CGAct):
    def __init__(self):
        super().__init__()
        self.render_states = []
        self.samplers = []
        self.fvf = []
        self.backbuffer_calls = 0
        self.VT = 0x15000000
        self.u.mem_map(self.VT, 0x100000)
        self.u.mem_map(0x15300000, 0x20000)
        self.DEV = 0x15310000
        # vtable offsets called by 0x4599f8:
        # 0x48 GetBackBuffer (this + 4 args = 20), 0xe4 SetRenderState (12),
        # 0x114 SetSamplerState (16), 0x164 SetFVF (8)
        self.slots = {0x48: 20, 0xE4: 12, 0x114: 16, 0x164: 8}
        self.stubs = {}
        for i, (off, args) in enumerate(self.slots.items()):
            addr = 0x15010000 + i * 0x10
            self.u.mem_write(addr, b"\x31\xc0\xc2" + struct.pack("<H", args))
            self.e.p32(self.VT + off, addr)
            self.stubs[addr] = off
        self.u.mem_write(self.DEV, b"\x00" * 0x10)
        self.e.p32(self.DEV, self.VT)
        self.e.p32(0x7E0B3C, self.DEV)

    def code(self, u, a, s, d):
        if a == 0x45D0F4:  # debug log printf
            self.ret(0)
            return
        if a in self.stubs:
            off = self.stubs[a]
            esp = u.reg_read(UC_X86_REG_ESP)
            if off == 0xE4:
                self.render_states.append([self.r32(esp + 8), self.r32(esp + 12)])
            elif off == 0x114:
                self.samplers.append([self.r32(esp + 8), self.r32(esp + 12), self.r32(esp + 16)])
            elif off == 0x164:
                self.fvf.append(hex(self.r32(esp + 8)))
            elif off == 0x48:
                self.backbuffer_calls += 1
            return
        super().code(u, a, s, d)

    def run_init(self, d3d_on, present_mode, mag, min_, mip):
        self.u.mem_write(0x7E01C0, bytes([d3d_on]))
        self.u.mem_write(0x7E01F4, bytes([present_mode]))
        self.u.mem_write(0x5966E4, bytes([mag & 0xFF]))
        self.u.mem_write(0x5966E8, bytes([min_ & 0xFF]))
        self.u.mem_write(0x7E01E0, bytes([mip & 0xFF]))
        self.e.cdecl(0x4599F8, [])


def decode_samplers(raw):
    out = []
    for stage, typ, val in raw:
        name = SAMP_NAMES.get(typ, str(typ))
        vname = ADDR_NAMES.get(val, str(val)) if typ in (1, 2) else FILTER_NAMES.get(val, str(val))
        out.append({"stage": stage, "state": name, "value": val, "label": vname})
    return out


def main():
    cases = {
        "euphoria_default_mode2": (1, 2, 1, 1, 0),
        "mode3_hlsl": (1, 3, 1, 1, 0),
        "point_nomip": (1, 1, 0, 0, -1),
        "anisotropic_linear_mip": (1, 2, 2, 2, 1),
    }
    out = {}
    for name, params in cases.items():
        d = SamplerDev()
        d.run_init(*params)
        out[name] = {
            "inputs": {
                "d3d_on": params[0],
                "present_mode": params[1],
                "cfg_mag": params[2],
                "cfg_min": params[3],
                "cfg_mip": params[4],
            },
            "fvf": d.fvf,
            "render_states": d.render_states,
            "samplers": decode_samplers(d.samplers),
            "backbuffer_calls": d.backbuffer_calls,
        }

    # Verify Euphoria startup default (yscfg.dat dword[8]=1 -> present_mode=2, mag=1, min=1, mip=0).
    default_s = out["euphoria_default_mode2"]["samplers"]
    stage0 = {s["state"]: s["label"] for s in default_s if s["stage"] == 0}
    assert stage0 == {
        "MAGFILTER": "LINEAR",
        "MINFILTER": "LINEAR",
        "MIPFILTER": "POINT",
        "ADDRESSU": "CLAMP",
        "ADDRESSV": "CLAMP",
    }, stage0
    assert out["euphoria_default_mode2"]["fvf"] == ["0x444"]
    assert out["mode3_hlsl"]["fvf"] == ["0x844"]
    assert out["point_nomip"]["fvf"] == ["0x144"]
    p0 = {s["state"]: s["label"] for s in out["point_nomip"]["samplers"] if s["stage"] == 0}
    assert p0["MAGFILTER"] == "POINT" and p0["MINFILTER"] == "POINT" and p0["MIPFILTER"] == "NONE"

    dst = EVIDENCE_ROOT / "render_sampler_vectors.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps({k: {"fvf": v["fvf"], "stage0": {s["state"]: s["label"] for s in v["samplers"] if s["stage"] == 0}} for k, v in out.items()}, indent=2))
    print(f"render sampler vectors: {len(out)}/{len(out)} passed -> {dst}")


if __name__ == "__main__":
    main()
