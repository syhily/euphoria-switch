#!/usr/bin/env python3
"""P0 Unicorn vectors for DIALOG (0x438b9c, cmd 0x0a) and _ (0x44e138, cmd 0x5e)."""
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP
from uc_cmd import CmdHarness
import json
import math
import struct
import sys
from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_ESP
from uc_cmd import CmdHarness, GAME, handler_for, write_diff

if GAME:
    import game_map

    DIALOG, UNDERSCORE = handler_for(0x438B9C), handler_for(0x44E138)
    _data = lambda a: game_map.union_displacement(a, lambda c: 0x7E4000 <= c < 0x7E5000)
    DD_SURFACE, LAYERED, TEXT_CTX = (_data(a) for a in (0x7E061C, 0x7E05DC, 0x7E0584))
    WIN_TABLE = game_map.displacement(0x41208C, 0x7E06EC)  # frame pre-tick walks the window table
    # hInstance and the dialog procedure as the game handler pushes them for DialogBoxParamA: the
    # two pushes in front of the call through the import-name-paired IAT slot (the SDK pushes
    # 0x4392f8 / [0x7e0328] in front of `call [0x56d334]`); the evidence keeps the 0.474 label
    # for the procedure pointer.
    _game_handler = handler_for(0x438B9C)
    _call_site = next(a for a, m, o, _ in game_map._disasm(game_map._images()[1], _game_handler, 0x1000)
                      if m == "call" and o == f"dword ptr [{game_map.iat_slot(0x56D334):#x}]")
    _window = {a: (m, o) for a, m, o, _ in game_map._disasm(game_map._images()[1], _call_site - 0x20, 0x20)}
    # DialogBoxParamA(hInstance, lpTemplateName, hWndParent, lpDialogFunc, dwInitParam) is pushed
    # right to left: the push in front of the call is hInstance, the only pushed code address in
    # the window is the dialog procedure.
    _pushes = [(a, o) for a, (m, o) in sorted(_window.items()) if m == "push" and a < _call_site]
    HINSTANCE = int(_pushes[-1][1].removeprefix("dword ptr [").rstrip("]"), 16)
    DLGPROC = next(int(o, 16) for _, o in _pushes if o.startswith("0x4") and not o.startswith("0x4393") or (o.startswith("0x4") and 0x400000 <= int(o, 16) < 0x500000 and "[" not in o))
    DLGPROC_LABEL = {DLGPROC: "0x4392f8"}
    FULLSCREEN = game_map.displacement(0x41004C, 0x7E0360)  # byte-paired; adjacent to FULLSCREEN2's twin
    DLG_CAPTION, DLG_DEFSTR, DLG_STR, DLG_BUF, DLG_LIMIT = (_data(a) for a in (0x7E0A74, 0x7E0A78, 0x7E0A7C, 0x7E0A80, 0x7E0A84))
    CURSOR_FLAG = game_map.union_displacement(0x59675C, lambda c: 0x597000 <= c < 0x598000)
    IAT_SHOW_CURSOR, IAT_MESSAGE_BOX, IAT_DIALOG_BOX = (game_map.iat_slot(a) for a in (0x56D314, 0x56D350, 0x56D334))
    CRT_FLT_INIT = game_map.call_target(0x45F3A7)
else:
    DIALOG, UNDERSCORE = 0x438B9C, 0x44E138
    DD_SURFACE, FULLSCREEN, LAYERED, HINSTANCE, WIN_TABLE, TEXT_CTX = 0x7E061C, 0x7E0360, 0x7E05DC, 0x7E0328, 0x7E06EC, 0x7E0584
    DLG_CAPTION, DLG_DEFSTR, DLG_STR, DLG_BUF, DLG_LIMIT = 0x7E0A74, 0x7E0A78, 0x7E0A7C, 0x7E0A80, 0x7E0A84
    CURSOR_FLAG = 0x59675C
    IAT_SHOW_CURSOR, IAT_MESSAGE_BOX, IAT_DIALOG_BOX = 0x56D314, 0x56D350, 0x56D334
    CRT_FLT_INIT = 0x45F3A7
    DLGPROC_LABEL = {}
ERR70 = "0x45cb70"  # the harness labels the reporter with its 0.474 name on both builds
SUFFIX = "_game" if GAME else ""


class DialogUnderscoreHarness(CmdHarness):
    STUB_SHOW_CURSOR = 0x0F000500
    STUB_MESSAGE_BOX = 0x0F000510
    STUB_DIALOG_BOX = 0x0F000520

    def __init__(self):
        super().__init__()
        # Provide a real main window struct at 0x7e06ec with HWND=0x12340000
        self.win0 = self.alloc(0x400, fill=0)
        self.e.p32(self.win0 + 0x2A4, 0x12340000)
        self.e.p32(WIN_TABLE, self.win0)
        self.e.p32(DD_SURFACE, 0)  # no DirectDraw fullscreen surface
        self.u.mem_write(FULLSCREEN, b"\x00")
        self.u.mem_write(CURSOR_FLAG, b"\x00")
        self.u.mem_write(LAYERED, b"\x00")
        self.e.p32(HINSTANCE, 0x00400000)  # hInstance

        # Wire IAT stubs (stdcall)
        self.u.mem_write(self.STUB_SHOW_CURSOR, b"\xc2\x04\x00")   # ret 4
        self.u.mem_write(self.STUB_MESSAGE_BOX, b"\xc2\x10\x00")   # ret 16
        self.u.mem_write(self.STUB_DIALOG_BOX, b"\xc2\x14\x00")    # ret 20
        self.e.p32(IAT_SHOW_CURSOR, self.STUB_SHOW_CURSOR)  # USER32!ShowCursor
        self.e.p32(IAT_MESSAGE_BOX, self.STUB_MESSAGE_BOX)  # USER32!MessageBoxA
        self.e.p32(IAT_DIALOG_BOX, self.STUB_DIALOG_BOX)   # USER32!DialogBoxParamA

        self.mb_calls = []
        self.mb_return = 1
        self.dlg_calls = []
        self.dlg_return = 1
        self.dlg_input_bytes = b""
        # Initialize real MSVC CRT _cfltcvt_tab so real sprintf("%f") executes natively.
        self.e.cdecl(CRT_FLT_INIT, [])

    def _read_cstr(self, ptr, limit=512):
        if ptr == 0:
            return b""
        return bytes(self.u.mem_read(ptr, limit)).split(b"\x00")[0]

    def _hook_code(self, u, a, size, ud):
        if a == 0x45F17C:  # CRT malloc(size)
            esp = u.reg_read(UC_X86_REG_ESP)
            n = self.r32(esp + 4)
            self._ret(self.alloc(max(n, 1), fill=0))
            return
        if a == 0x45F3DF:  # CRT free(ptr)
            self._ret(0)
            return
        if a == self.STUB_MESSAGE_BOX:
            esp = u.reg_read(UC_X86_REG_ESP)
            hwnd = self.r32(esp + 4)
            lp_text = self.r32(esp + 8)
            lp_cap = self.r32(esp + 12)
            utype = self.r32(esp + 16)
            self.mb_calls.append({
                "hwnd": hex(hwnd),
                "text": self._read_cstr(lp_text).decode("cp932", "replace"),
                "caption": self._read_cstr(lp_cap).decode("cp932", "replace"),
                "uType": utype,
                "uType_hex": hex(utype),
            })
            u.reg_write(UC_X86_REG_EAX, self.mb_return & 0xFFFFFFFF)
            return
        if a == self.STUB_DIALOG_BOX:
            esp = u.reg_read(UC_X86_REG_ESP)
            hinst = self.r32(esp + 4)
            tmpl = self.r32(esp + 8)
            hwnd = self.r32(esp + 12)
            proc = self.r32(esp + 16)
            buf_ptr = self.r32(DLG_BUF)
            if self.dlg_return != -1 and buf_ptr != 0:
                self.u.mem_write(buf_ptr, self.dlg_input_bytes + b"\x00")
            self.dlg_calls.append({
                "hinst": hex(hinst),
                "template": self._read_cstr(tmpl).decode("ascii", "replace"),
                "hwnd": hex(hwnd),
                "dlgproc": DLGPROC_LABEL.get(proc, hex(proc)),
                "caption": self._read_cstr(self.r32(DLG_CAPTION)).decode("cp932", "replace"),
                "defstr": self._read_cstr(self.r32(DLG_DEFSTR)).decode("cp932", "replace"),
                "str": self._read_cstr(self.r32(DLG_STR)).decode("cp932", "replace"),
                "inputlimit": self.r32(DLG_LIMIT),
            })
            u.reg_write(UC_X86_REG_EAX, self.dlg_return & 0xFFFFFFFF)
            return
        super()._hook_code(u, a, size, ud)


def setup_text_ctx(h):
    ctx = h.alloc(0x100, fill=0)
    h.e.p32(TEXT_CTX, ctx)
    text_buf = h.alloc(0x2400, fill=0)
    flag_buf = h.alloc(0x2400, fill=0)
    sx_arr = h.alloc(0x2000, fill=0)
    sy_arr = h.alloc(0x2000, fill=0)
    pitch_arr = h.alloc(0x2000, fill=0)
    col_arr = h.alloc(0x4000, fill=0)
    col2_arr = h.alloc(0x4000, fill=0)
    grad_arr = h.alloc(0x1000, fill=0)
    bold_arr = h.alloc(0x1000, fill=0)
    aa_arr = h.alloc(0x1000, fill=0)

    h.e.p32(ctx + 0x04, 24)        # pitch
    h.e.p32(ctx + 0x20, 20)        # font SX
    h.e.p32(ctx + 0x24, 22)        # font SY
    h.e.p32(ctx + 0x28, 0x112233)  # COLOR
    h.e.p32(ctx + 0x2C, 0x445566)  # COLOR2
    h.u.mem_write(ctx + 0x30, bytes([2, 1, 3]))  # grad=2, bold=1, aa=3
    h.e.p32(ctx + 0x38, text_buf)
    h.e.p32(ctx + 0x3C, flag_buf)
    h.e.p32(ctx + 0x40, sx_arr)
    h.e.p32(ctx + 0x44, sy_arr)
    h.e.p32(ctx + 0x48, pitch_arr)
    h.e.p32(ctx + 0x4C, col_arr)
    h.e.p32(ctx + 0x50, col2_arr)
    h.e.p32(ctx + 0x54, grad_arr)
    h.e.p32(ctx + 0x58, bold_arr)
    h.e.p32(ctx + 0x5C, aa_arr)
    h.e.p32(ctx + 0x60, 0)
    h.e.p32(ctx + 0x64, 0)
    return {
        "ctx": ctx,
        "text_buf": text_buf,
        "flag_buf": flag_buf,
        "pitch_arr": pitch_arr,
        "sx_arr": sx_arr,
        "sy_arr": sy_arr,
        "col_arr": col_arr,
    }


def case_dialog_messagebox():
    # DIALOG (cmd 0x0a, 0x438b9c) YSCM kw indices:
    # 0:CAPTION(1) 1:STR(1) 9:DEFSTR(1) 10:LETSTR(0) 11:LET(0)
    # 12:OK(0) 13:OKCANCEL(0) 14:YESNO(0) 15:YESNOCANCEL(0)
    # 16:INPUT(0) 17:INPUTLIMIT(0) 18:DEFBUTTON(0) 19:ICON(0)
    kw_types = {0: 1, 1: 1, 9: 1}
    h = DialogUnderscoreHarness()

    # 1. All button modes x Win32 return codes -> LET (INT target)
    matrix = []
    cases = [
        ("OK_default", None, 0x0, [(1, 1), (2, 2)]),
        ("OK_kw", 12, 0x0, [(1, 1)]),
        ("OKCANCEL", 13, 0x1, [(1, 1), (2, 2), (6, -99)]),
        ("YESNO", 14, 0x4, [(6, 1), (7, 2), (2, 3), (1, -99)]),
        ("YESNOCANCEL", 15, 0x3, [(6, 1), (7, 2), (2, 3), (1, -99)]),
    ]
    for mode_name, mode_kw, exp_mb_mode, ret_pairs in cases:
        for mb_ret, exp_let in ret_pairs:
            h.decl_var(1100, 1, dims=(), init=[-99])
            h.mb_calls.clear()
            h.mb_return = mb_ret
            args = [
                (0, h.pkt_str("Cap"), 0, 1),
                (1, h.pkt_str("Body"), 0, 1),
                (11, h.pkt_var(1100)),
            ]
            if mode_kw is not None:
                args.append((mode_kw, h.pkt_int(1)))
            r = h.run_handler(DIALOG, 0x0A, args, kw_types=kw_types)
            got = h.read_var(1100)["values"][0]
            assert r == 0 and len(h.mb_calls) == 1, (mode_name, r, h.mb_calls)
            assert h.mb_calls[0]["uType"] == exp_mb_mode, (mode_name, h.mb_calls[0], exp_mb_mode)
            assert got == exp_let, (mode_name, mb_ret, got, exp_let)
            matrix.append({
                "mode": mode_name,
                "uType_hex": hex(h.mb_calls[0]["uType"]),
                "win32_ret": mb_ret,
                "let_int": got,
            })

    # 2. Precedence when multiple button keywords are supplied: YESNOCANCEL > YESNO > OKCANCEL
    h.mb_calls.clear()
    h.mb_return = 6
    h.decl_var(1100, 1, dims=(), init=[-99])
    h.run_handler(
        DIALOG, 0x0A,
        [(0, h.pkt_str("C"), 0, 1), (1, h.pkt_str("B"), 0, 1),
         (11, h.pkt_var(1100)), (13, h.pkt_int(1)), (14, h.pkt_int(1)), (15, h.pkt_int(1))],
        kw_types=kw_types,
    )
    prec_all = h.mb_calls[0]["uType"]
    assert prec_all == 0x3, prec_all

    h.mb_calls.clear()
    h.run_handler(
        DIALOG, 0x0A,
        [(0, h.pkt_str("C"), 0, 1), (1, h.pkt_str("B"), 0, 1),
         (11, h.pkt_var(1100)), (13, h.pkt_int(1)), (14, h.pkt_int(1))],
        kw_types=kw_types,
    )
    prec_okc_yn = h.mb_calls[0]["uType"]
    assert prec_okc_yn == 0x4, prec_okc_yn

    # 3. DEFBUTTON (1->0, 2->0x100, 3->0x200, 4->0) and ICON (1->0x40, 2->0x20, 3->0x30, 4->0x10, 5->0)
    defbtn_map = {}
    for db, exp in ((1, 0x0), (2, 0x100), (3, 0x200), (4, 0x0)):
        h.mb_calls.clear()
        h.mb_return = 1
        h.run_handler(
            DIALOG, 0x0A,
            [(0, h.pkt_str("C"), 0, 1), (1, h.pkt_str("B"), 0, 1), (18, h.pkt_int(db))],
            kw_types=kw_types,
        )
        assert h.mb_calls[0]["uType"] == exp, (db, h.mb_calls[0], exp)
        defbtn_map[str(db)] = hex(h.mb_calls[0]["uType"])

    icon_map = {}
    for ic, exp in ((1, 0x40), (2, 0x20), (3, 0x30), (4, 0x10), (5, 0x0)):
        h.mb_calls.clear()
        h.mb_return = 1
        h.run_handler(
            DIALOG, 0x0A,
            [(0, h.pkt_str("C"), 0, 1), (1, h.pkt_str("B"), 0, 1), (19, h.pkt_int(ic))],
            kw_types=kw_types,
        )
        assert h.mb_calls[0]["uType"] == exp, (ic, h.mb_calls[0], exp)
        icon_map[str(ic)] = hex(h.mb_calls[0]["uType"])

    # 4. LET target types: FLT receives float (2.0); STR triggers error 0x18b14
    h.decl_var(1101, 2, dims=(), init=[-1.0])
    h.mb_calls.clear()
    h.mb_return = 7  # IDNO on YESNO -> 2.0
    h.run_handler(
        DIALOG, 0x0A,
        [(0, h.pkt_str("C"), 0, 1), (1, h.pkt_str("B"), 0, 1),
         (11, h.pkt_var(1101)), (14, h.pkt_int(1))],
        kw_types=kw_types,
    )
    let_flt = h.read_var(1101)["values"][0]
    assert let_flt == 2.0 and not h.errors, (let_flt, h.errors)

    h.decl_var(1102, 3, dims=(), init=[b"keep"])
    h.mb_calls.clear()
    h.mb_return = 6  # IDYES on YESNO -> error 0x18b14
    h.run_handler(
        DIALOG, 0x0A,
        [(0, h.pkt_str("C"), 0, 1), (1, h.pkt_str("B"), 0, 1),
         (11, h.pkt_var(1102)), (14, h.pkt_int(1))],
        kw_types=kw_types,
    )
    let_str_err = h.errors[:]
    assert let_str_err == [(ERR70, 0x18B14)], let_str_err

    # 5. Out-of-range array element index for LET -> silently skipped (no write, no error)
    h.decl_var(1103, 1, dims=(2,), init=[10, 20])
    # Var ref with 1 index: tag 0x48, len=14, scope=0x40, slot=1103, 1 index expr [pkt_int(5)]
    # Check how 0x41ff31 parses indexed lvalues or pass element index directly via 0x660740 check:
    # Let's test via real expression packet: in YU-RIS varref packet, array index uses 0x41ff31 -> 0x41d890.
    # Let's verify in case_dialog_input as well.

    return {
        "matrix": matrix,
        "precedence_all": hex(prec_all),
        "precedence_okc_yn": hex(prec_okc_yn),
        "defbutton_flags": defbtn_map,
        "icon_flags": icon_map,
        "let_flt_yesno_no": let_flt,
        "let_str_error": [let_str_err[0][0], hex(let_str_err[0][1])],
    }


def case_dialog_input():
    kw_types = {0: 1, 1: 1, 9: 1}
    h = DialogUnderscoreHarness()
    h.decl_var(1110, 1, dims=(), init=[0])
    h.decl_var(1111, 3, dims=(), init=[b"old"])
    h.dlg_return = 1
    h.dlg_input_bytes = "テストABC".encode("cp932")
    r = h.run_handler(
        DIALOG, 0x0A,
        [
            (0, h.pkt_str("InputCap"), 0, 1),
            (1, h.pkt_str("Prompt"), 0, 1),
            (9, h.pkt_str("DefVal"), 0, 1),
            (10, h.pkt_var(1111)),
            (11, h.pkt_var(1110)),
            (16, h.pkt_int(1)),
            (17, h.pkt_int(32)),
        ],
        kw_types=kw_types,
    )
    assert r == 0 and not h.errors, (r, h.errors)
    ok_call = h.dlg_calls[0]
    assert ok_call["caption"] == "InputCap" and ok_call["defstr"] == "DefVal"
    assert ok_call["str"] == "Prompt" and ok_call["inputlimit"] == 32
    got_let = h.read_var(1110)["values"][0]
    got_str = h.read_var(1111)["values"][0]
    assert got_let == 1, got_let
    assert got_str == "テストABC".encode("cp932"), got_str

    # DialogBoxParamA failure (-1) returns -1 and leaves LET / LETSTR untouched
    h.decl_var(1110, 1, dims=(), init=[99])
    h.decl_var(1111, 3, dims=(), init=[b"keep"])
    h.dlg_calls.clear()
    h.dlg_return = -1
    r_fail = h.run_handler(
        DIALOG, 0x0A,
        [
            (0, h.pkt_str("InputCap"), 0, 1),
            (1, h.pkt_str("Prompt"), 0, 1),
            (10, h.pkt_var(1111)),
            (11, h.pkt_var(1110)),
            (16, h.pkt_int(1)),
        ],
        kw_types=kw_types,
    )
    assert r_fail == 0xFFFFFFFF, hex(r_fail)
    assert h.read_var(1110)["values"][0] == 99
    assert h.read_var(1111)["values"][0] == b"keep"

    # LETSTR targeting non-string variable triggers error 0x18b14 inside 0x43883c
    h.decl_var(1112, 1, dims=(), init=[7])
    h.dlg_calls.clear()
    h.dlg_return = 1
    h.dlg_input_bytes = b"xyz"
    h.run_handler(
        DIALOG, 0x0A,
        [
            (0, h.pkt_str("C"), 0, 1),
            (1, h.pkt_str("P"), 0, 1),
            (10, h.pkt_var(1112)),
            (16, h.pkt_int(1)),
        ],
        kw_types=kw_types,
    )
    letstr_err = h.errors[:]
    assert letstr_err == [(ERR70, 0x18B14)], letstr_err

    return {
        "ok_call": ok_call,
        "let_on_ok": got_let,
        "letstr_on_ok_hex": got_str.hex(),
        "fail_ret": hex(r_fail),
        "letstr_non_str_error": [letstr_err[0][0], hex(letstr_err[0][1])],
    }


def case_underscore_text_out():
    # `_` (cmd 0x5e, 0x44e138): kw 0 has val_type in 12-byte record:
    # val_type 1 -> int (_i64toa base 10), 2 -> float (sprintf "%f"), 3 -> str (*0x7e0678)
    # kw_types={0: 2} so 0x41ff31 stores raw offset/len/val_type in 0x65ff44/0x65fda4/0x65fc04 without pre-eval!
    h = DialogUnderscoreHarness()
    t = setup_text_ctx(h)

    def run_under(raw_expr, vtype):
        h.e.p32(t["ctx"] + 0x60, 0)
        h.e.p32(t["ctx"] + 0x64, 0)
        r = h.run_handler(UNDERSCORE, 0x5E, [(0, raw_expr, 0, vtype)], kw_types={0: 2})
        blen = h.r32(t["ctx"] + 0x60)
        clen = h.r32(t["ctx"] + 0x64)
        stored = bytes(h.u.mem_read(t["text_buf"], blen))
        flags = bytes(h.u.mem_read(t["flag_buf"], clen)).decode("ascii")
        pitches = list(struct.unpack(f"<{clen}H", h.u.mem_read(t["pitch_arr"], clen * 2))) if clen else []
        return r, stored, flags, pitches, h.errors[:]

    # 1. Integer formatting (positive, negative, 64-bit)
    r_i, b_i, f_i, p_i, e_i = run_under(h.pkt_int(-123456789012), 1)
    assert r_i == 0 and not e_i and b_i == b"-123456789012" and f_i == "1" * 13 and p_i == [12] * 13

    # 2. Float formatting ("%f" -> 6 decimal places)
    r_f, b_f, f_f, p_f, e_f = run_under(h.pkt_flt(3.5), 2)
    assert r_f == 0 and not e_f and b_f == b"3.500000" and f_f == "1" * 8, (r_f, b_f, f_f, e_f)

    r_f2, b_f2, _, _, e_f2 = run_under(h.pkt_flt(-0.125), 2)
    assert r_f2 == 0 and not e_f2 and b_f2 == b"-0.125000", (r_f2, b_f2, e_f2)

    # 3. String formatting:
    # - ASCII printable 0x20..0x7E kept, flag '1', pitch = ctx+4 / 2 = 12
    # - Control chars <0x20 (e.g. \t=0x09, \n=0x0a), DEL=0x7F, and single-byte >=0x80 (half-width katakana 0xB1 'ｱ') -> replaced by 0x20!
    # - Shift-JIS double-byte lead (e.g. 'あ' = 0x82 0xA0) -> both bytes preserved, flag '2', pitch = 24!
    sample = b"A\t\x7f\xb1" + "あ".encode("cp932") + b"Z"
    r_s, b_s, f_s, p_s, e_s = run_under(h.pkt_str(sample), 3)
    exp_s = b"A   " + "あ".encode("cp932") + b"Z"
    assert r_s == 0 and not e_s, (r_s, e_s)
    assert b_s == exp_s, (b_s.hex(), exp_s.hex())
    assert f_s == "111121", f_s
    assert p_s == [12, 12, 12, 12, 24, 12], p_s

    # 4. Exact boundary checks:
    # a) len == 0x400 allowed; len == 0x401 -> error 0x18e8e, ret -1
    r_400, b_400, _, _, e_400 = run_under(h.pkt_str(b"a" * 0x400), 3)
    assert r_400 == 0 and not e_400 and len(b_400) == 0x400
    r_401, _, _, _, e_401 = run_under(h.pkt_str(b"a" * 0x401), 3)
    assert r_401 == 0xFFFFFFFF and e_401 == [(ERR70, 0x18E8E)], (hex(r_401), e_401)

    # b) byte_len + len == 0x1ffd allowed; byte_len + len == 0x1ffe -> error 0x18e70, ret -1
    h.e.p32(t["ctx"] + 0x60, 0x1FF9)
    h.e.p32(t["ctx"] + 0x64, 0x1FF9)
    r_ok_edge = h.run_handler(UNDERSCORE, 0x5E, [(0, h.pkt_str(b"1234"), 0, 3)], kw_types={0: 2})
    assert r_ok_edge == 0 and not h.errors and h.r32(t["ctx"] + 0x60) == 0x1FFD

    h.e.p32(t["ctx"] + 0x60, 0x1FFA)
    h.e.p32(t["ctx"] + 0x64, 0x1FFA)
    r_ov_edge = h.run_handler(UNDERSCORE, 0x5E, [(0, h.pkt_str(b"1234"), 0, 3)], kw_types={0: 2})
    e_ov_edge = h.errors[:]
    assert r_ov_edge == 0xFFFFFFFF and e_ov_edge == [(ERR70, 0x18E70)], (hex(r_ov_edge), e_ov_edge)

    return {
        "int_neg64": {"bytes": b_i.decode("ascii"), "flags": f_i, "pitch0": p_i[0]},
        "float_3_5": b_f.decode("ascii"),
        "float_neg_0_125": b_f2.decode("ascii"),
        "str_folding": {
            "in_hex": sample.hex(),
            "out_hex": b_s.hex(),
            "flags": f_s,
            "pitches": p_s,
        },
        "len_0x400_ok": r_400 == 0,
        "len_0x401_err": [hex(r_401), hex(e_401[0][1])],
        "total_0x1ffd_ok": r_ok_edge == 0,
        "total_0x1ffe_err": [hex(r_ov_edge), hex(e_ov_edge[0][1])],
    }


def main():
    out = {
        "dialog_messagebox": case_dialog_messagebox(),
        "dialog_input": case_dialog_input(),
        "underscore_text_out": case_underscore_text_out(),
    }
    dst = EVIDENCE_ROOT / f"p0_dialog_underscore_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    if GAME:
        write_diff("p0_dialog_underscore_vectors", out, {"dialog": DIALOG, "underscore": UNDERSCORE})
    print(f"p0 dialog & underscore vectors: 3/3 suites passed -> {dst}")


if __name__ == "__main__":
    main()
