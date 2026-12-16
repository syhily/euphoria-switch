#!/usr/bin/env python3
"""Game-build twin of the `uc_let.Let` / `uc_flow.Flow` harnesses for the VM-level suites (LET,
control flow, input loop): the same descriptor layout, raw record setup and evaluator entries on
`uc_cmd.CmdHarness`, every address through the generated maps (`game_map`) or the command
harness's own table (`uc_cgact_game.G`)."""

import struct
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EDX, UC_X86_REG_ESP
import game_map
from uc_cmd import CmdHarness, VARS_SLOT, STR_EVAL_SLOTS, STR_EVAL, PC
from uc_cgact_game import G

LET_HANDLER = game_map.handler(0x43ED98)
INT_EVAL, FLT_EVAL = game_map.game_function(0x41D890), G["eval_flt"]
FLT_SLOT = game_map.startup_eval_table()[0x7E064C][0]
LABEL_SLOT = STR_EVAL_SLOTS[3]
TEXT_CTX = game_map.union_displacement(0x7E0584, lambda c: True)
LABELS = game_map.union_displacement(0x7E073C, lambda c: True)
TIME_IAT = game_map.iat_slot(0x56D3DC)
KW_TYPES, KW_STRS = G["kw_types"], G["kw_strs"]
TASK_HELPERS = (
    game_map.handler_callees(0x4484F0)[0x4495BD],
    game_map.game_function(0x4499C4),
)


class Let(CmdHarness):
    def __init__(self):
        super().__init__()
        self.vars = self.DATA + 0x8000
        self.desc = self.DATA + 0x9000
        self.e.p32(VARS_SLOT, self.vars)
        for slot in range(526):
            d = self.desc + slot * 0x38
            self.e.p32(self.vars + slot * 4, d)
            self.u.mem_write(d, b"\0" * 0x38)
            self.u.mem_write(d, bytes([3 if slot in (100, 101) else 1]))
        self.TXT = self.DATA + 0x10000
        self.e.p32(TEXT_CTX, self.TXT)
        self.e.p32(self.TXT + 0x38, self.DATA + 0x11000)
        self.e.p32(self.TXT + 0x3C, self.DATA + 0x12000)
        d = self.DATA + 0x25000
        self.u.mem_write(d, b"\0" * 0x38)
        self.u.mem_write(d, b"\x01\x01")
        self.e.p32(self.vars + 1000 * 4, d)
        self.e.p32(d + 4, 1024)
        self.e.p32(d + 0x30, self.DATA + 0x22000)

    def ref(self, slot, index=None):
        raw = (
            bytes([0x56 if index is not None else 0x48])
            + b"\x03\x00"
            + bytes([0x40])
            + struct.pack("<H", slot)
        )
        if index is not None:
            self.u.mem_write(self.DATA + 0x22000, struct.pack("<q", index) * 1024)
            raw += (
                b"\x56\x03\x00\x40"
                + struct.pack("<H", 1000)
                + b"\x42\x01\x00\x01"
                + b"\x29\x01\x00\x00"
                + b"\x29\x01\x00\x00"
            )
        return raw

    def rhs_int(self, v):
        return b"\x4c\x08\x00" + struct.pack("<q", v)

    def rhs_float(self, v):
        return b"\x46\x08\x00" + struct.pack("<d", v)

    def rhs_str(self, s):
        return b"\x4d" + struct.pack("<H", len(s)) + s

    def eval_int(self, raw):
        self.u.mem_write(self.DATA + 0x20000, raw)
        self.e.cdecl(INT_EVAL, [self.DATA + 0x20000, len(raw)])
        v = self.u.reg_read(UC_X86_REG_EAX) | (self.u.reg_read(UC_X86_REG_EDX) << 32)
        return v - (1 << 64) if v >> 63 else v

    def eval_str(self, raw):
        dest = self.DATA + 0x21000
        self.u.mem_write(self.DATA + 0x20000, raw)
        self.e.cdecl(STR_EVAL, [dest, self.DATA + 0x20000, len(raw)])
        return bytes(self.u.mem_read(dest, 4096)).split(b"\0")[0], self.u.reg_read(
            UC_X86_REG_EAX
        )

    def run(self, slot, rhs, rhs_type=1, index=None):
        left = self.ref(slot, index)
        recs = bytearray()
        expr = bytearray()
        for raw, typ in ((left, 1), (rhs, rhs_type)):
            off = len(expr)
            expr += raw
            recs += struct.pack("<BBHII", 0, 0, typ, len(raw), off)
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801C, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000, b"\x02")
        self.e.p32(self.DATA + 0x4000, self.DATA + 0x2000)
        self.e.p32(PC, 0)
        self.e.cdecl(LET_HANDLER, [])
        return self.u.reg_read(UC_X86_REG_EAX)


class Flow(Let):
    def _hook_code(self, u, a, size, ud):
        if a == 0xF000600:
            self._ret(1000)
            return
        if a in TASK_HELPERS:
            self._ret(0)
            return
        if a == 0xF000100:
            esp = u.reg_read(UC_X86_REG_ESP)
            dst, src, n = self.r32(esp + 4), self.r32(esp + 8), self.r32(esp + 12)
            b = bytes(u.mem_read(src, n))
            u.mem_write(dst, b + b"\0")
            self._ret(n)
            return
        super()._hook_code(u, a, size, ud)

    def label(self, pc=0x4000, script=2, if_depth=4, loop_depth=5):
        table = self.DATA + 0x26000
        rec = self.DATA + 0x26100
        self.e.p32(LABELS, table)
        self.e.p32(table, rec)
        self.e.p32(rec + 8, pc)
        self.u.mem_write(rec + 0xC, struct.pack("<H", script))
        self.u.mem_write(rec + 0xE, bytes([if_depth, loop_depth]))
        return rec

    def execute(
        self,
        addr,
        cmd,
        args,
        raw_mode=False,
        pc=0x100,
        string_label=False,
        type_overrides=None,
    ):
        recs = bytearray()
        expr = bytearray()
        for kw, raw, typ, data in args:
            off = len(expr)
            expr += raw
            recs += struct.pack(
                "<BBHII", kw, 0, typ, len(raw) if data is None else data, off
            )
        self.u.mem_write(self.DATA + 0x100, b"\0" * 0x100)
        self.u.mem_write(self.DATA + 0x200, b"\0" * 0x100)
        if raw_mode:
            self.u.mem_write(self.DATA + 0x100, b"\x02" * 0x100)
        if string_label:
            self.u.mem_write(self.DATA + 0x100, b"\x01")
            self.e.p32(LABEL_SLOT, 0xF000100)
        for kw, typ in (type_overrides or {}).items():
            self.u.mem_write(self.DATA + 0x100 + kw, bytes([typ]))
        self.e.p32(FLT_SLOT, FLT_EVAL)
        table_id = game_map.game_command(cmd)
        self.e.p32(KW_TYPES, self.DATA + 0x500)
        self.e.p32(KW_STRS, self.DATA + 0x600)
        self.e.p32(self.DATA + 0x500 + table_id * 4, self.DATA + 0x100)
        self.e.p32(self.DATA + 0x600 + table_id * 4, self.DATA + 0x200)
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801C, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000 + pc, bytes([len(args)]))
        self.e.p32(self.DATA + 0x4000 + pc * 4, self.DATA + 0x2000)
        self.e.p32(self.CTX + 0x8010, pc)
        self.e.p32(PC, pc)
        self.e.p32(TIME_IAT, 0xF000600)
        persist = getattr(self, "persist", None)
        if persist is not None:
            self.next_alloc = persist
        self.e.cdecl(addr, [])
        if persist is not None:
            self.persist = self.next_alloc
        return self.u.reg_read(UC_X86_REG_EAX)

    def i64(self, v):
        return b"\x4c\x08\x00" + struct.pack("<q", v)

    def q64(self, a):
        return struct.unpack("<q", self.u.mem_read(a, 8))[0]

    def state(self):
        return {
            "pc": self.r32(self.CTX + 0x8010),
            "if_depth": self.u.mem_read(self.CTX + 0xA, 1)[0],
            "loop_depth": self.u.mem_read(self.CTX + 0x550, 1)[0],
        }


_LET_PAIRS = game_map.operand_pairs(0x43ED98, LET_HANDLER, 0x1000)


def let_global(sdk_addr):
    """The game twin of a global the LET handler reads/writes (its own operand pairs, singleton)."""
    got = _LET_PAIRS.get(sdk_addr, ())
    if len(got) != 1:
        raise KeyError(f"{sdk_addr:#x}: LET handler pairs {got}")
    return got[0]


def union(sdk_addr):
    """The game twin of a global through the engine-wide pair."""
    return game_map.union_displacement(sdk_addr, lambda c: True)
