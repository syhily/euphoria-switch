import sys

#!/usr/bin/env python3
"""Compare complete SYSTEM_START boot through its first real WAIT across port, SDK, and game."""

import argparse
import json
import os
import subprocess
import sys
import hashlib
from pathlib import Path

from common import WORK_ROOT
from paths import extracted_root
from vm_task_loop_evidence import (
    extract_sample_rows,
    verify_and_summarize_trace,
    write_flat,
)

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
        subprocess.run(
            command, env=env, stdout=handle, stderr=subprocess.STDOUT, check=True
        )


EXCLUDED_STORE_SLOTS = (1146,)


def run_port(
    work,
    exclude_slots=EXCLUDED_STORE_SLOTS,
    max_commands=None,
    frames=1,
    timeline=None,
    store_exclude_all=False,
):
    work = Path(work)
    work.mkdir(parents=True, exist_ok=True)
    trace_path = work / "trace.tsv"
    summary_path = work / "summary.json"
    env = os.environ.copy()
    env.update(
        {
            "EUPHORIA_FONT_FAMILIES": "MS Gothic;SimSun",
            "EUPHORIA_FIXED_HOST_PATHS": "1",
            "EUPHORIA_VM_FRAMES": str(frames),
            "EUPHORIA_VM_TRACE": str(trace_path),
            "EUPHORIA_VM_SUMMARY": str(summary_path),
        }
    )
    if exclude_slots:
        env["EUPHORIA_VM_STORE_EXCLUDE"] = ",".join(str(s) for s in exclude_slots)
    if max_commands is not None:
        env["EUPHORIA_VM_EXACT_STOP"] = "1"
        env["EUPHORIA_VM_COMMAND_LIMIT"] = str(max_commands)
    if timeline is not None:
        env["EUPHORIA_VM_TIMELINE"] = str(timeline)
    run(
        [
            str(PERF),
            str(port_root(work)),
            "--scenario",
            "vm-task-loop",
            "--out",
            str(work / "out"),
        ],
        env=env,
        log=work / "port.log",
    )
    if not summary_path.is_file():
        raise RuntimeError(f"port did not produce summary: {work / 'port.log'}")
    return {
        "trace": trace_path,
        "summary": json.loads(summary_path.read_text(encoding="utf-8")),
        "store_dir": work / "out" / "vm_frames",
    }


def run_unicorn(
    work,
    game=False,
    exclude_slots=EXCLUDED_STORE_SLOTS,
    max_commands=None,
    frames=1,
    timeline=None,
):
    work = Path(work)
    work.mkdir(parents=True, exist_ok=True)
    cmd = [
        sys.executable,
        str(Path(__file__).with_name("run_vm_timeline_oracle.py")),
        "--out",
        str(work),
        "--frames",
        str(frames),
    ]
    if game:
        cmd.append("--game")
    if timeline is not None:
        cmd.extend(["--timeline", str(timeline)])
    if max_commands is not None:
        cmd.extend(["--max-commands", str(max_commands)])
    cmd.extend(
        [
            "--exclude-store-slots",
            ",".join(str(s) for s in exclude_slots),
        ]
    )
    run(cmd, log=work / "oracle.log")
    summary = json.loads((work / "summary.json").read_text(encoding="utf-8"))
    return {"trace": work / "trace.tsv", "summary": summary, "store_dir": work}


def sha256_file(path):
    h = hashlib.sha256()
    with Path(path).open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def normalize_tasks(summary):
    frames = summary.get("frames") or []
    last = frames[-1] if frames else {}
    details = last.get("task_details")
    raw_tasks = last.get("tasks") or summary.get("tasks") or []
    norm = []
    if details:
        for t in details:
            norm.append(
                {
                    "name": t["name"],
                    "script": t["script"],
                    "pc": t["pc"],
                    "wait_frames": t.get("wait_frames", 0),
                    "wait_deadline": t.get("deadline_ms", t.get("wait_deadline", 0))
                    or 0,
                }
            )
        return sorted(norm, key=lambda item: item["name"])
    for t in raw_tasks:
        if isinstance(t, dict):
            norm.append(
                {
                    "name": t["name"],
                    "script": t["script"],
                    "pc": t["pc"],
                    "wait_frames": t.get("wait_frames", 0),
                    "wait_deadline": t.get("wait_deadline", t.get("deadline_ms", 0))
                    or 0,
                }
            )
        elif isinstance(t, (list, tuple)):
            name, script, pc = t[0], t[1], t[2]
            wf = t[3] if len(t) > 3 else 0
            wd = t[4] if len(t) > 4 else 0
            norm.append(
                {
                    "name": name,
                    "script": script,
                    "pc": pc,
                    "wait_frames": wf,
                    "wait_deadline": wd,
                }
            )
    return sorted(norm, key=lambda item: item["name"])


def summarize_side(run_info, expected_commands, excluded_slots=EXCLUDED_STORE_SLOTS):
    summary = run_info["summary"]
    store_file = Path(run_info["store_dir"]) / "store_00000.tsv"
    trace_stats = verify_and_summarize_trace(
        run_info["trace"], store_file, excluded_slots
    )
    if trace_stats["commands"] != expected_commands:
        raise RuntimeError(
            f"command count {trace_stats['commands']} != expected {expected_commands}"
        )
    chain = summary.get("chain_sha256") or trace_stats["chain_sha256"]
    if (
        summary.get("chain_sha256")
        and summary["chain_sha256"] != trace_stats["chain_sha256"]
    ):
        raise RuntimeError(
            "summary chain hash does not match recomputed trace chain hash"
        )
    if trace_stats["store_fingerprint_excl"] is None:
        raise RuntimeError(f"store snapshot missing at {store_file}")
    store_text = Path(store_file).read_text(encoding="ascii")
    store_slot_count = len([l for l in store_text.splitlines() if l.strip()])
    return {
        "commands": trace_stats["commands"],
        "chain_sha256": chain,
        "trace_sha256": sha256_file(run_info["trace"]),
        "store_slots": store_slot_count,
        "store_sha256": trace_stats["store_sha256"],
        "store_fingerprint": trace_stats["store_fingerprint_excl"],
        "store_sha256_excl": trace_stats["store_sha256_excl"],
        "tasks": normalize_tasks(summary),
        "excluded_store_rows": trace_stats["excluded_store_rows"],
        "last_row": trace_stats["last_row"],
        "max_depths": trace_stats["max_depths"],
        "error": summary.get("error"),
        "script_load_errors": summary.get("script_load_errors", []),
        "init_eval_errors": summary.get("init_eval_errors", []),
    }


def build_boot_evidence(evidence_dir, port_run, sdk_run, game_run):
    evidence_dir = Path(evidence_dir)
    evidence_dir.mkdir(parents=True, exist_ok=True)
    port = summarize_side(port_run, 1920692)
    sdk = summarize_side(sdk_run, 1920692)
    game = summarize_side(game_run, 1920692)

    store_values_match = sdk["excluded_store_rows"].get("1146") == game[
        "excluded_store_rows"
    ].get("1146")
    identical = (
        port["chain_sha256"] == sdk["chain_sha256"] == game["chain_sha256"]
        and port["store_fingerprint"]
        == sdk["store_fingerprint"]
        == game["store_fingerprint"]
        and port["store_slots"] == sdk["store_slots"] == game["store_slots"]
        and sdk["excluded_store_rows"].get("1146") is not None
        and sdk["excluded_store_rows"].get("1146")
        == game["excluded_store_rows"].get("1146")
        and port["last_row"] == sdk["last_row"] == game["last_row"]
        and port["store_sha256_excl"]
        == sdk["store_sha256_excl"]
        == game["store_sha256_excl"]
        and not port["error"]
        and not sdk["error"]
        and not game["error"]
        and not sdk["script_load_errors"]
        and not game["script_load_errors"]
        and not sdk["init_eval_errors"]
        and not game["init_eval_errors"]
    )

    sample_rows, wanted_indices = extract_sample_rows(
        sdk_run["trace"], list(range(1, 33)) + list(range(1920692 - 31, 1920693))
    )
    p_sample_rows, _ = extract_sample_rows(port_run["trace"], wanted_indices)
    g_sample_rows, _ = extract_sample_rows(game_run["trace"], wanted_indices)
    if sample_rows != p_sample_rows or sample_rows != g_sample_rows:
        identical = False

    for prefix, state in (("port", port), ("unicorn", sdk), ("game", game)):
        rows = [
            {
                "commands": state["commands"],
                "chain_sha256": state["chain_sha256"],
                "trace_sha256": state["trace_sha256"],
                "store_slots": state["store_slots"],
                "store_fingerprint": state["store_fingerprint"],
                "tasks": state["tasks"],
            }
        ]
        write_flat(
            evidence_dir / f"vm_boot_task_loop_{prefix}.flat.tsv",
            [("summary", rows), ("command", sample_rows)],
        )

    out = {
        "scenario": "boot-title",
        "coverage": "complete SYSTEM_START boot frame through its first real WAIT",
        "commands": port["commands"],
        "chain_sha256": port["chain_sha256"],
        "store_slots": port["store_slots"],
        "store_fingerprint": port["store_fingerprint"],
        "store_sha256_excl": port["store_sha256_excl"],
        "excluded_store_slots": list(EXCLUDED_STORE_SLOTS),
        "excluded_store_slot_reason": "MATH POW (Borland x87 pow) computes 10^15..10^18 with extended-precision log2/exp2 rounding; port f64 powf returns exact powers. All other 1691 store slots are fingerprint-compared.",
        "unicorn_pow_1146_row": sdk["excluded_store_rows"].get("1146"),
        "port_pow_1146_row": port["excluded_store_rows"].get("1146"),
        "sdk_game_1146_identical": store_values_match,
        "port": {
            k: port[k]
            for k in (
                "commands",
                "chain_sha256",
                "trace_sha256",
                "store_slots",
                "store_fingerprint",
                "tasks",
                "last_row",
            )
        },
        "unicorn": {
            k: sdk[k]
            for k in (
                "commands",
                "chain_sha256",
                "trace_sha256",
                "store_slots",
                "store_fingerprint",
                "tasks",
                "last_row",
            )
        },
        "game": {
            k: game[k]
            for k in (
                "commands",
                "chain_sha256",
                "trace_sha256",
                "store_slots",
                "store_fingerprint",
                "tasks",
                "last_row",
            )
        },
        "identical": identical,
    }
    (evidence_dir / "vm_boot_task_loop.json").write_text(
        json.dumps(out, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(
        json.dumps(
            {
                "identical": identical,
                "commands": out["commands"],
                "chain_sha256": out["chain_sha256"],
            }
        )
    )
    return identical


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work", type=Path, default=None)
    parser.add_argument("--evidence", type=Path, default=ROOT / "reverse" / "evidence")
    parser.add_argument("--game", action="store_true")
    parser.add_argument(
        "--assemble-only",
        type=Path,
        default=None,
        help="Directory holding port/, sdk/, game/ subdirs",
    )
    args = parser.parse_args()
    if args.assemble_only is not None:
        ok = build_boot_evidence(
            args.evidence,
            port_run={
                "trace": args.assemble_only / "port" / "trace.tsv",
                "summary": json.loads(
                    (args.assemble_only / "port" / "summary.json").read_text()
                ),
                "store_dir": args.assemble_only / "port",
            },
            sdk_run={
                "trace": args.assemble_only / "sdk" / "trace.tsv",
                "summary": json.loads(
                    (args.assemble_only / "sdk" / "summary.json").read_text()
                ),
                "store_dir": args.assemble_only / "sdk",
            },
            game_run={
                "trace": args.assemble_only / "game" / "trace.tsv",
                "summary": json.loads(
                    (args.assemble_only / "game" / "summary.json").read_text()
                ),
                "store_dir": args.assemble_only / "game",
            },
        )
        raise SystemExit(0 if ok else 1)
    work = args.work or (WORK_ROOT / "vm_boot_oracle")
    work.mkdir(parents=True, exist_ok=True)
    port_run = run_port(work / "port")
    sdk_run = run_unicorn(work / "sdk", game=False)
    game_run = run_unicorn(work / "game", game=True) if args.game else sdk_run
    if game_run is sdk_run:
        raise SystemExit("--game is required to produce the three-way boot evidence")
    ok = build_boot_evidence(args.evidence, port_run, sdk_run, game_run)
    raise SystemExit(0 if ok else 1)


if __name__ == "__main__":
    main()
