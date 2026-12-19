#!/usr/bin/env python3
from paths import extracted_ysbin, extracted_root
"""The phase-IV replay oracle (RE-GOAL.md phase IV): the real engine code keeps the whole layer tree.

`Oracle` is a `CmdHarness` whose layer lookup / creation (`0x422b61`), insertion (`0x457c44`), CG /
CGACT / CGEND handlers and E/A flush all run for real over the super-root node the compositor
harness installs; the host only provides what the engine would take from the OS: decoded pixels
for `FILE=` (the localized `switch/assets` PNGs first, then the original corpus PNGs,
through Pillow, BGRA, transparency flag from the PNG colour type),
the clock (`timeGetTime`), allocation and the error dialogs (recorded).

Every command of a `EUPHORIA_COMMAND_TRACE` stream is replayed with literal argument packets
(`0x4c` integer pushes, `0x4d` string literals) and the keyword types from the real `ysc.ybn`;
`layers()` returns the tree in the shape of the port's `gfx_snapshot` lines so the two can be
compared frame by frame.
"""

import hashlib
import json
import struct
import sys
from pathlib import Path

from unicorn import UC_HOOK_CODE

from common import EVIDENCE_ROOT, WORK_ROOT
from uc_cmd import GAME, CmdHarness, handler_for
import run_p3_decoder_table as dec
from run_p0_cginfo import CGINFO, INFO_READ, WIN_TABLE, WIN_H, WIN_MX, WIN_MY, WIN_W
import uc_text as text
from run_p1_word_font_math_win import HWND_TABLE

GDI_BASE = 0x0F000500
WIN_BASE = 0x0F000700
WINAPI_SLOTS = (
    ("GetLocalTime", 0x56D080, 0x00),
    ("GetClientRect", 0x56D33C, 0x10),
    ("GetWindowRect", 0x56D344, 0x20),
    ("IsIconic", 0x56D38C, 0x30),
    ("GetWindowLongA", 0x56D358, 0x40),
)
GDI_SLOTS = (
    ("SelectObject", 0x56D024, 0x000, 0, 8),
    ("TextOutA", 0x56D034, 0x010, 1, 20),
    ("CreateCompatibleDC", 0x56D028, 0x020, 300, 4),
    ("SetBkMode", 0x56D030, 0x030, 1, 8),
    ("CreateFontIndirectA", 0x56D038, 0x040, 400, 4),
    ("CreateDIBSection", 0x56D03C, 0x050, 200, 24),
    ("DeleteObject", 0x56D050, 0x060, 1, 4),
    ("DeleteDC", 0x56D054, 0x070, 1, 4),
    ("GetDC", 0x56D35C, 0x080, 100, 4),
    ("ReleaseDC", 0x56D360, 0x090, 1, 8),
    ("SetTextColor", 0x56D064, 0x0A0, 1, 8),
)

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
QUERY_LET = {}


def buffer_sha256_hex(data):
    return hashlib.sha256(data).hexdigest()


def _install_handlers():
    """`{command name: (command type, handler address)}` from the handler table and the real
    `ysc.ybn`: entry / decoder type n is the file's 0-based index n (CDDA 0, CG 1, CGACT 2).
    """
    global HANDLERS, CGACT_TEXT_SLOT, QUERY_LET
    import game_map

    rows, _ = game_map.handler_slots()
    _, commands = dec.parse_ysc(extracted_ysbin(WORK_ROOT) / "ysc.ybn")
    HANDLERS = {}
    for cmd, sdk_fn, game_fn in rows:
        args = commands[game_map.game_command(cmd)][1]
        name = commands[game_map.game_command(cmd)][0]
        if name:
            HANDLERS[name] = (cmd, game_fn if GAME else sdk_fn)
            for i, (arg_name, _, _) in enumerate(args):
                if arg_name == "TEXT" and name == "CGACT":
                    CGACT_TEXT_SLOT = i
                if arg_name == "LET":
                    QUERY_LET[name] = i


class Oracle(CmdHarness):
    def __init__(self, assets=None, viewport=(1024, 768)):
        super().__init__()
        self.assets = (
            assets
            if assets is not None
            else {
                **_index_assets(extracted_root(WORK_ROOT) / "cg" / "cg", "cg/"),
                **_index_assets(extracted_root(WORK_ROOT) / "cgsys" / "cgsys", "cgsys/"),
                **_index_assets(
                    EVIDENCE_ROOT.parent.parent / "switch" / "assets"
                ),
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
        self.special = game_map.displacement(0x40CCBC, 0x665AC0) if GAME else 0x665AC0
        for ch in b".:/":
            self.u.mem_write(self.special + ch, b"\x01")
        self.e.max_instructions = 0
        self.query_values = []
        self._hook_addresses((INFO_READ,))
        self.gdi_calls = {}
        self.gdi_textout = 0
        self.gdi_face = 1
        self.gdi_proportional = 0
        self.gdi_pattern = b"\xff" * 4096
        self.gdi_text_commands = 0
        self.last_text = False
        self.text_dib = self.alloc(0x10000, fill=0xFF)
        self.text_ch = self.alloc(0x100, fill=0)
        self.u.mem_write(self.text_ch, b"FACE\0")
        self.text_arr = self.alloc(0x800, fill=0)
        self.e.p32(text.BUF_PTR, self.text_dib)
        self.e.p32(text.PITCH, 2)
        self.u.mem_write(text.TEXT_EN, b"\0" * 4)
        self.e.p32(text.F740, self.text_arr + 0x500)
        self.e.p32(text.F784, self.text_arr + 0x600)
        self.e.p32(text.WINTAB, self.text_arr + 0x700)
        self.e.p32(self.text_arr + 0x700 + 0x2A4, 1)
        self.e.p32(text.F764, 0)
        self.e.p32(text.F7E8, 0)
        self.e.p32(text.F808, 0)
        self.u.mem_write(text.GDI_FLAG, b"\x01")
        self.text_ctx = self.alloc(0x100, fill=0)
        self.e.p32(text.TEXT_CTX, self.text_ctx)
        self.e.p32(self.text_ctx + 0x20, 20)
        self.e.p32(self.text_ctx + 0x24, 20)
        self.e.p32(self.text_ctx + 0x28, 0xFFFFFF)
        self.e.p32(self.text_ctx + 0x2C, 0xFFFFFF)
        self.u.mem_write(self.text_ctx + 0x30, b"\x01\x00\x00\x00\x01")
        for name, iat, offset, _, _ in GDI_SLOTS:
            self.e.p32(text.I(iat), GDI_BASE + offset)
        self.winapi_calls = {}
        for name, iat, offset in WINAPI_SLOTS:
            self.e.p32(text.I(iat), WIN_BASE + offset)
        self._hook_addresses(
            tuple(GDI_BASE + offset for _, _, offset, _, _ in GDI_SLOTS)
            + tuple(WIN_BASE + offset for _, _, offset in WINAPI_SLOTS)
            + (text.PROP, text.FACE, text.CH_FN, text.CF78)
        )
        self.e.custom(text.FONT_SETUP, 16, 20, 0, [16, 20, 0, 0])
        self.gdi_init_calls = dict(self.gdi_calls)
        self.gdi_calls.clear()
        self.decl_var(0, 1)
        win0 = self.alloc(0x400, fill=0)
        self.win0 = win0
        self.e.p32(WIN_TABLE, win0)
        self.e.p32(WIN_TABLE + 4, win0)
        for i in range(4):
            self.e.p32(HWND_TABLE + i * 4, 0 if i == 0 else 0xFFFFFFFF)
        self.e.p32(win0 + WIN_W, viewport[0])
        self.e.p32(win0 + WIN_H, viewport[1])
        self.e.p32(win0 + WIN_MX, 0)
        self.e.p32(win0 + WIN_MY, 0)
        self.u.mem_write(
            win0 + 0x1D, "euphoria ＨＤリマスター".encode("cp932") + b"\x00"
        )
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

        if WIN_BASE <= a < WIN_BASE + 0x50:
            offset = a - WIN_BASE
            names = {o: n for n, _, o in WINAPI_SLOTS}
            name = names.get(offset, hex(offset))
            self.winapi_calls[name] = self.winapi_calls.get(name, 0) + 1
            from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_EAX

            esp = u.reg_read(UC_X86_REG_ESP)
            if name == "GetLocalTime":
                ptr = self.r32(esp + 4)
                self.u.mem_write(
                    ptr,
                    struct.pack("<8H", 2012, 9, 0, 2, 12, 34, 20, 0),
                )
                retval, extra = 0, 4
            elif name in ("GetClientRect", "GetWindowRect"):
                ptr = self.r32(esp + 8)
                if ptr:
                    self.u.mem_write(ptr, struct.pack("<4i", 0, 0, 1024, 768))
                retval, extra = 1, 8
            elif name == "IsIconic":
                retval, extra = 0, 4
            elif name == "GetWindowLongA":
                retval, extra = 0, 8
            else:
                retval, extra = 0, 4
            dst = self.r32(esp)
            u.reg_write(UC_X86_REG_ESP, esp + 4 + extra)
            u.reg_write(UC_X86_REG_EIP, dst)
            u.reg_write(UC_X86_REG_EAX, retval & 0xFFFFFFFF)
            return
        if a == text.PROP:
            self._ret(self.gdi_proportional)
            return
        if a == text.FACE:
            self._ret(self.gdi_face)
            return
        if a == text.CH_FN:
            self._ret(self.text_ch)
            return
        if a == text.CF78:
            self._ret(0)
            return
        if GDI_BASE <= a < GDI_BASE + 0x0B0:
            offset = a - GDI_BASE
            for name, _, slot_offset, retval, extra in GDI_SLOTS:
                if slot_offset != offset:
                    continue
                self.gdi_calls[name] = self.gdi_calls.get(name, 0) + 1
                if name == "TextOutA":
                    self.gdi_textout += 1
                    self.u.mem_write(self.text_dib, self.gdi_pattern)
                if name == "CreateDIBSection":
                    esp = u.reg_read(UC_X86_REG_ESP)
                    self.e.p32(self.r32(esp + 16), self.text_dib)
                from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_EAX

                esp = u.reg_read(UC_X86_REG_ESP)
                dst = self.r32(esp)
                u.reg_write(UC_X86_REG_ESP, esp + 4 + extra)
                u.reg_write(UC_X86_REG_EIP, dst)
                u.reg_write(UC_X86_REG_EAX, retval & 0xFFFFFFFF)
                return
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
        rgba = bytearray(img.tobytes())
        for i in range(0, len(rgba), 4):
            if rgba[i + 3] == 0:
                rgba[i : i + 3] = b"\x80\x80\x80"
        bgra = bytearray(rgba)
        bgra[0::4], bgra[2::4] = rgba[2::4], rgba[0::4]
        pixels = [tuple(bgra[i : i + 4]) for i in range(0, len(bgra), 4)]
        return w, h, pixels, flag7e

    LAYER_COMMANDS = ("CG", "CGACT", "CGEND", "FONT")
    QUERY_COMMANDS = ("CGINFO", "WINDOWINFO", "FONTINFO")

    def run(self, name, args):
        """Replay one graphics command: `args` = [(slot, int | str | float [, compound op])] in
        trace order (the compound op byte of a relative `+=` / `-=` keyword travels in the record).
        `CGINFO` runs through its real handler with the LET write recorded in `query_values`;
        `FONT` and truthy `CGACT TEXT` run through their real handlers on the GDI API stubs;
        `FONTINFO` returns `skipped` (the oracle hosts no full font enumeration).
        """
        if name not in self.LAYER_COMMANDS and name not in self.QUERY_COMMANDS:
            return "skipped", [name]
        self.query_values = []
        self.last_text = False
        if name == "CGACT" and CGACT_TEXT_SLOT is not None:
            for arg in args:
                if arg[0] == CGACT_TEXT_SLOT and arg[1] not in (0, 0.0, "", None):
                    self.gdi_text_commands += 1
                    self.last_text = True
                    break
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
            self.query_values = [self.read_var(0)["values"][0]]
        return ret, [e[1] for e in self.errors]

    def run_query(self, name, args, want_str=False):
        self.query_values = []
        self.last_text = False
        self.decl_var(0, 3 if want_str else 1, init=[b""] if want_str else [0])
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
                recs.append((slot, b"\x46\x08\x00" + struct.pack("<d", value), op, 2))
                types[slot] = 2
            else:
                vtype = 1 if flag == 2 else 0
                recs.append(
                    (slot, dec.PUSH_I64 + struct.pack("<q", int(value)), op, vtype)
                )
                if flag == 2:
                    types[slot] = 2
        let_slot = QUERY_LET.get(name)
        if let_slot is not None:
            recs.append((let_slot, self.pkt_var(0), 0, 0))
            types[let_slot] = 0
        desc = self.r32(self.VARS)
        if desc:
            buf = self.r32(desc + 0x30)
            if buf:
                self.p64(buf, 0)
        try:
            ret = self.run_handler(handler, cmd_id, recs, kw_types=types)
        except Exception as e:
            return None, [f"fault:{type(e).__name__}"], None
        if want_str:
            value = self.read_var(0)["values"][0]
            self.decl_var(0, 1, init=[0])
        else:
            value = (
                self.query_values[0]
                if self.query_values
                else self.read_var(0)["values"][0]
            )
        return ret, [e[1] for e in self.errors], value

    def flush(self):
        """The frame-start E/A flush of the whole tree (the frame loop's 0x426c74 on the root set)."""
        from uc_compositor_game import FLUSH_EA

        self.e.cdecl(FLUSH_EA if GAME else 0x426C70, [self.root])

    def set_cursor(self, x, y):
        self.e.p32(self.win0 + WIN_MX, x)
        self.e.p32(self.win0 + WIN_MY, y)

    def compose_surface(self):
        """Run the real CPU compositor on the root window and return `(w, h, RGBA)`
        in the port `Surface` channel order."""
        img = self.r32(self.root + 0x34)
        saved_flag = bytes(self.u.mem_read(img + FLAG, 1))
        w = self.i32(img + W)
        h = self.i32(img + H)
        buf = self.r32(img + BUF)
        if buf != 0 and w > 0 and h > 0:
            self.u.mem_write(buf, b"\x00\x00\x00\xff" * (w * h))
        compose = game_map.game_function(0x421904) if GAME else 0x421904
        self.e.cdecl(compose, [self.root, 0, 0])
        self.u.mem_write(img + FLAG, saved_flag)
        w = self.i32(img + W)
        h = self.i32(img + H)
        p = self.r32(img + BUF)
        if p == 0 or w <= 0 or h <= 0:
            return max(w, 0), max(h, 0), b""
        raw = bytes(self.u.mem_read(p, w * h * 4))
        out = bytearray(len(raw))
        out[0::4] = raw[2::4]
        out[1::4] = raw[1::4]
        out[2::4] = raw[0::4]
        out[3::4] = raw[3::4]
        return w, h, bytes(out)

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

    def _walk_nodes(self):
        def walk(node, prefix):
            while node:
                name_ptr = self.r32(node + NODE_NAME)
                name = self.cstr(name_ptr) if name_ptr else ""
                path = f"{prefix}/{name}" if name else prefix
                if self.r32(node + 0x34):
                    yield path, node
                if self.u.mem_read(node + GROUP, 1)[0]:
                    yield from walk(self.r32(node + NODE_CHILD), path)
                node = self.r32(node + NODE_NEXT)

        yield from walk(self.r32(self.sentinel + NODE_CHILD), ":")

    def layers(self):
        """`{path: [kind, z, alpha, pending_alpha, visible, pending_visible, blend, x, y, w, h, texture, alpha_aware, mask]}`."""
        return {path: self._row(node, path) for path, node in self._walk_nodes()}

    def text_state(self):
        ctx = self.r32(text.TEXT_CTX)
        if not ctx:
            return {}

        def u32(off):
            return self.r32(ctx + off)

        def s32(off):
            value = u32(off)
            return value - 0x1_0000_0000 if value & 0x8000_0000 else value

        def u8(off):
            return int(self.u.mem_read(ctx + off, 1)[0])

        return {
            "size_x": s32(0x20),
            "size_y": s32(0x24),
            "color": u32(0x28) & 0xFFFFFF,
            "color2": s32(0x2C),
            "bold": u8(0x32),
            "antialias": u8(0x34),
            "draw_mode": u8(0x33),
            "gradation": u8(0x30),
            "rotation": u8(0x31),
        }

    def buffers(self):
        out = {}
        for path, node in self._walk_nodes():
            if self.u.mem_read(node + GROUP, 1)[0]:
                continue
            img = self.r32(node + 0x34)
            w, h, buf = self.i32(img + W), self.i32(img + H), self.r32(img + BUF)
            if w <= 0 or h <= 0 or buf == 0:
                continue
            raw = bytes(self.u.mem_read(buf, w * h * 4))
            rgba = bytearray(raw)
            rgba[0::4], rgba[2::4] = raw[2::4], raw[0::4]
            out[path] = {"w": w, "h": h, "hash": buffer_sha256_hex(rgba)}
        return out

    def layer_row(self, path):
        """The `layers()` row of one layer (`:/W0/name`), `None` when it does not exist; the
        children of the root window are indexed by name and re-read on a miss or a stale hit.
        """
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
    _, commands = dec.parse_ysc(extracted_ysbin(WORK_ROOT) / "ysc.ybn")
    return {
        name: {i: flag for i, (_, flag, _) in enumerate(args)}
        for name, args in commands
    }
