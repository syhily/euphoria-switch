#!/usr/bin/env python3
"""Assemble compact per-command task-loop evidence from recorded runs."""

import hashlib
import json
from pathlib import Path

ROW_FIELDS = (
    "script",
    "pc",
    "name",
    "task",
    "wait_frames",
    "deadline_ms",
    "priority",
    "enabled",
    "active",
    "finished",
    "if_depth",
    "loop_depth",
    "gosub_depth",
    "now_ms",
    "store_slots",
    "store_fingerprint",
    "task_order",
)


def parse_row(line):
    cols = line.rstrip("\n").split("\t")
    if len(cols) != len(ROW_FIELDS):
        raise ValueError(f"expected {len(ROW_FIELDS)} columns, got {len(cols)}")
    return {
        "script": int(cols[0]),
        "pc": int(cols[1]),
        "name": cols[2],
        "task": cols[3],
        "wait_frames": int(cols[4]),
        "deadline_ms": int(cols[5]),
        "priority": int(cols[6]),
        "enabled": bool(int(cols[7])),
        "active": bool(int(cols[8])),
        "finished": bool(int(cols[9])),
        "if_depth": int(cols[10]),
        "loop_depth": int(cols[11]),
        "gosub_depth": int(cols[12]),
        "now_ms": int(cols[13]),
        "store_slots": int(cols[14]),
        "store_fingerprint": cols[15],
        "task_order": cols[16].split("|") if cols[16] else [],
    }


def flat_value(value):
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (list, dict)):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    if value is None:
        return "null"
    return str(value)


def write_flat(path, sections):
    lines = []
    for prefix, rows in sections:
        for index, row in enumerate(rows):
            for key, value in row.items():
                lines.append(f"{prefix}.{index}.{key}\t{flat_value(value)}\n")
    Path(path).write_text("".join(lines), encoding="utf-8")


def verify_and_summarize_trace(trace_path, store_path, excluded_slots):
    excluded = set(excluded_slots)
    chain = bytearray(32)
    count = 0
    task_first = {}
    task_counts = {}
    task_switches = 0
    prev_task = None
    now_ms_counts = {}

    max_depths = [0, 0, 0]
    last_row = None

    with Path(trace_path).open(encoding="utf-8") as handle:
        for line_no, line in enumerate(handle, 1):
            raw = line.encode("utf-8")
            chain[:] = hashlib.sha256(bytes(chain) + raw).digest()
            count += 1
            cols = line.rstrip("\n").split("\t")
            task_name = cols[3]
            task_counts[task_name] = task_counts.get(task_name, 0) + 1
            if task_name not in task_first:
                task_first[task_name] = {
                    "command_index": count,
                    "script": int(cols[0]),
                    "pc": int(cols[1]),
                    "name": cols[2],
                    "now_ms": int(cols[13]),
                }
            if prev_task is not None and task_name != prev_task:
                task_switches += 1
            prev_task = task_name
            now_ms = int(cols[13])
            now_ms_counts[now_ms] = now_ms_counts.get(now_ms, 0) + 1
            for depth_pos, col_idx in enumerate((10, 11, 12)):
                d = int(cols[col_idx])
                if d > max_depths[depth_pos]:
                    max_depths[depth_pos] = d
            last_row = line.rstrip("\n")

    if store_path and Path(store_path).is_file():
        store_text = Path(store_path).read_text(encoding="ascii")
        store_lines = [l for l in store_text.splitlines() if l]
        store_sha256 = hashlib.sha256(store_text.encode("ascii")).hexdigest()
        kept_lines = []
        fp = bytearray(32)
        excl_rows = {}
        for row in store_lines:
            sid = int(row.split("\t", 1)[0])
            if sid in excluded:
                excl_rows[str(sid)] = row
                continue
            kept_lines.append(row)
            digest = hashlib.sha256(row.encode("ascii")).digest()
            for k in range(32):
                fp[k] ^= digest[k]
        store_fp_excl = fp.hex()
        kept_lines.sort(key=lambda l: int(l.split("\t", 1)[0]))
        store_text_excl = "\n".join(kept_lines) + ("\n" if kept_lines else "")
        store_sha256_excl = hashlib.sha256(store_text_excl.encode("ascii")).hexdigest()
    else:
        store_sha256 = None
        store_fp_excl = None
        store_sha256_excl = None
        excl_rows = {}

    return {
        "commands": count,
        "chain_sha256": chain.hex(),
        "store_sha256": store_sha256,
        "store_sha256_excl": store_sha256_excl,
        "store_fingerprint_excl": store_fp_excl,
        "excluded_store_rows": excl_rows,
        "last_row": last_row,
        "task_first": task_first,
        "task_counts": task_counts,
        "task_switches": task_switches,
        "now_ms_counts": {str(k): now_ms_counts[k] for k in sorted(now_ms_counts)},
        "max_depths": max_depths,
    }


def extract_sample_rows(trace_path, wanted):
    wanted_sorted = sorted(set(wanted))
    out = {}
    want_set = set(wanted_sorted)
    with Path(trace_path).open(encoding="utf-8") as handle:
        for idx, line in enumerate(handle, 1):
            if idx in want_set:
                out[idx] = parse_row(line)
            if len(out) == len(want_set):
                break
    return [out[i] for i in wanted_sorted if i in out], wanted_sorted
