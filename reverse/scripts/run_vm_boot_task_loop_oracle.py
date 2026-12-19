#!/usr/bin/env python3
"""Compare the complete SYSTEM_START boot frame between the port and Unicorn."""

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

from common import WORK_ROOT
from paths import extracted_root

ROOT = Path(__file__).resolve().parents[2]
PERF = ROOT / "target" / "fast" / "euphoria-perf"
RUNNER = Path(__file__).with_name("run_vm_scenario_task_loop.py")


def link_tree(source, target):
    target.mkdir(parents=True, exist_ok=True)
    for entry in os.scandir(source):
        dst = target / entry.name
        if entry.is_dir(follow_symlinks=False):
            link_tree(entry.path, dst)
        elif not dst.exists():
            os.link(entry.path, dst)


def port_root(work):
    source = extracted_root(WORK_ROOT)
    target = work / "port_root"
    link_tree(ROOT / "switch" / "assets", target)
    link_tree(source, target)
    for nested, parent in (
        ("cg/cg", "cg"),
        ("cgsys/cgsys", "cgsys"),
        ("se/se", "se"),
        ("sn/bgm", "sn"),
        ("vo/voice", "vo"),
    ):
        link_tree(source / nested, target / parent)
    return target


def run(command, env=None, log=None):
    with Path(log).open("w", encoding="utf-8") as handle:
        subprocess.run(command, env=env, stdout=handle, stderr=subprocess.STDOUT, check=True)


def flat_value(value):
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (list, dict)):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    if value is None:
        return "null"
    return str(value)


def write_flat(path, rows):
    lines = []
    for index, row in enumerate(rows):
        for key, value in row.items():
            lines.append(f"boot.{index}.{key}\t{flat_value(value)}\n")
    Path(path).write_text("".join(lines), encoding="utf-8")


def unicorn_state(summary):
    frames = summary.get("frames") or []
    frame = frames[0] if frames else {}
    tasks = summary.get("final_tasks")
    if tasks is None:
        tasks = [
            [name, state["script"], state["pc"]]
            for name, state in sorted(frame.get("tasks", {}).items())
        ]
    system = frame.get("tasks", {}).get("SYSTEM", {})
    last_command = summary.get("last_command")
    if isinstance(last_command, dict):
        last_command = [last_command["script"], last_command["pc"], last_command["name"]]
    return {
        "commands": summary["commands"],
        "last_command": last_command,
        "store_slots": summary["final_store_slots"],
        "store_digest": summary["final_store_digest"],
        "tasks": tasks,
        "task_script": summary["final_task_script"],
        "task_pc": system.get("pc"),
        "wait_frames": system.get("wait_frames"),
        "wait_deadline": system.get("wait_deadline"),
        "scheduler_passes": frame.get("scheduler_passes"),
        "stopped": summary["stopped"],
        "error": summary["error"],
        "init_eval_errors": summary.get("init_eval_errors", []),
        "script_load_errors": summary.get("script_load_errors", []),
        "vfs_lookups": summary.get("vfs_lookups", []),
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work", type=Path, default=None)
    parser.add_argument("--evidence", type=Path, default=ROOT / "reverse" / "evidence")
    parser.add_argument("--skip-port", action="store_true")
    parser.add_argument("--skip-unicorn", action="store_true")
    parser.add_argument("--game", action="store_true")
    args = parser.parse_args()
    if args.work is None:
        args.work = WORK_ROOT / "vm_boot_oracle"
    args.work.mkdir(parents=True, exist_ok=True)
    args.evidence.mkdir(parents=True, exist_ok=True)
    port_digest = args.work / "port_digest.jsonl"
    port_log = args.work / "port.log"
    sdk_dir = args.work / "sdk"
    game_dir = args.work / "game"
    if not args.skip_port:
        env = os.environ.copy()
        env["EUPHORIA_VM_DIGEST"] = str(port_digest)
        env["EUPHORIA_COMMAND_TRACE"] = str(args.work / "trace.jsonl")
        env["EUPHORIA_COMMAND_TRACE_VM"] = "1"
        env["EUPHORIA_COMMAND_TRACE_FRAMES"] = "1"
        env["EUPHORIA_EVENT_CAPACITY"] = "4000000"
        run(
            [
                str(PERF),
                str(port_root(args.work)),
                "--scenario",
                "boot-title",
                "--out",
                str(args.work / "port_out"),
            ],
            env=env,
            log=port_log,
        )
    if not args.skip_unicorn:
        run(
            [
                sys.executable,
                str(RUNNER),
                "--out",
                str(sdk_dir),
                "--max-frames",
                "1",
                "--max-commands",
                "2000000",
                "--no-command-trace",
                "--var-slots",
                "1799",
            ],
            log=args.work / "sdk.log",
        )
        if args.game:
            run(
                [
                    sys.executable,
                    str(RUNNER),
                    "--game",
                    "--out",
                    str(game_dir),
                    "--max-frames",
                    "1",
                    "--max-commands",
                    "2000000",
                    "--no-command-trace",
                    "--var-slots",
                    "1799",
                ],
                log=args.work / "game.log",
            )
    port_rows = [json.loads(line) for line in port_digest.read_text().splitlines()]
    port_frame = port_rows[0]
    match = re.search(r"frame 1 tick .*commands=(\d+)", port_log.read_text())
    if match is None:
        raise RuntimeError("port log does not contain frame-1 command count")
    port = {
        "commands": int(match.group(1)),
        "store_slots": port_frame["slots"],
        "store_digest": port_frame["digest"],
        "tasks": port_frame["tasks"],
    }
    last_command = None
    with (args.work / "trace.jsonl").open(encoding="utf-8") as handle:
        for line in handle:
            row = json.loads(line)
            if row.get("sub") == "vm" and row.get("kind") == "command":
                last_command = [row["script"], row["pc"], row["name"]]
    if last_command is None:
        raise RuntimeError("port trace does not contain a VM command")
    port["last_command"] = last_command
    sdk = json.loads((sdk_dir / "summary.json").read_text())
    sdk_state = unicorn_state(sdk)
    result = {
        "scenario": "boot-title",
        "port": port,
        "unicorn": sdk_state,
        "identical": port["commands"] == sdk_state["commands"]
        and port["store_slots"] == sdk_state["store_slots"]
        and port["store_digest"] == sdk_state["store_digest"]
        and port["tasks"] == sdk_state["tasks"]
        and port["last_command"] == sdk_state["last_command"]
        and not sdk_state["init_eval_errors"]
        and not sdk_state["script_load_errors"]
        and sdk_state["error"] is None
        and sdk_state["stopped"] is not None
        and "command_budget" not in sdk_state["stopped"],
    }
    write_flat(args.evidence / "vm_boot_task_loop_port.flat.tsv", [port])
    write_flat(args.evidence / "vm_boot_task_loop_unicorn.flat.tsv", [sdk_state])
    if args.game:
        game = json.loads((game_dir / "summary.json").read_text())
        game_state = unicorn_state(game)
        result["game"] = game_state
        sdk_queries = [
            (item["path"], item["exists"]) for item in sdk_state["vfs_lookups"]
        ]
        game_queries = [
            (item["path"], item["exists"]) for item in game_state["vfs_lookups"]
        ]
        result["identical"] = (
            result["identical"]
            and game_state["commands"] == sdk_state["commands"]
            and game_state["store_slots"] == sdk_state["store_slots"]
            and game_state["store_digest"] == sdk_state["store_digest"]
            and game_state["tasks"] == sdk_state["tasks"]
            and game_state["last_command"] == sdk_state["last_command"]
            and game_state["scheduler_passes"] == sdk_state["scheduler_passes"]
            and game_state["stopped"] == sdk_state["stopped"]
            and game_state["error"] == sdk_state["error"]
            and not game_state["init_eval_errors"]
            and not game_state["script_load_errors"]
            and game_state["error"] is None
            and game_state["stopped"] is not None
            and "command_budget" not in game_state["stopped"]
            and game_queries == sdk_queries
        )
        write_flat(args.evidence / "vm_boot_task_loop_game.flat.tsv", [game_state])
    (args.evidence / "vm_boot_task_loop.json").write_text(
        json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(json.dumps({"identical": result["identical"], "port": port, "unicorn": sdk_state}))
    raise SystemExit(0 if result["identical"] else 1)


if __name__ == "__main__":
    main()
