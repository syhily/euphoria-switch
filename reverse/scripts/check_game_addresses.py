#!/usr/bin/env python3
"""Cross-check the hand-noted game-build harness addresses against the generated maps.

`uc_cgact_game.G` lists every code and data address the game harness relies on. Each entry must
be reachable from the generator maps (`sdk_game_map.json` from masked byte matching,
`sdk_game_map_normalized.json` from normalized-shape matching): a code address is the mapped
twin of the SDK function the twin harness calls, a data address appears as the game side of an
absolute-operand pair of some mapped function. Addresses the generators do not cover are listed
as `unpaired` so the matcher gets extended instead of the note being trusted.

Output: reverse/evidence/sdk_game_address_check.json
"""
import json
import sys

from common import EVIDENCE_ROOT
from uc_cgact_game import G

# SDK code addresses the SDK harnesses call, by G key (uc_kernels / uc_cgact / uc_cg / uc_compositor).
CODE = {
    "zerofill": 0x403184, "memset": 0x401A88, "fill32": 0x4019A0, "memcpy": 0x401780,
    "malloc": 0x45F17C, "free": 0x45F3DF,
    "init": 0x403254, "engine_init": 0x453650, "startup_loop": 0x458CD5, "dirty": 0x408320,
    "loader": 0x42306C, "cgact": 0x426FD4, "lookup": 0x422B61, "flush": 0x426C74,
    "rectpaint": 0x42BA64, "size": 0x430838, "resize": 0x437019, "merge": 0x435AC4,
    "merge2": 0x43605C, "transition": 0x436228, "rotation": 0x434A64,
    "eval_int": 0x41D890, "eval_int2": 0x41D8C0, "eval_flt": 0x41D940,
    "dispatcher": 0x429F19, "pathnorm": 0x40CCBC, "release": 0x4374F8, "decoder": 0x41FF31,
}
KERNELS = {  # pointer-reached kernels by SDK address
    "merge_kernels": (0x4025E4, 0x402514, 0x402444, 0x402340),
}
# SDK counterparts as the generators paired them (labels in G are the harness's own names).
DATA = {
    "ctx": 0x7E04C4, "pc": 0x7E04D8, "cmd_names": 0x7E04E0, "kw_names": 0x7E04E8,
    "kw_types": 0x7E04EC, "kw_strs": None, "rec_types": 0x7E04B4, "rec_strs": 0x7E04A4,
    "dispatch": 0x7E0630, "streval": 0x7E066C, "evaltags": 0x798E60,
    "arg_types": 0x660CA0, "arg_int": 0x660280, "arg_str": 0x660B00, "result_i64": None,
    "lvalue_a": 0x6605A0, "lvalue_b": 0x660740, "job": 0x791464,
    "crt_fns": (0x5B3480, 0x5B3484, 0x5B3488, 0x5B348C), "merge_fns": (0x5B34D0, 0x5B34D4, 0x5B34D8, 0x5B34DC),
    "gate": 0x5966F4, "sw1": 0x59604C, "sw2": 0x596050, "cpu_sse": 0x5B34EC, "pavgb": 0x5B34CC,
    "misc_zero": (0x5967B8, 0x7E0A64), "ev_go": 0x792E60, "ev_ready": 0x792F60, "ev_done": 0x793060,
    "iat_setevent": 0x56D23C, "iat_wait": 0x56D238,
}


def load(name):
    return json.loads((EVIDENCE_ROOT / name).read_text())


def main():
    byte_map, norm_map = load("sdk_game_map.json"), load("sdk_game_map_normalized.json")
    code = {}
    for key, sdk in CODE.items():
        got = G.get(key)
        rec = byte_map.get(f"{sdk:#x}") or {}
        game, src, ok = rec.get("game"), "bytes", False
        if game:
            ok = got is not None and int(game, 16) == got
        else:
            rec = norm_map.get(f"{sdk:#x}") or {}
            game, src = rec.get("game"), "shape"
            if game:
                ok = got is not None and int(game, 16) == got
            elif got and f"{got:#x}" in (rec.get("prefix_matches") or []):
                # Several game functions share the SDK prologue; the harness address is one of
                # the generator's candidates (the others are listed so the tie can be broken).
                src, ok = "shape-candidate", True
        code[key] = {"sdk": f"{sdk:#x}", "generated": game, "harness": f"{got:#x}" if got else None,
                     "source": src, "ok": ok, "candidates": rec.get("prefix_matches")}
    kernels = {}
    for key, sdks in KERNELS.items():
        kernels[key] = []
        for sdk, got in zip(sdks, G[key]):
            rec = byte_map.get(f"{sdk:#x}") or {}
            game = rec.get("game")
            kernels[key].append({"sdk": f"{sdk:#x}", "generated": game, "harness": f"{got:#x}", "ok": game is not None and int(game, 16) == got})
    # Global absolute-operand pairing over every mapped function (SDK address -> game addresses).
    pairs = {}
    for m in (byte_map, norm_map):
        for rec in m.values():
            for s, g in (rec.get("operands") or {}).items():
                pairs.setdefault(s, set()).add(g)
    reverse = {}
    for s, gs in pairs.items():
        for g in gs:
            reverse.setdefault(g, set()).add(s)
    # Every data address the game harness writes must be the game side of some absolute operand
    # of a mapped SDK function; the SDK candidates are recorded so a label can be checked.
    data = {}
    for key, got in G.items():
        if key in CODE or key in KERNELS or key in ("errors",):
            continue
        gots = got if isinstance(got, tuple) else (got,)
        data[key] = []
        for got in gots:
            if not isinstance(got, int) or got < 0x400000 or got >= 0x800000:
                continue
            candidates = reverse.get(f"{got:#x}", set())
            expected = DATA.get(key)
            expected = expected if isinstance(expected, tuple) else ((expected,) if expected else ())
            data[key].append({"harness": f"{got:#x}", "sdk_candidates": sorted(candidates),
                              "labelled_sdk": [f"{e:#x}" for e in expected if e],
                              "ok": bool(candidates) and (not expected or any(f"{e:#x}" in candidates for e in expected))})
    workers = {}
    for job, got in __import__("uc_cgact_game").WORKERS.items():
        sdk = {0x0B: 0x41D5EC, 0x15: 0x41D2F8, 0x29: 0x41CFFC, 0x65: 0x41CF04, 0x66: 0x41CDC4, 0x67: 0x41CCCC, 0x68: 0x41CB9C}[job]
        rec = norm_map.get(f"{sdk:#x}") or byte_map.get(f"{sdk:#x}") or {}
        game = rec.get("game")
        workers[f"{job:#x}"] = {"sdk": f"{sdk:#x}", "generated": game, "harness": f"{got:#x}", "ok": game is not None and int(game, 16) == got}
    summary = {
        "code": sum(1 for v in code.values() if v["ok"]), "code_total": len(code),
        "kernels": sum(1 for v in kernels.values() for e in v if e["ok"]), "kernels_total": sum(len(v) for v in kernels.values()),
        "workers": sum(1 for v in workers.values() if v["ok"]), "workers_total": len(workers),
        "data": sum(1 for v in data.values() for e in v if e["ok"]), "data_total": sum(len(v) for v in data.values()),
    }
    out = {"summary": summary, "code": code, "kernels": kernels, "workers": workers, "data": data}
    (EVIDENCE_ROOT / "sdk_game_address_check.json").write_text(json.dumps(out, indent=1, sort_keys=True) + "\n")
    print(json.dumps(summary))
    bad = [k for k, v in code.items() if not v["ok"]] + [f"worker {k}" for k, v in workers.items() if not v["ok"]] + [k for k, v in data.items() for e in v if not e["ok"]]
    print("unpaired:", bad)
    return 0 if not bad else 1


if __name__ == "__main__":
    sys.exit(main())
