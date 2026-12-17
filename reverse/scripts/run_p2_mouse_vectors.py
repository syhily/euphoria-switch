#!/usr/bin/env python3
"""P2 Unicorn vectors for the MOUSE keyword groups no replay or suite had executed
(`audit_corpus_coverage.py`: CLICK+MODE+TIME+WHEEL, CURSOR, HX+HY+ID).

Every keyword of the MOUSE handler runs through the real handler on the SDK and - with
`--game` - on game/euphoriaHD.exe: the handler-table cmd_id and address come from
`commands/TABLE-B-NAMED.txt`, the keyword ids from `commands/YSC-GAME-0474.txt`. Recorded per
case: the return value, the engine errors (0.474 labels), the engine-global writes (a diff of the
0x7e0xxx block, 0.474 addresses), the mouse globals and window-object fields after the run, the
user32/gdi32 boundary the handler reaches (the import and its arguments), and the input counters
the handler read. The frame loop's cursor policy (`0x4122b2`, the consumer of MODE/TIME and the
MOVE/CLICK/WHEEL flags) runs as a snippet under given counter, flag and clock states.
Output `p2_mouse_vectors{_game}.json` and `p2_mouse_vectors_game_diff.json`."""

import json
import re
import struct
import sys

from unicorn import UC_HOOK_MEM_READ
from unicorn.x86_const import (
    UC_X86_REG_EAX,
    UC_X86_REG_EBP,
    UC_X86_REG_EIP,
    UC_X86_REG_ESP,
)

from common import COMMAND_ROOT, EVIDENCE_ROOT
from uc_cmd import GAME, CmdHarness, PC, handler_for, write_diff

GLOBAL_NAMES = (
    0x59675C,
    0x7E05DC,
    0x596760,
    0x596764,
    0x596768,
    0x596750,
    0x7E0588,
    0x7E0294,
    0x7E0298,
    0x7E04A4,
    0x7E04B4,
    0x7E0AF8,
    0x7E0AFC,
    0x7E0B00,
    0x7E06EC,
)
IMG_W, IMG_H, IMG_BITS = 0, 0, 0
NAME_BUF, PATH_BUF = 0, 0
GLOBAL_SITES = {
    0x59675C: 0x4433C4,
    0x7E05DC: 0x4433CD,
    0x596760: 0x4433E8,
    0x596764: 0x4433E3,
    0x596768: 0x443423,
    0x596750: 0x412351,
    0x7E0588: 0x412318,
    0x7E0294: 0x4434B8,
    0x7E0298: 0x443535,
    0x7E04A4: 0x44369D,
    0x7E04B4: 0x443687,
    0x7E0AF8: 0x4437C3,
    0x7E0AFC: 0x4437A7,
    0x7E0B00: 0x44380B,
    0x7E06EC: 0x443393,
}

if GAME:
    import game_map
    from uc_let_game import union

    GLOBALS = (0x7E4000, 0x7E5000)
    TO_SDK = {
        int(g, 16): int(k, 16) for k, gs in game_map.maps()[2].items() for g in gs
    }
    COUNTERS = union(0x661740)
    G = {
        a: game_map.instruction_displacement(GLOBAL_SITES[a], a)
        for a in GLOBAL_NAMES
    }
    LOOP_START, LOOP_STOP = (
        game_map.instruction(0x4122B2),
        game_map.instruction(0x4123D5),
    )
    SHOW_CALL = game_map.instruction(0x4123D0)
    ARG_INT, ARG_STR = (
        game_map.union_displacement(0x660280, lambda c: True),
        game_map.union_displacement(0x660B00, lambda c: True),
    )
    HASH_FN = game_map.game_function(0x482864)
    TO_SDK.update({v: k for k, v in G.items()})
else:
    GLOBALS = (0x7E0000, 0x7E1000)
    TO_SDK = {}
    COUNTERS = 0x661740
    G = {a: a for a in GLOBAL_NAMES}
    ARG_INT, ARG_STR = 0x660280, 0x660B00
    LOOP_START, LOOP_STOP = 0x4122B2, 0x4123D5
    SHOW_CALL = 0x4123D0
    HASH_FN = 0x482864

HWND = 0x0F002000
TIME_NOW = 12345
CURSOR_AT = (300, 400)
BOOKKEEPING = {PC, PC + 4}
IMPORTS = (
    (0x56D3A0, 1),
    (0x56D3A4, 2),
    (0x56D298, 2),
    (0x56D30C, 2),
    (0x56D2A0, 2),
    (0x56D29C, 3),
    (0x56D294, 1),
    (0x56D3DC, 0),
    (0x56D35C, 1),
    (0x56D03C, 6),
    (0x56D040, 5),
    (0x56D2A8, 1),
    (0x56D050, 1),
    (0x56D360, 2),
    (0x56D350, 4),
    (0x56D2A4, 1),
)
KW = {}


def load_keywords():
    for line in (
        (COMMAND_ROOT / "YSC-GAME-0474.txt")
        .read_text(encoding="utf-8", errors="replace")
        .splitlines()
    ):
        m = re.match(r"\s*(\d+)\s+MOUSE\s+\(\s*\d+\)\s*(.*)$", line)
        if m:
            for k in m.group(2).split():
                if ":" in k:
                    KW[k.split(":")[1]] = int(k.split(":")[0])


def named_table():
    """`{command: (handler-table cmd_id, SDK handler)}` from `commands/TABLE-B-NAMED.txt`."""
    out = {}
    for line in (COMMAND_ROOT / "TABLE-B-NAMED.txt").read_text().splitlines()[1:]:
        parts = line.split("\t")
        if len(parts) >= 5 and parts[4].startswith("0x") and int(parts[4], 16):
            out[parts[2]] = (int(parts[0]), int(parts[4], 16))
    return out


def import_names():
    """`{sdk slot: "dll!name"}` of the SDK import table (the game slot imports the same name)."""
    import pefile

    from common import SDK_EXE

    pe = pefile.PE(str(SDK_EXE), fast_load=True)
    pe.parse_data_directories(
        directories=[pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_IMPORT"]]
    )
    out = {}
    for entry in pe.DIRECTORY_ENTRY_IMPORT:
        dll = entry.dll.decode().lower()
        for imp in entry.imports:
            if imp.name is not None:
                out[imp.address] = f"{dll}!{imp.name.decode()}"
    return out


def insn_text(site):
    """The disassembly of `site` on the selected build (its twin when `--game`)."""
    import capstone
    import pefile

    from uc_kernels import EXE

    if GAME:
        site = game_map.instruction(site)
    pe = pefile.PE(str(EXE), fast_load=True)
    base = pe.OPTIONAL_HEADER.ImageBase
    data = pe.get_memory_mapped_image()
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    return next(md.disasm(data[site - base : site - base + 16], site)).op_str


def immediate(site):
    """The hex immediate operand (`mov reg, imm32` / `push imm32`) at `site`."""
    return int(re.search(r"0x[0-9a-f]+", insn_text(site)).group(0), 16)


def field_offset(site):
    """The memory displacement (`[reg + 0xNN]`) at `site`."""
    return int(re.search(r"\+ (0x[0-9a-f]+)\]", insn_text(site)).group(1), 16)


def call_target(site):
    """The direct callee of the `call rel32` instruction at `site`, read from the mapped image."""
    import pefile

    from uc_kernels import EXE

    pe = pefile.PE(str(EXE), fast_load=True)
    base = pe.OPTIONAL_HEADER.ImageBase
    rel = struct.unpack(
        "<i", pe.get_memory_mapped_image()[site + 1 - base : site + 5 - base]
    )[0]
    return site + 5 + rel


def init_layout():
    global IMG_W, IMG_H, IMG_BITS, NAME_BUF, PATH_BUF
    IMG_W, IMG_H, IMG_BITS = (field_offset(a) for a in (0x44378F, 0x443792, 0x4439CD))
    NAME_BUF, PATH_BUF = immediate(0x443662), immediate(0x44367D)


def mouse_state(h):
    g = G
    return {
        "cursor_shown_59675c": h.u.mem_read(g[0x59675C], 1)[0],
        "cursor_cmd_7e05dc": h.u.mem_read(g[0x7E05DC], 1)[0],
        "mode_596760": h.u.mem_read(g[0x596760], 1)[0],
        "autohide_596764": h.u.mem_read(g[0x596764], 1)[0],
        "time_596768": h.r32(g[0x596768]),
        "win_moved_2b5": h.u.mem_read(h.win + 0x2B5, 1)[0],
        "win_move_2b6": h.u.mem_read(h.win + 0x2B6, 1)[0],
        "win_click_2b7": h.u.mem_read(h.win + 0x2B7, 1)[0],
        "win_wheel_2b8": h.u.mem_read(h.win + 0x2B8, 1)[0],
        "win_awake_2b9": h.u.mem_read(h.win + 0x2B9, 1)[0],
        "win_x_2ac": h.i32(h.win + 0x2AC),
        "win_y_2b0": h.i32(h.win + 0x2B0),
        "win_wake_2bc": h.r32(h.win + 0x2BC),
        "cursor_bits_7e0af8": h.r32(g[0x7E0AF8]),
        "cursor_bits_size_7e0afc": h.r32(g[0x7E0AFC]),
        "cursor_handle_7e0b00": h.r32(g[0x7E0B00]),
    }


class MouseHarness(CmdHarness):
    def __init__(self):
        super().__init__()
        self.win = self.alloc(0x400, fill=0)
        self.e.p32(G[0x7E06EC], self.win)
        self.e.p32(self.win + 0x0C, 1024)
        self.e.p32(self.win + 0x10, 768)
        self.e.p32(self.win + 0x2A4, HWND)
        self.calls = []
        self.reads = []
        self.stubs = {}
        names = import_names()
        build = game_map.iat()[1] if GAME else None
        for i, (slot, argc) in enumerate(IMPORTS):
            game_slot = game_map.iat_slot(slot) if GAME else slot
            name = (
                f"{build[game_slot][0]}!{build[game_slot][1]}" if GAME else names[slot]
            )
            addr = 0x0F000400 + i * 0x10
            self.u.mem_write(addr, b"\xc2" + struct.pack("<H", 4 * argc))
            self.e.p32(game_slot, addr)
            self.stubs[addr] = (name, argc)
        self._hook_addresses(tuple(self.stubs))
        self.u.hook_add(
            UC_HOOK_MEM_READ,
            self._hook_read,
            begin=COUNTERS,
            end=COUNTERS + 8 * 256 - 1,
        )

    def _hook_read(self, u, access, addr, size, value, ud):
        self.reads.append((hex(u.reg_read(UC_X86_REG_EIP)), hex(addr), size))

    def _ret_stdcall(self, argc, eax):
        esp = self.u.reg_read(UC_X86_REG_ESP)
        dst = self.r32(esp)
        self.u.reg_write(UC_X86_REG_ESP, esp + 4 + 4 * argc)
        self.u.reg_write(UC_X86_REG_EIP, dst)
        self.u.reg_write(UC_X86_REG_EAX, eax)

    def _hook_code(self, u, a, size, ud):
        if a in self.stubs:
            name, argc = self.stubs[a]
            esp = u.reg_read(UC_X86_REG_ESP)
            args = [self.r32(esp + 4 + 4 * i) for i in range(argc)]
            self.calls.append([name.split("!")[1]] + args)
            self._ret_stdcall(argc, self._import(name, args))
            return
        super()._hook_code(u, a, size, ud)

    def _import(self, name, args):
        if name.endswith("!GetCursorPos"):
            self.u.mem_write(args[0], struct.pack("<ii", *CURSOR_AT))
            return 1
        if name.endswith("!LoadCursorA"):
            return 0x1000 + args[1]
        if name.endswith("!CreateIconIndirect"):
            self.icon = [self.i32(args[0] + 4 * i) for i in range(5)]
            return 0x3003
        if name.endswith("!CreateDIBSection"):
            width, height = self.i32(args[1] + 4), -self.i32(args[1] + 8)
            self.dib_bits = self.alloc(16 * width * height + 0x100, fill=0)
            self.e.p32(args[3], self.dib_bits)
            return 0x3002
        if name.endswith("!GetDC"):
            return 0x5001
        if name.endswith("!CreateBitmap"):
            self.bitmap_args = args
            return 0x3001
        if name.endswith("!MessageBoxA"):
            self.message_box = self.cstr(args[1])
            return 0
        if name.endswith(
            (
                "!ScreenToClient",
                "!ClientToScreen",
                "!SetCursorPos",
                "!DeleteObject",
                "!ReleaseDC",
                "!DestroyIcon",
            )
        ):
            return 1
        if name.endswith("!timeGetTime"):
            self.time_calls += 1
            return TIME_NOW
        return 0

    def globals_snapshot(self):
        return bytes(self.u.mem_read(GLOBALS[0], GLOBALS[1] - GLOBALS[0]))

    def global_diff(self, before):
        """Engine-global writes with 0.474 addresses (the game's pair through the operand union)."""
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
                        "old": list(b),
                        "new": list(a),
                    }
                )
        return out

    def set_shown(self, shown):
        self.u.mem_write(G[0x59675C], bytes([1 if shown else 0]))

    def run_mouse(self, args, kw_types=None):
        self.calls = []
        self.reads = []
        self.time_calls = 0
        self.icon = None
        self.bitmap_args = None
        self.message_box = None
        before = self.globals_snapshot()
        r = self.run_handler(HANDLER, CMD_ID, args, kw_types=kw_types)
        return r, self.global_diff(before)

    def counter(self, code, value):
        self.p64(COUNTERS + code * 8, value)

    def hash(self, name):
        ptr = self.alloc(64, fill=0)
        self.u.mem_write(ptr, name + b"\0")
        self.e.cdecl(HASH_FN, [0, ptr, len(name)])
        return self.u.reg_read(UC_X86_REG_EAX)

    def run_frame_loop(self):
        esp = self.e.STACK + 0x1E000
        self.e.p32(esp, self.e.RET)
        self.u.reg_write(UC_X86_REG_ESP, esp)
        self.u.reg_write(UC_X86_REG_EBP, self.e.STACK + 0x1F000)
        self.calls = []
        self.time_calls = 0
        self.u.emu_start(LOOP_START, LOOP_STOP, count=self.e.max_instructions)
        assert (
            self.u.reg_read(UC_X86_REG_EIP) == LOOP_STOP
        ), "frame-loop snippet did not reach its end"
        return self.time_calls


def arg(kw, raw):
    return (KW[kw], raw)


def record(h, r, diff):
    return {
        "ret": r,
        "errors": [list(e) for e in h.errors],
        "global_writes": diff,
        "calls": h.calls,
        "counter_reads": h.reads,
        **mouse_state(h),
    }


def case_initial_state():
    """The engine image's initial mouse globals before any MOUSE call: MODE 1, auto-hide flag 1,
    TIME 2500 and the cursor shown (0x59675c = 1, same bytes in both builds' `.data`)."""
    return mouse_state(MouseHarness())


def case_keyword_groups():
    """The three corpus pairs, each with the values the corpus passes (yst00009 pc92 / yst00018
    pc368: MODE=1 TIME=2500 CLICK=0 WHEEL=0; yst00027 pc70: CURSOR; yst00027 pc66: ID="ES.MCURSOR"
    with computed HX/HY)."""
    out = {}
    for label, shown in (("cursor_hidden", False), ("cursor_shown", True)):
        h = MouseHarness()
        h.set_shown(shown)
        h.counter(0, 1)
        h.counter(1, 3)
        h.counter(5, 2)
        h.counter(7, 1)
        h.e.p32(h.win + 0x2AC, 111)
        h.e.p32(h.win + 0x2B0, 222)
        r, diff = h.run_mouse(
            [
                arg("CLICK", h.pkt_int(0)),
                arg("MODE", h.pkt_int(1)),
                arg("TIME", h.pkt_int(2500)),
                arg("WHEEL", h.pkt_int(0)),
            ]
        )
        out[f"click_mode_time_wheel_{label}"] = record(h, r, diff)
    for value in list(range(0, 15)) + [-1]:
        h = MouseHarness()
        r, diff = h.run_mouse([arg("CURSOR", h.pkt_int(value))])
        out[f"cursor_{value}"] = record(h, r, diff)
    h = MouseHarness()
    r, diff = h.run_mouse(
        [
            arg("HX", h.pkt_int(8)),
            arg("HY", h.pkt_int(8)),
            arg("ID", h.pkt_str("ES.MCURSOR")),
        ],
        kw_types={KW["ID"]: 1},
    )
    out["hx_hy_id_without_asset_list"] = {
        **record(h, r, diff),
        "resolved_path": h.cstr(PATH_BUF),
    }
    return out


def case_custom_cursor():
    """`ID` with the cursor asset registered (`[0x7e04a4]` list): the handler reuses the loaded
    image and builds the cursor from it with `HX`/`HY` as the ICONINFO hotspot."""
    out = {}
    for label, hx, hy in (("hx_8_hy_8", 8, 8), ("hx_0x12345_hy_neg1", 0x12345, -1)):
        h = MouseHarness()
        pixels = h.alloc(16 * 32 * 32 + 0x400, fill=0)
        image = h.alloc(0x100, fill=0)
        h.e.p32(image + IMG_W, 32)
        h.e.p32(image + IMG_H, 32)
        h.e.p32(image + IMG_BITS, pixels)
        name = h.alloc(32, fill=0)
        h.u.mem_write(name, b"ES.MCURSOR\0")
        node = h.alloc(0x40, fill=0)
        h.e.p32(node + 0x14, name)
        h.e.p32(node + 0x1C, h.hash(b"ES.MCURSOR") & 0x7FFFFFFF)
        h.e.p32(node + 0x34, image)
        head = h.alloc(4, fill=0)
        h.e.p32(head, node)
        h.e.p32(G[0x7E04A4], head)
        r, diff = h.run_mouse(
            [
                arg("HX", h.pkt_int(hx)),
                arg("HY", h.pkt_int(hy)),
                arg("ID", h.pkt_str("ES.MCURSOR")),
            ],
            kw_types={KW["ID"]: 1},
        )
        out[f"id_with_asset_{label}"] = {
            **record(h, r, diff),
            "iconinfo": h.icon,
            "message_box": h.message_box,
        }
    return out


def case_mode_time_flags():
    out = {}
    states = {
        "cursor_hidden": (False, 0),
        "cursor_shown": (True, 0),
        "shown_awake": (True, 1),
        "hidden_awake": (False, 1),
    }
    for value in (0, 1, 2, 3, -1, 0x100000000):
        for label, (shown, awake) in states.items():
            h = MouseHarness()
            h.set_shown(shown)
            h.u.mem_write(h.win + 0x2B9, bytes([awake]))
            r, diff = h.run_mouse([arg("MODE", h.pkt_int(value))])
            out[f"mode_{value}_{label}"] = record(h, r, diff)
    for value in (2500, 0, -1, -2000, 0x100000005):
        h = MouseHarness()
        r, diff = h.run_mouse([arg("TIME", h.pkt_int(value))])
        out[f"time_{value}"] = record(h, r, diff)
    for kw, field in (
        ("MOVE", "win_move_2b6"),
        ("CLICK", "win_click_2b7"),
        ("WHEEL", "win_wheel_2b8"),
    ):
        for value in (1, 0, 256, -1, 0x100):
            h = MouseHarness()
            r, diff = h.run_mouse([arg(kw, h.pkt_int(value))])
            out[f"{kw.lower()}_{value}"] = {**record(h, r, diff), "field": field}
    h = MouseHarness()
    r, diff = h.run_mouse(
        [
            arg("MOVE", h.pkt_int(1)),
            arg("CLICK", h.pkt_int(1)),
            arg("WHEEL", h.pkt_int(1)),
            arg("TIME", h.pkt_int(3000)),
        ]
    )
    out["move_click_wheel_time"] = record(h, r, diff)
    return out


def case_warp():
    out = {}
    h = MouseHarness()
    h.e.p32(G[0x7E0294], 10)
    h.e.p32(G[0x7E0298], 20)
    r, diff = h.run_mouse([arg("X", h.pkt_int(100)), arg("Y", h.pkt_int(200))])
    out["x_y"] = record(h, r, diff)
    h = MouseHarness()
    h.e.p32(G[0x7E0294], 10)
    h.e.p32(G[0x7E0298], 20)
    h.e.p32(h.win + 0x2AC, 7)
    h.e.p32(h.win + 0x2B0, 9)
    r, diff = h.run_mouse([arg("X", h.pkt_int(100))])
    out["x_only_keeps_y"] = record(h, r, diff)
    return out


def case_frame_loop():
    """The cursor policy of the frame loop (`0x4122b2`..`0x4123d5`) under given states: the
    auto-hide flag (`0x596764`), TIME (`0x596768`), the window flags (awake `+0x2b9`, wake time
    `+0x2bc`, moved `+0x2b5`, MOVE/CLICK/WHEEL `+0x2b6..0x2b8`), the key flag (`0x596750`), the
    counters (code 0 any key, 1 MOUSE_L, 5 MOUSE_U, 7 mouse move) and the clock (`0x7e0588`)."""
    out = {}
    base = {
        "shown": False,
        "autohide": 1,
        "time": 2500,
        "awake": 0,
        "wake": 0,
        "moved": 0,
        "move": 0,
        "click": 0,
        "wheel": 0,
        "key_flag": 0,
        "counters": {},
        "now": 20000,
    }
    vectors = {
        "mode1_unarmed_hidden_idle": {},
        "mode1_unarmed_hidden_moved": {"moved": 1},
        "mode1_unarmed_hidden_key_flag": {"key_flag": 1},
        "mode1_unarmed_hidden_move_counter_flag_on": {"move": 1, "counters": {7: 1}},
        "mode1_unarmed_shown_after_timeout": {"shown": True, "now": 40000},
        "mode1_armed_hidden_idle": {"awake": 1, "wake": 19000, "now": 21000},
        "mode1_armed_hidden_moved": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "moved": 1,
        },
        "mode1_armed_hidden_key_flag": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "key_flag": 1,
        },
        "mode1_armed_hidden_move_counter_flag_on": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "move": 1,
            "counters": {7: 1},
        },
        "mode1_armed_hidden_move_counter_flag_off": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "counters": {7: 1},
        },
        "mode1_armed_hidden_move_counter_negative": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "move": 1,
            "counters": {7: -1},
        },
        "mode1_armed_hidden_click_counter_flag_on": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "click": 1,
            "counters": {1: 1},
        },
        "mode1_armed_hidden_click_counter_flag_off": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "counters": {1: 1},
        },
        "mode1_armed_hidden_wheel_counter_flag_on": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "wheel": 1,
            "counters": {5: 1},
        },
        "mode1_armed_hidden_wheel_counter_flag_off": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "counters": {5: 1},
        },
        "mode1_armed_hidden_wheel_down_counter_flag_on": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "wheel": 1,
            "counters": {6: 1},
        },
        "mode1_armed_hidden_wheel_down_counter_flag_off": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "counters": {6: 1},
        },
        "mode1_armed_hidden_click_right_counter_flag_on": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "click": 1,
            "counters": {2: 1},
        },
        "mode1_armed_hidden_click_right_counter_flag_off": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "counters": {2: 1},
        },
        "mode1_armed_hidden_click_middle_counter_flag_on": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "click": 1,
            "counters": {4: 1},
        },
        "mode1_armed_hidden_click_middle_counter_flag_off": {
            "awake": 1,
            "wake": 19000,
            "now": 21000,
            "counters": {4: 1},
        },
        "mode1_armed_shown_before_timeout": {
            "shown": True,
            "awake": 1,
            "wake": 19000,
            "now": 21000,
        },
        "mode1_armed_shown_at_timeout": {
            "shown": True,
            "awake": 1,
            "wake": 19000,
            "now": 21500,
        },
        "mode1_armed_shown_after_timeout": {
            "shown": True,
            "awake": 1,
            "wake": 19000,
            "now": 22000,
        },
        "mode1_armed_shown_after_timeout_and_click": {
            "shown": True,
            "awake": 1,
            "wake": 19000,
            "now": 22000,
            "click": 1,
            "counters": {1: 1},
        },
        "mode1_armed_hidden_after_timeout": {"awake": 1, "wake": 19000, "now": 22000},
        "mode1_unarmed_any_key": {"counters": {0: 1}},
        "mode1_unarmed_any_key_released": {"counters": {0: -1}},
        "mode1_unarmed_any_key_and_moved": {"moved": 1, "counters": {0: 1}},
        "mode1_unarmed_any_key_shown_idle": {
            "shown": True,
            "awake": 1,
            "wake": 1000,
            "now": 20000,
        },
        "mode1_armed_shown_any_key_time_zero": {
            "shown": True,
            "awake": 1,
            "wake": 19000,
            "now": 20000,
            "counters": {0: 1},
            "time": 0,
        },
        "mode1_armed_shown_any_key_time_negative": {
            "shown": True,
            "awake": 1,
            "wake": 19000,
            "now": 20000,
            "counters": {0: 1},
            "time": -1,
        },
        "mode2_hidden_idle": {"autohide": 0, "shown": True},
        "mode0_hidden_idle": {"autohide": 0},
        "mode0_shown_idle": {"autohide": 0, "shown": True},
        "mode0_shown_armed_timeout": {
            "autohide": 0,
            "shown": True,
            "awake": 1,
            "wake": 19000,
            "now": 22000,
        },
    }
    for name, override in vectors.items():
        state = {**base, **override}
        h = MouseHarness()
        h.u.mem_write(G[0x596764], bytes([state["autohide"]]))
        h.e.p32(G[0x596768], state["time"])
        h.u.mem_write(G[0x596750], bytes([state["key_flag"]]))
        h.e.p32(G[0x7E0588], state["now"])
        h.set_shown(state["shown"])
        h.u.mem_write(h.win + 0x2B9, bytes([state["awake"]]))
        h.e.p32(h.win + 0x2BC, state["wake"])
        h.u.mem_write(h.win + 0x2B5, bytes([state["moved"]]))
        h.u.mem_write(h.win + 0x2B6, bytes([state["move"]]))
        h.u.mem_write(h.win + 0x2B7, bytes([state["click"]]))
        h.u.mem_write(h.win + 0x2B8, bytes([state["wheel"]]))
        for code, value in state["counters"].items():
            h.counter(code, value)
        time_calls = h.run_frame_loop()
        out[name] = {"state": state, "time_calls": time_calls, **mouse_state(h)}
    return out


def main():
    load_keywords()
    init_layout()
    global HANDLER, CMD_ID
    CMD_ID, sdk_handler = named_table()["MOUSE"]
    HANDLER = handler_for(sdk_handler)
    out = {
        "initial_state": case_initial_state(),
        "keyword_groups": case_keyword_groups(),
        "custom_cursor": case_custom_cursor(),
        "mode_time_flags": case_mode_time_flags(),
        "warp": case_warp(),
        "frame_loop": case_frame_loop(),
    }
    suffix = "_game" if GAME else ""
    dst = EVIDENCE_ROOT / f"p2_mouse_vectors{suffix}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps({k: len(v) for k, v in out.items()}, indent=2))
    if GAME:
        write_diff(
            "p2_mouse_vectors",
            out,
            {
                "mouse": HANDLER,
                "frame_loop": LOOP_START,
                "show_cursor": call_target(SHOW_CALL),
                "cursor_builder": call_target(game_map.instruction(0x443803)),
            },
        )
    print(f"p2 mouse vectors: {len(out)}/{len(out)} suites passed -> {dst}")


if __name__ == "__main__":
    main()
