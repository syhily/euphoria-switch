#!/usr/bin/env python3
"""Corpus survey of every `CGACT[COPY2=1 ID=":/W0/"]` site: what the same tick does before the capture.

A tick ends at the previous frame-advancing command (`WAIT`, `TEXT`, `DIALOG`, `INPUT`, `MOVIE`) in the
same script or at the previous label (execution enters a subroutine at its label, so earlier commands belong
to other routines), whichever is later. Everything after it up to the site is listed, with every `GOSUB` expanded through the label
table (`ysl.ybn`) so the layer commands inside the subroutine (depth <= 3) are visible. A site counts as a
same-tick mutation when a `CG`/`CGACT`/`CGEND` that does not name the copy target (`ID2`) runs there,
directly or inside a called subroutine; a frame-advancing command inside those subroutines is reported
because it would move part of the work into an earlier tick.

Output `reverse/evidence/w0_copy_sites.tsv` (one row per site) and `w0_copy_sites.json` (summary).
"""

import collections
import json
import os
import re
import struct

from common import EVIDENCE_ROOT, WORK_ROOT
from paths import extracted_root

YSBIN = extracted_root(WORK_ROOT) / "ysbin"
COMMAND_ROOT = EVIDENCE_ROOT.parent / "commands"
KEY = bytes.fromhex("781b7330")
MAX_SUB_DEPTH = 3
LAYER_COMMANDS = {1: "CG", 2: "CGACT", 3: "CGEND"}
FRAME_COMMANDS = {10: "DIALOG", 35: "INPUT", 56: "MOVIE", 81: "TEXT", 87: "WAIT"}

PATHS = (COMMAND_ROOT / "YST-LIST-GAME.txt").read_text().splitlines()
CMD = {}
KW = {}
for line in (COMMAND_ROOT / "YSC-GAME-0474.txt").open():
    m = re.match(r"\s*(\d+) (\S+)\s+\(\s*(\d+)\)\s*(.*)", line)
    if m:
        CMD[int(m.group(1))] = m.group(2)
        KW[int(m.group(1))] = {int(x.group(1)): x.group(2) for x in re.finditer(r"(\d+):([^ ]+)", m.group(4))}


def xor(b):
    return bytes(x ^ KEY[i & 3] for i, x in enumerate(b))


def load_script(path):
    d = open(path, "rb").read()
    if d[:4] != b"YSTB":
        return None
    ver, count, s1, s2, s3, s4 = struct.unpack_from("<6I", d, 4)
    a1 = 0x20 + s1
    a2 = a1 + s2
    a3 = a2 + s3
    end = a3 + s4
    if not (400 <= ver < 500) or end > len(d) or count * 4 > s1:
        return None
    return count, xor(d[0x20:a1]), xor(d[a1:a2]), xor(d[a2:a3]), xor(d[a3:end])


def packets(b):
    out, i = [], 0
    while i < len(b):
        tag = b[i]
        n = struct.unpack_from("<H", b, i + 1)[0]
        out.append((tag, b[i + 3 : i + 3 + n]))
        i += 3 + n
    return out


def value(b):
    try:
        ps = packets(b)
    except Exception:
        return ("expr", "")
    if len(ps) != 1:
        return ("expr", "")
    tag, d = ps[0]
    try:
        if tag in (0x42, 0x49, 0x4C, 0x57) and d:
            return ("const", int.from_bytes(d, "little", signed=True))
        if tag == 0x4D:
            return ("str", d.decode("cp932", "backslashreplace").strip('"'))
        if tag in (0x48, 0x56, 0x76) and len(d) >= 3:
            return ("ref", f"var{struct.unpack_from('<H', d, 1)[0]}")
    except Exception:
        pass
    return ("expr", d.hex()[:16])


def decode(path):
    r = load_script(path)
    if not r:
        return []
    n, inst, aidx, adata, lines = r
    out, at = [], 0
    for pc in range(n):
        cmd, argc = inst[pc * 4], inst[pc * 4 + 1]
        recs = []
        for _ in range(argc):
            if at + 12 > len(aidx):
                break
            kind, _b1, _s, alen, aoff = struct.unpack_from("<BBHII", aidx, at)
            at += 12
            recs.append((kind, value(adata[aoff : aoff + alen])))
        line = struct.unpack_from("<I", lines, pc * 4)[0] if pc * 4 + 4 <= len(lines) else -1
        out.append((pc, line, cmd, recs))
    return out


def load_labels():
    ysl = open(YSBIN / "ysl.ybn", "rb").read()
    count = struct.unpack_from("<I", ysl, 8)[0]
    at = 0x0C + 0x400
    by_name = collections.defaultdict(list)
    by_script = collections.defaultdict(list)
    names = collections.defaultdict(list)
    for _ in range(count):
        n = ysl[at]
        at += 1
        name = ysl[at : at + n].decode("cp932", "backslashreplace")
        at += n
        _fa, pc = struct.unpack_from("<II", ysl, at)
        script_no = struct.unpack_from("<H", ysl, at + 8)[0]
        at += 12
        by_name[name].append((script_no, pc))
        by_script[script_no].append(pc)
        names[(script_no, pc)].append(name)
    return by_name, by_script, names


def text(cmd, recs):
    return CMD.get(cmd, f"cmd{cmd}") + " " + " ".join(f"{KW.get(cmd, {}).get(k, k)}={v[1]}" for k, v in recs)


def arg(recs, cmd, name):
    want = next((k for k, n in KW.get(cmd, {}).items() if n == name), None)
    return next((v for k, v in recs if k == want), None)


class Survey:
    def __init__(self):
        self.scripts = {}
        self.by_name, self.by_script, self.label_names = load_labels()

    def script(self, no):
        if no not in self.scripts:
            path = YSBIN / f"yst{no:05}.ybn"
            self.scripts[no] = decode(path) if path.exists() else []
        return self.scripts[no]

    def label_body(self, name):
        hits = self.by_name.get(name)
        if not hits:
            return None
        script_no, pc = hits[0]
        cmds = self.script(script_no)
        end = min([p for p in self.by_script[script_no] if p > pc], default=len(cmds))
        return script_no, cmds, pc, end

    def subroutine(self, name, depth, seen):
        body = self.label_body(name)
        if body is None:
            return {"label": name, "found": False, "layers": [], "frames": [], "subs": []}
        script_no, cmds, pc, end = body
        layers, frames, subs = [], [], []
        for p, _l, cmd, recs in cmds[pc:end]:
            if cmd in LAYER_COMMANDS:
                layers.append(f"{p}:{text(cmd, recs)[:60]}")
            if cmd in FRAME_COMMANDS:
                frames.append(f"{p}:{text(cmd, recs)[:60]}")
            if cmd == 29:
                target = arg(recs, 29, "#")
                if target and target[0] == "str":
                    subs.append(target[1])
        nested = []
        if depth < MAX_SUB_DEPTH:
            for sub in sorted(set(subs)):
                if sub not in seen:
                    nested.append(self.subroutine(sub, depth + 1, seen | {sub}))
        return {
            "label": name,
            "found": True,
            "script": script_no,
            "pc": pc,
            "layers": layers,
            "frames": frames,
            "subs": nested,
        }

    def flatten_layers(self, info):
        out = list(info["layers"])
        for sub in info["subs"]:
            out.extend(self.flatten_layers(sub))
        return out

    def flatten_frames(self, info):
        out = list(info["frames"])
        for sub in info["subs"]:
            out.extend(self.flatten_frames(sub))
        return out


def main():
    survey = Survey()
    rows = []
    for name in sorted(os.listdir(YSBIN)):
        m = re.fullmatch(r"yst(\d+)\.ybn", name)
        if not m:
            continue
        script_no = int(m.group(1))
        cmds = survey.script(script_no)
        for idx, (pc, line, cmd, recs) in enumerate(cmds):
            if cmd != 2:
                continue
            ident = arg(recs, 2, "ID")
            if not ident or ident[0] != "str" or ident[1].strip("/") != ":/W0":
                continue
            if not any(KW[2].get(k) == "COPY2" for k, _ in recs):
                continue
            target = arg(recs, 2, "ID2")
            target_name = target[1] if target and target[0] == "str" else None
            start = 0
            for j in range(idx - 1, -1, -1):
                if cmds[j][2] in FRAME_COMMANDS:
                    start = j + 1
                    break
            label_pc = max((p for p in survey.by_script.get(script_no, []) if p < pc), default=0)
            start = max(start, label_pc)
            tick_start = (
                f"label {'/'.join(survey.label_names.get((script_no, label_pc), []))}@{label_pc}"
                if label_pc >= start and label_pc > 0
                else None
            )
            window = cmds[start:idx]
            if tick_start is None:
                tick_start = f"{cmds[start - 1][0]}:{text(cmds[start - 1][2], cmds[start - 1][3])[:40]}" if start > 0 else "script_start"
            mutations, frames, missing = [], [], []
            for p, _l, c, rs in window:
                if c in LAYER_COMMANDS:
                    layer_id = arg(rs, c, "ID")
                    if layer_id and layer_id[0] == "str" and layer_id[1] == target_name:
                        continue
                    mutations.append(f"{p}:{text(c, rs)[:60]}")
                if c == 29:
                    label = arg(rs, 29, "#")
                    if label and label[0] == "str":
                        info = survey.subroutine(label[1], 0, {label[1]})
                        if not info["found"]:
                            missing.append(label[1])
                            continue
                        for entry in survey.flatten_layers(info):
                            mutations.append(f"{p}:GOSUB {label[1]} -> {entry}")
                        frames.extend(f"{p}:GOSUB {label[1]} -> {f}" for f in survey.flatten_frames(info))
            path = PATHS[script_no] if script_no < len(PATHS) else f"yst{script_no:05}.ybn"
            rows.append(
                {
                    "script": path,
                    "pc": pc,
                    "line": line,
                    "target": target_name or "",
                    "tick_start": tick_start,
                    "mutations": mutations,
                    "frames_in_subs": frames,
                    "unresolved_labels": missing,
                }
            )
    rows.sort(key=lambda r: (r["script"], r["pc"]))
    EVIDENCE_ROOT.mkdir(parents=True, exist_ok=True)
    with open(EVIDENCE_ROOT / "w0_copy_sites.tsv", "w", encoding="utf-8") as f:
        f.write("script\tpc\tline\ttarget\ttick_start\tsame_tick_mutations\tframe_advancing_in_subs\tunresolved_labels\n")
        for r in rows:
            f.write(
                "\t".join(
                    [
                        r["script"],
                        str(r["pc"]),
                        str(r["line"]),
                        r["target"],
                        r["tick_start"],
                        " | ".join(r["mutations"]),
                        " | ".join(r["frames_in_subs"]),
                        " | ".join(r["unresolved_labels"]),
                    ]
                )
                + "\n"
            )
    summary = {
        "sites": len(rows),
        "same_tick_mutation_sites": sum(1 for r in rows if r["mutations"]),
        "sites_with_frame_advance_in_subs": sum(1 for r in rows if r["frames_in_subs"]),
        "sites_with_unresolved_labels": sum(1 for r in rows if r["unresolved_labels"]),
        "rows": rows,
    }
    with open(EVIDENCE_ROOT / "w0_copy_sites.json", "w", encoding="utf-8") as f:
        json.dump(summary, f, ensure_ascii=False, indent=1)
    print(
        f"sites={summary['sites']} same_tick_mutation_sites={summary['same_tick_mutation_sites']} "
        f"frame_advance_in_subs={summary['sites_with_frame_advance_in_subs']} "
        f"unresolved={summary['sites_with_unresolved_labels']}"
    )


if __name__ == "__main__":
    main()
