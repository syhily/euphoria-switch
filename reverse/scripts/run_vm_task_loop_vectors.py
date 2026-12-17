#!/usr/bin/env python3
"""Phase-IV task-loop vectors on the real VM scheduler (`0x404208`).

`reverse/scripts/uc_task_loop.py` runs pre-bound synthetic and real YSTB `.ybn` script tables
through the real scheduler loop, LET/WAIT/CG/CGINFO handlers, real variable store declared from
the `ysv.ybn` variable image, and the real timer/cursor poll stubs. This suite records
deterministic multi-frame sequences for LET, WAIT FRAME/TIME, task ordering and wait gating,
CGINFO query returns, query-dependent IF branches, YSLB label resolution via
`label_flow_sequence` and on-demand cross-script loading via `cross_script_sequence`, and real
scenario scripts `yst00076`/`yst00082`/`yst00088`. `--game` runs the same scenarios on the game build through `game_map`;
output `vm_task_loop_vectors{_game}.json`, `_game_diff.json`, and flat TSV through
`flatten_evidence.py`.
"""

import json
import sys

from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff
from uc_task_loop import TaskLoop, cmd, let, pkt_int, pkt_str, pkt_var

if GAME:
    import game_map

    _loop_pairs = game_map.function_pairs(
        0x404208, game_map.game_function(0x404208), 0x600
    )
    FLAG_7E033C = int(_loop_pairs[hex(0x7E033C)][0], 16)
    SCREEN_W = int(_loop_pairs[hex(0x7E042C)][0], 16)
    SCREEN_H = int(_loop_pairs[hex(0x7E0430)][0], 16)
    EDGE_FLAGS = int(_loop_pairs[hex(0x5B3618)][0], 16)
else:
    FLAG_7E033C, SCREEN_W, SCREEN_H, EDGE_FLAGS = (
        0x7E033C,
        0x7E042C,
        0x7E0430,
        0x5B3618,
    )
SUFFIX = "_game" if GAME else ""


def run_let_sequence():
    t = TaskLoop()
    t.declare(1001, 1, init=[0])
    s = t.compile(
        [
            let(1001, pkt_int(5)),
            let(1001, pkt_int(7), op=1),
            let(1001, pkt_int(2), op=2),
            let(1001, pkt_int(3), op=3),
        ]
    )
    t.create_task("A", s)
    t.make_manager(t.tasks)
    snap = t.step_frame()
    assert snap["tasks"]["A"]["vars"]["1001"] == 30
    assert snap["errors"] == []
    return {"frames": [snap]}


def run_wait_frame_sequence():
    t = TaskLoop()
    t.declare(1001, 1, init=[0])
    s = t.compile(
        [
            let(1001, pkt_int(5)),
            cmd("WAIT", ("FRAME", pkt_int(2), 0, 0)),
            let(1001, pkt_int(7), op=1),
        ]
    )
    t.create_task("A", s)
    t.make_manager(t.tasks)
    frames = [t.step_frame() for _ in range(3)]
    assert frames[0]["tasks"]["A"]["pc"] == 2
    assert frames[0]["tasks"]["A"]["wait_frames"] == 2
    assert frames[0]["tasks"]["A"]["vars"]["1001"] == 5
    assert frames[1]["tasks"]["A"]["wait_frames"] == 1
    assert frames[1]["sentinel"] == []
    assert frames[2]["tasks"]["A"]["wait_frames"] == 0
    assert frames[2]["tasks"]["A"]["vars"]["1001"] == 12
    assert frames[2]["sentinel"] == [{"task": "A", "pc": 3}]
    return {"frames": frames}


def run_wait_time_sequence():
    t = TaskLoop()
    t.declare(1001, 1, init=[0])
    s = t.compile(
        [
            cmd("WAIT", ("TIME", pkt_int(5), 0, 0)),
            let(1001, pkt_int(9)),
        ]
    )
    t.create_task("A", s)
    t.make_manager(t.tasks)
    frames = [t.step_frame(clock=c) for c in (1000, 1004, 1005)]
    assert frames[0]["tasks"]["A"]["wait_deadline"] == 1005
    assert frames[1]["tasks"]["A"]["vars"]["1001"] == 0
    assert frames[1]["sentinel"] == []
    assert frames[2]["tasks"]["A"]["wait_deadline"] == 0
    assert frames[2]["tasks"]["A"]["vars"]["1001"] == 9
    assert frames[2]["sentinel"] == [{"task": "A", "pc": 2}]
    return {"frames": frames}


def run_scheduler_order():
    t = TaskLoop()
    for slot in (1001, 1002, 1003):
        t.declare(slot, 1, init=[0])
    a = t.compile([let(1001, pkt_int(1))])
    b = t.compile([let(1002, pkt_int(2))])
    c = t.compile([let(1003, pkt_int(3))])
    t.create_task("A", a, z=1)
    t.create_task("B", b, z=1)
    t.create_task("C", c, z=5)
    t.make_manager(t.tasks)
    snap = t.step_frame()
    order = [hit["task"] for hit in snap["sentinel"]]
    assert order == ["C", "B", "A"], order
    assert snap["tasks"]["A"]["vars"] == {
        "1001": 1,
        "1002": 2,
        "1003": 3,
    }
    return {"frames": [snap], "order": order}


def run_scheduler_wait_skip():
    t = TaskLoop()
    for slot in (1001, 1002, 1003):
        t.declare(slot, 1, init=[0])
    a = t.compile([let(1001, pkt_int(1))])
    b = t.compile([let(1002, pkt_int(2))])
    c = t.compile([let(1003, pkt_int(3))])
    t.create_task("A", a, z=1)
    t.create_task("B", b, z=1, wait_frames=2)
    t.create_task("C", c, z=5)
    t.make_manager(t.tasks)
    frames = [t.step_frame(), t.step_frame()]
    first = [hit["task"] for hit in frames[0]["sentinel"]]
    second = [hit["task"] for hit in frames[1]["sentinel"]]
    assert first == ["C", "A"], first
    assert second == ["C", "B", "A"], second
    return {"frames": frames}


def run_timestamp_skip_sequence():
    t = TaskLoop()
    t.declare(1001, 1, init=[0])
    s = t.compile([let(1001, pkt_int(5))])
    t.create_task("A", s)
    t.make_manager(t.tasks)
    ctx = t.tasks[0]["ctx"]
    t.e.p32(ctx, 0)
    t.e.p32(ctx + 4, 0)
    frames = [t.step_frame(), t.step_frame()]
    assert frames[0]["tasks"]["A"]["pc"] == 0
    assert frames[0]["tasks"]["A"]["vars"]["1001"] == 0
    assert frames[0]["sentinel"] == []
    assert frames[1]["tasks"]["A"]["pc"] == 1
    assert frames[1]["tasks"]["A"]["vars"]["1001"] == 5
    assert frames[1]["sentinel"] == [{"task": "A", "pc": 1}]
    return {"frames": frames}


def run_wait_frame_time_precedence():
    t = TaskLoop()
    t.declare(1001, 1, init=[0])
    s = t.compile(
        [
            cmd(
                "WAIT",
                ("FRAME", pkt_int(2), 0, 0),
                ("TIME", pkt_int(5), 0, 0),
            ),
            let(1001, pkt_int(7)),
        ]
    )
    t.create_task("A", s)
    t.make_manager(t.tasks)
    frames = [t.step_frame(clock=c) for c in (1000, 1001, 1002)]
    assert frames[0]["tasks"]["A"]["wait_frames"] == 2
    assert frames[0]["tasks"]["A"]["wait_deadline"] == 0
    assert frames[1]["tasks"]["A"]["wait_frames"] == 1
    assert frames[2]["tasks"]["A"]["wait_frames"] == 0
    assert frames[2]["tasks"]["A"]["vars"]["1001"] == 7
    return {"frames": frames}


def run_text_click_wait_sequence():
    t = TaskLoop()
    t.declare(1001, 1, init=[0])
    s = t.compile([let(1001, pkt_int(5))])
    t.create_task("A", s)
    t.make_manager(t.tasks)
    ctx = t.tasks[0]["ctx"]
    t.u.mem_write(ctx + 9, b"\x01")
    skipped = t.step_frame()
    assert skipped["tasks"]["A"]["pc"] == 0
    assert skipped["tasks"]["A"]["vars"]["1001"] == 0
    assert skipped["sentinel"] == []
    t.u.mem_write(ctx + 9, b"\x00")
    ran = t.step_frame()
    assert ran["tasks"]["A"]["pc"] == 1
    assert ran["tasks"]["A"]["vars"]["1001"] == 5
    assert ran["sentinel"] == [{"task": "A", "pc": 1}]
    return {"frames": [skipped, ran]}


def run_long_burst_sequence():
    t = TaskLoop()
    s = t.compile([cmd("S_INT") for _ in range(1100)])
    t.create_task("A", s)
    t.make_manager(t.tasks)
    snap = t.step_frame()
    assert snap["errors"] == []
    assert snap["tasks"]["A"]["pc"] == 1100
    assert snap["sentinel"] == [{"task": "A", "pc": 1100}]
    return {"frames": [snap]}


def run_per_command_state_sequence():
    t = TaskLoop()
    t.declare(1001, 1, init=[0])
    t.declare(1002, 1, init=[0])
    s = t.compile(
        [
            let(1001, pkt_int(5)),
            cmd("WAIT", ("FRAME", pkt_int(2), 0, 0)),
            let(1002, pkt_int(7)),
            let(1001, pkt_int(1), op=1),
        ]
    )
    t.create_task("A", s)
    t.make_manager(t.tasks)
    frames = [t.step_frame(record_commands=True) for _ in range(3)]
    assert [c["pc"] for c in frames[0]["commands"]] == [1, 2]
    assert frames[0]["commands"][1]["wait_frames"] == 2
    assert frames[1]["commands"] == []
    assert [c["vars"]["1001"] for c in frames[2]["commands"]] == [5, 6]
    assert frames[2]["commands"][0]["vars"]["1002"] == 7
    return {"frames": frames}


def run_cursor_edge_case(cursor):
    t = TaskLoop()
    s = t.compile([cmd("S_INT") for _ in range(1030)])
    t.create_task("A", s)
    t.make_manager(t.tasks)
    t.u.mem_write(FLAG_7E033C, b"\x01")
    t.e.p32(SCREEN_W, 1024)
    t.e.p32(SCREEN_H, 768)
    t.cursor = cursor
    snap = t.step_frame()
    assert snap["errors"] == []
    assert snap["tasks"]["A"]["pc"] == 1030
    assert snap["sentinel"] == [{"task": "A", "pc": 1030}]
    return {
        "frames": [snap],
        "cursor": list(cursor),
        "edge_flags": t.r32(EDGE_FLAGS),
    }


def run_cursor_edge_poll_sequence():
    top_left = run_cursor_edge_case((0, 0))
    bottom_right = run_cursor_edge_case((1023, 767))
    interior = run_cursor_edge_case((100, 100))
    assert top_left["edge_flags"] == 1
    assert bottom_right["edge_flags"] == 8
    assert interior["edge_flags"] == 0
    return {
        "top_left": top_left,
        "bottom_right": bottom_right,
        "interior": interior,
    }


def run_end_command_sequence():
    t = TaskLoop()
    t.declare(1001, 1, init=[0])
    t.declare(1002, 1, init=[0])
    sa = t.compile([let(1001, pkt_int(3)), cmd("END")])
    sb = t.compile([let(1002, pkt_int(9))])
    t.create_task("A", sa, z=5)
    t.create_task("B", sb, z=1)
    t.make_manager(t.tasks)
    frames = [t.step_frame(), t.step_frame()]
    assert frames[0]["tasks"]["A"]["vars"]["1001"] == 3
    assert frames[0]["tasks"]["B"]["pc"] == 0
    assert frames[0]["tasks"]["B"]["vars"]["1002"] == 0
    assert frames[0]["sentinel"] == []
    assert frames[1]["tasks"]["B"]["vars"]["1002"] == 9
    assert frames[1]["sentinel"] == [
        {"task": "A", "pc": 2},
        {"task": "B", "pc": 1},
    ]
    return {"frames": frames}


def run_multi_task_timer_wait_sequence():
    t = TaskLoop()
    t.declare(1001, 1, init=[0])
    t.declare(1002, 1, init=[0])
    sa = t.compile(
        [cmd("WAIT", ("TIME", pkt_int(5), 0, 0)), let(1001, pkt_int(9))]
    )
    sb = t.compile([let(1002, pkt_int(7))])
    t.create_task("A", sa, z=5)
    t.create_task("B", sb, z=1)
    t.make_manager(t.tasks)
    frames = [
        t.step_frame(clock=clock, record_commands=True)
        for clock in (1000, 1004, 1005)
    ]
    assert [c["task"] for c in frames[0]["commands"]] == ["A", "B"]
    assert frames[0]["commands"][0]["task_order"] == ["B", "A"]
    assert frames[0]["tasks"]["A"]["wait_deadline"] == 1005
    assert frames[0]["tasks"]["B"]["vars"]["1002"] == 7
    assert frames[0]["sentinel"] == [{"task": "B", "pc": 1}]
    assert frames[1]["commands"] == []
    assert frames[1]["tasks"]["A"]["wait_deadline"] == 1005
    assert frames[1]["sentinel"] == [{"task": "B", "pc": 1}]
    assert frames[2]["tasks"]["A"]["vars"]["1001"] == 9
    assert frames[2]["sentinel"] == [
        {"task": "A", "pc": 2},
        {"task": "B", "pc": 1},
    ]
    return {"frames": frames}


def run_loop_control_sequence():
    t = TaskLoop()
    t.declare(1001, 1, init=[0])
    s = t.compile(
        [
            cmd("LOOP", (None, pkt_int(3), 0, 0)),
            let(1001, pkt_int(1), op=1),
            cmd("LOOPEND"),
        ]
    )
    t.create_task("A", s)
    t.make_manager(t.tasks)
    snap = t.step_frame(record_commands=True)
    assert snap["errors"] == []
    assert snap["tasks"]["A"]["pc"] == 3
    assert snap["tasks"]["A"]["vars"]["1001"] == 3
    assert snap["sentinel"] == [{"task": "A", "pc": 3}]
    assert [c["pc"] for c in snap["commands"]] == [1, 2, 1, 2, 1, 2, 3]
    assert [c["vars"]["1001"] for c in snap["commands"]] == [0, 1, 1, 2, 2, 3, 3]
    return {"frames": [snap]}


def run_cg_query_sequence():
    t = TaskLoop()
    t.declare(1001, 1, init=[0])
    s = t.compile(
        [
            cmd(
                "CG",
                ("ID", pkt_str("L"), 1, 0),
                ("Z", pkt_int(1), 0, 0),
                ("FILE", pkt_str(""), 1, 0),
            ),
            cmd(
                "CGINFO",
                ("ID", pkt_str("L"), 1, 0),
                ("EXIST", pkt_int(1), 0, 0),
                ("LET", pkt_var(1001), 0, 0),
            ),
            cmd(
                "CGINFO",
                ("ID", pkt_str("L"), 1, 0),
                ("SX", pkt_int(1), 0, 0),
                ("LET", pkt_var(1001), 0, 0),
            ),
            cmd(
                "CGINFO",
                ("ID", pkt_str("L"), 1, 0),
                ("SY", pkt_int(1), 0, 0),
                ("LET", pkt_var(1001), 0, 0),
            ),
        ]
    )
    t.create_task("A", s)
    t.make_manager(t.tasks)
    snap = t.step_frame()
    assert snap["queries"] == [1, 1, 1], snap["queries"]
    layer = t.layer_row(":/W0/L")
    assert layer is not None and layer[0] == "image"
    assert layer[9] == 1 and layer[10] == 1
    return {"frames": [snap], "layer": layer}


def _query_branch_case(create_layer):
    t = TaskLoop()
    t.declare(1001, 1, init=[5])
    t.declare(1002, 1, init=[0])
    commands = []
    if create_layer:
        commands.append(
            cmd(
                "CG",
                ("ID", pkt_str("L"), 1, 0),
                ("Z", pkt_int(1), 0, 0),
                ("FILE", pkt_str(""), 1, 0),
            )
        )
    commands.extend(
        [
            cmd(
                "CGINFO",
                ("ID", pkt_str("L"), 1, 0),
                ("EXIST", pkt_int(1), 0, 0),
                ("LET", pkt_var(1001), 0, 0),
            ),
            cmd("IF", (None, pkt_var(1001), 0, 0)),
            let(1002, pkt_int(11)),
            cmd("IFBLEND"),
            let(1002, pkt_int(22)),
            cmd("IFEND"),
        ]
    )
    s = t.compile(commands)
    if_pc = len(commands) - 5
    else_pc = if_pc + 3
    endif_pc = if_pc + 4
    t.patch_if(s, if_pc, else_pc, endif_pc)
    t.create_task("A", s)
    t.make_manager(t.tasks)
    snap = t.step_frame(record_commands=True)
    assert snap["errors"] == [], snap["errors"]
    return t, snap


def run_query_branch_sequence():
    t_exist, snap_exist = _query_branch_case(True)
    assert snap_exist["queries"] == [1], snap_exist["queries"]
    assert t_exist.read_var(1001)["values"] == [1]
    assert t_exist.read_var(1002)["values"] == [11]
    t_missing, snap_missing = _query_branch_case(False)
    assert snap_missing["queries"] == [], snap_missing["queries"]
    assert t_missing.read_var(1001)["values"] == [0]
    assert t_missing.read_var(1002)["values"] == [22]
    return {
        "existing_layer": {"frames": [snap_exist]},
        "missing_layer": {"frames": [snap_missing]},
    }


def _real_script_case(script_id, slots):
    t = TaskLoop()
    for slot in slots:
        t.declare_ysv(slot, script_id)
    script = t.load_ystb(script_id)
    t.create_task("A", script, z=1)
    t.make_manager(t.tasks)
    snap = t.step_frame(record_commands=True)
    assert snap["errors"] == [], snap["errors"]
    cells = {}
    for slot in slots:
        values = t.read_var(slot)["values"]
        cells[str(slot)] = {
            str(i): (
                v.decode("latin-1") if isinstance(v, bytes) else v
            )
            for i, v in enumerate(values)
            if v
        }
    return {"frames": [snap], "script": script, "cells": cells}


def run_real_script_yst00076():
    out = _real_script_case(76, [0x471, 0x472])
    frame = out["frames"][0]
    assert frame["tasks"]["A"]["pc"] == 73
    assert len(frame["commands"]) == 73
    assert frame["tasks"]["A"]["vars"]["1137"].startswith(
        "array:1:128x128:16384:"
    )
    assert frame["tasks"]["A"]["vars"]["1138"].startswith(
        "array:3:128x128:16384:"
    )
    assert out["cells"]["1137"]["3843"] == 6
    assert out["cells"]["1138"]["3841"] == "cg/thumb_cg/"
    assert len(out["cells"]["1137"]) == 58
    assert len(out["cells"]["1138"]) == 12
    assert len({c["vars"]["1137"] for c in frame["commands"]}) > 1
    return {
        "frames": out["frames"],
        "script_id": 76,
        "command_count": out["script"]["length"],
        "ysc_version": out["script"]["version"],
        "nonzero_cells": out["cells"],
    }


def run_real_script_yst00082():
    out = _real_script_case(82, [0x471, 0x472])
    frame = out["frames"][0]
    assert frame["tasks"]["A"]["pc"] == 3
    assert out["cells"]["1137"] == {}
    assert out["cells"]["1138"] == {
        "2433": "op",
        "2434": "http://entacom.org/clockup/dl_enquete.htm",
    }
    assert len({c["vars"]["1138"] for c in frame["commands"]}) == 2
    return {
        "frames": out["frames"],
        "script_id": 82,
        "command_count": out["script"]["length"],
        "ysc_version": out["script"]["version"],
        "nonzero_cells": out["cells"],
    }


def _label_flow_case(kind):
    from uc_task_loop import SENTINEL_STUB

    t = TaskLoop()
    t.load_ysl()
    target = next(
        entry for entry in t.label_records if entry["name"] == "es._strlen"
    )
    script = t.compile([cmd(kind, (None, pkt_str("es._strlen"), 0, 0))])
    target_pc = target["pc"]
    script_id = target["script_id"]
    count = target_pc + 2
    handlers = t.raw_alloc(count * 4)
    argc = t.raw_alloc(count)
    argptrs = t.raw_alloc(count * 4)
    group = t.raw_alloc(8)
    old_handlers = script["handlers"]
    old_argc = script["argc"]
    old_argptrs = script["argptrs"]
    noop = t._noop_handler()
    for pc in range(count):
        handler = (
            SENTINEL_STUB
            if pc == target_pc
            else (t.r32(old_handlers) if pc == 0 else noop)
        )
        t.e.p32(handlers + pc * 4, handler)
        t.u.mem_write(
            argc + pc,
            bytes((t.u.mem_read(old_argc + pc, 1)[0] if pc == 0 else 0,)),
        )
        t.e.p32(
            argptrs + pc * 4,
            t.r32(old_argptrs) if pc == 0 else 0,
        )
    t.e.p32(group, handlers)
    t.e.p32(group + 4, handlers)
    script.update(
        handlers=handlers,
        argc=argc,
        argptrs=argptrs,
        group=group,
        length=count,
        script_id=script_id,
    )
    ctx, _node = t.create_task("A", script, z=1)
    t.make_manager(t.tasks)
    snap = t.step_frame(record_commands=True)
    assert snap["errors"] == [], snap["errors"]
    assert snap["sentinel"] == [{"task": "A", "pc": target_pc}]
    assert t.label_lookups == [
        {"name": "es._strlen", "index": 1865}
    ], t.label_lookups
    gosub_depth = t.u.mem_read(ctx + 0x24D, 1)[0]
    if kind == "GOSUB":
        assert gosub_depth == 1
    else:
        assert gosub_depth == 0
    return {
        "frames": [snap],
        "label": target["name"],
        "label_index": 1865,
        "target_pc": target_pc,
        "target_script": script_id,
        "lookups": list(t.label_lookups),
        "gosub_depth": gosub_depth,
        "task_script": int.from_bytes(
            t.u.mem_read(ctx + 0x8028, 2), "little"
        ),
    }


def run_label_flow_sequence():
    return {
        "gosub": _label_flow_case("GOSUB"),
        "go": _label_flow_case("GO"),
    }


def run_cross_script_sequence():
    t = TaskLoop()
    t.load_ysl()
    t.declare_ysv(0x471, 88)
    t.declare(1001, 1, init=[0])
    script = t.compile(
        [
            cmd(
                "GOSUB",
                (None, pkt_str("ES.MENU.DEFINE"), 0, 0),
            ),
            let(1001, pkt_int(7)),
        ]
    )
    script["script_id"] = 0
    t.register_script(0, script)
    ctx, _node = t.create_task("A", script, z=1)
    t.make_manager(t.tasks)
    snap = t.step_frame(record_commands=True)
    assert snap["errors"] == [], snap["errors"]
    assert snap["sentinel"] == [{"task": "A", "pc": 2}]
    assert snap["tasks"]["A"]["vars"]["1001"] == 7
    assert t.label_lookups == [
        {"name": "ES.MENU.DEFINE", "index": 177}
    ], t.label_lookups
    values = t.read_var(0x471)["values"]
    cells = {
        str(i): (v.decode("latin-1") if isinstance(v, bytes) else v)
        for i, v in enumerate(values)
        if v
    }
    assert cells == {"2561": 200}, cells
    script_ids = sorted(t.script_registry)
    assert script_ids == [0, 88], script_ids
    task_script = int.from_bytes(t.u.mem_read(ctx + 0x8028, 2), "little")
    assert task_script == 0
    return {
        "frames": [snap],
        "label_index": 177,
        "target_script": 88,
        "script_ids": script_ids,
        "task_script": task_script,
        "nonzero_cells": {"1137": cells},
    }


def run_fileinfo_filesystem_sequence():
    t = TaskLoop()
    t.declare(1001, 1, init=[-1])
    t.declare(1002, 1, init=[-1])
    t.declare(1003, 1, init=[-1])
    script = t.compile(
        [
            cmd(
                "FILEINFO",
                ("FILE", pkt_str("kidoku.sd"), 1, 0),
                ("EXIST", pkt_int(1), 0, 0),
                ("LET", pkt_var(1001), 0, 0),
            ),
            cmd(
                "FILEINFO",
                ("FILE", pkt_str("ysbin/ysc.ybn"), 1, 0),
                ("EXIST", pkt_int(1), 0, 0),
                ("LET", pkt_var(1002), 0, 0),
            ),
            cmd(
                "FILEINFO",
                ("FILE", pkt_str("cgsys/config/text/tip_gauge_off.png"), 1, 0),
                ("EXIST", pkt_int(1), 0, 0),
                ("LET", pkt_var(1003), 0, 0),
            ),
        ]
    )
    t.create_task("A", script)
    t.make_manager(t.tasks)
    snap = t.step_frame(record_commands=True)
    assert snap["tasks"]["A"]["vars"]["1001"] == 0
    assert snap["tasks"]["A"]["vars"]["1002"] == 1
    assert snap["tasks"]["A"]["vars"]["1003"] == 1
    assert [item["mode"] for item in t.vfs_lookups] == [9 if GAME else 0] * 3
    lookups = [
        {"path": item["path"], "exists": item["exists"]}
        for item in t.vfs_lookups
    ]
    assert lookups == [
        {"path": "kidoku.sd", "exists": False},
        {"path": "ysbin/ysc.ybn", "exists": True},
        {"path": "cgsys/config/text/tip_gauge_off.png", "exists": True},
    ]
    assert snap["errors"] == []
    return {"frames": [snap], "vfs_lookups": lookups}


def run_scheduler_rerun_sequence():
    t = TaskLoop()
    t.declare(1001, 1, init=[0])
    script = t.compile(
        [
            cmd("TASK", ("RESTART", pkt_int(1), 0, 0)),
            let(1001, pkt_int(7)),
        ]
    )
    t.create_task("A", script)
    t.make_manager(t.tasks)
    snap = t.step_frame(record_commands=True)
    assert snap["scheduler_passes"] == 2
    assert snap["tasks"]["A"]["pc"] == 2
    assert snap["tasks"]["A"]["vars"]["1001"] == 7
    assert [command["pc"] for command in snap["commands"]] == [1, 2]
    assert all(command["frame_ts"] == 0 for command in snap["commands"])
    assert snap["errors"] == []
    return {"frames": [snap]}


def run_ysv_string_initializers():
    t = TaskLoop()
    image = t.declare_all_ysv()
    t.restore_startup_system_vars()
    t.declare_global_ysv()
    t.declare_script_locals(0)
    assert getattr(t, "init_eval_errors", []) == []
    selected = {}
    for slot in (1386, 1387):
        value = t.read_var(slot)
        selected[str(slot)] = [
            item.decode("latin-1") if isinstance(item, bytes) else item
            for item in value["values"]
        ]
    return {
        "declarations": len(image["decls"]),
        "store_slots": t._store_slots(),
        "script_zero_slots": selected,
        "init_eval_errors": getattr(t, "init_eval_errors", []),
    }


def run():
    return {
        "let_sequence": run_let_sequence(),
        "wait_frame_sequence": run_wait_frame_sequence(),
        "wait_time_sequence": run_wait_time_sequence(),
        "timestamp_skip_sequence": run_timestamp_skip_sequence(),
        "wait_frame_time_precedence": run_wait_frame_time_precedence(),
        "text_click_wait_sequence": run_text_click_wait_sequence(),
        "long_burst_sequence": run_long_burst_sequence(),
        "per_command_state_sequence": run_per_command_state_sequence(),
        "cursor_edge_poll_sequence": run_cursor_edge_poll_sequence(),
        "end_command_sequence": run_end_command_sequence(),
        "multi_task_timer_wait_sequence": run_multi_task_timer_wait_sequence(),
        "loop_control_sequence": run_loop_control_sequence(),
        "scheduler_order": run_scheduler_order(),
        "scheduler_wait_skip": run_scheduler_wait_skip(),
        "scheduler_rerun": run_scheduler_rerun_sequence(),
        "cg_query_sequence": run_cg_query_sequence(),
        "query_branch_sequence": run_query_branch_sequence(),
        "fileinfo_filesystem_sequence": run_fileinfo_filesystem_sequence(),
        "label_flow_sequence": run_label_flow_sequence(),
        "cross_script_sequence": run_cross_script_sequence(),
        "real_script_yst00076": run_real_script_yst00076(),
        "real_script_yst00082": run_real_script_yst00082(),
        "ysv_string_initializers": run_ysv_string_initializers(),
    }


def main():
    out = run()
    with open(EVIDENCE_ROOT / f"vm_task_loop_vectors{SUFFIX}.json", "w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    if GAME:
        write_diff("vm_task_loop_vectors", out)
    print(f"vm task-loop vectors{SUFFIX}: {len(out)}/{len(out)} passed")


if __name__ == "__main__":
    main()
