#!/usr/bin/env python3
"""P2 Unicorn vectors for SOUND/MOVIE volume & pan, FPS, INPUT, MOUSE, MOVIEINFO, YMVINFO, TASKINFO, FILEINFO."""
import json
import math
import struct
from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP
from uc_cmd import CmdHarness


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
        self.e.p32(0x56D3DC, t_stub)

    def _hook_code(self, u, a, size, ud):
        if a in self.stubs:
            off = self.stubs[a]
            esp = u.reg_read(UC_X86_REG_ESP)
            val = struct.unpack("<i", self.u.mem_read(esp + 8, 4))[0]
            self.ds_calls.append((hex(off), val))
            return
        if a == 0x45646C:  # path resolver / prefix normalizer
            self._ret(0)
            return
        if a == 0x43BA95:  # VFS/loose file lookup(path in EAX) -> 1 present / 0 absent
            s = self.cstr(u.reg_read(UC_X86_REG_EAX))
            self._ret(1 if s in self.file_exists_set else 0)
            return
        super()._hook_code(u, a, size, ud)


def case_sound_and_movie_volume_pan():
    p = P2Probe()
    # Set up sound node + sound object at +0x34 with IDirectSoundBuffer at +0x198.
    node = p.alloc(0x40, fill=0)
    snd = p.alloc(0x200, fill=0)
    p.e.p32(node + 0x34, snd)
    p.e.p32(snd + 0x198, p.DS)
    p.e.p32(0x7E0914, 1)      # DirectSound initialized flag
    p.e.p32(0x7E0B14, p.DS)   # Movie IBasicAudio interface

    vol_out = {}
    for v in (0, 1, 32, 64, 128, 192, 255, 256, 300):
        p.ds_calls = []
        p.call_reg(0x41C418, eax=node, edx=v)
        snd_db = p.ds_calls[0][1]
        p.ds_calls = []
        p.call_reg(0x4440D4, eax=v)
        mov_db = p.ds_calls[0][1]
        assert snd_db == mov_db, (v, snd_db, mov_db)
        exp = -10000 if v == 0 else max(-10000, min(0, int(math.log10(v / 256.0) * 4000.0)))
        assert abs(snd_db - exp) <= 1, (v, snd_db, exp)
        vol_out[str(v)] = snd_db

    pan_out = {}
    for pan in (-1, 0, 64, 128, 256, 384, 448, 512, 600):
        p.ds_calls = []
        p.call_reg(0x41C588, eax=snd, edx=pan)
        pan_db = p.ds_calls[0][1]
        pan_out[str(pan)] = pan_db
    # Out-of-range pan (<0 or >512) resets to center 0 dB in 0x41c588!
    assert pan_out["-1"] == 0 and pan_out["256"] == 0 and pan_out["600"] == 0, pan_out
    assert pan_out["0"] == -10000 and pan_out["512"] == 10000, pan_out
    return {"volume_db_hundredths": vol_out, "pan_db_hundredths": pan_out}


def case_fps_input_mouse():
    p = P2Probe()
    # FPS (cmd 23, 0x43dba0): 0:SET, 1:SKIP
    p.e.p32(0x7E01A8, 59)
    p.e.p32(0x7E01B0, 58)
    r_fps = p.run_handler(0x43DBA0, 23, [(0, p.pkt_int(60)), (1, p.pkt_int(1))])
    fps_state = {
        "ret": r_fps,
        "target_fps_5966d0": p.r32(0x5966D0),
        "skip_enabled_5966d4": p.r32(0x5966D4),
        "prev_fps_7e0330": p.r32(0x7E0330),
        "prev_draw_fps_7e0334": p.r32(0x7E0334),
        "timestamp_7e01ac": p.r32(0x7E01AC),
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
    p.u.mem_write(0x596770, b"\x00")
    r_inp = p.run_handler(0x43EA14, 35, [(0, p.pkt_int(1)), (1, p.pkt_int(0)), (2, p.pkt_int(1))])
    inp_state = {
        "ret": r_inp,
        "key_59676c": p.u.mem_read(0x59676C, 1)[0],
        "pad_7e0358": p.u.mem_read(0x7E0358, 1)[0],
        "mouse_596770": p.u.mem_read(0x596770, 1)[0],
        "cursor_show_59675c": p.u.mem_read(0x59675C, 1)[0],
        "cursor_cmd_7e05dc": p.u.mem_read(0x7E05DC, 1)[0],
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
    p.e.p32(0x7E06EC, win0)
    r_m = p.run_handler(0x443374, 55, [(0, p.pkt_int(0)), (1, p.pkt_int(3000))])
    mouse_state = {
        "ret": r_m,
        "idle_time_596768": p.r32(0x596768),
        "cursor_show_59675c": p.u.mem_read(0x59675C, 1)[0],
        "cursor_cmd_7e05dc": p.u.mem_read(0x7E05DC, 1)[0],
    }
    assert mouse_state["ret"] == 0 and mouse_state["idle_time_596768"] == 3000
    return {"fps": fps_state, "input": inp_state, "mouse": mouse_state}


def case_movieinfo_ymvinfo_taskinfo():
    p = P2Probe()
    # MOVIEINFO (cmd 58, 0x44449c): 0:PLAY 1:X 2:Y 3:SX 4:SY 5:VOLUME 6:LET
    p.e.p32(0x596780, 180)  # movie volume
    p.decl_var(1100, 1, dims=(), init=[-1])
    p.run_handler(0x44449C, 58, [(5, p.pkt_int(1)), (6, p.pkt_var(1100))])
    mov_vol = p.read_var(1100)["values"][0]
    assert mov_vol == 180, mov_vol

    # YMVINFO (cmd 93, 0x451414): 0:LET 1:NUM 2:SX 3:SY 4:FPS
    p.e.p32(0x7E0ABC, 120)   # NUM
    p.e.p32(0x7E0AC4, 640)   # SX
    p.e.p32(0x7E0AC8, 480)   # SY
    p.e.p32(0x7E0ACC, 30)    # FPS
    ymv = {}
    for name, kw in (("NUM", 1), ("SX", 2), ("SY", 3), ("FPS", 4)):
        p.decl_var(1101, 1, dims=(), init=[-1])
        p.run_handler(0x451414, 93, [(0, p.pkt_var(1101)), (kw, p.pkt_int(1))])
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
    p.e.p32(0x7E04C8, task_node)
    p.decl_var(1102, 1, dims=(), init=[-1])
    p.run_handler(0x449F8C, 79, [(1, p.pkt_var(1102)), (8, p.pkt_int(1))])
    line_cur = p.read_var(1102)["values"][0]
    p.decl_var(1103, 1, dims=(), init=[-1])
    p.run_handler(0x449F8C, 79, [(1, p.pkt_var(1103)), (11, p.pkt_int(1))])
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
            0x43AB60,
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
    dst = EVIDENCE_ROOT / "p2_system_media_vectors.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
    print(json.dumps(out, indent=2))
    print(f"p2 system/media vectors: 4/4 suites passed -> {dst}")


if __name__ == "__main__":
    main()
