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


# --- Instruction-level derivation -------------------------------------------------------------
#
# Handlers that only the dispatcher's branch chain reaches are not call targets, so the
# generators' function index may not list them. Two derivations from a *paired* neighbour keep
# them generator-backed instead of hand-noted:
#   * `instruction(sdk_va)`: the game address of the instruction at index `i` of the function that
#     contains `sdk_va`, provided the paired function's normalized shape agrees up to `i`;
#   * `following_function(sdk_fn)`: the function that starts right after `sdk_fn`'s final `ret`
#     (skipping alignment padding) pairs with the one after the twin's `ret`, provided both
#     prologues have the same normalized shape.

_INSTRUCTION_CACHE = {}


def _disasm(img, start, n=0x1000):
    from capstone import CS_ARCH_X86, CS_MODE_32, Cs

    md = Cs(CS_ARCH_X86, CS_MODE_32)
    return [(ins.address, ins.mnemonic, ins.op_str, ins.size) for ins in md.disasm(img.bytes(start, n), start)]


def _normalized_step(mnemonic, op_str):
    """Mnemonic plus operand kinds with every number wildcarded (the shape the matcher uses)."""
    import re

    return (mnemonic, tuple(re.sub(r"0x[0-9a-f]+|-[0-9a-f]+", "#", part) for part in op_str.split(", ")))


def _images():
    if "images" not in _CACHE:
        from common import SDK_EXE
        from map_sdk_to_game import GAME_EXE, Image

        _CACHE["images"] = (Image(SDK_EXE), Image(GAME_EXE))
    return _CACHE["images"]


def _containing_record(sdk_va, span=0x1000):
    """The paired record with the largest start at or below `sdk_va` (within `span` bytes): the
    stream decoded from that start must list `sdk_va` as an instruction boundary, which the
    callers check — a tail-jump function and the handler the dispatcher reaches after it form
    one continuous stream, exactly as the matcher's `shape()` saw it."""
    byte_map, norm_map, _ = maps()
    best = None
    for key, rec in list(byte_map.items()) + list(norm_map.items()):
        start = int(key, 16)
        if start > sdk_va or start + span <= sdk_va or not rec.get("game"):
            continue
        if best is None or start > best[0]:
            best = (start, rec)
    if best is None:
        raise KeyError(f"{sdk_va:#x} has no paired function start within {span:#x} bytes below it")
    return best


def instruction(sdk_va):
    start, rec = _containing_record(sdk_va)
    game_start = int(rec["game"], 16)
    sdk, game = _images()
    key = (start, game_start)
    if key not in _INSTRUCTION_CACHE:
        _INSTRUCTION_CACHE[key] = (_disasm(sdk, start), _disasm(game, game_start))
    s_ins, g_ins = _INSTRUCTION_CACHE[key]
    for i, (s, g) in enumerate(zip(s_ins, g_ins)):
        if s[0] == sdk_va:
            if _normalized_step(s[1], s[2]) != _normalized_step(g[1], g[2]):
                raise KeyError(f"instruction {sdk_va:#x} (index {i} of {start:#x}) has a different shape in the twin")
            return g[0]
    raise KeyError(f"{sdk_va:#x} is not an instruction boundary of {start:#x}")


def _after_ret(ins):
    """The first instruction after the function's final `ret`, skipping alignment padding."""
    i = next(i for i, step in enumerate(ins) if step[1] == "ret")
    end = ins[i][0] + ins[i][3]
    j = i + 1
    while j < len(ins) and ins[j][1] in ("nop", "int3"):
        j += 1
    return (ins[j][0] if j < len(ins) else end), end


def following_function(sdk_fn, prologue=8):
    start, rec = _containing_record(sdk_fn) if sdk_fn not in maps()[0] and sdk_fn not in maps()[1] else (sdk_fn, record(sdk_fn))
    game_start = int(rec["game"], 16)
    sdk, game = _images()
    s_ins = _disasm(sdk, start)
    g_ins = _disasm(game, game_start)
    s_next, _ = _after_ret(s_ins)
    g_next, _ = _after_ret(g_ins)
    s_shape = [_normalized_step(s[1], s[2]) for s in _disasm(sdk, s_next)[:prologue]]
    g_shape = [_normalized_step(g[1], g[2]) for g in _disasm(game, g_next)[:prologue]]
    if s_shape != g_shape:
        raise KeyError(f"the functions after {start:#x}/{game_start:#x} ({s_next:#x}/{g_next:#x}) have different prologues")
    return s_next, g_next


def function_pairs(sdk_start, game_start, n=0x600):
    """Operand pairs `{sdk: game}` of a derived function pair (not a map record): a lockstep decode
    of both streams pairs every memory displacement and immediate positionally while the
    normalized shapes agree; the first shape mismatch ends the pairing (the handlers the
    dispatcher chains after this one are twins in the same order, so the stream continues)."""
    import re

    from map_normalized import shape

    sdk, game = _images()
    lenient = lambda va_img, va: [(m, tuple(op[0] for op in ops)) for m, ops in shape(va_img, va, n, n)[0]]
    s_len, g_len = lenient(sdk, sdk_start), lenient(game, game_start)
    # `shape()` collects every displacement and absolute operand per instruction in order.
    s_abs, g_abs = shape(sdk, sdk_start, n, n)[2], shape(game, game_start, n, n)[2]
    pairs = {}
    i = j = 0
    while i < len(s_len) and j < len(g_len):
        if s_len[i] != g_len[j]:
            # A register-allocation difference may insert or drop an instruction (the CGINFO
            # handler's `mov edi, ebx`): resynchronise on the next four matching shapes within
            # a window of four instructions on either side, otherwise stop pairing.
            hit = None
            for di in range(0, 5):
                for dj in range(0, 5):
                    if s_len[i + di : i + di + 4] == g_len[j + dj : j + dj + 4] and len(s_len[i + di : i + di + 4]) == 4:
                        hit = (di, dj)
                        break
                if hit:
                    break
            if not hit:
                break
            i, j = i + hit[0], j + hit[1]
            continue
        for x, y in zip(s_abs.get(i, []), g_abs.get(j, [])):
            pairs.setdefault(f"{x:#x}", set()).add(f"{y:#x}")
        i, j = i + 1, j + 1
    return {k: sorted(v) for k, v in pairs.items()}


def derived_displacement(pairs, disp, choose=None):
    """The game side of `disp` in a `function_pairs` result; an ambiguity is resolved by
    `choose(candidates)` or reported."""
    key = f"{disp:#x}"
    got = pairs.get(key)
    if not got:
        raise KeyError(f"displacement {key} is not paired")
    if len(got) > 1:
        if choose is None:
            raise KeyError(f"displacement {key} is ambiguous: {got}")
        got = [g for g in got if choose(int(g, 16))]
        if len(got) != 1:
            raise KeyError(f"displacement {key}: chooser left {got}")
    return int(got[0], 16)


def call_target(sdk_callee, caller=None):
    """The game twin of `sdk_callee` as the target of a mapped call site: a `call sdk_callee`
    instruction inside a paired function (the record's `calls` pairs map call sites), mapped with
    `instruction()` and resolved. CRT helpers whose bodies changed between the runtimes are
    still reachable this way."""
    byte_map, norm_map, _ = maps()
    sdk, game = _images()
    candidates = [caller] if caller else []
    if not candidates:
        for key, rec in list(byte_map.items()) + list(norm_map.items()):
            if rec.get("game"):
                candidates.append(int(key, 16))
    for start in candidates:
        try:
            rec = record(start)
        except KeyError:
            continue
        s_ins = _disasm(sdk, start, 0x1000)
        for step in s_ins:
            if step[1] == "call" and step[2] == f"{sdk_callee:#x}":
                try:
                    site = instruction(step[0])
                except KeyError:
                    break  # the streams diverged before this site; this caller cannot vouch for it
                g_ins = _disasm(game, int(rec["game"], 16), 0x1000)
                for g in g_ins:
                    if g[0] == site:
                        if g[1] != "call":
                            raise KeyError(f"call site {step[0]:#x} maps to a {g[1]}")
                        return int(g[2], 16)
    raise KeyError(f"no paired call site of {sdk_callee:#x}")


def indirect_call_slot(sdk_slot, caller=None):
    """The game IAT/vtable slot of `call dword ptr [sdk_slot]`, through a mapped call site."""
    byte_map, norm_map, _ = maps()
    sdk, game = _images()
    candidates = [caller] if caller else []
    if not candidates:
        for key, rec in list(byte_map.items()) + list(norm_map.items()):
            if rec.get("game"):
                candidates.append(int(key, 16))
    for start in candidates:
        try:
            rec = record(start)
        except KeyError:
            continue
        for step in _disasm(sdk, start, 0x1000):
            if step[1] == "call" and step[2] == f"dword ptr [{sdk_slot:#x}]":
                try:
                    site = instruction(step[0])
                except KeyError:
                    break
                for g in _disasm(game, int(rec["game"], 16), 0x1000):
                    if g[0] == site:
                        text = g[2].removeprefix("dword ptr [").rstrip("]")
                        return int(text, 16)
    raise KeyError(f"no paired indirect call site through {sdk_slot:#x}")


def startup_eval_table():
    """The evaluator dispatch tables as the game's own startup writes them: from the instruction
    paired with the SDK startup's first `mov reg, imm` (0x458da9), every `mov reg, imm` /
    `mov [slot], reg` pair until the next `call`, as `{sdk_slot: (game_slot, sdk_fn, game_fn)}`."""
    sdk, game = _images()
    site = instruction(0x458DA9)
    regs_s, regs_g, table = {}, {}, {}
    for s, g in zip(_disasm(sdk, 0x458DA9, 0x100), _disasm(game, site, 0x100)):
        if s[1] == "call":
            break
        if s[1] != g[1]:
            raise KeyError("startup evaluator-table streams diverge")
        if s[1] == "mov":
            s_ops, g_ops = s[2].split(", "), g[2].split(", ")
            if len(s_ops) == 2 and s_ops[1].startswith("0x") and not s_ops[0].startswith("dword"):
                regs_s[s_ops[0]], regs_g[g_ops[0]] = int(s_ops[1], 16), int(g_ops[1], 16)
            elif len(s_ops) == 2 and s_ops[0].startswith("dword ptr ["):
                slot = int(s_ops[0].removeprefix("dword ptr [").rstrip("]"), 16)
                gslot = int(g_ops[0].removeprefix("dword ptr [").rstrip("]"), 16)
                if s_ops[1].startswith("0x"):
                    table[slot] = (gslot, int(s_ops[1], 16), int(g_ops[1], 16))
                else:
                    table[slot] = (gslot, regs_s[s_ops[1]], regs_g[g_ops[1]])
    return table


def union_displacement(disp, choose):
    """The game side of `disp` over every mapped function's operand pairs, `choose(candidates)`
    picking the one meant (for numbers several structs share)."""
    candidates = {int(c, 16) for c in maps()[2].get(f"{disp:#x}", set())}
    got = [c for c in candidates if choose(c)]
    if len(got) != 1:
        raise KeyError(f"displacement {disp:#x}: chooser left {sorted(hex(c) for c in got)} of {sorted(hex(c) for c in candidates)}")
    return got[0]


_IAT = {}


def iat():
    """`{slot: (dll, name)}` of both images' import tables."""
    if "iat" not in _CACHE:
        import pefile

        from common import SDK_EXE
        from map_sdk_to_game import GAME_EXE

        def table(path):
            pe = pefile.PE(str(path), fast_load=True)
            pe.parse_data_directories(directories=[pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_IMPORT"]])
            out = {}
            for entry in pe.DIRECTORY_ENTRY_IMPORT:
                dll = entry.dll.decode().lower()
                for imp in entry.imports:
                    if imp.name is not None:
                        out[imp.address] = (dll, imp.name.decode())
            return out

        _CACHE["iat"] = (table(SDK_EXE), table(GAME_EXE))
    return _CACHE["iat"]


def iat_slot(sdk_slot):
    """The game IAT slot importing the same (dll, name) as `sdk_slot`."""
    sdk, game = iat()
    if sdk_slot not in sdk:
        raise KeyError(f"{sdk_slot:#x} is not a named SDK import")
    dll, name = sdk[sdk_slot]
    hits = [slot for slot, (d, n) in game.items() if (d, n) == (dll, name)]
    if len(hits) != 1:
        raise KeyError(f"import {dll}!{name} has {len(hits)} game slots")
    return hits[0]


# --- Command handler table -------------------------------------------------------------------
#
# Both startups fill a command-handler table with `mov [slot], imm32` instructions (the SDK's
# static initialiser around 0x4546xx, the game's around 0x4560xx). The tables have the same
# shape — 90 entries, the same gaps (commands without handlers) and the same stub entries —
# so slot j of the SDK table pairs with slot j of the game's. Known pairs cross-check the
# alignment (CG, CGACT, CGEND, CGINFO, SAVE, WINDOW and every shape-paired handler).

_SDK_HANDLER_BASE, _GAME_HANDLER_BASE = 0x788BA0, 0x78A940
_HANDLER_TABLE = {}


def _table_writes(img, lo, hi):
    import re
    import struct

    out = {}
    for m in re.finditer(b"\xc7\x05....", img.text, re.S):
        i = m.start()
        addr = struct.unpack("<I", img.text[i + 2 : i + 6])[0]
        imm = struct.unpack("<I", img.text[i + 6 : i + 10])[0]
        if lo <= addr < hi and 0x400000 <= imm < 0x500000:
            out[addr] = (img.text_va + i, imm)
    return out


def handler_table():
    """`{sdk_handler: game_handler}` for every command, from the startup handler tables."""
    if "handlers" not in _CACHE:
        sdk, game = _images()
        s = _table_writes(sdk, _SDK_HANDLER_BASE - 0x28, _SDK_HANDLER_BASE + 0x180)
        g = _table_writes(game, _GAME_HANDLER_BASE - 0x28, _GAME_HANDLER_BASE + 0x1A0)
        # Every SDK slot exists at the same offset in the game table; the 2014 runtime may add
        # commands at the end (`extra`), never remove or move one.
        missing = [k for k in s if k - _SDK_HANDLER_BASE + _GAME_HANDLER_BASE not in g]
        if missing or min(g) - _GAME_HANDLER_BASE != min(s) - _SDK_HANDLER_BASE:
            raise KeyError(f"handler tables have different slot layouts: {missing}")
        table = {}
        for slot in s:
            table[s[slot][1]] = g[slot - _SDK_HANDLER_BASE + _GAME_HANDLER_BASE][1]
        table["extra"] = {f"{k:#x}": f"{g[k][1]:#x}" for k in g if k - _GAME_HANDLER_BASE + _SDK_HANDLER_BASE not in s}
        # Alignment witnesses: pairs established independently of the table.
        for sdk_fn, game_fn in ((0x42041C, 0x420900), (0x426FD4, 0x426A20), (0x437400, 0x436F14), (0x437600, 0x437114),
                                (0x444DA8, 0x445CCC), (0x41FF10, 0x4203F4), (0x4905C0, 0x445BF0)):
            if table.get(sdk_fn) != game_fn:
                raise KeyError(f"handler table alignment witness {sdk_fn:#x} -> {table.get(sdk_fn):#x} != {game_fn:#x}")
        _CACHE["handlers"] = table
    return _CACHE["handlers"]


def handler(sdk_handler):
    """The game twin of a command handler (dispatcher-reached; not call targets)."""
    table = handler_table()
    if sdk_handler not in table:
        raise KeyError(f"{sdk_handler:#x} is not in the SDK command-handler table")
    return table[sdk_handler]


def handler_slots():
    """`[(offset, sdk_handler, game_handler)]` per command slot, plus the game's extra slots."""
    sdk, game = _images()
    s = _table_writes(sdk, _SDK_HANDLER_BASE, _SDK_HANDLER_BASE + 0x180)
    g = _table_writes(game, _GAME_HANDLER_BASE, _GAME_HANDLER_BASE + 0x1A0)
    rows = [(k - _SDK_HANDLER_BASE, s[k][1], g[k - _SDK_HANDLER_BASE + _GAME_HANDLER_BASE][1]) for k in sorted(s)]
    extra = [(k - _GAME_HANDLER_BASE, g[k][1]) for k in sorted(g) if k - _GAME_HANDLER_BASE >= 0x17C and k - _GAME_HANDLER_BASE + _SDK_HANDLER_BASE not in s]
    return rows, extra
