#!/usr/bin/env python3
"""Handler keyword coverage for every Unicorn suite.

Each command handler a suite enters through `Engine.cdecl` is recorded with the keyword set it
was given, read at the handler entry from the engine context's argument records (see `record`).
The run
writes the sets at exit in the corpus audit's canonical `(command, keyword_set)` form
(`audit_corpus_coverage.py`) to `WORK_ROOT/harness_kw_coverage/<suite>[_game].json`. The handler
addresses and names come from `TABLE-B-NAMED.txt` and the SDK/game handler pairing, so every harness
family — `CmdHarness`, the `LET`/`Flow` harnesses, `CGAct`, `BNO`, `TextEngine`, the game
`GamePixels`/`GameCGAct` — is covered alike.
"""

import atexit
import json
import os
import struct
import sys
from collections import defaultdict
from pathlib import Path

GAME = "--game" in sys.argv
CALLS = defaultdict(set)
_STATE = {}


def _r32(uc, addr):
    return struct.unpack("<I", uc.mem_read(addr, 4))[0]


def _state():
    """`{"handlers": {handler: command name}, "ctx_slot": slot}` for the selected build: the
    SDK handler addresses and names come from `commands/TABLE-B-NAMED.txt` and every game
    handler takes the name of its paired SDK handler (`game_map.handler_table`)."""
    if not _STATE:
        import game_map
        from common import COMMAND_ROOT

        handlers = {}
        for line in (COMMAND_ROOT / "TABLE-B-NAMED.txt").read_text().splitlines()[1:]:
            parts = line.split("\t")
            if len(parts) >= 5 and parts[4].startswith("0x"):
                handlers[int(parts[4], 16)] = parts[2]
        for sdk_handler, game_handler in game_map.handler_table().items():
            if sdk_handler in handlers:
                handlers[game_handler] = handlers[sdk_handler]
        if GAME:
            from uc_cgact_game import G

            from audit_corpus_coverage import load_ysc

            cmd_names, _ = load_ysc()
            sdk_names = set(handlers.values())
            # the 2014 commands without a 0.474 twin (SYSTEMINFO, PRODUCT) keep their list number
            for cmd, handler in game_map.handler_slots()[1]:
                name = cmd_names.get(cmd)
                if name and name not in sdk_names:
                    handlers[handler] = name
            ctx_slot = G["ctx"]
        else:
            ctx_slot = 0x7E04C4
        _STATE.update(handlers=handlers, ctx_slot=ctx_slot)
    return _STATE


def record(uc, addr):
    """Called at every `cdecl` entry; returns fast for addresses that are not command handlers.

    The argument records are read from the engine context the handler is about to read:
    `[ctx + 0x8010]` is the record index, `[[ctx + 0x8018] + pc]` the argument count and
    `[[ctx + 0x801C] + pc * 4]` the 12-byte records `(kw, 0, type, op, len, offset)`; every
    harness family builds them the same way before calling the handler."""
    try:
        state = _state()
        name = state["handlers"].get(addr)
        if name is None:
            return
        ctx = _r32(uc, state["ctx_slot"])
        pc = _r32(uc, ctx + 0x8010)
        count = uc.mem_read(_r32(uc, ctx + 0x8018) + pc, 1)[0]
        records = _r32(uc, _r32(uc, ctx + 0x801C) + pc * 4)
        kws = tuple(sorted({uc.mem_read(records + i * 12, 1)[0] for i in range(count)}))
        CALLS[name].add(kws)
    except Exception:
        return


def dump():
    if not CALLS:
        return
    try:
        from audit_corpus_coverage import load_ysc
        from common import WORK_ROOT

        cmd_names, kw_names = load_ysc()
    except Exception:
        return
    by_name = {name: cid for cid, name in cmd_names.items()}
    out = {}
    for name, sets in sorted(CALLS.items()):
        named = kw_names.get(by_name.get(name), {})
        keys = set()
        for kws in sets:
            names = [named[k] for k in kws if k in named]
            keys.add("+".join(sorted(names)) if names else "(none)")
        out[name] = sorted(keys)
    suite = Path(os.environ.get("YU_SUITE_NAME", sys.argv[0])).stem
    dst = Path(WORK_ROOT) / "harness_kw_coverage"
    dst.mkdir(parents=True, exist_ok=True)
    (dst / f"{suite}{'_game' if GAME else ''}.json").write_text(
        json.dumps(out, indent=1, sort_keys=True) + "\n"
    )


atexit.register(dump)
