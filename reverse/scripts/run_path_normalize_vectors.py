#!/usr/bin/env python3
"""The ID classifier / path normalizer `0x40ccbc` (RE-EUPHORIA.md §7.1, the CG/CGACT/CGEND ID
argument) run for real on both builds: SDK `0x40ccbc`, game `0x40d00c`.

The compositor harness enters the engine start-up at `0x458cd5`, past the three writes at
`0x458cc1` that mark `.`, `:` and `/` in the path-special table (`0x665ac0`, game `0x667860`);
the suite installs them first and then calls the function through the harness's register
convention (`eax = dst`, `edx = src`, `ecx = base` `W0`, the byte flag at `[esp+4]`): with a
path-special byte in the ID the function takes its full-normalizer branch (`.`, `..`, leading
`:`), otherwise it prefixes the base (`W0/<id>`). The return is 1 for an ID ending in `/`, -1
after the error function (`0x45cb10`, game `0x45eef0`) for a segment starting with a space when
the flag is 0. The ID is never rewritten for backslashes and multi-byte characters are stepped
with the static CP932 length table (`0x5960a0`), so a 0x5c trail byte stays a name byte.

Cases: the edge list below plus, when `--ids <file>` names a hex-per-line ID list, every distinct
ID-slot string of the phase-IV traces (`reverse/scripts/run_p4_replay_oracle.py`); the committed
evidence carries that list. Output `path_normalize_vectors{_game}.tsv`
(`id_hex, flag, dir, out_hex, error`) and `path_normalize_vectors_game_diff.json`.
"""

import argparse
import json
import sys

from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_EAX

GAME = "--game" in sys.argv
if GAME:
    import game_map

    FN = game_map.game_function(0x40CCBC)
    SPECIAL = game_map.displacement(0x40CCBC, 0x665AC0)
    STARTUP = game_map.game_function(0x458CD5)
    ERRORS = {game_map.displacement(0x429F19, a): f"{a:#x}" for a in (0x45CB10,)}
else:
    FN, SPECIAL, STARTUP = 0x40CCBC, 0x665AC0, 0x458CD5
    ERRORS = {0x45CB10: "0x45cb10"}

EDGE = [
    b":/W0/CGS100",
    b"CGS100",
    b"W0/CGS1",
    b":/W0/",
    b"W0/",
    b"CGS1/",
    b"/W0/CGS1",
    b":CGS1",
    b":W0",
    b"./CGS1",
    b"W0/./CGS1",
    b"W0/a/../CGS1",
    b"W0/x/../y/../z",
    b"..",
    b"../x",
    b"W0/../x",
    b"a/..",
    b"a/../",
    b"a/./b",
    b"a/./",
    b"a/.",
    b"W0//CGS1",
    b"//W0/CGS1",
    b"W0/CGS1//",
    b"",
    b" ",
    b"W0/CG 1",
    b"W0/ CGS1",
    b"W0/CG\t1",
    b"W0\\CGS1",
    b"\\W0\\CGS1",
    b"cgsys/\x83\x5c",
    b"cgsys/\x83\x5c/tip",
    b"W0/\x83\x5c/\x81\x40",
    b":/W0/\x8d\x87\x89'\x81F\x98a\x9b@\x81\x02\x93f\x91\xa7",
    b"\x94\x5c",
    b"\x95\x5c",
    b"W0/\x81\x2f",
    b"W0/\x81\x2e",
    b"W0/\x81\x3a",
    b"W0/\x81\x20",
    b"W0/\x81\x81\x5c",
    b"W0/a" + b"/b" * 60,
    b"a//../b",
    b"W0/a/b//..",
    b"W0/a//b",
    b"W0/a/./b/.",
    b"./",
    b"../",
    b"W0/../",
    b"W0/.",
    b"W0/...",
    b"W0/..a",
    b"W0/a..",
    b"://W0/x",
    b":/",
    b":",
    b":/W0//",
    b"W0/ x",
    b"W0/ \x81",
    b"W0/\x81 ",
    b"W0/CG\x81\x20",
]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--game", action="store_true", help="run on game/euphoriaHD.exe")
    ap.add_argument("--ids", help="hex-per-line ID list (the phase-IV trace ID slots)")
    args = ap.parse_args()
    from uc_oracle import BASE_SLOT, Oracle

    o = Oracle()
    dst = o.alloc(0x1000, fill=0)
    base_ptr = o.r32(BASE_SLOT)
    assert o.cstr(base_ptr) == "W0"
    special = bytes(o.u.mem_read(SPECIAL, 256))
    assert [chr(i) for i, b in enumerate(special[:0x80]) if b] == [".", "/", ":"], special[:0x80]
    ids = list(EDGE)
    if args.ids:
        with open(args.ids) as f:
            ids += [bytes.fromhex(line.strip()) for line in f if line.strip()]
    rows = []
    for src in ids:
        for flag in (0, 1):
            src_buf = o.alloc(0x400, fill=0)
            o.u.mem_write(src_buf, src + b"\0")
            o.u.mem_write(dst, b"\0" * 0x1000)
            o.errors = []
            o.e.custom(FN, dst, src_buf, base_ptr, [flag])
            eax = o.u.reg_read(UC_X86_REG_EAX)
            eax = eax - (1 << 32) if eax & 0x80000000 else eax
            out = bytes(o.u.mem_read(dst, 0x400)).split(b"\0")[0]
            after = bytes(o.u.mem_read(src_buf, 0x400)).split(b"\0")[0]
            error = o.errors[0][0] if o.errors else "-"
            assert all(label in ERRORS.values() for label, _ in o.errors), o.errors
            rows.append(
                {
                    "id": src.hex(),
                    "flag": flag,
                    "dir": eax,
                    "out": out.hex(),
                    "src_after": after.hex(),
                    "error": error,
                }
            )
    suffix = "_game" if GAME else ""
    with (EVIDENCE_ROOT / f"path_normalize_vectors{suffix}.tsv").open("w") as f:
        f.write("id_hex\tflag\tdir\tout_hex\tsrc_after_hex\terror\n")
        for r in rows:
            f.write(
                f"{r['id']}\t{r['flag']}\t{r['dir']}\t{r['out']}\t{r['src_after']}\t{r['error']}\n"
            )
    summary = {
        "function": hex(FN),
        "special_table": hex(SPECIAL),
        "startup_entry": hex(STARTUP),
        "cases": len(ids),
        "rows": len(rows),
        "errors": sum(1 for r in rows if r["error"] != "-"),
        "dir_returns": sum(1 for r in rows if r["dir"] == 1),
        "trace_ids": len(ids) - len(EDGE),
    }
    print(json.dumps(summary))
    if GAME:
        sdk = (EVIDENCE_ROOT / "path_normalize_vectors.tsv").read_text().splitlines()[1:]
        mine = (EVIDENCE_ROOT / "path_normalize_vectors_game.tsv").read_text().splitlines()[1:]
        report = {
            "sdk_rows": len(sdk),
            "game_rows": len(mine),
            "identical": sdk == mine,
            "twins": {"function": hex(FN), "special_table": hex(SPECIAL)},
        }
        (EVIDENCE_ROOT / "path_normalize_vectors_game_diff.json").write_text(
            json.dumps(report, indent=1) + "\n"
        )
        print(f"path normalize vectors game vs sdk identical: {sdk == mine}")


if __name__ == "__main__":
    main()
