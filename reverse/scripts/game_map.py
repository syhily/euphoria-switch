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
    """Game displacement paired with `disp`, as used by `source` (default: `sdk_va`'s function):
    the function's own operand pair in either map (a prefix pairing carries its prefix's pairs
    only, so both maps are consulted; a disagreement between them raises), else the one
    engine-wide pair."""
    byte_map, norm_map, union = maps()
    key = f"{disp:#x}"
    fn = f"{source if source is not None else sdk_va:#x}"
    own = {((m.get(fn) or {}).get("operands") or {}).get(key) for m in (byte_map, norm_map)}
    own.discard(None)
    if len(own) > 1:
        raise KeyError(f"displacement {key} of {fn}: the maps disagree {sorted(own)}")
    if own:
        return int(next(iter(own)), 16)
    candidates = union.get(key, set())
    if len(candidates) == 1:
        return int(next(iter(candidates)), 16)
    raise KeyError(f"displacement {key} of {fn} is {'unpaired' if not candidates else 'ambiguous: ' + str(sorted(candidates))}")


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
        # Handlers paired through the command table count as paired starts too.
        try:
            starts = [fn for fn in handler_table() if fn <= sdk_va < fn + span]
        except KeyError:
            starts = []
        if starts:
            fn = max(starts)
            return fn, {"game": f"{handler(fn):#x}"}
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


def function_pairs(sdk_start, game_start, n=0x600, window=4):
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
            for di in range(0, window + 1):
                for dj in range(0, window + 1):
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
# Both startups fill the command-handler tables with `mov [slot], imm32` instructions (the SDK's
# static initialiser around 0x4546xx, the game's around 0x4560xx). The tables are indexed by the
# handler's own `mov eax, cmd_id`, so each game entry's command id is known; the 2014 command set
# inserts one command (id 77, a 17-keyword handler) and appends another (id 99), so every SDK
# command from 77 on lives one slot later in the game. Witness: each handler's keyword structure —
# the sequence of `arg_types[kw]` bytes it tests — is identical (or extended by a few 2014
# keywords) at the mapped slot.

def handler_table_runs():
    """`(sdk_run, game_run)`, each `{"base", "entries", "writer"}`: the command-handler table is
    the largest cluster of `mov [slot], imm32` stores whose immediates are code addresses — its
    base is the cluster's lowest slot, `entries` its span in slots, `writer` its lowest store
    site."""
    if "handler_runs" not in _CACHE:
        sdk, game = _images()
        runs = []
        for img in (sdk, game):
            writes = _table_writes(img, 0, 0x800000)
            slots = sorted(writes)
            # A few slots are stored through other instruction forms (gaps of 8..20 bytes):
            # cluster with that tolerance; the table is the largest cluster.
            clusters, current = [], [slots[0]]
            for slot in slots[1:]:
                if slot - current[-1] <= 20:
                    current.append(slot)
                else:
                    clusters.append(current)
                    current = [slot]
            clusters.append(current)
            # The handler table is the cluster whose stores announce their own slot's command id.
            def witnessed(cluster):
                base = cluster[0]
                return sum(1 for x in cluster if _handler_cmd_id(img, writes[x][1]) == (x - base) // 4)

            best = max(clusters, key=witnessed)
            if witnessed(best) < 50 or sum(witnessed(c) for c in clusters if c is not best) >= 10:
                raise KeyError(f"handler table cluster not identified (witness {witnessed(best)})")
            runs.append({"base": best[0], "entries": (best[-1] - best[0]) // 4 + 1, "writer": min(writes[x][0] for x in best), "witnessed": witnessed(best)})
        _CACHE["handler_runs"] = tuple(runs)
    return _CACHE["handler_runs"]
INSERTED_COMMANDS = (77,)  # game command ids with no 0.474 counterpart (before the tail)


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


def _handler_cmd_id(img, va):
    """The command id a handler announces (`mov eax, cmd_id` before its first call)."""
    for _, m, o, _ in _disasm(img, va, 0x40):
        if m == "call":
            break
        if m == "mov" and o.startswith("eax, 0x"):
            imm = int(o.split(" ")[1], 16)
            return imm if imm < 0x80 else None
    return None


def _keyword_structure(img, va, arg_types_base, end):
    """The `arg_types[kw]` bytes the handler tests, in code order."""
    import re

    seq = []
    pattern = f"{arg_types_base:#x}"[:-1] + r"([0-9a-f])\]"
    for _, _, o, _ in _disasm(img, va, end - va):
        for g in re.findall(pattern, o):
            seq.append(int(g, 16))
    return seq


def _is_subsequence(small, big):
    it = iter(big)
    return all(x in it for x in small)


def handler_tables():
    """`(sdk_rows, game_rows)`: `[(cmd_id, handler)]` per table entry in slot order (the table is
    indexed by command id; every handler that announces `mov eax, cmd_id` agrees with its slot)."""
    if "handler_tables" not in _CACHE:
        sdk, game = _images()
        out = []
        runs = handler_table_runs()
        for img, run in zip((sdk, game), runs):
            base = run["base"]
            writes = _table_writes(img, base, base + run["entries"] * 4)
            rows = []
            for slot in sorted(writes):
                cmd = (slot - base) // 4
                announced = _handler_cmd_id(img, writes[slot][1])
                if announced is not None and announced != cmd:
                    raise KeyError(f"handler {writes[slot][1]:#x} in slot {cmd} announces command {announced}")
                rows.append((cmd, writes[slot][1]))
            out.append(rows)
        _CACHE["handler_tables"] = tuple(out)
    return _CACHE["handler_tables"]


def game_command(sdk_cmd):
    """The game command id of 0.474 command `sdk_cmd` (the 2014 set inserts command 77)."""
    return sdk_cmd + sum(1 for inserted in INSERTED_COMMANDS if inserted <= sdk_cmd)


def handler_table():
    """`{sdk_handler: game_handler}` for every 0.474 command, by command id through the two
    startup handler tables; the keyword-structure witness must hold for every handler that
    tests at least two keywords."""
    if "handlers" not in _CACHE:
        sdk, game = _images()
        sdk_rows, game_rows = handler_tables()
        from map_normalized import function_starts

        sdk_starts, game_starts = sorted(function_starts(sdk)), sorted(function_starts(game))

        def extent(starts, va):
            following = [x for x in starts if x > va]
            return min(following[0] if following else va + 0x2000, va + 0x2000)

        game_by_cmd = dict(game_rows)
        table, structure_verdicts = {}, {}
        for cmd, sdk_fn in sdk_rows:
            game_cmd = game_command(cmd)
            game_fn = game_by_cmd[game_cmd]
            structure = _keyword_structure(sdk, sdk_fn, 0x660CA0, extent(sdk_starts, sdk_fn))
            got = _keyword_structure(game, game_fn, 0x662A40, extent(game_starts, game_fn))
            if len(structure) < 2 and len(got) < 2:
                verdict = "trivial"
            elif got == structure:
                verdict = "same"
            elif len(got) >= len(structure) and len(got) - len(structure) <= 3 and _is_subsequence(structure, got):
                verdict = "extended"
            elif len(structure) >= len(got) and _is_subsequence(got, structure):
                verdict = "reduced"
            else:
                verdict = "changed"
            structure_verdicts[cmd] = verdict
            table[sdk_fn] = game_fn
        witnessed = sum(1 for v in structure_verdicts.values() if v in ("same", "extended"))
        if witnessed < 40:
            raise KeyError(f"only {witnessed} handlers witnessed the table alignment: {structure_verdicts}")
        _CACHE["handlers"] = table
        _CACHE["handler_structure"] = structure_verdicts
    return _CACHE["handlers"]


def handler_structure_verdicts():
    handler_table()
    return _CACHE["handler_structure"]


def handler(sdk_handler):
    """The game twin of a command handler (dispatcher-reached; not call targets)."""
    table = handler_table()
    if sdk_handler not in table:
        raise KeyError(f"{sdk_handler:#x} is not in the SDK command-handler table")
    return table[sdk_handler]


def handler_slots():
    """`([(sdk_cmd, sdk_handler, game_handler)], [(game_cmd, game_handler)])`: every 0.474 command
    with its game twin, and the game commands without a 0.474 counterpart."""
    sdk_rows, game_rows = handler_tables()
    rows = [(cmd, sdk_fn, handler(sdk_fn)) for cmd, sdk_fn in sdk_rows]
    mapped = {game_command(c) for c, _ in sdk_rows}
    extra = [(cmd, fn) for cmd, fn in game_rows if cmd not in mapped]
    return rows, extra


def transitive_pairs(sdk_fn, depth=1, _seen=None):
    """Operand pairs of a paired function and of the callees reached through its mapped call
    sites (recursively `depth` levels): the globals a handler's helpers read."""
    from map_normalized import function_starts

    _seen = _seen if _seen is not None else set()
    sdk, game = _images()
    starts = sorted(function_starts(sdk))
    game_fn = handler(sdk_fn) if sdk_fn in handler_table() else game_function(sdk_fn)
    pairs = {k: set(v) for k, v in function_pairs(sdk_fn, game_fn).items()}
    if depth <= 0 or sdk_fn in _seen:
        return pairs
    _seen.add(sdk_fn)
    rec = record(sdk_fn) if sdk_fn in maps()[0] or sdk_fn in maps()[1] else None
    end = min([x for x in starts if x > sdk_fn] or [sdk_fn + 0x2000])
    for step in _disasm(sdk, sdk_fn, end - sdk_fn):
        if step[1] != "call" or not step[2].startswith("0x"):
            continue
        callee = int(step[2], 16)
        try:
            site = instruction(step[0])
            game_callee = next(int(g[2], 16) for g in _disasm(game, game_fn, 0x2000) if g[0] == site and g[1] == "call")
            if callee not in _seen:
                for k, v in transitive_pairs(callee, depth - 1, _seen).items():
                    pairs.setdefault(k, set()).update(v)
        except (KeyError, StopIteration):
            continue
    return pairs


def byte_pair(sdk_fn, disp):
    """`disp -> game` from the masked byte matcher's record of `sdk_fn` (an instruction-exact
    match, so its operand pairs outrank the shape matcher's positional ones)."""
    rec = maps()[0].get(f"{sdk_fn:#x}") or {}
    got = (rec.get("operands") or {}).get(f"{disp:#x}")
    if not got:
        raise KeyError(f"{disp:#x} is not an operand of the byte-matched {sdk_fn:#x}")
    return int(got, 16)


def instruction_operands(sdk_site):
    """The numeric operands of the twin of the instruction at `sdk_site` (an instruction-level
    derivation; the twin must have the same shape)."""
    game = _images()[1]
    site = instruction(sdk_site)
    step = next(g for g in _disasm(game, site, 0x10) if g[0] == site)
    import re

    return [int(x, 16) for x in re.findall(r"0x[0-9a-f]+", step[2])], step[1], step[2]


def handler_callees(sdk_handler):
    """`{sdk_callee: game_callee}` for the distinct direct call targets of a table-paired handler,
    paired in first-call order (the handler structure is the same); at least one callee must be
    independently paired (shape/byte record, IAT name or derived twin) to witness the order."""
    from map_normalized import function_starts

    sdk, game = _images()
    game_fn = handler(sdk_handler)

    def extent(img, va):
        following = [x for x in sorted(function_starts(img)) if x > va]
        return following[0] if following else va + 0x2000

    def targets(img, va):
        steps = _disasm(img, va, extent(img, va) - va)
        seen = []
        for _, m, o, _ in steps:
            if m == "call" and o.startswith("0x4") and int(o, 16) not in seen:
                seen.append(int(o, 16))
        return seen
    s_t, g_t = targets(sdk, sdk_handler), targets(game, game_fn)
    if len(s_t) != len(g_t):
        raise KeyError(f"handler {sdk_handler:#x}: {len(s_t)} callees vs {len(g_t)} in the twin {game_fn:#x}")
    pairs = dict(zip(s_t, g_t))
    byte_map, norm_map, _ = maps()
    witnessed = 0
    for s, g in pairs.items():
        rec = (byte_map.get(f"{s:#x}") or {}).get("game") or (norm_map.get(f"{s:#x}") or {}).get("game")
        if rec and int(rec, 16) == g:
            witnessed += 1
    if not witnessed:
        raise KeyError(f"handler {sdk_handler:#x}: no callee pair witnessed")
    return pairs


def operand_pairs(sdk_start, game_start, n=0x2000):
    """Absolute-operand pairs `{sdk: [game, ...]}` of a function pair whose bodies diverge
    somewhere in the middle: the direct `call` instructions pair in order (as `handler_callees`
    does) and inside every call-delimited segment the instructions pair from the segment start
    while the normalized shapes agree, and in an equal-length segment also from the call
    backwards while they agree; an instruction whose shape differs on both sides (or that sits
    in a lengthened segment's unmatched middle) contributes nothing. A function whose call
    count differs raises."""
    from map_normalized import shape

    sdk, game = _images()
    s_ins, _, s_abs = shape(sdk, sdk_start, n, n)
    g_ins, _, g_abs = shape(game, game_start, n, n)
    s_seg = [i for i, (m, _) in enumerate(s_ins) if m == "call"]
    g_seg = [i for i, (m, _) in enumerate(g_ins) if m == "call"]
    if len(s_seg) != len(g_seg):
        raise KeyError(f"{sdk_start:#x}: {len(s_seg)} call sites vs {len(g_seg)} in {game_start:#x}")
    pairs = {}

    sdk_iat, game_iat = iat()

    def paired(si, gi):
        if s_ins[si] != g_ins[gi] or len(s_abs.get(si, ())) != len(g_abs.get(gi, ())):
            return False
        for x, y in zip(s_abs.get(si, ()), g_abs.get(gi, ())):
            if x in sdk_iat:  # two import slots have one shape: the pair is the imported name's
                if (y in game_iat and game_iat[y] == sdk_iat[x]) or y not in game_iat:
                    pairs.setdefault(x, set()).add(y)
                continue
            pairs.setdefault(x, set()).add(y)
        return True

    s_lo = g_lo = 0
    for s_hi, g_hi in zip(s_seg + [len(s_ins)], g_seg + [len(g_ins)]):
        i = 0
        while s_lo + i < s_hi and g_lo + i < g_hi and paired(s_lo + i, g_lo + i):
            i += 1
        k = 1
        # Backwards only in an equal-length segment: a segment the 2014 code lengthened (extra
        # calls) has no positional anchor at its end.
        while s_hi - s_lo == g_hi - g_lo and s_hi - k >= s_lo + i and paired(s_hi - k, g_hi - k):
            k += 1
        if s_hi < len(s_ins) and g_hi < len(g_ins):
            paired(s_hi, g_hi)  # a direct call facing an indirect one pairs nothing
        s_lo, g_lo = s_hi + 1, g_hi + 1
    return {k: sorted(v) for k, v in pairs.items()}


def instruction_displacement(sdk_site, sdk_disp):
    """The game displacement of the memory operand at the instruction paired with `sdk_site`,
    provided that instruction's own displacement is `sdk_disp` (a struct field witnessed by one
    lockstep-paired instruction, e.g. the CG dispatcher's image copy for X/Y)."""
    from capstone import CS_ARCH_X86, CS_MODE_32, Cs
    from capstone.x86 import X86_OP_MEM

    sdk, game = _images()
    md = Cs(CS_ARCH_X86, CS_MODE_32)
    md.detail = True
    site = instruction(sdk_site)
    s_ins = next(md.disasm(sdk.bytes(sdk_site, 16), sdk_site))
    g_ins = next(md.disasm(game.bytes(site, 16), site))
    s_d = [op.mem.disp & 0xFFFFFFFF for op in s_ins.operands if op.type == X86_OP_MEM]
    g_d = [op.mem.disp & 0xFFFFFFFF for op in g_ins.operands if op.type == X86_OP_MEM]
    if s_d.count(sdk_disp) != 1 or len(g_d) != len(s_d):
        raise KeyError(f"{sdk_site:#x}: operands {s_d} vs {g_d} do not witness {sdk_disp:#x}")
    return g_d[s_d.index(sdk_disp)]


def same_address(sdk_va, n=0x40):
    """`sdk_va` itself, after verifying the game carries the same bytes at the same address
    (the CRT / MMX helpers at the start of `.text`: pavgb, the divide kernel, memcpy...)."""
    sdk, game = _images()
    if sdk.bytes(sdk_va, n) != game.bytes(sdk_va, n):
        raise KeyError(f"{sdk_va:#x} is not byte-identical at the same address on the game")
    return sdk_va


def startup_op_table():
    """The LET operator tables as each build's own initialiser writes them: a flat run of
    `mov [slot], imm32` stores (SDK `0x45ab74`: nine int operators at `0x7e09f8..`, nine float
    operators at `0x7e0a1c..`). The game run is located through the paired float-table slot and
    the stores pair by order: `{sdk_slot: (game_slot, sdk_fn, game_fn)}`."""
    import re
    import struct

    sdk, game = _images()
    anchor = union_displacement(0x7E0A1C, lambda c: True)

    def run(img, va):
        start = va
        while img.bytes(start - 10, 2) == b"\xc7\x05":
            start -= 10
        out = []
        while img.bytes(start, 2) == b"\xc7\x05":
            slot, imm = struct.unpack("<II", img.bytes(start + 2, 8))
            out.append((slot, imm))
            start += 10
        return out

    s_stores = run(sdk, 0x45AB74)
    hits = [m.start() for m in re.finditer(re.escape(b"\xc7\x05" + struct.pack("<I", anchor)), game.text)]
    if len(hits) != 1:
        raise KeyError(f"{anchor:#x}: {len(hits)} game stores")
    g_stores = run(game, game.text_va + hits[0])
    if len(s_stores) != len(g_stores) or sum(1 for slot, _ in g_stores if slot == anchor) != 1:
        raise KeyError(f"operator tables: {len(s_stores)} SDK stores vs {len(g_stores)} game stores")
    table = {}
    for (s_slot, s_fn), (g_slot, g_fn) in zip(s_stores, g_stores):
        table[s_slot] = (g_slot, s_fn, g_fn)
    return table
