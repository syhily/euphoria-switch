#!/usr/bin/env python3
import json, struct, sys
from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff
from uc_text import (
    TextEngine,
    TEXT_STEP,
    FONT_SETUP,
    RASTER,
    TEXT_STEP_ENTRY,
    BLIT1,
    BLIT2,
)
from unicorn.x86_const import UC_X86_REG_EAX

out = {}
t = TextEngine()
fixed_half = t.metric(b"A", 16, 20)
fixed_full = t.metric(b"\x81", 16, 20, double=True)
assert fixed_half[:4] == (8, 20, 8, 20) and fixed_full[:4] == (16, 20, 16, 20)
p = bytearray(b"\xff" * 32)
p[0] = p[1] = 0x7F
prop = t.metric(b"A", 16, 20, 1, bytes(p))
blank = t.metric(b" ", 16, 20, 1, b"\xff" * 32)
assert prop[:4] == (6, 8, 6, 8) and blank[:4] == (4, 4, 4, 4)
before = t.textout
t.metric(b"A", 16, 20, 1, b"\xff" * 32)
t.metric(b"B", 16, 20, 1, b"\x7f" + b"\xff" * 31)
assert t.textout == before + 2
out["metrics"] = {
    "fixed_half": fixed_half,
    "fixed_full": fixed_full,
    "proportional_ink": prop,
    "proportional_blank": blank,
    "textout_after_same_address_rewrite": t.textout,
}
first, hit, changed = t.prepare()
print("GDI", first, hit, changed)
assert first[0] == 1 and hit[0] == 0 and changed[0] == 1
assert (
    first[1].count("CreateDIBSection") == 1
    and hit[1] == []
    and changed[1].count("CreateDIBSection") == 1
)
out["gdi_object_cache"] = {"first": first, "hit": hit, "bold_change": changed}

t.setup_text(b"PE")
t.run_step()
assert t.pixels(4, 4) == [(0, 0, 0, 0)] * 16
assert (
    t.r32(t.TXT + 0x6C) == 2
    and t.r32(t.TXT + 0x14) == 0
    and t.r32(t.TXT + 0x18) == 0
    and t.dirty > 0
)
out["page_clear"] = {
    "pixels": t.pixels(4, 4),
    "index": t.r32(t.TXT + 0x6C),
    "x": t.r32(t.TXT + 0x14),
    "y": t.r32(t.TXT + 0x18),
    "dirty_calls": t.dirty,
}

t.setup_text(b"CE")
t.run_step()
assert t.r32(t.TXT + 0x6C) == 0 and t.u.mem_read(t.TXT + 0x35, 1)[0] == 1
assert t.pixels(4, 4) == [(9, 8, 7, 6)] * 16
out["click_wait"] = {
    "index": t.r32(t.TXT + 0x6C),
    "wait_flag": t.u.mem_read(t.TXT + 0x35, 1)[0],
    "pixels": t.pixels(4, 4),
}

t.setup_text(b"RE")
t.run_step()
assert (
    t.r32(t.TXT + 0x6C) == 2 and t.r32(t.TXT + 0x14) == 0 and t.r32(t.TXT + 0x18) == 6
)
out["newline"] = {
    "index": t.r32(t.TXT + 0x6C),
    "x": t.r32(t.TXT + 0x14),
    "y": t.r32(t.TXT + 0x18),
}

t.setup_text(b"1E", w=4, h=10)
t.e.p32(t.TXT + 0x18, 8)
t.e.p32(t.TXT + 0x68, t.ARR + 0x123)
t.e.custom(TEXT_STEP, t.LAYER, 0, 0, [])
ret = t.e.uc.reg_read(UC_X86_REG_EAX)
assert (
    ret == 0xFFFFFFFF
    and t.r32(t.TXT + 0x68) == t.ARR + 0x100
    and t.pixels(4, 10) == [(9, 8, 7, 6)] * 40
)
out["page_full_prepass"] = {
    "return": hex(ret),
    "character_pointer": hex(t.r32(t.TXT + 0x68)),
    "pixels_unchanged": True,
}
json.dump(
    out,
    (EVIDENCE_ROOT / f'text_state_vectors{"_game" if GAME else ""}.json').open("w"),
    indent=2,
)
print(json.dumps(out, indent=2))
if GAME:
    write_diff(
        "text_state_vectors",
        out,
        {
            "font_setup": FONT_SETUP,
            "raster": RASTER,
            "text_step_entry": TEXT_STEP_ENTRY,
            "text_step": TEXT_STEP,
            "blit1": BLIT1,
            "blit2": BLIT2,
        },
    )
print(f"text metric/cache/state vectors: {len(out)}/{len(out)} groups passed")
