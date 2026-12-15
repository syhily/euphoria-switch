#!/usr/bin/env python3
"""P2 Unicorn vectors for SOUND/MOVIE volume & pan, FPS, INPUT, MOUSE, MOVIEINFO, YMVINFO, TASKINFO, FILEINFO."""
from uc_cmd import CmdHarness
import json
import math
import struct
import sys
from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP
from uc_cmd import CmdHarness, GAME, handler_for, write_diff

if GAME:
    import game_map

    SYSTEM, SYSTEMINFO, MOUSE, MOVIE, TASK, YMV = (handler_for(a) for a in (0x43DBA0, 0x43EA14, 0x443374, 0x44449C, 0x449F8C, 0x451414))
    FILEINFO = handler_for(0x43AB60)
    SND_VOL, MOV_VOL, SND_PAN = game_map.game_function(0x41C418), game_map.game_function(0x4440D4), game_map.game_function(0x41C588)
    PATH_RESOLVER = game_map.game_function(0x45646C)
    # 0x43ba95 (VFS/loose file lookup) changed with the 2014 file-system layer and has no shape
    # pair; FILEINFO's distinct call targets pair in order (decoder, lookup, value read, path
    # resolver, error reporter — three of them independently paired), which gives its twin.
    VFS_LOOKUP = game_map.handler_callees(0x43AB60)[0x43BA95]
    # The 2014 lookup is a status-code API: FILEINFO writes "exists" only on 0 and "missing" on
    # 1 / -1 (0.474's lookup returns nonzero for present), and the path arrives in ECX (third
    # register argument; EAX and EDX are output buffers) with the script's forward slashes.
    VFS_PATH_REG, VFS_PRESENT, VFS_ABSENT = "ecx", 0, 1
    # Globals through the suite's own handlers' operand pairs first (a handler that reads the
    # global vouches for its twin), the engine-wide union with a range chooser otherwise.
    _pairs = {}
    for _h in (0x43DBA0, 0x43EA14, 0x443374, 0x44449C, 0x449F8C, 0x451414, 0x41C418, 0x41C588, 0x4440D4):
        for _k, _v in game_map.function_pairs(_h, game_map.game_function(_h) if _h in (0x41C418, 0x41C588, 0x4440D4) else handler_for(_h), 0x800).items():
            _pairs.setdefault(int(_k, 16), set()).update(int(_x, 16) for _x in _v)
    _data = lambda a: game_map.union_displacement(a, lambda c: 0x7E4000 <= c < 0x7E5000)
    _cfg = lambda a: game_map.union_displacement(a, lambda c: 0x597000 <= c < 0x598000)
    _pick = lambda a: next(iter(_pairs[a])) if len(_pairs.get(a, ())) == 1 else (_data(a) if a >= 0x7E0000 else _cfg(a))
    DS_FLAG, MOVIE_AUDIO = _pick(0x7E0914), _pick(0x7E0B14)
    TIME_IAT = game_map.iat_slot(0x56D3DC)
    G_ = {a: _pick(a) for a in (
        0x7E01A8, 0x7E01B0, 0x5966D0, 0x5966D4, 0x7E0330, 0x7E0334, 0x7E01AC, 0x596770, 0x59676C, 0x7E0358,
        0x59675C, 0x7E05DC, 0x7E06EC, 0x596768, 0x596780, 0x7E0ABC, 0x7E0AC4, 0x7E0AC8, 0x7E0ACC, 0x7E04C8)}
else:
    SYSTEM, SYSTEMINFO, MOUSE, MOVIE, TASK, YMV = 0x43DBA0, 0x43EA14, 0x443374, 0x44449C, 0x449F8C, 0x451414
    FILEINFO = 0x43AB60
    SND_VOL, MOV_VOL, SND_PAN, PATH_RESOLVER, VFS_LOOKUP = 0x41C418, 0x4440D4, 0x41C588, 0x45646C, 0x43BA95
    VFS_PATH_REG, VFS_PRESENT, VFS_ABSENT = "eax", 1, 0
    DS_FLAG, MOVIE_AUDIO, TIME_IAT = 0x7E0914, 0x7E0B14, 0x56D3DC
    G_ = {a: a for a in (
        0x7E01A8, 0x7E01B0, 0x5966D0, 0x5966D4, 0x7E0330, 0x7E0334, 0x7E01AC, 0x596770, 0x59676C, 0x7E0358,
        0x59675C, 0x7E05DC, 0x7E06EC, 0x596768, 0x596780, 0x7E0ABC, 0x7E0AC4, 0x7E0AC8, 0x7E0ACC, 0x7E04C8)}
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
        # Fake COM slots: +0x1c IBasicAudio::put_Volume(this, vol), +0x3c SetVolume(this, vol), +0x40 SetPan(this, pan)
        for i, off in enumerate((0x1C, 0x3C, 0x40)):
            addr = 0x0F000300 + i * 0x10
            self.u.mem_write(addr, b"\x31\xc0\xc2\x08\x00")  # xor eax,eax; ret 8
            self.e.p32(self.VT + off, addr)
            self.stubs[addr] = off
        # Fake timeGetTime at *0x56d3dc -> returns 12345
        t_stub = 0x0F000380
        self.u.mem_write(t_stub, b"\xb8" + struct.pack("<I", 12345) + b"\xc3")
        self.e.p32(TIME_IAT, t_stub)

    def _hook_code(self, u, a, size, ud):
        if a in self.stubs:
            off = self.stubs[a]
            esp = u.reg_read(UC_X86_REG_ESP)
            val = struct.unpack("<i", self.u.mem_read(esp + 8, 4))[0]
            self.ds_calls.append((hex(off), val))
            return
        if a == PATH_RESOLVER:  # path resolver / prefix normalizer
            self._ret(0)
            return
        if VFS_LOOKUP is not None and a == VFS_LOOKUP:  # VFS/loose file lookup -> 1 present / 0 absent
            from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX

            s = self.cstr(u.reg_read(UC_X86_REG_ECX if VFS_PATH_REG == "ecx" else UC_X86_REG_EAX))
            # 0.474's handler folds '/' to '\' before the lookup; the 2014 one passes the script's
            # path unchanged, so the probe normalises here for both.
            self._ret(VFS_PRESENT if s.replace("/", "\\") in self.file_exists_set else VFS_ABSENT)
            return
        super()._hook_code(u, a, size, ud)


def case_sound_and_movie_volume_pan():
    p = P2Probe()
    # Set up sound node + sound object at +0x34 with IDirectSoundBuffer at +0x198.
    node = p.alloc(0x40, fill=0)
    snd = p.alloc(0x200, fill=0)
    p.e.p32(node + 0x34, snd)
    p.e.p32(snd + 0x198, p.DS)
    p.e.p32(DS_FLAG, 1)      # DirectSound initialized flag
    p.e.p32(MOVIE_AUDIO, p.DS)   # Movie IBasicAudio interface

    vol_out = {}
    for v in (0, 1, 32, 64, 128, 192, 255, 256, 300):
        p.ds_calls = []
        p.call_reg(SND_VOL, eax=node, edx=v)
        snd_db = p.ds_calls[0][1]
        p.ds_calls = []
        p.call_reg(MOV_VOL, eax=v)
        mov_db = p.ds_calls[0][1]
        assert snd_db == mov_db, (v, snd_db, mov_db)
        exp = -10000 if v == 0 else max(-10000, min(0, int(math.log10(v / 256.0) * 4000.0)))
        assert abs(snd_db - exp) <= 1, (v, snd_db, exp)
        vol_out[str(v)] = snd_db

    pan_out = {}
    for pan in (-1, 0, 64, 128, 256, 384, 448, 512, 600):
        p.ds_calls = []
        p.call_reg(SND_PAN, eax=snd, edx=pan)
        pan_db = p.ds_calls[0][1]
        pan_out[str(pan)] = pan_db
    # Out-of-range pan (<0 or >512) resets to center 0 dB in 0x41c588!
    assert pan_out["-1"] == 0 and pan_out["256"] == 0 and pan_out["600"] == 0, pan_out
    assert pan_out["0"] == -10000 and pan_out["512"] == 10000, pan_out
    return {"volume_db_hundredths": vol_out, "pan_db_hundredths": pan_out}


def case_fps_input_mouse():
    p = P2Probe()
    # FPS (cmd 23, 0x43dba0): 0:SET, 1:SKIP
    p.e.p32(G_[0x7e01a8], 59)
    p.e.p32(G_[0x7e01b0], 58)
    r_fps = p.run_handler(SYSTEM, 23, [(0, p.pkt_int(60)), (1, p.pkt_int(1))])
    fps_state = {
        "ret": r_fps,
        "target_fps_5966d0": p.r32(G_[0x5966d0]),
        "skip_enabled_5966d4": p.r32(G_[0x5966d4]),
        "prev_fps_7e0330": p.r32(G_[0x7e0330]),
        "prev_draw_fps_7e0334": p.r32(G_[0x7e0334]),
        "timestamp_7e01ac": p.r32(G_[0x7e01ac]),
    }
    assert fps_state == {
        "ret": 0,
        "target_fps_5966d0": 60,
        "skip_enabled_5966d4": 1,
        "prev_fps_7e0330": 59,
        "prev_draw_fps_7e0334": 58,
        "timestamp_7e01ac": 12345,
    }, fps_state

    # INPUT (cmd 35, 0x43ea14): 0:KEY, 1:PAD, 2:MOUSE
    p.u.mem_write(G_[0x596770], b"\x00")
    r_inp = p.run_handler(SYSTEMINFO, 35, [(0, p.pkt_int(1)), (1, p.pkt_int(0)), (2, p.pkt_int(1))])
    inp_state = {
        "ret": r_inp,
        "key_59676c": p.u.mem_read(G_[0x59676c], 1)[0],
        "pad_7e0358": p.u.mem_read(G_[0x7e0358], 1)[0],
        "mouse_596770": p.u.mem_read(G_[0x596770], 1)[0],
        "cursor_show_59675c": p.u.mem_read(G_[0x59675c], 1)[0],
        "cursor_cmd_7e05dc": p.u.mem_read(G_[0x7e05dc], 1)[0],
    }
    assert inp_state == {
        "ret": 0,
        "key_59676c": 1,
        "pad_7e0358": 0,
        "mouse_596770": 1,
        "cursor_show_59675c": 1,
        "cursor_cmd_7e05dc": 1,
    }, inp_state

    # MOUSE (cmd 55, 0x443374): 0:MODE, 1:TIME
    win0 = p.alloc(0x400, fill=0)
    p.e.p32(G_[0x7e06ec], win0)
    r_m = p.run_handler(MOUSE, 55, [(0, p.pkt_int(0)), (1, p.pkt_int(3000))])
    mouse_state = {
        "ret": r_m,
        "idle_time_596768": p.r32(G_[0x596768]),
        "cursor_show_59675c": p.u.mem_read(G_[0x59675c], 1)[0],
        "cursor_cmd_7e05dc": p.u.mem_read(G_[0x7e05dc], 1)[0],
    }
    assert mouse_state["ret"] == 0 and mouse_state["idle_time_596768"] == 3000
    return {"fps": fps_state, "input": inp_state, "mouse": mouse_state}


def case_movieinfo_ymvinfo_taskinfo():
    p = P2Probe()
    # MOVIEINFO (cmd 58, 0x44449c): 0:PLAY 1:X 2:Y 3:SX 4:SY 5:VOLUME 6:LET
    p.e.p32(G_[0x596780], 180)  # movie volume
    p.decl_var(1100, 1, dims=(), init=[-1])
    p.run_handler(MOVIE, 58, [(5, p.pkt_int(1)), (6, p.pkt_var(1100))])
    mov_vol = p.read_var(1100)["values"][0]
    assert mov_vol == 180, mov_vol

    # YMVINFO (cmd 93, 0x451414): 0:LET 1:NUM 2:SX 3:SY 4:FPS
    p.e.p32(G_[0x7e0abc], 120)   # NUM
    p.e.p32(G_[0x7e0ac4], 640)   # SX
    p.e.p32(G_[0x7e0ac8], 480)   # SY
    p.e.p32(G_[0x7e0acc], 30)    # FPS
    ymv = {}
    for name, kw in (("NUM", 1), ("SX", 2), ("SY", 3), ("FPS", 4)):
        p.decl_var(1101, 1, dims=(), init=[-1])
        p.run_handler(YMV, 93, [(0, p.pkt_var(1101)), (kw, p.pkt_int(1))])
        ymv[name] = p.read_var(1101)["values"][0]
    assert ymv == {"NUM": 120, "SX": 640, "SY": 480, "FPS": 30}, ymv

    # TASKINFO (cmd 79, 0x449f8c): 0:ID 1:LET 2:EXIST 8:LINE 11:LINE0
    line_tbl = p.alloc(0x100, fill=0)
    p.e.p32(line_tbl + 0 * 4, 777)      # current line at pc=0 is 777
    p.e.p32(p.CTX + 0x8024, line_tbl)
    p.u.mem_write(p.CTX + 0x24D, b"\x01")  # GOSUB depth = 1
    p.e.p32(p.CTX + 0x450, 333)            # caller frame-0 line = 333
    task_node = p.alloc(0x40, fill=0)
    p.e.p32(task_node + 0x34, p.CTX)
    p.e.p32(G_[0x7e04c8], task_node)
    p.decl_var(1102, 1, dims=(), init=[-1])
    p.run_handler(TASK, 79, [(1, p.pkt_var(1102)), (8, p.pkt_int(1))])
    line_cur = p.read_var(1102)["values"][0]
    p.decl_var(1103, 1, dims=(), init=[-1])
    p.run_handler(TASK, 79, [(1, p.pkt_var(1103)), (11, p.pkt_int(1))])
    line0 = p.read_var(1103)["values"][0]
    assert line_cur == 777 and line0 == 333, (line_cur, line0)

    return {
        "movieinfo_volume": mov_vol,
        "ymvinfo": ymv,
        "taskinfo_current_line": line_cur,
        "taskinfo_gosub_root_line0": line0,
    }


def case_fileinfo():
    # FILEINFO (cmd 16, 0x43ab60): 0:FOLDER 1:FILE 2:CGFILE 3:SOUNDFILE 4:EXIST 5:SIZE 6:RELATION 7:LET
    p = P2Probe()
    p.file_exists_set = {"save\\slot01.sd"}
    res = {}
    for label, path in (("exists_slash_normalized", "save/slot01.sd"), ("missing", "save/slot99.sd")):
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


def main():
    out = {
        "sound_and_movie_volume_pan": case_sound_and_movie_volume_pan(),
        "fps_input_mouse": case_fps_input_mouse(),
        "movieinfo_ymvinfo_taskinfo": case_movieinfo_ymvinfo_taskinfo(),
        "fileinfo": case_fileinfo(),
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
                "fileinfo": FILEINFO,
                "path_resolver": PATH_RESOLVER,
                "vfs_lookup": VFS_LOOKUP,
            },
        )
    print(f"p2 system/media vectors: 4/4 suites passed -> {dst}")


if __name__ == "__main__":
    main()
