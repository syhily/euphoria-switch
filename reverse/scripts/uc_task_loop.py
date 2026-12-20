#!/usr/bin/env python3
from paths import extracted_ysbin, extracted_root
from uc_fast_mem import ActiveSlots, install_fast_mem

"""Real-VM task-loop harness for phase-IV variable, scheduler, timer, and input parity.

`TaskLoop` extends the replay `Oracle` with the engine's real scheduler loop (`0x404208`, game
twin through `game_map`), pre-bound synthetic or real `.ybn` script tables per task context
(via `load_ystb` and `uc_ystb.py`, with real variable descriptors from `uc_ysv.py` and
YSLB label lookups from `uc_ysl.py`), the real LET operator tables, and controllable
`timeGetTime`/cursor-poll stubs. It runs ordinary handlers through the real context fields
(`+0x8010` pc, `+0x8014` handler variant group, `+0x8018` argc, `+0x801c` args, `+0x8020`
expression base, `+0x8024` line table), so LET, WAIT, queries, flow, and task scheduling
exercise the same VM state as the engine rather than a direct per-command wrapper.
"""

import json
import os
import struct
import sys

from unicorn.x86_const import (
    UC_X86_REG_EAX,
    UC_X86_REG_ECX,
    UC_X86_REG_EDX,
    UC_X86_REG_EIP,
    UC_X86_REG_ESP,
)
from unicorn import UC_HOOK_CODE

from common import EVIDENCE_ROOT, REVERSE_ROOT, WORK_ROOT
from uc_cmd import GAME, CmdHarness
from uc_oracle import HANDLERS, INFO_READ, Oracle, TIME_IAT
import run_p3_decoder_table as dec
import uc_ystb
import uc_ysl
import uc_ysv

if GAME:
    import game_map
    from uc_cgact_game import G

    LOOP = game_map.game_function(0x404208)
    TEXT_STEP = game_map.game_function(0x404598)
    VFS_LOOKUP = game_map.handler_callees(0x43AB60)[0x43BA95]
    VFS_PATH_REG = UC_X86_REG_ECX
    VFS_PRESENT, VFS_ABSENT = 0, 1
    CURSOR_IAT = game_map.iat_slot(0x56D3A0)
    _G = {
        a: game_map.displacement(0x404208, a)
        for a in (
            0x7E04C4,
            0x7E04C8,
            0x7E0158,
            0x7E015C,
            0x596700,
            0x7E0288,
            0x7E05E8,
            0x7E0274,
            0x7E06C0,
        )
    }
    PC_ADDR = G["pc"]
    AFTER_HANDLER_FAST = game_map.instruction(0x404372)
    AFTER_HANDLER_NORMAL = game_map.instruction(0x4043E7)

    def _op_table():
        return game_map.startup_op_table()

else:
    LOOP = 0x404208
    TEXT_STEP = 0x404598
    VFS_LOOKUP = 0x43BA95
    VFS_PATH_REG = UC_X86_REG_EAX
    VFS_PRESENT, VFS_ABSENT = 1, 0
    CURSOR_IAT = 0x56D3A0
    _G = {
        a: a
        for a in (
            0x7E04C4,
            0x7E04C8,
            0x7E0158,
            0x7E015C,
            0x596700,
            0x7E0288,
            0x7E05E8,
            0x7E0274,
            0x7E06C0,
        )
    }
    PC_ADDR = 0x7E04D8
    AFTER_HANDLER_FAST = 0x404372
    AFTER_HANDLER_NORMAL = 0x4043E7

    def _op_table():
        return None


INT_OPS = (
    0x41F7C0,
    0x41F810,
    0x41F860,
    0x41F8B0,
    0x41F90C,
    0x41F978,
    0x41F9E4,
    0x41FA34,
    0x41FA84,
)
FLT_OPS = (
    0x41FAD4,
    0x41FB24,
    0x41FB70,
    0x41FBBC,
    0x41FC08,
    0x41FC68,
    0x41FD24,
    0x41FDC8,
    0x41FE6C,
)
SENTINEL_STUB = 0x0F000320
CLOCK_STUB = 0x0F000340
CURSOR_STUB = 0x0F000360
ENGINE_ALLOC = 0x45F17C
ENGINE_FREE = 0x45F3DF
ENGINE_REALLOC = 0x45F4C8
ENGINE_SPRINTF = 0x4605E1
WIN_STUB_BASE = 0x0F000800
WIN_STUBS = (
    ("GetModuleFileNameA", 0x56D234, 3),
    ("LoadLibraryA", 0x56D204, 1),
    ("GetProcAddress", 0x56D208, 2),
    ("FreeLibrary", 0x56D21C, 1),
    ("GetModuleHandleA", 0x56D1E8, 1),
    ("SetUnhandledExceptionFilter", 0x56D1A8, 1),
    ("GetStartupInfoA", 0x56D244, 1),
    ("GetCommandLineA", 0x56D0EC, 0),
    ("GetEnvironmentStrings", 0x56D15C, 0),
    ("FreeEnvironmentStringsA", 0x56D154, 1),
    ("GetACP", 0x56D114, 0),
    ("GetOEMCP", 0x56D118, 0),
    ("GetCPInfo", 0x56D110, 2),
    ("IsValidCodePage", 0x56D168, 1),
    ("IsValidLocale", 0x56D164, 2),
    ("GetUserDefaultLCID", 0x56D174, 0),
    ("GetSystemDefaultLangID", 0x56D0A0, 0),
    ("GetUserDefaultLangID", 0x56D0A4, 0),
    ("GetStringTypeA", 0x56D178, 5),
    ("GetStringTypeW", 0x56D17C, 4),
    ("TlsAlloc", 0x56D138, 0),
    ("TlsGetValue", 0x56D140, 1),
    ("TlsSetValue", 0x56D0D8, 2),
    ("InitializeCriticalSection", 0x56D260, 1),
    ("EnterCriticalSection", 0x56D218, 1),
    ("LeaveCriticalSection", 0x56D210, 1),
    ("DeleteCriticalSection", 0x56D25C, 1),
    ("GetLastError", 0x56D214, 0),
    ("SetLastError", 0x56D13C, 1),
    ("CreateDirectoryA", 0x56D12C, 2),
    ("DeleteFileA", 0x56D1D4, 1),
    ("CopyFileA", 0x56D1D8, 3),
    ("FindFirstFileA", 0x56D1F4, 2),
    ("FindNextFileA", 0x56D084, 2),
    ("FindClose", 0x56D1F8, 1),
    ("GetFullPathNameA", 0x56D1C0, 4),
    ("MessageBoxA", 0x56D350, 4),
    ("DialogBoxParamA", 0x56D334, 5),
    ("ScreenToClient", 0x56D3A4, 2),
    ("ClientToScreen", 0x56D298, 2),
    ("SetCursorPos", 0x56D30C, 2),
    ("SetCursor", 0x56D294, 1),
    ("LoadCursorA", 0x56D2A0, 2),
    ("SetClassLongA", 0x56D29C, 3),
    ("DestroyIcon", 0x56D2A4, 1),
    ("OpenIcon", 0x56D2AC, 1),
    ("MoveWindow", 0x56D2D0, 6),
    ("SetRect", 0x56D2D4, 5),
    ("AdjustWindowRectEx", 0x56D2D8, 4),
    ("SetWindowPos", 0x56D2F4, 7),
    ("GetClientRect", 0x56D33C, 2),
    ("GetWindowRect", 0x56D344, 2),
    ("SetWindowLongA", 0x56D354, 3),
    ("GetWindowLongA", 0x56D358, 2),
    ("SendMessageA", 0x56D384, 4),
    ("ShowWindow", 0x56D388, 2),
    ("SetForegroundWindow", 0x56D390, 1),
    ("PostMessageA", 0x56D3A8, 4),
    ("LoadIconA", 0x56D320, 2),
)
LABEL_LOOKUP = game_map.game_function(0x4499C4) if GAME else 0x4499C4
KW_TYPES_ADDR = G["kw_types"] if GAME else 0x7E04E8
KW_KINDS_ADDR = G["kw_strs"] if GAME else 0x7E04EC
STR3_EVAL = game_map.startup_eval_table()[0x7E0670][2] if GAME else 0x41D744
SCREEN_COLOR_ADDR = game_map.displacement(0x442307, 0x7E0434) if GAME else 0x7E0434
SCREEN_W_ADDR = (
    game_map.operand_pairs(0x404474, game_map.instruction(0x404474), 0x80)[0x7E042C][0]
    if GAME
    else 0x7E042C
)
SCREEN_H_ADDR = (
    game_map.operand_pairs(0x404474, game_map.instruction(0x404474), 0x80)[0x7E0430][0]
    if GAME
    else 0x7E0430
)
LABELS_ADDR = (
    game_map.union_displacement(0x7E073C, lambda c: True) if GAME else 0x7E073C
)
ENSURE_SCRIPT = 0x44A75D if GAME else 0x4495BD
SCRIPTS_ADDR = (
    game_map.union_displacement(0x7E04D4, lambda c: True) if GAME else 0x7E04D4
)
if GAME:
    _task_pairs = game_map.operand_pairs(0x4484F0, HANDLERS["TASK"][1], 0x1000)

    def _task_global(addr):
        values = _task_pairs.get(addr, ())
        if len(values) != 1:
            raise KeyError(f"{addr:#x}: {values}")
        return values[0]

    ROOT_ADDR = _task_global(0x7E04AC)
    TASK_LIST_ADDR = _task_global(0x7E04BC)
    LINK_TASK = game_map.game_function(0x457C44)
else:
    ROOT_ADDR = 0x7E04AC
    TASK_LIST_ADDR = 0x7E04BC
    LINK_TASK = 0x457C44


def _load_ysc_entries():
    ysc_file = extracted_ysbin(WORK_ROOT) / "ysc.ybn"
    if not ysc_file.is_file():
        raise FileNotFoundError(
            f"{ysc_file} not found: run `python3 reverse/scripts/bootstrap.py` first "
            "to extract ysbin from game/pac/bn.ypf"
        )
    return dec.parse_ysc(ysc_file)[1]


_YSC_ENTRIES = _load_ysc_entries()
_SCRIPT_NAMES = [name for name, _ in _YSC_ENTRIES]
_GAME_COMMANDS = {name: args for name, args in _YSC_ENTRIES}


def _sdk_commands():
    import re

    text = (
        (EVIDENCE_ROOT.parent / "commands" / "YSCD-0474.txt")
        .read_bytes()
        .decode("latin-1")
    )
    out = {}
    for line in text.splitlines()[1:]:
        m = re.match(r"\s*(\d+)\s+(\S+)\s+\(\s*(\d+)\)(.*)$", line)
        if not m:
            continue
        name, count, rest = m.group(2), int(m.group(3)), m.group(4)
        names = [None] * count
        for idx, kw in re.findall(r"(\d+):(\S+)", rest):
            if int(idx) < count:
                names[int(idx)] = kw
        game = {arg: (flag, kind) for arg, flag, kind in _GAME_COMMANDS.get(name, [])}
        args = []
        for kw in names:
            flag, kind = game.get(kw, (0, 0)) if kw is not None else (0, 0)
            args.append((kw or "", flag, kind))
        out[name] = args
    return out


COMMANDS = _GAME_COMMANDS if GAME else _sdk_commands()


def pkt_int(value):
    return b"\x4c\x08\x00" + struct.pack("<q", value)


def pkt_flt(value):
    return b"\x46\x08\x00" + struct.pack("<d", value)


def pkt_str(value):
    raw = value.encode("cp932") if isinstance(value, str) else value
    quoted = b'"' + raw + b'"'
    return b"\x4d" + struct.pack("<H", len(quoted)) + quoted


def pkt_var(slot, scope=0x40):
    return b"\x48\x03\x00" + bytes([scope]) + struct.pack("<H", slot)


class CommandBudgetExceeded(Exception):
    pass


class TaskLoop(Oracle):
    def __init__(self):
        super().__init__()
        if GAME:
            startup_eval = game_map.startup_eval_table()
            for offset in range(0x7E066C, 0x7E0680, 4):
                if offset in startup_eval:
                    self.e.p32(startup_eval[offset][0], startup_eval[offset][2])
        else:
            for offset in (0x7E066C, 0x7E0670, 0x7E0674, 0x7E0678):
                self.e.p32(offset, 0x41D744)
            self.e.p32(0x7E067C, 0x41D85C)
        self._init_let_tables()
        self.clock = 0
        self.cursor = (0, 0)
        self.sentinel_hits = []
        self.ctx_names = {}
        self.var_slots = []
        self.cmd_tables = {}
        self.bump = 0x40000000
        self.kw_types_table = self.raw_alloc(0x200)
        self.kw_kinds_table = self.raw_alloc(0x200)
        self.e.p32(KW_TYPES_ADDR, self.kw_types_table)
        self.e.p32(KW_KINDS_ADDR, self.kw_kinds_table)
        self.frame_ts = 0
        self.manager = 0
        self.task_root = 0
        self.tasks = []
        self._hook_addresses(
            (
                SENTINEL_STUB,
                CLOCK_STUB,
                CURSOR_STUB,
                ENGINE_ALLOC,
                ENGINE_REALLOC,
                ENGINE_SPRINTF,
                ENGINE_FREE,
                AFTER_HANDLER_FAST,
                AFTER_HANDLER_NORMAL,
                LABEL_LOOKUP,
                ENSURE_SCRIPT,
                VFS_LOOKUP,
            )
        )
        self.label_indices = {}
        self.label_records = []
        self.label_lookups = []
        self.labels_loaded = False
        self.script_registry = {}
        self.script_load_errors = []
        self.vfs_lookups = []
        self._vfs_index = None
        self._script_table = None
        self.command_snapshots = []
        self.record_commands = False
        self._skip_snapshot = False
        self.handler_names = {}
        self.handler_addrs = set()
        self.current_command = {}
        self.trace_file = None
        self.compact_trace_file = None
        self.compact_chain = bytearray(32)
        self.compact_count = 0
        self.compact_sink = None
        self.trace_count = 0
        self.command_count = 0
        self.count_only = False
        self.trace_max = None
        self.trace_var_slots = []
        self.trace_store_digest = False
        self.last_command = None
        self._row_hashes = {}
        self._store_fp = bytearray(32)
        self._dirty_slots = set()
        self.active_store_slots = ActiveSlots(self)
        self.excluded_store_slots = set()
        self.e.p32(TIME_IAT, CLOCK_STUB)
        self.e.p32(CURSOR_IAT, CURSOR_STUB)
        self._win_stubs = {}
        self._win_nargs = {}
        self.last_error = 0
        for index, (name, iat, nargs) in enumerate(WIN_STUBS):
            addr = WIN_STUB_BASE + index * 0x10
            slot = game_map.iat_slot(iat) if GAME else iat
            self.e.p32(slot, addr)
            self._win_stubs[addr] = name
            self._win_nargs[name] = nargs
        self._hook_addresses(tuple(self._win_stubs))
        self._hwnd_styles = {0x10000: 0x02CB0000}
        self.e.p32(self.win0 + 0x2A4, 0x10000)
        self.u.mem_write(SENTINEL_STUB, b"\xb8\xff\xff\xff\xff\xc2\x00\x00")
        self.u.mem_write(CLOCK_STUB, b"\x90")
        self.u.mem_write(CURSOR_STUB, b"\x90")
        self._stub_hook = self.u.hook_add(
            UC_HOOK_CODE,
            self._sched_stub,
            begin=TEXT_STEP,
            end=TEXT_STEP,
        )
        self.u.mem_write(_G[0x596700], b"\x00")
        self.u.mem_write(_G[0x7E0288], b"\x01")
        self.u.mem_write(_G[0x7E05E8], b"\x00")
        self.u.mem_write(_G[0x7E0274], b"\x00")
        self._init_engine_globals()
        self._init_host_path_buffers()
        install_fast_mem(self)

    def _init_host_path_buffers(self):
        fixed = os.environ.get(
            "EUPHORIA_FIXED_HOST_PATHS_STR",
            "/tmp/euphoria-vm-oracle",
        )
        paths = {
            81: f"{fixed}/system/".encode("ascii"),
            82: f"{fixed}/project/".encode("ascii"),
            83: f"{fixed}/save/".encode("ascii"),
            84: f"{fixed}/save/".encode("ascii"),
            85: f"{fixed}/system/".encode("ascii"),
        }
        sdk_sites = {
            81: 0x41DF15,
            82: 0x41DF01,
            83: 0x41DEED,
            84: 0x41DED9,
            85: 0x41DEC5,
        }
        for sid, raw in paths.items():
            site = game_map.instruction(sdk_sites[sid]) if GAME else sdk_sites[sid]
            insn = bytes(self.u.mem_read(site, 5))
            if insn[0] != 0xBF:
                raise RuntimeError(
                    f"sysvar path {sid} expected mov edi, imm32 at {site:#x}"
                )
            dest = struct.unpack_from("<I", insn, 1)[0]
            self.u.mem_write(dest, raw + b"\x00")

    def _init_engine_globals(self):
        buf = (extracted_ysbin(WORK_ROOT) / "yscfg.ybn").read_bytes()
        width, height = struct.unpack_from("<II", buf, 0x10)
        self.e.p32(SCREEN_W_ADDR, width)
        self.e.p32(SCREEN_H_ADDR, height)
        layered_ptr = 0x7E469C if GAME else 0x7E06E8
        stub_va = WIN_STUB_BASE + 0x800
        self._hook_addresses((stub_va,))
        self._win_stubs[stub_va] = "SetLayeredWindowAttributes"
        self._win_nargs["SetLayeredWindowAttributes"] = 4
        self.e.p32(layered_ptr, stub_va)
        code_block_dest = 0x6676E0 if GAME else 0x665940
        ysc = (extracted_ysbin(WORK_ROOT) / "ysc.ybn").read_bytes()
        self.u.mem_write(code_block_dest, ysc[-0x100:])
        self._code_block_addr = code_block_dest
        self._init_font_cache()
        text_ctx = self.r32(
            game_map.union_displacement(0x7E0584, lambda c: True) if GAME else 0x7E0584
        )
        self._text_str_bufs = (
            self.alloc(0x10000, fill=0),
            self.alloc(0x10000, fill=0),
            self.alloc(0x10000, fill=0),
        )
        self.e.p32(text_ctx + 0x14, self._text_str_bufs[0])
        self.e.p32(text_ctx + 0x38, self._text_str_bufs[1])
        self.e.p32(text_ctx + 0x3C, self._text_str_bufs[2])

    def _init_font_cache(self, families=None):
        if families is None:
            families = ("MS Gothic", "SimSun")
        self.font_families = [name.encode("cp932") for name in families]
        if self.u.mem_regions():
            pass
        stub_page = 0x0F100000
        self.u.mem_map(stub_page, 0x10000)
        get_dc = stub_page
        release_dc = stub_page + 0x10
        enum_cb = stub_page + 0x20
        self.u.mem_write(get_dc, b"\xb8\x34\x12\x00\x00\xc2\x04\x00")
        self.u.mem_write(release_dc, b"\xb8\x01\x00\x00\x00\xc2\x08\x00")
        bufs = []
        lang_tag = bytes.fromhex("93fa967b8cea") + b"\x00"
        for name in self.font_families:
            buf = self.raw_alloc(0x200)
            raw = name + b"\x00"
            self.u.mem_write(buf + 0x1C, raw)
            self.u.mem_write(buf + 0x3C, raw)
            self.u.mem_write(buf + 0x9C, lang_tag)
            self.u.mem_write(buf + 0x1B, b"\x01")
            bufs.append(buf)
        code = bytearray(b"\x55\x89\xe5")
        for buf in bufs:
            code += b"\x8b\x45\x14\x50\x6a\x01"
            code += b"\x68" + struct.pack("<I", buf)
            code += b"\x68" + struct.pack("<I", buf)
            code += b"\x8b\x45\x10\xff\xd0"
        code += b"\xb8" + struct.pack("<I", len(bufs)) + b"\x5d\xc2\x14\x00"
        self.u.mem_write(enum_cb, bytes(code))
        iat_base = 0x56D000
        enum_iat = game_map.iat_slot(0x56D068) if GAME else 0x56D068
        dc_iat = game_map.iat_slot(0x56D35C) if GAME else 0x56D35C
        rel_dc_iat = game_map.iat_slot(0x56D360) if GAME else 0x56D360
        self.e.p32(enum_iat, enum_cb)
        self.e.p32(dc_iat, get_dc)
        self.e.p32(rel_dc_iat, release_dc)
        init_fn = 0x40382C if GAME else 0x403788
        tail_call = 0x403913 if GAME else 0x40386F
        self.u.mem_write(tail_call, b"\x90" * 5)
        self.e.cdecl(init_fn, [])
        expected = len(self.font_families)
        count = self.r32(0x5B4510 if GAME else 0x5B3510)
        if count != expected:
            raise RuntimeError(
                f"native font cache build returned {count} fonts, expected {expected}"
            )

    def _var_array_digest(self, desc, vtype, total):
        import hashlib

        h = hashlib.sha256()
        h.update(f"{vtype}:{total}:".encode())
        if vtype in (1, 2):
            buf = self.r32(desc + 0x30 if vtype == 1 else desc + 0x34)
            raw = bytes(self.u.mem_read(buf, total * 8))
            h.update(raw)
        elif vtype == 3:
            ptrs = self.r32(desc + 0x38)
            raw_ptrs = bytes(self.u.mem_read(ptrs, total * 4))
            caps_ptr = self.r32(desc + 0x3C)
            raw_caps = bytes(self.u.mem_read(caps_ptr, total * 2)) if caps_ptr else b""
            for i in range(total):
                p = struct.unpack_from("<I", raw_ptrs, i * 4)[0]
                if p == 0:
                    h.update(b"\x00\x00\x00\x00")
                    continue
                cap = (
                    struct.unpack_from("<H", raw_caps, i * 2)[0]
                    if raw_caps
                    else self.alloc_sizes.get(p, 64)
                )
                size = min(max(cap, 1), 4096)
                cell = bytes(self.u.mem_read(p, size)).split(b"\x00", 1)[0]
                h.update(struct.pack("<I", len(cell)))
                h.update(cell)
        return h.hexdigest()

    def set_string_scalar_var(self, slot, text):
        raw = text.encode("cp932") if isinstance(text, str) else bytes(text)
        desc = self.decl_var(slot, 3, dims=(), init=[raw])
        self.active_store_slots.add(slot)
        self._dirty_slots.add(slot)
        return desc

    def _store_row_text(self, slot):
        if slot not in self.active_store_slots:
            return None
        desc = self.r32(self.VARS + slot * 4)
        if not desc:
            return None
        vtype = self.u.mem_read(desc, 1)[0]
        if vtype not in (1, 2, 3):
            return None
        ndims = self.u.mem_read(desc + 1, 1)[0]
        dims = "".join(f"{self.r32(desc + 4 + i * 4)}x" for i in range(ndims))
        total = self.i64(desc + 0x28)
        if vtype == 1:
            buf = self.r32(desc + 0x30)
            if total > 0 and buf:
                vals = struct.unpack(
                    f"<{total}q", bytes(self.u.mem_read(buf, total * 8))
                )
                values = " ".join(str(v) for v in vals)
            else:
                values = " ".join("0" for _ in range(max(total, 0)))
            return f"{slot}\tI\t{dims}\t{total}\t{values}"
        if vtype == 2:
            buf = self.r32(desc + 0x34)
            values = ""
            if total > 0 and buf:
                raw = self.u.mem_read(buf, total * 8)
                values = " ".join(
                    f"{struct.unpack_from('<Q', raw, i * 8)[0]:016x}"
                    for i in range(total)
                )
            return f"{slot}\tF\t{dims}\t{total}\t{values}"
        ptrs = self.r32(desc + 0x38)
        if not ptrs or total <= 0:
            return f"{slot}\tS\t{dims}\t{total}\t"
        raw_ptrs = bytes(self.u.mem_read(ptrs, total * 4))
        caps_ptr = self.r32(desc + 0x3C)
        raw_caps = bytes(self.u.mem_read(caps_ptr, total * 2)) if caps_ptr else b""
        pages = {}
        unpack_p = struct.Struct("<I").unpack_from
        unpack_h = struct.Struct("<H").unpack_from
        vals = []
        for i in range(total):
            p = unpack_p(raw_ptrs, i * 4)[0]
            if not p:
                vals.append("")
                continue
            cap = (
                unpack_h(raw_caps, i * 2)[0]
                if raw_caps
                else self.alloc_sizes.get(p, 64)
            )
            size = min(cap if cap > 0 else 1, 4096)
            page_no = p >> 12
            off_in_page = p & 0xFFF
            if page_no not in pages:
                try:
                    pages[page_no] = bytes(self.u.mem_read(page_no << 12, 4096))
                except Exception:
                    pages[page_no] = None
            page = pages[page_no]
            if page is not None and off_in_page < 4096:
                if page[off_in_page] == 0:
                    vals.append("")
                    continue
                end = page.find(b"\x00", off_in_page)
                if end != -1:
                    vals.append(page[off_in_page:end].hex())
                    continue
            raw = bytes(self.u.mem_read(p, size)).split(b"\x00", 1)[0]
            vals.append(raw.hex())
        return f"{slot}\tS\t{dims}\t{total}\t{' '.join(vals)}"

    def _store_text(self):
        rows = []
        for slot in sorted(self.active_store_slots):
            row = self._store_row_text(slot)
            if row is not None:
                rows.append(row)
        return "\n".join(rows) + ("\n" if rows else "")

    def _slot_valid(self, slot):
        desc = self.r32(self.VARS + slot * 4)
        if not desc:
            return False
        return self.u.mem_read(desc, 1)[0] in (1, 2, 3)

    def _store_slots(self):
        return self.active_store_slots.valid_count

    def _store_digest(self):
        import hashlib

        return hashlib.sha256(self._store_text().encode("ascii")).hexdigest()

    def _reset_store_fingerprint(self):
        import hashlib

        self._row_hashes = {}
        self._store_fp = bytearray(32)
        for slot in sorted(self.active_store_slots):
            if slot in self.excluded_store_slots:
                continue
            row = self._store_row_text(slot)
            if row is None:
                continue
            digest = hashlib.sha256(row.encode("ascii")).digest()
            self._row_hashes[slot] = digest
            for index, byte in enumerate(digest):
                self._store_fp[index] ^= byte

    def _update_store_fingerprint(self):
        import hashlib

        for slot in self._dirty_slots:
            if slot in self.excluded_store_slots:
                self._row_hashes.pop(slot, None)
                continue
            old = self._row_hashes.pop(slot, None)
            if old is not None:
                for index, byte in enumerate(old):
                    self._store_fp[index] ^= byte
            row = self._store_row_text(slot)
            if row is None:
                continue
            digest = hashlib.sha256(row.encode("ascii")).digest()
            self._row_hashes[slot] = digest
            for index, byte in enumerate(digest):
                self._store_fp[index] ^= byte
        self._dirty_slots.clear()

    def _store_fingerprint(self):
        return self._store_fp.hex()

    @staticmethod
    def _expression_var_slot(raw):
        if len(raw) >= 6 and raw[0] in (0x48, 0x56, 0x76):
            if raw[1] == 0x03 and raw[2] == 0x00:
                return struct.unpack_from("<H", raw, 4)[0]
        return None

    def _collect_written_slots(self, ctx):
        command = self.current_command.get(ctx)
        if command is None:
            return
        name, script_id, pc, _node = command
        declarations = {"INT", "STR", "FLT", "S_INT", "S_STR", "S_FLT"}
        script = self.script_registry.get(script_id, {})
        offsets = script.get("arg_offsets", [])
        if pc >= len(offsets) or "argptrs" not in script:
            return
        argc = script["inst"][pc * 4 + 1]
        records = self.r32(script["argptrs"] + pc * 4)
        params = COMMANDS.get(name, ())
        for arg_index in range(argc):
            record = records + arg_index * 12
            kw = struct.unpack_from("<H", self.u.mem_read(record, 2), 0)[0]
            arg_name = (
                "LET" if name == "LET" else (params[kw][0] if kw < len(params) else "")
            )
            is_target = False
            if name == "LET":
                is_target = arg_index % 2 == 0
            elif name in declarations:
                is_target = arg_index == 0
                if is_target:
                    length, offset = struct.unpack_from(
                        "<II", self.u.mem_read(record + 4, 8), 0
                    )
                    t0 = self._expression_var_slot(
                        script["args_data"][offset : offset + length]
                    )
                    if t0 is not None and 526 <= t0 < 0x2000:
                        self.active_store_slots.add(t0)
            elif arg_name in ("SET", "LET", "SET2", "SETSTR", "RET", "TO"):
                is_target = True
            elif name == "VARACT" and arg_index >= 2:
                is_target = True
            if not is_target:
                continue
            length, offset = struct.unpack_from(
                "<II", self.u.mem_read(record + 4, 8), 0
            )
            payload = script["args_data"][offset : offset + length]
            target = self._expression_var_slot(payload)
            if target is None or target < 526 or target >= 0x2000:
                continue
            desc = self.r32(self.VARS + target * 4)
            if desc and self.u.mem_read(desc, 1)[0] in (1, 2, 3):
                self._dirty_slots.add(target)

    def _snap_var(self, slot):
        desc = self.r32(self.VARS + slot * 4)
        vtype = self.u.mem_read(desc, 1)[0]
        ndims = self.u.mem_read(desc + 1, 1)[0]
        dims = [self.r32(desc + 4 + i * 4) for i in range(ndims)]
        total = self.i64(desc + 0x28)
        if total == 1:
            value = self.read_var(slot)["values"][0]
            if isinstance(value, bytes):
                return value.decode("latin-1")
            return value
        digest = self._var_array_digest(desc, vtype, total)
        shape = "x".join(str(d) for d in dims)
        return f"array:{vtype}:{shape}:{total}:{digest}"

    def _vfs_key(self, path):
        return path.replace("\\", "/").lstrip("./").casefold()

    def _vfs_exists(self, path, folder):
        if self._vfs_index is None:
            index = {}
            roots = (
                (extracted_root(WORK_ROOT), True),
                (REVERSE_ROOT.parent / "switch" / "assets", False),
            )
            for root, map_archive_root in roots:
                for candidate in root.rglob("*"):
                    relative = candidate.relative_to(root).as_posix()
                    if map_archive_root:
                        for nested, parent in (
                            ("cg/cg/", "cg/"),
                            ("cgsys/cgsys/", "cgsys/"),
                            ("se/se/", "se/"),
                            ("sn/bgm/", "sn/"),
                            ("vo/voice/", "vo/"),
                        ):
                            if relative.startswith(nested):
                                relative = parent + relative[len(nested) :]
                                break
                    index[self._vfs_key(relative)] = candidate
            self._vfs_index = index
        candidate = self._vfs_index.get(self._vfs_key(path))
        if candidate is None:
            return False
        return candidate.is_dir() if folder else candidate.is_file()

    def _hook_code(self, u, a, size, ud):
        if a == VFS_LOOKUP:
            esp = u.reg_read(UC_X86_REG_ESP)
            path = self.cstr(u.reg_read(VFS_PATH_REG))
            path = path.encode("latin-1").decode("cp932", "replace")
            mode = (
                self.u.mem_read(esp + 0x10, 1)[0]
                if GAME
                else u.reg_read(UC_X86_REG_EDX) & 0xFF
            )
            exists = self._vfs_exists(path, not GAME and mode == 1)
            self.vfs_lookups.append(
                {"path": path.replace("\\", "/"), "mode": mode, "exists": exists}
            )
            self._ret(VFS_PRESENT if exists else VFS_ABSENT)
            return
        if a == SENTINEL_STUB:
            ctx = self.r32(_G[0x7E04C4])
            pc = self.r32(PC_ADDR)
            self.e.p32(ctx + 0x8010, pc)
            self.sentinel_hits.append(
                {
                    "task": self.ctx_names.get(ctx, hex(ctx)),
                    "pc": pc,
                }
            )
            self._skip_snapshot = True
            self._ret(0xFFFFFFFF)
            return
        if a in getattr(self, "handler_addrs", ()):
            ctx = self.r32(_G[0x7E04C4])
            pc = self.r32(PC_ADDR)
            script_id = struct.unpack("<H", self.u.mem_read(ctx + 0x8028, 2))[0]
            name = self.handler_names.get(a)
            if name is None:
                script = self.script_registry.get(script_id, {})
                inst = script.get("inst", b"")
                if pc * 4 < len(inst):
                    name = _SCRIPT_NAMES[inst[pc * 4]]
            if ctx not in self.current_command:
                node = self.r32(_G[0x7E04C8])
                self.current_command[ctx] = (name, script_id, pc, node)
        if a in getattr(self, "_win_stubs", ()):
            name = self._win_stubs[a]
            nargs = self._win_nargs[name]
            esp = u.reg_read(UC_X86_REG_ESP)
            args = [self.r32(esp + 4 + 4 * i) for i in range(nargs)]
            result = self._win_call(name, args)
            ret = self.r32(esp)
            u.reg_write(UC_X86_REG_ESP, esp + 4 + 4 * nargs)
            u.reg_write(UC_X86_REG_EIP, ret)
            u.reg_write(UC_X86_REG_EAX, result & 0xFFFFFFFF)
            return
        if a == ENGINE_SPRINTF:
            esp = u.reg_read(UC_X86_REG_ESP)
            buf = self.r32(esp + 4)
            fmt_addr = self.r32(esp + 8)
            fmt = bytes(self.u.mem_read(fmt_addr, 256)).split(b"\x00")[0]
            out = bytearray()
            arg_off = 12
            i = 0
            while i < len(fmt):
                ch = fmt[i]
                if ch != 0x25:
                    out.append(ch)
                    i += 1
                    continue
                j = i + 1
                while j < len(fmt) and fmt[j] not in b"diouxXeEfFgGcspaAn":
                    j += 1
                if j >= len(fmt):
                    out.append(ch)
                    break
                if fmt[j] == 0x25:
                    out.append(0x25)
                    i = j + 1
                    continue
                spec = "%" + fmt[i + 1 : j + 1].decode("latin-1")
                conv = chr(fmt[j])
                if conv in "fFeEgG":
                    raw = bytes(self.u.mem_read(esp + arg_off, 8))
                    arg_off += 8
                    value = struct.unpack("<d", raw)[0]
                    out.extend((spec % value).encode("latin-1"))
                elif conv in "diouxX":
                    value = self.r32(esp + arg_off)
                    arg_off += 4
                    out.extend((spec % value).encode("latin-1"))
                elif conv == "c":
                    value = self.r32(esp + arg_off) & 0xFF
                    arg_off += 4
                    out.append(value)
                elif conv == "s":
                    ptr = self.r32(esp + arg_off)
                    arg_off += 4
                    if ptr:
                        raw = bytes(self.u.mem_read(ptr, 256)).split(b"\x00")[0]
                    else:
                        raw = b"(null)"
                    out.extend(raw)
                else:
                    arg_off += 4
                i = j + 1
            if buf:
                self.u.mem_write(buf, bytes(out) + b"\x00")
            self._ret(len(out))
            return
        if a == ENGINE_ALLOC:
            esp = u.reg_read(UC_X86_REG_ESP)
            self._ret(self.alloc(self.r32(esp + 4), fill=0))
            return
        if a == ENGINE_REALLOC:
            esp = u.reg_read(UC_X86_REG_ESP)
            old = self.r32(esp + 4)
            size = self.r32(esp + 8)
            if old == 0:
                self._ret(self.alloc(size, fill=0))
            elif size == 0:
                self.free_block(old)
                self._ret(0)
            else:
                new = self.alloc(size, fill=0)
                old_size = self.alloc_sizes.get(old, 0)
                if old_size:
                    self.u.mem_write(
                        new, bytes(self.u.mem_read(old, min(old_size, size)))
                    )
                self.free_block(old)
                self._ret(new)
            return
        if a == ENGINE_FREE:
            esp = u.reg_read(UC_X86_REG_ESP)
            self.free_block(self.r32(esp + 4))
            self._ret(0)
            return
        if a == CLOCK_STUB:
            self._ret(self.clock & 0xFFFFFFFF)
            return
        if a == CURSOR_STUB:
            esp = u.reg_read(UC_X86_REG_ESP)
            dst = self.r32(esp + 4)
            self.u.mem_write(dst, struct.pack("<2i", self.cursor[0], self.cursor[1]))
            self._ret(0)
            self.u.reg_write(UC_X86_REG_ESP, esp + 8)
            return
        if a == INFO_READ:
            esp = u.reg_read(UC_X86_REG_ESP)
            self.query_values.append(
                struct.unpack("<q", self.u.mem_read(esp + 12, 8))[0]
            )
            return
        if a == LABEL_LOOKUP:
            ptr = u.reg_read(UC_X86_REG_EAX)
            name = bytes(self.u.mem_read(ptr, 256)).split(b"\x00")[0]
            index = self.label_indices.get(name, -1)
            self.label_lookups.append(
                {
                    "name": name.decode("cp932", "replace"),
                    "index": index,
                }
            )
            self._ret(index)
            return
        if a == ENSURE_SCRIPT:
            script_id = u.reg_read(UC_X86_REG_EAX) & 0xFFFF
            if script_id not in self.script_registry:
                try:
                    script = self.load_ystb(script_id)
                    script["script_id"] = script_id
                    self.register_script(script_id, script)
                except Exception as error:
                    self.script_load_errors.append((script_id, str(error)))
                    self._ret(0)
                    return
            self._ret(1)
            return
        if a in (AFTER_HANDLER_FAST, AFTER_HANDLER_NORMAL):
            ctx = self.r32(_G[0x7E04C4])
            if self.compact_trace_file is not None and not self._skip_snapshot:
                self._write_compact_row(ctx)
            elif (
                self.trace_file is not None or self.count_only
            ) and not self._skip_snapshot:
                if self.trace_store_digest:
                    self._collect_written_slots(ctx)
                self._write_trace_command(ctx)
            elif self.record_commands and not self._skip_snapshot:
                self.command_snapshots.append(
                    {
                        "task": self.ctx_names.get(ctx, hex(ctx)),
                        "pc": self.r32(ctx + 0x8010),
                        "frame_ts": self.frame_ts,
                        "clock": self.clock,
                        "wait_frames": self.r32(ctx + 0x8008),
                        "wait_deadline": self.r32(ctx + 0x800C),
                        "task_order": self._task_order(),
                        "vars": {
                            str(slot): self._snap_var(slot) for slot in self.var_slots
                        },
                    }
                )
            self._skip_snapshot = False
            return
        super()._hook_code(u, a, size, ud)

    def _win_call(self, name, args):
        if name == "GetModuleFileNameA":
            buf, size = args[1], args[2]
            path = b"C:\\euphoria\\euphoriaHD.exe"
            if buf and size:
                n = min(len(path), max(size - 1, 0))
                self.u.mem_write(buf, path[:n] + b"\x00")
            return len(path)
        if name == "LoadLibraryA":
            return 0
        if name == "GetProcAddress":
            return 0
        if name == "FreeLibrary":
            return 1
        if name in ("GetModuleHandleA",):
            return 0x400000
        if name in ("GetACP", "GetOEMCP"):
            return 1252
        if name == "GetCPInfo":
            if args[1]:
                self.u.mem_write(args[1], bytes([1, 0x3F]) + b"\x00" * 16)
            return 1
        if name == "IsValidCodePage":
            return 1
        if name == "IsValidLocale":
            return 1
        if name == "GetUserDefaultLCID":
            return 0x0409
        if name in ("GetSystemDefaultLangID", "GetUserDefaultLangID"):
            return 0x0409
        if name in ("GetStringTypeA", "GetStringTypeW"):
            return 1
        if name == "TlsAlloc":
            return 0
        if name == "TlsSetValue":
            return 1
        if name == "TlsGetValue":
            return 0
        if name == "GetCommandLineA":
            return 0
        if name in ("GetEnvironmentStrings", "GetEnvironmentStringsW"):
            return 0
        if name in ("FreeEnvironmentStringsA", "FreeEnvironmentStringsW"):
            return 1
        if name == "GetStartupInfoA":
            if args[0]:
                self.u.mem_write(args[0], b"\x00" * 68)
            return 0
        if name == "GetLastError":
            return self.last_error
        if name == "SetLastError":
            self.last_error = args[0]
            return 0
        if name == "MessageBoxA":
            return 1
        if name == "DialogBoxParamA":
            return 0
        if name in ("ScreenToClient", "ClientToScreen"):
            return 1
        if name == "SetCursorPos":
            self.cursor = (args[0], args[1])
            return 1
        if name in ("SetCursor", "LoadCursorA", "SetClassLongA"):
            return 0
        if name == "DestroyIcon":
            return 1
        if name in ("CreateDirectoryA", "DeleteFileA", "CopyFileA"):
            return 1
        if name == "FindFirstFileA":
            self.last_error = 2
            return 0xFFFFFFFF
        if name == "FindNextFileA":
            self.last_error = 18
            return 0
        if name == "FindClose":
            return 1
        if name == "GetFullPathNameA":
            source, size, dest = args[0], args[1], args[2]
            raw = bytes(self.u.mem_read(source, 256)).split(b"\x00")[0]
            if dest and size:
                count = min(len(raw), max(size - 1, 0))
                self.u.mem_write(dest, raw[:count] + b"\x00")
            return len(raw)
        if name == "SetRect":
            prc, l, t, r, b = args
            self.u.mem_write(prc, struct.pack("<4i", l, t, r, b))
            return 1
        if name == "AdjustWindowRectEx":
            prc, style, menu, exstyle = args
            l, t, r, b = struct.unpack("<4i", self.u.mem_read(prc, 16))
            self.u.mem_write(prc, struct.pack("<4i", l - 8, t - 30, r + 8, b + 8))
            return 1
        if name in ("GetClientRect", "GetWindowRect"):
            hwnd, prc = args
            cw = self.r32(self.win0 + 0xC)
            ch = self.r32(self.win0 + 0x10)
            if name == "GetClientRect":
                self.u.mem_write(prc, struct.pack("<4i", 0, 0, cw, ch))
            else:
                self.u.mem_write(prc, struct.pack("<4i", -8, -30, cw + 8, ch + 8))
            return 1
        if name == "MoveWindow":
            hwnd, x, y, w, h, repaint = args
            w = struct.unpack("<i", struct.pack("<I", w))[0]
            h = struct.unpack("<i", struct.pack("<I", h))[0]
            if w - 16 > 0:
                self.e.p32(self.win0 + 0xC, w - 16)
            if h - 38 > 0:
                self.e.p32(self.win0 + 0x10, h - 38)
            return 1
        if name == "SetWindowPos":
            hwnd, after, x, y, cx, cy, flags = args
            cx = struct.unpack("<i", struct.pack("<I", cx))[0]
            cy = struct.unpack("<i", struct.pack("<I", cy))[0]
            if not (flags & 1) and cx > 16:
                self.e.p32(self.win0 + 0xC, cx - 16)
            if not (flags & 1) and cy > 38:
                self.e.p32(self.win0 + 0x10, cy - 38)
            return 1
        if name == "GetWindowLongA":
            hwnd, idx = args
            if idx == 0xFFFFFFF0:
                return self._hwnd_styles.get(hwnd, 0x02CB0000)
            if idx == 0xFFFFFFEC:
                return 0
            return 0
        if name == "SetWindowLongA":
            hwnd, idx, val = args
            old = self._hwnd_styles.get(hwnd, 0x02CB0000)
            if idx == 0xFFFFFFF0:
                self._hwnd_styles[hwnd] = val
            return old
        if name == "OpenIcon":
            return 1
        if name == "ShowWindow":
            return 1
        if name == "SetForegroundWindow":
            return 1
        if name == "PostMessageA":
            return 1
        if name == "SendMessageA":
            return 0
        if name == "LoadIconA":
            return 0x10000
        return 0

    def _sched_stub(self, u, a, size, ud):
        if a == TEXT_STEP:
            self._ret(0)

    def _init_let_tables(self):
        if GAME:
            for _slot, (g_slot, _s_fn, g_fn) in _op_table().items():
                self.e.p32(g_slot, g_fn)
        else:
            for i, fn in enumerate(INT_OPS):
                self.e.p32(0x7E09F8 + i * 4, fn)
            for i, fn in enumerate(FLT_OPS):
                self.e.p32(0x7E0A1C + i * 4, fn)

    def raw_alloc(self, n, align=16):
        p = (self.bump + align - 1) & ~(align - 1)
        self.bump = p + max(n, 1)
        self.u.mem_write(p, b"\x00" * max(n, 1))
        return p

    def declare(self, slot, vtype=1, init=None):
        if init is None:
            init = [0] if vtype == 1 else ([0.0] if vtype == 2 else [b""])
        desc = self.decl_var(slot, vtype, init=init)
        if slot not in self.var_slots:
            self.var_slots.append(slot)
        return desc

    def _prepare_command(self, name):
        if name in self.cmd_tables:
            return self.cmd_tables[name]
        cmd_id, handler = HANDLERS[name]
        self.handler_names[handler] = name
        self.handler_addrs.add(handler)
        self._hook_addresses((handler,))
        table_id = game_map.game_command(cmd_id) if GAME else cmd_id
        types = self.raw_alloc(0x100)
        kinds = self.raw_alloc(0x100)
        for i, (_, flag, kind) in enumerate(COMMANDS[name]):
            self.u.mem_write(types + i, bytes([flag]))
            self.u.mem_write(kinds + i, bytes([kind]))
        self.e.p32(self.kw_types_table + table_id * 4, types)
        self.e.p32(self.kw_kinds_table + table_id * 4, kinds)
        self.cmd_tables[name] = (cmd_id, handler, types)
        return self.cmd_tables[name]

    def _kw_index(self, name, kw):
        if kw is None:
            return 0
        for i, (arg_name, _, _) in enumerate(COMMANDS[name]):
            if arg_name == kw:
                return i
        raise KeyError(f"{name} has no keyword {kw}")

    def _noop_handler(self):
        return 0x445BF0 if GAME else 0x4514F0

    def _keyword_remap(self, name):
        game_names = [arg for arg, _, _ in _GAME_COMMANDS.get(name, [])]
        sdk_names = [arg for arg, _, _ in COMMANDS.get(name, [])]
        by_name = {arg: i for i, arg in enumerate(sdk_names) if arg}
        return [by_name.get(arg, i) for i, arg in enumerate(game_names)]

    def load_ysl(self):
        image = uc_ysl.read_ysl(extracted_ysbin(WORK_ROOT) / "ysl.ybn")
        entries = image["entries"]
        table = self.raw_alloc((len(entries) + 1) * 4)
        self.label_indices = {}
        self.label_records = []
        for index, entry in enumerate(entries):
            name = entry["name"]
            name_ptr = self.raw_alloc(len(name) + 1)
            self.u.mem_write(name_ptr, name + b"\x00")
            rec = self.raw_alloc(0x20)
            self.e.p32(rec, name_ptr)
            self.e.p32(rec + 4, entry["hash"])
            self.e.p32(rec + 8, entry["pc"])
            self.u.mem_write(rec + 0xC, struct.pack("<H", entry["script_id"]))
            self.u.mem_write(
                rec + 0xE,
                bytes((entry["if_depth"], entry["loop_depth"])),
            )
            self.e.p32(table + index * 4, rec)
            self.label_indices[name] = index
            self.label_records.append(
                {
                    "name": name.decode("cp932", "replace"),
                    "pc": entry["pc"],
                    "script_id": entry["script_id"],
                }
            )
        self.e.p32(LABELS_ADDR, table)
        self.labels_loaded = True
        self.label_table = table
        return image

    def register_script(self, script_id, script):
        if self._script_table is None:
            self._script_table = self.raw_alloc(600 * 4)
            self.e.p32(SCRIPTS_ADDR, self._script_table)
        if "lines" not in script:
            script["lines"] = self.raw_alloc(0x100)
        desc = self.raw_alloc(0x20)
        self.e.p32(desc + 4, script["group"])
        self.e.p32(desc + 8, script["argc"])
        self.e.p32(desc + 0xC, script["argptrs"])
        self.e.p32(desc + 0x10, script["expr"])
        self.e.p32(desc + 0x14, script["lines"])
        self.e.p32(self._script_table + script_id * 4, desc)
        first_load = script_id not in self.script_registry
        self.script_registry[script_id] = script
        if first_load:
            self.declare_script_locals(script_id)
        return desc

    def _ysv_decls(self):
        if not hasattr(self, "_ysv_cache"):
            self._ysv_cache = uc_ysv.read_ysv(extracted_ysbin(WORK_ROOT) / "ysv.ybn")
        return self._ysv_cache

    def declare_blank_slots(self, limit=0x2000):
        for slot in range(limit):
            if self.r32(self.VARS + slot * 4) == 0:
                desc = self.alloc(0x40, fill=0)
                self.e.p32(self.VARS + slot * 4, desc)

    def _string_eval_harness(self):
        if not hasattr(self, "_string_eval_instance"):
            from run_p3_eval_tags import TagHarness

            harness = TagHarness()
            harness.u.mem_map(harness.HEAP + 0x400000, 0xC00000)
            for decl in self._ysv_decls()["decls"]:
                if decl["ty"] not in (1, 2, 3):
                    continue
                init = self._ysv_init_value(decl, evaluate=False)
                harness.decl_var(
                    decl["slot"],
                    decl["ty"],
                    dims=tuple(decl["dims"]),
                    init=[init],
                )
            self._string_eval_instance = harness
        return self._string_eval_instance

    def _eval_string_init(self, raw, decl):
        harness = self._string_eval_harness()
        _length, value, _errors = harness.ev_str(raw, which=STR3_EVAL)
        harness.decl_var(
            decl["slot"],
            3,
            dims=tuple(decl["dims"]),
            init=[value],
        )
        return value

    def _ysv_init_value(self, decl, evaluate=False):
        init = decl["init"]
        if decl["ty"] == 3 and isinstance(init, bytes) and len(init) >= 3:
            if init[0] == 0x4D:
                length = struct.unpack_from("<H", init, 1)[0]
                quoted = init[3 : 3 + length]
                if len(quoted) >= 2 and quoted[0] == 0x22 and quoted[-1] == 0x22:
                    quoted = quoted[1:-1]
                return quoted
            if evaluate and init:
                try:
                    return self._eval_string_init(init, decl)
                except Exception as error:
                    if not hasattr(self, "init_eval_errors"):
                        self.init_eval_errors = []
                    self.init_eval_errors.append((decl["slot"], str(error)))
                    return b""
        if init is None:
            return 0 if decl["ty"] == 1 else (0.0 if decl["ty"] == 2 else b"")
        return init

    def restore_startup_system_vars(self):
        pointers = getattr(self, "startup_var_ptrs", [])
        for slot, pointer in enumerate(pointers[:1000]):
            if pointer:
                self.e.p32(self.VARS + slot * 4, pointer)

    def declare_global_ysv(self):
        image = self._ysv_decls()
        for decl in image["decls"]:
            if decl["kind"] not in (1, 3) or decl["slot"] < 1000:
                continue
            if decl["ty"] not in (1, 2, 3):
                continue
            init = self._ysv_init_value(decl, evaluate=True)
            self.decl_var(
                decl["slot"],
                decl["ty"],
                dims=tuple(decl["dims"]),
                init=[init],
            )
            self.active_store_slots.add(decl["slot"])
            if decl["slot"] not in self.var_slots:
                self.var_slots.append(decl["slot"])
        return image

    def declare_script_locals(self, script_id):
        image = self._ysv_decls()
        for decl in image["decls"]:
            if decl["kind"] != 2 or decl["file_id"] != script_id:
                continue
            if decl["slot"] < 526 or decl["ty"] not in (1, 2, 3):
                continue
            slot = decl["slot"]
            self._dirty_slots.add(slot)
            if slot in self.active_store_slots:
                continue
            init = self._ysv_init_value(decl, evaluate=True)
            self.decl_var(
                slot,
                decl["ty"],
                dims=tuple(decl["dims"]),
                init=[init],
            )
            self.active_store_slots.add(slot)

    def declare_all_ysv(self):
        image = self._ysv_decls()
        for decl in image["decls"]:
            if decl["ty"] not in (1, 2, 3):
                continue
            init = self._ysv_init_value(decl)
            self.decl_var(
                decl["slot"],
                decl["ty"],
                dims=tuple(decl["dims"]),
                init=[init],
            )
        return image

    def declare_ysv(self, slot, script_id=None):
        image = self._ysv_decls()
        candidates = [
            decl
            for decl in image["decls"]
            if decl["slot"] == slot
            and (
                script_id is None
                or decl["kind"] in (1, 3)
                or decl["file_id"] == script_id
            )
        ]
        if not candidates:
            raise KeyError(f"slot {slot} is not declared by ysv.ybn")
        decl = next(
            (d for d in candidates if d["kind"] in (1, 3)),
            candidates[0],
        )
        vtype = decl["ty"] if decl["ty"] in (1, 2, 3) else 1
        init = self._ysv_init_value(decl)
        desc = self.decl_var(slot, vtype, dims=tuple(decl["dims"]), init=[init])
        if slot not in self.var_slots:
            self.var_slots.append(slot)
        return desc

    def load_ystb(self, script_id, path=None):
        source = path or (extracted_ysbin(WORK_ROOT) / f"yst{script_id:05d}.ybn")
        parsed = uc_ystb.read_ystb(source, _SCRIPT_NAMES)
        count = parsed["count"]
        inst = parsed["inst"]
        handlers = self.raw_alloc((count + 1) * 4)
        argc = self.raw_alloc(count + 1)
        argptrs = self.raw_alloc((count + 1) * 4)
        expr = self.raw_alloc(max(len(parsed["args_data"]), 1))
        pool = self.raw_alloc(max(len(parsed["args_index"]), 1))
        lines = self.raw_alloc(count * 4 + 4)
        group = self.raw_alloc(8)
        self.u.mem_write(expr, parsed["args_data"])
        args_index = parsed["args_index"]
        self.u.mem_write(pool, args_index)
        self.u.mem_write(lines, parsed["lines"][: count * 4])
        arg_at = 0
        arg_offsets = []
        for pc in range(count):
            arg_offsets.append(arg_at)
            opcode = inst[pc * 4]
            argc_pc = inst[pc * 4 + 1]
            name = _SCRIPT_NAMES[opcode]
            if name in HANDLERS:
                self._prepare_command(name)
            handler = HANDLERS[name][1] if name in HANDLERS else self._noop_handler()
            self.handler_addrs.add(handler)
            self._hook_addresses((handler,))
            self.e.p32(handlers + pc * 4, handler)
            self.u.mem_write(argc + pc, bytes((argc_pc,)))
            self.e.p32(argptrs + pc * 4, pool + arg_at)
            if not GAME and name in COMMANDS:
                remap = self._keyword_remap(name)
                for slot in range(argc_pc):
                    at = arg_at + slot * 12
                    kw = struct.unpack_from("<H", args_index, at)[0]
                    new_kw = remap[kw] if kw < len(remap) else kw
                    self.u.mem_write(pool + at, struct.pack("<H", new_kw))
            if name == "GOSUB":
                if not self.labels_loaded:
                    self.load_ysl()
                for slot in range(argc_pc):
                    at = arg_at + slot * 12
                    kw = struct.unpack_from("<H", args_index, at)[0]
                    if kw != 0:
                        continue
                    self.u.mem_write(pool + at + 2, b"\x00\x00")
                    _, _, _, ln, off = struct.unpack_from("<BBHII", args_index, at)
                    payload = parsed["args_data"][off : off + ln]
                    if len(payload) < 3 or payload[0] != 0x4D:
                        continue
                    quoted = payload[3 : 3 + struct.unpack_from("<H", payload, 1)[0]]
                    if len(quoted) >= 2 and quoted[0] == 0x22 and quoted[-1] == 0x22:
                        quoted = quoted[1:-1]
                    index = self.label_indices.get(quoted)
                    if index is not None:
                        self.u.mem_write(pool + at + 2, struct.pack("<H", index))
            if name == "GO":
                if not self.labels_loaded:
                    self.load_ysl()
                for slot in range(argc_pc):
                    at = arg_at + slot * 12
                    kw = struct.unpack_from("<H", args_index, at)[0]
                    if kw != 0:
                        continue
                    _, _, _, ln, off = struct.unpack_from("<BBHII", args_index, at)
                    payload = parsed["args_data"][off : off + ln]
                    if len(payload) < 3 or payload[0] != 0x4D:
                        continue
                    quoted = payload[3 : 3 + struct.unpack_from("<H", payload, 1)[0]]
                    if len(quoted) >= 2 and quoted[0] == 0x22 and quoted[-1] == 0x22:
                        quoted = quoted[1:-1]
                    index = self.label_indices.get(quoted)
                    if index is not None:
                        self.e.p32(pool + at + 4, 0x10000000 | index)
            arg_at += argc_pc * 12
        self.e.p32(handlers + count * 4, SENTINEL_STUB)
        self.u.mem_write(argc + count, b"\x00")
        self.e.p32(argptrs + count * 4, pool)
        self.e.p32(group, handlers)
        self.e.p32(group + 4, handlers)
        return {
            "group": group,
            "argc": argc,
            "argptrs": argptrs,
            "expr": expr,
            "lines": lines,
            "handlers": handlers,
            "length": count,
            "script_id": script_id,
            "version": parsed["version"],
            "key": parsed["key"],
            "inst": inst,
            "args_index": args_index,
            "args_data": parsed["args_data"],
            "arg_offsets": arg_offsets,
        }

    def compile(self, commands):
        handlers = self.raw_alloc(max(len(commands) + 1, 1) * 4)
        group = self.raw_alloc(8)
        argc = self.raw_alloc(max(len(commands) + 1, 1))
        argptrs = self.raw_alloc((len(commands) + 1) * 4)
        expr_base = self.raw_alloc(0x2000)
        records_base = self.raw_alloc(max(len(commands) + 1, 1) * 0x100)
        expr_at = 0
        for pc, (name, args) in enumerate(commands):
            if name == "LET":
                cmd_id, handler, _ = self._prepare_command("LET")
                recs = bytearray()
                for left, right in args:
                    for raw, typ, op in (left, right):
                        off = expr_at
                        self.u.mem_write(expr_base + expr_at, raw)
                        expr_at += len(raw)
                        recs += struct.pack("<BBBBII", 0, 0, typ, op, len(raw), off)
            else:
                cmd_id, handler, _ = self._prepare_command(name)
                recs = bytearray()
                for kw_name, raw, vtype, op in args:
                    kw = self._kw_index(name, kw_name)
                    off = expr_at
                    self.u.mem_write(expr_base + expr_at, raw)
                    expr_at += len(raw)
                    recs += struct.pack("<BBBBII", kw, 0, vtype, op, len(raw), off)
            rec = records_base + pc * 0x100
            self.u.mem_write(rec, bytes(recs))
            self.e.p32(argptrs + pc * 4, rec)
            self.u.mem_write(argc + pc, bytes([len(args)]))
            self.e.p32(handlers + pc * 4, handler)
        self.e.p32(argptrs + len(commands) * 4, records_base)
        self.u.mem_write(argc + len(commands), b"\x00")
        self.e.p32(handlers + len(commands) * 4, SENTINEL_STUB)
        self.e.p32(group, handlers)
        self.e.p32(group + 4, handlers)
        return {
            "group": group,
            "argc": argc,
            "argptrs": argptrs,
            "expr": expr_base,
            "handlers": handlers,
            "argc_addr": argc,
            "argptrs_addr": argptrs,
            "expr_addr": expr_base,
            "handlers_addr": handlers,
            "length": len(commands),
        }

    def patch_if(self, script, pc, else_pc, endif_pc):
        rec = self.r32(script["argptrs"] + pc * 4)
        self.e.p32(rec + 0x10, else_pc)
        self.e.p32(rec + 0x1C, endif_pc)

    def create_task(self, name, script, z=1, wait_frames=0, wait_deadline=0):
        ctx = self.raw_alloc(0x9000)
        node = self.raw_alloc(0x100)
        self.ctx_names[ctx] = name
        self.e.p32(ctx + 0, 1)
        self.e.p32(ctx + 4, 0)
        self.e.p32(ctx + 0x8010, 0)
        self.e.p32(ctx + 0x8014, script["group"])
        self.e.p32(ctx + 0x8018, script["argc"])
        self.e.p32(ctx + 0x801C, script["argptrs"])
        self.e.p32(ctx + 0x8020, script["expr"])
        self.e.p32(ctx + 0x8024, script.get("lines", self.raw_alloc(0x100)))
        if "script_id" in script:
            self.u.mem_write(ctx + 0x8028, struct.pack("<H", script["script_id"]))
        self.u.mem_write(ctx + 0x8004, b"\x01\x01")
        self.e.p32(ctx + 0x8008, wait_frames)
        self.e.p32(ctx + 0x800C, wait_deadline)
        self.e.p32(node + 0x34, ctx)
        self.e.p32(node + 0x28, z & 0xFFFFFFFF)
        self.e.p32(node + 0x2C, (z >> 32) & 0xFFFFFFFF)
        self.tasks.append(
            {
                "name": name,
                "node": node,
                "ctx": ctx,
                "z": z,
                "script": script,
            }
        )
        return ctx, node

    def make_manager(self, tasks):
        manager = self.raw_alloc(0x100)
        self.e.p32(manager + 0x20, len(tasks))
        ordered = sorted(range(len(tasks)), key=lambda i: (tasks[i]["z"], i))
        head = 0
        prev = 0
        for i in ordered:
            node = tasks[i]["node"]
            self.e.p32(node + 0x10, manager)
            self.e.p32(node + 0x08, prev)
            self.e.p32(node + 0x0C, 0)
            if prev:
                self.e.p32(prev + 0x0C, node)
            else:
                head = node
            prev = node
        self.e.p32(manager, head)
        self.manager = manager
        return manager

    def enable_task_manager(self):
        if self.task_root:
            return self.task_root
        root = self.raw_alloc(0x100)
        self.task_root = root
        self.manager = root
        self.e.p32(ROOT_ADDR, root)
        self.e.p32(root + 0x28, 100)
        self.e.p32(root + 0x2C, 0)
        self.e.p32(TASK_LIST_ADDR, self.raw_alloc(0x1000))
        self.e.p32(_G[0x7E04C8], 0)
        if self._script_table is None:
            self._script_table = self.raw_alloc(600 * 4)
        self.e.p32(SCRIPTS_ADDR, self._script_table)
        return root

    def attach_task_to_root(self, task):
        self.enable_task_manager()
        z = task["z"]
        self.u.reg_write(UC_X86_REG_EAX, self.task_root)
        self.u.reg_write(UC_X86_REG_EDX, task["node"])
        self.e.cdecl(
            LINK_TASK,
            [0, 0, z & 0xFFFFFFFF, (z >> 32) & 0xFFFFFFFF],
        )

    def sync_tasks_from_root(self):
        if not self.task_root:
            return
        tasks = []
        seen = set()
        node = self.r32(self.task_root)
        while node and node not in seen and len(tasks) < 256:
            seen.add(node)
            ctx = self.r32(node + 0x34)
            if ctx:
                name_ptr = self.r32(node + 0x14)
                if name_ptr:
                    name = bytes(self.u.mem_read(name_ptr, 256)).split(b"\x00")[0]
                    name = name.decode("cp932", "replace")
                else:
                    name = self.ctx_names.get(ctx, hex(ctx))
                self.ctx_names[ctx] = name
                script_id = struct.unpack("<H", self.u.mem_read(ctx + 0x8028, 2))[0]
                tasks.append(
                    {
                        "name": name,
                        "node": node,
                        "ctx": ctx,
                        "z": self.i64(node + 0x28),
                        "script": self.script_registry.get(script_id, {}),
                    }
                )
            node = self.r32(node + 0x0C)
        self.tasks = tasks

    def _task_order(self):
        order = []
        node = self.r32(self.manager) if self.manager else 0
        seen = set()
        while node and node not in seen and len(order) < 64:
            seen.add(node)
            ctx = self.r32(node + 0x34)
            name = self.ctx_names.get(ctx)
            if name is None:
                name_ptr = self.r32(node + 0x14)
                if name_ptr:
                    raw = bytes(self.u.mem_read(name_ptr, 256)).split(b"\x00")[0]
                    name = raw.decode("cp932", "replace")
                    self.ctx_names[ctx] = name
                else:
                    name = hex(node)
            order.append(name)
            node = self.r32(node + 0x0C)
        return order

    def _task_state(self, task):
        ctx = task["ctx"]
        return {
            "name": task["name"],
            "script": struct.unpack("<H", self.u.mem_read(ctx + 0x8028, 2))[0],
            "pc": self.r32(ctx + 0x8010),
            "timestamp": [self.r32(ctx), self.r32(ctx + 4)],
            "wait_frames": self.r32(ctx + 0x8008),
            "wait_deadline": self.r32(ctx + 0x800C),
            "priority": self.i64(task["node"] + 0x28),
            "enabled": bool(self.u.mem_read(ctx + 0x8004, 1)[0]),
            "active": bool(self.u.mem_read(ctx + 0x8005, 1)[0]),
            "vars": {str(slot): self._snap_var(slot) for slot in self.var_slots},
        }

    def start_command_trace(
        self, path, max_commands=None, var_slots=None, store_digest=False, enabled=True
    ):
        self.stop_command_trace()
        self.trace_file = (
            open(path, "w", encoding="utf-8", buffering=1) if enabled else None
        )
        self.trace_count = 0
        self.command_count = 0
        self.count_only = not enabled
        self.trace_max = max_commands
        self.trace_var_slots = list(var_slots or [])
        self.trace_store_digest = store_digest
        self._dirty_slots.clear()
        if store_digest:
            self._reset_store_fingerprint()
        return self.trace_file

    def stop_command_trace(self):
        if self.trace_file is not None:
            self.trace_file.close()
            self.trace_file = None
        self.count_only = False

    def _write_trace_command(self, ctx):
        command = self.current_command.pop(ctx, None)
        if command is None:
            return
        name, script_id, pc, node = command
        self.command_count += 1
        self.last_command = {
            "task": self.ctx_names.get(ctx, hex(ctx)),
            "script": script_id,
            "pc": pc,
            "name": name,
        }
        if self.trace_file is None:
            if self.count_only and self.command_count % 100000 == 0:
                print(
                    json.dumps(
                        {
                            "progress_commands": self.command_count,
                            "frame_ts": self.frame_ts,
                            "last_command": self.last_command,
                        }
                    ),
                    file=sys.stderr,
                    flush=True,
                )
            if self.trace_max is not None and self.command_count >= self.trace_max:
                raise CommandBudgetExceeded(self.command_count)
            return
        self.trace_count += 1
        record = {
            "index": self.trace_count,
            "frame": self.frame_ts + 1,
            "task": self.ctx_names.get(ctx, hex(ctx)),
            "script": script_id,
            "pc": pc,
            "name": name,
            "post_script": struct.unpack("<H", self.u.mem_read(ctx + 0x8028, 2))[0],
            "post_pc": self.r32(ctx + 0x8010),
            "clock": self.clock,
            "frame_ts": self.frame_ts,
            "wait_frames": self.r32(ctx + 0x8008),
            "wait_deadline": self.r32(ctx + 0x800C),
            "priority": self.i64(node + 0x28) if node else 0,
            "enabled": bool(self.u.mem_read(ctx + 0x8004, 1)[0]),
            "active": bool(self.u.mem_read(ctx + 0x8005, 1)[0]),
            "finished": False,
            "if_depth": self.u.mem_read(ctx + 0xA, 1)[0],
            "loop_depth": self.u.mem_read(ctx + 0x550, 1)[0],
            "gosub_depth": self.u.mem_read(ctx + 0x24D, 1)[0],
            "task_order": self._task_order(),
            "vars": {str(slot): self._snap_var(slot) for slot in self.trace_var_slots},
        }
        if self.trace_store_digest:
            self._update_store_fingerprint()
            record["store_slots"] = self._store_slots()
            record["store_fingerprint"] = self._store_fingerprint()
        self.trace_file.write(json.dumps(record, ensure_ascii=False) + "\n")
        if self.trace_max is not None and self.trace_count >= self.trace_max:
            raise CommandBudgetExceeded(self.trace_count)

    def _write_compact_row(self, ctx):
        self._collect_written_slots(ctx)
        command = self.current_command.pop(ctx, None)
        if command is None:
            return
        name, script_id, pc, node = command
        self.command_count += 1
        self.trace_count += 1
        self.last_command = {
            "task": self.ctx_names.get(ctx, hex(ctx)),
            "script": script_id,
            "pc": pc,
            "name": name,
        }
        self._update_store_fingerprint()
        order = "|".join(self._task_order())
        dl = self.r32(ctx + 0x800C)
        en = self.u.mem_read(ctx + 0x8004, 1)[0]
        ac = self.u.mem_read(ctx + 0x8005, 1)[0]
        row = (
            f"{script_id}\t{pc}\t{name}\t{self.ctx_names.get(ctx, hex(ctx))}"
            f"\t{self.r32(ctx + 0x8008)}\t{dl}\t{self.i64(node + 0x28) if node else 0}"
            f"\t{en}\t{ac}\t0\t{self.u.mem_read(ctx + 0xA, 1)[0]}"
            f"\t{self.u.mem_read(ctx + 0x550, 1)[0]}\t{self.u.mem_read(ctx + 0x24D, 1)[0]}"
            f"\t{self.clock}\t{self._store_slots()}\t{self._store_fingerprint()}\t{order}\n"
        )
        import hashlib

        raw = row.encode("utf-8")
        self.compact_chain[:] = hashlib.sha256(bytes(self.compact_chain) + raw).digest()
        self.compact_count += 1
        self.compact_trace_file.write(row)
        if self.compact_count % 8192 == 0:
            self.compact_trace_file.flush()
        if self.trace_max is not None and self.compact_count >= self.trace_max:
            raise CommandBudgetExceeded(self.compact_count)

    def step_frame(self, clock=None, record_commands=False):
        if clock is not None:
            self.clock = clock
        self.record_commands = record_commands
        self.command_snapshots = []
        frame_ts = self.frame_ts
        self.u.mem_write(_G[0x7E0274], b"\x00")
        self.u.mem_write(_G[0x7E05E8], b"\x00")
        self.sentinel_hits = []
        self.query_values = []
        self.label_lookups = []
        scheduler_passes = 0
        while True:
            self.e.p32(_G[0x7E06C0], 0)
            self.e.p32(_G[0x7E0158], self.frame_ts)
            self.e.p32(_G[0x7E015C], 0)
            self.e.custom(LOOP, self.manager, 0, 0, [])
            scheduler_passes += 1
            if self.compact_trace_file is not None:
                for ctx in list(self.current_command):
                    self._write_compact_row(ctx)
            elif self.trace_file is not None or self.count_only:
                for ctx in list(self.current_command):
                    self._write_trace_command(ctx)
            self.frame_ts += 1
            if self.r32(_G[0x7E06C0]) == 0:
                break
            if scheduler_passes >= 10000:
                raise RuntimeError("scheduler rerun limit exceeded")
        self.sync_tasks_from_root()
        snap = {
            "frame_ts": frame_ts,
            "scheduler_passes": scheduler_passes,
            "clock": self.clock,
            "sentinel": list(self.sentinel_hits),
            "queries": list(self.query_values),
            "tasks": {t["name"]: self._task_state(t) for t in self.tasks},
            "errors": list(self.errors),
        }
        if record_commands:
            snap["commands"] = list(self.command_snapshots)
        self.record_commands = False
        return snap


def let(slot, raw, op=0, typ=1):
    return ("LET", [((pkt_var(slot), typ, op), (raw, typ, 0))])


def cmd(name, *args):
    return (name, [(kw, raw, vtype, op) for kw, raw, vtype, op in args])


def cg_arg(name, kw, raw, vtype=0, op=0):
    return (kw, raw, vtype, op)
