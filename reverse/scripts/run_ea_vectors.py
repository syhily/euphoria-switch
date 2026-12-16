#!/usr/bin/env python3
"""E/A lifecycle on the real CG handler (`0x42041c`), the flush worker (`0x426c70`) and the release
function (`0x4374f8`): same-tick repeated E, a normal CGACT not flushing, the frame flush in
pre-order, a group CGACT flushing early, FILE rebinding keeping pending values, CGEND's release
path (RE-EUPHORIA.md §7 E/A rules).

`--game` runs the same scenarios on game/euphoriaHD.exe through `uc_cgact_game.GamePixels`
(handler `0x420900`, flush entry `0x426730`, release `0x43700c`; E/A fields +8, every pair
confirmed against the generator's maps at import). Output `ea_lifecycle_vectors{_game}.json` and
`ea_lifecycle_vectors_game_diff.json`.
"""

import json, struct, sys
from common import EVIDENCE_ROOT

GAME = "--game" in sys.argv
if GAME:
    from uc_cgact_game import GamePixels as CG, G

    CG_HANDLER, RELEASE, CMD_NAMES, REC_STRS = (
        0x420900,
        G["release"],
        G["cmd_names"],
        G["rec_strs"],
    )
    state = lambda c, n: c.state(n)
else:
    from uc_cg import CG
    from uc_cgact import CGAct

    CG_HANDLER, RELEASE, CMD_NAMES, REC_STRS = 0x42041C, 0x4374F8, 0x7E04E0, 0x7E04A4
    state = lambda c, n: CGAct.state(c, n)
SUFFIX = "_game" if GAME else ""
out = {}


def tree(c):
    root = c.DATA + 0x2E100
    c.e.p32(root, c.LAYERS["A"])
    c.e.p32(REC_STRS, root)
    c.e.p32(c.LAYERS["A"] + 0, c.LAYERS["B"])
    c.u.mem_write(c.LAYERS["A"] + 0x30, b"\x01")
    c.e.p32(c.LAYERS["B"] + 0xC, c.LAYERS["C"])
    c.u.mem_write(c.LAYERS["B"] + 0x30, b"\0")
    c.e.p32(c.LAYERS["A"] + 0xC, 0)
    c.u.mem_write(c.LAYERS["C"] + 0x30, b"\0")
    c.e.p32(c.LAYERS["C"] + 0xC, 0)
    return root


c = CG()
c.setup_layer("A", 2, 2, [(1, 2, 3, 4)] * 4)
c.set_ea("A")
c.e.p32(CMD_NAMES, c.DATA + 0x2F000)
r = c.run_cmd(CG_HANDLER, 1, [(0, b"A\0"), (1, 0)])
r = c.run_cmd(CG_HANDLER, 1, [(0, b"A\0"), (1, 0)])
e = c.ea("A")
assert e == {
    "live_e": 1,
    "pending_e": 0,
    "pending_e_flag": 1,
    "live_a": 256,
    "pending_a": 0,
    "pending_a_flag": 0,
}
out["same_tick_repeated_e"] = {
    "live_e": e["live_e"],
    "pending_e": e["pending_e"],
    "flag": e["pending_e_flag"],
}

c = CG()
c.setup_layer("A", 2, 2, [(1, 2, 3, 4)] * 4)
c.set_ea("A", pe=0, pef=1, pa=128, paf=1)
c.e.p32(CMD_NAMES, c.DATA + 0x2F000)
r = c.command([(0, b"A"), (5, 1), (54, 1)])
e = c.ea("A")
assert (
    e["pending_e"] == 0
    and e["pending_e_flag"] == 1
    and e["pending_a"] == 128
    and e["pending_a_flag"] == 1
)
out["normal_cgact_no_flush"] = e

c = CG()
for n in ("A", "B", "C"):
    c.setup_layer(n, 2, 2, [(1, 2, 3, 4)] * 4)
c.set_ea("A", pe=0, pef=1, pa=128, paf=1)
c.set_ea("B", pe=0, pef=1, pa=64, paf=1)
c.set_ea("C", pe=1, pef=0, pa=32, paf=1)
root = tree(c)
c.flush(root)
assert c.flush_order == ["A", "B", "C"]
a, b, cc = c.ea("A"), c.ea("B"), c.ea("C")
assert (
    (a["live_e"], a["live_a"]) == (0, 128)
    and (b["live_e"], b["live_a"]) == (0, 64)
    and (cc["live_e"], cc["live_a"]) == (1, 32)
)
assert all(x["pending_e_flag"] == 0 and x["pending_a_flag"] == 0 for x in (a, b, cc))
out["frame_flush_preorder"] = {
    "order": c.flush_order,
    "live": [a, b, cc],
    "pending_flags_cleared": True,
}

c = CG()
for n in ("A", "B", "C"):
    c.setup_layer(n, 2, 2, [(1, 2, 3, 4)] * 4)
c.set_ea("A", pe=0, pef=1, pa=128, paf=1)
c.set_ea("B", pe=0, pef=1, pa=64, paf=1)
c.set_ea("C", e=0, pe=1, pef=0, pa=32, paf=1)
tree(c)
c.e.p32(CMD_NAMES, c.DATA + 0x2F000)
r = c.command([(0, b"A/"), (54, 1)])
a, b, cc = c.ea("A"), c.ea("B"), c.ea("C")
assert (
    (a["live_e"], a["live_a"]) == (0, 128)
    and (b["live_e"], b["live_a"]) == (0, 64)
    and (cc["live_e"], cc["live_a"]) == (0, 32)
)
out["group_cgact_early_flush"] = {"order": c.flush_order, "live": [a, b, cc]}

c = CG()
c.setup_layer("A", 2, 2, [(1, 2, 3, 4)] * 4)
c.set_ea("A", pe=0, pef=1, pa=128, paf=1)
c.e.p32(CMD_NAMES, c.DATA + 0x2F000)
old = state(c, "A")["pixels"]
r = c.run_cmd(CG_HANDLER, 1, [(0, b"A\0"), (29, b"x\0")])
new = state(c, "A")
e = c.ea("A")
assert (
    r == 0
    and c.file_rebinds
    and new["pixels"] == [(0x21,) * 4] * 4
    and e["pending_e"] == 0
    and e["pending_a"] == 128
)
out["file_rebind_keeps_pending"] = {
    "old_pixels": old,
    "new_pixels": new["pixels"],
    "pending_e": e["pending_e"],
    "pending_a": e["pending_a"],
}

c = CG()
c.setup_layer("A", 2, 2, [(1, 2, 3, 4)] * 4)
img = c.r32(c.LAYERS["A"] + 0x34)
c.e.p32(img + 0x50, 2)
c.e.custom(RELEASE, img, 0, 0, [])
assert (
    c.releases == [(img, img)]
    and struct.unpack("<Q", c.u.mem_read(img + 0x50, 8))[0] == 1
    and c.r32(img + 0x90)
)
out["cgend_release_path"] = {
    "released": [[hex(a), hex(b)] for a, b in c.releases],
    "refcount": 1,
    "buffer_kept": True,
    "scope": "release function direct call; full CGEND ID decode is in ea_sequence_vectors.json",
}
with open(EVIDENCE_ROOT / f"ea_lifecycle_vectors{SUFFIX}.json", "w") as f:
    json.dump(out, f, indent=2)
print(json.dumps(out, indent=2))
print(f"EA lifecycle vectors{SUFFIX}: {len(out)}/{len(out)} passed")
if GAME:
    sdk = json.loads((EVIDENCE_ROOT / "ea_lifecycle_vectors.json").read_text())
    report = {
        k: {"identical": sdk[k] == json.loads(json.dumps(v))} for k, v in out.items()
    }
    report["identical_cases"] = sum(1 for r in report.values() if r["identical"])
    (EVIDENCE_ROOT / "ea_lifecycle_vectors_game_diff.json").write_text(
        json.dumps(report, indent=1) + "\n"
    )
    print(
        f"EA lifecycle vectors game vs sdk: {report['identical_cases']}/{len(report)-1} identical"
    )
