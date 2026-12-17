#!/usr/bin/env python3
"""Compare a bounded port/Unicorn VM command prefix and record its final variables."""

import argparse
import hashlib
import json
from pathlib import Path


def read_jsonl(path):
    with Path(path).open(encoding="utf-8") as handle:
        return [json.loads(line) for line in handle if line.strip()]


def command_key(row):
    return row["script"], row["pc"], row["name"]


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def flat_value(value):
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (list, dict)):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    if value is None:
        return "null"
    return str(value)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=Path, required=True)
    parser.add_argument("--unicorn", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--flat", type=Path, required=True)
    parser.add_argument("--commands", type=int)
    parser.add_argument("--var-slots", default="1462,1463,1464")
    args = parser.parse_args()

    port_rows = read_jsonl(args.port)
    port = [row for row in port_rows if row.get("sub") == "vm" and row.get("kind") == "command"]
    if args.commands is not None:
        port = port[: args.commands]
    unicorn = read_jsonl(args.unicorn)
    first_difference = None
    for index, (left, right) in enumerate(zip(port, unicorn), 1):
        if command_key(left) != command_key(right):
            first_difference = {
                "index": index,
                "port": command_key(left),
                "unicorn": command_key(right),
            }
            break
    identical = first_difference is None and len(port) == len(unicorn)
    slots = [int(value, 0) for value in args.var_slots.split(",") if value.strip()]
    final_vars = {
        str(slot): unicorn[-1].get("vars", {}).get(str(slot)) for slot in slots
    }
    result = {
        "commands": len(unicorn),
        "port_commands": len(port),
        "command_identity_identical": identical,
        "first_difference": first_difference,
        "port_trace_sha256": sha256(args.port),
        "unicorn_trace_sha256": sha256(args.unicorn),
        "last_command": list(command_key(unicorn[-1])),
        "variables": final_vars,
    }
    args.out.write_text(
        json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    rows = {
        "commands": result["commands"],
        "port_commands": result["port_commands"],
        "command_identity_identical": result["command_identity_identical"],
        "first_difference": result["first_difference"],
        "port_trace_sha256": result["port_trace_sha256"],
        "unicorn_trace_sha256": result["unicorn_trace_sha256"],
        "last_command": result["last_command"],
        "variables": result["variables"],
    }
    args.flat.write_text(
        "".join(f"prefix.{key}\t{flat_value(value)}\n" for key, value in rows.items()),
        encoding="utf-8",
    )
    print(json.dumps(result, ensure_ascii=False))
    raise SystemExit(0 if identical else 1)


if __name__ == "__main__":
    main()
