#!/usr/bin/env python3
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

import struct
import sys

from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP
from unicorn import UC_HOOK_CODE

from common import EVIDENCE_ROOT, WORK_ROOT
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
LABEL_LOOKUP = game_map.game_function(0x4499C4) if GAME else 0x4499C4
LABELS_ADDR = (
    game_map.union_displacement(0x7E073C, lambda c: True)
    if GAME
    else 0x7E073C
)
ENSURE_SCRIPT = 0x44A75D if GAME else 0x4495BD
SCRIPTS_ADDR = (
    game_map.union_displacement(0x7E04D4, lambda c: True)
    if GAME
    else 0x7E04D4
)
_YSC_ENTRIES = dec.parse_ysc(WORK_ROOT / "gamefull" / "ysbin" / "ysc.ybn")[1]
_SCRIPT_NAMES = [name for name, _ in _YSC_ENTRIES]
_GAME_COMMANDS = {name: args for name, args in _YSC_ENTRIES}


def _sdk_commands():
    import re

    text = (
        EVIDENCE_ROOT.parent / "commands" / "YSCD-0474.txt"
    ).read_bytes().decode("latin-1")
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


class TaskLoop(Oracle):
    def __init__(self):
        super().__init__()
        self._init_let_tables()
        self.clock = 0
        self.cursor = (0, 0)
        self.sentinel_hits = []
        self.ctx_names = {}
        self.var_slots = []
        self.cmd_tables = {}
        self.bump = 0x14600000
        self.frame_ts = 0
        self.manager = 0
        self.tasks = []
        self._hook_addresses(
            (
                SENTINEL_STUB,
                CLOCK_STUB,
                CURSOR_STUB,
                AFTER_HANDLER_FAST,
                AFTER_HANDLER_NORMAL,
                LABEL_LOOKUP,
                ENSURE_SCRIPT,
            )
        )
        self.label_indices = {}
        self.label_records = []
        self.label_lookups = []
        self.labels_loaded = False
        self.script_registry = {}
        self._script_table = None
        self.command_snapshots = []
        self.record_commands = False
        self._skip_snapshot = False
        self.e.p32(TIME_IAT, CLOCK_STUB)
        self.e.p32(CURSOR_IAT, CURSOR_STUB)
        self.u.mem_write(
            SENTINEL_STUB, b"\xb8\xff\xff\xff\xff\xc2\x00\x00"
        )
        self.u.mem_write(CLOCK_STUB, b"\x90")
        self.u.mem_write(CURSOR_STUB, b"\x90")
        self._stub_hook = self.u.hook_add(UC_HOOK_CODE, self._sched_stub)
        self.u.mem_write(_G[0x596700], b"\x00")
        self.u.mem_write(_G[0x7E0288], b"\x01")
        self.u.mem_write(_G[0x7E05E8], b"\x00")
        self.u.mem_write(_G[0x7E0274], b"\x00")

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
            for i in range(total):
                p = struct.unpack_from("<I", raw_ptrs, i * 4)[0]
                if p == 0:
                    cell = b""
                elif self.u.mem_read(p, 1)[0] == 0:
                    cell = b""
                else:
                    cell = self.cstr(p)
                    if isinstance(cell, str):
                        cell = cell.encode("latin-1")
                h.update(struct.pack("<I", len(cell)))
                h.update(cell)
        return h.hexdigest()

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

    def _hook_code(self, u, a, size, ud):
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
        if a == CLOCK_STUB:
            self._ret(self.clock & 0xFFFFFFFF)
            return
        if a == CURSOR_STUB:
            esp = u.reg_read(UC_X86_REG_ESP)
            dst = self.r32(esp + 4)
            self.u.mem_write(
                dst, struct.pack("<2i", self.cursor[0], self.cursor[1])
            )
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
                except Exception:
                    self._ret(0)
                    return
            self._ret(1)
            return
        if a in (AFTER_HANDLER_FAST, AFTER_HANDLER_NORMAL):
            if self.record_commands and not self._skip_snapshot:
                ctx = self.r32(_G[0x7E04C4])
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
                            str(slot): self._snap_var(slot)
                            for slot in self.var_slots
                        },
                    }
                )
            self._skip_snapshot = False
            return
        super()._hook_code(u, a, size, ud)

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
        table_id = game_map.game_command(cmd_id) if GAME else cmd_id
        types = self.raw_alloc(0x100)
        kinds = self.raw_alloc(0x100)
        for i, (_, flag, kind) in enumerate(COMMANDS[name]):
            self.u.mem_write(types + i, bytes([1 if flag & 1 else 0]))
            self.u.mem_write(kinds + i, bytes([kind]))
        self.e.p32(self.DATA + 0x500 + table_id * 4, types)
        self.e.p32(self.DATA + 0x600 + table_id * 4, kinds)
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
        return 0x445BF0 if GAME else 0x4905C0

    def _keyword_remap(self, name):
        game_names = [arg for arg, _, _ in _GAME_COMMANDS.get(name, [])]
        sdk_names = [arg for arg, _, _ in COMMANDS.get(name, [])]
        by_name = {arg: i for i, arg in enumerate(sdk_names) if arg}
        return [by_name.get(arg, i) for i, arg in enumerate(game_names)]

    def load_ysl(self):
        image = uc_ysl.read_ysl(
            WORK_ROOT / "gamefull" / "ysbin" / "ysl.ybn"
        )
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
            self.u.mem_write(
                rec + 0xC, struct.pack("<H", entry["script_id"])
            )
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
        self.script_registry[script_id] = script
        return desc

    def _ysv_decls(self):
        if not hasattr(self, "_ysv_cache"):
            self._ysv_cache = uc_ysv.read_ysv(
                WORK_ROOT / "gamefull" / "ysbin" / "ysv.ybn"
            )
        return self._ysv_cache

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
        init = decl["init"]
        if init is None:
            init = 0 if vtype == 1 else (0.0 if vtype == 2 else b"")
        desc = self.decl_var(
            slot, vtype, dims=tuple(decl["dims"]), init=[init]
        )
        if slot not in self.var_slots:
            self.var_slots.append(slot)
        return desc

    def load_ystb(self, script_id, path=None):
        source = path or (
            WORK_ROOT / "gamefull" / "ysbin" / f"yst{script_id:05d}.ybn"
        )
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
        for pc in range(count):
            opcode = inst[pc * 4]
            argc_pc = inst[pc * 4 + 1]
            name = _SCRIPT_NAMES[opcode]
            handler = (
                HANDLERS[name][1] if name in HANDLERS else self._noop_handler()
            )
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
                        recs += struct.pack(
                            "<BBBBII", 0, 0, typ, op, len(raw), off
                        )
            else:
                cmd_id, handler, _ = self._prepare_command(name)
                recs = bytearray()
                for kw_name, raw, vtype, op in args:
                    kw = self._kw_index(name, kw_name)
                    off = expr_at
                    self.u.mem_write(expr_base + expr_at, raw)
                    expr_at += len(raw)
                    recs += struct.pack(
                        "<BBBBII", kw, 0, vtype, op, len(raw), off
                    )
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
        self.e.p32(
            ctx + 0x8024, script.get("lines", self.raw_alloc(0x100))
        )
        if "script_id" in script:
            self.u.mem_write(
                ctx + 0x8028, struct.pack("<H", script["script_id"])
            )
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

    def _task_order(self):
        order = []
        node = self.r32(self.manager) if self.manager else 0
        seen = set()
        while node and node not in seen and len(order) < 64:
            seen.add(node)
            order.append(self.ctx_names.get(self.r32(node + 0x34), hex(node)))
            node = self.r32(node + 0x0C)
        return order

    def _task_state(self, task):
        ctx = task["ctx"]
        return {
            "name": task["name"],
            "pc": self.r32(ctx + 0x8010),
            "timestamp": [self.r32(ctx), self.r32(ctx + 4)],
            "wait_frames": self.r32(ctx + 0x8008),
            "wait_deadline": self.r32(ctx + 0x800C),
            "vars": {
                str(slot): self._snap_var(slot) for slot in self.var_slots
            },
        }

    def step_frame(self, clock=None, record_commands=False):
        if clock is not None:
            self.clock = clock
        self.record_commands = record_commands
        self.command_snapshots = []
        self.e.p32(_G[0x7E0158], self.frame_ts)
        self.e.p32(_G[0x7E015C], 0)
        self.u.mem_write(_G[0x7E0274], b"\x00")
        self.u.mem_write(_G[0x7E05E8], b"\x00")
        self.sentinel_hits = []
        self.query_values = []
        self.label_lookups = []
        self.e.custom(LOOP, self.manager, 0, 0, [])
        snap = {
            "frame_ts": self.frame_ts,
            "clock": self.clock,
            "sentinel": list(self.sentinel_hits),
            "queries": list(self.query_values),
            "tasks": {t["name"]: self._task_state(t) for t in self.tasks},
            "errors": list(self.errors),
        }
        if record_commands:
            snap["commands"] = list(self.command_snapshots)
        self.record_commands = False
        self.frame_ts += 1
        return snap


def let(slot, raw, op=0, typ=1):
    return ("LET", [((pkt_var(slot), typ, op), (raw, typ, 0))])


def cmd(name, *args):
    return (name, [(kw, raw, vtype, op) for kw, raw, vtype, op in args])


def cg_arg(name, kw, raw, vtype=0, op=0):
    return (kw, raw, vtype, op)
