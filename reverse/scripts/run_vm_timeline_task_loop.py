#!/usr/bin/env python3
"""Scenario input/timer timeline and later multi-task graph VM task-loop evidence."""

import argparse
import hashlib
import json
from pathlib import Path

from common import WORK_ROOT
from run_vm_boot_task_loop_oracle import EXCLUDED_STORE_SLOTS, run_port, run_unicorn
from vm_task_loop_evidence import extract_sample_rows, write_flat

ROOT = Path(__file__).resolve().parents[2]

DEFAULT_TIMELINE = (
    "\n".join(
        [
            "1\tcursor\t150\t120",
            "1\tdown\tMOUSE_L\t1",
            "2\tup\tMOUSE_L\t1",
            "2\tcursor\t480\t360",
            "2\tdown\tKEY_SPACE\t1",
            "3\tup\tKEY_SPACE\t1",
            "3\tdown\tKEY_ENTER\t1",
            "3\tup\tKEY_ENTER\t1",
            "4\tcursor\t600\t200",
            "4\tpulse\tKEY_CTRL\t1",
            "4\tdown\tMOUSE_R\t1",
            "5\tup\tMOUSE_R\t1",
            "5\tdown\tKEY_A\t1",
            "6\tup\tKEY_A\t1",
        ]
    )
    + "\n"
)

EXPECTED_FRAMES = 8
MAX_COMMANDS = 3000000
EXPECTED_TASKS = {
    "SYSTEM",
    "es.IDSubTask",
    "es.IDSubTask2",
    "es.IDBtnTask",
    "es.ScenarioScript",
}


def file_sha256(path):
    h = hashlib.sha256()
    with Path(path).open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def store_fingerprint_excluding(store_path, excluded):
    fp = bytearray(32)
    for line in Path(store_path).read_text(encoding="ascii").splitlines():
        if not line:
            continue
        sid = int(line.split("\t", 1)[0])
        if sid in excluded:
            continue
        digest = hashlib.sha256(line.encode("ascii")).digest()
        for k in range(32):
            fp[k] ^= digest[k]
    return fp.hex()


def build_timeline_evidence(
    evidence_dir, port_runs, sdk_runs, game_runs, timeline_path
):
    evidence_dir = Path(evidence_dir)
    evidence_dir.mkdir(parents=True, exist_ok=True)

    traces = [
        Path(port_runs["trace"]),
        Path(sdk_runs["trace"]),
        Path(game_runs["trace"]),
    ]
    summaries = [port_runs["summary"], sdk_runs["summary"], game_runs["summary"]]

    chains = [bytearray(32), bytearray(32), bytearray(32)]
    counts = [0, 0, 0]
    task_firsts = [{}, {}, {}]
    task_counts = [{}, {}, {}]
    switches = [0, 0, 0]
    max_depths = [[0, 0, 0], [0, 0, 0], [0, 0, 0]]
    last_cols = [None, None, None]
    now_counts = {}
    mismatches = []

    with traces[0].open(encoding="utf-8") as f0, traces[1].open(
        encoding="utf-8"
    ) as f1, traces[2].open(encoding="utf-8") as f2:
        while True:
            rows = (f0.readline(), f1.readline(), f2.readline())
            if not rows[0] and not rows[1] and not rows[2]:
                break
            if not all(rows):
                raise SystemExit("trace lengths differ")
            if rows[0] != rows[1] or rows[1] != rows[2]:
                if len(mismatches) < 5:
                    mismatches.append(
                        {
                            "index": counts[0] + 1,
                            "port": rows[0].rstrip()[:160],
                            "sdk": rows[1].rstrip()[:160],
                            "game": rows[2].rstrip()[:160],
                        }
                    )
            prev_task_names = None
            cur_task_names = []
            for side, line in enumerate(rows):
                chains[side][:] = hashlib.sha256(
                    bytes(chains[side]) + line.encode("utf-8")
                ).digest()
                cols = line.rstrip("\n").split("\t")
                cur_task_names.append(cols[3])
                task_name = cols[3]
                task_counts[side][task_name] = task_counts[side].get(task_name, 0) + 1
                counts[side] += 1
                idx = counts[side]
                if task_name not in task_firsts[side]:
                    task_firsts[side][task_name] = {
                        "command_index": idx,
                        "script": int(cols[0]),
                        "pc": int(cols[1]),
                        "name": cols[2],
                        "now_ms": int(cols[13]),
                    }
                if side == 0:
                    now = int(cols[13])
                    now_counts[now] = now_counts.get(now, 0) + 1
                for dpos, col_idx in enumerate((10, 11, 12)):
                    depth = int(cols[col_idx])
                    if depth > max_depths[side][dpos]:
                        max_depths[side][dpos] = depth
                last_cols[side] = cols
            cur = tuple(cur_task_names)
            prev = getattr(build_timeline_evidence, "_prev", None)
            if prev is not None and cur != prev:
                for side in range(3):
                    if prev[side] != cur[side]:
                        switches[side] += 1
            build_timeline_evidence._prev = cur
    build_timeline_evidence._prev = None

    for side, summary in enumerate(summaries):
        if counts[side] != MAX_COMMANDS:
            raise SystemExit(
                f"expected {MAX_COMMANDS} commands on side {side}, got {counts[side]}"
            )
        if summary.get("chain_sha256") != chains[side].hex():
            raise SystemExit(
                f"summary chain differs from recomputed chain on side {side}"
            )

    first_tasks = task_firsts[0]
    wanted = set(range(1, 25))
    for info in first_tasks.values():
        idx = info["command_index"]
        wanted.update(range(max(1, idx - 6), idx + 7))
    wanted.update(range(MAX_COMMANDS - 23, MAX_COMMANDS + 1))
    wanted = sorted(wanted)
    samples_p, _ = extract_sample_rows(traces[0], wanted)
    samples_u, _ = extract_sample_rows(traces[1], wanted)
    samples_g, _ = extract_sample_rows(traces[2], wanted)

    last_fp = [last_cols[s][15] for s in range(3)]
    port_store = Path(port_runs["store_dir"]) / "store_final.tsv"
    port_store_fp_match = False
    if port_store.is_file():
        port_store_fp_match = (
            store_fingerprint_excluding(port_store, EXCLUDED_STORE_SLOTS) == last_fp[0]
        )

    observed_tasks = set(task_counts[0])
    expected_present = EXPECTED_TASKS.issubset(observed_tasks)
    final_tasks = sorted(
        t["name"] for t in (summaries[0]["frames"][-1].get("task_details") or [])
    ) or sorted(observed_tasks)
    all_rows_equal = not mismatches

    extra_store_checks = {}
    identical_extra = True
    uc_store_paths = [
        Path(r["store_dir"]) / "store_final.tsv" for r in (sdk_runs, game_runs)
    ]
    if port_store.is_file() and all(p.is_file() for p in uc_store_paths):

        def canonical_store_sha(path):
            lines = [
                l
                for l in Path(path).read_text(encoding="ascii").splitlines()
                if l and int(l.split("\t", 1)[0]) not in EXCLUDED_STORE_SLOTS
            ]
            lines.sort(key=lambda l: int(l.split("\t", 1)[0]))
            return hashlib.sha256(("\n".join(lines) + "\n").encode("ascii")).hexdigest()

        p_s, u_s, g_s = [canonical_store_sha(p) for p in (port_store, *uc_store_paths)]
        extra_store_checks = {
            "mode": "all_three_store_final_tsv",
            "store_sha256_excl_1146": [p_s, u_s, g_s],
            "identical": p_s == u_s == g_s,
        }
        identical_extra = extra_store_checks["identical"]
    else:
        extra_path = Path(port_runs["trace"]).parent / "extra_store_check.json"
        if extra_path.is_file():
            extra_store_checks = json.loads(extra_path.read_text(encoding="utf-8"))
            identical_extra = bool(extra_store_checks.get("identical"))

    identical = (
        all_rows_equal
        and identical_extra
        and chains[0].hex() == chains[1].hex() == chains[2].hex()
        and last_fp[0] == last_fp[1] == last_fp[2]
        and port_store_fp_match
        and samples_p == samples_u == samples_g
        and task_counts[0] == task_counts[1] == task_counts[2]
        and task_firsts[0] == task_firsts[1] == task_firsts[2]
        and switches[0] == switches[1] == switches[2]
        and expected_present
        and len(summaries[0]["frames"]) >= 5
        and not summaries[1].get("error")
        and not summaries[2].get("error")
        and not summaries[1].get("script_load_errors")
        and not summaries[2].get("script_load_errors")
        and not summaries[1].get("init_eval_errors")
        and not summaries[2].get("init_eval_errors")
        and summaries[1].get("engine_errors", 0) == 0
        and summaries[2].get("engine_errors", 0) == 0
    )

    result = {
        "scenario": "boot-title",
        "coverage": {
            "input_timer_timeline": True,
            "later_multi_task_graph": True,
            "budget_commands": MAX_COMMANDS,
            "logical_frames_compared": len(summaries[0]["frames"]),
            "timeline_tsv": Path(timeline_path).read_text(encoding="utf-8"),
            "clock_step_ms": 16,
        },
        "commands": counts[0],
        "chain_sha256": chains[0].hex(),
        "store_slots": int(last_cols[0][14]),
        "store_fingerprint": last_fp[0],
        "store_full_snapshot_parity": extra_store_checks,
        "excluded_store_slots": list(EXCLUDED_STORE_SLOTS),
        "excluded_store_slot_reason": (
            "Slot 1146 caches MATH POW(10,15..18) computed by the binary's static Borland x87 pow "
            "(10^15=1000000000000003.5) vs host f64 powf; SDK and game produce identical values for 1146. "
            "All other store slots are compared per command."
        ),
        "task_counts": task_counts[0],
        "task_first": first_tasks,
        "task_switches": switches[0],
        "now_ms_counts": {str(k): now_counts[k] for k in sorted(now_counts)},
        "max_depths": max_depths[0],
        "final_tasks": final_tasks,
        "unmatched_rows": mismatches,
        "frames_summary": [
            {
                "frame": f.get("frame"),
                "commands": f.get("commands"),
                "chain_sha256": f.get("chain_sha256"),
                "slots": f.get("slots"),
            }
            for f in summaries[0]["frames"]
        ],
        "port": {
            "chain_sha256": chains[0].hex(),
            "store_fingerprint": last_fp[0],
            "trace_sha256": file_sha256(traces[0]),
        },
        "unicorn": {
            "chain_sha256": chains[1].hex(),
            "store_fingerprint": last_fp[1],
            "trace_sha256": file_sha256(traces[1]),
        },
        "game": {
            "chain_sha256": chains[2].hex(),
            "store_fingerprint": last_fp[2],
            "trace_sha256": file_sha256(traces[2]),
        },
        "identical": identical,
    }

    for name, tr_chain, fp, tc, tf, sw in (
        (
            "port",
            chains[0].hex(),
            last_fp[0],
            task_counts[0],
            task_firsts[0],
            switches[0],
        ),
        (
            "unicorn",
            chains[1].hex(),
            last_fp[1],
            task_counts[1],
            task_firsts[1],
            switches[1],
        ),
        (
            "game",
            chains[2].hex(),
            last_fp[2],
            task_counts[2],
            task_firsts[2],
            switches[2],
        ),
    ):
        summary_rows = [
            {
                "commands": counts[0],
                "chain_sha256": tr_chain,
                "store_fingerprint": fp,
                "task_switches": sw,
                "tasks_seen": sorted(tc),
            }
        ]
        write_flat(
            evidence_dir / f"vm_timeline_multitask_{name}.flat.tsv",
            [
                ("summary", summary_rows),
                ("task", [tf[k] for k in sorted(tf)]),
                (
                    "task_count",
                    [{"task": k, "count": v} for k, v in sorted(tc.items())],
                ),
                ("command", samples_p),
            ],
        )

    (evidence_dir / "vm_timeline_multitask.json").write_text(
        json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(
        json.dumps(
            {
                "identical": identical,
                "commands": result["commands"],
                "chain_sha256": result["chain_sha256"],
                "task_counts": result["task_counts"],
            }
        )
    )
    return identical


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work", type=Path, default=None)
    parser.add_argument("--evidence", type=Path, default=ROOT / "reverse" / "evidence")
    parser.add_argument("--assemble-only", type=Path, default=None)
    args = parser.parse_args()

    if args.assemble_only is not None:
        base = args.assemble_only

        def load_side(name):
            d = base / name
            store_dir = d if (d / "store_final.tsv").is_file() else d / "vm_frames"
            return {
                "trace": d / "trace.tsv",
                "summary": json.loads((d / "summary.json").read_text()),
                "store_dir": store_dir,
            }

        ok = build_timeline_evidence(
            args.evidence,
            load_side("port"),
            load_side("sdk"),
            load_side("game"),
            base / "timeline.tsv",
        )
        raise SystemExit(0 if ok else 1)

    work = args.work or (WORK_ROOT / "vm_timeline_oracle")
    work.mkdir(parents=True, exist_ok=True)
    timeline_path = work / "timeline.tsv"
    timeline_path.write_text(DEFAULT_TIMELINE, encoding="utf-8")
    port = run_port(
        work / "port",
        max_commands=MAX_COMMANDS,
        frames=EXPECTED_FRAMES,
        timeline=timeline_path,
    )
    sdk = run_unicorn(
        work / "sdk",
        game=False,
        max_commands=MAX_COMMANDS,
        frames=EXPECTED_FRAMES,
        timeline=timeline_path,
    )
    game = run_unicorn(
        work / "game",
        game=True,
        max_commands=MAX_COMMANDS,
        frames=EXPECTED_FRAMES,
        timeline=timeline_path,
    )
    ok = build_timeline_evidence(args.evidence, port, sdk, game, timeline_path)
    raise SystemExit(0 if ok else 1)


if __name__ == "__main__":
    main()
