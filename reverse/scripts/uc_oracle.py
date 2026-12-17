#!/usr/bin/env python3
"""The phase-IV replay oracle (RE-GOAL.md phase IV): the real engine code keeps the whole layer tree.

`Oracle` is a `CmdHarness` whose layer lookup / creation (`0x422b61`), insertion (`0x457c44`), CG /
CGACT / CGEND handlers and E/A flush all run for real over the super-root node the compositor
harness installs; the host only provides what the engine would take from the OS: decoded pixels
for `FILE=` (the localized `switch/assets/resources` PNGs first, then the original corpus PNGs,
through Pillow, BGRA, transparency flag from the PNG colour type),
the clock (`timeGetTime`), allocation and the error dialogs (recorded).

Every command of a `EUPHORIA_COMMAND_TRACE` stream is replayed with literal argument packets
(`0x4c` integer pushes, `0x4d` string literals) and the keyword types from the real `ysc.ybn`;
`layers()` returns the tree in the shape of the port's `gfx_snapshot` lines so the two can be
compared frame by frame.
"""

import json
import struct
import sys
from pathlib import Path

from unicorn import UC_HOOK_CODE

from common import EVIDENCE_ROOT, WORK_ROOT
from uc_cmd import GAME, CmdHarness, handler_for
import run_p3_decoder_table as dec
from run_p0_cginfo import CGINFO, INFO_READ, WIN_TABLE, WIN_H, WIN_MX, WIN_MY, WIN_W

if GAME:
    import game_map
    from uc_cgact_game import G

    TIME_IAT = game_map.iat_slot(0x56D3DC)
else:
    TIME_IAT = 0x56D3DC

BASE_SLOT = 0x7E4464 if GAME else 0x7E04B4

if GAME:
    from uc_compositor_game import X, Y, W, H, ALPHA, FLAG, MODE, E, BUF

    PEND_E, PEND_E_FLAG, PEND_A, PEND_A_FLAG, MASK, FNAME = (
        0x8A,
        0x8B,
        0x8C,
        0x8E,
        0x4C,
        0x200,
    )
else:
    X, Y, W, H, ALPHA, FLAG, MODE, E, BUF = (
        0x60,
        0x68,
        0x70,
        0x74,
        0x78,
        0x7E,
        0x7F,
        0x81,
        0x90,
    )
    PEND_E, PEND_E_FLAG, PEND_A, PEND_A_FLAG, MASK, FNAME = (
        0x82,
        0x83,
        0x84,
        0x86,
        0x4C,
        0x1F8,
    )
GROUP = 0x30
NODE_CHILD, NODE_LAST, NODE_PREV, NODE_NEXT, NODE_PARENT, NODE_NAME, NODE_Z = (
    0x0,
    0x4,
    0x8,
    0xC,
    0x10,
    0x14,
    0x28,
)
TIME_STUB = 0x0F000300

HANDLERS = {}
CGACT_TEXT_SLOT = None


def _install_handlers():
    """`{command name: (command type, handler address)}` from the handler table and the real
    `ysc.ybn`: entry / decoder type n is the file's 0-based index n (CDDA 0, CG 1, CGACT 2).
    """
    global HANDLERS, CGACT_TEXT_SLOT
    import game_map

    rows, _ = game_map.handler_slots()
    _, commands = dec.parse_ysc(WORK_ROOT / "gamefull" / "ysbin" / "ysc.ybn")
    HANDLERS = {}
    for cmd, sdk_fn, game_fn in rows:
        if cmd < len(commands) and commands[cmd][0]:
            HANDLERS[commands[cmd][0]] = (cmd, game_fn if GAME else sdk_fn)
            if commands[cmd][0] == "CGACT":
                for i, (arg_name, _, _) in enumerate(commands[cmd][1]):
                    if arg_name == "TEXT":
                        CGACT_TEXT_SLOT = i


class Oracle(CmdHarness):
    def __init__(self, assets=None, viewport=(1024, 768)):
        super().__init__()
        self.assets = (
            assets
            if assets is not None
            else {
                **_index_assets(WORK_ROOT / "gamefull" / "cg" / "cg", "cg/"),
                **_index_assets(WORK_ROOT / "gamefull" / "cgsys" / "cgsys", "cgsys/"),
                # the localized patch images the port ships (`switch/assets/resources`, the
                # UPDATE2.YPF replacements the real game reads ahead of the original archives)
                **_index_assets(EVIDENCE_ROOT.parent.parent / "switch" / "assets" / "resources"),
            }
        )
        self._hook_addresses(
            (
                game_map.game_function(0x40CCBC) if GAME else 0x40CCBC,
                game_map.game_function(0x422B61) if GAME else 0x422B61,
                game_map.game_function(0x42306C) if GAME else 0x42306C,
            )
        )
        self.u.mem_write(TIME_STUB, b"\x31\xc0\xc3")
        self.e.p32(TIME_IAT, TIME_STUB)
        self.file_loader = self.load_asset
        self.engine_errors = []
        self.keyword_flags = keyword_flags()
        self.missing_assets = []
        self.skipped_text = 0
        self.loader_names = []
        self.real_empty_file = True
        # The ID classifier `0x40ccbc` runs for real. It takes its full-normalizer branch for
        # every ID holding a path-special byte, a table the engine start-up marks at `0x458cc1`
        # for `.`, `:` and `/`; the compositor harness enters the start-up at `0x458cd5`, past
        # those three writes, so the replay installs them here.
        self.special = game_map.displacement(0x40CCBC, 0x665AC0) if GAME else 0x665AC0
        for ch in b".:/":
            self.u.mem_write(self.special + ch, b"\x01")
        # A group CGACT composes every visible child of the set before its operation: hundreds
        # of layers and millions of row-loop instructions, past the kernel harness's 10-million
        # instruction cap. The cap stopped the handler inside that compose and the replay read the
        # leftover EAX as the command's return; the real engine has no such bound.
        self.e.max_instructions = 0
        # CGINFO: the real handler's LET write is taken at its store function and recorded; the
        # window table answers with the root window (the p0 probe's layout).
        self.query_values = []
        self._hook_addresses((INFO_READ,))
        # A bare handler call carries no LET lvalue, so the query stores into variable slot 0:
        # declared as INT, every integer result (the corpus asks for no other type) reaches the
        # store hook instead of faulting on an empty descriptor.
        self.decl_var(0, 1)
        win0 = self.alloc(0x400, fill=0)
        self.e.p32(WIN_TABLE, win0)
        self.e.p32(WIN_TABLE + 4, win0)
        self.e.p32(win0 + WIN_W, viewport[0])
        self.e.p32(win0 + WIN_H, viewport[1])
        self.e.p32(win0 + WIN_MX, 0)
        self.e.p32(win0 + WIN_MY, 0)
        self.u.mem_map(0x14400000, 0xABC00000)
        base_buffer = self.alloc(0x100, fill=0)
        self.u.mem_write(base_buffer, b"W0\0")
        self.e.p32(BASE_SLOT, base_buffer)
        self.add_node(":", None, 0, 0, is_group=True)
        self.add_node("W0", ":", viewport[0], viewport[1], is_group=True)
        self.sentinel = self.nodes[":"]
        self.root = self.nodes["W0"]
        self.nodes[":/W0"] = self.root
        self.mark_full_dirty("W0")

    def _hook_code(self, u, a, size, ud):
        from unicorn.x86_const import UC_X86_REG_ESP

        if a == INFO_READ:
            esp = u.reg_read(UC_X86_REG_ESP)
            self.query_values.append(struct.unpack("<q", u.mem_read(esp + 12, 8))[0])
            self._ret(0)
            return
        if a == (game_map.game_function(0x40CCBC) if GAME else 0x40CCBC):
            self.trace.append(hex(a))
            return
        if a == (game_map.game_function(0x422B61) if GAME else 0x422B61):
            self.trace.append(hex(a))
            return
        if a == (game_map.game_function(0x42306C) if GAME else 0x42306C):
            from unicorn.x86_const import UC_X86_REG_EDX

            name = self.cstr(u.reg_read(UC_X86_REG_EDX))
            self.loader_names.append(name)
            if name == "" and self.real_empty_file:
                return
        super()._hook_code(u, a, size, ud)

    def load_asset(self, fname):
        """(w, h, BGRA pixels, flag7e) for a `FILE=` name; the corpus PNGs decoded by Pillow."""
        from PIL import Image

        key = asset_key(fname.replace("\\", "/"))
        path = self.assets.get(key) or self.assets.get(key + ".png")
        if path is None:
            if fname:
                self.missing_assets.append(fname)
            return 1, 1, [(128, 128, 128, 0)], 0
        img = Image.open(path)
        flag7e = (
            1 if img.mode in ("RGBA", "LA", "PA") or "transparency" in img.info else 0
        )
        img = img.convert("RGBA")
        w, h = img.size
        rgba = img.tobytes()
        bgra = bytearray(rgba)
        bgra[0::4], bgra[2::4] = rgba[2::4], rgba[0::4]
        pixels = [tuple(bgra[i : i + 4]) for i in range(0, len(bgra), 4)]
        return w, h, pixels, flag7e

    LAYER_COMMANDS = ("CG", "CGACT", "CGEND")
    QUERY_COMMANDS = ("CGINFO",)

    def run(self, name, args):
        """Replay one graphics command: `args` = [(slot, int | str | float [, compound op])] in
        trace order (the compound op byte of a relative `+=` / `-=` keyword travels in the record).
        `CGINFO` runs through its real handler with the LET write recorded in `query_values`;
        `FONT` and `FONTINFO` return `skipped` (the oracle hosts no font slots).
        """
        if name not in self.LAYER_COMMANDS and name not in self.QUERY_COMMANDS:
            return "skipped", [name]
        self.query_values = []
        if name == "CGACT" and CGACT_TEXT_SLOT is not None:
            for arg in args:
                if arg[0] == CGACT_TEXT_SLOT and arg[1] not in (0, 0.0, "", None):
                    self.skipped_text += 1
                    return 0, []
        cmd_id, handler = HANDLERS[name]
        flags = self.keyword_flags.get(name, {})
        recs, types = [], {}
        for arg in args:
            slot, value = arg[0], arg[1]
            op = arg[2] if len(arg) > 2 else 0
            flag = flags.get(slot, 0)
            if isinstance(value, str):
                recs.append(
                    (slot, dec.str_literal(value.encode("latin-1", "replace")), op, 1)
                )
                types[slot] = 1
            elif isinstance(value, float) and flag == 2:
                # a float keyword carries its value as a double packet: an integer packet on a
                # float keyword (CGINFO LET=0.0) leaves the handler's variable index unreadable
                recs.append((slot, b"\x46\x08\x00" + struct.pack("<d", value), op, 2))
                types[slot] = 2
            else:
                vtype = 1 if flag == 2 else 0
                recs.append(
                    (slot, dec.PUSH_I64 + struct.pack("<q", int(value)), op, vtype)
                )
                if flag == 2:
                    types[slot] = 2
        try:
            ret = self.run_handler(handler, cmd_id, recs, kw_types=types)
        except Exception as e:
            return None, [f"fault:{type(e).__name__}"]
        if name in self.QUERY_COMMANDS and not self.query_values:
            # a query that stores through another path than the store hook (a missing layer
            # stores 0): the answer is what the variable holds afterwards
            self.query_values = [self.read_var(0)["values"][0]]
        return ret, [e[1] for e in self.errors]

    def flush(self):
        """The frame-start E/A flush of the whole tree (the frame loop's 0x426c74 on the root set)."""
        from uc_compositor_game import FLUSH_EA

        self.e.cdecl(FLUSH_EA if GAME else 0x426C70, [self.root])

    def _row(self, node, path):
        img = self.r32(node + 0x34)
        group = self.u.mem_read(node + GROUP, 1)[0]
        buf = self.r32(img + BUF)
        fname_ptr = self.r32(img + FNAME)
        fname = self.cstr(fname_ptr) if fname_ptr else ""
        if group:
            texture = "none"
        elif fname == "" and buf:
            texture = (
                "black"
                if (self.i32(img + W), self.i32(img + H)) == (1, 1)
                else f"canvas:{self.i32(img + W)}x{self.i32(img + H)}"
            )
        else:
            texture = f"asset:{fname}"
        mask_ptr = self.r32(img + MASK)
        return [
            "group" if group else "image",
            self.i64(node + NODE_Z),
            struct.unpack("<h", self.u.mem_read(img + ALPHA, 2))[0],
            struct.unpack("<h", self.u.mem_read(img + PEND_A, 2))[0],
            self.u.mem_read(img + E, 1)[0],
            self.u.mem_read(img + PEND_E, 1)[0],
            self.u.mem_read(img + MODE, 1)[0],
            self.i64(img + X),
            self.i64(img + Y),
            self.i32(img + W),
            self.i32(img + H),
            texture,
            self.u.mem_read(img + FLAG, 1)[0],
            self.cstr(mask_ptr) if mask_ptr else None,
        ]

    def layers(self):
        """`{path: [kind, z, alpha, pending_alpha, visible, pending_visible, blend, x, y, w, h, texture, alpha_aware, mask]}`."""
        out = {}

        def walk(node, prefix):
            while node:
                name_ptr = self.r32(node + NODE_NAME)
                name = self.cstr(name_ptr) if name_ptr else ""
                path = f"{prefix}/{name}" if name else prefix
                if self.r32(node + 0x34):
                    out[path] = self._row(node, path)
                if self.u.mem_read(node + GROUP, 1)[0]:
                    walk(self.r32(node + NODE_CHILD), path)
                node = self.r32(node + NODE_NEXT)

        walk(self.r32(self.sentinel + NODE_CHILD), ":")
        return out

    def layer_row(self, path):
        """The `layers()` row of one layer (`:/W0/name`), `None` when it does not exist; the
        children of the root window are indexed by name and re-read on a miss or a stale hit."""
        parts = path.split("/")[1:]
        if not hasattr(self, "_child_index"):
            self._child_index = {}
        node = self.sentinel
        for depth, part in enumerate(parts):
            if node == self.root and depth == 1:
                cached = self._child_index.get(part)
                if cached and self.cstr(self.r32(cached + NODE_NAME)) == part:
                    node = cached
                    continue
                self._child_index = {}
                child = self.r32(node + NODE_CHILD)
                while child:
                    self._child_index[self.cstr(self.r32(child + NODE_NAME))] = child
                    child = self.r32(child + NODE_NEXT)
                node = self._child_index.get(part, 0)
            else:
                if not self.u.mem_read(node + GROUP, 1)[0]:
                    return None
                child = self.r32(node + NODE_CHILD)
                while child and self.cstr(self.r32(child + NODE_NAME)) != part:
                    child = self.r32(child + NODE_NEXT)
                node = child
            if not node:
                return None
        return self._row(node, path)


_install_handlers()


def asset_key(text):
    """A `FILE=` name as the asset index keys it: ASCII case-folded, other bytes kept."""
    return "".join(c.lower() if c.isascii() else c for c in text)


def _index_assets(root, prefix=""):
    """`{key: path}` over the corpus PNGs, keyed by the file name and by the engine's byte
    string for it (the CP932 encoding read as latin-1, the form `cstr` returns)."""
    index = {}
    for p in Path(root).rglob("*.png"):
        rel = p.relative_to(root).as_posix()
        for form in (rel, rel[:-4], prefix + rel, prefix + rel[:-4]):
            index[asset_key(form)] = p
            index[asset_key(form.encode("cp932", "replace").decode("latin-1"))] = p
    return index


def keyword_flags():
    """`{command name: {slot: flag}}` from the real `ysc.ybn`."""
    _, commands = dec.parse_ysc(WORK_ROOT / "gamefull" / "ysbin" / "ysc.ybn")
    return {
        name: {i: flag for i, (_, flag, _) in enumerate(args)}
        for name, args in commands
    }
