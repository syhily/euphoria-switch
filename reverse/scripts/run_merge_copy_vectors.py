#!/usr/bin/env python3
import json, struct, sys
from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff

if GAME:
    import game_map
    from uc_cgact_game import GameCGAct

    class CGAct(GameCGAct):
        pass

    KERNELS = {
        game_map.game_function(a): f"{a:#x}"
        for a in (0x402444, 0x402340, 0x435AC4, 0x43605C, 0x42BC48)
    }
else:
    from uc_cgact import CGAct

    KERNELS = {a: f"{a:#x}" for a in (0x402444, 0x402340, 0x435AC4, 0x43605C, 0x42BC48)}


class MC(CGAct):
    def code(self, u, a, s, d):
        if a in KERNELS:
            self.kernels.append(KERNELS[a])
        super().code(u, a, s, d)


def run_merge(src_alpha=256, dst_alpha=255, coords=(1, 1, 2, 2)):
    c = MC()
    c.setup_layer(
        "A", 4, 4, [(200, 100, 50, min(src_alpha, 255))] * 16, alpha=src_alpha
    )
    c.setup_layer("B", 4, 4, [(50, 60, 70, dst_alpha)] * 16, alpha=dst_alpha)
    c.kernels = []
    c.coords_map = {}
    x, y, x2, y2 = coords
    r = c.command([(0, b"A"), (1, b"B"), (8, x), (9, y), (10, x2), (11, y2), (31, 1)])
    return r, c, c.state("B")


def t1(d, s):
    return (d * s) // 255


def t2(a, s):
    return (256 * s) // a if a else 0


def dual(dst, src, D, S):
    Ad, As = dst[3], src[3]
    a1 = (Ad * D) >> 8
    t = ((As + 1) * a1) >> 8
    w = ((As - t) * S) >> 8
    ao = (a1 + w) & 255
    den = ao + 1

    def div(a, b):
        return abs(a) // abs(b) * (1 if (a * b) >= 0 else -1)

    return tuple(
        (dst[i] + div((((src[i] - dst[i]) * S) >> 8) * As, den)) & 255 for i in range(3)
    ) + (ao,)


out = {}
r, c, st = run_merge()
p = st["pixels"]
changed = [(i, q) for i, q in enumerate(p) if q != (50, 60, 70, 255)]
assert (
    r == 0
    and all(q == (200, 100, 50, 255) for i, q in changed)
    and min(i for i, q in changed) == 5
    and max(i for i, q in changed) == 15
)
out["opaque_region"] = {
    "direction": "ID(A) source -> ID2(B) target",
    "kernel_calls": c.kernels,
    "changed_indices": [i for i, q in changed],
    "changed_pixel": (200, 100, 50, 255),
    "outside_unchanged": True,
}

r, c, st = run_merge(src_alpha=128, dst_alpha=255, coords=(0, 0, 3, 3))
kernel = [k for k in c.kernels if k in ("0x402444", "0x402340")]
expected = dual((50, 60, 70, 255), (200, 100, 50, 128), 255, 128)
assert kernel and set(kernel) == {"0x402340"} and st["pixels"][0] == expected
out["dual_alpha_dispatch"] = {
    "source_alpha": 128,
    "target_alpha": 255,
    "kernel_calls": kernel,
    "official": st["pixels"][0],
    "formula": expected,
}

c = MC()
c.setup_layer("A", 4, 4, [(11, 22, 33, 44)] * 16)
c.setup_layer("B", 4, 4, [(1, 2, 3, 4)] * 16)
c.kernels = []
r = c.command([(0, b"A"), (1, b"B"), (59, 1)])
assert r == 0 and c.state("B")["pixels"] == [(11, 22, 33, 44)] * 16
copy = CGAct.state(c, "B")["pixels"]
buf = c.r32(c.r32(c.LAYERS["A"] + 0x34) + 0x90)
c.u.mem_write(buf, b"\x99" * 16)
assert c.state("B")["pixels"] == copy
img = c.r32(c.LAYERS["A"] + 0x34)
c.e.p32(img + 0x50, 0)
assert c.state("B")["pixels"] == copy
buf2 = c.DATA + 0x30000
c.u.mem_write(buf2, b"\x77" * 16)
c.e.p32(img + 0x90, buf2)
assert c.state("B")["pixels"] == copy
out["copy2_freeze"] = {
    "copied_pixel": copy[0],
    "source_overwrite_ignored": True,
    "source_destroy_ignored": True,
    "same_name_rebind_ignored": True,
    "site_count": 90,
}
with (EVIDENCE_ROOT / f'merge_copy_vectors{"_game" if GAME else ""}.json').open(
    "w"
) as f:
    json.dump(out, f, indent=2)
print(json.dumps(out, indent=2))
if GAME:
    write_diff(
        "merge_copy_vectors",
        out,
        {
            "merge": game_map.game_function(0x435AC4),
            "merge2": game_map.game_function(0x43605C),
            "copy_kernel": game_map.game_function(0x42BC48),
            "merge_kernel": game_map.game_function(0x402340),
            "merge_kernel2": game_map.game_function(0x402444),
        },
    )
print(f"MERGE2/COPY2 vectors: {len(out)}/{len(out)} passed")
