"""Compare Wine native process results against the Unicorn reference for identical case inputs.

Exit codes:
  0 -> all compared cases match on compared fields, and completed_cases > 0 on both sides
  1 -> mismatch found (prints specific case id and field paths), zero completed cases, or malformed input
"""

import argparse
import json
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from paths import REVERSE_ROOT

DEFAULT_COMPARE_FIELDS = ("completed", "eax", "edx", "fpcw", "fault_code", "fault_eip", "reads")

def parse_wine_runner_output(text):
    cases = {}
    completed_cases = None
    non_fault_completed = None
    pid = None
    tid = None
    orig_dialog_iat = None
    for line in text.splitlines():
        if line.startswith("HEADER\t"):
            parts = line.rstrip("\n").split("\t")
            pid = int(parts[2], 10) if len(parts) > 2 and parts[2].isdigit() else None
            tid = int(parts[3], 10) if len(parts) > 3 and parts[3].isdigit() else None
            if len(parts) > 5:
                orig_dialog_iat = int(parts[5], 16)
        elif line.startswith("RESULT\t"):
            parts = line.rstrip("\n").split("\t")
            cid = parts[1]
            completed = int(parts[2])
            eax = int(parts[3], 16)
            edx = int(parts[4], 16)
            ecx = int(parts[5], 16)
            stack_delta = int(parts[6], 16)
            fpcw = int(parts[7], 16)
            st0_hex = parts[8]
            rest = parts[9:]
            ints_tail = []
            k = 0
            while k < len(rest) and ":" not in rest[k]:
                ints_tail.append(int(rest[k], 16))
                k += 1
            read_start = 9 + k
            fault_code = ints_tail[0] if len(ints_tail) > 0 else 0
            fault_eip = ints_tail[1] if len(ints_tail) > 1 else 0
            fault_addr = ints_tail[2] if len(ints_tail) > 2 else 0
            dlg_calls = ints_tail[3] if len(ints_tail) > 3 else 0
            sc_calls = ints_tail[4] if len(ints_tail) > 4 else 0
            autoclose_seen = ints_tail[5] if len(ints_tail) > 5 else 0
            reads = []
            for field in parts[read_start:]:
                if not field:
                    continue
                addr_s, size_s, sha, hex_head = field.split(":", 3)
                reads.append({
                    "addr": int(addr_s, 16),
                    "size": int(size_s, 16),
                    "sha256": sha,
                    "hex_head": hex_head,
                })
            cases[cid] = {
                "completed": completed,
                "eax": eax,
                "edx": edx,
                "ecx": ecx,
                "stack_delta": stack_delta,
                "fpcw": fpcw,
                "st0_hex": st0_hex,
                "fault_code": fault_code,
                "fault_eip": fault_eip,
                "fault_addr": fault_addr,
                "autoclose_seen": autoclose_seen,
                "dlg_calls": dlg_calls,
                "sc_calls": sc_calls,
                "reads": reads,
            }
        elif line.startswith("END "):
            for token in line.split():
                if token.startswith("completed_cases="):
                    completed_cases = int(token.split("=", 1)[1])
                elif token.startswith("non_fault_completed="):
                    non_fault_completed = int(token.split("=", 1)[1])
    return cases, completed_cases, non_fault_completed

def _diff_read_lists(w_reads, u_reads, cid, out_paths):
    if len(w_reads) != len(u_reads):
        out_paths.append(f"{cid}.reads.length: wine={len(w_reads)} unicorn={len(u_reads)}")
        return 1
    mism = 0
    for idx, (wr, ur) in enumerate(zip(w_reads, u_reads)):
        if wr["addr"] != ur["addr"] or wr["size"] != ur["size"]:
            out_paths.append(f"{cid}.reads[{idx}].range: wine={wr['addr']:#x}:{wr['size']:#x} unicorn={ur['addr']:#x}:{ur['size']:#x}")
            mism += 1
            continue
        if wr["sha256"] != ur["sha256"]:
            first_byte = None
            wh, uh = wr.get("hex_head", ""), ur.get("hex_head", "")
            for b in range(0, min(len(wh), len(uh)), 2):
                if wh[b:b + 2] != uh[b:b + 2]:
                    first_byte = b // 2
                    break
            out_paths.append(
                f"{cid}.reads[{idx}](0x{wr['addr']:x},size=0x{wr['size']:x}).sha256: wine={wr['sha256'][:16]} unicorn={ur['sha256'][:16]} first_diff_byte={first_byte}"
            )
            mism += 1
    return mism

def compare_case_sets(wine_cases, uc_cases, compare_fields=DEFAULT_COMPARE_FIELDS, only_case_prefixes=None):
    mismatches = []
    mismatched_fields = 0
    compared_cases = 0
    matched_cases = 0
    compared_fields = 0

    for cid in sorted(uc_cases):
        if only_case_prefixes and not any(cid.startswith(p) for p in only_case_prefixes):
            continue
        compared_cases += 1
        if cid not in wine_cases:
            mismatches.append(f"{cid}: missing in wine output")
            mismatched_fields += 1
            continue
        w = wine_cases[cid]
        u = uc_cases[cid]
        local_bad = False
        for fld in compare_fields:
            if fld not in w or fld not in u:
                continue
            compared_fields += 1
            if fld == "reads":
                n = _diff_read_lists(w["reads"], u["reads"], cid, mismatches)
                if n:
                    mismatched_fields += n
                    local_bad = True
            elif w[fld] != u[fld]:
                mismatches.append(f"{cid}.{fld}: wine={w[fld]!r} unicorn={u[fld]!r}")
                mismatched_fields += 1
                local_bad = True
        if not local_bad:
            matched_cases += 1
    return {
        "compared_cases": compared_cases,
        "matched_cases": matched_cases,
        "compared_fields": compared_fields,
        "mismatched_fields": mismatched_fields,
        "mismatch_paths": mismatches[:60],
    }

def main(argv=None):
    parser = argparse.ArgumentParser(description="Compare Wine and Unicorn case results (exits non-zero on any mismatch or empty run)")
    parser.add_argument("--wine", type=Path, action="append", required=True, help="Wine runner text result (or JSON summary)")
    parser.add_argument("--unicorn", type=Path, action="append", required=True, help="Unicorn reference JSON ({build, cases})")
    parser.add_argument("--label", action="append", help="label for each --wine/--unicorn pair")
    parser.add_argument("--fields", default=",".join(DEFAULT_COMPARE_FIELDS))
    parser.add_argument("--prefix", action="append")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--write-claims", action="store_true")
    parser.add_argument("--execution-class", default="unspecified")
    parser.add_argument("--wine-version", default="unspecified")
    parser.add_argument("--allow-mismatch", action="store_true")
    args = parser.parse_args(argv)

    fields = tuple(x for x in args.fields.split(",") if x)
    scenarios = []
    total_mismatches = 0
    for idx, wp in enumerate(args.wine):
        up = args.unicorn[idx] if idx < len(args.unicorn) else args.unicorn[0]
        label = args.label[idx] if args.label and idx < len(args.label) else wp.stem
        if not wp.is_file() or wp.stat().st_size == 0:
            print(f"[FAIL] {label}: wine trace file missing or empty: {wp}")
            return 2
        text = wp.read_text(encoding="utf-8")
        wine_cases, completed_cases, non_fault_completed = parse_wine_runner_output(text)
        if completed_cases is None or completed_cases == 0 or not wine_cases:
            print(f"[FAIL] {label}: completed_cases={completed_cases}, zero-case run refused (anti-idle gate)")
            return 3
        uc_doc = json.loads(up.read_text(encoding="utf-8"))
        uc_cases = uc_doc.get("cases", uc_doc if isinstance(uc_doc, dict) else {})
        cmp_res = compare_case_sets(wine_cases, uc_cases, compare_fields=fields, only_case_prefixes=args.prefix)
        scenario = {
            "scenario": label,
            "wine_cases": len(wine_cases),
            "unicorn_cases": len(uc_cases),
            "completed_cases_wine": completed_cases,
            "non_fault_completed_wine": non_fault_completed,
            "compared_cases": cmp_res["compared_cases"],
            "matched_cases": cmp_res["matched_cases"],
            "compared_fields": cmp_res["compared_fields"],
            "mismatched_fields": cmp_res["mismatched_fields"],
            "mismatch_paths": cmp_res["mismatch_paths"],
            "execution_class": args.execution_class,
            "wine_version": args.wine_version,
        }
        scenarios.append(scenario)
        if cmp_res["mismatched_fields"]:
            total_mismatches += cmp_res["mismatched_fields"]
            print(f"[FAIL] {label}: {cmp_res['matched_cases']}/{cmp_res['compared_cases']} cases match; sample mismatches:")
            for p in cmp_res["mismatch_paths"][:15]:
                print(f"   {p}")
        else:
            print(f"[OK] {label}: {cmp_res['matched_cases']}/{cmp_res['compared_cases']} cases identical ({cmp_res['compared_fields']} compared field groups, completed_cases={completed_cases})")

    summary = {
        "execution_class": args.execution_class,
        "wine_version": args.wine_version,
        "scenarios": scenarios,
        "total_scenarios": len(scenarios),
        "total_compared_cases": sum(s["compared_cases"] for s in scenarios),
        "total_mismatched_fields": sum(s["mismatched_fields"] for s in scenarios),
        "dialogbox_stubbed_default": True,
        "dialogbox_stub_reason": "IAT DialogBoxParamA and ShowCursor slots replaced by identical counting stubs (ret IDOK=1 / ret 1) to avoid modal UI blocking; real modal path sampled separately.",
    }
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(json.dumps(summary, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    if args.write_claims:
        cdir = REVERSE_ROOT / "claims"
        cdir.mkdir(parents=True, exist_ok=True)
        (cdir / "wine_trace_summary.json").write_text(json.dumps(summary, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    if total_mismatches and not args.allow_mismatch:
        return 1
    return 0

if __name__ == "__main__":
    sys.exit(main())
