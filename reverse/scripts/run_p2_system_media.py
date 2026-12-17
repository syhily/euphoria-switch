#!/usr/bin/env python3
"""P2 Unicorn vectors for SOUND/MOVIE volume & pan, FPS, INPUT, MOUSE, MOVIEINFO, YMVINFO, TASKINFO, FILEINFO."""

from uc_cmd import CmdHarness
import json
import math
import struct
import sys
from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP
from uc_cmd import CmdHarness, GAME, handler_for, write_diff

if GAME:
    import game_map

    SYSTEM, SYSTEMINFO, MOUSE, MOVIE, TASK, YMV = (
        handler_for(a)
        for a in (0x43DBA0, 0x43EA14, 0x443374, 0x44449C, 0x449F8C, 0x451414)
    )
    SYSTEM_DISPLAY = handler_for(0x448148)
    TASK_CMD = handler_for(0x4484F0)
    TASKEND = handler_for(0x449C90)
    FILEINFO = handler_for(0x43AB60)
    FINDEXEC_IAT = game_map.iat_slot(0x56D278)
    SOUND = handler_for(0x446474)
    SND_VOL, MOV_VOL, SND_PAN = (
        game_map.game_function(0x41C418),
        game_map.game_function(0x4440D4),
        game_map.game_function(0x41C588),
    )
    PATH_RESOLVER = game_map.game_function(0x45646C)
    VFS_LOOKUP = game_map.handler_callees(0x43AB60)[0x43BA95]
    VFS_PATH_REG, VFS_PRESENT, VFS_ABSENT = "ecx", 0, 1
    _pairs = {}
    for _h in (
        0x43DBA0,
        0x43EA14,
        0x443374,
        0x44449C,
        0x449F8C,
        0x451414,
        0x41C418,
        0x41C588,
        0x4440D4,
    ):
        for _k, _v in game_map.function_pairs(
            _h,
            (
                game_map.game_function(_h)
                if _h in (0x41C418, 0x41C588, 0x4440D4)
                else handler_for(_h)
            ),
            0x800,
        ).items():
            _pairs.setdefault(int(_k, 16), set()).update(int(_x, 16) for _x in _v)
    _data = lambda a: game_map.union_displacement(a, lambda c: 0x7E4000 <= c < 0x7E5000)
    _cfg = lambda a: game_map.union_displacement(a, lambda c: 0x597000 <= c < 0x598000)
    _pick = lambda a: (
        next(iter(_pairs[a]))
        if len(_pairs.get(a, ())) == 1
        else (_data(a) if a >= 0x7E0000 else _cfg(a))
    )
    DS_FLAG, MOVIE_AUDIO = _pick(0x7E0914), _pick(0x7E0B14)
    TIME_IAT = game_map.iat_slot(0x56D3DC)
    G_ = {
        a: _pick(a)
        for a in (
            0x7E01A8,
            0x7E01B0,
            0x5966D0,
            0x5966D4,
            0x7E0330,
            0x7E0334,
            0x7E01AC,
            0x596770,
            0x59676C,
            0x7E0358,
            0x59675C,
            0x7E05DC,
            0x7E06EC,
            0x596768,
            0x596780,
            0x7E0ABC,
            0x7E0AC4,
            0x7E0AC8,
            0x7E0ACC,
            0x7E04C8,
        )
    }
else:
    SYSTEM, SYSTEMINFO, MOUSE, MOVIE, TASK, YMV = (
        0x43DBA0,
        0x43EA14,
        0x443374,
        0x44449C,
        0x449F8C,
        0x451414,
    )
    SYSTEM_DISPLAY = 0x448148
    TASK_CMD = 0x4484F0
    TASKEND = 0x449C90
    FILEINFO = 0x43AB60
    FINDEXEC_IAT = 0x56D278
    SOUND = 0x446474
    SND_VOL, MOV_VOL, SND_PAN, PATH_RESOLVER, VFS_LOOKUP = (
        0x41C418,
        0x4440D4,
        0x41C588,
        0x45646C,
        0x43BA95,
    )
    VFS_PATH_REG, VFS_PRESENT, VFS_ABSENT = "eax", 1, 0
    DS_FLAG, MOVIE_AUDIO, TIME_IAT = 0x7E0914, 0x7E0B14, 0x56D3DC
    G_ = {
        a: a
        for a in (
            0x7E01A8,
            0x7E01B0,
            0x5966D0,
            0x5966D4,
            0x7E0330,
            0x7E0334,
            0x7E01AC,
            0x596770,
            0x59676C,
            0x7E0358,
            0x59675C,
            0x7E05DC,
            0x7E06EC,
            0x596768,
            0x596780,
            0x7E0ABC,
            0x7E0AC4,
            0x7E0AC8,
            0x7E0ACC,
            0x7E04C8,
        )
    }
if GAME:
    _tinfo_op = game_map.operand_pairs(0x449F8C, TASK, 0x1800)
    TASK_G = {
        a: next(iter(_tinfo_op[a]))
        for a in (0x7E04AC, 0x7E04BC, 0x7E04C8, 0x7E05D0)
    }
    TASK_HASH = game_map.game_function(0x482864)
else:
    TASK_G = {a: a for a in (0x7E04AC, 0x7E04BC, 0x7E04C8, 0x7E05D0)}
    TASK_HASH = 0x482864
_SCREEN_ADDRS = (
    0x7E044C,
    0x7E0450,
    0x7E0444,
    0x7E0448,
    0x7E0454,
    0x7E0458,
    0x7E06EC,
    0x7E0360,
    0x7E0364,
)
if GAME:
    _screen_pairs = game_map.function_pairs(0x448148, SYSTEM_DISPLAY, 0x400)
    SCREEN_G = {
        a: int(_screen_pairs[hex(a)][0], 16)
        for a in _SCREEN_ADDRS
    }
else:
    SCREEN_G = {a: a for a in _SCREEN_ADDRS}
_TASK_CMD_ADDRS = (0x7E04C8, 0x7E04D4, 0x7E05D0, 0x7E04F0)
if GAME:
    _task_pairs = game_map.function_pairs(0x4484F0, TASK_CMD, 0x1000)
    _decoder = game_map.handler_callees(0x4484F0)[0x448D80]
    _decoder_pairs = game_map.function_pairs(0x448D80, _decoder, 0x1000)
    TASK_CMD_G = {
        a: int((_task_pairs.get(hex(a)) or _decoder_pairs[hex(a)])[0], 16)
        for a in _TASK_CMD_ADDRS
    }
else:
    TASK_CMD_G = {a: a for a in _TASK_CMD_ADDRS}
SUFFIX = "_game" if GAME else ""


class P2Probe(CmdHarness):
    def __init__(self):
        super().__init__()
        self.ds_calls = []
        self.file_exists_set = set()
        self.VT = self.alloc(0x200, fill=0)
        self.DS = self.alloc(0x20, fill=0)
        self.e.p32(self.DS, self.VT)
        self.stubs = {}
        for i, off in enumerate((0x1C, 0x3C, 0x40)):
            addr = 0x0F000300 + i * 0x10
            self.u.mem_write(addr, b"\x31\xc0\xc2\x08\x00")
            self.e.p32(self.VT + off, addr)
            self.stubs[addr] = off
        t_stub = 0x0F000380
        self.u.mem_write(t_stub, b"\xb8" + struct.pack("<I", 12345) + b"\xc3")
        self.e.p32(TIME_IAT, t_stub)
        self.find_executable = None
        self.find_executable_calls = []
        self.find_stub = 0x0F000400
        self.u.mem_write(self.find_stub, b"\x31\xc0\xc2\x0c\x00")
        self.e.p32(FINDEXEC_IAT, self.find_stub)
        self._hook_addresses(
            tuple(self.stubs) + (PATH_RESOLVER, VFS_LOOKUP, self.find_stub)
        )

    def _hook_code(self, u, a, size, ud):
        if a in self.stubs:
            off = self.stubs[a]
            esp = u.reg_read(UC_X86_REG_ESP)
            val = struct.unpack("<i", self.u.mem_read(esp + 8, 4))[0]
            self.ds_calls.append((hex(off), val))
            return
        if a == PATH_RESOLVER:
            self._ret(0)
            return
        if VFS_LOOKUP is not None and a == VFS_LOOKUP:
            from unicorn.x86_const import UC_X86_REG_ECX

            s = self.cstr(
                u.reg_read(UC_X86_REG_ECX if VFS_PATH_REG == "ecx" else UC_X86_REG_EAX)
            )
            self._ret(
                VFS_PRESENT
                if s.replace("/", "\\") in self.file_exists_set
                else VFS_ABSENT
            )
            return
        if a == self.find_stub:
            esp = u.reg_read(UC_X86_REG_ESP)
            path = self.cstr(self.r32(esp + 4))
            out = self.r32(esp + 12)
            result = (
                self.find_executable(path) if self.find_executable is not None else b""
            )
            if isinstance(result, str):
                result = result.encode("cp932")
            self.find_executable_calls.append(
                {
                    "file": path.replace("\\", "/"),
                    "result": result.decode("latin-1"),
                }
            )
            self.u.mem_write(out, (result + b"\x00") if result else b"\x00")
            dst = self.r32(esp)
            self.u.reg_write(UC_X86_REG_ESP, esp + 16)
            self.u.reg_write(UC_X86_REG_EIP, dst)
            self.u.reg_write(UC_X86_REG_EAX, 33 if result else 2)
            return
        super()._hook_code(u, a, size, ud)


def case_sound_and_movie_volume_pan():
    p = P2Probe()
    node = p.alloc(0x40, fill=0)
    snd = p.alloc(0x200, fill=0)
    p.e.p32(node + 0x34, snd)
    p.e.p32(snd + 0x198, p.DS)
    p.e.p32(DS_FLAG, 1)
    p.e.p32(MOVIE_AUDIO, p.DS)

    vol_out = {}
    for v in (0, 1, 32, 64, 128, 192, 255, 256, 300):
        p.ds_calls = []
        p.call_reg(SND_VOL, eax=node, edx=v)
        snd_db = p.ds_calls[0][1]
        p.ds_calls = []
        p.call_reg(MOV_VOL, eax=v)
        mov_db = p.ds_calls[0][1]
        assert snd_db == mov_db, (v, snd_db, mov_db)
        exp = (
            -10000
            if v == 0
            else max(-10000, min(0, int(math.log10(v / 256.0) * 4000.0)))
        )
        assert abs(snd_db - exp) <= 1, (v, snd_db, exp)
        vol_out[str(v)] = snd_db

    pan_out = {}
    for pan in (-1, 0, 64, 128, 256, 384, 448, 512, 600):
        p.ds_calls = []
        p.call_reg(SND_PAN, eax=snd, edx=pan)
        pan_db = p.ds_calls[0][1]
        pan_out[str(pan)] = pan_db
    assert pan_out["-1"] == 0 and pan_out["256"] == 0 and pan_out["600"] == 0, pan_out
    assert pan_out["0"] == -10000 and pan_out["512"] == 10000, pan_out
    return {"volume_db_hundredths": vol_out, "pan_db_hundredths": pan_out}


def case_fps_input_mouse():
    p = P2Probe()
    p.e.p32(G_[0x7E01A8], 59)
    p.e.p32(G_[0x7E01B0], 58)
    r_fps = p.run_handler(SYSTEM, 23, [(0, p.pkt_int(60)), (1, p.pkt_int(1))])
    fps_state = {
        "ret": r_fps,
        "target_fps_5966d0": p.r32(G_[0x5966D0]),
        "skip_enabled_5966d4": p.r32(G_[0x5966D4]),
        "prev_fps_7e0330": p.r32(G_[0x7E0330]),
        "prev_draw_fps_7e0334": p.r32(G_[0x7E0334]),
        "timestamp_7e01ac": p.r32(G_[0x7E01AC]),
    }
    assert fps_state == {
        "ret": 0,
        "target_fps_5966d0": 60,
        "skip_enabled_5966d4": 1,
        "prev_fps_7e0330": 59,
        "prev_draw_fps_7e0334": 58,
        "timestamp_7e01ac": 12345,
    }, fps_state

    p.u.mem_write(G_[0x596770], b"\x00")
    r_inp = p.run_handler(
        SYSTEMINFO, 35, [(0, p.pkt_int(1)), (1, p.pkt_int(0)), (2, p.pkt_int(1))]
    )
    inp_state = {
        "ret": r_inp,
        "key_59676c": p.u.mem_read(G_[0x59676C], 1)[0],
        "pad_7e0358": p.u.mem_read(G_[0x7E0358], 1)[0],
        "mouse_596770": p.u.mem_read(G_[0x596770], 1)[0],
        "cursor_show_59675c": p.u.mem_read(G_[0x59675C], 1)[0],
        "cursor_cmd_7e05dc": p.u.mem_read(G_[0x7E05DC], 1)[0],
    }
    assert inp_state == {
        "ret": 0,
        "key_59676c": 1,
        "pad_7e0358": 0,
        "mouse_596770": 1,
        "cursor_show_59675c": 1,
        "cursor_cmd_7e05dc": 1,
    }, inp_state

    win0 = p.alloc(0x400, fill=0)
    p.e.p32(G_[0x7E06EC], win0)
    r_m = p.run_handler(MOUSE, 55, [(0, p.pkt_int(0)), (1, p.pkt_int(3000))])
    mouse_state = {
        "ret": r_m,
        "idle_time_596768": p.r32(G_[0x596768]),
        "cursor_show_59675c": p.u.mem_read(G_[0x59675C], 1)[0],
        "cursor_cmd_7e05dc": p.u.mem_read(G_[0x7E05DC], 1)[0],
    }
    assert mouse_state["ret"] == 0 and mouse_state["idle_time_596768"] == 3000
    return {"fps": fps_state, "input": inp_state, "mouse": mouse_state}


def case_sound_pause_end():
    """`SOUND[ID=1 PAUSE=1]` and `SOUND[END=1 ID=1]` with no sound loaded: return 0, no error."""
    p = P2Probe()
    out = {}
    for label, args in (
        ("pause", [(0, p.pkt_int(1)), (4, p.pkt_int(1))]),
        ("end", [(8, p.pkt_int(1)), (0, p.pkt_int(1))]),
    ):
        r = p.run_handler(SOUND, 72, args)
        out[label] = {"ret": r, "errors": [list(e) for e in p.errors]}
    return out


def case_movieinfo_ymvinfo_taskinfo():
    p = P2Probe()
    p.e.p32(G_[0x596780], 180)
    p.decl_var(1100, 1, dims=(), init=[-1])
    p.run_handler(MOVIE, 58, [(5, p.pkt_int(1)), (6, p.pkt_var(1100))])
    mov_vol = p.read_var(1100)["values"][0]
    assert mov_vol == 180, mov_vol

    p.e.p32(G_[0x7E0ABC], 120)
    p.e.p32(G_[0x7E0AC4], 640)
    p.e.p32(G_[0x7E0AC8], 480)
    p.e.p32(G_[0x7E0ACC], 30)
    ymv = {}
    for name, kw in (("NUM", 1), ("SX", 2), ("SY", 3), ("FPS", 4)):
        p.decl_var(1101, 1, dims=(), init=[-1])
        p.run_handler(YMV, 93, [(0, p.pkt_var(1101)), (kw, p.pkt_int(1))])
        ymv[name] = p.read_var(1101)["values"][0]
    assert ymv == {"NUM": 120, "SX": 640, "SY": 480, "FPS": 30}, ymv

    line_tbl = p.alloc(0x100, fill=0)
    p.e.p32(line_tbl + 0 * 4, 777)
    p.e.p32(p.CTX + 0x8024, line_tbl)
    p.u.mem_write(p.CTX + 0x24D, b"\x01")
    p.e.p32(p.CTX + 0x450, 333)
    task_node = p.alloc(0x40, fill=0)
    p.e.p32(task_node + 0x34, p.CTX)
    p.e.p32(G_[0x7E04C8], task_node)
    p.decl_var(1102, 1, dims=(), init=[-1])
    p.run_handler(TASK, 79, [(1, p.pkt_var(1102)), (8, p.pkt_int(1))])
    line_cur = p.read_var(1102)["values"][0]
    p.decl_var(1103, 1, dims=(), init=[-1])
    p.run_handler(TASK, 79, [(1, p.pkt_var(1103)), (11, p.pkt_int(1))])
    line0 = p.read_var(1103)["values"][0]
    assert line_cur == 777 and line0 == 333, (line_cur, line0)
    fileno = {}
    for name, args in (
        ("fileno", [(1, p.pkt_var(1103)), (7, p.pkt_int(1))]),
        ("fileno_by_id", [(0, p.pkt_int(1)), (1, p.pkt_var(1103)), (7, p.pkt_int(1))]),
    ):
        p.run_handler(TASK, 79, args)
        fileno[name] = p.read_var(1103)["values"][0]

    p.decl_var(1104, 1, dims=(), init=[-1])
    p.run_handler(MOVIE, 58, [(0, p.pkt_int(1)), (6, p.pkt_var(1104))])
    mov_play = p.read_var(1104)["values"][0]
    assert mov_play == 0, mov_play

    return {
        "movieinfo_volume": mov_vol,
        "movieinfo_play": mov_play,
        "ymvinfo": ymv,
        "taskinfo_current_line": line_cur,
        "taskinfo_gosub_root_line0": line0,
        "taskinfo_fileno": fileno,
    }


def case_fileinfo():
    p = P2Probe()
    p.file_exists_set = {"save\\slot01.sd"}
    res = {}
    for label, path in (
        ("exists_slash_normalized", "save/slot01.sd"),
        ("missing", "save/slot99.sd"),
    ):
        p.decl_var(1110, 1, dims=(), init=[-1])
        r = p.run_handler(
            FILEINFO,
            16,
            [(1, p.pkt_str(path)), (4, p.pkt_int(1)), (7, p.pkt_var(1110))],
            kw_types={1: 1},
        )
        res[label] = {"ret": r, "val": p.read_var(1110)["values"][0]}
    assert res["exists_slash_normalized"]["val"] == 1, res
    assert res["missing"]["val"] == 0, res
    return res


def case_taskend_and_task_files():
    p = P2Probe()
    p.e.p32(G_[0x7E04C8], 0)
    manager = p.alloc(0x100, fill=0)
    node = p.alloc(0x100, fill=0)
    node_b = p.alloc(0x100, fill=0)
    ctx = p.CTX
    p.e.p32(TASK_G[0x7E04AC], manager)
    p.e.p32(manager, node)
    p.e.p32(manager + 4, node_b)
    p.e.p32(manager + 0x20, 2)
    p.e.p32(node + 0x34, ctx)
    p.e.p32(node + 0x10, manager)
    p.e.p32(node + 0x0C, node_b)
    p.e.p32(node_b + 0x10, manager)
    p.e.p32(node_b + 0x08, node)

    def name_hash(text):
        buf = p.alloc(0x20, fill=0)
        p.u.mem_write(buf, text + b"\x00")
        p.e.cdecl(TASK_HASH, [0, buf, len(text)])
        return buf, p.u.reg_read(UC_X86_REG_EAX) & 0x7FFFFFFF
    name_a, hv_a = name_hash(b"A")
    name_b, hv_b = name_hash(b"B")
    p.e.p32(node + 0x14, name_a)
    p.e.p32(node + 0x18, 1)
    p.e.p32(node + 0x1C, hv_a)
    p.e.p32(node_b + 0x14, name_b)
    p.e.p32(node_b + 0x18, 1)
    p.e.p32(node_b + 0x1C, hv_b)
    p.e.p32(G_[0x7E04C8], node)
    norm = p.alloc(0x100, fill=0)
    p.e.p32(TASK_G[0x7E04BC], norm)
    r_end = p.run_handler(TASKEND, 78, [(0, p.pkt_str("B"))], kw_types={0: 1})
    end_state = {
        "ret": r_end,
        "errors": [list(e) for e in p.errors],
        "count": p.r32(manager + 0x20),
        "head_kept": p.r32(manager) == node,
        "tail_kept": p.r32(manager + 4) == node,
    }
    assert r_end == 0 and not p.errors and end_state["count"] == 1 and end_state["head_kept"] and end_state["tail_kept"]

    table = p.alloc(0x100, fill=0)
    p.e.p32(TASK_G[0x7E05D0], table)
    path = p.alloc(0x40, fill=0)
    p.u.mem_write(path, b"test.yst\x00")
    p.e.p32(table + 2 * 4, path)
    p.u.mem_write(ctx + 0x8028, struct.pack("<H", 2))
    p.e.p32(ctx + 0x8010, 0x1234)
    line_tbl = p.alloc(0x200, fill=0)
    p.e.p32(line_tbl + 0x1234 * 4, 321)
    p.e.p32(ctx + 0x8024, line_tbl)
    p.decl_var(1120, 3, dims=(), init=[b""])
    p.decl_var(1121, 3, dims=(), init=[b""])
    r_file = p.run_handler(
        TASK,
        79,
        [(1, p.pkt_var(1120)), (6, p.pkt_int(1))],
        kw_types={},
    )
    file_only = p.read_var(1120)["values"][0].decode("ascii")
    r_file_id = p.run_handler(
        TASK,
        79,
        [(0, p.pkt_str("A")), (1, p.pkt_var(1121)), (6, p.pkt_int(1))],
        kw_types={0: 1},
    )
    file_by_id = p.read_var(1121)["values"][0].decode("ascii")
    assert r_file == 0 and r_file_id == 0 and not p.errors
    assert file_only == "test.yst" and file_by_id == "test.yst", (file_only, file_by_id)
    return {
        "taskend_id": end_state,
        "taskinfo_file_let": {"ret": r_file, "file": file_only},
        "taskinfo_file_id_let": {"ret": r_file_id, "file": file_by_id},
    }


def encode_scriptpos(
    name, line, pc, if_entry=None, gosub_entry=None, loop_entry=None
):
    out = bytearray(bytes(range(1, 9)))

    def byte(v):
        out.append(ord("a") + (v >> 4))
        out.append(ord("a") + (v & 15))

    def u32(v):
        for shift in (24, 16, 8, 0):
            byte((v >> shift) & 0xFF)

    if if_entry is None:
        byte(0)
    else:
        loop_depth, entry_pc, end_pc = if_entry
        byte(1)
        byte(loop_depth)
        u32(entry_pc)
        u32(end_pc)
    if gosub_entry is None:
        byte(0)
        byte(0)
    else:
        if_depth, loop_depth, return_pc, return_script = gosub_entry
        byte(0)
        byte(1)
        byte(if_depth)
        byte(loop_depth)
        u32(return_pc)
        u32(return_script)
    if loop_entry is None:
        byte(0)
    else:
        if_depth, body_pc, end_pc, counter, limit = loop_entry
        byte(1)
        byte(if_depth)
        u32(body_pc)
        u32(end_pc)
        u32(counter)
        u32(limit)
    byte(0)
    u32(line)
    u32(pc)
    u32(len(name))
    out += name
    return bytes(out)


def run_task_scriptpos_case(if_entry=None, gosub_entry=None, loop_entry=None):
    p = P2Probe()
    node = p.alloc(0x100, fill=0)
    ctx = p.alloc(0x9000, fill=0)
    p.e.p32(node + 0x34, ctx)
    p.nodes["A"] = node
    p.e.p32(TASK_CMD_G[0x7E04C8], node)
    p.u.mem_write(ctx + 0x8028, struct.pack("<H", 2))
    scripts = p.alloc(0x100, fill=0)
    desc = p.alloc(0x100, fill=0)
    p.e.p32(TASK_CMD_G[0x7E04D4], scripts)
    p.e.p32(scripts, desc)
    for off, value in (
        (4, 0x1000),
        (8, 0x1100),
        (0xC, 0x1200),
        (0x10, 0x1300),
        (0x14, 0x1400),
    ):
        p.e.p32(desc + off, value)
    path = p.alloc(0x40, fill=0)
    p.u.mem_write(path, b"test.yst\x00")
    paths = p.alloc(0x40, fill=0)
    p.e.p32(paths, path)
    p.e.p32(TASK_CMD_G[0x7E05D0], paths)
    p.e.p32(TASK_CMD_G[0x7E04F0], 1)
    blob = encode_scriptpos(
        b"test.yst", 55, 0x123, if_entry, gosub_entry, loop_entry
    )
    r = p.run_handler(
        TASK_CMD,
        77,
        [(0, p.pkt_str("A")), (35, p.pkt_str(blob))],
        kw_types={0: 1, 35: 1},
    )
    assert r == 0 and not p.errors, (r, p.errors)
    result = {
        "ret": r,
        "errors": [list(e) for e in p.errors],
        "script": struct.unpack("<H", p.u.mem_read(ctx + 0x8028, 2))[0],
        "pc": p.r32(ctx + 0x8010),
        "text_line": p.r32(ctx + 0x7FFC),
        "if_depth": p.u.mem_read(ctx + 0xA, 1)[0],
        "if_loop_depth": p.u.mem_read(ctx + 0xB, 1)[0],
        "if_entry_pc": p.r32(ctx + 0x4C),
        "if_end_pc": p.r32(ctx + 0x14C),
        "gosub_depth": p.u.mem_read(ctx + 0x24D, 1)[0],
        "gosub_if_depth": p.u.mem_read(ctx + 0x24E, 1)[0],
        "gosub_loop_depth": p.u.mem_read(ctx + 0x28E, 1)[0],
        "gosub_return_pc": p.r32(ctx + 0x2D0),
        "gosub_return_script": struct.unpack(
            "<H", p.u.mem_read(ctx + 0x3D0, 2)
        )[0],
        "loop_depth": p.u.mem_read(ctx + 0x550, 1)[0],
        "loop_if_depth": p.u.mem_read(ctx + 0x551, 1)[0],
        "loop_body_pc": p.r32(ctx + 0x594),
        "loop_end_pc": p.r32(ctx + 0x694),
        "loop_counter": p.i64(ctx + 0x798),
        "loop_limit": p.i64(ctx + 0x998),
    }
    assert result["script"] == 0 and result["pc"] == 0x123 and result["text_line"] == 55
    return result


def case_task_scriptpos():
    result = run_task_scriptpos_case()
    result["if_entry"] = run_task_scriptpos_case((3, 0x100, 0x200))
    assert result["if_entry"]["if_depth"] == 1
    assert result["if_entry"]["if_loop_depth"] == 3
    assert result["if_entry"]["if_entry_pc"] == 0x100
    assert result["if_entry"]["if_end_pc"] == 0x200
    result["gosub_entry"] = run_task_scriptpos_case(
        None, (2, 3, 0x4000, 7), None
    )
    assert result["gosub_entry"]["gosub_depth"] == 1
    assert result["gosub_entry"]["gosub_if_depth"] == 2
    assert result["gosub_entry"]["gosub_loop_depth"] == 3
    assert result["gosub_entry"]["gosub_return_pc"] == 0x4000
    assert result["gosub_entry"]["gosub_return_script"] == 7
    result["loop_entry"] = run_task_scriptpos_case(
        None, None, (4, 0x300, 0x500, 1, 10)
    )
    assert result["loop_entry"]["loop_depth"] == 1
    assert result["loop_entry"]["loop_if_depth"] == 4
    assert result["loop_entry"]["loop_body_pc"] == 0x300
    assert result["loop_entry"]["loop_end_pc"] == 0x500
    assert result["loop_entry"]["loop_counter"] == 1
    assert result["loop_entry"]["loop_limit"] == 10
    return result


def case_system_screen():
    p = P2Probe()
    win = p.alloc(0x400, fill=0)
    p.e.p32(SCREEN_G[0x7E06EC], win)
    p.e.p32(win + 0xC, 1024)
    p.e.p32(win + 0x10, 768)
    out = {}
    for label, sx, sy in (("set_1280x720", 1280, 720), ("nonpositive_ignored", 0, 720)):
        r = p.run_handler(
            SYSTEM_DISPLAY,
            76,
            [(2, p.pkt_int(sx)), (3, p.pkt_int(sy))],
        )
        assert r == 0 and not p.errors, (label, r, p.errors)
        out[label] = {
            "ret": r,
            "errors": [list(e) for e in p.errors],
            "screen_x_044c": p.r32(SCREEN_G[0x7E044C]),
            "screen_y_0450": p.r32(SCREEN_G[0x7E0450]),
            "window_x_06ec": p.r32(win + 0xC),
            "window_y_06ec": p.r32(win + 0x10),
            "client_x_0444": p.r32(SCREEN_G[0x7E0444]),
            "client_y_0448": p.r32(SCREEN_G[0x7E0448]),
            "backbuffer_x_0454": p.r32(SCREEN_G[0x7E0454]),
            "backbuffer_y_0458": p.r32(SCREEN_G[0x7E0458]),
        }
    assert out["set_1280x720"]["screen_x_044c"] == 1280
    assert out["set_1280x720"]["screen_y_0450"] == 720
    assert out["nonpositive_ignored"]["screen_x_044c"] == 1280
    assert out["nonpositive_ignored"]["screen_y_0450"] == 720
    return out


def case_fileinfo_relation():
    p = P2Probe()
    out = {}
    for label, stub, expected in (
        ("shell_association", b"C:\\bin\\app.exe", "C:\\bin\\app.exe"),
        ("no_association", b"", ""),
    ):
        p.find_executable = lambda _path, value=stub: value
        p.find_executable_calls = []
        p.decl_var(1120, 3, dims=(), init=[b"initial"])
        r = p.run_handler(
            FILEINFO,
            16,
            [(1, p.pkt_str("save/slot01.sd")), (6, p.pkt_int(1)), (7, p.pkt_var(1120))],
            kw_types={1: 1},
        )
        value = p.read_var(1120)["values"][0].decode("latin-1")
        assert r == 0 and not p.errors and value == expected, (label, r, p.errors, value)
        out[label] = {
            "ret": r,
            "errors": [list(e) for e in p.errors],
            "value": value,
            "calls": p.find_executable_calls,
        }
    return out


def main():
    out = {
        "sound_and_movie_volume_pan": case_sound_and_movie_volume_pan(),
        "sound_pause_end": case_sound_pause_end(),
        "fps_input_mouse": case_fps_input_mouse(),
        "movieinfo_ymvinfo_taskinfo": case_movieinfo_ymvinfo_taskinfo(),
        "fileinfo": case_fileinfo(),
        "fileinfo_relation": case_fileinfo_relation(),
        "system_screen": case_system_screen(),
        "task_scriptpos": case_task_scriptpos(),
        "taskend_and_task_files": case_taskend_and_task_files(),
    }
    dst = EVIDENCE_ROOT / f"p2_system_media_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    if GAME:
        write_diff(
            "p2_system_media_vectors",
            out,
            {
                "system": SYSTEM,
                "systeminfo": SYSTEMINFO,
                "mouse": MOUSE,
                "movie": MOVIE,
                "task": TASK,
                "ymv": YMV,
                "sound_volume": SND_VOL,
                "movie_volume": MOV_VOL,
                "sound_pan": SND_PAN,
                "taskend": TASKEND,
                "task_cmd": TASK_CMD,
                "fileinfo": FILEINFO,
                "system_display": SYSTEM_DISPLAY,
                "path_resolver": PATH_RESOLVER,
                "vfs_lookup": VFS_LOOKUP,
            },
        )
    print(f"p2 system/media vectors: {len(out)}/{len(out)} suites passed -> {dst}")


if __name__ == "__main__":
    main()
