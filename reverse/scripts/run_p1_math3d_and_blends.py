#!/usr/bin/env python3
"""P1 Unicorn vectors:
1. Real game binary `game/euphoriaHD.exe` MATH3D (0x441a2c) across all 4 branches + INT target vs yu-rt::math3d_project.
2. Real CPU compositor (0x421911) blend ground-truth for MODE=1,3,5,6,7,9 across A and pixel alpha.
"""
import json
import math
import struct
from pathlib import Path
import pefile
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP
from common import EVIDENCE_ROOT,new_uc
from uc_cmd import GAME, write_diff
if GAME:
    # The blend cases through the game build's CPU compositor (its per-pixel Normal and
    # full-effect Screen kernels differ from 0.474's, RE-EUPHORIA.md §15.1b).
    import game_map
    from uc_compositor_game import Compositor
    TWINS = {"compose": game_map.game_function(0x421911), "blend_table_init": game_map.game_function(0x453650)}
else:
    from uc_compositor import Compositor

REPO_ROOT = EVIDENCE_ROOT.parent.parent


def rust_math3d_project(lno, lbg, parent, wsx, wsy, tip, pos_scale, flt):
    f = lambda n: flt[n] if 0 <= n < len(flt) else 0.0
    cam_x = f(3) * pos_scale + f(28)
    cam_y = f(4) * pos_scale + f(29)
    cam_z = f(5) + f(30)
    def_z = f(27)
    mx = f(20) / 100.0
    my = f(21) / 100.0
    if tip != 0:
        x = f(13) * pos_scale - f(18) * f(16) / 100.0
        y = f(14) * pos_scale - f(19) * f(17) / 100.0
        return (x, y, f(16), f(17))
    z_bg = math.pow(2.0, (cam_z + def_z - f(8)) / 100.0)
    z_layer = math.pow(2.0, (cam_z + def_z - f(15)) / 100.0)
    x = ((f(6) - f(9)) - cam_x * mx) * z_bg + f(11) * mx + wsx * 0.5
    y = f(12) * my + wsy * 0.5 + ((f(7) - f(10)) - cam_y * my) * z_bg
    if lno != lbg:
        bx = f(9) * z_bg + x
        by = y + f(10) * z_bg
        if parent == 0:
            x = bx + (f(13) * pos_scale * mx - f(18)) * z_layer
            y = by + (f(14) * pos_scale * my - f(19)) * z_layer
        else:
            z_layer = math.pow(2.0, (cam_z + def_z - f(24)) / 100.0)
            x = bx + (((f(13) + f(22)) * pos_scale * mx - f(18)) - f(25)) * z_layer
            y = by + (((f(14) + f(23)) * pos_scale * my - f(19)) - f(26)) * z_layer
    x += f(18) * (100.0 - f(16)) * z_layer / 100.0
    y += f(19) * (100.0 - f(17)) * z_layer / 100.0
    return (x, y, f(16) * z_layer, f(17) * z_layer)


class EuphoriaMath3dHarness:
    STACK = 0x09000000
    HEAP = 0x10000000
    RET = 0x0F000000

    def __init__(self):
        exe = REPO_ROOT / "game" / "euphoriaHD.exe"
        pe = pefile.PE(str(exe), fast_load=False)
        img = pe.get_memory_mapped_image()
        self.u = new_uc()
        base = pe.OPTIONAL_HEADER.ImageBase
        sz = (len(img) + 0xFFF) & ~0xFFF
        self.u.mem_map(base, sz)
        self.u.mem_write(base, img)
        self.u.mem_map(self.STACK, 0x200000)
        self.u.mem_map(self.HEAP, 0x400000)
        self.u.mem_map(self.RET, 0x1000)
        self.u.mem_write(self.RET, b"\x90" * 16)
        self.hp = self.HEAP
        self.vars_tbl = self.alloc(0x8000)
        self.p32(0x7E447C, self.vars_tbl)
        self.errors = []
        self.u.hook_add(UC_HOOK_CODE, self._hook_code)

    def alloc(self, n):
        p = self.hp
        self.hp = (self.hp + n + 15) & ~15
        self.u.mem_write(p, b"\x00" * n)
        return p

    def p32(self, a, v):
        self.u.mem_write(a, struct.pack("<I", v & 0xFFFFFFFF))

    def r32(self, a):
        return struct.unpack("<I", self.u.mem_read(a, 4))[0]

    def p64(self, a, v):
        self.u.mem_write(a, struct.pack("<q", v))

    def _hook_code(self, u, a, size, ud):
        if a == 0x420415:  # command arg parser — args pre-loaded in 0x662a40/41 & 0x662340
            esp = u.reg_read(UC_X86_REG_ESP)
            ret = self.r32(esp)
            u.reg_write(UC_X86_REG_ESP, esp + 4)
            u.reg_write(UC_X86_REG_EAX, 0)
            u.reg_write(UC_X86_REG_EIP, ret)
            return
        if a == 0x45EF50:  # error handler
            esp = u.reg_read(UC_X86_REG_ESP)
            ret = self.r32(esp)
            self.errors.append(self.r32(esp + 4))
            u.reg_write(UC_X86_REG_ESP, esp + 4)
            u.reg_write(UC_X86_REG_EAX, 0)
            u.reg_write(UC_X86_REG_EIP, ret)
            return

    def decl_array(self, slot, vtype, vals):
        desc = self.alloc(0x40)
        self.u.mem_write(desc, bytes([vtype, 1]))
        self.p32(desc + 4, len(vals))
        self.p64(desc + 0x28, len(vals))
        buf = self.alloc(len(vals) * 8)
        if vtype == 1:
            for i, v in enumerate(vals):
                self.p64(buf + i * 8, int(v))
            self.p32(desc + 0x30, buf)
            # MATH3D reads input slots from +0x34 unconditionally, then checks vtype on writeback
            fbuf = self.alloc(len(vals) * 8)
            for i, v in enumerate(vals):
                self.u.mem_write(fbuf + i * 8, struct.pack("<d", float(v)))
            self.p32(desc + 0x34, fbuf)
        elif vtype == 2:
            for i, v in enumerate(vals):
                self.u.mem_write(buf + i * 8, struct.pack("<d", float(v)))
            self.p32(desc + 0x34, buf)
        self.p32(self.vars_tbl + slot * 4, desc)
        return desc, buf

    def run_math3d(self, int_vals, flt_vals, out_vtype=2):
        # Slot >= 1000 uses direct user-var array path in 0x441a2c
        self.decl_array(1050, 1, int_vals)
        _, out_buf = self.decl_array(1051, out_vtype, flt_vals)
        self.u.mem_write(0x662A40, bytes([1, 2]))
        self.p32(0x662340 + 4, 1050)
        self.p32(0x662340 + 8, 1051)
        self.errors = []
        esp = self.STACK + 0x100000
        esp -= 4
        self.p32(esp, self.RET)
        self.u.reg_write(UC_X86_REG_ESP, esp)
        self.u.emu_start(0x441A2C, self.RET, count=10_000_000)
        ret = self.u.reg_read(UC_X86_REG_EAX)
        if out_vtype == 2:
            out = [struct.unpack("<d", self.u.mem_read(out_buf + i * 8, 8))[0] for i in range(31, 35)]
        else:
            out = [struct.unpack("<q", self.u.mem_read(out_buf + i * 8, 8))[0] for i in range(31, 35)]
        return ret, out, self.errors[:]


def case_euphoria_math3d():
    h = EuphoriaMath3dHarness()
    # Non-trivial float array covering all 31 input indices (0..30) + 4 output slots (31..34)
    base_flt = [0.0] * 36
    base_flt[3] = 40.0    # cam_x
    base_flt[4] = -25.0   # cam_y
    base_flt[5] = 30.0    # cam_z
    base_flt[6] = 120.0   # bg_x
    base_flt[7] = 80.0    # bg_y
    base_flt[8] = 10.0    # bg_z
    base_flt[9] = 16.0    # bg_ox
    base_flt[10] = 12.0   # bg_oy
    base_flt[11] = 5.0    # bg_shift_x
    base_flt[12] = -7.0   # bg_shift_y
    base_flt[13] = 200.0  # obj_x
    base_flt[14] = -60.0  # obj_y
    base_flt[15] = -20.0  # obj_z
    base_flt[16] = 150.0  # scale_x %
    base_flt[17] = 80.0   # scale_y %
    base_flt[18] = 50.0   # pivot_x
    base_flt[19] = 30.0   # pivot_y
    base_flt[20] = 75.0   # mx %
    base_flt[21] = 125.0  # my %
    base_flt[22] = 15.0   # parent_x
    base_flt[23] = -10.0  # parent_y
    base_flt[24] = -50.0  # parent_z
    base_flt[25] = 8.0    # parent_ox
    base_flt[26] = 4.0    # parent_oy
    base_flt[27] = 20.0   # def_z
    base_flt[28] = 3.5    # shake_x
    base_flt[29] = -2.5   # shake_y
    base_flt[30] = 10.0   # shake_z

    scenarios = [
        ("tip_mode", [0, 2, 1, 0, 0, 1024, 768, 1]),
        ("bg_layer_lno_eq_lbg", [0, 1, 1, 0, 0, 1024, 768, 0]),
        ("child_no_parent", [0, 2, 1, 0, 0, 1024, 768, 0]),
        ("child_with_parent", [0, 2, 1, 0, 1, 1024, 768, 0]),
    ]
    results = {}
    for name, iv in scenarios:
        ret, got, errs = h.run_math3d(iv, base_flt, out_vtype=2)
        exp = list(rust_math3d_project(iv[1], iv[2], iv[4], float(iv[5]), float(iv[6]), iv[7], 1.28, base_flt))
        diffs = [abs(a - b) for a, b in zip(got, exp)]
        assert ret == 0 and not errs, (name, ret, errs)
        # Under the process control word (0x027F, common.new_uc) the engine is IEEE double and the
        # Rust f64 projection is bit-exact; the 1e-5 residuals recorded earlier were the Unicorn
        # reset word rounding every x87 result to float.
        assert got == exp, (name, got, exp, diffs)
        results[name] = {
            "int_in": iv,
            "pos_scale": 1.28,
            "flt_in": base_flt,
            "exe_out_31_34": got,
            "rust_out_31_34": exp,
            "max_abs_err": max(diffs),
        }

    # Also test FLT passed as an INT array (vtype=1) to observe exact float->int conversion in euphoriaHD.exe!
    # Choose values giving fractional outputs like +3.7 and -3.7 (via tip_mode: x = f(13)*1.28 - f(18)*f(16)/100).
    # f(13)=3 -> 3.84; f(14)=-3 -> -3.84; f(16)=100; f(17)=100; f(18)=0; f(19)=0
    int_flt = [0] * 36
    int_flt[13] = 3
    int_flt[14] = -3
    int_flt[16] = 100
    int_flt[17] = 100
    r_int, got_int, err_int = h.run_math3d([0, 2, 1, 0, 0, 1024, 768, 1], int_flt, out_vtype=1)
    assert r_int == 0 and not err_int
    assert got_int == [3, -3, 100, 100], got_int
    results["int_array_conversion_pos3_84_neg3_84"] = {
        "flt_exact": [3 * 1.28, -3 * 1.28, 100.0, 100.0],
        "exe_int_out_31_34": got_int,
    }
    return results


def case_cpu_blend_modes():
    def run_one(mode, f7e, a, sa, dst, src):
        c = Compositor()
        c.add_node("root", None, 2, 2, is_group=True, pixels=[(0, 0, 0, 255)] * 4, flag7e=0, alpha=256)
        c.add_node("bg", "root", 2, 2, z=0, pixels=[dst] * 4, flag7e=0, mode=0, alpha=256)
        c.add_node("fg", "root", 2, 2, z=1, pixels=[(*src, sa)] * 4, flag7e=f7e, mode=mode, alpha=a)
        c.mark_full_dirty("root")
        c.compose("root")
        return list(c.pixels("root")[0])

    vectors = {}
    # Key cases: Screen (MODE=5, used by es_opsnow.yst), Multiply (MODE=3), Exclusion (MODE=9), Add (MODE=1), Lighten (6), Darken (7)
    for label, mode, dst, src in (
        ("mode1_add", 1, (100, 150, 200, 255), (80, 120, 200)),
        ("mode3_multiply", 3, (100, 150, 200, 255), (80, 120, 200)),
        ("mode3_multiply_grey", 3, (100, 100, 100, 255), (200, 200, 200)),
        ("mode5_screen", 5, (100, 150, 200, 255), (80, 120, 200)),
        ("mode5_screen_snow_fade", 5, (0, 0, 0, 255), (255, 255, 255)),
        ("mode6_lighten", 6, (100, 150, 200, 255), (200, 100, 50)),
        ("mode7_darken", 7, (100, 150, 200, 255), (80, 120, 200)),
        ("mode9_exclusion", 9, (100, 150, 200, 255), (80, 120, 200)),
    ):
        rows = []
        for f7e, a, sa in ((0, 256, 255), (0, 128, 255), (1, 256, 128), (1, 128, 255), (1, 128, 128)):
            rows.append({
                "flag7e": f7e, "A": a, "sa": sa,
                "rgba": run_one(mode, f7e, a, sa, dst, src),
            })
        vectors[label] = {"mode": mode, "dst": list(dst), "src_rgb": list(src), "cases": rows}
    return vectors


def main():
    out = {
        "euphoria_hd_math3d": case_euphoria_math3d(),
        "cpu_compositor_blends": case_cpu_blend_modes(),
    }
    dst = EVIDENCE_ROOT / f"p1_math3d_and_blends_vectors{'_game' if GAME else ''}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    if GAME:
        write_diff("p1_math3d_and_blends_vectors", out, TWINS)
    print(f"p1 math3d & blends vectors: 2/2 suites passed -> {dst}")


if __name__ == "__main__":
    main()
