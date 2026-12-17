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
from pathlib import Path

from common import EVIDENCE_ROOT, WORK_ROOT

GAME = "--game" in sys.argv
CGINFO_SLOTS = {}
WINDOWINFO_SLOTS = {}
FONTINFO_SLOTS = {}


def _load_cginfo_slots():
    import run_p3_decoder_table as dec
    from common import WORK_ROOT

    _, commands = dec.parse_ysc(WORK_ROOT / "gamefull" / "ysbin" / "ysc.ybn")
    for name, args in commands:
        if name == "CGINFO":
            for i, (arg_name, _, _) in enumerate(args):
                CGINFO_SLOTS[i] = arg_name
        if name == "WINDOWINFO":
            for i, (arg_name, _, _) in enumerate(args):
                WINDOWINFO_SLOTS[i] = arg_name
        if name == "FONTINFO":
            for i, (arg_name, _, _) in enumerate(args):
                FONTINFO_SLOTS[i] = arg_name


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


def oracle_args(args, cginfo_sdk=False):
    """Rebuild engine argument records from trace `ArgValue`s: the port stores a
    compound subtract (op 2) as an already-negated value, so negate it back to the
    raw right-hand side the engine's record operator byte expects. On the SDK build
    the CGINFO handler indexes LET/SET/SET2 one slot lower than the 2014 table the
    trace slots come from (21/22/23 -> 20/21/22)."""
    converted = []
    for a in args:
        v = value(a["value"])
        compound = a.get("compound", 0)
        if compound == 2 and isinstance(v, (int, float)):
            v = -v
        slot = a["slot"]
        if cginfo_sdk and slot in (21, 22, 23):
            slot -= 1
        converted.append((slot, v, compound))
    return converted


def json_value(value):
    if isinstance(value, bytes):
        return value.decode("latin-1")
    return value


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
    ap.add_argument("--frame-digests", default=None)
    ap.add_argument("--skip-rows", action="store_true")
    ap.add_argument("--frame-raw-dir", default=None)
    ap.add_argument("--dump-oracle-pixels", default=None)
    ap.add_argument(
        "--evidence",
        action="store_true",
        help="write into reverse/evidence (default: the work directory, a development run)",
    )
    args = ap.parse_args()
    from uc_oracle import Oracle

    _load_cginfo_slots()
    o = Oracle()
    digests = {}
    if args.frame_digests:
        with open(args.frame_digests, "r") as fh:
            for line in fh:
                line = line.strip()
                if not line:
                    continue
                item = json.loads(line)
                digests[int(item["frame"])] = item
    text_frames = set()
    first_text_frame = None
    pixel_frames = 0
    pixel_divergences = 0
    pixel_not_comparable = Counter()
    pixel_diffs = []
    pixel_divergence_frames = []
    out = {
        "scenario": args.scenario,
        "trace": args.trace,
        "frames": [],
        "divergences": [],
        "row_lines": 0,
        "row_divergences": [],
        "queries": Counter(),
        "query_compared": Counter(),
        "query_not_compared": Counter(),
        "query_kinds": Counter(),
        "query_divergences": [],
        "known": [],
        "commands": Counter(),
        "engine_errors": [],
        "missing_assets": [],
        "unhandled": Counter(),
        "faults": Counter(),
        "state_lines": 0,
        "state_divergences": [],
        "state_divergent_commands": 0,
        "text_lines": 0,
        "text_divergences": [],
        "buffer_lines": 0,
        "buffer_divergences": [],
        "pixel_frames": 0,
        "pixel_divergences": 0,
        "pixel_not_comparable": {},
        "pixel_diffs": [],
        "pixel_divergence_frames": [],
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
                if digests and int(e["frame"]) in digests:
                    frame_no = int(e["frame"])
                    if frame_no in text_frames or (
                        first_text_frame is not None and frame_no >= first_text_frame
                    ):
                        pixel_not_comparable["gdi-text"] += 1
                    else:
                        w, h, raw = o.compose_surface()
                        digest_hex = hashlib.sha256(raw).hexdigest()
                        rgb = bytearray(len(raw) // 4 * 3)
                        rgb[0::3] = raw[0::4]
                        rgb[1::3] = raw[1::4]
                        rgb[2::3] = raw[2::4]
                        rgb_digest_hex = hashlib.sha256(rgb).hexdigest()
                        pixel_frames += 1
                        expect = digests[frame_no]
                        expected_rgb = expect.get("rgb_digest")
                        matches = (
                            w == expect.get("width")
                            and h == expect.get("height")
                            and (
                                rgb_digest_hex == expected_rgb
                                if expected_rgb is not None
                                else digest_hex == expect.get("digest")
                            )
                        )
                        if not matches:
                            pixel_divergences += 1
                            if len(pixel_divergence_frames) < 2000:
                                pixel_divergence_frames.append(frame_no)
                            if args.dump_oracle_pixels:
                                Path(args.dump_oracle_pixels).mkdir(
                                    parents=True, exist_ok=True
                                )
                                (
                                    Path(args.dump_oracle_pixels)
                                    / f"frame_{frame_no:06d}.rgba"
                                ).write_bytes(raw)
                            if len(pixel_diffs) < 40:
                                item = {
                                    "frame": frame_no,
                                    "port": {
                                        "width": expect.get("width"),
                                        "height": expect.get("height"),
                                        "digest": expect.get("digest"),
                                        "rgb_digest": expected_rgb,
                                    },
                                    "oracle": {
                                        "width": w,
                                        "height": h,
                                        "digest": digest_hex,
                                        "rgb_digest": rgb_digest_hex,
                                    },
                                }
                                raw_path = None
                                if args.frame_raw_dir:
                                    raw_path = (
                                        Path(args.frame_raw_dir)
                                        / f"frame_{frame_no:06d}.rgba"
                                    )
                                if raw_path is not None and raw_path.exists():
                                    port_raw = raw_path.read_bytes()
                                    if len(port_raw) == len(raw) and w > 0 and h > 0:
                                        first = None
                                        diff_pixels = 0
                                        max_abs = 0
                                        for i in range(0, len(raw), 4):
                                            if raw[i : i + 3] != port_raw[i : i + 3]:
                                                diff_pixels += 1
                                                for c in range(3):
                                                    d = abs(
                                                        raw[i + c] - port_raw[i + c]
                                                    )
                                                    if d > max_abs:
                                                        max_abs = d
                                                if first is None:
                                                    idx = i // 4
                                                    first = [idx % w, idx // w]
                                        item["diff_pixels"] = diff_pixels
                                        item["max_abs_diff"] = max_abs
                                        item["first_diff"] = first
                                pixel_diffs.append(item)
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
                '"kind":"query_result"' in line[:80]
                or '"kind": "query_result"' in line[:80]
            ):
                e = json.loads(line)
                out["queries"][e["name"]] += 1
                port_result = e.get("result")
                if e["name"] == "FONTINFO":
                    keywords = [
                        FONTINFO_SLOTS.get(a["slot"], str(a["slot"]))
                        for a in e["args"]
                    ]
                    style = {
                        "COLOR",
                        "COLOR2",
                        "GRADATION",
                        "ROTATION",
                        "DRAWMODE",
                        "SX",
                        "SY",
                        "BOLD",
                        "ANTIALIASING",
                    }
                    if port_result is not None and port_result.get("t") == "int" and any(
                        keyword in style for keyword in keywords
                    ):
                        ret, errs, oracle_value = o.run_query(
                            "FONTINFO",
                            oracle_args(e["args"]),
                        )
                        out["query_compared"]["FONTINFO"] += 1
                        if ret is None or errs:
                            out["query_kinds"]["oracle-fault"] += 1
                            if out["query_kinds"]["oracle-fault"] <= 100:
                                out["query_divergences"].append(
                                    {
                                        "frame": e["frame"],
                                        "kind": "oracle-fault",
                                        "args": [
                                            (a["slot"], a["value"]) for a in e["args"]
                                        ][:6],
                                        "port": port_result,
                                        "oracle": json_value(oracle_value),
                                        "errors": errs,
                                    }
                                )
                        elif "error" in e:
                            out["query_kinds"]["port-error"] += 1
                        elif port_result.get("v") == oracle_value:
                            out["query_matches"] = out.get("query_matches", 0) + 1
                        else:
                            out["query_kinds"]["value"] += 1
                            if out["query_kinds"]["value"] <= 100:
                                out["query_divergences"].append(
                                    {
                                        "frame": e["frame"],
                                        "kind": "value",
                                        "args": [
                                            (a["slot"], a["value"]) for a in e["args"]
                                        ][:6],
                                        "port": port_result,
                                        "oracle": json_value(oracle_value),
                                        "errors": errs,
                                    }
                                )
                            if args.stop_on_divergence:
                                stop = True
                    else:
                        out["query_not_compared"]["font-environment"] += 1
                    continue
                if e["name"] == "WINDOWINFO":
                    want_str = port_result is not None and port_result.get("t") == "str"
                    ret, errs, oracle_value = o.run_query(
                        "WINDOWINFO",
                        oracle_args(e["args"]),
                        want_str=want_str,
                    )
                    out["query_compared"]["WINDOWINFO"] += 1
                    if ret is None or errs:
                        out["query_kinds"]["oracle-fault"] += 1
                        if out["query_kinds"]["oracle-fault"] <= 100:
                            out["query_divergences"].append(
                                {
                                    "frame": e["frame"],
                                    "kind": "oracle-fault",
                                    "args": [
                                        (a["slot"], a["value"]) for a in e["args"]
                                    ][:6],
                                    "port": port_result,
                                    "oracle": json_value(oracle_value),
                                    "errors": errs,
                                }
                            )
                    elif "error" in e:
                        out["query_kinds"]["port-error"] += 1
                    elif port_result is not None and oracle_value == (
                        port_result.get("v", "").encode("latin-1", "replace")
                        if want_str
                        else port_result.get("v")
                    ):
                        out["query_matches"] = out.get("query_matches", 0) + 1
                    else:
                        # WINDOWINFO[ACTIVE] reads the activation message Windows delivers to
                        # the focused window: the real game has it set, the oracle never runs
                        # the message loop (its own host-window vectors answer 1 for a live
                        # window), so the mismatch is the environment, not the port
                        keywords = [
                            WINDOWINFO_SLOTS.get(a["slot"], str(a["slot"]))
                            for a in e["args"]
                        ]
                        kind = "environment" if "ACTIVE" in keywords else "value"
                        out["query_kinds"][kind] += 1
                        if out["query_kinds"][kind] <= 100:
                            out["query_divergences"].append(
                                {
                                    "frame": e["frame"],
                                    "kind": kind,
                                    "args": [
                                        (a["slot"], a["value"]) for a in e["args"]
                                    ][:6],
                                    "port": port_result,
                                    "oracle": json_value(oracle_value),
                                    "errors": errs,
                                }
                            )
                        if args.stop_on_divergence and kind == "value":
                            stop = True
                    continue
                if e["name"] == "CGINFO":
                    if "pointer" in e:
                        o.set_cursor(e["pointer"][0], e["pointer"][1])
                    ret, errs = o.run(
                        "CGINFO",
                        oracle_args(e["args"], not args.game),
                    )
                    port = e.get("result")
                    oracle = o.query_values[0] if o.query_values else None
                    if port is not None and oracle is not None:
                        if port["t"] == "flt":
                            oracle = struct.unpack("<d", struct.pack("<q", oracle))[0]
                        same = oracle == port["v"] or (
                            isinstance(oracle, float)
                            and isinstance(port["v"], float)
                            and abs(oracle - port["v"])
                            <= 1e-9 * max(1.0, abs(port["v"]))
                        )
                    else:
                        same = (port is None) == (oracle is None) and (
                            port is not None or (errs or ret is None)
                        ) == ("error" in e)
                    if not same:
                        keywords = [
                            CGINFO_SLOTS.get(a["slot"], str(a["slot"]))
                            for a in e["args"]
                        ]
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
                                    "args": [
                                        (a["slot"], a["value"]) for a in e["args"]
                                    ][:6],
                                    "port": (
                                        port if port is not None else e.get("error")
                                    ),
                                    "oracle": json_value(oracle),
                                    "errors": errs,
                                }
                            )
                        if args.stop_on_divergence and kind == "value":
                            stop = True
                continue
            if '"kind":"text"' in line[:80] or '"kind": "text"' in line[:80]:
                text_event = json.loads(line)
                tf = text_event.get("frame")
                if isinstance(tf, int) and (
                    first_text_frame is None or tf < first_text_frame
                ):
                    first_text_frame = tf
                continue
            if '"kind":"gfx_state"' in line[:80] or '"kind": "gfx_state"' in line[:80]:
                e = json.loads(line)
                out["state_lines"] += 1
                state = e.get("state") or {}
                diffs, _ = compare(state.get("layers", []), o.layers())
                text_port = state.get("text") or {}
                text_oracle = o.text_state()
                text_diff = [
                    {
                        "field": key,
                        "port": text_port.get(key),
                        "oracle": text_oracle.get(key),
                    }
                    for key in sorted(set(text_port) | set(text_oracle))
                    if text_port.get(key) != text_oracle.get(key)
                ]
                port_buffers = state.get("buffers") or {}
                oracle_buffers = o.buffers()
                buffer_diff = [
                    {
                        "layer": path,
                        "port": port_buffers.get(path),
                        "oracle": oracle_buffers.get(path),
                    }
                    for path in sorted(set(port_buffers) | set(oracle_buffers))
                    if port_buffers.get(path) != oracle_buffers.get(path)
                ]
                if text_diff:
                    out["text_lines"] += 1
                    if len(out["text_divergences"]) < 100:
                        out["text_divergences"].append(
                            {
                                "frame": e.get("frame"),
                                "name": e.get("name"),
                                "items": text_diff[:20],
                            }
                        )
                if buffer_diff:
                    out["buffer_lines"] += 1
                    if len(out["buffer_divergences"]) < 100:
                        out["buffer_divergences"].append(
                            {
                                "frame": e.get("frame"),
                                "name": e.get("name"),
                                "items": buffer_diff[:20],
                            }
                        )
                if diffs or text_diff or buffer_diff:
                    out["state_divergent_commands"] += 1
                    if len(out["state_divergences"]) < 100:
                        out["state_divergences"].append(
                            {
                                "frame": e.get("frame"),
                                "name": e.get("name"),
                                "layers": diffs[:20],
                                "text": text_diff[:20],
                                "buffers": buffer_diff[:20],
                            }
                        )
                    if args.stop_on_divergence:
                        stop = True
                continue
            if '"kind":"gfx_rows"' in line[:80] or '"kind": "gfx_rows"' in line[:80]:
                if args.skip_rows:
                    continue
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
                                "items": [
                                    {
                                        "layer": row[0],
                                        "field": "presence",
                                        "port": "present",
                                        "oracle": None,
                                    }
                                ],
                            }
                        )
                        continue
                    diffs, _ = compare([row], {row[0]: mine})
                    if diffs:
                        out["row_divergences"].append(
                            {
                                "frame": e["frame"],
                                "name": e["name"],
                                "items": diffs[:20],
                            }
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
                oracle_args(e["args"]),
            )
            if o.last_text:
                tf = int(e.get("frame", frame or 0))
                text_frames.add(tf)
                if first_text_frame is None or tf < first_text_frame:
                    first_text_frame = tf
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
    out["gdi_text_commands"] = o.gdi_text_commands
    out["gdi_textout"] = o.gdi_textout
    out["gdi_calls"] = dict(o.gdi_calls)
    out["gdi_init_calls"] = dict(o.gdi_init_calls)
    out["commands"] = dict(out["commands"])
    out["unhandled"] = dict(out["unhandled"])
    out["faults"] = dict(out["faults"])
    out["frames_compared"] = compared
    out["divergent_frames"] = len(out["divergences"])
    out["row_divergent_commands"] = len(out["row_divergences"])
    out["first_row_divergence"] = (
        out["row_divergences"][0]["frame"] if out["row_divergences"] else None
    )
    out["row_divergences"] = out["row_divergences"][:2000]
    out["first_state_divergence"] = (
        out["state_divergences"][0]["frame"] if out["state_divergences"] else None
    )
    out["state_divergences"] = out["state_divergences"][:100]
    out["query_divergent_commands"] = sum(out["query_kinds"].values())
    out["query_value_divergences"] = out["query_kinds"]["value"]
    out["query_kinds"] = dict(out["query_kinds"])
    out["first_query_divergence"] = next(
        (x["frame"] for x in out["query_divergences"] if x["kind"] == "value"), None
    )
    out["query_divergences"] = out["query_divergences"][:4000]
    out["queries"] = dict(out["queries"])
    out["query_compared"] = dict(out["query_compared"])
    out["query_not_compared"] = dict(out["query_not_compared"])
    out["pixel_frames"] = pixel_frames
    out["pixel_divergences"] = pixel_divergences
    out["pixel_not_comparable"] = dict(pixel_not_comparable)
    out["pixel_diffs"] = pixel_diffs
    out["pixel_divergence_frames"] = pixel_divergence_frames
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
