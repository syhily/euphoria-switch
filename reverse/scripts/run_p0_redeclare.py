#!/usr/bin/env python3
"""P0 vectors for the two §15.1b items that were static only: the post-decode transparent-pixel
normalisation (item 3, SDK `0x426af0` / game `0x4265b0`: every `alpha == 0` pixel becomes
`0x00808080`) and the runtime redeclaration of INT / FLT / STR (item 6: the slot's value dwords
are zeroed, its type and dimension sizes rewritten, then SET is evaluated; the other buffer
pointer is kept). Both on the SDK and - with `--game` - on game/euphoriaHD.exe."""

import json
import struct
import sys

from unicorn.x86_const import UC_X86_REG_ESP

from common import EVIDENCE_ROOT
from uc_cmd import GAME, handler_for, write_diff
from uc_kernels import Engine

if GAME:
    import game_map
    from uc_let_game import Flow

    NORMALISE = game_map.game_function(0x426AF0)
    INT, FLT, STR = (handler_for(a) for a in (0x43EACC, 0x43C6EC, 0x447FDC))
    REALLOC = game_map.game_function(0x45F4C8)
    W, H, BUF = 0x78, 0x7C, 0x90
else:
    from uc_flow import Flow

    NORMALISE = 0x426AF0
    INT, FLT, STR = 0x43EACC, 0x43C6EC, 0x447FDC
    REALLOC = 0x45F4C8
    W, H, BUF = 0x70, 0x74, 0x90
SUFFIX = "_game" if GAME else ""


def transparent_normalisation():
    e = Engine()
    pixels = [
        (10, 20, 30, 0),
        (128, 128, 128, 0),
        (255, 0, 0, 255),
        (0, 0, 0, 1),
        (7, 8, 9, 128),
        (200, 200, 200, 0),
        (1, 2, 3, 4),
        (0, 0, 0, 0),
    ]
    img, buf = e.DST, e.DST + 0x1000
    e.uc.mem_write(img, b"\0" * 0x100)
    e.p32(img + W, 4)
    e.p32(img + H, 2)
    e.p32(img + BUF, buf)
    e.put(buf, pixels)
    e.custom(NORMALISE, img, 0, 0, [])
    return {
        "input": [list(p) for p in pixels],
        "output": [list(p) for p in e.pixels(buf, 8)],
    }


class RedeclareFlow(Flow):
    def __init__(self):
        super().__init__()
        self.next_buf = self.DATA + 0x32000

    def _alloc_hooks(self, u, a, size, ud):
        if a == 0x4603D0:
            esp = u.reg_read(UC_X86_REG_ESP)
            n = self.r32(esp + 4)
            p = self.next_buf
            self.next_buf += 0x100
            u.mem_write(p, b"\0" * max(n, 0x100))
            (self.ret if not GAME else self._ret)(p)
            return True
        if a == REALLOC:
            esp = u.reg_read(UC_X86_REG_ESP)
            old, n = self.r32(esp + 4), self.r32(esp + 8)
            p = self.next_buf
            self.next_buf += 0x400
            u.mem_write(p, b"\0" * 0x400)
            if old:
                u.mem_write(p, bytes(u.mem_read(old, min(n, 0x400))))
            (self.ret if not GAME else self._ret)(p)
            return True
        return False

    if GAME:

        def _hook_code(self, u, a, size, ud):
            if self._alloc_hooks(u, a, size, ud):
                return
            super()._hook_code(u, a, size, ud)

    else:

        def code(self, u, a, s, d):
            if self._alloc_hooks(u, a, s, d):
                return
            super().code(u, a, s, d)

    def declare(self, slot, vtype, dims, values):
        d = self.DATA + 0x30000 + (slot - 300) * 0x40
        buf = self.DATA + 0x31000 + (slot - 300) * 0x400
        self.u.mem_write(d, b"\0" * 0x40)
        self.u.mem_write(d, bytes([vtype, len(dims)]))
        for i, n in enumerate(dims):
            self.e.p32(d + 4 + i * 4, n)
        self.u.mem_write(d + 0x28, struct.pack("<q", max(1, len(values))))
        self.e.p32(d + 0x34, buf)
        self.e.p32(d + 0x30, buf)
        for i, v in enumerate(values):
            self.u.mem_write(
                buf + i * 8,
                (
                    struct.pack("<d", v)
                    if isinstance(v, float)
                    else (
                        struct.pack("<q", v)
                        if isinstance(v, int)
                        else v.ljust(8, b"\0")[:8]
                    )
                ),
            )
        self.e.p32(self.vars + slot * 4, d)
        return d, buf

    def snapshot(self, d, buf):
        return {
            "type": self.u.mem_read(d, 1)[0],
            "dim_count": self.u.mem_read(d + 1, 1)[0],
            "dims": [self.r32(d + 4 + i * 4) for i in range(2)],
            "count": self.q64(d + 0x28),
            "int_buf": "old" if self.r32(d + 0x30) == buf else "new",
            "flt_buf": "old" if self.r32(d + 0x34) == buf else "new",
            "value": self.q64(self.r32(d + 0x30)) if self.r32(d + 0x30) else None,
        }


def redeclarations():
    out = {}
    for name, addr, cmd, old_type, new_type, rhs, typ, want in (
        ("int", INT, 36, 2, 1, 42, 1, 42),
        ("int_from_str", INT, 36, 3, 1, 7, 1, 7),
        ("flt", FLT, 20, 1, 2, 1.5, 2, None),
        ("flt_whole", FLT, 20, 1, 2, 3.0, 2, None),
        ("str", STR, 75, 1, 3, b"hi", 0, None),
    ):
        f = RedeclareFlow()
        d, buf = f.declare(
            300,
            old_type,
            (3,),
            (
                [7.5, 8.5, 9.5]
                if old_type == 2
                else [1, 2, 3] if old_type == 1 else [b"abc", b"de", b"f"]
            ),
        )
        before = f.snapshot(d, buf)
        raw = (
            f.rhs_str(rhs) if typ == 0 else f.rhs_float(rhs) if typ == 2 else f.i64(rhs)
        )
        r = f.execute(addr, cmd, [(0, f.ref(300), 1, None), (0, raw, typ, None)])
        after = f.snapshot(d, buf)
        assert r == 0, (name, hex(r))
        assert (
            after["type"] == new_type
            and after["dim_count"] == 0
            and after["dims"] == [0, 0]
            and after["count"] == 1
        ), (name, after)
        if want is not None:
            assert after["value"] == want, (name, after)
        if new_type == 2:
            v = struct.unpack("<d", f.u.mem_read(f.r32(d + 0x34), 8))[0]
            assert v == (1.5 if name == "flt" else 3.0), (name, v)
            after["int_buf_kept_old_pointer"] = after["int_buf"] == "old"
            after["value_f64"] = v
        out[name] = {"before": before, "after": after, "return": r}
    return out


def main():
    out = {
        "transparent_normalisation": transparent_normalisation(),
        "redeclaration": redeclarations(),
    }
    n = out["transparent_normalisation"]
    assert [p for p in n["output"]] == [
        [128, 128, 128, 0],
        [128, 128, 128, 0],
        [255, 0, 0, 255],
        [0, 0, 0, 1],
        [7, 8, 9, 128],
        [128, 128, 128, 0],
        [1, 2, 3, 4],
        [128, 128, 128, 0],
    ], n
    dst = EVIDENCE_ROOT / f"p0_redeclare_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    if GAME:
        write_diff(
            "p0_redeclare_vectors",
            out,
            {"normalise": NORMALISE, "int": INT, "flt": FLT, "str": STR},
        )
    print(f"p0 redeclare vectors: 2/2 suites passed -> {dst}")


if __name__ == "__main__":
    main()
