#!/usr/bin/env python3
"""Frame-loop order on the real frame entry (`0x403f2c`): pre-tick, VM scheduler (and the rerun flag
`0x7e06c0`), E/A flush before compose, window compose, frame pacing, the fullscreen menu, the
window present with its blit, the FPS draw counter and the dirty-clear tree walk; the frame-skip
flag `0x5b3600`; the group `CG[ID='G/' SX=]` early flush and compose (RE-EUPHORIA.md §8.2.1).

`--game` runs the same cases on game/euphoriaHD.exe: every stage function, the frame entry, the
blit site (an instruction of the mapped presenter) and every global come from the generated maps
(`game_map`); the log labels keep the SDK addresses as identifiers. Output
`render_frame_timing_vectors{_game}.json` and `render_frame_timing_vectors_game_diff.json`.
"""

import json
import struct
import sys
from common import EVIDENCE_ROOT
from unicorn.x86_const import (
    UC_X86_REG_EAX,
    UC_X86_REG_ECX,
    UC_X86_REG_EIP,
    UC_X86_REG_ESP,
)

GAME = "--game" in sys.argv
if GAME:
    import game_map
    from uc_compositor_game import Compositor

    _stages = {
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
    FRAME_FUNCS = {game_map.game_function(sdk): label for sdk, label in _stages.items()}
    STAGE = {label: game_map.game_function(sdk) for sdk, label in _stages.items()}
    FRAME_ENTRY = game_map.game_function(0x403F2C)
    BLIT = game_map.instruction(0x40F538)
    COMPOSE = game_map.game_function(0x421911)
    G_ = {
        a: game_map.displacement(0x403F2C, a)
        for a in (
            0x7E0370,
            0x7E05E8,
            0x7E0248,
            0x7E0254,
            0x7E024C,
            0x5B3600,
            0x596758,
            0x7E0504,
            0x7E0508,
            0x5B3604,
            0x7E0314,
            0x7E04A4,
            0x7E06C0,
        )
    }
    WIN_TABLE = game_map.displacement(0x41208C, 0x7E06EC)
    WIN_VISIBLE, WIN_ROOT = 0x18, 0x124
    for d in (WIN_VISIBLE, WIN_ROOT):
        assert game_map.paired(0x408618, d, d), hex(d)
    PEND_A, PEND_A_FLAG = 0x8C, 0x8E
    for sdk, game in ((0x84, PEND_A), (0x86, PEND_A_FLAG)):
        assert game_map.paired(0x426C74, sdk, game), (hex(sdk), hex(game))
else:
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
    STAGE = {label: sdk for sdk, label in FRAME_FUNCS.items()}
    FRAME_ENTRY, BLIT, COMPOSE = 0x403F2C, 0x40F538, 0x421911
    G_ = {
        a: a
        for a in (
            0x7E0370,
            0x7E05E8,
            0x7E0248,
            0x7E0254,
            0x7E024C,
            0x5B3600,
            0x596758,
            0x7E0504,
            0x7E0508,
            0x5B3604,
            0x7E0314,
            0x7E04A4,
            0x7E06C0,
        )
    }
    WIN_TABLE = 0x7E06EC
    WIN_VISIBLE, WIN_ROOT = 0x18, 0x124
    PEND_A, PEND_A_FLAG = 0x84, 0x86
SUFFIX = "_game" if GAME else ""


class FrameTiming(Compositor):
    def __init__(self, rerun_once=False, pace_return=0, skip_prev=0):
        super().__init__()
        self._hook_addresses(tuple(FRAME_FUNCS) + (BLIT, COMPOSE))
        self.rerun_once = rerun_once
        self.pace_return = pace_return
        self.vm_runs = 0
        self.frame_log = []
        self.compose_inside_tick = False

        self.WIN0 = self.alloc(0x400, fill=0)
        for i in range(4):
            self.e.p32(WIN_TABLE + 4 * i, self.WIN0 if i == 0 else 0)
        self.u.mem_write(self.WIN0 + WIN_VISIBLE, b"\x01")

        w_node, _ = self.add_node("W", None, 2, 2, is_group=True)
        self.add_node("A", "W", 2, 2, z=10, pixels=[[10, 20, 30, 255]] * 4, flag7e=0)
        self.e.p32(self.WIN0 + WIN_ROOT, w_node)
        self.mark_full_dirty("W")

        self.u.mem_write(G_[0x7E0370], b"\x00")
        self.u.mem_write(G_[0x7E05E8], b"\x00")
        self.u.mem_write(G_[0x7E0248], b"\x00\x00\x00\x00")
        self.u.mem_write(G_[0x7E0254], b"\x00")
        self.u.mem_write(G_[0x7E024C], b"\x00\x00\x00\x00")
        self.u.mem_write(G_[0x5B3600], bytes([skip_prev]))
        self.u.mem_write(G_[0x596758], b"\x00")
        self.e.p32(G_[0x7E0504], 0)
        self.e.p32(G_[0x7E0508], 0)
        self.u.mem_write(G_[0x5B3604], b"\x01")
        self.u.mem_write(G_[0x7E0314], b"\x00")
        self.e.p32(G_[0x7E04A4], self.DATA + 0x700)
        self.e.p32(self.DATA + 0x700, w_node)

    def _hook_code(self, u, a, size, ud):
        if a in FRAME_FUNCS:
            label = FRAME_FUNCS[a]
            if a == STAGE["pre_tick_0x41208c"]:
                self.frame_log.append(label)
                self._ret(0)
                return
            if a == STAGE["vm_scheduler_0x404208"]:
                self.vm_runs += 1
                self.frame_log.append(f"{label}#{self.vm_runs}")
                if self.rerun_once and self.vm_runs == 1:
                    self.u.mem_write(G_[0x7E06C0], b"\x01")
                self._ret(0)
                return
            if a == STAGE["ea_flush_0x426c74"]:
                n = self.node_names.get(
                    u.reg_read(UC_X86_REG_EAX), hex(u.reg_read(UC_X86_REG_EAX))
                )
                self.frame_log.append(f"{label}({n})")
                super()._hook_code(u, a, size, ud)
                return
            if a == STAGE["window_compose_0x408618"]:
                ecx = u.reg_read(UC_X86_REG_ECX)
                if ecx != 0:
                    self.frame_log.append(label)
                    super()._hook_code(u, a, size, ud)
                else:
                    self._ret(0)
                return
            if a == STAGE["frame_pace_0x412644"]:
                self.frame_log.append(label)
                self._ret(self.pace_return)
                return
            if a == STAGE["fullscreen_menu_0x412748"]:
                self.frame_log.append(label)
                self._ret(0)
                return
            if a == STAGE["window_present_0x40f424"]:
                ecx = u.reg_read(UC_X86_REG_ECX)
                if ecx != 0:
                    self.frame_log.append(label)
                    super()._hook_code(u, a, size, ud)
                else:
                    self._ret(0)
                return
            if a == STAGE["fps_draw_inc_0x412858"]:
                self.frame_log.append(label)
                super()._hook_code(u, a, size, ud)
                return
            if a == STAGE["dirty_clear_tree_0x412864"]:
                n = self.node_names.get(
                    u.reg_read(UC_X86_REG_EAX), hex(u.reg_read(UC_X86_REG_EAX))
                )
                self.frame_log.append(f"{label}({n})")
                super()._hook_code(u, a, size, ud)
                return
        if a == BLIT:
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
        if a == COMPOSE:
            self.frame_log.append("compose_0x421911")
        super()._hook_code(u, a, size, ud)

    def run_tick(self):
        self.frame_log = []
        self.e.cdecl(FRAME_ENTRY, [])
        return list(self.frame_log)


def case_normal_frame():
    f = FrameTiming()
    img_a = f.r32(f.nodes["A"] + 0x34)
    f.u.mem_write(img_a + PEND_A, struct.pack("<h", 128))
    f.u.mem_write(img_a + PEND_A_FLAG, b"\x01")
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
    return {
        "events": log,
        "dirty_after_clear": dirty_after,
        "a_live_alpha": f.img_meta("A")["live_a"],
    }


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
    f.u.mem_write(img_a + PEND_A, struct.pack("<h", 64))
    f.u.mem_write(img_a + PEND_A_FLAG, b"\x01")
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
    assert f.img_meta("A")["live_a"] == 64
    assert dirty_after == {"valid_48": 1, "subtree_4a": 1}, dirty_after
    assert f.u.mem_read(G_[0x5B3600], 1)[0] == 0
    return {
        "events": log,
        "a_live_alpha": f.img_meta("A")["live_a"],
        "dirty_preserved": dirty_after,
        "next_skip_flag": f.u.mem_read(G_[0x5B3600], 1)[0],
    }


def case_group_sxsy_early_compose():
    f = FrameTiming()
    f.add_node("G", "W", 2, 2, z=20, is_group=True)
    f.add_node("C", "G", 2, 2, z=5, pixels=[[100, 100, 100, 255]] * 4, flag7e=0)
    img_c = f.r32(f.nodes["C"] + 0x34)
    f.u.mem_write(img_c + PEND_A, struct.pack("<h", 128))
    f.u.mem_write(img_c + PEND_A_FLAG, b"\x01")
    f.frame_log = []
    ret = f.run_cg([(0, b"G/"), (6, 3)])
    assert ret == 0, ret
    assert (
        "ea_flush_0x426c74(W)" in f.frame_log and "compose_0x421911" in f.frame_log
    ), f.frame_log
    assert f.frame_log.index("ea_flush_0x426c74(W)") < f.frame_log.index(
        "compose_0x421911"
    )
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
    dst = EVIDENCE_ROOT / f"render_frame_timing_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    print(f"render frame timing vectors{SUFFIX}: {len(out)}/{len(out)} passed -> {dst}")
    if GAME:
        sdk = json.loads(
            (EVIDENCE_ROOT / "render_frame_timing_vectors.json").read_text()
        )
        report = {
            k: {"identical": sdk[k] == json.loads(json.dumps(v))}
            for k, v in out.items()
        }
        report["identical_cases"] = sum(1 for r in report.values() if r["identical"])
        report["twins"] = {label: hex(addr) for label, addr in STAGE.items()}
        report["twins"].update(
            {
                "frame_entry": hex(FRAME_ENTRY),
                "blit": hex(BLIT),
                "compose": hex(COMPOSE),
                "window_table": hex(WIN_TABLE),
            }
        )
        (EVIDENCE_ROOT / "render_frame_timing_vectors_game_diff.json").write_text(
            json.dumps(report, indent=1) + "\n"
        )
        print(
            f"render frame timing vectors game vs sdk: {report['identical_cases']}/{len(report) - 2} identical"
        )


if __name__ == "__main__":
    main()
