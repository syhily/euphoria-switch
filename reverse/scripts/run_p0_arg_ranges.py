#!/usr/bin/env python3
"""P0 Unicorn vectors for the argument decoder's keyword range validation (0x41ff31) and
float-typed integer keywords (truncation toward zero).

Every keyword of every command carries a range *kind* byte in `ysc.ybn` (the port's `ParamDecl.kind`).
`0x41ff31` evaluates each integer keyword through `*(0x7e0630 + type*4)` and, before the handler runs,
checks the int64 result against the kind through the jump table `0x56d7bc[kind]`:

  kind 1..2   : value >= min[kind] (0 / 1; no upper bound)        -> error 0x18a92  (0x5965a0 / 0x596600)
  kind 3..23  : min[kind] <= value <= max[kind]                    -> error 0x18a88
  kind 24     : value + 1 <= 0x1000000        (FONT COLOR2)        -> error 0x18a9c
  kind 25     : value <= 0xFFFFFF             (FONT COLOR)         -> error 0x18aa6
  kind 26     : value <= main window client width - 1   (MOUSE X)  -> error 0x18a88
  kind 27     : value <= main window client height - 1  (MOUSE Y)  -> error 0x18a88
  kind 28     : 0 <= value <= 3               (WINDOW NO)          -> error 0x18b64 (negative) / 0x18b5a (>= 4)

Runtime ranges after the real startup init: 1: >=0, 2: >=1, 3: 0..1, 4: 0..2, 5: 0..3, 6: 1..3, 7: 0..4,
8: 0..8, 9: 1..8, 10: 0..15, 11: 0..18, 12: 0..256, 13: 1..256, 14: 0..512, 15: 0..1024, 16: 1..1024,
17: 128..1024, 18: 0..2048, 19: 1..2048, 20: 0..8192, 21: 1..8192, 22: 16..8192, 23: 128..8192.

An error makes the decoder report it (0x45cb10) and return -1: the whole command is skipped.
"""
import json
import struct
import sys

from unicorn import UcError
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP

from common import EVIDENCE_ROOT
from uc_cmd import CmdHarness, GAME, handler_for, write_diff
from uc_cg import CG
from run_p0_dialog_underscore import DialogUnderscoreHarness
from run_p0_window import WindowHarness

if GAME:
    import game_map
    import uc_cmd
    from uc_cgact_game import G
    from uc_cgact_game import GamePixels as CgBase

    # The 2014 image struct shifts every field from X on by +8 (the CG dispatcher's struct copy
    # is the witness: 0x42abb3/0x42abbf -> X +0x68, Y +0x70); w/h/alpha/flag/E follow (GamePixels).
    X_OFF, Y_OFF = game_map.instruction_displacement(0x42ABB3, 0x60), game_map.instruction_displacement(0x42ABBF, 0x68)
    PEND_A_OFF = CgBase.PEND_A
    CG_HANDLER, Z_UNLINK = handler_for(0x42041C), game_map.game_function(0x429ECC)
    LAYER_ROOT = game_map.union_displacement(0x7E04A4, lambda c: True)
    PC, ARG_INT, ARG_STR = G["pc"], G["arg_int"], G["arg_str"]
    EVAL_TABLE = uc_cmd.EVAL_TABLE  # the game's own startup evaluator table
    WAIT, DIALOG, SOUND, VARACT, FPS, FONT, LOAD, SAVE, MOUSE, WINDOW = (
        handler_for(a) for a in (0x44E460, 0x438B9C, 0x446474, 0x44C094, 0x43DBA0, 0x43C830, 0x43F52C, 0x444DA8, 0x443374, 0x44E4F0)
    )
    TIMER_A, TIMER_B, FPS_TARGET = (game_map.union_displacement(a, lambda c: True) for a in (0x7E01A8, 0x7E01B0, 0x5966D0))
    TIME_IAT = game_map.iat_slot(0x56D3DC)
else:
    X_OFF, Y_OFF, PEND_A_OFF = 0x60, 0x68, 0x84
    CG_HANDLER, Z_UNLINK, LAYER_ROOT = 0x42041C, 0x429ECC, 0x7E04A4
    PC, ARG_INT, ARG_STR = 0x7E04D8, 0x660280, 0x660B00
    EVAL_TABLE = (
        (0x7E0630, 0x41D890), (0x7E0634, 0x41D890), (0x7E0638, 0x41D8C0), (0x7E063C, 0x41D890),
        (0x7E0640, 0x41D8C0), (0x7E0644, 0x41D914), (0x7E0648, 0x41D914), (0x7E064C, 0x41D940),
        (0x7E0650, 0x41D914), (0x7E0654, 0x41D940), (0x7E0658, 0x41D940), (0x7E065C, 0x41D940),
        (0x7E0660, 0x41D940), (0x7E0664, 0x41D940),
    )
    WAIT, DIALOG, SOUND, VARACT, FPS, FONT, LOAD, SAVE, MOUSE, WINDOW = (0x44E460, 0x438B9C, 0x446474, 0x44C094, 0x43DBA0, 0x43C830, 0x43F52C, 0x444DA8, 0x443374, 0x44E4F0)
    TIMER_A, TIMER_B, FPS_TARGET, TIME_IAT = 0x7E01A8, 0x7E01B0, 0x5966D0, 0x56D3DC
SUFFIX = "_game" if GAME else ""

CG_KINDS = {1: 3, 2: 12, 5: 2, 6: 20, 7: 20, 8: 21, 9: 21, 10: 10, 11: 3, 12: 3, 13: 3, 23: 12, 24: 25, 25: 5, 27: 12, 28: 3, 33: 12, 35: 12, 36: 11, 37: 3}
WAIT_KINDS = {0: 1, 1: 1}
DIALOG_KINDS = {12: 3, 13: 3, 14: 3, 15: 3, 16: 3, 17: 12, 18: 6, 19: 7}
SOUND_KINDS = {5: 1, 9: 1, 10: 12, 11: 14, 12: 14, 13: 14}
VARACT_KINDS = {4: 2, 5: 2, 13: 2, 14: 1, 15: 1}
FPS_KINDS = {0: 13}
FONT_KINDS = {0: 3, 1: 2, 4: 25, 5: 24, 9: 13, 10: 13}
SLOT_KINDS = {1: 16}  # LOAD / SAVE DNO
MOUSE_KINDS = {0: 4, 1: 1, 5: 26, 6: 27}
WINDOW_KINDS = {0: 28}


class CgRangeHarness(CgBase if GAME else CG):
    def __init__(self):
        super().__init__()
        self.errors = []
        if not GAME:
            self.e.p32(0x5B34EC, 0)
            self.e.p32(0x5B34F0, 0)
            self.e.cdecl(0x403254, [])
        # Real startup evaluator table (decomp.c:35687-35697); the CGACT base only installs 0x41d890.
        for slot, fn in EVAL_TABLE:
            self.e.p32(slot, fn)
        self.setup_layer("A", 4, 4, [(1, 2, 3, 4)] * 16)
        self.set_ea("A", e=1, a=256)
        root = self.DATA + 0x2E100
        self.e.p32(root, self.LAYERS["A"])
        self.e.p32(LAYER_ROOT, root)
        if not GAME:
            # Error reporting (0x45cb10 callers) dereferences the command/keyword name tables.
            cmd_names = self.DATA + 0x26000
            kw_names = self.DATA + 0x26400
            dummy_s = self.DATA + 0x26800
            self.u.mem_write(cmd_names, b"\0" * 0x400)
            self.u.mem_write(kw_names, b"\0" * 0x400)
            self.u.mem_write(dummy_s, b"CG\x00")
            for i in range(128):
                self.e.p32(cmd_names + i * 4, dummy_s)
                self.e.p32(kw_names + i * 4, cmd_names)
            self.e.p32(0x7E04E0, cmd_names)
            self.e.p32(0x7E04E4, kw_names)
        self.u.mem_write(self.DATA + 0x200, b"\0" * 0x100)
        for kw, kind in CG_KINDS.items():
            self.u.mem_write(self.DATA + 0x200 + kw, bytes([kind]))
        self.e.p32(self.DATA + 0x600 + (game_map.game_command(1) if GAME else 1) * 4, self.DATA + 0x200)
        self.img = self.r32(self.LAYERS["A"] + 0x34)

    def run_cmd(self, addr, cmd, args):
        # Same record layout as uc_cg.run_cmd, but the keyword *type* table follows the real YSCD
        # definition: only `ID` (kw 0) is a string keyword; explicit 4-tuples carry a type byte.
        recs = bytearray()
        expr = bytearray()
        for a in args:
            kw, v = a[0], a[1]
            op = a[2] if len(a) > 3 else 0
            off = len(expr)
            if len(a) > 3 and a[3] is not None:
                typ = a[3]
                raw = v if isinstance(v, bytes) else b"\x4c\x08\x00" + struct.pack("<q", v)
            elif isinstance(v, bytes):
                typ = 1
                raw = v + b"\0"
            else:
                typ = 0
                raw = b"\x4c\x08\x00" + struct.pack("<q", v)
            expr += raw
            recs += struct.pack("<BBHII", kw, op, typ, len(raw), off)
        self.u.mem_write(self.DATA + 0x100, b"\0" * 0x100)
        self.u.mem_write(self.DATA + 0x100, b"\x01")  # kw 0 = ID is a string keyword
        table_id = game_map.game_command(cmd) if GAME else cmd
        self.e.p32(self.DATA + 0x500 + table_id * 4, self.DATA + 0x100)
        self.e.p32(self.DATA + 0x600 + table_id * 4, self.DATA + 0x200)
        self.u.mem_write(self.DATA + 0x1000, bytes(expr))
        self.u.mem_write(self.DATA + 0x2000, bytes(recs))
        self.e.p32(self.CTX + 0x8018, self.DATA + 0x3000)
        self.e.p32(self.CTX + 0x801c, self.DATA + 0x4000)
        self.e.p32(self.CTX + 0x8020, self.DATA + 0x1000)
        self.u.mem_write(self.DATA + 0x3000, bytes([len(args)]))
        self.e.p32(self.DATA + 0x4000, self.DATA + 0x2000)
        self.e.p32(self.CTX + 0x8010, 0)
        self.e.p32(PC, 0)
        self.u.mem_write(ARG_INT, b"\0" * 0x1000)
        self.u.mem_write(ARG_STR, b"\0" * 0x400)
        self.lookup_names = []
        self.calls = []
        self.next_alloc = 0x14000000
        self.e.cdecl(addr, [])
        return self.u.reg_read(UC_X86_REG_EAX)

    def code(self, u, a, s, d):
        if a == Z_UNLINK:
            # CG[Z=...] unlink + tail reinsertion needs a real sibling list (§8.2); only the
            # decoder's range check is under test here.
            self.ret(0)
            return
        if not GAME and a == 0x45CB10:
            esp = u.reg_read(UC_X86_REG_ESP)
            self.errors.append(self.r32(esp + 4))
            self.ret(0)
            return
        super().code(u, a, s, d)

    def fields(self):
        img = self.img
        i32 = lambda off: struct.unpack("<i", self.u.mem_read(img + off, 4))[0]
        u16 = lambda off: struct.unpack("<H", self.u.mem_read(img + off, 2))[0]
        return {"x": i32(X_OFF), "y": i32(Y_OFF), "pendA": u16(PEND_A_OFF)}

    def cg(self, kw, raw, typ, op=0):
        self.errors = []
        ret = self.run_cmd(CG_HANDLER, 1, [(0, b"A\0"), (kw, raw, op, typ)])
        return {"ret": ret, **self.fields(), "errors": [hex(e) for e in self.errors]}


def flt(v):
    return b"\x46\x08\x00" + struct.pack("<d", v)


def i64(v):
    return b"\x4c\x08\x00" + struct.pack("<q", v)


def case_cg():
    c = CgRangeHarness()
    out = {"float_args": {}, "range": {}}
    for kw, name, val in (
        (3, "X", 28.7), (3, "X", -28.7), (3, "X", 0.999), (3, "X", -0.999), (3, "X", 2.5e9), (3, "X", -2.5e9),
        (4, "Y", 7.5), (2, "A", 100.6), (2, "A", 256.9), (2, "A", 256.0), (5, "Z", 10.5),
    ):
        r = c.cg(kw, flt(val), 2)
        out["float_args"][f"{name}={val}"] = r
    assert out["float_args"]["X=28.7"]["x"] == 28
    assert out["float_args"]["X=-28.7"]["x"] == -28
    assert out["float_args"]["X=0.999"]["x"] == 0
    assert out["float_args"]["X=-0.999"]["x"] == 0
    assert out["float_args"]["Y=7.5"]["y"] == 7
    assert out["float_args"]["A=100.6"]["pendA"] == 100 and not out["float_args"]["A=100.6"]["errors"]
    assert out["float_args"]["A=256.9"]["pendA"] == 256 and not out["float_args"]["A=256.9"]["errors"]
    assert out["float_args"]["Z=10.5"]["errors"] == [] and out["float_args"]["Z=10.5"]["ret"] == 0
    for kw, name, val, err in (
        (2, "A", 256, None), (2, "A", 0, None), (2, "A", 257, 0x18A88), (2, "A", -1, 0x18A88), (2, "A", 300, 0x18A88),
        (5, "Z", 1, None), (5, "Z", 0, 0x18A92), (5, "Z", -5, 0x18A92), (5, "Z", 10000000, None),
        (36, "MODE", 18, None), (36, "MODE", 19, 0x18A88), (36, "MODE", -1, 0x18A88),
        (1, "E", 0, None), (1, "E", 1, None), (1, "E", 2, 0x18A88), (1, "E", -1, 0x18A88),
        (6, "SX", 8193, 0x18A88),
        (3, "X", 9999, None), (3, "X", -500, None), (4, "Y", -500, None),
    ):
        r = c.cg(kw, i64(val), 0)
        out["range"][f"{name}={val}"] = r
        want = [] if err is None else [hex(err)]
        assert r["errors"] == want, (name, val, r)
        if err is None:
            assert r["ret"] == 0
        else:
            assert r["ret"] == 0xFFFFFFFF, (name, val, r)
    # SX=8192 passes the decoder (kind 20: 0..8192) and then reaches the handler, which rejects SX on a
    # normal (non layer-set) image with its own 0x18794: the two layers are independent.
    r = c.cg(6, i64(8192), 0)
    assert r["errors"] == ["0x18794"], r
    out["range"]["SX=8192 (decoder accepts, handler rejects 0x18794)"] = r
    # An out-of-range argument skips the whole command: a valid X in the same command is not applied.
    r = c.cg(3, i64(77), 0)
    assert r["x"] == 77
    c.errors = []
    ret = c.run_cmd(CG_HANDLER, 1, [(0, b"A\0"), (3, 77 + 1), (2, 999)])
    skipped = {"ret": ret, **c.fields(), "errors": [hex(e) for e in c.errors]}
    assert skipped["x"] == 77 and skipped["errors"] == ["0x18a88"] and skipped["pendA"] == 0, skipped
    out["range"]["X=78,A=999 (whole command skipped)"] = skipped
    return out


def install_kinds(h, kinds):
    h.u.mem_write(h.DATA + 0x200, b"\0" * 0x100)
    for kw, kind in kinds.items():
        h.u.mem_write(h.DATA + 0x200 + kw, bytes([kind]))


def run_range(h, addr, cmd_id, args, kw_types=None):
    """(decoder errors, handler return). An in-range value may fault later inside a handler that
    needs host state (font slots, save files, the cursor); the decoder has accepted it by then."""
    try:
        ret = h.run_handler(addr, cmd_id, args, kw_types=kw_types)
    except UcError:
        ret = None
    return [hex(e[1]) for e in h.errors], ret


class TimerHarness(CmdHarness):
    """CmdHarness plus the frame-timer entry points the FPS handler calls."""

    def __init__(self):
        super().__init__()
        self.e.p32(TIMER_A, 59)
        self.e.p32(TIMER_B, 58)
        time_stub = self.alloc(16, fill=0)
        self.u.mem_write(time_stub, b"\xc3")
        self.e.p32(TIME_IAT, time_stub)

    def _hook_code(self, u, a, size, ud):
        if a in (59, 58):
            self._ret(0)
            return
        super()._hook_code(u, a, size, ud)


def case_commands():
    out = {}
    rejected = lambda code: {"ret": 0xFFFFFFFF, "errors": [hex(code)]}

    # WAIT (SDK cmd 86, 0x44e460): FRAME kind 1 (>= 0, no upper bound)
    for val in (0, 3, 2147483647, -1):
        h = CmdHarness()
        install_kinds(h, WAIT_KINDS)
        errors, ret = run_range(h, WAIT, 86, [(0, h.pkt_int(val))])
        out[f"WAIT FRAME={val}"] = {"ret": ret, "errors": errors}
    assert out["WAIT FRAME=-1"] == rejected(0x18A92)
    assert out["WAIT FRAME=2147483647"]["errors"] == []
    assert out["WAIT FRAME=3"]["ret"] == 0xFFFFFFFF and out["WAIT FRAME=3"]["errors"] == []

    # DIALOG (cmd 10): DEFBUTTON kind 6 (1..3), ICON kind 7 (0..4), INPUTLIMIT kind 12 (0..256)
    for kw, name, val in (
        (18, "DEFBUTTON", 1), (18, "DEFBUTTON", 3), (18, "DEFBUTTON", 4), (18, "DEFBUTTON", 0),
        (19, "ICON", 4), (19, "ICON", 5), (17, "INPUTLIMIT", 256), (17, "INPUTLIMIT", 257),
    ):
        h = DialogUnderscoreHarness()
        h.mb_calls.clear()
        install_kinds(h, DIALOG_KINDS)
        errors, ret = run_range(
            h, DIALOG, 0x0A,
            [(0, h.pkt_str("C"), 0, 1), (1, h.pkt_str("B"), 0, 1), (kw, h.pkt_int(val))],
            kw_types={0: 1, 1: 1, 9: 1},
        )
        out[f"DIALOG {name}={val}"] = {
            "ret": ret, "errors": errors, "message_box_called": bool(h.mb_calls),
        }
    for key in ("DIALOG DEFBUTTON=4", "DIALOG DEFBUTTON=0", "DIALOG ICON=5", "DIALOG INPUTLIMIT=257"):
        assert out[key] == {**rejected(0x18A88), "message_box_called": False}, (key, out[key])
    for key in ("DIALOG DEFBUTTON=3", "DIALOG ICON=4", "DIALOG INPUTLIMIT=256"):
        assert out[key]["errors"] == [] and out[key]["message_box_called"], (key, out[key])

    # SOUND (cmd 72, 0x446474): VOLUME kind 12 (0..256), PAN kind 14 (0..512)
    for kw, name, val in (
        (10, "VOLUME", 256), (10, "VOLUME", 257), (10, "VOLUME", -1),
        (11, "PAN", 512), (11, "PAN", 513), (11, "PAN", -1),
    ):
        h = CmdHarness()
        install_kinds(h, SOUND_KINDS)
        out[f"SOUND {name}={val}"] = dict(zip(("errors", "ret"), run_range(h, SOUND, 72, [(kw, h.pkt_int(val))])))
    for key in ("SOUND VOLUME=257", "SOUND VOLUME=-1", "SOUND PAN=513", "SOUND PAN=-1"):
        assert out[key] == rejected(0x18A88), (key, out[key])
    assert out["SOUND VOLUME=256"]["errors"] == [] and out["SOUND PAN=512"]["errors"] == []

    # VARACT (SDK cmd 84, 0x44c094): PUSH/POP kind 1 (>= 0), POS/LENGTH/DIMSIZE kind 2 (>= 1)
    for kw, name, val in (
        (14, "PUSH", 0), (14, "PUSH", -1), (15, "POP", 0), (15, "POP", -1),
        (4, "POS", 1), (4, "POS", 0), (13, "DIMSIZE", 0),
    ):
        h = CmdHarness()
        install_kinds(h, VARACT_KINDS)
        h.decl_var(1300, 1, dims=(4,), init=[0, 0, 0, 0])
        h.decl_var(1301, 3, dims=(2,), init=[b"abcd", b"efgh"])
        args = [(0, h.pkt_var(1301 if kw in (4, 5) else 1300))]
        if kw in (4, 5):
            args.append((3, h.pkt_int(1)))
        args.append((kw, h.pkt_int(val)))
        errors, ret = run_range(h, VARACT, 84, args)
        out[f"VARACT {name}={val}"] = {"ret": ret, "errors": errors}
    for key in ("VARACT PUSH=-1", "VARACT POP=-1", "VARACT POS=0", "VARACT DIMSIZE=0"):
        assert out[key] == rejected(0x18A92), (key, out[key])
    assert out["VARACT PUSH=0"]["errors"] == [] and out["VARACT POP=0"]["errors"] == []
    assert out["VARACT POS=1"]["errors"] == []

    # FPS (cmd 23, 0x43dba0): SET kind 13 (1..256)
    for val in (1, 256, 0, 257):
        h = TimerHarness()
        install_kinds(h, FPS_KINDS)
        errors, ret = run_range(h, FPS, 23, [(0, h.pkt_int(val))])
        out[f"FPS SET={val}"] = {"ret": ret, "errors": errors, "target_fps_5966d0": h.r32(FPS_TARGET)}
    assert out["FPS SET=0"] == {**rejected(0x18A88), "target_fps_5966d0": 60}
    assert out["FPS SET=257"]["errors"] == ["0x18a88"]
    assert out["FPS SET=1"]["target_fps_5966d0"] == 1
    assert out["FPS SET=256"]["target_fps_5966d0"] == 256

    # FONT (cmd 21, 0x43c830): SX/SY kind 13 (1..256), COLOR kind 25 (<= 0xFFFFFF), COLOR2 kind 24
    for kw, name, val in (
        (9, "SX", 257), (9, "SX", 0), (10, "SY", 300),
        (4, "COLOR", 0xFFFFFF), (4, "COLOR", 0x1000000),
        (5, "COLOR2", 0xFFFFFF), (5, "COLOR2", 0x1000000),
    ):
        h = CmdHarness()
        install_kinds(h, FONT_KINDS)
        errors, ret = run_range(h, FONT, 21, [(kw, h.pkt_int(val))])
        out[f"FONT {name}={val}"] = {"ret": ret, "errors": errors}
    for key in ("FONT SX=257", "FONT SX=0", "FONT SY=300"):
        assert out[key] == rejected(0x18A88), (key, out[key])
    assert out["FONT COLOR=16777216"] == rejected(0x18AA6)
    assert out["FONT COLOR2=16777216"] == rejected(0x18A9C)
    assert out["FONT COLOR=16777215"]["errors"] == []
    assert out["FONT COLOR2=16777215"]["errors"] == []

    # LOAD (cmd 40) / SAVE (cmd 69): DNO kind 16 (1..1024)
    for cmd_id, addr, name in ((40, LOAD, "LOAD"), (69, SAVE, "SAVE")):
        for val in (1, 1024, 0, 1025):
            h = CmdHarness()
            install_kinds(h, SLOT_KINDS)
            errors, ret = run_range(h, addr, cmd_id, [(1, h.pkt_int(val))])
            out[f"{name} DNO={val}"] = {"ret": ret, "errors": errors}
    for key in ("LOAD DNO=0", "LOAD DNO=1025", "SAVE DNO=0", "SAVE DNO=1025"):
        assert out[key] == rejected(0x18A88), (key, out[key])
    assert out["LOAD DNO=1"]["errors"] == [] and out["LOAD DNO=1024"]["errors"] == []

    # MOUSE (cmd 55, 0x443374): X kind 26 / Y kind 27 against the main window client size (1024x768)
    for kw, name, val in ((5, "X", 1023), (5, "X", 1024), (5, "X", -1), (6, "Y", 767), (6, "Y", 768)):
        h = WindowHarness()
        install_kinds(h, MOUSE_KINDS)
        errors, ret = run_range(h, MOUSE, 55, [(kw, h.pkt_int(val))])
        out[f"MOUSE {name}={val}"] = {"ret": ret, "errors": errors}
    assert out["MOUSE X=1024"] == rejected(0x18A88)
    assert out["MOUSE X=-1"]["errors"] == ["0x18a88"]
    assert out["MOUSE Y=768"] == rejected(0x18A88)
    assert out["MOUSE X=1023"]["errors"] == [] and out["MOUSE Y=767"]["errors"] == []

    # WINDOW (cmd 87, 0x44e4f0): NO kind 28 (0..3)
    for val in (0, 3, 4, -1):
        h = WindowHarness()
        install_kinds(h, WINDOW_KINDS)
        errors, ret = run_range(h, WINDOW, 87, [(0, h.pkt_int(val))])
        out[f"WINDOW NO={val}"] = {"ret": ret, "errors": errors}
    assert out["WINDOW NO=4"] == rejected(0x18B5A)
    assert out["WINDOW NO=-1"] == rejected(0x18B64)
    assert out["WINDOW NO=0"]["errors"] == []
    # NO=3 passes the decoder; the handler then raises its own 0x18bc8 (a new window needs CAPTION,
    # see p0_window_vectors.json).
    assert out["WINDOW NO=3"] == rejected(0x18BC8)
    return out


def main():
    out = {
        "cg": case_cg(),
        "commands": case_commands(),
    }
    dst = EVIDENCE_ROOT / f"p0_arg_range_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    if GAME:
        write_diff(
            "p0_arg_range_vectors",
            out,
            {"cg": CG_HANDLER, "wait": WAIT, "dialog": DIALOG, "sound": SOUND, "varact": VARACT, "fps": FPS, "font": FONT,
             "load": LOAD, "save": SAVE, "mouse": MOUSE, "window": WINDOW},
        )
    print(f"p0 arg range vectors: 2/2 suites passed -> {dst}")


if __name__ == "__main__":
    main()
