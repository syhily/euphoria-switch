#!/usr/bin/env python3
"""CGACT harness for the game build (game/euphoriaHD.exe), the address-for-address twin of
uc_kernels.Engine + uc_cgact.CGAct + uc_cg.CG + run_cgact_pixels.Pixels.

Every address below was derived from the SDK build by masked byte matching
(reverse/scripts/map_sdk_to_game.py, reverse/evidence/sdk_game_map.json) and by pairing the
absolute operands of matched functions instruction by instruction, so no game address here is a
guess: function bodies match with only relocations wildcarded, and data addresses come from the
same instruction index in both builds.
"""

import json
import struct
from pathlib import Path
from collections import deque

import pefile
from unicorn import UC_HOOK_CODE, UC_HOOK_MEM_UNMAPPED
from unicorn.x86_const import *

from common import EVAL_TAGS, REVERSE_ROOT, new_uc
import uc_coverage

EVAL_TAGS_GAME = Path(__file__).with_name("eval_tags_game.json")

from paths import game_exe_path as _game_exe_path
GAME_EXE = _game_exe_path(verify=False)

G = dict(
    zerofill=0x403228,
    memset=0x401A88,
    fill32=0x4019A0,
    memcpy=0x401780,
    malloc=0x46155C,
    free=0x4617BF,
    init=0x4032F8,
    engine_init=0x454F2C,
    startup_loop=0x45ACF5,
    dirty=0x408670,
    pathnorm=0x40D00C,
    loader=0x423650,
    release=0x43700C,
    cgact=0x426A20,
    decoder=0x420415,
    lookup=0x423145,
    flush=0x426734,
    dispatcher=0x4299A1,
    rectpaint=0x42B528,
    size=0x430308,
    resize=0x436B21,
    merge=0x4355A4,
    merge2=0x435B44,
    transition=0x435D1C,
    rotation=0x434544,
    eval_int=0x41DD74,
    eval_int2=0x41DDA4,
    eval_flt=0x41DE24,
    errors=(0x45EEF0, 0x45EF20, 0x45EF7C, 0x40CEE8),
    ctx=0x7E4474,
    pc=0x7E4488,
    cmd_names=0x7E4490,
    kw_names=0x7E4494,
    kw_types=0x7E4498,
    kw_strs=0x7E449C,
    rec_types=0x7E4464,
    rec_strs=0x7E4454,
    dispatch=0x7E45E4,
    streval=0x7E4620,
    evaltags=0x79AC00,
    arg_types=0x662A40,
    arg_int=0x662020,
    arg_str=0x6628A0,
    result_i64=0x794F00,
    lvalue_a=0x662340,
    lvalue_b=0x6624E0,
    crt_fns=(0x5B4480, 0x5B4484, 0x5B4488, 0x5B448C),
    merge_fns=(0x5B44D0, 0x5B44D4, 0x5B44D8, 0x5B44DC),
    merge_kernels=(0x402668, 0x402598, 0x4024C8, 0x4023C4),
    gate=0x5976F4,
    sw1=0x59704C,
    sw2=0x597050,
    cpu_sse=0x5B44EC,
    pavgb=0x5B44CC,
    misc_zero=(0x5977B8, 0x7E4A1C),
    job=0x793204,
    ev_go=0x794C00,
    ev_ready=0x794D00,
    ev_done=0x794E00,
    iat_setevent=0x570240,
    iat_wait=0x57023C,
)
WORKERS = {
    0x0B: 0x41DAD0,
    0x15: 0x41D7DC,
    0x29: 0x41D4E0,
    0x65: 0x41D3DC,
    0x66: 0x41D290,
    0x67: 0x41D18C,
    0x68: 0x41D054,
}


class GameEngine:
    max_instructions = 10_000_000

    def __init__(self):
        self.pe = pefile.PE(str(GAME_EXE), fast_load=True)
        base = self.pe.OPTIONAL_HEADER.ImageBase
        image = GAME_EXE.read_bytes()
        self.uc = new_uc()
        pages = set()
        for s in self.pe.sections:
            v = base + s.VirtualAddress
            span = max(s.Misc_VirtualSize, s.SizeOfRawData)
            for p in range(
                (v // 0x1000) * 0x1000, ((v + span) // 0x1000 + 1) * 0x1000, 0x1000
            ):
                pages.add(p)
        runs = []
        for p in sorted(pages):
            if runs and p == runs[-1][1]:
                runs[-1][1] = p + 0x1000
            else:
                runs.append([p, p + 0x1000])
        for a, b in runs:
            self.uc.mem_map(a, b - a)
        for s in self.pe.sections:
            self.uc.mem_write(
                base + s.VirtualAddress,
                image[s.PointerToRawData : s.PointerToRawData + s.SizeOfRawData],
            )
        self.STACK = 0x1000000
        self.RET = 0xF000000
        self.uc.mem_map(self.STACK, 0x20000)
        self.uc.mem_map(self.RET, 0x1000)
        for slot, fn in zip(
            G["crt_fns"], (G["zerofill"], G["memset"], G["fill32"], G["memcpy"])
        ):
            self.p32(slot, fn)
        for slot, fn in zip(G["merge_fns"], G["merge_kernels"]):
            self.p32(slot, fn)
        for a in G["misc_zero"]:
            self.uc.mem_write(a, b"\0")

    def p32(self, a, v):
        self.uc.mem_write(a, struct.pack("<I", v & 0xFFFFFFFF))

    def run(self, addr, esp):
        self.uc.reg_write(UC_X86_REG_ESP, esp)
        self.uc.reg_write(UC_X86_REG_EBP, self.STACK + 0x1F000)
        self.uc.emu_start(addr, self.RET, count=self.max_instructions)
        self.truncated = self.uc.reg_read(UC_X86_REG_EIP) != self.RET

    def cdecl(self, addr, args):
        uc_coverage.record(self.uc, addr)
        esp = self.STACK + 0x1E000
        for a in reversed(args):
            esp -= 4
            self.p32(esp, a)
        esp -= 4
        self.p32(esp, self.RET)
        self.run(addr, esp)

    def custom(self, addr, eax, edx, ecx, args):
        """Register-argument call: three stack slots (the SDK harness's layout) then `args`."""
        esp = self.STACK + 0x1E000
        for a in reversed([0, 0, 0] + list(args)):
            esp -= 4
            self.p32(esp, a)
        esp -= 4
        self.p32(esp, self.RET)
        self.uc.reg_write(UC_X86_REG_EAX, eax)
        self.uc.reg_write(UC_X86_REG_EDX, edx)
        self.uc.reg_write(UC_X86_REG_ECX, ecx)
        self.run(addr, esp)


class GamePixels:
    """Twin of run_cgact_pixels.Pixels for the game build (see the SDK class for the design)."""

    def __init__(self):
        self.e = GameEngine()
        self.u = self.e.uc
        self.e.p32(G["ctx"], 0x12000000)
        self.u.mem_map(0x12000000, 0x200000)
        self.u.mem_map(0x13000000, 0x100000)
        self.u.mem_map(0x14000000, 0x100000)
        self.u.mem_map(0x14400000, 0x10000)
        self.CTX = 0x12000000
        self.DATA = 0x12100000
        self.LAYERS = {"A": 0x13000000, "B": 0x13010000, "C": 0x13020000}
        self.flush_order = []
        self.file_rebinds = []
        self.releases = []
        self.e.cdecl(G["engine_init"], [])
        esp = self.e.STACK + 0x1E000
        self.e.p32(esp, self.e.RET)
        self.e.run(G["startup_loop"], esp)
        self.u.mem_write(G["gate"], b"\0")
        for i in range(10):
            self.e.p32(G["dispatch"] + i * 4, G["eval_int"])
        for i in range(5):
            self.e.p32(G["streval"] + i * 4, 0xF000100)
        for t, a in json.load(EVAL_TAGS_GAME.open()).items():
            self.e.p32(G["evaltags"] + int(t) * 4, int(a, 16))
        self.e.p32(G["kw_types"], self.DATA + 0x500)
        self.e.p32(G["kw_strs"], self.DATA + 0x600)
        self.e.p32(self.DATA + 0x500 + 2 * 4, self.DATA + 0x100)
        self.e.p32(self.DATA + 0x600 + 2 * 4, self.DATA + 0x200)
        self.u.mem_write(self.DATA + 0x100, b"\0" * 0x200)
        self.e.p32(G["rec_types"], self.DATA + 0x300)
        self.trace = deque(maxlen=20)
        self.calls = []
        self.op_trace = []
        self.coords = {}
        self.next_alloc = 0x14000000
        self.lookup_names = []
        self.e.p32(G["sw1"], 1)
        self.e.p32(G["sw2"], 1)
        self.e.cdecl(G["init"], [])
        assert (
            self.u.mem_read(G["cpu_sse"], 1)[0] == 1
            and self.r32(G["pavgb"]) == 0x4016D8
        )
        self.e.p32(G["gate"], 1)
        self.e.p32(G["ev_go"], 0x1111)
        self.e.p32(G["ev_ready"], 0x2222)
        self.e.p32(G["ev_done"], 0x3333)
        self.ret_stub = 0x0F0002A0
        self.worker_slot = 0x0F000280
        set_event = 0x0F000200
        wait_obj = 0x0F000220
        self.set_event = set_event
        self.u.mem_write(self.ret_stub, b"\xc3")
        trampoline = (
            b"\x90"
            + b"\x31\xc0"
            + b"\x50"
            + b"\xff\x15"
            + struct.pack("<I", self.worker_slot)
            + b"\x83\xc4\x04"
            + b"\xb8\x01\x00\x00\x00"
            + b"\xc2\x04\x00"
        )
        self.u.mem_write(set_event, trampoline)
        self.u.mem_write(wait_obj, b"\x31\xc0\xc2\x08\x00")
        self.e.p32(G["iat_setevent"], set_event)
        self.e.p32(G["iat_wait"], wait_obj)
        self.jobs = []
        self.errors = []
        self.in_worker = False
        cmd_names = self.DATA + 0x2A000
        kw_names = self.DATA + 0x2A400
        dummy = self.DATA + 0x2A800
        self.u.mem_write(cmd_names, b"\0" * 0x400)
        self.u.mem_write(kw_names, b"\0" * 0x400)
        self.u.mem_write(dummy, b"CMD\0")
        for i in range(128):
            self.e.p32(cmd_names + i * 4, dummy)
            self.e.p32(kw_names + i * 4, cmd_names)
        self.e.p32(G["cmd_names"], cmd_names)
        self.e.p32(G["kw_names"], kw_names)
        self.u.hook_add(UC_HOOK_CODE, self._worker_hook)
        self.u.hook_add(UC_HOOK_CODE, self._error_hook)
        self.u.hook_add(UC_HOOK_CODE, self.code)
        self.u.hook_add(UC_HOOK_MEM_UNMAPPED, self.bad)

    def r32(self, a):
        return struct.unpack("<I", self.u.mem_read(a, 4))[0]

    def cstr(self, a):
        return bytes(self.u.mem_read(a, 256)).split(b"\0")[0].decode("ascii", "replace")

    def ret(self, eax=0):
        esp = self.u.reg_read(UC_X86_REG_ESP)
        dst = self.r32(esp)
        self.u.reg_write(UC_X86_REG_ESP, esp + 4)
        self.u.reg_write(UC_X86_REG_EIP, dst)
        self.u.reg_write(UC_X86_REG_EAX, eax)

    def bad(self, u, t, a, sz, v, ud):
        print(
            "FAULT",
            t,
            hex(a),
            "eip",
            hex(u.reg_read(UC_X86_REG_EIP)),
            "trace",
            list(self.trace),
        )
        return False

    def _worker_hook(self, u, a, size, ud):
        if a != self.set_event:
            return
        if self.in_worker:
            self.e.p32(self.worker_slot, self.ret_stub)
            return
        job = self.r32(G["job"])
        if job not in WORKERS:
            raise RuntimeError(f"unexpected worker job {hex(job)}")
        self.jobs.append(job)
        self.e.p32(self.worker_slot, WORKERS[job])
        self.in_worker = True
        self._worker_ret = self.set_event + 1 + 2 + 1 + 6

    def _error_hook(self, u, a, size, ud):
        if a in G["errors"]:
            esp = u.reg_read(UC_X86_REG_ESP)
            self.errors.append(self.r32(esp + 4))
            self.ret(0)
        if getattr(self, "_worker_ret", None) == a:
            self.in_worker = False

    def code(self, u, a, size, ud):
        self.trace.append(hex(a))
        if a == 0xF000100:
            esp = u.reg_read(UC_X86_REG_ESP)
            dst, src, n = self.r32(esp + 4), self.r32(esp + 8), self.r32(esp + 12)
            b = bytes(u.mem_read(src, n))
            u.mem_write(dst, b + b"\0")
            self.ret(n)
        elif a == G["lookup"]:
            name = self.cstr(u.reg_read(UC_X86_REG_EDX))
            self.lookup_names.append(name)
            self.ret(self.LAYERS.get(name, 0))
        elif a == G["malloc"]:
            esp = u.reg_read(UC_X86_REG_ESP)
            n = self.r32(esp + 4)
            p = self.next_alloc
            self.next_alloc = (self.next_alloc + max(n, 1) + 15) & ~15
            u.mem_write(p, bytes([getattr(self, "malloc_fill", 0xCC)]) * max(n, 1))
            self.calls.append(("malloc", n, p))
            self.ret(p)
        elif a == G["dirty"]:
            e = u.reg_read(UC_X86_REG_EAX)
            self.flush_order.append(
                next((n for n, p in self.LAYERS.items() if p == e), hex(e))
            )
            self.ret(0)
        elif a == G["free"]:
            self.ret()
        elif a in (
            G["dispatcher"],
            G["size"],
            G["rectpaint"],
            G["merge"],
            G["merge2"],
            G["resize"],
        ):
            img = self.r32(self.LAYERS["A"] + 0x34)
            current = self.r32(img + self.BUF)
            item = (
                hex(a),
                u.reg_read(UC_X86_REG_EAX),
                u.reg_read(UC_X86_REG_EDX),
                u.reg_read(UC_X86_REG_ECX),
                current,
            )
            self.calls.append(item)
            self.op_trace.append(item)
        elif (
            a == G["pathnorm"]
            and bytes(u.mem_read(u.reg_read(UC_X86_REG_EDX), 2)) == b"A/"
        ):
            u.mem_write(u.reg_read(UC_X86_REG_EAX), b"A\0")
            self.ret(1)
        elif a == G["loader"]:
            self.file_rebinds.append(u.reg_read(UC_X86_REG_EAX))
            img = u.reg_read(UC_X86_REG_EAX)
            buf = 0x14400000 + len(self.file_rebinds) * 0x100
            u.mem_write(buf, b"\x21" * 16)
            self.e.p32(img + self.W, 2)
            self.e.p32(img + self.H, 2)
            self.e.p32(img + self.BUF, buf)
            self.ret(0)
        elif a == G["release"]:
            obj = u.reg_read(UC_X86_REG_EAX)
            img = self.r32(obj + 0x34) if obj in self.LAYERS.values() else obj
            self.releases.append((obj, img))
            rc = struct.unpack("<Q", u.mem_read(img + 0x50, 8))[0] - 1
            u.mem_write(img + 0x50, struct.pack("<Q", rc & 0xFFFFFFFFFFFFFFFF))
            self.ret(0)

    W, H, ALPHA, FLAG, E, BUF = 0x78, 0x7C, 0x80, 0x86, 0x89, 0x90

    def setup_layer(self, name, w, h, pixels, alpha=256):
        layer = self.LAYERS[name]
        img = layer + 0x1000
        buf = layer + 0x2000
        self.u.mem_write(layer, b"\0" * 0x8000)
        self.e.p32(layer + 0x34, img)
        self.e.p32(img + self.W, w)
        self.e.p32(img + self.H, h)
        self.e.p32(img + self.BUF, buf)
        self.u.mem_write(img + self.ALPHA, struct.pack("<H", alpha))
        self.u.mem_write(img + self.E, b"\x01")
        self.u.mem_write(buf, b"".join(bytes(x) for x in pixels))
        return img, buf

    def run(self, command):
        return self.command(command)

    def command(self, args, pc=0):
        recs = bytearray()
        expr = bytearray()
        for kw, v in args:
            off = len(expr)
            if isinstance(v, bytes):
                typ = 1
                raw = v + b"\0"
            else:
                typ = 1
                raw = b"\x4c\x08\x00" + struct.pack("<q", v)
            expr += raw
            recs += struct.pack("<BBHII", kw, 0, typ, len(raw), off)
        self.u.mem_write(self.DATA + 0x100, b"\0" * 0x100)
        for kw, v in args:
            self.u.mem_write(
                self.DATA + 0x100 + kw,
                bytes([1 if isinstance(v, bytes) else (2 if kw in (5, 6) else 0)]),
            )
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801C, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000 + pc, bytes([len(args)]))
        self.e.p32(self.DATA + 0x4000 + pc * 4, self.DATA + 0x2000)
        self.e.p32(self.CTX + 0x8010, pc)
        self.e.p32(G["pc"], pc)
        self.u.mem_write(G["arg_int"], b"\0" * 0x1000)
        self.u.mem_write(G["arg_str"], b"\0" * 0x400)
        self.u.mem_write(G["result_i64"], b"\0" * 32)
        self.calls = []
        self.op_trace = []
        self.coords = {}
        self.lookup_names = []
        self.trace.clear()
        self.next_alloc = 0x14000000
        self.e.cdecl(G["cgact"], [])
        return self.u.reg_read(UC_X86_REG_EAX)

    def state(self, name):
        img = self.r32(self.LAYERS[name] + 0x34)
        w = self.r32(img + self.W)
        h = self.r32(img + self.H)
        p = self.r32(img + self.BUF)
        return {
            "w": w,
            "h": h,
            "ptr": hex(p),
            "pixels": [tuple(self.u.mem_read(p + i * 4, 4)) for i in range(w * h)],
            "flag7e": self.u.mem_read(img + self.FLAG, 1)[0],
        }

    LIVE_A, T, TA, LIVE_E, PEND_E, PEND_E_FLAG, PEND_A, PEND_A_FLAG = (
        0x80,
        0x82,
        0x84,
        0x89,
        0x8A,
        0x8B,
        0x8C,
        0x8E,
    )
    FLUSH_ENTRY = None

    def ea(self, name):
        img = self.r32(self.LAYERS[name] + 0x34)
        u8 = lambda o: self.u.mem_read(img + o, 1)[0]
        u16 = lambda o: struct.unpack("<H", self.u.mem_read(img + o, 2))[0]
        return {
            "live_e": u8(self.LIVE_E),
            "pending_e": u8(self.PEND_E),
            "pending_e_flag": u8(self.PEND_E_FLAG),
            "live_a": u16(self.LIVE_A),
            "pending_a": u16(self.PEND_A),
            "pending_a_flag": u8(self.PEND_A_FLAG),
        }

    def set_ea(self, name, e=1, a=256, pe=0, pa=0, pef=0, paf=0):
        img = self.r32(self.LAYERS[name] + 0x34)
        self.u.mem_write(img + self.LIVE_E, bytes([e]))
        self.u.mem_write(img + self.LIVE_A, struct.pack("<H", a))
        self.u.mem_write(img + self.PEND_E, bytes([pe]))
        self.u.mem_write(img + self.PEND_A, struct.pack("<H", pa))
        self.u.mem_write(img + self.PEND_E_FLAG, bytes([pef]))
        self.u.mem_write(img + self.PEND_A_FLAG, bytes([paf]))

    def run_cmd(self, addr, cmd, args):
        """The SDK harness's `CG.run_cmd`: real records and decoder for command index `cmd`
        through an arbitrary handler entry (`addr`)."""
        recs, expr = bytearray(), bytearray()
        for a in args:
            kw, v = a[0], a[1]
            op = a[2] if len(a) > 2 else 0
            off = len(expr)
            if len(a) > 3 and a[3] is not None:
                typ = a[3]
                raw = (
                    v
                    if isinstance(v, bytes)
                    else b"\x4c\x08\x00" + struct.pack("<q", v)
                )
            elif isinstance(v, bytes):
                typ, raw = 1, v + b"\0"
            else:
                typ, raw = 0, b"\x4c\x08\x00" + struct.pack("<q", v)
            expr += raw
            recs += struct.pack("<BBHII", kw, op, typ, len(raw), off)
        self.u.mem_write(self.DATA + 0x100, b"\0" * 0x100)
        for a in args:
            self.u.mem_write(
                self.DATA + 0x100 + a[0], bytes([1 if isinstance(a[1], bytes) else 0])
            )
        self.e.p32(self.DATA + 0x500 + cmd * 4, self.DATA + 0x100)
        self.e.p32(self.DATA + 0x600 + cmd * 4, self.DATA + 0x200)
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801C, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000, bytes([len(args)]))
        self.e.p32(self.DATA + 0x4000, self.DATA + 0x2000)
        self.e.p32(self.CTX + 0x8010, 0)
        self.e.p32(G["pc"], 0)
        self.u.mem_write(G["arg_int"], b"\0" * 0x1000)
        self.u.mem_write(G["arg_str"], b"\0" * 0x400)
        self.lookup_names = []
        self.calls = []
        self.next_alloc = 0x14000000
        self.e.cdecl(addr, [])
        return self.u.reg_read(UC_X86_REG_EAX)

    def flush(self, root):
        first = root if root in self.LAYERS.values() else self.r32(root)
        self.flush_order = []
        self.e.cdecl(self.FLUSH_ENTRY, [first])


class GameCGAct(GamePixels):
    """The plain `uc_cgact.CGAct` configuration on the game build: worker gate off, both yscfg
    switches off and the CPU feature flags cleared (what the SDK harness starts from), so the
    suites written against `CGAct` compare like with like (the worker path is `GamePixels`).
    """

    def __init__(self):
        super().__init__()
        self.e.p32(G["sw1"], 0)
        self.e.p32(G["sw2"], 0)
        self.e.p32(G["cpu_sse"], 0)
        self.e.p32(G["cpu_sse"] + 4, 0)
        self.e.p32(G["gate"], 0)


def _confirm_ea_pairs():
    import game_map
    from map_sdk_to_game import GAME_EXE, Image
    from common import SDK_EXE

    for sdk, game in zip(
        (0x78, 0x7A, 0x7C, 0x81, 0x82, 0x83, 0x84, 0x86, 0x90),
        (
            GamePixels.LIVE_A,
            GamePixels.T,
            GamePixels.TA,
            GamePixels.LIVE_E,
            GamePixels.PEND_E,
            GamePixels.PEND_E_FLAG,
            GamePixels.PEND_A,
            GamePixels.PEND_A_FLAG,
            GamePixels.BUF,
        ),
    ):
        assert game_map.paired(0x426C74, sdk, game) or game_map.paired(
            0x42041C, sdk, game
        ), (hex(sdk), hex(game))
    body = game_map.game_function(0x426C74)
    GamePixels.FLUSH_ENTRY = body - 4
    sdk_img, game_img = Image(SDK_EXE), Image(GAME_EXE)
    assert sdk_img.bytes(0x426C70, 4) == game_img.bytes(
        GamePixels.FLUSH_ENTRY, 4
    ), "flush entry stub"


_confirm_ea_pairs()
