#!/usr/bin/env python3
"""Run the real SYSTEM_START boot graph through the Unicorn VM task loop."""

import argparse
import json
import struct
import sys
import time
from pathlib import Path

from common import WORK_ROOT
from uc_cmd import GAME
from uc_task_loop import (
    CommandBudgetExceeded,
    SCREEN_COLOR_ADDR,
    TaskLoop,
)


def run(scenario, out, max_commands, max_frames, var_slots, store_digest, command_trace):
    started = time.time()
    task_loop = TaskLoop()
    task_loop.load_ysl()
    task_loop.declare_all_ysv()
    task_loop.restore_startup_system_vars()
    task_loop.e.p32(SCREEN_COLOR_ADDR, 32)
    task_loop.declare_global_ysv()
    task_loop.declare_blank_slots()
    task_loop.enable_task_manager()
    script = task_loop.load_ystb(112)
    script["script_id"] = 112
    task_loop.register_script(112, script)
    ctx, _node = task_loop.create_task("SYSTEM", script, z=100)
    task_loop.attach_task_to_root(task_loop.tasks[0])
    task_loop.start_command_trace(
        out / "commands.jsonl",
        max_commands=max_commands,
        var_slots=var_slots,
        store_digest=store_digest,
        enabled=command_trace,
    )
    frames = []
    stopped = None
    error = None
    try:
        for frame in range(max_frames):
            snap = task_loop.step_frame(clock=frame * 16)
            queries = snap.get("queries", [])
            if len(queries) > 4096:
                snap["query_count"] = len(queries)
                snap["queries"] = queries[:4096]
                snap["queries_truncated"] = True
            frames.append(snap)
            waits = [
                (name, state["wait_frames"], state["wait_deadline"])
                for name, state in snap["tasks"].items()
                if state["wait_frames"] or state["wait_deadline"]
            ]
            if waits or snap["sentinel"]:
                stopped = {"frame": frame + 1, "waits": waits}
                break
    except CommandBudgetExceeded as budget:
        stopped = {"command_budget": budget.args[0]}
    except Exception as exc:
        error = {"type": type(exc).__name__, "message": str(exc)}
    finally:
        task_loop.stop_command_trace()
    summary = {
        "scenario": scenario,
        "game": GAME,
        "elapsed_s": time.time() - started,
        "commands": task_loop.command_count,
        "last_command": task_loop.last_command,
        "final_task_script": struct.unpack(
            "<H", task_loop.u.mem_read(task_loop.tasks[0]["ctx"] + 0x8028, 2)
        )[0],
        "final_tasks": [
            [
                task["name"],
                struct.unpack(
                    "<H", task_loop.u.mem_read(task["ctx"] + 0x8028, 2)
                )[0],
                task_loop.r32(task["ctx"] + 0x8010),
            ]
            for task in sorted(task_loop.tasks, key=lambda item: item["name"])
        ],
        "final_task_enabled": bool(
            task_loop.u.mem_read(task_loop.tasks[0]["ctx"] + 0x8004, 1)[0]
        ),
        "final_task_active": bool(
            task_loop.u.mem_read(task_loop.tasks[0]["ctx"] + 0x8005, 1)[0]
        ),
        "final_store_slots": task_loop._store_slots(),
        "final_store_digest": task_loop._store_digest(),
        "frames": frames,
        "stopped": stopped,
        "error": error,
        "scripts": sorted(task_loop.script_registry),
        "script_load_errors": task_loop.script_load_errors,
        "init_eval_errors": getattr(task_loop, "init_eval_errors", []),
        "vfs_lookups": task_loop.vfs_lookups,
        "labels": task_loop.label_lookups,
    }
    (out / "summary.json").write_text(
        json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(
        json.dumps(
            {
                "scenario": scenario,
                "game": GAME,
                "commands": task_loop.command_count,
                "final_store_slots": summary["final_store_slots"],
                "final_store_digest": summary["final_store_digest"],
                "frames": len(frames),
                "stopped": stopped,
                "error": error,
                "elapsed_s": summary["elapsed_s"],
            },
            ensure_ascii=False,
        )
    )
    if summary["error"] is not None:
        raise SystemExit(1)
    return summary


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--scenario", default="boot-title")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--max-commands", type=int)
    parser.add_argument("--max-frames", type=int, default=1)
    parser.add_argument("--var-slots", default="1137,1138")
    parser.add_argument("--store-digest", action="store_true")
    parser.add_argument("--no-command-trace", action="store_true")
    parser.add_argument("--game", action="store_true")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    var_slots = [
        int(value, 0)
        for value in args.var_slots.split(",")
        if value.strip()
    ]
    run(
        args.scenario,
        args.out,
        args.max_commands,
        args.max_frames,
        var_slots,
        args.store_digest,
        not args.no_command_trace,
    )


if __name__ == "__main__":
    main()
