#!/usr/bin/env python3
from paths import extracted_ysbin, extracted_root
"""The real argument decoder (`0x41ff31`, game `0x420415`) over the real `ysc.ybn` (v474: 104
commands, 925 keywords), called directly so no handler runs:

  every command   : decoded with no arguments and with every keyword given (a string literal for
                    `flag & 1` keywords, an in-range integer literal for the others; `flag & 2`
                    var-reference keywords are omitted and listed) -> decoder return, errors, the
                    decoded `arg_int` / `arg_str` slots
  the 70 commands Euphoria uses (`corpus_coverage_audit.json`), each keyword the corpus uses with
  a range kind: decoded one step below and one step above the runtime range -> the kind's engine
  error code and the decoder's -1

The keyword kinds come from `ysc.ybn` (the port's `ParamDecl.checker`), the runtime ranges from the
engine's own `min` / `max` arrays (`0x5965a0` / `0x596600`) read after the startup init, the check
selection from the jump table `0x56d7bc`:
  kind 1..2: value >= min (0 / 1) -> 0x18a92          kind 3..23: min <= value <= max -> 0x18a88
  kind 24: value + 1 <= 0x1000000 -> 0x18a9c           kind 25: value <= 0xFFFFFF (unsigned) -> 0x18aa6
  kind 26 / 27: value <= window client width / height - 1 -> 0x18a88
  kind 28: 0 <= value <= 3 -> 0x18b64 (negative) / 0x18b5a (>= 4)
`--game` runs the same table through the 2014 decoder (every command number through
`game_map.game_command`). Output `p3_decoder_table_vectors{_game}.json` + `_game_diff.json`.
"""

import json
import struct
import sys
from pathlib import Path

from unicorn import UcError
from unicorn.x86_const import UC_X86_REG_EAX

from common import EVIDENCE_ROOT, WORK_ROOT
from uc_cmd import (
    GAME,
    ARG_INT,
    ARG_STR,
    LVALUE_A,
    LVALUE_B,
    PC,
    RESULT_FLAG,
    CmdHarness,
    write_diff,
)

if GAME:
    import game_map
    from uc_cgact_game import G

    DECODER = G["decoder"]
    KW_SLOTS = G["arg_types"]
    MIN_TABLE = game_map.instruction_displacement(0x420149, 0x5965A0)
    MAX_TABLE = game_map.instruction_displacement(0x42013E, 0x596600)
    JUMP_TABLE = game_map.instruction_displacement(0x4200C8, 0x56D7BC)
    WINDOW = game_map.instruction_displacement(0x4200F1, 0x7E06EC)
else:
    DECODER = 0x41FF31
    KW_SLOTS = 0x660CA0
    MIN_TABLE, MAX_TABLE, JUMP_TABLE, WINDOW = 0x5965A0, 0x596600, 0x56D7BC, 0x7E06EC
SUFFIX = "_game" if GAME else ""
PUSH_I64 = b"\x4c\x08\x00"
ERR_LOW_RANGE, ERR_RANGE, ERR_COLOR2, ERR_COLOR, ERR_WIN_NEG, ERR_WIN_HIGH = (
    0x18A92,
    0x18A88,
    0x18A9C,
    0x18AA6,
    0x18B64,
    0x18B5A,
)


def parse_ysc(path):
    b = Path(path).read_bytes()
    assert b[:4] == b"YSCM", "the decrypted ysc.ybn"
    version, count = struct.unpack_from("<II", b, 4)
    at = 0x10
    commands = []
    for _ in range(count):
        end = b.index(b"\0", at)
        argc = b[end + 1]
        at_arg = end + 2
        args = []
        for _ in range(argc):
            aend = b.index(b"\0", at_arg)
            args.append((b[at_arg:aend].decode("ascii"), b[aend + 1], b[aend + 2]))
            at_arg = aend + 3
        commands.append((b[at:end].decode("ascii"), args))
        at = at_arg
    return version, commands


def decode(h, cmd_id, args, kw_types):
    """Run the real decoder (`eax` = the engine's command number, CG = 1) on the records."""
    recs = bytearray()
    expr = bytearray()
    for kw, raw, vtype in args:
        off = len(expr)
        expr += raw
        recs += struct.pack("<BBBBII", kw, 0, vtype, 0, len(raw), off)
    h.u.mem_write(h.DATA + 0x100, b"\0" * 0x100)
    for kw, typ in kw_types.items():
        h.u.mem_write(h.DATA + 0x100 + kw, bytes([typ]))
    table_id = game_map.game_command(cmd_id) if GAME else cmd_id
    h.e.p32(h.DATA + 0x500 + table_id * 4, h.DATA + 0x100)
    h.e.p32(h.DATA + 0x600 + table_id * 4, h.DATA + 0x200)
    h.u.mem_write(h.DATA + 0x1000, bytes(expr))
    h.u.mem_write(h.DATA + 0x2000, bytes(recs))
    h.e.p32(h.CTX + 0x8018, h.DATA + 0x3000)
    h.e.p32(h.CTX + 0x801C, h.DATA + 0x4000)
    h.e.p32(h.CTX + 0x8020, h.DATA + 0x1000)
    h.u.mem_write(h.DATA + 0x3000, bytes([len(args)]))
    h.e.p32(h.DATA + 0x4000, h.DATA + 0x2000)
    h.e.p32(h.CTX + 0x8010, 0)
    h.e.p32(PC, 0)
    h.u.mem_write(ARG_INT, b"\0" * 0x1000)
    h.u.mem_write(ARG_STR, b"\0" * 0x400)
    h.u.mem_write(LVALUE_A, b"\0" * 0x400)
    h.u.mem_write(LVALUE_B, b"\0" * 0x400)
    h.u.mem_write(RESULT_FLAG, b"\0")
    h.errors = []
    try:
        h.call_reg(DECODER, eax=table_id)
        ret = h.u.reg_read(UC_X86_REG_EAX)
        ret = ret - (1 << 32) if ret & 0x80000000 else ret
    except UcError:
        ret = None
    return ret, [e[1] for e in h.errors]


def slot(h, kw):
    """The decoder assigns argument slots in record order (1-based) and maps kw -> slot."""
    return h.u.mem_read(KW_SLOTS + kw, 1)[0]


def i64(h, kw):
    return struct.unpack("<q", h.u.mem_read(ARG_INT + slot(h, kw) * 8, 8))[0]


def str_ptr(h, kw):
    s = slot(h, kw)
    return h.r32(ARG_STR + s * 4) if s else 0


def str_literal(text):
    """A 0x4d string literal packet: tag, declared length, delimiter, body, delimiter."""
    return b"\x4d" + struct.pack("<H", len(text) + 2) + b'"' + text + b'"'


def expected_error(kind, which):
    if kind in (1, 2):
        return ERR_LOW_RANGE if which == "low" else None
    if 3 <= kind <= 23 or kind in (26, 27):
        return ERR_RANGE
    if kind == 24:
        return ERR_COLOR2 if which == "high" else None
    if kind == 25:
        return ERR_COLOR if which == "high" else None
    if kind == 28:
        return ERR_WIN_NEG if which == "low" else ERR_WIN_HIGH
    return None


def bounds(h, kind):
    """(low, high) test values for a range kind from the engine's own tables; None = unbounded."""
    lo = struct.unpack("<i", h.u.mem_read(MIN_TABLE + kind * 4, 4))[0]
    if kind in (1, 2):
        return (lo - 1, None)
    if 3 <= kind <= 23:
        hi = struct.unpack("<i", h.u.mem_read(MAX_TABLE + kind * 4, 4))[0]
        return (lo - 1, hi + 1)
    if kind == 24:
        return (None, 0x1000000)
    if kind == 25:
        return (-1, 0x1000000)
    if kind == 26:
        return (None, h.r32(h.r32(WINDOW) + 0x0C))
    if kind == 27:
        return (None, h.r32(h.r32(WINDOW) + 0x10))
    if kind == 28:
        return (-1, 4)
    return (None, None)


def in_range(h, kind):
    lo = struct.unpack("<i", h.u.mem_read(MIN_TABLE + kind * 4, 4))[0]
    if kind == 0:
        return 7
    if 3 <= kind <= 23:
        return (
            lo
            if lo > 0
            else min(1, struct.unpack("<i", h.u.mem_read(MAX_TABLE + kind * 4, 4))[0])
        )
    return {1: 0, 2: 1, 24: 0x123456, 25: 0x123456, 26: 0, 27: 0, 28: 0}.get(kind, 0)


def main():
    version, commands = parse_ysc(extracted_ysbin(WORK_ROOT) / "ysc.ybn")
    audit = json.loads((EVIDENCE_ROOT / "corpus_coverage_audit.json").read_text())
    used = audit["commands"]
    h = CmdHarness()
    window = h.alloc(0x20, fill=0)
    h.e.p32(window + 0x0C, 1024)
    h.e.p32(window + 0x10, 768)
    h.e.p32(WINDOW, window)
    jump = [h.r32(JUMP_TABLE + k * 4) for k in range(29)]
    out = {
        "ysc_version": version,
        "command_count": len(commands),
        "keyword_count": sum(len(a) for _, a in commands),
        "jump_table": [hex(x) for x in jump],
        "window_client": [1024, 768],
        "commands": [],
    }
    for cmd_id, (name, args) in enumerate(commands):
        h.u.mem_write(h.DATA + 0x200, b"\0" * 0x100)
        for kw, (_, _, kind) in enumerate(args):
            h.u.mem_write(h.DATA + 0x200 + kw, bytes([kind]))
        entry = {
            "cmd_id": cmd_id,
            "name": name,
            "kw": [[n, f, k] for n, f, k in args],
            "used": name in used,
        }
        ret, errors = decode(h, cmd_id, [], {})
        entry["none"] = {"ret": ret, "errors": errors}
        full, types, skipped = [], {}, []
        for kw, (n, flag, kind) in enumerate(args):
            if flag & 1:
                full.append((kw, str_literal(b"S"), 1))
                types[kw] = 1
            elif flag & 2:
                skipped.append(kw)
            else:
                full.append((kw, PUSH_I64 + struct.pack("<q", in_range(h, kind)), 0))
        ret, errors = decode(h, cmd_id, full, types)
        ints = {}
        strs = {}
        for kw, (n, flag, kind) in enumerate(args):
            if kw in skipped:
                continue
            if flag & 1:
                p = str_ptr(h, kw)
                strs[str(kw)] = h.cstr(p) if p else None
            else:
                ints[str(kw)] = i64(h, kw)
        entry["full"] = {
            "ret": ret,
            "errors": errors,
            "var_ref_skipped": skipped,
            "ints": ints,
            "strs": strs,
        }
        if entry["used"]:
            rng = {}
            used_kws = set(used[name].get("keywords_used", {}))
            for kw, (n, flag, kind) in enumerate(args):
                if flag & 1 or kind == 0:
                    continue
                if used_kws and n not in used_kws and str(kw) not in used_kws:
                    continue
                lo, hi = bounds(h, kind)
                cases = {}
                for which, value in (("low", lo), ("high", hi)):
                    if value is None:
                        continue
                    ret, errors = decode(
                        h, cmd_id, [(kw, PUSH_I64 + struct.pack("<q", value), 0)], {}
                    )
                    cases[which] = {"value": value, "ret": ret, "errors": errors}
                    want = expected_error(kind, which)
                    if want is not None and (name, n) not in SKIP_EXPECT:
                        assert ret == -1 and errors == [want], (
                            name,
                            n,
                            kind,
                            which,
                            value,
                            ret,
                            [hex(e) for e in errors],
                        )
                rng[str(kw)] = {"name": n, "kind": kind, **cases}
            entry["range"] = rng
        out["commands"].append(entry)
    assert out["command_count"] == 104 and out["keyword_count"] == 925
    assert sum(1 for c in out["commands"] if c["used"]) == 70
    for c in out["commands"]:
        assert c["none"] == {"ret": 0, "errors": []}, (c["name"], c["none"])
        assert c["full"]["ret"] == 0 and c["full"]["errors"] == [], (
            c["name"],
            c["full"],
        )
        for kw, (n, flag, kind) in enumerate(c["kw"]):
            if str(kw) in c["full"]["ints"]:
                assert c["full"]["ints"][str(kw)] == in_range(h, kind), (
                    c["name"],
                    n,
                    c["full"]["ints"][str(kw)],
                )
            if str(kw) in c["full"]["strs"]:
                assert c["full"]["strs"][str(kw)] == "S", (c["name"], n)
    from evidence_io import emit_text
    dst = emit_text(f"p3_decoder_table_vectors{SUFFIX}.json", json.dumps(out, indent=1))
    print(
        f"p3 decoder table: {out['command_count']} commands, {out['keyword_count']} keywords, "
        f"{sum(len(c.get('range', {})) for c in out['commands'])} range checks -> {dst}"
    )
    if GAME:
        write_diff(
            "p3_decoder_table_vectors",
            out,
            {
                "decoder": DECODER,
                "min_table": MIN_TABLE,
                "max_table": MAX_TABLE,
                "jump_table": JUMP_TABLE,
                "window": WINDOW,
            },
        )
    return out


SKIP_EXPECT = set()


if __name__ == "__main__":
    main()
