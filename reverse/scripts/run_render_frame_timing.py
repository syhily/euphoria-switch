#!/usr/bin/env python3
import json
import struct
from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP
from uc_compositor import Compositor

FRAME_FUNCS = {
    0x41208C: "pre_tick_0x41208c",
    0x404208: "vm_scheduler_0x404208",
    0x426C74: "ea_flush_0x426c74",
    0x408618: "window_compose_0x408618",
    0x412644: "frame_pace_0x412644",
    0x412748: "fullscreen_menu_0x412748",
    0x40F424: "window_present_0x40f424",
    0x412858: "fps_draw_inc_0x412858",
    0x412864: "dirty_clear_tree_0x412864",
}


class FrameTiming(Compositor):
    def __init__(self, rerun_once=False, pace_return=0, skip_prev=0):
        super().__init__()
        self.rerun_once = rerun_once
        self.pace_return = pace_return
        self.vm_runs = 0
        self.frame_log = []
        self.compose_inside_tick = False

        # Set up 4 window slots at 0x7e06ec..0x7e06f8 (window 0 active, 1..3 NULL/hidden).
        self.WIN0 = self.alloc(0x400, fill=0)
        self.e.p32(0x7E06EC, self.WIN0)
        self.e.p32(0x7E06F0, 0)
        self.e.p32(0x7E06F4, 0)
        self.e.p32(0x7E06F8, 0)
        self.u.mem_write(self.WIN0 + 0x18, b"\x01")  # window visible

        # Add root layer set W and one child layer A.
        w_node, _ = self.add_node("W", None, 2, 2, is_group=True)
        self.add_node("A", "W", 2, 2, z=10, pixels=[[10, 20, 30, 255]] * 4, flag7e=0)
        self.e.p32(self.WIN0 + 0x124, w_node)
        self.mark_full_dirty("W")

        # Main frame globals: not quitting, not paused, already shown window, no popup menu.
        self.u.mem_write(0x7E0370, b"\x00")
        self.u.mem_write(0x7E05E8, b"\x00")
        self.u.mem_write(0x7E0248, b"\x00\x00\x00\x00")
        self.u.mem_write(0x7E0254, b"\x00")
        self.u.mem_write(0x7E024C, b"\x00\x00\x00\x00")
        self.u.mem_write(0x5B3600, bytes([skip_prev]))
        self.u.mem_write(0x596758, b"\x00")
        self.e.p32(0x7E0504, 0)
        self.e.p32(0x7E0508, 0)
        self.u.mem_write(0x5B3604, b"\x01")
        self.u.mem_write(0x7E0314, b"\x00")
        self.e.p32(0x7E04A4, self.DATA + 0x700)
        self.e.p32(self.DATA + 0x700, w_node)

    def _hook_code(self, u, a, size, ud):
        if a in FRAME_FUNCS:
            label = FRAME_FUNCS[a]
            if a == 0x41208C:
                self.frame_log.append(label)
                self._ret(0)
                return
            if a == 0x404208:
                self.vm_runs += 1
                self.frame_log.append(f"{label}#{self.vm_runs}")
                if self.rerun_once and self.vm_runs == 1:
                    self.u.mem_write(0x7E06C0, b"\x01")
                self._ret(0)
                return
            if a == 0x426C74:
                n = self.node_names.get(u.reg_read(UC_X86_REG_EAX), hex(u.reg_read(UC_X86_REG_EAX)))
                self.frame_log.append(f"{label}({n})")
                super()._hook_code(u, a, size, ud)
                return
            if a == 0x408618:
                ecx = u.reg_read(UC_X86_REG_ECX)
                if ecx != 0:
                    self.frame_log.append(label)
                    super()._hook_code(u, a, size, ud)
                else:
                    self._ret(0)
                return
            if a == 0x412644:
                self.frame_log.append(label)
                self._ret(self.pace_return)
                return
            if a == 0x412748:
                self.frame_log.append(label)
                self._ret(0)
                return
            if a == 0x40F424:
                ecx = u.reg_read(UC_X86_REG_ECX)
                if ecx != 0:
                    self.frame_log.append(label)
                    super()._hook_code(u, a, size, ud)
                else:
                    self._ret(0)
                return
            if a == 0x412858:
                self.frame_log.append(label)
                super()._hook_code(u, a, size, ud)
                return
            if a == 0x412864:
                n = self.node_names.get(u.reg_read(UC_X86_REG_EAX), hex(u.reg_read(UC_X86_REG_EAX)))
                self.frame_log.append(f"{label}({n})")
                super()._hook_code(u, a, size, ud)
                return
        if a == 0x40F538:
            # Intercept actual Win32/D3D blit inside 0x40f424 (thiscall, 1 stack arg -> ret 4).
            esp = u.reg_read(UC_X86_REG_ESP)
            img = self.r32(esp + 4)
            p = self.r32(img + 0x90)
            px0 = list(self.u.mem_read(p, 4))
            self.frame_log.append(f"present_0x40f538(px0={px0})")
            dst = self.r32(esp)
            self.u.reg_write(UC_X86_REG_ESP, esp + 8)
            self.u.reg_write(UC_X86_REG_EIP, dst)
            self.u.reg_write(UC_X86_REG_EAX, 0)
            return
        if a == 0x421911:
            self.frame_log.append("compose_0x421911")
        super()._hook_code(u, a, size, ud)

    def run_tick(self):
        self.frame_log = []
        self.e.cdecl(0x403F2C, [])
        return list(self.frame_log)


def case_normal_frame():
    f = FrameTiming()
    # Set pending E=1, A=128 on A so 0x426c74 visibly commits BEFORE 0x421911!
    img_a = f.r32(f.nodes["A"] + 0x34)
    f.u.mem_write(img_a + 0x84, struct.pack("<h", 128))
    f.u.mem_write(img_a + 0x86, b"\x01")
    log = f.run_tick()
    w_img = f.r32(f.nodes["W"] + 0x34)
    dirty_after = {
        "valid_48": f.u.mem_read(w_img + 0x48, 1)[0],
        "subtree_4a": f.u.mem_read(w_img + 0x4A, 1)[0],
    }
    assert log == [
        "pre_tick_0x41208c",
        "vm_scheduler_0x404208#1",
        "ea_flush_0x426c74(W)",
        "ea_flush_0x426c74(A)",
        "window_compose_0x408618",
        "compose_0x421911",
        "frame_pace_0x412644",
        "fullscreen_menu_0x412748",
        "window_present_0x40f424",
        "present_0x40f538(px0=[5, 10, 15, 128])",
        "fps_draw_inc_0x412858",
        "dirty_clear_tree_0x412864(W)",
        "dirty_clear_tree_0x412864(A)",
    ], log
    assert dirty_after == {"valid_48": 0, "subtree_4a": 0}, dirty_after
    assert f.img_meta("A")["live_a"] == 128
    return {"events": log, "dirty_after_clear": dirty_after, "a_live_alpha": f.img_meta("A")["live_a"]}


def case_rerun_0x7e06c0():
    f = FrameTiming(rerun_once=True)
    log = f.run_tick()
    assert log[:5] == [
        "pre_tick_0x41208c",
        "vm_scheduler_0x404208#1",
        "vm_scheduler_0x404208#2",
        "ea_flush_0x426c74(W)",
        "ea_flush_0x426c74(A)",
    ], log
    return {"events": log, "vm_runs": f.vm_runs}


def case_frame_skip():
    f = FrameTiming(skip_prev=1, pace_return=0)
    img_a = f.r32(f.nodes["A"] + 0x34)
    f.u.mem_write(img_a + 0x84, struct.pack("<h", 64))
    f.u.mem_write(img_a + 0x86, b"\x01")
    log = f.run_tick()
    w_img = f.r32(f.nodes["W"] + 0x34)
    dirty_after = {
        "valid_48": f.u.mem_read(w_img + 0x48, 1)[0],
        "subtree_4a": f.u.mem_read(w_img + 0x4A, 1)[0],
    }
    assert log == [
        "pre_tick_0x41208c",
        "vm_scheduler_0x404208#1",
        "ea_flush_0x426c74(W)",
        "ea_flush_0x426c74(A)",
        "frame_pace_0x412644",
        "fullscreen_menu_0x412748",
    ], log
    # E/A still committed, while compose/present/dirty-clear were skipped!
    assert f.img_meta("A")["live_a"] == 64
    assert dirty_after == {"valid_48": 1, "subtree_4a": 1}, dirty_after
    assert f.u.mem_read(0x5B3600, 1)[0] == 0
    return {
        "events": log,
        "a_live_alpha": f.img_meta("A")["live_a"],
        "dirty_preserved": dirty_after,
        "next_skip_flag": f.u.mem_read(0x5B3600, 1)[0],
    }


def case_group_sxsy_early_compose():
    f = FrameTiming()
    f.add_node("G", "W", 2, 2, z=20, is_group=True)
    f.add_node("C", "G", 2, 2, z=5, pixels=[[100, 100, 100, 255]] * 4, flag7e=0)
    # Set pending A=128 on C, then resize group G/ via real CG[ID='G/' SX=3]
    img_c = f.r32(f.nodes["C"] + 0x34)
    f.u.mem_write(img_c + 0x84, struct.pack("<h", 128))
    f.u.mem_write(img_c + 0x86, b"\x01")
    f.frame_log = []
    ret = f.run_cg([(0, b"G/"), (6, 3)])
    assert ret == 0, ret
    assert "ea_flush_0x426c74(W)" in f.frame_log and "compose_0x421911" in f.frame_log, f.frame_log
    assert f.frame_log.index("ea_flush_0x426c74(W)") < f.frame_log.index("compose_0x421911")
    assert f.img_meta("C")["live_a"] == 128
    assert f.img_meta("G")["w"] == 3 and f.img_meta("G")["h"] == 2
    return {
        "events_during_cg_group_sx": f.frame_log,
        "child_live_alpha_after_cg": f.img_meta("C")["live_a"],
        "group_size": [f.img_meta("G")["w"], f.img_meta("G")["h"]],
        "group_pixel0": f.pixels("G")[0],
    }


def main():
    out = {
        "normal_frame": case_normal_frame(),
        "rerun_flag_0x7e06c0": case_rerun_0x7e06c0(),
        "frame_skip_0x5b3600": case_frame_skip(),
        "group_sxsy_early_commit_and_compose": case_group_sxsy_early_compose(),
    }
    dst = EVIDENCE_ROOT / "render_frame_timing_vectors.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    print(f"render frame timing vectors: {len(out)}/{len(out)} passed -> {dst}")


if __name__ == "__main__":
    main()
