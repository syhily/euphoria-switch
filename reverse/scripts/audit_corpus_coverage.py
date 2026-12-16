#!/usr/bin/env python3
"""Corpus-driven (command, keyword_set) coverage audit for Euphoria (YU-RIS 0.474)."""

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
        for km in re.finditer(r"(\d+):([^ ]+)", m.group(4)):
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


def main():
    cmd_names, kw_names = load_ysc()
    yst_sources = load_yst_names()
    ysbin = WORK_ROOT / "gamefull" / "ysbin"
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
            for _ in range(argc):
                if arg_at + 12 > len(aidx):
                    break
                kw = aidx[arg_at]
                arg_at += 12
                kname = kw_names.get(cid, {}).get(kw, f"kw{kw}")
                kws.append((kw, kname))
            cmd_totals[cname] += 1
            for _, kname in kws:
                kw_used_by_cmd[cname][kname] += 1
            key = (
                "+".join(kn for _, kn in sorted(kws, key=lambda x: x[0]))
                if kws
                else "(none)"
            )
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


if __name__ == "__main__":
    main()
