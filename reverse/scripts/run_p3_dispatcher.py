#!/usr/bin/env python3
"""Phase-III image-op dispatcher vectors (RE-EUPHORIA.md §7.4): the real `CGACT` handler on
both builds executes the real dispatcher (`0x429f19` / game `0x4299a1`) for every dispatcher
operation. Each vector records the dispatcher operation/flag/mode, every allocation made inside
the dispatcher, whether the old image buffer was freed, whether the image buffer was replaced
(self path), and the resulting pixels and mask/file names. `RECTPAINT`/`RECTPAINT2`/`RECTPAINT3`
and `MONO` run in place without an allocation; `COPY`/`COPY2` use the ID2 target path and copy
the source rectangle. Output `reverse/evidence/p3_dispatcher_vectors{_game}.json` and the game
diff report."""

import json
import struct
import sys

from unicorn.x86_const import (
    UC_X86_REG_EAX,
    UC_X86_REG_ECX,
    UC_X86_REG_EDX,
    UC_X86_REG_ESP,
)

from common import EVIDENCE_ROOT
from uc_cmd import BUF_ALLOC, GAME, GETPTD, OP_DELETE, OP_NEW, write_diff

if GAME:
    import game_map
    from uc_cgact_game import G, GamePixels as Base
    from uc_compositor_game import REALLOC

    DISPATCHER = G["dispatcher"]
    MALLOC = G["malloc"]
    FREE = G["free"]
    DIRTY = G["dirty"]
    W, H, BUF, MASK, FNAME, FLAG = Base.W, Base.H, Base.BUF, 0x4C, 0x1F8, Base.FLAG
else:
    from run_cgact_pixels import Pixels as Base

    DISPATCHER = 0x429F19
    MALLOC = 0x45F17C
    FREE = 0x45F3DF
    DIRTY = 0x408320
    REALLOC = 0x45F4C8
    W, H, BUF, MASK, FNAME, FLAG = 0x70, 0x74, 0x90, 0x4C, 0x1F8, 0x7E

SUFFIX = "_game" if GAME else ""
NAMES = (
    "ID",
    "ID2",
    "ID3",
    "ID4",
    "Z2",
    "SET",
    "SET2",
    "SETSTR",
    "X",
    "Y",
    "X2",
    "Y2",
    "SX",
    "SY",
    "FX",
    "FY",
    "FX2",
    "FY2",
    "FSX",
    "FSY",
    "SIZE",
    "SIZE2",
    "SIZE3",
    "SIZE4",
    "SIZE5",
    "ROTATION",
    "ROTATION2",
    "SAIDO",
    "MEIDO",
    "SEPIA",
    "MERGE",
    "MERGE2",
    "TRANSITION",
    "TRANSITION2",
    "XOR",
    "AND",
    "TRIM",
    "RESIZE",
    "AKARUSA",
    "MONO",
    "VERTICAL",
    "HORIZONTAL",
    "MOSAIC",
    "BLUR",
    "BLUR2",
    "BLUR3",
    "BLUR4",
    "DIFFUSION",
    "RASTER",
    "RASTER2",
    "RASTER3",
    "REVERSE",
    "RECTPAINT",
    "RECTPAINT2",
    "RECTPAINT3",
    "WHIRLPOOL",
    "BNO",
    "TEXT",
    "COPY",
    "COPY2",
    "SWAP",
    "SWAP2",
    "TEXCOPY",
)
PIX = [(10 + i, 20 + i, 30 + i, 40 + i) for i in range(16)]


class Harness(Base):
    def __init__(self):
        self.events = []
        self.dispatch = None
        self.heap = 0x15000000
        self.active = False
        self.old_buf = 0
        super().__init__()
        self.u.mem_map(0x15000000, 0x400000)

    def bump(self, n, fill=0):
        p = self.heap
        size = max(n, 1)
        self.heap = (p + size + 15) & ~15
        self.u.mem_write(p, bytes([fill]) * size)
        return p

    def name_of(self, ptr):
        return next((n for n, v in self.LAYERS.items() if v == ptr), None)

    def code(self, u, a, size, ud):
        if a == MALLOC:
            esp = u.reg_read(UC_X86_REG_ESP)
            n = self.r32(esp + 4)
            p = self.bump(n, 0xCC)
            if self.active:
                self.events.append(("alloc", n, p))
            self.ret(p)
            return
        if a == FREE:
            esp = u.reg_read(UC_X86_REG_ESP)
            p = self.r32(esp + 4)
            if self.active:
                self.events.append(("free", p))
            self.ret(0)
            return
        if a == REALLOC:
            esp = u.reg_read(UC_X86_REG_ESP)
            old, n = self.r32(esp + 4), self.r32(esp + 8)
            p = self.bump(n, 0xCC)
            if old:
                u.mem_write(p, bytes(u.mem_read(old, min(n, 0x1000))))
            if self.active:
                self.events.append(("realloc", n, p))
            self.ret(p)
            return
        if a == OP_NEW:
            esp = u.reg_read(UC_X86_REG_ESP)
            n = self.r32(esp + 4)
            p = self.bump(n, 0)
            if self.active:
                self.events.append(("new", n, p))
            self.ret(p)
            return
        if a == OP_DELETE:
            esp = u.reg_read(UC_X86_REG_ESP)
            p = self.r32(esp + 4)
            if self.active:
                self.events.append(("delete", p))
            self.ret(0)
            return
        if a == GETPTD:
            if self.active:
                self.events.append(("getptd", 0))
            self.ret(self.DATA + 0x80000)
            return
        if a == BUF_ALLOC:
            esp = u.reg_read(UC_X86_REG_ESP)
            n = self.r32(esp + 4)
            p = self.bump(n, 0)
            if self.active:
                self.events.append(("buf_alloc", n, p))
            self.ret(p)
            return
        if a == DIRTY:
            ptr = u.reg_read(UC_X86_REG_EAX)
            if self.active:
                self.events.append(("dirty", self.name_of(ptr) or ptr))
            self.ret(0)
            return
        if a == DISPATCHER:
            esp = u.reg_read(UC_X86_REG_ESP)
            args = [self.r32(esp + 4 + i * 4) for i in range(12)]
            self.dispatch = {
                "op": u.reg_read(UC_X86_REG_EAX) & 0xFF,
                "flag": args[9] & 0xFF,
                "mode": args[10] & 0xFF,
                "args": args,
                "edx": self.name_of(u.reg_read(UC_X86_REG_EDX)),
                "ecx": self.name_of(u.reg_read(UC_X86_REG_ECX)),
            }
            self.events = [("dispatch", self.dispatch["op"])]
            self.active = True
        super().code(u, a, size, ud)

    def setup(self, name, pixels, w=4, h=4):
        self.setup_layer(name, w, h, pixels)
        img = self.r32(self.LAYERS[name] + 0x34)
        mask = self.LAYERS[name] + 0x8000
        fname = self.LAYERS[name] + 0x8200
        self.u.mem_write(mask, name.encode() + b"_mask\0")
        self.u.mem_write(fname, name.encode() + b"_fname\0")
        self.e.p32(img + MASK, mask)
        self.e.p32(img + FNAME, fname)
        return img

    def info(self, name):
        img = self.r32(self.LAYERS[name] + 0x34)
        buf = self.r32(img + BUF)
        w = struct.unpack("<i", self.u.mem_read(img + W, 4))[0]
        h = struct.unpack("<i", self.u.mem_read(img + H, 4))[0]
        mask_ptr = self.r32(img + MASK)
        fname_ptr = self.r32(img + FNAME)
        return {
            "w": w,
            "h": h,
            "pixels": [list(self.u.mem_read(buf + i * 4, 4)) for i in range(w * h)],
            "flag7e": self.u.mem_read(img + FLAG, 1)[0],
            "mask": self.cstr(mask_ptr) if mask_ptr else None,
            "fname": self.cstr(fname_ptr) if fname_ptr else None,
        }


def command_text(args):
    return " ".join(
        f"{NAMES[kw]}={v.decode() if isinstance(v, bytes) else v}" for kw, v in args
    )


def run_case(name, args, layers, target, source=None, with_copy_fields=False):
    c = Harness()
    for spec in layers:
        c.setup(spec[0], spec[1], *spec[2:])
    before = {spec[0]: c.info(spec[0]) for spec in layers}
    target_img = c.r32(c.LAYERS[target] + 0x34)
    old_buf = c.r32(target_img + BUF)
    c.events = []
    c.dispatch = None
    c.active = False
    c.heap = 0x15000000
    ret = c.run(args)
    c.active = False
    after = {spec[0]: c.info(spec[0]) for spec in layers}
    new_buf = c.r32(target_img + BUF)
    alloc_events = [
        e for e in c.events if e[0] in ("alloc", "realloc", "new", "buf_alloc")
    ]
    alloc_sizes = [e[1] for e in alloc_events]
    alloc_ptrs = [e[2] for e in alloc_events]
    freed = [e[1] for e in c.events if e[0] == "free"]
    deleted = [e[1] for e in c.events if e[0] == "delete"]
    dirty = [e[1] for e in c.events if e[0] == "dirty"]
    d = c.dispatch or {}
    return {
        "ret": ret,
        "command": command_text(args),
        "errors": [e[1] for e in c.errors],
        "lookups": list(c.lookup_names),
        "dispatch": {
            "op": d.get("op"),
            "flag": d.get("flag"),
            "mode": d.get("mode"),
            "arg_edx": d.get("edx"),
            "arg_ecx": d.get("ecx"),
        },
        "target": target,
        "source": source,
        "before": before[target],
        "after": after[target],
        "source_after": after[source] if source else None,
        "allocation_sizes": alloc_sizes,
        "old_buffer_freed": old_buf in freed,
        "buffer_replaced": bool(new_buf != old_buf),
        "in_place": bool(new_buf == old_buf and not alloc_ptrs),
        "published_new_buffer": bool(
            new_buf != old_buf and new_buf in alloc_ptrs and new_buf not in freed
        ),
        "temp_buffers_freed": all(
            p in freed or p in deleted for p in alloc_ptrs if p != new_buf
        ),
        "dirty_layers": dirty,
        "jobs": list(c.jobs),
    }


def cases():
    out = {}
    self_ops = (
        ("akarusa", 38, [(5, 100)], 1),
        ("blur", 43, [(5, 100)], 2),
        ("blur2", 44, [(5, 100)], 3),
        ("blur3", 45, [(5, 100)], 4),
        ("blur4", 46, [(5, 100)], 5),
        ("diffusion", 47, [(5, 100)], 8),
        ("horizontal", 41, [(5, 0)], 9),
        ("meido", 28, [(5, 100)], 10),
        ("mono", 39, [(5, 100)], 0x11),
        ("mosaic", 42, [(5, 100)], 0x12),
        ("raster", 48, [(5, 100)], 0x13),
        ("raster2", 49, [(5, 100)], 0x14),
        ("raster3", 50, [(5, 100)], 0x15),
        ("reverse", 51, [], 0x19),
        ("saido", 27, [(5, 100)], 0x1B),
        ("vertical", 40, [(5, 0)], 0x23),
        ("sepia", 29, [(5, 100)], 0x24),
        ("whirlpool", 55, [(5, 100)], 0x25),
    )
    for name, kw, extra, op in self_ops:
        args = [(0, b"A")] + extra + [(kw, 1)]
        case = run_case(name, args, [("A", PIX)], "A")
        assert case["dispatch"]["op"] == op, (name, case["dispatch"])
        out[name] = case
    for name, kw, mode in (
        ("rectpaint", 52, 1),
        ("rectpaint2", 53, 2),
        ("rectpaint3", 54, 3),
    ):
        args = [(0, b"A"), (5, 0x80123456), (kw, 1)]
        case = run_case(name, args, [("A", PIX)], "A")
        assert case["dispatch"]["op"] == 0x16 and case["dispatch"]["mode"] == mode, (
            name,
            case["dispatch"],
        )
        out[name] = case
    copy_src = [(10 + i, 20 + i, 30 + i, 40 + i) for i in range(16)]
    copy_dst = [(200, 100, 50, 255)] * 16
    out["copy2"] = run_case(
        "copy2",
        [(0, b"A"), (1, b"B"), (59, 1)],
        [("A", copy_src), ("B", copy_dst)],
        "B",
        "A",
        True,
    )
    out["copy2_region"] = run_case(
        "copy2_region",
        [(0, b"A"), (1, b"B"), (8, 1), (9, 1), (10, 2), (11, 2), (59, 1)],
        [("A", copy_src), ("B", copy_dst)],
        "B",
        "A",
        True,
    )
    out["copy"] = run_case(
        "copy",
        [(0, b"A"), (1, b"B"), (58, 1)],
        [("A", copy_src), ("B", copy_dst)],
        "B",
        "A",
        True,
    )
    assert out["copy2"]["dispatch"]["op"] == 7 and out["copy"]["dispatch"]["op"] == 6
    # the allocation is 4*w*h + 4*w + 4 = (4*h + 4) * w + 4 (0x429fdf: eax = 4*h + 4,
    # ecx = eax * w, ecx + 4): the non-square layers tell w from h apart
    wide = [(10 + i, 20 + i, 30 + i, 40 + i) for i in range(8)]
    tall = [(60 + i, 70 + i, 80 + i, 90 + i) for i in range(8)]
    out["alloc_4x2"] = run_case(
        "alloc_4x2", [(0, b"A"), (5, 100), (38, 1)], [("A", wide, 4, 2)], "A"
    )
    out["alloc_2x4"] = run_case(
        "alloc_2x4", [(0, b"A"), (5, 100), (38, 1)], [("A", tall, 2, 4)], "A"
    )
    out["copy2_region_4x2"] = run_case(
        "copy2_region_4x2",
        [(0, b"A"), (1, b"B"), (8, 0), (9, 0), (10, 3), (11, 1), (59, 1)],
        [("A", copy_src), ("B", copy_dst)],
        "B",
        "A",
        True,
    )
    for case, w, h in (
        ("akarusa", 4, 4),
        ("copy2_region", 2, 2),
        ("alloc_4x2", 4, 2),
        ("alloc_2x4", 2, 4),
        ("copy2_region_4x2", 4, 2),
    ):
        r = out[case]
        assert (r["after"]["w"], r["after"]["h"]) == (w, h), (
            case,
            r["after"]["w"],
            r["after"]["h"],
        )
        assert r["allocation_sizes"][0] == 4 * w * h + 4 * w + 4, (
            case,
            r["allocation_sizes"],
        )
    return out


def main():
    out = cases()
    dst = EVIDENCE_ROOT / f"p3_dispatcher_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
        f.write("\n")
    print(f"p3 dispatcher vectors: {len(out)} cases -> {dst}")
    print(json.dumps(out, indent=1)[:4000])
    if GAME:
        write_diff(
            "p3_dispatcher_vectors",
            out,
            {
                "dispatcher": game_map.game_function(0x429F19),
                "rectpaint": game_map.game_function(0x42BA64),
            },
        )


if __name__ == "__main__":
    main()
