#!/usr/bin/env python3
"""Scheduler vectors on the real task loop (`0x404208`): base task order, WAIT frames, the
click wait, the frame-timestamp skip, TASKEND's unlink (`0x449f14`) and a task created during a
pass (RE-EUPHORIA.md §8.2 scheduler rules). Synthetic task nodes/contexts and marker handlers
stand in for the script handlers; the WinAPI stubs the loop calls return 0.

`--game` runs the same scenarios on game/euphoriaHD.exe with every function, WinAPI slot and
global resolved through the generated maps (`game_map.py`); the task/manager/context layout is
paired field for field. Output `scheduler_vectors{_game}.json` and
`scheduler_vectors_game_diff.json`.
"""

import json
import struct
import sys
from collections import deque

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP

from common import EVIDENCE_ROOT

GAME = "--game" in sys.argv
if GAME:
    import game_map
    from uc_cgact_game import GameEngine as Engine

    LOOP = game_map.game_function(0x404208)
    UNLINK = game_map.game_function(0x449F14)
    RET0 = {game_map.displacement(0x404208, 0x56D3DC), game_map.game_function(0x404598)}
    QPC = game_map.displacement(0x404208, 0x56D3A0)
    G_ = {
        a: game_map.displacement(0x404208, a)
        for a in (
            0x7E04C4,
            0x7E04C8,
            0x7E0158,
            0x7E015C,
            0x596700,
            0x7E0288,
            0x7E05E8,
            0x7E0274,
        )
    }
else:
    from uc_kernels import Engine

    LOOP, UNLINK = 0x404208, 0x449F14
    RET0 = {0x56D3DC, 0x404598}
    QPC = 0x56D3A0
    G_ = {
        a: a
        for a in (
            0x7E04C4,
            0x7E04C8,
            0x7E0158,
            0x7E015C,
            0x596700,
            0x7E0288,
            0x7E05E8,
            0x7E0274,
        )
    }
SUFFIX = "_game" if GAME else ""


class Scheduler(Engine):
    def __init__(self):
        super().__init__()
        self.u = self.uc
        self.DATA = 0x12000000
        self.u.mem_map(self.DATA, 0x200000)
        self.order = []
        self.markers = {}
        self.nodes = {}
        self.trace = deque(maxlen=30)
        self.u.hook_add(UC_HOOK_CODE, self.code)

    def ret(self, v=0):
        sp = self.u.reg_read(UC_X86_REG_ESP)
        dst = self.r32(sp)
        self.u.reg_write(UC_X86_REG_ESP, sp + 4)
        self.u.reg_write(UC_X86_REG_EIP, dst)
        self.u.reg_write(UC_X86_REG_EAX, v)

    def r32(self, a):
        return struct.unpack("<I", self.u.mem_read(a, 4))[0]

    def code(self, u, a, s, d):
        self.trace.append(hex(a))
        if a in RET0:
            self.ret(0)
            return
        if a == QPC:
            p = u.reg_read(UC_X86_REG_ESP) + 4
            dst = self.r32(p)
            u.mem_write(dst, b"\0" * 8)
            self.ret(0)
            return
        if a in self.markers:
            cur = self.r32(G_[0x7E04C4])
            self.order.append(self.markers[a].get(cur, hex(cur)))
            self.ret(0xFFFFFFFF)
            return

    def manager(self, names):
        M = self.DATA + 0x40000
        self.p32(M, M + 0x1000)
        self.p32(M + 0x20, len(names))
        for i, name in enumerate(names):
            node = M + 0x1000 + i * 0x100
            ctx = M + 0x3000 + i * 0x2000
            handlers = M + 0x20000 + i * 0x1000
            table = M + 0x30000 + i * 0x1000
            self.u.mem_write(node, b"\0" * 0x100)
            self.u.mem_write(ctx, b"\0" * 0x2000)
            self.p32(node + 0x34, ctx)
            self.p32(node, ctx)
            self.p32(node + 4, ctx + 8)
            self.p32(node + 0x10, M)
            self.p32(ctx, 1)
            self.p32(ctx + 4, 0)
            self.u.mem_write(ctx + 0x30, b"\0")
            self.u.mem_write(ctx + 9, b"\0")
            self.p32(ctx + 0x8010, 0)
            self.p32(ctx + 0x8014, table)
            self.p32(table, handlers)
            self.p32(handlers, 0x0F000100 + i)
            self.u.mem_write(ctx + 0x8004, b"\x01\x01")
            self.p32(ctx + 0x8008, 0)
            self.p32(ctx + 0x800C, 0)
            self.markers[0x0F000100 + i] = {ctx: name, node: name}
            self.nodes[name] = (node, ctx, handlers)
            if i:
                self.p32(M + 0x1000 + (i - 1) * 0x100 + 0xC, node)
                self.p32(node + 8, M + 0x1000 + (i - 1) * 0x100)
        self.p32(G_[0x7E0158], 0)
        self.p32(G_[0x7E015C], 0)
        self.p32(G_[0x7E04C4], 0)
        self.p32(G_[0x7E04C8], 0)
        self.u.mem_write(G_[0x596700], b"\0")
        self.u.mem_write(G_[0x7E0288], b"\x01")
        self.u.mem_write(G_[0x7E05E8], b"\0")
        self.u.mem_write(G_[0x7E0274], b"\0")
        return M

    def run_loop(self, M):
        self.order = []
        self.custom(LOOP, M, 0, 0, [])
        return list(self.order)


def run():
    out = {}
    s = Scheduler()
    M = s.manager(["A", "B", "C"])
    out["base_order"] = s.run_loop(M)
    assert out["base_order"] == ["C", "B", "A"]

    passes = []
    for wait in (2, 1, 0):
        frame_s = Scheduler()
        frame_M = frame_s.manager(["A", "B", "C"])
        frame_s.p32(frame_s.nodes["B"][1] + 0x8008, wait)
        passes.append(
            {
                "wait_before": wait,
                "order": frame_s.run_loop(frame_M),
                "wait_after": frame_s.r32(frame_s.nodes["B"][1] + 0x8008),
            }
        )
    assert [x["order"] for x in passes] == [
        ["C", "A"],
        ["C", "B", "A"],
        ["C", "B", "A"],
    ], passes
    out["wait_frames"] = {"frames": passes}

    s = Scheduler()
    M = s.manager(["A", "B", "C"])
    s.u.mem_write(s.nodes["B"][1] + 9, b"\x01")
    order = s.run_loop(M)
    assert order == ["C", "A"], order
    out["click_wait"] = {
        "order": order,
        "waiting_task_remains_current": s.r32(G_[0x7E04C4]) == s.nodes["B"][1],
    }

    s = Scheduler()
    M = s.manager(["A", "B", "C"])
    s.p32(s.nodes["A"][1], 1)
    s.p32(s.nodes["B"][1], 2)
    s.p32(s.nodes["C"][1], 3)
    s.p32(G_[0x7E0158], 2)
    s.p32(G_[0x7E015C], 0)
    order = s.run_loop(M)
    assert order == ["C", "A"], order
    out["frame_timestamp_skip"] = {
        "order": order,
        "skipped": "B",
        "global_timestamp": [2, 0],
    }

    s = Scheduler()
    M = s.manager(["A", "B", "C"])
    bnode = s.nodes["B"][0]
    s.custom(UNLINK, bnode, 0, 0, [])
    head = s.r32(M)
    first_next = s.r32(head + 0xC)
    assert (
        head == s.nodes["A"][0]
        and first_next == s.nodes["C"][0]
        and s.r32(M + 0x20) == 2
    )
    out["taskend_unlink"] = {"head": "A", "after_head": "C", "count": 2}

    s = Scheduler()
    M = s.manager(["A", "B", "C"])
    new = s.DATA + 0x50000
    nctx = s.DATA + 0x51000
    nh = s.DATA + 0x52000
    ntab = s.DATA + 0x53000
    s.u.mem_write(new, b"\0" * 0x100)
    s.u.mem_write(nctx, b"\0" * 0x2000)
    s.p32(new + 0x34, nctx)
    s.p32(nctx, 1)
    s.p32(nctx + 4, 0)
    s.u.mem_write(nctx + 0x30, b"\0")
    s.u.mem_write(nctx + 9, b"\0")
    s.p32(nctx + 0x8010, 0)
    s.p32(nctx + 0x8014, ntab)
    s.p32(ntab, nh)
    s.p32(nh, 0x0F000103)
    s.u.mem_write(nctx + 0x8004, b"\x01\x01")
    s.p32(nctx + 0x8008, 0)
    s.p32(nctx + 0x800C, 0)
    s.u.mem_write(G_[0x7E0158], b"\0")
    s.u.mem_write(G_[0x7E015C], b"\0")
    s.u.mem_write(G_[0x596700], b"\0")
    s.u.mem_write(G_[0x7E0288], b"\x01")
    s.u.mem_write(G_[0x7E05E8], b"\0")
    s.u.mem_write(G_[0x7E0274], b"\0")
    old_head = s.r32(M)
    s.p32(M, new)
    s.p32(new + 0xC, old_head)
    s.p32(old_head + 8, new)
    s.p32(M + 0x20, 4)
    s.markers[0x0F000103] = {nctx: "D", new: "D"}
    order = s.run_loop(M)
    assert order == ["C", "B", "A", "D"], order
    out["new_task_first_run"] = {
        "order": order,
        "insertion": "head",
        "first_run": "end of the current scheduler pass after older tasks",
    }
    return out


def main():
    out = run()
    if GAME:
        out["twins"] = {
            "loop": f"{LOOP:#x}",
            "taskend_unlink": f"{UNLINK:#x}",
            "ret0_stubs": sorted(f"{a:#x}" for a in RET0),
            "qpc_stub": f"{QPC:#x}",
            "globals": {f"{k:#x}": f"{v:#x}" for k, v in sorted(G_.items())},
        }
    with open(EVIDENCE_ROOT / f"scheduler_vectors{SUFFIX}.json", "w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    print(f"scheduler vectors{SUFFIX}: {len(out)}/{len(out)} passed")
    if GAME:
        sdk = json.loads((EVIDENCE_ROOT / "scheduler_vectors.json").read_text())
        report = {
            key: {"identical": sdk[key] == json.loads(json.dumps(value))}
            for key, value in out.items()
            if key != "twins"
        }
        report["identical_cases"] = sum(1 for r in report.values() if r["identical"])
        (EVIDENCE_ROOT / "scheduler_vectors_game_diff.json").write_text(
            json.dumps(report, indent=1) + "\n"
        )
        print(
            f"scheduler vectors game vs sdk: {report['identical_cases']}/{len(report) - 1} identical"
        )


if __name__ == "__main__":
    main()
