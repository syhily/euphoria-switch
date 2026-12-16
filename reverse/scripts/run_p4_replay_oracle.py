#!/usr/bin/env python3
"""Phase IV: replay a recorded `EUPHORIA_COMMAND_TRACE` stream (RE-GOAL.md phase IV) through the real
engine code and compare the layer table with the port's per-frame snapshot.

    python reverse/scripts/run_p4_replay_oracle.py --trace /tmp/yure/trace_title.jsonl --scenario title-config [--max-frames N] [--game]

The trace comes from the port: `EUPHORIA_COMMAND_TRACE=<path> [EUPHORIA_COMMAND_TRACE_FRAMES=n]
euphoria-perf <game-root> --scenario <name>` writes every graphics command (`domain_call`, domain
`graphics`) with its evaluated arguments, the frame boundaries, and after every frame the layer
table (`gfx_snapshot`) as `GfxState::trace_snapshot` prints it. The oracle (`uc_oracle.Oracle`)
keeps the real tree — real lookup/creation, insertion, CG / CGACT / CGEND / CGINFO handlers and
the frame-start E/A flush — over the main window's root set, decodes `FILE=` assets from the
corpus PNGs and runs every command with literal argument packets. At each `gfx_snapshot` line the
two layer tables are compared field by field:

    kind, z, alpha, pending alpha, visible, pending visible, blend, x, y, w, h, alpha_aware, mask

`texture` is compared for groups only (`none`): the engine keeps no file name on the image, so an
image's texture is reported as `asset:<name>` by the port and `canvas:WxH` / `black` by the
oracle; the size and the transparency flag are what both sides know. Known differences are
reported as such (the port marks `FILE=''` canvases alpha-aware, the engine's own loader leaves
the flag clear). Output `p4_oracle_<scenario>{_game}.json`: per frame the compared layer count and
a digest of both tables, every divergence with frame / layer / field / both values, the replayed
command counts per command, the engine error codes raised, missing assets and the first frame at
which the two sides diverge.
"""

import argparse
import hashlib
import json
import sys
from collections import Counter

from common import EVIDENCE_ROOT, WORK_ROOT

GAME = "--game" in sys.argv
FIELDS = [
    "kind",
    "z",
    "alpha",
    "pending_alpha",
    "visible",
    "pending_visible",
    "blend",
    "x",
    "y",
    "w",
    "h",
    "texture",
    "alpha_aware",
    "mask",
]


def value(v):
    t = v["t"]
    if t == "int":
        return v["v"]
    if t == "flt":
        return float(v["v"])
    return v["v"]


def digest(table):
    return hashlib.sha256(json.dumps(table, sort_keys=True).encode()).hexdigest()[:16]


def compare(port_rows, mine):
    """(differences, known): both tables keyed by id -> row list in `FIELDS` order."""
    diffs, known = [], []
    theirs = {row[0]: row[1:] for row in port_rows}

    def note(path, field, a, b):
        diffs.append({"layer": path, "field": field, "port": a, "oracle": b})

    for path in sorted(set(theirs) | set(mine)):
        if path not in theirs:
            note(path, "presence", None, "present")
            continue
        if path not in mine:
            note(path, "presence", "present", None)
            continue
        a_row, b_row = theirs[path], mine[path]
        for i, field in enumerate(FIELDS):
            a, b = a_row[i], b_row[i]
            if field == "texture":
                if a == b:
                    continue
                group = a_row[0] == "group" or b_row[0] == "group"
                if group:
                    note(path, field, a, b)
                elif not (
                    (
                        a.startswith("asset:")
                        and (b.startswith("canvas:") or b == "black")
                    )
                    or (a == "black" and (b == "black" or b.startswith("canvas:")))
                    or (a.startswith("offscreen:") and b.startswith("canvas:"))
                    or (a == "snapshot" and b.startswith("canvas:"))
                ):
                    note(path, field, a, b)
                continue
            if field == "mask":
                if (a or None) != (b or None):
                    note(path, field, a, b)
                continue
            if field == "alpha_aware" and a_row[11] == "black":
                if a != b:
                    known.append(
                        {
                            "layer": path,
                            "field": field,
                            "port": a,
                            "oracle": b,
                            "why": "the port marks FILE='' canvases alpha-aware; the engine's loader leaves the flag clear",
                        }
                    )
                continue
            if isinstance(a, (int, float)) and isinstance(b, (int, float)):
                if float(a) != float(b):
                    note(path, field, a, b)
            elif a != b:
                note(path, field, a, b)
    return diffs, known


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--trace", required=True)
    ap.add_argument("--scenario", required=True)
    ap.add_argument("--max-frames", type=int, default=0)
    ap.add_argument("--stop-on-divergence", action="store_true")
    ap.add_argument(
        "--evidence",
        action="store_true",
        help="write into reverse/evidence (default: the work directory, a development run)",
    )
    args = ap.parse_args()
    from uc_oracle import Oracle

    o = Oracle()
    out = {
        "scenario": args.scenario,
        "trace": args.trace,
        "frames": [],
        "divergences": [],
        "known": [],
        "commands": Counter(),
        "engine_errors": [],
        "missing_assets": [],
        "unhandled": Counter(),
        "faults": Counter(),
    }
    frame = None
    compared = 0
    stop = False
    with open(args.trace, "r", errors="replace") as f:
        for line in f:
            if stop:
                break
            if (
                '"kind":"gfx_snapshot"' in line[:80]
                or '"kind": "gfx_snapshot"' in line[:80]
            ):
                try:
                    e = json.loads(line)
                except json.JSONDecodeError:
                    out["malformed_snapshot_lines"] = (
                        out.get("malformed_snapshot_lines", 0) + 1
                    )
                    continue
                o.flush()
                mine = o.layers()
                diffs, known = compare(e["layers"], mine)
                out["frames"].append(
                    {
                        "frame": e["frame"],
                        "port_layers": len(e["layers"]),
                        "oracle_layers": len(mine),
                        "port_digest": digest(e["layers"]),
                        "oracle_digest": digest(mine),
                        "differences": len(diffs),
                    }
                )
                compared += 1
                if diffs:
                    out["divergences"].append(
                        {"frame": e["frame"], "items": diffs[:60], "count": len(diffs)}
                    )
                    if args.stop_on_divergence:
                        stop = True
                if known:
                    out["known"].append({"frame": e["frame"], "items": known[:20]})
                if args.max_frames and compared >= args.max_frames:
                    stop = True
                continue
            if '"kind":"frame_start"' in line or '"kind": "frame_start"' in line:
                e = json.loads(line)
                o.flush()
                frame = e["frame"]
                continue
            if (
                '"kind":"domain_call"' not in line
                and '"kind": "domain_call"' not in line
            ):
                continue
            e = json.loads(line)
            if e.get("domain") != "graphics":
                continue
            out["commands"][e["name"]] += 1
            ret, errs = o.run(
                e["name"],
                [
                    (a["slot"], value(a["value"]), a.get("compound", 0))
                    for a in e["args"]
                ],
            )
            if ret == "skipped":
                out["unhandled"][e["name"]] += 1
            elif ret is None:
                out["faults"][e["name"]] += 1
                if len(out["faults"]) < 40 or out["faults"][e["name"]] <= 3:
                    out["engine_errors"].append(
                        {
                            "frame": e.get("frame"),
                            "name": e["name"],
                            "errors": errs,
                            "args": [(a["slot"], a["value"]) for a in e["args"]][:8],
                        }
                    )
            elif errs:
                out["engine_errors"].append(
                    {
                        "frame": e.get("frame"),
                        "name": e["name"],
                        "errors": errs,
                        "script": e.get("script"),
                        "pc": e.get("pc"),
                    }
                )
    out["missing_assets"] = sorted(set(o.missing_assets))[:50]
    out["commands"] = dict(out["commands"])
    out["unhandled"] = dict(out["unhandled"])
    out["faults"] = dict(out["faults"])
    out["frames_compared"] = compared
    out["divergent_frames"] = len(out["divergences"])
    out["first_divergence"] = (
        out["divergences"][0]["frame"] if out["divergences"] else None
    )
    suffix = "_game" if GAME else ""
    root = EVIDENCE_ROOT if args.evidence else WORK_ROOT
    dst = root / f"p4_oracle_{args.scenario}{suffix}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=1)
    print(
        json.dumps(
            {
                k: v
                for k, v in out.items()
                if k not in ("frames", "divergences", "known", "engine_errors")
            },
            indent=1,
        )
    )
    print(
        f"frames compared {compared}, divergent {out['divergent_frames']}, first {out['first_divergence']} -> {dst}"
    )


if __name__ == "__main__":
    main()
