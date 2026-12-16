#!/usr/bin/env python3
import json, struct, sys
from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff

if GAME:
    from uc_load_game import (
        Load,
        LAYER_ROOT,
        W,
        H,
        ALPHA,
        E,
        BUF,
        LIVE_A,
        LIVE_E,
        PEND_E,
        PEND_E_FLAG,
        PEND_A,
        PEND_A_FLAG,
    )
    from uc_let_game import let_global

    KEYLAST, MOUSELAST, MENU = (
        let_global(0x7E0684),
        let_global(0x7E0688),
        let_global(0x7E0168),
    )
else:
    from uc_load import Load
    from uc_cgact import CGAct

    LAYER_ROOT, W, H, ALPHA, E, BUF = 0x7E04A4, 0x70, 0x74, 0x78, 0x81, 0x90
    LIVE_A, LIVE_E, PEND_E, PEND_E_FLAG, PEND_A, PEND_A_FLAG = (
        0x78,
        0x81,
        0x82,
        0x83,
        0x84,
        0x86,
    )
    KEYLAST, MOUSELAST, MENU = 0x7E0684, 0x7E0688, 0x7E0168
SUFFIX = "_game" if GAME else ""


def sentinel(l):
    l.e.p32(l.CTX + 0x8010, 0x100)
    l.u.mem_write(l.CTX + 0xA, b"\x03")
    l.u.mem_write(l.CTX + 0x550, b"\x04")
    l.u.mem_write(l.CTX + 0x24D, b"\x02")
    l.e.p32(l.CTX + 0x8008, 9)
    l.e.p32(l.CTX + 0x800C, 1234)
    l.e.p32(l.TXT + 0x68, 7)
    l.e.p32(KEYLAST, 65)
    l.e.p32(MOUSELAST, 1)
    l.e.p32(MENU, 99)


def check_sentinel(l):
    assert (
        l.r32(l.CTX + 0x8010) == 0x100
        and l.u.mem_read(l.CTX + 0xA, 1)[0] == 3
        and l.u.mem_read(l.CTX + 0x550, 1)[0] == 4
        and l.u.mem_read(l.CTX + 0x24D, 1)[0] == 2
    )
    assert (
        l.r32(l.CTX + 0x8008) == 9
        and l.r32(l.CTX + 0x800C) == 1234
        and l.r32(l.TXT + 0x68) == 7
        and l.r32(KEYLAST) == 65
        and l.r32(MOUSELAST) == 1
        and l.r32(MENU) == 99
    )
    return {
        "pc": 0x100,
        "if_depth": 3,
        "loop_depth": 4,
        "gosub_depth": 2,
        "wait_frames": 9,
        "wait_deadline": 1234,
        "text_68": 7,
        "keylast": 65,
        "mouselast": 1,
        "menu_code": 99,
    }


def layer_state(l, n):
    return CGAct.state(l, n) if not GAME else l.state(n)


out = {}
payload = struct.pack("<IIIq", 1, 0, 8, 0x123456)
l = Load(payload)
sentinel(l)
d = l.DATA + 0x2D000
l.u.mem_write(d, b"\0" * 0x38)
l.u.mem_write(d, b"\x01")
l.e.p32(l.vars + 1001 * 4, d)
l.e.p32(d + 0x30, l.DATA + 0x2D100)
args = [(0, b"x.sd\0", 3, None), (1, l.i64(0), 1, None), (2, l.ref(1001), 1, None)]
r = l.load(args)
assert r == 0 and l.q64(l.DATA + 0x2D100) == 0x123456
state = check_sentinel(l)
out["variable_load"] = {
    "return": 0,
    "restored_int": 0x123456,
    "unchanged_runtime_state": state,
    "string_and_file": "controlled; real header/type/dimension/copy path",
}

pixels = bytes((10, 20, 30, 40)) * 4
header = bytearray(0x600)
struct.pack_into("<II", header, W, 2, 2)
struct.pack_into("<H", header, ALPHA, 0)
header[E] = 0
header[PEND_E] = 1
header[PEND_E_FLAG] = 1
struct.pack_into("<H", header, PEND_A, 1)
header[PEND_A_FLAG] = 1
payload = struct.pack("<II", 0x600, len(pixels)) + header + pixels
l = Load(payload, True)
sentinel(l)
l.setup_layer("A", 1, 1, [(1, 2, 3, 4)])
l.setup_layer("B", 1, 1, [(5, 6, 7, 8)])
old_b = layer_state(l, "B")
layer = l.LAYERS["A"]
name_ptr = 0x5BBC00
if GAME:
    l.u.mem_write(l.DATA + 0x2F000, b"A\0")
    name_ptr = l.DATA + 0x2F000
l.e.p32(layer + 0x14, name_ptr)
l.e.p32(layer + 0x18, 1)
l.e.p32(layer + 0x1C, 0x123)
root = l.DATA + 0x2E100
l.e.p32(root, layer)
l.e.p32(LAYER_ROOT, root)
args = [(0, b"x.sd\0", 3, None), (1, l.i64(0), 1, None), (3, b"A\0", 3, None)]
r = l.load(args)
assert r == 0
state = check_sentinel(l)
assert layer_state(l, "B") == old_b
img = l.new_img
buf = l.r32(img + 0x90)
assert l.r32(img + W) == 2 and l.r32(img + H) == 2 and l.u.mem_read(buf, 16) == pixels
assert (
    l.u.mem_read(img + E, 1)[0] == 1
    and struct.unpack("<H", l.u.mem_read(img + ALPHA, 2))[0] == 256
    and l.u.mem_read(img + PEND_E, 1)[0] == 0
    and l.u.mem_read(img + PEND_E_FLAG, 1)[0] == 0
    and l.u.mem_read(img + PEND_A_FLAG, 1)[0] == 0
)
out["image_load"] = {
    "return": 0,
    "size": [2, 2],
    "pixels": [list(pixels[i : i + 4]) for i in range(0, 16, 4)],
    "live_e": 1,
    "live_a": 256,
    "pending_e_flag": 0,
    "pending_a_flag": 0,
    "unchanged_runtime_state": state,
    "other_layer_unchanged": True,
    "saved_header_e_a_ignored": True,
    "constructors": "controlled; real release/rebuild/dimension/pixel path",
}
with (EVIDENCE_ROOT / f"load_command_vectors{SUFFIX}.json").open("w") as f:
    json.dump(out, f, indent=2)
print(json.dumps(out, indent=2))
if GAME:
    write_diff(
        "load_command_vectors", out, {"load": __import__("uc_load_game").LOAD_HANDLER}
    )
print(f"LOAD command vectors: {len(out)}/{len(out)} passed")
