#!/usr/bin/env python3
"""P0 Unicorn vectors for WINDOW (0x44e4f0, cmd 0x57) and WINDOWINFO (0x450130, cmd 0x59)."""

import json
import struct
import sys
from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP
from uc_cmd import CmdHarness, GAME, handler_for, write_diff

if GAME:
    import game_map

    WINDOW, WINDOWINFO = handler_for(0x44E4F0), handler_for(0x450130)
    _op = game_map.operand_pairs(0x44E4F0, WINDOW, 0x1000)
    _one = lambda d: next(iter(_op[d])) if len(_op.get(d, ())) == 1 else None
    SCREEN_W, SCREEN_H, LAYERED = _one(0x7E042C), _one(0x7E0430), _one(0x7E01C4)
    FULLSCREEN, FULLSCREEN2 = _one(0x7E0360), _one(0x7E0364)
    WIN_TABLE, HWND_TABLE = _one(0x7E06EC), _one(0x7E0494)
    assert None not in (
        SCREEN_W,
        SCREEN_H,
        LAYERED,
        FULLSCREEN,
        FULLSCREEN2,
        WIN_TABLE,
        HWND_TABLE,
    )
    HINSTANCE = game_map.displacement(0x45858E, 0x7E0328)
    DISPLAYNO, RESIZE, CLASS_NAME = (
        game_map.union_displacement(a, lambda c: True)
        for a in (0x7E0230, 0x7E0368, 0x65F4C0)
    )
    WINDOWED, _UNUSED_7E035C = None, None
    from uc_cgact_game import G

    CRT_SLOT, CRT_FILL = G["crt_fns"][0], G["zerofill"]
    I = game_map.iat_slot
    for _d in (0x00, 0x0C, 0x10, 0x14, 0x18, 0x1A, 0x1D, 0x2A4, 0x2A8):
        assert _op.get(_d) in ([_d], None) or game_map.paired(0x44FBAC, _d, _d), (
            hex(_d),
            _op.get(_d),
        )
else:
    WINDOW, WINDOWINFO = 0x44E4F0, 0x450130
    SCREEN_W, SCREEN_H, HINSTANCE, DISPLAYNO = 0x7E042C, 0x7E0430, 0x7E0328, 0x7E0230
    FULLSCREEN, FULLSCREEN2, RESIZE, WINDOWED, _UNUSED_7E035C, LAYERED, CLASS_NAME = (
        0x7E0360,
        0x7E0364,
        0x7E0368,
        0x7E036C,
        0x7E035C,
        0x7E01C4,
        0x65F4C0,
    )
    WIN_TABLE, HWND_TABLE = 0x7E06EC, 0x7E0494
    CRT_SLOT, CRT_FILL = 0x5B3480, 0x403184
    I = lambda a: a
SUFFIX = "_game" if GAME else ""


class WindowHarness(CmdHarness):
    STUB_BASE = 0x0F000600

    def _w8(self, addr, value):
        if addr is not None:
            self.u.mem_write(addr, value)

    def _p32(self, addr, value):
        if addr is not None:
            self.e.p32(addr, value)

    def __init__(self):
        super().__init__()
        self.e.p32(CRT_SLOT, CRT_FILL)
        self.e.p32(SCREEN_W, 1920)
        self.e.p32(SCREEN_H, 1080)
        self._p32(HINSTANCE, 0x00400000)
        self._p32(DISPLAYNO, 0)
        self._w8(FULLSCREEN, b"\x00")
        self._w8(FULLSCREEN2, b"\x00")
        self._w8(RESIZE, b"\x00")
        self._w8(WINDOWED, b"\x01")
        self._w8(_UNUSED_7E035C, b"\x00")
        self._w8(LAYERED, b"\x00")
        self._w8(CLASS_NAME, b"YURIS_CLASS\x00")

        self.wins = []
        self.hwnd_state = {}
        self.next_hwnd = 0x20000
        for i in range(4):
            w = self.alloc(0x400, fill=0)
            self.e.p32(w + 0x00, i)
            self.e.p32(WIN_TABLE + i * 4, w)
            self.e.p32(HWND_TABLE + i * 4, 0 if i == 0 else 0xFFFFFFFF)
            self.wins.append(w)

        init_title = self.alloc(64, fill=0)
        self.u.mem_write(
            init_title, "euphoria ＨＤリマスター".encode("cp932") + b"\x00"
        )
        self.e.p32(self.wins[0] + 0x0C, 1024)
        self.e.p32(self.wins[0] + 0x10, 768)
        self.e.p32(self.wins[0] + 0x2A4, 0x10000)
        self.u.mem_write(self.wins[0] + 0x18, b"\x01")
        self.u.mem_write(self.wins[0] + 0x2A8, b"\x01")
        self.hwnd_state[0x10000] = {
            "x": 100,
            "y": 50,
            "cw": 1024,
            "ch": 768,
            "border_l": 8,
            "border_t": 30,
            "border_r": 8,
            "border_b": 8,
            "style": 0x02CB0000,
            "exstyle": 0,
            "iconic": 0,
            "visible": 1,
            "text": "euphoria ＨＤリマスター".encode("cp932"),
        }
        self.u.mem_write(
            self.wins[0] + 0x1D, self.hwnd_state[0x10000]["text"] + b"\x00"
        )
        self.e.p32(self.wins[0] + 0x14, 256)
        self.u.mem_write(self.wins[0] + 0x1A, bytes([1, 1, 1]))

        self.flash_calls = []
        self.show_calls = []
        self.send_text_calls = []
        self.setpos_calls = []

        self._stubs = {}
        self._stub_off = 0
        self._wire_stdcall(I(0x56D058), 1, self._stub_ret1)
        self._wire_stdcall(I(0x56D204), 1, self._stub_load_library)
        self._wire_stdcall(I(0x56D208), 2, self._stub_get_proc_addr)
        self._wire_stdcall(I(0x56D21C), 1, self._stub_ret1)
        self._wire_stdcall(I(0x56D270), 2, self._stub_ret0)
        self._wire_stdcall(I(0x56D294), 1, self._stub_ret0)
        self._wire_stdcall(I(0x56D2A0), 2, self._stub_ret1)
        self._wire_stdcall(I(0x56D2AC), 1, self._stub_open_icon)
        self._wire_stdcall(I(0x56D2B0), 1, self._stub_ret1)
        self._wire_stdcall(I(0x56D2D0), 6, self._stub_move_window)
        self._wire_stdcall(I(0x56D2D4), 5, self._stub_set_rect)
        self._wire_stdcall(I(0x56D2D8), 4, self._stub_adjust_rect)
        self._wire_stdcall(I(0x56D2F4), 7, self._stub_set_window_pos)
        self._wire_stdcall(I(0x56D304), 4, self._stub_sys_params)
        self._wire_stdcall(I(0x56D320), 2, self._stub_ret1)
        self._wire_stdcall(I(0x56D33C), 2, self._stub_get_client_rect)
        self._wire_stdcall(I(0x56D344), 2, self._stub_get_window_rect)
        self._wire_stdcall(I(0x56D348), 12, self._stub_create_window)
        self._wire_stdcall(I(0x56D354), 3, self._stub_set_window_long)
        self._wire_stdcall(I(0x56D358), 2, self._stub_get_window_long)
        self._wire_stdcall(I(0x56D384), 4, self._stub_send_message)
        self._wire_stdcall(I(0x56D388), 2, self._stub_show_window)
        self._wire_stdcall(I(0x56D38C), 1, self._stub_is_iconic)
        self._wire_stdcall(I(0x56D390), 1, self._stub_ret1)
        self._wire_stdcall(I(0x56D3A8), 4, self._stub_ret1)
        self.flash_stub_va = self._alloc_stdcall(1, self._stub_flash_window_ex)

    def _alloc_stdcall(self, nargs, fn):
        va = self.STUB_BASE + self._stub_off
        self._stub_off += 0x10
        if nargs == 0:
            self.u.mem_write(va, b"\xc3")
        else:
            self.u.mem_write(va, struct.pack("<BH", 0xC2, nargs * 4))
        self._stubs[va] = (nargs, fn)
        self._hook_addresses((va,))
        return va

    def _wire_stdcall(self, iat_va, nargs, fn):
        va = self._alloc_stdcall(nargs, fn)
        self.e.p32(iat_va, va)
        return va

    def _read_cstr(self, ptr, limit=512):
        if ptr == 0:
            return b""
        return bytes(self.u.mem_read(ptr, limit)).split(b"\x00")[0]

    def _args(self, u, n):
        esp = u.reg_read(UC_X86_REG_ESP)
        return [self.r32(esp + 4 + i * 4) for i in range(n)]

    def _hook_code(self, u, a, size, ud):
        if a in self._stubs:
            nargs, fn = self._stubs[a]
            res = fn(self._args(u, nargs))
            u.reg_write(UC_X86_REG_EAX, res & 0xFFFFFFFF)
            return
        super()._hook_code(u, a, size, ud)

    def _stub_ret0(self, args):
        return 0

    def _stub_ret1(self, args):
        return 1

    def _stub_load_library(self, args):
        return 0x77000000

    def _stub_get_proc_addr(self, args):
        name = self._read_cstr(args[1])
        if name == b"FlashWindowEx":
            return self.flash_stub_va
        return 0

    def _stub_flash_window_ex(self, args):
        p = args[0]
        cb, hwnd, flags, count, timeout = struct.unpack("<5I", self.u.mem_read(p, 20))
        self.flash_calls.append(
            {
                "cbSize": cb,
                "hwnd": hex(hwnd),
                "dwFlags": flags,
                "uCount": count,
                "dwTimeout": timeout,
            }
        )
        return 1

    def _stub_set_rect(self, args):
        prc, l, t, r, b = args
        self.u.mem_write(prc, struct.pack("<4i", l, t, r, b))
        return 1

    def _stub_adjust_rect(self, args):
        prc, style, menu, exstyle = args
        l, t, r, b = struct.unpack("<4i", self.u.mem_read(prc, 16))
        self.u.mem_write(prc, struct.pack("<4i", l - 8, t - 30, r + 8, b + 8))
        return 1

    def _stub_get_client_rect(self, args):
        hwnd, prc = args
        st = self.hwnd_state[hwnd]
        self.u.mem_write(prc, struct.pack("<4i", 0, 0, st["cw"], st["ch"]))
        return 1

    def _stub_get_window_rect(self, args):
        hwnd, prc = args
        st = self.hwnd_state[hwnd]
        l = st["x"]
        t = st["y"]
        r = l + st["cw"] + st["border_l"] + st["border_r"]
        b = t + st["ch"] + st["border_t"] + st["border_b"]
        self.u.mem_write(prc, struct.pack("<4i", l, t, r, b))
        return 1

    def _stub_move_window(self, args):
        hwnd, x, y, w, h, repaint = args
        x = struct.unpack("<i", struct.pack("<I", x))[0]
        y = struct.unpack("<i", struct.pack("<I", y))[0]
        w = struct.unpack("<i", struct.pack("<I", w))[0]
        h = struct.unpack("<i", struct.pack("<I", h))[0]
        st = self.hwnd_state[hwnd]
        st["x"] = x
        st["y"] = y
        if w > st["border_l"] + st["border_r"]:
            st["cw"] = w - st["border_l"] - st["border_r"]
        if h > st["border_t"] + st["border_b"]:
            st["ch"] = h - st["border_t"] - st["border_b"]
        return 1

    def _stub_set_window_pos(self, args):
        hwnd, after, x, y, cx, cy, flags = args
        x = struct.unpack("<i", struct.pack("<I", x))[0]
        y = struct.unpack("<i", struct.pack("<I", y))[0]
        st = self.hwnd_state[hwnd]
        if (flags & 0x2) == 0:
            st["x"] = x
            st["y"] = y
        self.setpos_calls.append(
            {"hwnd": hex(hwnd), "after": after, "x": x, "y": y, "flags": hex(flags)}
        )
        return 1

    def _stub_sys_params(self, args):
        action, p1, pv, winini = args
        if action == 0x30:
            self.u.mem_write(pv, struct.pack("<4i", 0, 0, 1920, 1040))
            return 1
        return 0

    def _stub_create_window(self, args):
        ex, cls, title, style, x, y, w, h, parent, menu, inst, param = args
        hwnd = self.next_hwnd
        self.next_hwnd += 0x10000
        self.hwnd_state[hwnd] = {
            "x": x,
            "y": y,
            "cw": w - 16,
            "ch": h - 38,
            "border_l": 8,
            "border_t": 30,
            "border_r": 8,
            "border_b": 8,
            "style": style,
            "exstyle": ex,
            "iconic": 0,
            "visible": 1,
            "text": self._read_cstr(title),
        }
        return hwnd

    def _stub_get_window_long(self, args):
        hwnd, idx = args
        st = self.hwnd_state[hwnd]
        if idx == 0xFFFFFFF0:
            return st["style"]
        if idx == 0xFFFFFFEC:
            return st["exstyle"]
        return 0

    def _stub_set_window_long(self, args):
        hwnd, idx, val = args
        st = self.hwnd_state[hwnd]
        if idx == 0xFFFFFFF0:
            old = st["style"]
            st["style"] = val
            return old
        return 0

    def _stub_send_message(self, args):
        hwnd, msg, wp, lp = args
        if msg == 0x0C:
            txt = self._read_cstr(lp)
            self.hwnd_state[hwnd]["text"] = txt
            self.send_text_calls.append({"hwnd": hex(hwnd), "text_hex": txt.hex()})
        return 1

    def _stub_show_window(self, args):
        hwnd, cmd = args
        st = self.hwnd_state[hwnd]
        if cmd == 6:
            st["iconic"] = 1
        elif cmd == 5:
            st["visible"] = 1
        elif cmd == 0:
            st["visible"] = 0
        self.show_calls.append({"hwnd": hex(hwnd), "cmd": cmd})
        return 1

    def _stub_open_icon(self, args):
        hwnd = args[0]
        self.hwnd_state[hwnd]["iconic"] = 0
        self.hwnd_state[hwnd]["visible"] = 1
        return 1

    def _stub_is_iconic(self, args):
        return self.hwnd_state[args[0]]["iconic"]

    def win_info(self, no, kw, var_slot, vtype=1):
        if vtype == 1:
            self.decl_var(var_slot, 1, dims=(), init=[-999])
        elif vtype == 2:
            self.decl_var(var_slot, 2, dims=(), init=[-999.0])
        else:
            self.decl_var(var_slot, 3, dims=(), init=[b"SENTINEL"])
        r = self.run_handler(
            WINDOWINFO,
            0x59,
            [(0, self.pkt_int(no)), (1, self.pkt_var(var_slot)), (kw, self.pkt_int(1))],
        )
        return r, self.read_var(var_slot)["values"][0], self.errors[:]


def case_window_caption_and_ae():
    kw_win = {1: 1, 21: 1, 22: 1, 23: 1, 24: 1}
    h = WindowHarness()

    r0, cap0, e0 = h.win_info(0, 6, 1200, vtype=3)
    assert r0 == 0 and not e0 and cap0 == "euphoria ＨＤリマスター".encode("cp932"), (
        r0,
        cap0,
        e0,
    )

    r_int, cap_int, e_int = h.win_info(0, 6, 1201, vtype=1)
    assert r_int == 0 and not e_int and cap_int == -999, (r_int, cap_int, e_int)

    r1 = h.run_handler(
        WINDOW,
        0x57,
        [(0, h.pkt_int(0)), (1, h.pkt_str("別タイトル"), 0, 1)],
        kw_types=kw_win,
    )
    assert r1 == 0 and not h.errors
    _, cap1, _ = h.win_info(0, 6, 1200, vtype=3)
    assert cap1 == "別タイトル".encode("cp932"), cap1

    r2 = h.run_handler(
        WINDOW,
        0x57,
        [(0, h.pkt_int(0)), (1, h.pkt_str(b""), 0, 1)],
        kw_types=kw_win,
    )
    assert r2 == 0 and not h.errors
    _, cap2, _ = h.win_info(0, 6, 1200, vtype=3)
    assert cap2 == b" ", cap2

    r3 = h.run_handler(
        WINDOW, 0x57, [(0, h.pkt_int(0)), (2, h.pkt_int(0))], kw_types=kw_win
    )
    assert r3 == 0
    _, got_a, _ = h.win_info(0, 3, 1202, vtype=1)
    _, got_e, _ = h.win_info(0, 4, 1202, vtype=1)
    assert got_a == 0 and got_e == 1, (got_a, got_e)

    r4 = h.run_handler(
        WINDOW,
        0x57,
        [(0, h.pkt_int(0)), (2, h.pkt_int(180)), (3, h.pkt_int(0))],
        kw_types=kw_win,
    )
    assert r4 == 0
    _, got_a2, _ = h.win_info(0, 3, 1202, vtype=1)
    _, got_e2, _ = h.win_info(0, 4, 1202, vtype=1)
    assert got_a2 == 180 and got_e2 == 0, (got_a2, got_e2)

    h.flash_calls.clear()
    r5 = h.run_handler(
        WINDOW,
        0x57,
        [(0, h.pkt_int(0)), (19, h.pkt_int(5)), (20, h.pkt_int(250))],
        kw_types=kw_win,
    )
    assert r5 == 0 and not h.errors and len(h.flash_calls) == 1
    assert h.flash_calls[0]["uCount"] == 5 and h.flash_calls[0]["dwTimeout"] == 250

    return {
        "init_caption_hex": cap0.hex(),
        "caption_to_int_noop": cap_int == -999,
        "updated_caption_hex": cap1.hex(),
        "empty_caption_fallback": cap2.decode("ascii"),
        "a0_keeps_e1": {"A": got_a, "E": got_e},
        "a180_e0": {"A": got_a2, "E": got_e2},
        "flash_call": h.flash_calls[0],
    }


def case_window_sizing_and_constraints():
    kw_win = {1: 1, 21: 1, 22: 1, 23: 1, 24: 1}
    h = WindowHarness()

    r_sx = h.run_handler(
        WINDOW, 0x57, [(0, h.pkt_int(0)), (7, h.pkt_int(1280))], kw_types=kw_win
    )
    assert r_sx == 0 and not h.errors
    _, sx1, _ = h.win_info(0, 10, 1210)
    _, sy1, _ = h.win_info(0, 11, 1210)
    assert sx1 == 1280 and sy1 == 768, (sx1, sy1)

    r_sy = h.run_handler(
        WINDOW, 0x57, [(0, h.pkt_int(0)), (8, h.pkt_int(720))], kw_types=kw_win
    )
    assert r_sy == 0 and not h.errors
    _, sx2, _ = h.win_info(0, 10, 1210)
    _, sy2, _ = h.win_info(0, 11, 1210)
    assert sx2 == 1280 and sy2 == 720, (sx2, sy2)

    r_wsx = h.run_handler(
        WINDOW, 0x57, [(0, h.pkt_int(0)), (9, h.pkt_int(640))], kw_types=kw_win
    )
    assert r_wsx == 0 and not h.errors
    _, wsx1, _ = h.win_info(0, 12, 1210)
    _, wsy1, _ = h.win_info(0, 13, 1210)
    assert wsx1 == 640 and wsy1 == 360, (wsx1, wsy1)

    r_wsy = h.run_handler(
        WINDOW, 0x57, [(0, h.pkt_int(0)), (10, h.pkt_int(540))], kw_types=kw_win
    )
    assert r_wsy == 0 and not h.errors
    _, wsx2, _ = h.win_info(0, 12, 1210)
    _, wsy2, _ = h.win_info(0, 13, 1210)
    assert wsx2 == 960 and wsy2 == 540, (wsx2, wsy2)

    r_z3 = h.run_handler(
        WINDOW, 0x57, [(0, h.pkt_int(0)), (6, h.pkt_int(3))], kw_types=kw_win
    )
    err_z3 = h.errors[:]
    assert r_z3 == 0xFFFFFFFF and err_z3 == [("0x45cb10", 0x18BBE)], (hex(r_z3), err_z3)

    r_cm3 = h.run_handler(
        WINDOW, 0x57, [(0, h.pkt_int(0)), (18, h.pkt_int(3))], kw_types=kw_win
    )
    err_cm3 = h.errors[:]
    assert r_cm3 == 0xFFFFFFFF and err_cm3 == [("0x45cb10", 0x18BBE)], (
        hex(r_cm3),
        err_cm3,
    )

    r_cm2 = h.run_handler(
        WINDOW, 0x57, [(0, h.pkt_int(0)), (18, h.pkt_int(2))], kw_types=kw_win
    )
    assert r_cm2 == 0 and not h.errors and h.u.mem_read(h.wins[0] + 0x1A, 1)[0] == 2

    return {
        "after_sx_1280": [sx1, sy1],
        "after_sy_720": [sx2, sy2],
        "wsx_640_client_rect": [wsx1, wsy1],
        "wsy_540_client_rect": [wsx2, wsy2],
        "win0_z3_err": [hex(r_z3), hex(err_z3[0][1])],
        "win0_closemode3_err": [hex(r_cm3), hex(err_cm3[0][1])],
        "win0_closemode2_stored": h.u.mem_read(h.wins[0] + 0x1A, 1)[0],
    }


def case_secondary_window_and_missing_queries():
    kw_win = {1: 1, 21: 1, 22: 1, 23: 1, 24: 1}
    h = WindowHarness()

    r_ex, v_ex, e_ex = h.win_info(3, 2, 1220, vtype=1)
    r_sx, v_sx, e_sx = h.win_info(3, 10, 1221, vtype=1)
    r_fl, v_fl, e_fl = h.win_info(3, 10, 1222, vtype=2)
    r_st, v_st, e_st = h.win_info(3, 6, 1223, vtype=3)
    assert r_ex == 0 and not e_ex and v_ex == 0
    assert r_sx == 0 and not e_sx and v_sx == 0
    assert r_fl == 0 and not e_fl and v_fl == 0.0
    assert r_st == 0 and not e_st and v_st == b""

    r_nocap = h.run_handler(
        WINDOW,
        0x57,
        [(0, h.pkt_int(1)), (7, h.pkt_int(200)), (8, h.pkt_int(150))],
        kw_types=kw_win,
    )
    err_nocap = h.errors[:]
    assert r_nocap == 0xFFFFFFFF and err_nocap == [("0x45cb10", 0x18BC8)], (
        hex(r_nocap),
        err_nocap,
    )

    r_w1 = h.run_handler(
        WINDOW,
        0x57,
        [(0, h.pkt_int(1)), (1, h.pkt_str("Sub1"), 0, 1)],
        kw_types=kw_win,
    )
    assert r_w1 == 0 and not h.errors, (hex(r_w1), h.errors)
    _, w1_ex, _ = h.win_info(1, 2, 1224, vtype=1)
    _, w1_sx, _ = h.win_info(1, 10, 1224, vtype=1)
    _, w1_sy, _ = h.win_info(1, 11, 1224, vtype=1)
    _, w1_a, _ = h.win_info(1, 3, 1224, vtype=1)
    _, w1_e, _ = h.win_info(1, 4, 1224, vtype=1)
    _, w1_cap, _ = h.win_info(1, 6, 1225, vtype=3)
    w1_cm, w1_max, w1_min = h.u.mem_read(h.wins[1] + 0x1A, 3)
    assert (w1_ex, w1_sx, w1_sy, w1_a, w1_e, w1_cap) == (1, 128, 128, 256, 1, b"Sub1")
    assert (w1_cm, w1_max, w1_min) == (1, 0, 1), (w1_cm, w1_max, w1_min)

    r_w2 = h.run_handler(
        WINDOW,
        0x57,
        [
            (0, h.pkt_int(2)),
            (1, h.pkt_str("Sprite Map View"), 0, 1),
            (4, h.pkt_int(50)),
            (5, h.pkt_int(60)),
            (7, h.pkt_int(320)),
            (8, h.pkt_int(240)),
            (18, h.pkt_int(3)),
        ],
        kw_types=kw_win,
    )
    assert r_w2 == 0 and not h.errors, (hex(r_w2), h.errors)
    _, w2_x, _ = h.win_info(2, 7, 1226)
    _, w2_y, _ = h.win_info(2, 8, 1226)
    _, w2_sx, _ = h.win_info(2, 10, 1226)
    _, w2_sy, _ = h.win_info(2, 11, 1226)
    _, w2_cap, _ = h.win_info(2, 6, 1227, vtype=3)
    w2_cm = h.u.mem_read(h.wins[2] + 0x1A, 1)[0]
    assert (w2_x, w2_y, w2_sx, w2_sy, w2_cap, w2_cm) == (
        50,
        60,
        320,
        240,
        b"Sprite Map View",
        3,
    )

    return {
        "missing_win3": {
            "EXIST": v_ex,
            "SX_int": v_sx,
            "SX_flt": v_fl,
            "CAPTION_str": v_st.decode("ascii"),
        },
        "new_win1_no_caption_err": [hex(r_nocap), hex(err_nocap[0][1])],
        "new_win1_defaults": {
            "EXIST": w1_ex,
            "SX": w1_sx,
            "SY": w1_sy,
            "A": w1_a,
            "E": w1_e,
            "CAPTION": w1_cap.decode("ascii"),
            "CLOSEMODE": w1_cm,
            "MAXMODE": w1_max,
            "MINMODE": w1_min,
        },
        "new_win2_explicit": {
            "X": w2_x,
            "Y": w2_y,
            "SX": w2_sx,
            "SY": w2_sy,
            "CAPTION": w2_cap.decode("ascii"),
            "CLOSEMODE": w2_cm,
        },
    }


def case_window_chrome_modes():
    """`WINDOW[NO MINIMIZE=1]` shows the window minimized and then hides it (`ShowWindow` 6 and
    0); `MINIMIZE=0` and `MAXIMIZE=0/1` make no call; `MAXMODE=n` / `MINMODE=n` store the window
    record's `+0x1b` / `+0x1c` bytes."""
    kw_win = {k: 0 for k in range(26)}
    out = {}
    for label, kw, val in (
        ("minimize", 14, 1),
        ("minimize_off", 14, 0),
        ("maximize", 15, 1),
        ("maximize_off", 15, 0),
    ):
        h = WindowHarness()
        r = h.run_handler(
            WINDOW, 0x57, [(0, h.pkt_int(0)), (kw, h.pkt_int(val))], kw_types=kw_win
        )
        assert r == 0 and not h.errors, (label, hex(r), h.errors)
        out[label] = {"ret": r, "show_calls": h.show_calls[:]}
    assert [c["cmd"] for c in out["minimize"]["show_calls"]] == [6, 0], out
    assert all(not out[k]["show_calls"] for k in ("minimize_off", "maximize", "maximize_off"))
    h = WindowHarness()
    r = h.run_handler(
        WINDOW,
        0x57,
        [(0, h.pkt_int(0)), (16, h.pkt_int(3)), (17, h.pkt_int(2))],
        kw_types=kw_win,
    )
    assert r == 0 and not h.errors
    cm, maxmode, minmode = h.u.mem_read(h.wins[0] + 0x1A, 3)
    assert (cm, maxmode, minmode) == (1, 3, 2), (cm, maxmode, minmode)
    out["modes"] = {"ret": r, "closemode": cm, "maxmode": maxmode, "minmode": minmode}
    return out


def case_window_cgid_layer_name():
    kw_win = {k: 0 for k in range(26)}
    for k in (1, 21, 22, 23, 24):
        kw_win[k] = 1
    h = WindowHarness()
    h.add_node("W0", None, 1024, 768, is_group=True)
    h.add_node("foo", "W0", 10, 10)
    h.add_node("bar", "W0", 20, 20)
    r1 = h.run_handler(
        WINDOW,
        0x57,
        [(0, h.pkt_int(0)), (21, h.pkt_str("foo"))],
        kw_types=kw_win,
    )
    assert r1 == 0 and not h.errors, (hex(r1), h.errors)
    r2 = h.run_handler(
        WINDOW,
        0x57,
        [
            (0, h.pkt_int(0)),
            (1, h.pkt_str("cap")),
            (2, h.pkt_int(200)),
            (3, h.pkt_int(1)),
            (4, h.pkt_int(10)),
            (5, h.pkt_int(20)),
            (6, h.pkt_int(5)),
            (7, h.pkt_int(300)),
            (8, h.pkt_int(200)),
            (18, h.pkt_int(2)),
            (21, h.pkt_str("bar")),
        ],
        kw_types=kw_win,
    )
    assert r2 == 0 and not h.errors, (hex(r2), h.errors)
    _, caption, _ = h.win_info(0, 6, 1230, vtype=3)
    _, a, _ = h.win_info(0, 3, 1231)
    _, e, _ = h.win_info(0, 4, 1231)
    _, x, _ = h.win_info(0, 7, 1231)
    _, y, _ = h.win_info(0, 8, 1231)
    _, sx, _ = h.win_info(0, 10, 1231)
    _, sy, _ = h.win_info(0, 11, 1231)
    cl = h.u.mem_read(h.wins[0] + 0x1A, 1)[0]
    assert caption == b"cap" and (a, e) == (200, 1) and (x, y) == (10, 20)
    assert (sx, sy, cl) == (300, 200, 2), (sx, sy, cl)
    return {
        "cgid_only": {"ret": r1, "errors": []},
        "combined": {
            "ret": r2,
            "errors": [],
            "caption": caption.decode("ascii"),
            "A": a,
            "E": e,
            "X": x,
            "Y": y,
            "SX": sx,
            "SY": sy,
            "CLOSEMODE": cl,
        },
        "layer_set_ids": ["foo", "bar"],
    }


def main():
    out = {
        "window_caption_ae_flash": case_window_caption_and_ae(),
        "window_cgid_layer_name": case_window_cgid_layer_name(),
        "window_sizing_and_constraints": case_window_sizing_and_constraints(),
        "secondary_window_and_missing_queries": case_secondary_window_and_missing_queries(),
        "window_chrome_modes": case_window_chrome_modes(),
    }
    dst = EVIDENCE_ROOT / f"p0_window_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    if GAME:
        write_diff(
            "p0_window_vectors", out, {"window": WINDOW, "windowinfo": WINDOWINFO}
        )
    print(f"p0 window & windowinfo vectors: 5/5 suites passed -> {dst}")


if __name__ == "__main__":
    main()
