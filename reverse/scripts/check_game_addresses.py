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
    # The command/keyword name and type table pointers as the decoder (`0x41ff31`) reads them.
    "ctx": 0x7E04C4, "pc": 0x7E04D8, "cmd_names": 0x7E04E0, "kw_names": 0x7E04E4,
    "kw_types": 0x7E04E8, "kw_strs": 0x7E04EC, "rec_types": 0x7E04B4, "rec_strs": 0x7E04A4,
    "dispatch": 0x7E0630, "streval": 0x7E066C, "evaltags": 0x798E60,
    "arg_types": 0x660CA0, "arg_int": 0x660280, "arg_str": 0x660B00, "result_i64": None,
    "lvalue_a": 0x6605A0, "lvalue_b": 0x660740, "job": 0x791464,
    "crt_fns": (0x5B3480, 0x5B3484, 0x5B3488, 0x5B348C), "merge_fns": (0x5B34D0, 0x5B34D4, 0x5B34D8, 0x5B34DC),
    "gate": 0x5966F4, "sw1": 0x59604C, "sw2": 0x596050, "cpu_sse": 0x5B34EC, "pavgb": 0x5B34CC,
    "misc_zero": (0x5967B8, 0x7E0A64), "ev_go": 0x792E60, "ev_ready": 0x792F60, "ev_done": 0x793060,
    "iat_setevent": 0x56D23C, "iat_wait": 0x56D238,
}
# `uc_compositor_game` constants: SDK function the generators pair -> (harness name, offset of the
# harness entry from the generated function start; the entry stub's bytes must match both images).
COMPOSITOR_CODE = {
    0x421904: ("COMPOSE", 0), 0x457C44: ("INSERT_Z", 0), 0x429ECC: ("REINSERT_Z", 0),
    0x42041C: ("CG_HANDLER", 0), 0x453650: ("BLEND_INIT", 0), 0x458CD5: ("STARTUP_LOOP", 0),
    0x45F4C8: ("REALLOC", 0), 0x426C74: ("FLUSH_EA", -4),
}
# Worker job block: the SDK literals `uc_compositor.py` reads -> `uc_compositor_game.JOB` key.
COMPOSITOR_JOB = {
    0x791464: "job", 0x7914A0: "w", 0x791484: "h", 0x7914A4: "src_x", 0x7914A8: "src_y",
    0x7914AC: "dst_x", 0x7914B0: "dst_y", 0x7914B8: "parent", 0x7914BC: "child", 0x7914C0: "mask",
}
# Image struct displacements: (SDK, game) as the twin harness writes them.
COMPOSITOR_IMG = {
    "X": (0x60, 0x68), "Y": (0x68, 0x70), "W": (0x70, 0x78), "H": (0x74, 0x7C), "ALPHA": (0x78, 0x80),
    "T": (0x7A, 0x82), "TA": (0x7C, 0x84), "FLAG": (0x7E, 0x86), "MODE": (0x7F, 0x87), "E": (0x81, 0x89),
    "BUF": (0x90, 0x90), "MASK": (0x4C, 0x4C), "FNAME": (0x200, 0x200), "REF": (0x50, 0x50),
}


def load(name):
    return json.loads((EVIDENCE_ROOT / name).read_text())


def main():
    import game_map

    byte_map, norm_map = load("sdk_game_map.json"), load("sdk_game_map_normalized.json")
    # Evaluators the matchers cannot pair (the float evaluator's body changed) are read from the
    # game's own startup code: `{sdk evaluator: game evaluator}`.
    startup_eval = {sdk_fn: game_fn for _, sdk_fn, game_fn in game_map.startup_eval_table().values()}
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
            elif got and startup_eval.get(sdk) == got:
                game, src, ok = f"{got:#x}", "startup-table", True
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
    # The evaluator table bases (never written by the startup themselves) sit one slot below the
    # first startup-written slot in both builds: dispatch 0x7e0630 -> 0x7e45e4, streval 0x7e066c -> 0x7e4620.
    table = game_map.startup_eval_table()
    adjacent = {"dispatch": (0x7E0630, table[0x7E0634][0] - 4), "streval": (0x7E066C, table[0x7E0670][0] - 4)}
    # The decoder's keyword-table reads pair in the lockstep resynchronisation the map record
    # does not carry (its shape diverges earlier): `game_map.function_pairs` with resync.
    decoder_pairs = game_map.function_pairs(0x41FF31, game_map.game_function(0x41FF31), 0x1000)
    decoder = {int(g, 16): f"{k}" for k, gs in decoder_pairs.items() for g in gs}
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
            ok = bool(candidates) and (not expected or any(f"{e:#x}" in candidates for e in expected))
            if not ok and key in adjacent and got == adjacent[key][1]:
                candidates = {f"{adjacent[key][0]:#x}"}  # derived: one slot below the startup-written one
                ok = True
            if not ok and got in decoder:
                candidates = {decoder[got]}  # derived: the decoder's own operand pair
                ok = True
            data[key].append({"harness": f"{got:#x}", "sdk_candidates": sorted(candidates),
                              "labelled_sdk": [f"{e:#x}" for e in expected if e],
                              "ok": ok})
    workers = {}
    for job, got in __import__("uc_cgact_game").WORKERS.items():
        sdk = {0x0B: 0x41D5EC, 0x15: 0x41D2F8, 0x29: 0x41CFFC, 0x65: 0x41CF04, 0x66: 0x41CDC4, 0x67: 0x41CCCC, 0x68: 0x41CB9C}[job]
        rec = norm_map.get(f"{sdk:#x}") or byte_map.get(f"{sdk:#x}") or {}
        game = rec.get("game")
        workers[f"{job:#x}"] = {"sdk": f"{sdk:#x}", "generated": game, "harness": f"{got:#x}", "ok": game is not None and int(game, 16) == got}
    # The compositor twin (uc_compositor_game): its entry points must be the generated twins of the
    # SDK functions (or an entry stub immediately before one, byte-identical in both images), its
    # JOB block and image-struct displacements must be operand pairs of some mapped function.
    import uc_compositor_game as twin
    from common import SDK_EXE
    from map_sdk_to_game import GAME_EXE, Image

    compositor = {}
    images = {}
    for sdk, (key, delta) in COMPOSITOR_CODE.items():
        got = getattr(twin, key)
        rec = byte_map.get(f"{sdk:#x}") or {}
        game = rec.get("game")
        if not game:
            rec = norm_map.get(f"{sdk:#x}") or {}
            game = rec.get("game")
        expected = int(game, 16) + delta if game else None
        stub = None
        if game and delta:
            if "sdk" not in images:
                images["sdk"], images["game"] = Image(SDK_EXE), Image(GAME_EXE)
            stub = images["sdk"].bytes(sdk + delta, -delta) == images["game"].bytes(got, -delta)
        compositor[key] = {"sdk": f"{sdk:#x}", "generated": game, "harness": f"{got:#x}", "entry_offset": delta,
                           "ok": expected == got and stub is not False, "entry_stub_identical": stub}
    compositor_job = {}
    for sdk, key in COMPOSITOR_JOB.items():
        got = twin.JOB[key]
        compositor_job[key] = {"sdk": f"{sdk:#x}", "harness": f"{got:#x}", "paired": sorted(pairs.get(f"{sdk:#x}", set())),
                               "ok": f"{got:#x}" in pairs.get(f"{sdk:#x}", set())}
    compositor_img = {}
    for key, (sdk, got) in COMPOSITOR_IMG.items():
        assert getattr(twin, key) == got, f"uc_compositor_game.{key} moved; update COMPOSITOR_IMG"
        compositor_img[key] = {"sdk": f"{sdk:#x}", "harness": f"{got:#x}", "paired": sorted(pairs.get(f"{sdk:#x}", set())),
                               "ok": f"{got:#x}" in pairs.get(f"{sdk:#x}", set())}
    # Handlers only the dispatcher's branch chain reaches (no call target, so not in the function
    # index): derived from a paired neighbour by instruction index / "function after the final ret",
    # each derivation verifying the normalized shape (`game_map.instruction` / `following_function`
    # raise otherwise). The EA sequence suite runs on these; its diff report must record the same.

    derived = {}
    for key, rule, sdk, game in (
        ("cgend_handler", "instruction(0x437374)", 0x437400, game_map.instruction(0x437400)),
        ("cginfo_handler", "following_function(0x4374f8)", 0x437600, game_map.following_function(0x4374F8)[1]),
        ("cginfo_value_read", "instruction(0x44d3c8)", 0x44D3C8, game_map.instruction(0x44D3C8)),
        # The 2014 file-system layer rewrote the VFS lookup body (no shape pair): FILEINFO's
        # distinct direct call targets pair in first-call order, three of them independently
        # (`game_map.handler_callees` requires such a witness).
        ("vfs_lookup", "handler_callees(0x43ab60)[0x43ba95]", 0x43BA95, game_map.handler_callees(0x43AB60)[0x43BA95]),
        # The new-layer allocator the image constructor and the root-layer creation call.
        ("new_layer_alloc", "handler_callees(0x43f52c)[0x403230]", 0x403230, game_map.handler_callees(0x43F52C)[0x403230]),
        # The scheduler loop's read of ctx+0x8014 and the text-step entry through the scheduler's
        # rerun call site; the root-layer creation call and the page-break zerofill inside the
        # text step are instruction derivations of the paired stream.
        ("main_loop_pc_read", "instruction(0x404366)", 0x404366, game_map.instruction(0x404366)),
        ("text_step_entry", "call_target(0x4047b0, 0x404598)", 0x4047B0, game_map.call_target(0x4047B0, 0x404598)),
        ("root_layer_init_entry", "instruction(0x458f38)", 0x458F38, game_map.instruction(0x458F38)),
        ("root_layer_new_call", "instruction(0x458f44)", 0x458F44, game_map.instruction(0x458F44)),
        ("root_image_new_call", "instruction(0x458f53)", 0x458F53, game_map.instruction(0x458F53)),
        ("text_page_zerofill_call", "instruction(0x40483a)", 0x40483A, game_map.instruction(0x40483A)),
        ("text_page_clear_setup", "instruction(0x404828)", 0x404828, game_map.instruction(0x404828)),
    ):
        derived[key] = {"sdk": f"{sdk:#x}", "rule": rule, "game": f"{game:#x}", "ok": bool(game)}
    # Keyword numbers a handler reads through `arg_types[kw]`: the 2014 CGINFO handler reads the
    # LET target / SET / SET2 one keyword later than the 0.474 one (operand pairs of the derived
    # handler pair, `game_map.function_pairs`).
    cginfo = derived["cginfo_handler"]
    pairs = game_map.function_pairs(int(cginfo["sdk"], 16), int(cginfo["game"], 16))
    keywords = {}
    for name, sdk_kw in (("let", 20), ("set", 21), ("set2", 22)):
        game_kw = game_map.derived_displacement(pairs, 0x660CA0 + sdk_kw) - G["arg_types"]
        keywords[name] = {"sdk": sdk_kw, "game": game_kw, "ok": game_kw > sdk_kw}
    # Functions the `--game` suites resolve through game_map at run time (not harness constants
    # of G): their pairs are recorded here so the lookup results are evidence too.
    paired = {}
    for name, sdk in (
        ("dxdraw_presenter", 0x40D040), ("d3d_presenter", 0x4599F8), ("cg_sub_dispatcher", 0x437374),
        ("cginfo_value_read", 0x44D3C8), ("scheduler_loop", 0x404208), ("taskend_unlink", 0x449F14),
        ("dirty_propagate", 0x408320), ("touch", 0x426B68), ("release", 0x4374F8), ("cg_handler", 0x42041C),
        ("init", 0x403254), ("save_serializer", 0x445B34), ("image_ctor", 0x45C7D4),
        ("frame_entry", 0x403F2C), ("pre_tick", 0x41208C), ("window_compose", 0x408618),
        ("frame_pace", 0x412644), ("fullscreen_menu", 0x412748), ("window_present", 0x40F424),
        ("fps_draw_inc", 0x412858), ("dirty_clear_tree", 0x412864), ("compose", 0x421911),
        ("ea_flush", 0x426C74), ("masked_kernel", 0x402F40), ("scheduler_rerun", 0x404598),
        ("sound_volume", 0x41C418), ("movie_volume", 0x4440D4), ("sound_pan", 0x41C588),
        ("path_resolver", 0x45646C), ("transition2_kernel", 0x4363F4), ("transition2_lut", 0x436860),
        ("transition2_blend", 0x436758),
    ):
        rec = byte_map.get(f"{sdk:#x}") or {}
        game = rec.get("game")
        if not game:
            game = (norm_map.get(f"{sdk:#x}") or {}).get("game")
        paired[name] = {"sdk": f"{sdk:#x}", "game": game, "ok": game is not None}
    # The command harness (uc_cmd.py --game): evaluator dispatch table as the game's own startup
    # writes it (the float evaluator's body changed, so the matchers cannot pair it), and the CRT
    # helpers reached through mapped call sites (their bodies differ between the CRTs).
    evaluators = {}
    for sdk_slot, (game_slot, sdk_fn, game_fn) in sorted(game_map.startup_eval_table().items()):
        evaluators[f"{sdk_slot:#x}"] = {"sdk": f"{sdk_fn:#x}", "game": f"{game_fn:#x}", "game_slot": f"{game_slot:#x}", "ok": bool(game_fn)}
    crt = {}
    for name, derive in (
        ("operator_new", lambda: game_map.game_function(0x4603D0)),
        ("operator_delete", lambda: game_map.instruction(0x4603DE)),
        ("getptd", lambda: game_map.call_target(0x466072)),
        ("buffer_allocator", lambda: game_map.call_target(0x4632F2, 0x4616D5)),
        ("free_iat", lambda: game_map.indirect_call_slot(0x56D210)),
    ):
        try:
            crt[name] = {"game": f"{derive():#x}", "ok": True}
        except KeyError as e:
            crt[name] = {"game": None, "ok": False, "error": str(e)}
    # Error reporters: every `--game` command suite records them under their 0.474 labels
    # (`uc_cmd.ERROR_LABELS`); each twin is the dispatcher's operand pair.
    error_reporters = {}
    for a in (0x45CB10, 0x45CB40, 0x45CB70, 0x45CB9C, 0x40CB98):
        try:
            error_reporters[f"{a:#x}"] = {"sdk": f"{a:#x}", "game": f"{game_map.displacement(0x429F19, a):#x}", "ok": True}
        except KeyError as e:
            error_reporters[f"{a:#x}"] = {"sdk": f"{a:#x}", "game": None, "ok": False, "error": str(e)}
    # The command-handler tables themselves (base, span, first writer) are the cluster of
    # `mov [slot], imm32` stores whose immediates announce their own slot's command id.
    handler_table = {}
    for label, run in zip(("sdk", "game"), game_map.handler_table_runs()):
        handler_table[label] = {"base": f"{run['base']:#x}", "entries": run["entries"], "writer": f"{run['writer']:#x}", "witnessed": run["witnessed"]}
    # The command-handler table: both startups fill it with `mov [slot], imm32`; the slot layouts
    # agree (the 2014 runtime appends two commands), every handler's own `mov eax, cmd_id`
    # prologue matches at the aligned slot, and the six independently paired handlers agree.
    sdk_img, game_img = Image(SDK_EXE), Image(GAME_EXE)
    cmd_id = game_map._handler_cmd_id

    # The tables are indexed by command id; the 2014 set inserts command 77 (`game_map.INSERTED_COMMANDS`),
    # so every 0.474 command from 77 on sits one slot later. Witnesses: a handler that announces its
    # id announces the mapped game id; the keyword structure (`arg_types[kw]` bytes tested) is the
    # same, extended or reduced at the mapped slot (`structure`, recorded per command); an
    # independently paired handler must agree.
    rows, extra = game_map.handler_slots()
    verdicts = game_map.handler_structure_verdicts()
    handlers = {}
    for cmd, sdk_fn, game_fn in rows:
        cs, cg = cmd_id(sdk_img, sdk_fn), cmd_id(game_img, game_fn)
        matcher_pair = (byte_map.get(f"{sdk_fn:#x}") or {}).get("game") or (norm_map.get(f"{sdk_fn:#x}") or {}).get("game")
        handlers[f"{cmd}"] = {
            "sdk": f"{sdk_fn:#x}", "game": f"{game_fn:#x}", "game_command": game_map.game_command(cmd),
            "structure": verdicts[cmd],
            "ok": (cg is None or cg == game_map.game_command(cmd)) and (matcher_pair is None or int(matcher_pair, 16) == game_fn),
        }
    game_extra = {f"{cmd}": {"game": f"{game_fn:#x}", "command": cmd_id(game_img, game_fn)} for cmd, game_fn in extra}
    summary = {
        "code": sum(1 for v in code.values() if v["ok"]), "code_total": len(code),
        "kernels": sum(1 for v in kernels.values() for e in v if e["ok"]), "kernels_total": sum(len(v) for v in kernels.values()),
        "workers": sum(1 for v in workers.values() if v["ok"]), "workers_total": len(workers),
        "data": sum(1 for v in data.values() for e in v if e["ok"]), "data_total": sum(len(v) for v in data.values()),
        "compositor_code": sum(1 for v in compositor.values() if v["ok"]), "compositor_code_total": len(compositor),
        "compositor_job": sum(1 for v in compositor_job.values() if v["ok"]), "compositor_job_total": len(compositor_job),
        "compositor_img": sum(1 for v in compositor_img.values() if v["ok"]), "compositor_img_total": len(compositor_img),
        "derived": sum(1 for v in derived.values() if v["ok"]), "derived_total": len(derived),
        "keywords": sum(1 for v in keywords.values() if v["ok"]), "keywords_total": len(keywords),
        "paired": sum(1 for v in paired.values() if v["ok"]), "paired_total": len(paired),
        "evaluators": sum(1 for v in evaluators.values() if v["ok"]), "evaluators_total": len(evaluators),
        "crt": sum(1 for v in crt.values() if v["ok"]), "crt_total": len(crt),
        "error_reporters": sum(1 for v in error_reporters.values() if v["ok"]), "error_reporters_total": len(error_reporters),
        "handler_table_ok": int(handler_table["sdk"]["witnessed"] >= 50 and handler_table["game"]["witnessed"] >= 50),
        "handlers": sum(1 for v in handlers.values() if v["ok"]), "handlers_total": len(handlers),
    }
    out = {"summary": summary, "code": code, "kernels": kernels, "workers": workers, "data": data,
           "compositor_code": compositor, "compositor_job": compositor_job, "compositor_img": compositor_img,
           "derived": derived, "keywords": keywords, "paired": paired, "evaluators": evaluators, "crt": crt, "error_reporters": error_reporters,
           "handler_table": handler_table,
           "handlers": handlers, "game_extra_commands": game_extra}
    (EVIDENCE_ROOT / "sdk_game_address_check.json").write_text(json.dumps(out, indent=1, sort_keys=True) + "\n")
    print(json.dumps(summary))
    bad = [k for k, v in code.items() if not v["ok"]] + [f"worker {k}" for k, v in workers.items() if not v["ok"]] + [k for k, v in data.items() for e in v if not e["ok"]]
    bad += [f"compositor {k}" for k, v in compositor.items() if not v["ok"]]
    bad += [f"compositor job {k}" for k, v in compositor_job.items() if not v["ok"]]
    bad += [f"compositor img {k}" for k, v in compositor_img.items() if not v["ok"]]
    bad += [f"derived {k}" for k, v in derived.items() if not v["ok"]]
    bad += [f"paired {k}" for k, v in paired.items() if not v["ok"]]
    bad += [f"crt {k}" for k, v in crt.items() if not v["ok"]]
    bad += [f"error reporter {k}" for k, v in error_reporters.items() if not v["ok"]]
    bad += ["handler table"] if not summary["handler_table_ok"] else []
    bad += [f"handler {k}" for k, v in handlers.items() if not v["ok"]]
    print("unpaired:", bad)
    return 0 if not bad else 1


if __name__ == "__main__":
    sys.exit(main())
