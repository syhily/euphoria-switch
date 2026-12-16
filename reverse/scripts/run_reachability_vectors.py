#!/usr/bin/env python3
import json
from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff
from uc_kernels import Engine, saido, rotation, SAIDO, ROTATION

SUFFIX = "_game" if GAME else ""


def trunc_div(n, d):
    q = abs(n) // abs(d)
    return -q if (n < 0) != (d < 0) else q


def saido_ref(c, v):
    gray = (c[0] + c[1] + c[2]) // 3
    if v < 128:
        out = [(ch + ((gray - ch) * (128 - v) >> 7)) & 255 for ch in c[:3]]
    else:
        a = v - 128
        gain = a
        trials = [ch + (a * (ch - gray) >> 7) for ch in c[:3]]
        for ch, trial in zip(c[:3], trials):
            d = ch - gray
            if d and trial > 255:
                gain = min(gain, trunc_div((255 - ch) * 128, d))
            if d and trial < 0:
                gain = min(gain, trunc_div(-ch * 128, d))
        out = [(ch + ((ch - gray) * gain >> 7)) & 255 for ch in c[:3]]
    return tuple(out) + (c[3],)


src = [(10, 100, 250, 7), (200, 50, 0, 200), (0, 128, 255, 255), (255, 255, 255, 1)]
e = Engine()
out = {}

for v in (32, 128, 200):
    got = saido(e, src, 2, 2, v)
    want = [saido_ref(p, v) for p in src]
    assert got == want, (v, got, want)
    out[f"saido_kernel_{v}"] = {
        "input": src,
        "output": got,
        "reference": want,
        "matches_reference": True,
    }

identity = rotation(e, src, 2, 2, 0)
assert identity == src, identity
out["rotation_kernel_0"] = {"pixels": identity, "equals_source": True}
full = rotation(e, src, 2, 2, 360)
assert full == src, full
out["rotation_kernel_360"] = {"pixels": full, "equals_source": True}

rev = rotation(e, src, 2, 2, 180)
assert rev == list(reversed(src)), rev
out["rotation_kernel_180"] = {"pixels": rev, "equals_reversed_source": True}

by_angle = {45: None, 90: None, 180: rev, 270: None}
for a in (45, 90, 270):
    by_angle[a] = rotation(e, src, 2, 2, a)
for a, got in by_angle.items():
    out[f"rotation_kernel_{a}"] = {"pixels": got}
assert all(p == (0, 0, 0, 0) for p in by_angle[45]), by_angle[45]
assert len({tuple(by_angle[a]) for a in by_angle}) == 4, by_angle

saido_outputs = {json.dumps(out[f"saido_kernel_{v}"]["output"]) for v in (32, 128, 200)}
assert len(saido_outputs) == 3, "SAIDO SET values collapsed"

out["summary"] = {
    "saido_distinct_sets": [32, 128, 200],
    "saido_matches_scalar_reference": True,
    "rotation_identity_angles": [0, 360],
    "rotation_reverse_angles": [180],
    "rotation_injective_angles": [45, 90, 180, 270],
}
with (EVIDENCE_ROOT / f"reachability_vectors{SUFFIX}.json").open("w") as f:
    json.dump(out, f, indent=2)
print(json.dumps(out, indent=2))
if GAME:
    write_diff("reachability_vectors", out, {"saido": SAIDO, "rotation": ROTATION})
print(
    f"reachability kernel vectors: {len(out)-1} vectors passed (reference + assertions)"
)
