#!/usr/bin/env python3
"""Targeted dynamic coverage of statically-known but replay-uncovered (command, kw_set) pairs.

Selects pure state/variable/math/flow/system-logic pairs from the `uncovered` list of
`reverse/evidence/corpus_replay_coverage.json`, locates one real corpus instruction per
pair in the extracted `ystNNNNN.ybn` scripts (using the exact kw_set algorithm of
`audit_corpus_coverage.py`, cross-verified against both `commands/YSC-GAME-0474.txt`
and the game `ysc.ybn` keyword tables), then executes that single real instruction
through the real decoder + handler + scheduler loop on both builds (SDK and game, one
clean subprocess per build). An instruction counts as newly covered only when it
completes without an Unicorn fault and without an engine error dialog on both builds.

Default run writes `reverse/.work/results/corpus_coverage_expansion.json`;
`--write-evidence` writes `reverse/evidence/corpus_coverage_expansion.json`;
`--check` compares against the committed evidence file and exits 0 on equality.
"""

import argparse
import hashlib
import json
import re
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
REVERSE_ROOT = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from common import COMMAND_ROOT, EVIDENCE_ROOT, WORK_ROOT
from paths import extracted_ysbin, results_dir

EVIDENCE_NAME = "corpus_coverage_expansion.json"
COVERAGE_SOURCE = "reverse/evidence/corpus_replay_coverage.json"

CANDIDATE_COMMANDS = {
    "GOSUB": 21,
    "S_INT": 1,
    "S_STR": 1,
    "S_FLT": 1,
    "END": 2,
    "RETURN": 5,
    "MATH": 4,
    "VARACT": 3,
    "IFBREAK": 1,
    "TASKINFO": 2,
}


def load_ysc_game_txt():
    kw_names = {}
    for line in (COMMAND_ROOT / "YSC-GAME-0474.txt").read_text().splitlines():
        m = re.match(r"\s*(\d+)\s+(\S+)\s+\(\s*(\d+)\)\s*(.*)", line)
        if not m:
            continue
        cid = int(m.group(1))
        named = {}
        for km in re.finditer(r"(\d+):([^ ]*)", m.group(4)):
            named[int(km.group(1))] = km.group(2)
        kw_names[cid] = (m.group(2), named)
    return kw_names


def xor_decrypt(buf):
    key = bytes.fromhex("781b7330")
    return bytes(b ^ key[i & 3] for i, b in enumerate(buf))


def parse_ystb_raw(path):
    d = path.read_bytes()
    if d[:4] != b"YSTB":
        return None
    ver, count, s1, s2, s3, s4 = struct.unpack_from("<6I", d, 4)
    if not (400 <= ver < 500):
        return None
    a1 = 0x20 + s1
    a2 = a1 + s2
    a3 = a2 + s3
    if a3 + s4 > len(d):
        return None
    return count, xor_decrypt(d[0x20:a1]), xor_decrypt(d[a1:a2])


def audit_kw_set(cid, argc, aidx, arg_at, named):
    kws = []
    for i in range(argc):
        if arg_at + i * 12 + 12 > len(aidx):
            break
        kw = aidx[arg_at + i * 12]
        kname = named.get(kw) if named else None
        if not kname:
            kname = f"kw{kw}" if named else "(positional)"
        kws.append(kname)
    named_kws = [kn for kn in kws if kn != "(positional)"]
    return "+".join(sorted(named_kws)) if named_kws else "(none)"


def select_pairs():
    coverage = json.loads((EVIDENCE_ROOT / "corpus_replay_coverage.json").read_text())
    uncovered = {
        (e["command"], e["kw_set"]): e["corpus_count"] for e in coverage["uncovered"]
    }
    ysc_txt = load_ysc_game_txt()
    by_cmd = {}
    for name, named in ysc_txt.values():
        by_cmd.setdefault(name, named)
    import run_p3_decoder_table as dec

    ysc_entries = dec.parse_ysc(extracted_ysbin(WORK_ROOT) / "ysc.ybn")[1]
    ysc_bin_names = {}
    for cid, (name, args) in enumerate(ysc_entries):
        ysc_bin_names[name] = [arg for arg, _, _ in args]
    ysbin = extracted_ysbin(WORK_ROOT)
    sites = {}
    for path in sorted(ysbin.glob("yst[0-9]*.ybn")):
        sid = int(path.stem[3:])
        parsed = parse_ystb_raw(path)
        if not parsed:
            continue
        count, inst, aidx = parsed
        arg_at = 0
        for pc in range(count):
            cid, argc = inst[pc * 4], inst[pc * 4 + 1]
            cname, named = ysc_txt.get(cid, (f"CMD_{cid}", {}))
            pair = (cname, audit_kw_set(cid, argc, aidx, arg_at, named))
            if pair in uncovered and pair not in sites:
                bin_named = ysc_bin_names.get(cname)
                bin_kws = []
                if bin_named is not None:
                    for i in range(argc):
                        kw = aidx[arg_at + i * 12]
                        bin_kws.append(
                            bin_named[kw]
                            if kw < len(bin_named) and bin_named[kw]
                            else "(positional)"
                        )
                    bin_named_kws = [k for k in bin_kws if k != "(positional)"]
                    bin_kset = (
                        "+".join(sorted(bin_named_kws)) if bin_named_kws else "(none)"
                    )
                else:
                    bin_kset = None
                sites[pair] = {
                    "script_id": sid,
                    "pc": pc,
                    "kw_set_ysc_txt": pair[1],
                    "kw_set_ysc_bin": bin_kset,
                }
            arg_at += argc * 12
    selected = []
    for command, cap in CANDIDATE_COMMANDS.items():
        pairs = sorted(
            (
                (kw_set, uncovered[(command, kw_set)])
                for cname, kw_set in uncovered
                if cname == command and (command, kw_set) in sites
            ),
            key=lambda item: (-item[1], item[0]),
        )
        for kw_set, corpus_count in pairs[:cap]:
            site = sites[(command, kw_set)]
            selected.append(
                {
                    "command": command,
                    "kw_set": kw_set,
                    "corpus_count": corpus_count,
                    "script_id": site["script_id"],
                    "pc": site["pc"],
                    "kw_set_verified": site["kw_set_ysc_bin"] == kw_set,
                }
            )
    selected.sort(key=lambda item: (item["command"], item["kw_set"]))
    return coverage, selected


def execute_pairs(build, selected):
    argv = sys.argv
    if build == "game" and "--game" not in argv:
        argv.append("--game")
    import struct as _struct

    from unicorn import UC_HOOK_CODE
    from unicorn.x86_const import UC_X86_REG_EAX
    from uc_cmd import ARG_INT
    from uc_task_loop import AFTER_HANDLER_FAST, AFTER_HANDLER_NORMAL, TaskLoop, _G

    def store_hash(t):
        h = hashlib.sha256()
        for slot in range(0x2000):
            desc = t.r32(t.VARS + slot * 4)
            if not desc:
                continue
            vtype = t.u.mem_read(desc, 1)[0]
            h.update(_struct.pack("<HB", slot, vtype))
            if vtype not in (1, 2, 3):
                continue
            ndims = t.u.mem_read(desc + 1, 1)[0]
            total = t.i64(desc + 0x28)
            h.update(_struct.pack("<Bq", ndims, total))
            if vtype == 1:
                h.update(bytes(t.u.mem_read(t.r32(desc + 0x30), total * 8)))
            elif vtype == 2:
                h.update(bytes(t.u.mem_read(t.r32(desc + 0x34), total * 8)))
            else:
                ptrs = t.r32(desc + 0x38)
                for i in range(total):
                    p = t.r32(ptrs + i * 4)
                    cell = b""
                    if p:
                        cell = bytes(t.u.mem_read(p, 512)).split(b"\x00")[0]
                    h.update(_struct.pack("<I", len(cell)))
                    h.update(cell)
        return h.hexdigest()

    def run_one(pair, with_globals):
        t = TaskLoop()
        t.declare_blank_slots()
        t.declare_script_locals(pair["script_id"])
        if with_globals:
            t.declare_global_ysv()
        script = t.load_ystb(pair["script_id"])
        script["script_id"] = pair["script_id"]
        ctx, _ = t.create_task("A", script)
        t.make_manager(t.tasks)
        t.e.p32(ctx + 0x8010, pair["pc"])
        fired = []

        def hook(u, a, size, ud):
            if a in (AFTER_HANDLER_FAST, AFTER_HANDLER_NORMAL) and not fired:
                fired.append(u.reg_read(UC_X86_REG_EAX) & 0xFF)
                t.u.mem_write(_G[0x7E05E8], b"\x01")

        t.u.hook_add(UC_HOOK_CODE, hook)
        try:
            snap = t.step_frame()
        except Exception as exc:
            return {
                "completed": False,
                "fault": f"{type(exc).__name__}: {str(exc)[:160]}",
            }
        arg_int = bytes(t.u.mem_read(ARG_INT, 64 * 8))
        return {
            "completed": True,
            "ret_eax_low": fired[0] if fired else None,
            "post_pc": t.r32(ctx + 0x8010),
            "post_script": _struct.unpack("<H", t.u.mem_read(ctx + 0x8028, 2))[0],
            "errors": [[label, code] for label, code in snap["errors"]],
            "store_sha256": store_hash(t),
            "arg_int_sha256": hashlib.sha256(arg_int).hexdigest(),
            "with_globals": with_globals,
        }

    results = {}
    for pair in selected:
        key = f"{pair['command']}|{pair['kw_set']}"
        attempt = run_one(pair, False)
        if attempt.get("completed") and attempt.get("errors"):
            retry = run_one(pair, True)
            if retry.get("completed") and not retry.get("errors"):
                attempt = retry
        elif not attempt.get("completed"):
            retry = run_one(pair, True)
            if retry.get("completed"):
                attempt = retry
        results[key] = attempt
    return results


def semantic_view(run):
    if not run.get("completed"):
        return {"completed": False}
    return {
        "completed": True,
        "ret_eax_low": run["ret_eax_low"],
        "post_pc": run["post_pc"],
        "post_script": run["post_script"],
        "errors": run["errors"],
        "store_sha256": run["store_sha256"],
        "arg_int_sha256": run["arg_int_sha256"],
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--build", choices=("sdk", "game"))
    parser.add_argument("--json-out", type=Path)
    parser.add_argument("--plan", type=Path)
    parser.add_argument("--write-evidence", action="store_true")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    if args.build:
        plan = json.loads(args.plan.read_text(encoding="utf-8"))
        results = execute_pairs(args.build, plan["selected"])
        args.json_out.write_text(
            json.dumps(results, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )
        return 0
    coverage, selected = select_pairs()
    out_dir = results_dir()
    out_dir.mkdir(parents=True, exist_ok=True)
    plan = {"selected": selected}
    plan_path = out_dir / "corpus_coverage_expansion_plan.json"
    plan_path.write_text(
        json.dumps(plan, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    per_build = {}
    for build in ("sdk", "game"):
        with tempfile.NamedTemporaryFile(
            mode="r", suffix=f"_{build}.json", delete=False
        ) as tmp:
            tmp_path = Path(tmp.name)
        proc = subprocess.run(
            [
                sys.executable,
                str(Path(__file__).resolve()),
                "--build",
                build,
                "--json-out",
                str(tmp_path),
                "--plan",
                str(plan_path),
            ],
            capture_output=True,
            text=True,
        )
        if proc.returncode != 0:
            sys.stdout.write(proc.stdout)
            sys.stderr.write(proc.stderr)
            print(f"[FAIL] {build} execution pass exited {proc.returncode}")
            return 1
        per_build[build] = json.loads(tmp_path.read_text(encoding="utf-8"))
        tmp_path.unlink()
    pairs_doc = []
    skipped = []
    covered = 0
    for pair in selected:
        key = f"{pair['command']}|{pair['kw_set']}"
        sdk = per_build["sdk"][key]
        game = per_build["game"][key]
        entry = {
            "command": pair["command"],
            "kw_set": pair["kw_set"],
            "corpus_count": pair["corpus_count"],
            "script_id": pair["script_id"],
            "pc": pair["pc"],
            "kw_set_verified": pair["kw_set_verified"],
            "sdk": sdk,
            "game": game,
        }
        both_completed = sdk.get("completed") and game.get("completed")
        clean = (
            both_completed
            and not sdk.get("errors")
            and not game.get("errors")
        )
        entry["identical_between_builds"] = (
            semantic_view(sdk) == semantic_view(game) if both_completed else False
        )
        if not both_completed:
            reasons = []
            for build, run in (("sdk", sdk), ("game", game)):
                if not run.get("completed"):
                    reasons.append(f"{build}: {run.get('fault')}")
            skipped.append(
                {
                    "command": pair["command"],
                    "kw_set": pair["kw_set"],
                    "corpus_count": pair["corpus_count"],
                    "script_id": pair["script_id"],
                    "pc": pair["pc"],
                    "reason": "; ".join(reasons),
                }
            )
            continue
        if not clean:
            entry["executed_with_engine_error"] = True
            pairs_doc.append(entry)
            continue
        covered += 1
        pairs_doc.append(entry)
    baseline_pairs = coverage["corpus_pairs"]
    baseline_executed = coverage["executed_pairs"]
    doc = {
        "baseline": {
            "source": COVERAGE_SOURCE,
            "corpus_pairs": baseline_pairs,
            "executed_pairs": baseline_executed,
        },
        "kw_set_format": "sorted keyword names of the instruction's windows joined by '+', '(none)' when no named windows; recomputed from the YSTB window records with both commands/YSC-GAME-0474.txt and the game ysc.ybn keyword tables (kw_set_verified=true requires both to equal the pair)",
        "execution_model": "one real corpus instruction per pair executed through the real decoder (0x41ff31/0x420415) + handler + scheduler loop (0x404208) on both builds; scheduler halted after the first dispatched instruction via the 0x7E05E8 stop byte; store hash covers values only (no addresses)",
        "new_pairs_covered": covered,
        "new_executed_pairs_total": baseline_executed + covered,
        "remaining_uncovered": baseline_pairs - baseline_executed - covered,
        "pairs": pairs_doc,
        "skipped_external_dependency": skipped,
    }
    unverified = [p for p in selected if not p["kw_set_verified"]]
    if unverified:
        print(f"[FAIL] kw_set verification failed for {len(unverified)} pairs")
        return 1
    from evidence_io import emit_json

    emit_json(EVIDENCE_NAME, doc, write_evidence=args.write_evidence)
    print(
        json.dumps(
            {
                "new_pairs_covered": covered,
                "new_executed_pairs_total": doc["new_executed_pairs_total"],
                "remaining_uncovered": doc["remaining_uncovered"],
                "skipped": len(skipped),
                "engine_error": sum(
                    1 for p in pairs_doc if p.get("executed_with_engine_error")
                ),
            },
            sort_keys=True,
        )
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
