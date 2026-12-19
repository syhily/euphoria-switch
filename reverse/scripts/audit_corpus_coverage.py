#!/usr/bin/env python3
from paths import extracted_ysbin, extracted_root
"""Corpus-driven (command, keyword_set) coverage audit for Euphoria (YU-RIS 0.474)."""

import argparse
import glob
import json
import os
import re
import struct
from collections import Counter, defaultdict
from common import COMMAND_ROOT, EVIDENCE_ROOT, WORK_ROOT

KEY = bytes.fromhex("781b7330")


def xor_decrypt(buf):
    return bytes(b ^ KEY[i & 3] for i, b in enumerate(buf))


def load_ysc():
    cmd_names = {}
    kw_names = {}
    ysc_path = COMMAND_ROOT / "YSC-GAME-0474.txt"
    for line in ysc_path.read_text().splitlines():
        m = re.match(r"\s*(\d+)\s+(\S+)\s+\(\s*(\d+)\)\s*(.*)", line)
        if not m:
            continue
        cid = int(m.group(1))
        cmd_names[cid] = m.group(2)
        kw_names[cid] = {}
        for km in re.finditer(r"(\d+):([^ ]*)", m.group(4)):
            kw_names[cid][int(km.group(1))] = km.group(2)
    return cmd_names, kw_names


def load_yst_names():
    p = COMMAND_ROOT / "YST-LIST-GAME.txt"
    names = {}
    for line in p.read_text().splitlines():
        m = re.match(r"\s*(\d+)\s+(.*)", line)
        if m:
            names[f"yst{int(m.group(1)):05d}.ybn"] = m.group(2).strip()
    return names


def parse_ystb(path):
    d = path.read_bytes()
    if d[:4] != b"YSTB":
        return None
    ver, count, s1, s2, s3, s4 = struct.unpack_from("<6I", d, 4)
    if not (400 <= ver < 500):
        return None
    a1 = 0x20 + s1
    a2 = a1 + s2
    a3 = a2 + s3
    end = a3 + s4
    if end > len(d):
        return None
    inst = xor_decrypt(d[0x20:a1])
    aidx = xor_decrypt(d[a1:a2])
    lines = xor_decrypt(d[a3:end])
    ln = (
        [struct.unpack_from("<I", lines, i * 4)[0] for i in range(count)]
        if s4 >= count * 4
        else [0] * count
    )
    return count, inst, aidx, ln


def script_pc_table(path, cmd_names, kw_names):
    parsed = parse_ystb(path)
    if not parsed:
        return []
    count, inst, aidx, ln = parsed
    arg_at = 0
    rows = []
    for pc in range(count):
        cid = inst[pc * 4]
        argc = inst[pc * 4 + 1]
        cname = cmd_names.get(cid, f"CMD_{cid}")
        kws = []
        named = kw_names.get(cid, {})
        for _ in range(argc):
            if arg_at + 12 > len(aidx):
                break
            kw = aidx[arg_at]
            arg_at += 12
            kname = named.get(kw) if named else None
            if not kname:
                kname = f"kw{kw}" if named else "(positional)"
            kws.append((kw, kname))
        named_kws = [kn for _, kn in kws if kn != "(positional)"]
        key = "+".join(sorted(named_kws)) if named_kws else "(none)"
        rows.append((cname, key))
    return rows


def trace_coverage(
    trace_paths,
    corpus_pairs,
    script_pcs,
    coverage_paths=(),
    harness_paths=(),
    documented=None,
):
    seen = Counter()
    domains = Counter()
    commands = Counter()
    unknown = 0
    mismatched = 0
    covered_scripts = set()
    for path in coverage_paths:
        with open(path, "r", errors="replace") as handle:
            for line in handle:
                try:
                    entry = json.loads(line)
                except json.JSONDecodeError:
                    continue
                sid = entry.get("script")
                pc = entry.get("pc")
                if not isinstance(sid, int) or not isinstance(pc, int):
                    unknown += 1
                    continue
                rows = script_pcs.get(sid)
                if rows is None or pc < 0 or pc >= len(rows):
                    unknown += 1
                    continue
                cname, kset = rows[pc]
                covered_scripts.add(sid)
                seen[(cname, kset)] += 1
                commands[cname] += 1
    for path in trace_paths:
        with open(path, "r", errors="replace") as handle:
            for line in handle:
                if (
                    '"kind":"domain_call"' not in line
                    and '"kind": "domain_call"' not in line
                ):
                    continue
                try:
                    event = json.loads(line)
                except json.JSONDecodeError:
                    continue
                name = event.get("name")
                domains[event.get("domain")] += 1
                commands[name] += 1
                sid = event.get("script")
                pc = event.get("pc")
                if not isinstance(sid, int) or not isinstance(pc, int):
                    continue
                rows = script_pcs.get(sid)
                if rows is None or pc < 0 or pc >= len(rows):
                    unknown += 1
                    continue
                cname, kset = rows[pc]
                if cname != name:
                    mismatched += 1
                seen[(cname, kset)] += 1
    uncovered = sorted(
        [
            (name, kset, corpus_pairs[(name, kset)])
            for name, kset in corpus_pairs
            if (name, kset) not in seen
        ],
        key=lambda item: (-item[2], item[0], item[1]),
    )
    loaded_pairs = set()
    for sid in covered_scripts:
        for pair in script_pcs.get(sid, ()):
            loaded_pairs.add(pair)
    in_loaded_scripts = sum(
        1 for name, kset, _ in uncovered if (name, kset) in loaded_pairs
    )
    harness = {}
    for path in harness_paths:
        with open(path, "r") as handle:
            try:
                data = json.load(handle)
            except json.JSONDecodeError:
                continue
        name = os.path.basename(path)
        suite = name[: -len("_game.json")] if name.endswith("_game.json") else name[:-5]
        build = "game" if name.endswith("_game.json") else "sdk"
        for cname, keys in data.items():
            for key in keys:
                harness.setdefault((cname, key), []).append(f"{suite}:{build}")
    replay_atoms = defaultdict(set)
    suite_atoms = defaultdict(set)
    for (cname, kset) in seen:
        if kset != "(none)":
            replay_atoms[cname].update(kset.split("+"))
    for (cname, kset) in harness:
        if kset != "(none)":
            suite_atoms[cname].update(kset.split("+"))
    documented = documented or {}
    classified = []
    for name, kset, count in uncovered:
        entry = {"command": name, "kw_set": kset, "corpus_count": count}
        reason = documented.get(f"{name} {kset}") or documented.get(name)
        if (name, kset) in harness:
            entry["class"] = "suite"
            entry["suites"] = sorted(set(harness[(name, kset)]))
        elif reason:
            entry["class"] = "documented"
            entry["reason"] = reason
        else:
            missing = [
                atom
                for atom in ([] if kset == "(none)" else kset.split("+"))
                if atom not in replay_atoms[name] and atom not in suite_atoms[name]
            ]
            if not missing:
                entry["class"] = "suite-atoms"
            else:
                entry["class"] = "unexercised"
                entry["missing_keywords"] = missing
        classified.append(entry)
    return {
        "trace_files": [os.path.basename(path) for path in trace_paths],
        "coverage_files": [os.path.basename(path) for path in coverage_paths],
        "harness_files": [os.path.basename(path) for path in harness_paths],
        "domain_calls": dict(domains),
        "commands": dict(commands),
        "unmapped_events": unknown,
        "name_mismatches": mismatched,
        "corpus_pairs": len(corpus_pairs),
        "executed_pairs": len(corpus_pairs) - len(uncovered),
        "uncovered_in_loaded_scripts": in_loaded_scripts,
        "uncovered_in_unloaded_scripts": len(uncovered) - in_loaded_scripts,
        "uncovered": [
            {"command": name, "kw_set": kset, "corpus_count": count}
            for name, kset, count in uncovered
        ],
        "uncovered_classes": dict(Counter(e["class"] for e in classified)),
        "uncovered_classified": classified,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--traces",
        nargs="+",
        default=None,
        help="comma-free list of EUPHORIA_COMMAND_TRACE files (shell-expanded) to audit executed coverage",
    )
    parser.add_argument(
        "--coverage-files",
        nargs="+",
        default=None,
        help="EUPHORIA_COMMAND_COVERAGE first-hit (script, pc) files from complete replays",
    )
    parser.add_argument(
        "--coverage-out",
        default=str(WORK_ROOT / "corpus_replay_coverage.json"),
        help="where to write the replay-coverage report",
    )
    parser.add_argument(
        "--harness-coverage",
        nargs="+",
        default=None,
        help="comma-free list of harness keyword-coverage files (reverse/scripts/uc_cmd.py writes one per suite run under WORK_ROOT/harness_kw_coverage); an uncovered pair counts as suite-executed when a suite ran the same (command, keyword_set) through the real handler",
    )
    args = parser.parse_args()
    cmd_names, kw_names = load_ysc()
    yst_sources = load_yst_names()
    ysbin = extracted_ysbin(WORK_ROOT)
    scripts = sorted(ysbin.glob("yst[0-9]*.ybn"))
    assert len(scripts) >= 580, f"expected unpacked Euphoria scripts under {ysbin}"

    cmd_totals = Counter()
    kw_sets_by_cmd = defaultdict(Counter)
    kw_used_by_cmd = defaultdict(Counter)
    rep_site = {}

    for path in scripts:
        parsed = parse_ystb(path)
        if not parsed:
            continue
        count, inst, aidx, ln = parsed
        arg_at = 0
        src_name = yst_sources.get(path.name, path.name)
        for pc in range(count):
            cid = inst[pc * 4]
            argc = inst[pc * 4 + 1]
            cname = cmd_names.get(cid, f"CMD_{cid}")
            kws = []
            named = kw_names.get(cid, {})
            for _ in range(argc):
                if arg_at + 12 > len(aidx):
                    break
                kw = aidx[arg_at]
                arg_at += 12
                kname = named.get(kw) if named else None
                if not kname:
                    kname = f"kw{kw}" if named else "(positional)"
                kws.append((kw, kname))
            cmd_totals[cname] += 1
            for _, kname in kws:
                kw_used_by_cmd[cname][kname] += 1
            named_kws = [kn for _, kn in kws if kn != "(positional)"]
            key = "+".join(sorted(named_kws)) if named_kws else "(none)"
            kw_sets_by_cmd[cname][key] += 1
            if (cname, key) not in rep_site:
                rep_site[(cname, key)] = f"{src_name} pc{pc}/L{ln[pc]}"

    audit = {
        "scripts_scanned": len(scripts),
        "total_commands": sum(cmd_totals.values()),
        "distinct_commands": len(cmd_totals),
        "commands": {},
    }
    for cname, total in cmd_totals.most_common():
        sets = []
        for kset, cnt in kw_sets_by_cmd[cname].most_common():
            sets.append(
                {"kw_set": kset, "count": cnt, "sample": rep_site[(cname, kset)]}
            )
        audit["commands"][cname] = {
            "count": total,
            "keywords_used": dict(kw_used_by_cmd[cname].most_common()),
            "distinct_kw_sets": len(sets),
            "kw_sets": sets,
        }

    dst = EVIDENCE_ROOT / "corpus_coverage_audit.json"
    with dst.open("w") as f:
        json.dump(audit, f, indent=2)

    focus = [
        "VARACT",
        "VARINFO",
        "CGINFO",
        "FONT",
        "FONTINFO",
        "WINDOW",
        "WINDOWINFO",
        "SOUND",
        "SOUNDINFO",
        "SOUNDEND",
        "FILEACT",
        "FILEINFO",
        "MATH",
        "MATH3D",
        "TASK",
        "TASKINFO",
        "MOVIE",
        "MOVIEINFO",
        "YMV",
        "YMVINFO",
        "FPS",
        "MOUSE",
        "INPUT",
        "SAVE",
        "LOAD",
        "SAVEEND",
        "SYSTEM",
        "DIALOG",
        "MENU",
        "MENUINFO",
    ]
    print(
        f"Scanned {len(scripts)} scripts, {sum(cmd_totals.values())} commands, {len(cmd_totals)} distinct commands"
    )
    for c in focus:
        if c in audit["commands"]:
            entry = audit["commands"][c]
            kws = ", ".join(f"{k}:{v}" for k, v in entry["keywords_used"].items())
            print(
                f"  {c:12s} ({entry['count']:4d}, {entry['distinct_kw_sets']:2d} sets): {kws}"
            )
    print(f"Wrote {dst}")
    if args.traces or args.coverage_files:
        trace_paths = []
        for pattern in args.traces or []:
            matches = glob.glob(pattern)
            trace_paths.extend(matches or [pattern])
        coverage_paths = []
        for pattern in args.coverage_files or []:
            matches = glob.glob(pattern)
            coverage_paths.extend(matches or [pattern])
        corpus_pairs = {
            (cname, kset): cnt
            for cname, sets in kw_sets_by_cmd.items()
            for kset, cnt in sets.items()
        }
        script_pcs = {}
        for path in scripts:
            try:
                sid = int(path.stem[3:])
            except ValueError:
                continue
            script_pcs[sid] = script_pc_table(path, cmd_names, kw_names)
        harness_paths = []
        for pattern in args.harness_coverage or []:
            matches = glob.glob(pattern)
            harness_paths.extend(matches)
        documented = {}
        reasons = EVIDENCE_ROOT / "corpus_unreachable.json"
        if reasons.exists():
            documented = json.loads(reasons.read_text())
        report = trace_coverage(
            trace_paths,
            corpus_pairs,
            script_pcs,
            coverage_paths,
            harness_paths,
            documented,
        )
        with open(args.coverage_out, "w") as handle:
            json.dump(report, handle, indent=1)
            handle.write("\n")
        print(
            f"Replay coverage: {report['executed_pairs']}/{report['corpus_pairs']} "
            f"corpus (command, keyword_set) pairs executed, "
            f"{len(report['uncovered'])} uncovered, "
            f"{report['unmapped_events']} unmapped events, "
            f"{report['name_mismatches']} name mismatches"
        )
        if harness_paths:
            print(
                f"Uncovered pairs by class: {report['uncovered_classes']} "
                f"({len(harness_paths)} harness coverage files)"
            )
        print(f"Wrote {args.coverage_out}")


if __name__ == "__main__":
    main()
