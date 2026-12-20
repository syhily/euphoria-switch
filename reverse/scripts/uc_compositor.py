#!/usr/bin/env python3
import json
import struct
from collections import deque
import pefile
from common import EVAL_TAGS, SDK_EXE, new_uc
from unicorn import UC_HOOK_CODE, UC_HOOK_MEM_UNMAPPED
from unicorn.x86_const import *
from uc_kernels import Engine

_PE_CACHE = None


def _load_sdk_sections():
    global _PE_CACHE
    if _PE_CACHE is not None:
        return _PE_CACHE
    pe = pefile.PE(str(SDK_EXE))
    base = pe.OPTIONAL_HEADER.ImageBase
    image = SDK_EXE.read_bytes()
    pages = set()
    sections = []
    for s in pe.sections:
        v = base + s.VirtualAddress
        span = max(s.Misc_VirtualSize, s.SizeOfRawData)
        for p in range(
            (v // 0x1000) * 0x1000, ((v + span) // 0x1000 + 1) * 0x1000, 0x1000
        ):
            pages.add(p)
        sections.append(
            (v, image[s.PointerToRawData : s.PointerToRawData + s.SizeOfRawData])
        )
    runs = []
    for p in sorted(pages):
        if runs and p == runs[-1][1]:
            runs[-1][1] = p + 0x1000
        else:
            runs.append([p, p + 0x1000])
    _PE_CACHE = (runs, sections)
    return _PE_CACHE


class _FastEngine(Engine):
    def __init__(self):
        runs, sections = _load_sdk_sections()
        self.uc = new_uc()
        for a, b in runs:
            self.uc.mem_map(a, b - a)
        for v, data in sections:
            self.uc.mem_write(v, data)
        self.STACK = 0x1000000
        self.RET = 0xF000000
        self.DST = 0x10000000
        self.SRC = 0x10100000
        self.uc.mem_map(self.STACK, 0x20000)
        self.uc.mem_map(self.RET, 0x1000)
        self.uc.mem_map(self.DST, 0x100000)
        self.uc.mem_map(self.SRC, 0x100000)
        self.p32(0x5B3480, 0x403184)
        self.p32(0x5B3484, 0x401A88)
        self.p32(0x5B348C, 0x401780)
        self.uc.mem_write(0x5967B8, b"\x00")
        self.uc.mem_write(0x7E0A64, b"\x00")


WORKERS = {
    0x65: 0x41CF04,
    0x66: 0x41CDC4,
    0x67: 0x41CCCC,
    0x68: 0x41CB9C,
}
IMAGE_WORKERS = {
    0x0B: 0x41D5EC,
    0x15: 0x41D2F8,
    0x29: 0x41CFFC,
}
CODE_ADDRS = (
    0x0F000100,
    0x0F000200,
    0x422B61,
    0x45F17C,
    0x45F4C8,
    0x45F3DF,
    0x40CCBC,
    0x42306C,
)

SET_EVENT_STUB = 0x0F000200
WAIT_OBJ_STUB = 0x0F000220
WORKER_SLOT = 0x0F000280


class Compositor:
    """Synchronous Unicorn oracle for YU-RIS 0.474's real CPU scene compositor (0x421911)."""

    def __init__(self, cpu_level=3):
        self.e = _FastEngine()
        self.u = self.e.uc

        self.CTX = 0x12000000
        self.DATA = 0x12100000
        self.HEAP = 0x14000000
        self.NODE_BASE = 0x13000000
        self.u.mem_map(self.CTX, 0x200000)
        self.u.mem_map(self.NODE_BASE, 0x400000)
        self.u.mem_map(self.HEAP, 0x400000)

        self.next_alloc = self.HEAP
        self.alloc_sizes = {}
        self.free_blocks = {}
        self.next_node = self.NODE_BASE
        self.nodes = {}
        self.node_names = {}
        self.img_names = {}
        self.events = []
        self.trace = deque(maxlen=32)
        self.file_loader = None

        self.u.mem_write(0x59604C, bytes([1 if cpu_level >= 2 else 0]))
        self.u.mem_write(0x596050, bytes([1 if cpu_level >= 3 else 0]))
        saved_cap = self.e.max_instructions
        self.e.max_instructions = max(saved_cap, 100_000_000)
        try:
            self.e.cdecl(0x403254, [])
            assert not self.e.truncated, "0x403254 truncated"
            self.e.cdecl(0x453650, [])
            assert not self.e.truncated, "0x453650 truncated"
            esp = self.e.STACK + 0x1E000
            self.e.p32(esp, 0x458DA9)
            self.u.reg_write(UC_X86_REG_ESP, esp)
            self.u.emu_start(0x458CD5, 0x458DA9, count=100_000_000)
            assert self.u.reg_read(UC_X86_REG_EIP) == 0x458DA9, "0x458CD5 table segment did not reach stop"
        finally:
            self.e.max_instructions = saved_cap
        try:
            vars_ptr = self.r32(0x7E04CC)
            self.startup_var_ptrs = [
                self.r32(vars_ptr + index * 4) for index in range(1000)
            ]
        except Exception:
            self.startup_var_ptrs = []

        self.e.p32(0x5966F4, 1)
        self.e.p32(0x792E60, 0x1111)
        self.e.p32(0x792F60, 0x2222)
        self.e.p32(0x793060, 0x3333)

        tramp = (
            b"\x90"
            b"\x51\x52"
            b"\x31\xc0"
            b"\x50"
            b"\xff\x15" + struct.pack("<I", WORKER_SLOT) + b"\x83\xc4\x04" + b"\x5a\x59"
            b"\xb8\x01\x00\x00\x00"
            b"\xc2\x04\x00"
        )
        self.u.mem_write(SET_EVENT_STUB, tramp)
        self.u.mem_write(WAIT_OBJ_STUB, b"\x31\xc0\xc2\x08\x00")
        self.e.p32(0x56D23C, SET_EVENT_STUB)
        self.e.p32(0x56D238, WAIT_OBJ_STUB)

        self.e.p32(0x7E04C4, self.CTX)
        for i in range(10):
            self.e.p32(0x7E0630 + i * 4, 0x41D890)
        for i in range(5):
            self.e.p32(0x7E066C + i * 4, 0x0F000100)
        for t, a in json.load(EVAL_TAGS.open()).items():
            self.e.p32(0x798E60 + int(t) * 4, a)
        self.e.p32(0x7E04E8, self.DATA + 0x500)
        self.e.p32(0x7E04EC, self.DATA + 0x600)
        self.e.p32(0x7E04B4, self.DATA + 0x300)
        self.e.p32(0x7E04A4, 0)
        self.u.mem_write(self.DATA + 0x100, b"\x00" * 0x200)

        self.code_hook_addrs = set()
        self._hook_addresses(CODE_ADDRS)
        self.u.hook_add(UC_HOOK_MEM_UNMAPPED, self._hook_unmapped)

    def _hook_addresses(self, addrs):
        for a in addrs:
            if a is None or a in self.code_hook_addrs:
                continue
            self.code_hook_addrs.add(a)
            self.u.hook_add(UC_HOOK_CODE, self._hook_code, begin=a, end=a)

    def r32(self, a):
        return struct.unpack("<I", self.u.mem_read(a, 4))[0]

    def i32(self, a):
        return struct.unpack("<i", self.u.mem_read(a, 4))[0]

    def i64(self, a):
        return struct.unpack("<q", self.u.mem_read(a, 8))[0]

    def p64(self, a, v):
        self.u.mem_write(a, struct.pack("<q", v))

    def cstr(self, a):
        if a == 0:
            return ""
        return (
            bytes(self.u.mem_read(a, 256)).split(b"\x00")[0].decode("latin-1")
        )

    def alloc(self, n, fill=0x00):
        size = max(n, 1)
        bucket = self.free_blocks.get(size)
        if bucket:
            p = bucket.pop()
        else:
            p = self.next_alloc
            self.next_alloc = (p + size + 15) & ~15
        self.alloc_sizes[p] = size
        self.u.mem_write(p, bytes([fill]) * size)
        return p

    def free_block(self, p):
        size = self.alloc_sizes.pop(p, None)
        if size is not None:
            self.free_blocks.setdefault(size, []).append(p)

    def _ret(self, eax=0):
        esp = self.u.reg_read(UC_X86_REG_ESP)
        dst = self.r32(esp)
        self.u.reg_write(UC_X86_REG_ESP, esp + 4)
        self.u.reg_write(UC_X86_REG_EIP, dst)
        self.u.reg_write(UC_X86_REG_EAX, eax)

    def _hook_unmapped(self, u, access, addr, size, val, ud):
        print(
            "UNMAPPED",
            access,
            hex(addr),
            "eip",
            hex(u.reg_read(UC_X86_REG_EIP)),
            "trace",
            list(self.trace),
        )
        return False

    def _hook_code(self, u, a, size, ud):
        self.trace.append(hex(a))
        if a == SET_EVENT_STUB:
            job = self.r32(0x791464)
            image_worker = IMAGE_WORKERS.get(job)
            if image_worker is not None:
                self.e.p32(WORKER_SLOT, image_worker)
                return
            worker = WORKERS.get(job)
            if worker is None:
                raise RuntimeError(f"unexpected compositor worker job {hex(job)}")
            self.e.p32(WORKER_SLOT, worker)
            parent_img = self.r32(0x7914B8)
            child_img = self.r32(0x7914BC)
            mask_img = self.r32(0x7914C0) if job in (0x66, 0x68) else 0
            self.events.append(
                {
                    "job": hex(job),
                    "parent": self.img_names.get(parent_img, hex(parent_img)),
                    "child": self.img_names.get(child_img, hex(child_img)),
                    "mask": self.img_names.get(mask_img, None) if mask_img else None,
                    "src_xy": [self.i32(0x7914A4), self.i32(0x7914A8)],
                    "dst_xy": [self.i32(0x7914AC), self.i32(0x7914B0)],
                    "wh": [self.i32(0x7914A0), self.i32(0x791484)],
                    "mode": self.u.mem_read(child_img + 0x7F, 1)[0],
                    "alpha": struct.unpack("<h", self.u.mem_read(child_img + 0x78, 2))[
                        0
                    ],
                    "flag7e": self.u.mem_read(child_img + 0x7E, 1)[0],
                }
            )
            return
        if a == 0x0F000100:
            esp = u.reg_read(UC_X86_REG_ESP)
            dst, src, n = self.r32(esp + 4), self.r32(esp + 8), self.r32(esp + 12)
            u.mem_write(dst, bytes(u.mem_read(src, n)) + b"\x00")
            self._ret(n)
            return
        if a == 0x422B61:
            name = self.cstr(u.reg_read(UC_X86_REG_EDX))
            self._ret(self.nodes.get(name, 0))
            return
        if a == 0x45F17C:
            esp = u.reg_read(UC_X86_REG_ESP)
            n = self.r32(esp + 4)
            self._ret(self.alloc(n, fill=0xCC))
            return
        if a == 0x45F4C8:
            esp = u.reg_read(UC_X86_REG_ESP)
            old_p, n = self.r32(esp + 4), self.r32(esp + 8)
            new_p = self.alloc(n, fill=0xCC)
            if old_p:
                u.mem_write(new_p, bytes(u.mem_read(old_p, min(n, 0x10000))))
                self.free_block(old_p)
            self._ret(new_p)
            return
        if a == 0x45F3DF:
            esp = u.reg_read(UC_X86_REG_ESP)
            self.free_block(self.r32(esp + 4))
            self._ret(0)
            return
        if a == 0x40CCBC:
            dst = u.reg_read(UC_X86_REG_EAX)
            src = self.cstr(u.reg_read(UC_X86_REG_EDX))
            is_dir = 1 if src.endswith("/") else 0
            stripped = src.rstrip("/")
            u.mem_write(dst, stripped.encode("latin-1") + b"\x00")
            self._ret(is_dir)
            return
        if a == 0x42306C and self.file_loader is not None:
            img = u.reg_read(UC_X86_REG_EAX)
            fname_ptr = u.reg_read(UC_X86_REG_EDX)
            fname = self.cstr(fname_ptr)
            w, h, pixels, flag7e = self.file_loader(fname)
            buf = self.alloc(max(w * h * 4, 4), fill=0)
            self.u.mem_write(buf, b"".join(bytes(p) for p in pixels))
            self.e.p32(img + 0x70, w)
            self.e.p32(img + 0x74, h)
            self.e.p32(img + 0x90, buf)
            self.u.mem_write(img + 0x7E, bytes([flag7e]))
            self._ret(0)
            return

    def call_reg(self, addr, eax=0, edx=0, ecx=0, stack_args=()):
        esp = self.e.STACK + 0x1E000
        for v in reversed(stack_args):
            esp -= 4
            self.e.p32(esp, v)
        esp -= 4
        self.e.p32(esp, self.e.RET)
        self.u.reg_write(UC_X86_REG_EAX, eax)
        self.u.reg_write(UC_X86_REG_EDX, edx)
        self.u.reg_write(UC_X86_REG_ECX, ecx)
        self.e.run(addr, esp)

    def add_node(
        self,
        name,
        parent_name,
        w,
        h,
        *,
        z=0,
        x=0,
        y=0,
        e=1,
        alpha=256,
        mode=0,
        is_group=False,
        flag7e=0,
        pixels=None,
        mask_name="",
        ta=256,
        t_param=256,
    ):
        node = self.next_node
        self.next_node += 0x1000
        img = self.alloc(0x600, fill=0)
        name_buf = self.alloc(max(len(name) + 1, 16), fill=0)
        self.u.mem_write(name_buf, name.encode("latin-1") + b"\x00")
        mask_str = self.alloc(0x108, fill=0)
        if mask_name:
            self.u.mem_write(mask_str, mask_name.encode("latin-1") + b"\x00")
        fname_str = self.alloc(0x108, fill=0)

        self.u.mem_write(node, b"\x00" * 0x40)
        self.e.p32(node + 0x14, name_buf)
        self.e.p32(node + 0x18, len(name))
        self.e.cdecl(0x482864, [0, name_buf, len(name)])
        self.e.p32(
            node + 0x1C, (self.u.reg_read(UC_X86_REG_EAX) & 0x7FFFFFFF) | 0x80000000
        )
        self.u.mem_write(node + 0x30, bytes([1 if is_group else 0]))
        self.e.p32(node + 0x34, img)

        self.e.p32(img + 0x4C, mask_str)
        self.e.p32(img + 0x1F8, fname_str)
        self.p64(img + 0x50, 1)
        self.p64(img + 0x60, x)
        self.p64(img + 0x68, y)
        self.e.p32(img + 0x70, w)
        self.e.p32(img + 0x74, h)
        self.u.mem_write(img + 0x78, struct.pack("<h", alpha))
        self.u.mem_write(img + 0x7A, struct.pack("<h", ta))
        self.u.mem_write(img + 0x7C, struct.pack("<h", t_param))
        self.u.mem_write(img + 0x7E, bytes([flag7e]))
        self.u.mem_write(img + 0x7F, bytes([mode]))
        self.u.mem_write(img + 0x81, bytes([e]))

        if w > 0 and h > 0:
            buf = self.alloc(w * h * 4 + 16, fill=0)
            if pixels is not None:
                self.u.mem_write(buf, b"".join(bytes(p) for p in pixels))
            self.e.p32(img + 0x90, buf)

        self.nodes[name] = node
        self.node_names[node] = name
        self.img_names[img] = name

        if parent_name is not None:
            parent = self.nodes[parent_name]
            z_lo = z & 0xFFFFFFFF
            z_hi = (z >> 32) & 0xFFFFFFFF
            self.call_reg(0x457C44, eax=parent, edx=node, stack_args=(0, 0, z_lo, z_hi))
        else:
            self.p64(node + 0x28, z)
            self.e.p32(0x7E04A4, node)
        return node, img

    def mark_full_dirty(self, name):
        node = self.nodes[name]
        img = self.r32(node + 0x34)
        w = self.i32(img + 0x70)
        h = self.i32(img + 0x74)
        self.p64(img + 0x28, 0)
        self.p64(img + 0x30, 0)
        self.p64(img + 0x38, w - 1)
        self.p64(img + 0x40, h - 1)
        self.u.mem_write(img + 0x48, b"\x01")
        self.u.mem_write(img + 0x49, b"\x01")
        self.u.mem_write(img + 0x4A, b"\x01")
        self.p64(img + 0x08, 999999999)
        self.p64(img + 0x10, 999999999)
        self.p64(img + 0x18, -999999999)
        self.p64(img + 0x20, -999999999)

    def set_dirty_rect(self, name, x0, y0, x1, y1):
        node = self.nodes[name]
        img = self.r32(node + 0x34)
        self.p64(img + 0x28, x0)
        self.p64(img + 0x30, y0)
        self.p64(img + 0x38, x1)
        self.p64(img + 0x40, y1)
        self.u.mem_write(img + 0x48, b"\x01")
        self.u.mem_write(img + 0x4A, b"\x01")
        self.p64(img + 0x08, 999999999)
        self.p64(img + 0x10, 999999999)
        self.p64(img + 0x18, -999999999)
        self.p64(img + 0x20, -999999999)

    def change_z(self, name, new_z):
        node = self.nodes[name]
        self.call_reg(
            0x429ECC,
            eax=node,
            stack_args=(0, new_z & 0xFFFFFFFF, (new_z >> 32) & 0xFFFFFFFF),
        )

    def sibling_order(self, parent_name):
        p = self.nodes[parent_name]
        cur = self.r32(p + 0x00)
        out = []
        while cur != 0:
            out.append((self.node_names[cur], self.i64(cur + 0x28)))
            cur = self.r32(cur + 0x0C)
        return out

    def compose(self, root_name, in_dl=0):
        self.events = []
        root = self.nodes[root_name]
        self.e.cdecl(0x421904, [root, in_dl, 0])
        return self.pixels(root_name), list(self.events)

    def flush_ea(self, root_name):
        root = self.nodes[root_name]
        self.e.cdecl(0x426C70, [root])

    def run_cg(self, args):
        recs = bytearray()
        expr = bytearray()
        for a in args:
            kw, v = a[0], a[1]
            op = a[2] if len(a) > 2 else 0
            off = len(expr)
            if isinstance(v, bytes):
                typ = 1
                raw = v + b"\x00"
            else:
                typ = 0
                raw = b"\x4c\x08\x00" + struct.pack("<q", v)
            expr += raw
            recs += struct.pack("<BBHII", kw, op, typ, len(raw), off)
        self.u.mem_write(self.DATA + 0x100, b"\x00" * 0x100)
        for a in args:
            self.u.mem_write(
                self.DATA + 0x100 + a[0], bytes([1 if isinstance(a[1], bytes) else 0])
            )
        self.e.p32(self.DATA + 0x500 + 1 * 4, self.DATA + 0x100)
        self.e.p32(self.DATA + 0x600 + 1 * 4, self.DATA + 0x200)
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801C, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000, bytes([len(args)]))
        self.e.p32(self.DATA + 0x4000, self.DATA + 0x2000)
        self.e.p32(self.CTX + 0x8010, 0)
        self.e.p32(0x7E04D8, 0)
        self.u.mem_write(0x660280, b"\x00" * 0x1000)
        self.u.mem_write(0x660B00, b"\x00" * 0x400)
        self.e.cdecl(0x42041C, [])
        return self.u.reg_read(UC_X86_REG_EAX)

    def pixels(self, name):
        img = self.r32(self.nodes[name] + 0x34)
        w = self.i32(img + 0x70)
        h = self.i32(img + 0x74)
        p = self.r32(img + 0x90)
        if p == 0 or w <= 0 or h <= 0:
            return []
        return [list(self.u.mem_read(p + i * 4, 4)) for i in range(w * h)]

    def img_meta(self, name):
        img = self.r32(self.nodes[name] + 0x34)
        return {
            "w": self.i32(img + 0x70),
            "h": self.i32(img + 0x74),
            "x": self.i64(img + 0x60),
            "y": self.i64(img + 0x68),
            "live_e": self.u.mem_read(img + 0x81, 1)[0],
            "live_a": struct.unpack("<h", self.u.mem_read(img + 0x78, 2))[0],
            "flag7e": self.u.mem_read(img + 0x7E, 1)[0],
            "mode": self.u.mem_read(img + 0x7F, 1)[0],
        }


if __name__ == "__main__":
    c = Compositor()
    c.add_node("W", None, 4, 4, is_group=True)
    c.add_node("A", "W", 4, 4, z=10, pixels=[[10, 20, 30, 255]] * 16)
    c.add_node(
        "B", "W", 2, 2, z=20, x=1, y=1, pixels=[[200, 100, 50, 128]] * 4, flag7e=1
    )
    c.mark_full_dirty("W")
    px, ev = c.compose("W")
    print("order:", c.sibling_order("W"))
    print("events:", ev)
    print("row0:", px[0:4])
    print("row1:", px[4:8])
