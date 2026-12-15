#!/usr/bin/env python3
"""Game-build addresses and struct displacements straight from the generated maps.

Every `--game` suite resolves the SDK addresses and displacements it uses through
these helpers instead of hand notes: a function's game twin comes from
`sdk_game_map.json` (masked byte matching) or `sdk_game_map_normalized.json`
(normalized shape), and a displacement is the game side of the operand pair of the
mapped function that uses it (global union over every mapped function as the
fallback). A missing or ambiguous pair raises, so the matcher gets extended rather
than a constant being trusted.
"""
import json

from common import EVIDENCE_ROOT

_CACHE = {}


def maps():
    if "maps" not in _CACHE:
        byte_map = json.loads((EVIDENCE_ROOT / "sdk_game_map.json").read_text())
        norm_map = json.loads((EVIDENCE_ROOT / "sdk_game_map_normalized.json").read_text())
        union = {}
        for m in (byte_map, norm_map):
            for rec in m.values():
                for s, g in (rec.get("operands") or {}).items():
                    union.setdefault(s, set()).add(g)
        _CACHE["maps"] = (byte_map, norm_map, union)
    return _CACHE["maps"]


def record(sdk_va):
    """The map record that pairs `sdk_va` (byte match preferred over shape match)."""
    byte_map, norm_map, _ = maps()
    key = f"{sdk_va:#x}"
    rec = byte_map.get(key) or {}
    if rec.get("game"):
        return rec
    rec = norm_map.get(key) or {}
    if rec.get("game"):
        return rec
    raise KeyError(f"{key} is not paired by either generator")


def game_function(sdk_va):
    return int(record(sdk_va)["game"], 16)


def displacement(sdk_va, disp, source=None):
    """Game displacement paired with `disp`, as used by `source` (default: `sdk_va`'s function)."""
    _, _, union = maps()
    key = f"{disp:#x}"
    for rec in (record(source if source is not None else sdk_va),):
        paired = (rec.get("operands") or {}).get(key)
        if paired is not None:
            return int(paired, 16)
    candidates = union.get(key, set())
    if len(candidates) == 1:
        return int(next(iter(candidates)), 16)
    raise KeyError(f"displacement {key} of {sdk_va:#x} is {'unpaired' if not candidates else 'ambiguous: ' + str(sorted(candidates))}")


def displacements(sdk_va, disps, source=None):
    return {d: displacement(sdk_va, d, source) for d in disps}


def paired(sdk_va, sdk_disp, game_disp, source=None):
    """Whether `sdk_disp -> game_disp` is an operand pair of `source` (default: `sdk_va`'s function)
    or of any mapped function. For fields whose numeric displacement is shared by several structs
    (a displacement alone is ambiguous) this confirms a stated rule instead of deriving it."""
    key = f"{sdk_disp:#x}"
    rec = record(source if source is not None else sdk_va)
    if (rec.get("operands") or {}).get(key) == f"{game_disp:#x}":
        return True
    _, _, union = maps()
    return f"{game_disp:#x}" in union.get(key, set())
