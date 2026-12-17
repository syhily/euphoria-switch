#!/usr/bin/env python3
"""Compare port and Unicorn scenario-level VM command state traces."""

import argparse
import json
from pathlib import Path


def read_jsonl(path):
    with Path(path).open(encoding="utf-8") as handle:
        return [json.loads(line) for line in handle if line.strip()]


def command_key(row):
    return row["script"], row["pc"], row["name"]


def normalized_state(row, unicorn):
    if unicorn:
        return {
            "script": row["script"],
            "pc": row["pc"],
            "name": row["name"],
            "task": row["task"],
            "wait_frames": row["wait_frames"],
            "deadline_ms": row["wait_deadline"] or 0,
            "priority": row["priority"],
            "enabled": row["enabled"],
            "active": row["active"],
            "finished": row["finished"],
            "task_order": row["task_order"],
            "if_depth": row["if_depth"],
            "loop_depth": row["loop_depth"],
            "gosub_depth": row["gosub_depth"],
            "now_ms": row["clock"],
            "store_slots": row["store_slots"],
            "store_fingerprint": row["store_fingerprint"],
        }
    return {
        "script": row["script"],
        "pc": row["pc"],
        "name": row["name"],
        "task": row["task"],
        "wait_frames": row["wait_frames"],
        "deadline_ms": row["deadline_ms"] or 0,
        "priority": row["priority"],
        "enabled": row["enabled"],
        "active": row["active"],
        "finished": row["finished"],
        "task_order": row["task_order"],
        "if_depth": row["if_depth"],
        "loop_depth": row["loop_depth"],
        "gosub_depth": row["gosub_depth"],
        "now_ms": row["now_ms"],
        "store_slots": row["store_slots"],
        "store_fingerprint": row["store_fingerprint"],
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=Path, required=True)
    parser.add_argument("--unicorn", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--max-diffs", type=int, default=20)
    args = parser.parse_args()

    port_rows = read_jsonl(args.port)
    unicorn_rows = read_jsonl(args.unicorn)
    port_commands = [row for row in port_rows if row.get("kind") == "command"]
    port_states = [row for row in port_rows if row.get("kind") == "command_state"]
    diffs = []
    command_diffs = []
    for index, (port, unicorn) in enumerate(zip(port_commands, unicorn_rows)):
        if command_key(port) != command_key(unicorn):
            command_diffs.append(
                {
                    "index": index + 1,
                    "port": command_key(port),
                    "unicorn": command_key(unicorn),
                }
            )
            if len(command_diffs) >= args.max_diffs:
                break
    for index, (port, unicorn) in enumerate(zip(port_states, unicorn_rows)):
        left = normalized_state(port, False)
        right = normalized_state(unicorn, True)
        if left == right:
            continue
        fields = {
            key: {"port": left[key], "unicorn": right[key]}
            for key in left
            if left[key] != right[key]
        }
        diffs.append(
            {
                "index": index + 1,
                "command": command_key(port),
                "fields": fields,
            }
        )
        if len(diffs) >= args.max_diffs:
            break
    summary = {
        "port_commands": len(port_commands),
        "unicorn_commands": len(unicorn_rows),
        "port_states": len(port_states),
        "command_diffs": command_diffs,
        "state_diffs": diffs,
        "identical": not command_diffs
        and not diffs
        and len(port_commands) == len(unicorn_rows) == len(port_states),
    }
    args.out.write_text(
        json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(
        json.dumps(
            {
                "identical": summary["identical"],
                "port_commands": len(port_commands),
                "unicorn_commands": len(unicorn_rows),
                "command_diffs": len(command_diffs),
                "state_diffs": len(diffs),
                "out": str(args.out),
            },
            ensure_ascii=False,
        )
    )
    raise SystemExit(0 if summary["identical"] else 1)


if __name__ == "__main__":
    main()
