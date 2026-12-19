#!/usr/bin/env python3
"""Generate the scenario-level VM task-loop oracle evidence."""

from common import WORK_ROOT
import argparse
import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path

from compare_vm_scenario_task_loop import normalized_state, read_jsonl
from run_vm_boot_task_loop_oracle import port_root

ROOT = Path(__file__).resolve().parents[2]
PERF = ROOT / "target" / "fast" / "euphoria-perf"
RUNNER = Path(__file__).with_name("run_vm_scenario_task_loop.py")


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def state_rows(rows, unicorn):
    return [normalized_state(row, unicorn) for row in rows]


def compare(left, right):
    diffs = []
    for index, (a, b) in enumerate(zip(left, right)):
        if a == b:
            continue
        fields = {key: [a[key], b[key]] for key in a if a[key] != b[key]}
        diffs.append({"index": index + 1, "fields": fields})
    return {
        "left": len(left),
        "right": len(right),
        "identical": not diffs and len(left) == len(right),
        "diffs": diffs[:20],
    }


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
            lines.append(f"command.{index}.{key}\t{flat_value(value)}\n")
    Path(path).write_text("".join(lines), encoding="utf-8")


def run(command, env=None, log=None):
    with Path(log).open("w", encoding="utf-8") as handle:
        subprocess.run(command, env=env, stdout=handle, stderr=subprocess.STDOUT, check=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--commands", type=int, default=1000)
    parser.add_argument("--evidence", type=Path, default=ROOT / "reverse" / "evidence")
    parser.add_argument("--work", type=Path, default=None)
    parser.add_argument("--skip-port", action="store_true")
    parser.add_argument("--skip-unicorn", action="store_true")
    parser.add_argument("--game", action="store_true")
    args = parser.parse_args()
    if args.work is None:
        args.work = WORK_ROOT / "vm_scenario_oracle"
    args.evidence.mkdir(parents=True, exist_ok=True)
    args.work.mkdir(parents=True, exist_ok=True)
    stem = f"vm_scenario_boot_title_{args.commands}"
    port_trace = args.work / f"{stem}_port.jsonl"
    sdk_dir = args.work / f"{stem}_sdk"
    game_dir = args.work / f"{stem}_game"
    if not args.skip_port:
        env = os.environ.copy()
        env.update(
            {
                "EUPHORIA_COMMAND_TRACE": str(port_trace),
                "EUPHORIA_COMMAND_TRACE_VM": "1",
                "EUPHORIA_COMMAND_TRACE_STATE_VM": "1",
                "EUPHORIA_COMMAND_TRACE_FRAMES": "1",
                "EUPHORIA_EVENT_CAPACITY": str(max(30000, args.commands * 3)),
                "EUPHORIA_VM_COMMAND_LIMIT": str(args.commands),
            }
        )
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
            log=args.work / f"{stem}_port.log",
        )
    if not args.skip_unicorn:
        run(
            [
                sys.executable,
                str(RUNNER),
                "--out",
                str(sdk_dir),
                "--max-commands",
                str(args.commands),
                "--var-slots",
                "1521,1522,1137,1138",
                "--store-digest",
            ],
            log=args.work / f"{stem}_sdk.log",
        )
        if args.game:
            run(
                [
                    sys.executable,
                    str(RUNNER),
                    "--game",
                    "--out",
                    str(game_dir),
                    "--max-commands",
                    str(args.commands),
                    "--var-slots",
                    "1521,1522,1137,1138",
                    "--store-digest",
                ],
                log=args.work / f"{stem}_game.log",
            )
    port_rows = read_jsonl(port_trace)
    port_states = state_rows(
        [row for row in port_rows if row.get("kind") == "command_state"], False
    )
    sdk_states = state_rows(read_jsonl(sdk_dir / "commands.jsonl"), True)
    sdk_summary = json.loads((sdk_dir / "summary.json").read_text(encoding="utf-8"))
    result = {
        "scenario": "boot-title",
        "commands": args.commands,
        "unicorn_stopped": sdk_summary.get("stopped"),
        "unicorn_error": sdk_summary.get("error"),
        "unicorn_scripts": sdk_summary.get("scripts"),
        "unicorn_script_load_errors": sdk_summary.get("script_load_errors"),
        "unicorn_init_eval_errors": sdk_summary.get("init_eval_errors"),
        "port_trace_sha256": sha256(port_trace),
        "unicorn_trace_sha256": sha256(sdk_dir / "commands.jsonl"),
        "port_vs_sdk": compare(port_states, sdk_states),
    }
    write_flat(args.evidence / f"{stem}_port.flat.tsv", port_states)
    write_flat(args.evidence / f"{stem}_unicorn.flat.tsv", sdk_states)
    if args.game:
        game_states = state_rows(read_jsonl(game_dir / "commands.jsonl"), True)
        result["game_trace_sha256"] = sha256(game_dir / "commands.jsonl")
        result["sdk_vs_game"] = compare(sdk_states, game_states)
        write_flat(args.evidence / f"{stem}_game.flat.tsv", game_states)
    result["identical"] = result["port_vs_sdk"]["identical"] and result.get(
        "sdk_vs_game", {"identical": True}
    )["identical"]
    (args.evidence / f"{stem}.json").write_text(
        json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(json.dumps({"identical": result["identical"], "evidence": str(args.evidence)}))
    raise SystemExit(0 if result["identical"] else 1)


if __name__ == "__main__":
    main()
