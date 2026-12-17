#!/usr/bin/env python3
"""Phase IV: replay a recorded `EUPHORIA_COMMAND_TRACE` stream (RE-GOAL.md phase IV) through the real
engine code and compare the layer table with the port's per-frame snapshot.

    python reverse/scripts/run_p4_replay_oracle.py --trace /tmp/yure/trace_title.jsonl --scenario title-config [--max-frames N] [--game]

The trace comes from the port: `EUPHORIA_COMMAND_TRACE=<path> [EUPHORIA_COMMAND_TRACE_FRAMES=n]
euphoria-perf <game-root> --scenario <name>` writes every graphics command (`domain_call`, domain
`graphics`) with its evaluated arguments, the frame boundaries, and after every frame the layer
table (`gfx_snapshot`) as `GfxState::trace_snapshot` prints it. The oracle (`uc_oracle.Oracle`)
keeps the real tree — real lookup/creation, insertion, CG / CGACT / CGEND / CGINFO handlers and
the frame-start E/A flush — over the root layer tree with its window roots, decodes `FILE=` assets
from the corpus PNGs and runs every command with literal argument packets. At each `gfx_snapshot` line the
two layer tables are compared field by field:

    kind, z, alpha, pending alpha, visible, pending visible, blend, x, y, w, h, alpha_aware, mask

`texture` is compared for groups only (`none`): the engine keeps no file name on the image, so an
image's texture is reported as `asset:<name>` by the port and `canvas:WxH` / `black` by the
oracle; the size and the transparency flag are what both sides know. With
`EUPHORIA_COMMAND_TRACE_ROWS=1` the trace also carries a `gfx_rows` line after every layer
command (`GfxState::trace_command_rows`: the port's rows for the layers the command named) and
the oracle compares its own rows for those layers right after replaying the command, so a
divergence that a later command of the same frame would undo is still seen (`row_divergences`). Output
`p4_oracle_<scenario>{_game}.json`: per frame the compared layer count and
a digest of both tables, every divergence with frame / layer / field / both values, the replayed
command counts per command, the engine error codes raised, missing assets, skipped TEXT commands
(GDI is outside the pure-Unicorn oracle), and the first frame at which the two sides diverge.
"""

import argparse
import hashlib
import json
import struct
import sys
from collections import Counter

from common import EVIDENCE_ROOT, WORK_ROOT

GAME = "--game" in sys.argv
CGINFO_SLOTS = {}


def _load_cginfo_slots():
    import run_p3_decoder_table as dec
    from common import WORK_ROOT

    _, commands = dec.parse_ysc(WORK_ROOT / "gamefull" / "ysbin" / "ysc.ybn")
    for name, args in commands:
        if name == "CGINFO":
            for i, (arg_name, _, _) in enumerate(args):
                CGINFO_SLOTS[i] = arg_name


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
                    or (a == "snapshot" and (b == "black" or b.startswith("canvas:")))
                ):
                    note(path, field, a, b)
                continue
            if field == "mask":
                if (a or None) != (b or None):
                    note(path, field, a, b)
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
    ap.add_argument("--game", action="store_true")
    ap.add_argument("--stop-on-divergence", action="store_true")
    ap.add_argument(
        "--evidence",
        action="store_true",
        help="write into reverse/evidence (default: the work directory, a development run)",
    )
    args = ap.parse_args()
    from uc_oracle import Oracle

    _load_cginfo_slots()
    o = Oracle()
    out = {
        "scenario": args.scenario,
        "trace": args.trace,
        "frames": [],
        "divergences": [],
        "row_lines": 0,
        "row_divergences": [],
        "queries": Counter(),
        "query_kinds": Counter(),
        "query_divergences": [],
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
            if '"kind":"query_result"' in line[:80] or '"kind": "query_result"' in line[:80]:
                # `TraceHost::query`: the port's CGINFO/FONT/FONTINFO result. CGINFO runs
                # through the real handler and its LET write is compared with the port's value;
                # FONT and FONTINFO are counted only (the oracle hosts no font slots).
                e = json.loads(line)
                out["queries"][e["name"]] += 1
                if e["name"] == "CGINFO":
                    ret, errs = o.run(
                        "CGINFO",
                        [
                            (a["slot"], value(a["value"]), a.get("compound", 0))
                            for a in e["args"]
                        ],
                    )
                    port = e.get("result")
                    oracle = o.query_values[0] if o.query_values else None
                    if port is not None and oracle is not None:
                        if port["t"] == "flt":
                            oracle = struct.unpack("<d", struct.pack("<q", oracle))[0]
                        same = oracle == port["v"] or (
                            isinstance(oracle, float)
                            and isinstance(port["v"], float)
                            and abs(oracle - port["v"]) <= 1e-9 * max(1.0, abs(port["v"]))
                        )
                    else:
                        same = (port is None) == (oracle is None) and (
                            port is not None or (errs or ret is None)
                        ) == ("error" in e)
                    if not same:
                        # Only `value` is a CGINFO divergence of the port: a string result
                        # (MFILE) is not captured by the integer store hook, COLOR reads pixels
                        # the oracle does not host for every layer, ONMOUSE* reads the pointer
                        # the oracle does not replay, a fault is the harness, and a port error is
                        # the trace run's unknown asset size (`gfx.info.asset_size`).
                        keywords = [CGINFO_SLOTS.get(a["slot"], str(a["slot"])) for a in e["args"]]
                        if port is None and "error" not in e:
                            kind = "string-result"
                        elif port is not None and port.get("t") == "str":
                            kind = "string-result"
                        elif errs or ret is None or oracle is None:
                            kind = "oracle-fault"
                        elif "error" in e:
                            kind = "port-error"
                        elif "COLOR" in keywords:
                            kind = "pixel"
                        elif any(k.startswith("ONMOUSE") for k in keywords):
                            kind = "pointer"
                        else:
                            kind = "value"
                        out["query_kinds"][kind] += 1
                        if kind == "value" or out["query_kinds"][kind] <= 100:
                            out["query_divergences"].append(
                                {
                                    "frame": e["frame"],
                                    "kind": kind,
                                    "args": [(a["slot"], a["value"]) for a in e["args"]][:6],
                                    "port": port if port is not None else e.get("error"),
                                    "oracle": oracle,
                                    "errors": errs,
                                }
                            )
                        if args.stop_on_divergence and kind == "value":
                            stop = True
                continue
            if '"kind":"gfx_rows"' in line[:80] or '"kind": "gfx_rows"' in line[:80]:
                # `GfxState::trace_command_rows`: the port's rows for the layers the command
                # named, compared with the oracle's rows right after the replayed command (a
                # numbered batch compares every row against the state after the whole batch;
                # each item names its own layer).
                e = json.loads(line)
                out["row_lines"] += 1
                for row in e["rows"] or []:
                    if row is None:
                        continue
                    mine = o.layer_row(row[0])
                    if mine is None:
                        out["row_divergences"].append(
                            {
                                "frame": e["frame"],
                                "name": e["name"],
                                "items": [{"layer": row[0], "field": "presence", "port": "present", "oracle": None}],
                            }
                        )
                        continue
                    diffs, _ = compare([row], {row[0]: mine})
                    if diffs:
                        out["row_divergences"].append(
                            {"frame": e["frame"], "name": e["name"], "items": diffs[:20]}
                        )
                        if args.stop_on_divergence:
                            stop = True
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
            if e["name"] in o.QUERY_COMMANDS:
                continue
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
    out["skipped_text_commands"] = o.skipped_text
    out["commands"] = dict(out["commands"])
    out["unhandled"] = dict(out["unhandled"])
    out["faults"] = dict(out["faults"])
    out["frames_compared"] = compared
    out["divergent_frames"] = len(out["divergences"])
    out["row_divergent_commands"] = len(out["row_divergences"])
    out["first_row_divergence"] = out["row_divergences"][0]["frame"] if out["row_divergences"] else None
    out["row_divergences"] = out["row_divergences"][:2000]
    out["query_divergent_commands"] = sum(out["query_kinds"].values())
    out["query_value_divergences"] = out["query_kinds"]["value"]
    out["query_kinds"] = dict(out["query_kinds"])
    out["first_query_divergence"] = next(
        (x["frame"] for x in out["query_divergences"] if x["kind"] == "value"), None
    )
    out["query_divergences"] = out["query_divergences"][:4000]
    out["queries"] = dict(out["queries"])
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
        f"frames compared {compared}, divergent {out['divergent_frames']}, first {out['first_divergence']}; "
        f"row lines {out['row_lines']}, row-divergent commands {out['row_divergent_commands']}, first {out['first_row_divergence']}; "
        f"queries {out['queries']}, query kinds {out['query_kinds']}, first value divergence {out['first_query_divergence']} -> {dst}"
    )


if __name__ == "__main__":
    main()
