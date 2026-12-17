#!/usr/bin/env python3
"""P2 vectors for the commands Euphoria executes that had no dynamic evidence (RE-GOAL.md phase
III): every corpus keyword set of each command is run through the real decoder and handler on the
SDK and - with `--game` - on game/euphoriaHD.exe. Recorded per case: the return value, the engine
errors (0.474 labels), the engine-global writes (a diff of the globals block), the LET variable
values, and the external boundary - the engine call site and stack arguments at the first call
into an unmodelled subsystem (Win32 IAT slot, COM vtable, media player), where the run stops.

Commands: S_INT / S_FLT / S_STR (static declarations), END, SAVEEND, MOVIEEND, SOUNDEND, YMVEND,
FLASHEND, SOUNDINFO, MOVIE, YMV, MENU, MENUINFO, LABELINFO, CLIPACT, TRAY, FILEACT, ERROR, FLASHINFO,
PRODUCT (2014 only: the game's command 99). Output `p2_remaining_commands{_game}.json` and
`p2_remaining_commands_game_diff.json`."""

import json
import re
import struct
import sys

from unicorn import UcError
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP

from common import EVIDENCE_ROOT, COMMAND_ROOT
from uc_cmd import GAME, CmdHarness, PC, handler_for, write_diff

if GAME:
    import game_map

    GLOBALS = (0x7E4000, 0x7E5000)
    _union = game_map.maps()[2]
    TO_SDK = {int(g, 16): int(k, 16) for k, gs in _union.items() for g in gs}
    _iat = game_map.iat()[1]
    PATH_RESOLVER, LABELS = game_map.game_function(
        0x45646C
    ), game_map.union_displacement(0x7E073C, lambda c: True)
    LABEL_BUCKETS, LABEL_COUNT, LABEL_HASH = (
        game_map.union_displacement(0x789340, lambda c: True),
        game_map.union_displacement(0x7E0738, lambda c: True),
        game_map.call_target(0x454C84, 0x4499C4),
    )
    WIN0 = game_map.union_displacement(0x7E06EC, lambda c: 0x7E4000 <= c < 0x7E5000)
    for _sdk, _game in ((0x7E057C, 0x7E452C), (0x7E0580, 0x7E4530)):
        TO_SDK.setdefault(_game, _sdk)
else:
    GLOBALS = (0x7E0000, 0x7E1000)
    TO_SDK = {}
    import pefile

    from common import SDK_EXE

    _iat = {}
    _pe = pefile.PE(str(SDK_EXE), fast_load=True)
    _pe.parse_data_directories(
        directories=[pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_IMPORT"]]
    )
    for _e in _pe.DIRECTORY_ENTRY_IMPORT:
        for _i in _e.imports:
            if _i.name is not None:
                _iat[_i.address] = (_e.dll.decode().lower(), _i.name.decode())
    PATH_RESOLVER, LABELS, LABEL_BUCKETS, LABEL_COUNT, LABEL_HASH = (
        0x45646C,
        0x7E073C,
        0x789340,
        0x7E0738,
        0x454C84,
    )
    WIN0 = 0x7E06EC
BOOKKEEPING = {PC, PC + 4}
SUFFIX = "_game" if GAME else ""

CASES = [
    ("S_INT", 66, [["0", "0"]]),
    ("S_FLT", 65, [["0", "0"]]),
    ("S_STR", 67, [["0", "0"]]),
    ("END", 12, [[], ["RESTART"]]),
    ("SAVEEND", 70, [[]]),
    ("MOVIEEND", 57, [[]]),
    ("SOUNDEND", 73, [["ID"]]),
    ("YMVEND", 93, [[]]),
    ("FLASHEND", 18, [[]]),
    ("FLASH", 17, [["FILE", "PLAY"]]),
    (
        "SOUNDINFO",
        74,
        [
            ["ID", "PLAY", "LET"],
            ["ID", "TIME", "LET"],
            ["ID", "TOTALTIME", "LET"],
            ["ID", "DATALEFT", "LET"],
            ["ID", "DATARIGHT", "LET"],
            ["ID", "EXIST", "LET"],
        ],
    ),
    ("MOVIE", 56, [["FILE"], ["VOLUME"], ["PLAY"], ["X", "Y", "SX", "SY"]]),
    ("YMV", 92, [["ID", "FRAME"], ["ID", "FILE"]]),
    (
        "MENU",
        48,
        [
            ["ID", "NAME", "Z"],
            ["ID", "NAME", "Z", "CODE"],
            ["ID", "Z", "E"],
            ["ID", "Z", "A"],
            ["ID", "Z", "CHECK"],
        ],
    ),
    (
        "MENUINFO",
        51,
        [
            ["LET", "ID", "A"],
            ["LET", "ID", "NAME"],
            ["LET", "ID", "EXIST"],
            ["LET", "ID", "Z"],
            ["LET", "ID", "E"],
            ["LET", "ID", "CHECK"],
            ["LET", "ID", "CODE"],
        ],
    ),
    ("LABELINFO", 38, [["#", "LET", "EXIST"], ["#", "LET"]]),
    ("CLIPACT", 5, [["TEXT", "SET"], ["TEXT"]]),
    ("TRAY", 83, [["E", "NAME", "ID", "MENUID"], ["E"]]),
    (
        "FILEACT",
        15,
        [
            ["FILE"],
            ["FILE", "FILE2", "COPY"],
            ["FILE", "DELETE"],
            ["FILE", "CREATE"],
            ["FILE", "FOLDER"],
            ["FILE", "EXEC"],
            ["FILE", "EXEC2"],
            ["FILE", "PARAM"],
            ["FILE", "CGCASH"],
            ["FILE", "SOUNDCASH"],
            ["FILE", "ID", "JPG"],
            ["FILE", "ID", "PNG"],
            ["FILE", "ID", "BMP"],
        ],
    ),
    ("ERROR", 13, [["COM_CG"], ["NO"], ["SET"], ["COM_CGACT"], ["COM_CLIPACT"]]),
    (
        "FLASHINFO",
        19,
        [
            ["PLAY", "LET"],
            ["X", "LET"],
            ["FRAME", "LET"],
            ["TOTALFRAME", "LET"],
            ["VAR", "LET"],
        ],
    ),
    ("PRODUCT", 99, [["COM", "LET"], ["COM", "LET", "PINT"], ["COM", "LET", "PSTR"]]),
    (
        "SYSTEMINFO",
        77,
        [
            ["NO", "LET", "SCRIPTNUM"],
            ["NO", "LET", "TEXTNUM"],
            ["LET", "SCRIPTFILE"],
        ],
    ),
]
STR_KEYWORDS = {"FILE", "FILE2", "NAME", "TEXT", "PARAM", "PSTR", "COM", "#"}
STR_OVERRIDES = {"CLIPACT": {"SET"}}
STR_LET = {"SYSTEMINFO": {"SCRIPTFILE"}}
LET_LIKE = {
    "LET",
    "EXIST",
    "PLAY",
    "TIME",
    "TOTALTIME",
    "DATALEFT",
    "DATARIGHT",
    "A",
    "Z",
    "E",
    "CHECK",
    "CODE",
    "PINT",
    "FRAME",
    "TOTALFRAME",
    "VAR",
}
KW_LAYOUT = {}


def load_layout():
    for line in (
        (COMMAND_ROOT / "YSC-GAME-0474.txt")
        .read_text(encoding="utf-8", errors="replace")
        .splitlines()
    ):
        m = re.match(r"\s*(\d+)\s+([A-Z_0-9]+)\s+\(\s*\d+\)\s*(.*)$", line)
        if m:
            KW_LAYOUT.setdefault(
                m.group(2),
                {
                    k.split(":")[1]: int(k.split(":")[0])
                    for k in m.group(3).split()
                    if ":" in k
                },
            )


class RemainingHarness(CmdHarness):
    """The command harness with the external boundary recorded: the first unmapped access (a Win32
    IAT slot's imported address, a COM vtable, a media player object) stops the run and records
    the engine's return address and the stack arguments instead of raising."""

    def __init__(self):
        super().__init__()
        self._hook_addresses((PATH_RESOLVER,))
        self.fault = None
        name = self.alloc(16, fill=0)
        self.u.mem_write(name, b"LBL\0")
        self.e.custom(LABEL_HASH, name, 3, 0, [])
        h = self.u.reg_read(UC_X86_REG_EAX)
        table, rec = self.DATA + 0x26000, self.DATA + 0x26100
        self.e.p32(LABELS, table)
        self.e.p32(table, rec)
        self.e.p32(LABEL_BUCKETS + (h >> 24) * 4, 0)
        self.e.p32(LABEL_COUNT, 1)
        self.e.p32(rec + 0, name)
        self.e.p32(rec + 4, h)
        self.e.p32(rec + 8, 0x4000)
        self.u.mem_write(rec + 0xC, struct.pack("<H", 2))

    def _hook_code(self, u, a, size, ud):
        if a == PATH_RESOLVER:
            self._ret(0)
            return
        super()._hook_code(u, a, size, ud)

    def _hook_unmapped(self, u, t, a, sz, v, ud):
        esp = u.reg_read(UC_X86_REG_ESP)
        eip = u.reg_read(UC_X86_REG_EIP)
        ret = self.r32(esp)
        self.fault = {
            "type": {19: "read", 20: "write", 21: "fetch"}.get(t, str(t)),
            "addr": hex(a),
            "eip": hex(eip),
            "return_address": hex(ret),
            "stack": [hex(self.r32(esp + 4 + 4 * i)) for i in range(6)],
        }
        return False

    def globals_snapshot(self):
        return bytes(self.u.mem_read(GLOBALS[0], GLOBALS[1] - GLOBALS[0]))

    def global_diff(self, before):
        """Engine-global writes with 0.474 addresses (the game's pair through the operand union;
        an unpaired game address stays as is and shows up as a difference)."""
        after = bytes(self.u.mem_read(GLOBALS[0], GLOBALS[1] - GLOBALS[0]))
        out = []
        for i in range(0, len(before), 4):
            b, a = struct.unpack("<I", before[i : i + 4]), struct.unpack(
                "<I", after[i : i + 4]
            )
            if a != b and GLOBALS[0] + i not in BOOKKEEPING:
                out.append(
                    {
                        "addr": hex(TO_SDK.get(GLOBALS[0] + i, GLOBALS[0] + i)),
                        "old": b,
                        "new": a,
                    }
                )
        return out

    def external_record(self, name):
        """The boundary in build-independent terms: the import (dll!name) behind an unmapped
        fetch, the call site's offset inside the handler, and the stack arguments with heap
        pointers reduced to "ptr"."""
        f = self.fault
        if f is None:
            return None
        slot = next(
            (
                k
                for k, v in _iat.items()
                if bytes(self.u.mem_read(k, 4)) == struct.pack("<I", int(f["addr"], 16))
            ),
            None,
        )
        imp = f"{_iat[slot][0]}!{_iat[slot][1]}" if slot is not None else None
        kind = (
            "import"
            if imp
            else ("object" if int(f["addr"], 16) < 0x1000 else "unmodelled")
        )
        args = [
            ("ptr" if 0x100000 <= int(x, 16) < 0x2000000 else int(x, 16))
            for x in f["stack"]
        ]
        return {
            "kind": kind,
            "import": imp,
            "fault": f["type"],
            "site_offset": (
                int(f["return_address"], 16) - HANDLERS[name]
                if int(f["return_address"], 16) > 0x400000
                else None
            ),
            "args": args,
        }


def build_args(h, name, layout, kws, strings=()):
    """Records for one keyword set: strings, ints, variables (LET targets) by keyword name."""
    args, types = [], {}
    var_slots = {}
    positional = 0
    for kw in kws:
        idx = int(kw) if kw.isdigit() else layout[kw]
        if kw.isdigit():
            if positional == 0:
                h.decl_var(1500, 1, dims=(), init=[-999])
                var_slots["0"] = 1500
                args.append((idx, h.pkt_var(1500), 0, 0))
            else:
                args.append((idx, h.pkt_int(5)))
            positional += 1
            continue
        if kw == "#":
            types[idx] = 1
            args.append((idx, h.pkt_str("LBL"), 0, 1))
        elif kw in STR_KEYWORDS or kw in strings:
            types[idx] = 1
            args.append((idx, h.pkt_str("test"), 0, 1))
        elif kw in LET_LIKE and kw in STR_LET.get(name, ()):
            slot = 1500 + len(var_slots)
            h.decl_var(slot, 3, dims=(), init=[b""])
            var_slots[kw] = slot
            args.append((idx, h.pkt_var(slot), 0, 0))
        elif kw in LET_LIKE:
            slot = 1500 + len(var_slots)
            h.decl_var(slot, 1, dims=(), init=[-999])
            var_slots[kw] = slot
            args.append((idx, h.pkt_var(slot), 0, 0))
        else:
            args.append((idx, h.pkt_int(1)))
    return args, types, var_slots


def main():
    load_layout()
    out = {}
    for name, listed_cmd, kw_sets in CASES:
        cmd = CMD_IDS.get(name, listed_cmd)
        if name not in HANDLERS:
            out[name] = {
                "skipped": f"2014-only command (the game table's appended command {listed_cmd})"
            }
            continue
        res = {}
        for kws in kw_sets:
            h = RemainingHarness()
            args, types, var_slots = build_args(
                h, name, KW_LAYOUT[name], kws, STR_OVERRIDES.get(name, ())
            )
            if name == "FLASH":
                win = h.alloc(0x400, fill=0)
                h.e.p32(WIN0, win)
                h.e.p32(win + 0xC, 1024)
                h.e.p32(win + 0x10, 768)
            before = h.globals_snapshot()
            try:
                r = h.run_handler(HANDLERS[name], cmd, args, kw_types=types)
            except UcError:
                assert h.fault, "fault without a recorded boundary"
                r = None
            diff = h.global_diff(before)
            values = {
                kw: (
                    h.read_var(slot)["values"][0].decode("cp932", "replace")
                    if isinstance(h.read_var(slot)["values"][0], bytes)
                    else h.read_var(slot)["values"][0]
                )
                for kw, slot in var_slots.items()
            }
            res["+".join(kws) or "(none)"] = {
                "ret": r,
                "errors": [list(e) for e in h.errors],
                "command_counter": h.r32(PC + 4),
                "global_writes": diff,
                "global_write_count": len(diff),
                "vars": values,
                "external": h.external_record(name),
            }
        out[name] = res
        print(name, json.dumps(res)[:400])
    dst = EVIDENCE_ROOT / f"p2_remaining_commands{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    if GAME:
        write_diff(
            "p2_remaining_commands", out, {n.lower(): HANDLERS[n] for n in HANDLERS}
        )
    print(f"p2 remaining commands: {len(out)} commands -> {dst}")


def named_table():
    """`{command: (handler-table cmd_id, SDK handler)}` from `commands/TABLE-B-NAMED.txt`: the
    startup handler table by slot. The YSC-GAME list numbers SYSTEMINFO (77) and the compile-time
    directives too, so from TASK on the SDK slot is one below the list number; the addresses and
    the keyword-table indices come from the table, never from the list."""
    out = {}
    for line in (COMMAND_ROOT / "TABLE-B-NAMED.txt").read_text().splitlines()[1:]:
        parts = line.split("\t")
        if len(parts) >= 5 and parts[4].startswith("0x") and int(parts[4], 16):
            out[parts[2]] = (int(parts[0]), int(parts[4], 16))
    return out


NAMED = named_table()
SDK_HANDLERS = {name: handler for name, (_, handler) in NAMED.items()}
CMD_IDS = {name: cmd for name, (cmd, _) in NAMED.items()}
if GAME:
    HANDLERS = {n: handler_for(a) for n, a in SDK_HANDLERS.items()}
    extra = dict(game_map.handler_slots()[1])
    HANDLERS["PRODUCT"] = extra[99]
    HANDLERS["SYSTEMINFO"] = extra[77]
    for _site, _sdk in (
        (0x443BA6, 0x7E050C),
        (0x443BE6, 0x7E0510),
        (0x443C26, 0x7E0514),
        (0x443C66, 0x7E0518),
    ):
        TO_SDK.setdefault(game_map.instruction_displacement(_site, _sdk), _sdk)
else:
    HANDLERS = dict(SDK_HANDLERS)

if __name__ == "__main__":
    main()
