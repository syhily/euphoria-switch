#!/usr/bin/env python3
from paths import extracted_ysbin, extracted_root
"""`CGACT RESIZE` when `ID2` is missing or already exists (RE-EUPHORIA.md §7.3, §7.7b):
the real handler through the replay oracle, on both builds (`--game` runs the game binary).

Each case creates a fresh `Oracle` with source layer `SRC` from
`cgsys/extra/cgmode/tip_c01` (575x768; 100x50 / 2x2 via `CG[FILE+SX+SY]`), optionally pre-creates
`NEW` with `CG[FILE='']`, runs one `CGACT[ID=SRC RESIZE=1 ... ID2=NEW]` (or the same-layer
`RESIZE` control without `ID2`), and records the command result, layer fields (including
`img+0x7e`), the target buffer SHA-256 and first four BGRA pixels, and the four `(X, X2, Y, Y2)`
arguments the `RESIZE` kernel `0x437019` receives at entry. Output
`resize_id2_vectors{_game}.json` and `resize_id2_vectors_game_diff.json`.
"""

import hashlib
import json
import struct
import sys

from common import EVIDENCE_ROOT

GAME = "--game" in sys.argv
SUFFIX = "_game" if GAME else ""

from uc_oracle import BUF, FLAG, H, Oracle, W
from unicorn.x86_const import UC_X86_REG_ESP

if GAME:
    import game_map

    RESIZE_KERNEL = game_map.game_function(0x437019)
else:
    RESIZE_KERNEL = 0x437019

ASSET = "cgsys/extra/cgmode/tip_c01"
NATURAL = (575, 768)

CASES = [
    {
        "name": "R1",
        "source_size": NATURAL,
        "extra": [],
        "id2": True,
        "pre_new": None,
    },
    {
        "name": "R2",
        "source_size": NATURAL,
        "extra": [("SX", 4), ("SY", 4)],
        "id2": True,
        "pre_new": None,
    },
    {
        "name": "R3",
        "source_size": NATURAL,
        "extra": [("X", 10), ("X2", -3), ("Y", 0), ("Y2", 5)],
        "id2": True,
        "pre_new": None,
    },
    {
        "name": "R4",
        "source_size": NATURAL,
        "extra": [("X", 10), ("X2", -3), ("Y", 0), ("Y2", 5), ("SX", 4), ("SY", 4)],
        "id2": True,
        "pre_new": None,
    },
    {
        "name": "R5",
        "source_size": (100, 50),
        "extra": [("SX", 4), ("SY", 4)],
        "id2": True,
        "pre_new": None,
    },
    {
        "name": "R6",
        "source_size": (2, 2),
        "extra": [("SX", 4), ("SY", 4)],
        "id2": True,
        "pre_new": None,
    },
    {
        "name": "R7",
        "source_size": NATURAL,
        "extra": [("SX", 4), ("SY", 4)],
        "id2": True,
        "pre_new": (),
    },
    {
        "name": "R8",
        "source_size": NATURAL,
        "extra": [("SX", 4), ("SY", 4)],
        "id2": True,
        "pre_new": (20, 30),
    },
    {
        "name": "R9",
        "source_size": NATURAL,
        "extra": [("SX", 4), ("SY", 4)],
        "id2": False,
        "pre_new": None,
    },
]


class ResizeOracle(Oracle):
    def __init__(self):
        super().__init__()
        self.resize_calls = []
        self._hook_addresses((RESIZE_KERNEL,))

    def _hook_code(self, u, a, size, ud):
        if a == RESIZE_KERNEL:
            esp = u.reg_read(UC_X86_REG_ESP)
            self.resize_calls.append(
                [
                    struct.unpack("<i", u.mem_read(esp + off, 4))[0]
                    for off in (0x10, 0x14, 0x18, 0x1C)
                ]
            )
        super()._hook_code(u, a, size, ud)


def find_node(o, path):
    for p, node in o._walk_nodes():
        if p == path:
            return node
    return None


def snapshot(o, path):
    node = find_node(o, path)
    if node is None:
        return None
    row = o._row(node, path)
    img = o.r32(node + 0x34)
    w, h = o.i32(img + W), o.i32(img + H)
    buf = o.r32(img + BUF)
    digest = None
    first4 = []
    if buf and w > 0 and h > 0:
        raw = bytes(o.u.mem_read(buf, w * h * 4))
        digest = hashlib.sha256(raw).hexdigest()
        first4 = [list(raw[i : i + 4]) for i in range(0, min(len(raw), 16), 4)]
    return {
        "layer": {
            "z": row[1],
            "alpha": row[2],
            "visible": row[4],
            "w": row[9],
            "h": row[10],
            "flag7e": o.u.mem_read(img + FLAG, 1)[0],
        },
        "sha256_bgra": digest,
        "first4_bgra": first4,
    }


def main():
    import run_p3_decoder_table as dec
    from common import WORK_ROOT

    _, commands = dec.parse_ysc(extracted_ysbin(WORK_ROOT) / "ysc.ybn")
    cgact_args = next(a for c, a in commands if c == "CGACT")
    slots = {name: i for i, (name, _, _) in enumerate(cgact_args)}
    out = {}
    for case in CASES:
        o = ResizeOracle()
        sw, sh = case["source_size"]
        src_args = [
            (0, "SRC", 0),
            (5, 9, 0),
            (1, 1, 0),
            (2, 200, 0),
            (29, ASSET, 0),
        ]
        if (sw, sh) != NATURAL:
            src_args += [(6, sw, 0), (7, sh, 0)]
        src_ret, src_errs = o.run("CG", src_args)
        src_row = o.layer_row(":/W0/SRC")
        assert src_ret == 0 and not src_errs, (case["name"], src_ret, src_errs)
        assert src_row and (src_row[9], src_row[10]) == (sw, sh), (
            case["name"],
            None if src_row is None else (src_row[9], src_row[10]),
            (sw, sh),
        )

        pre = []
        if case["pre_new"] is not None:
            pre_args = [
                (0, "NEW", 0),
                (29, "", 0),
                (1, 1, 0),
                (5, 1, 0),
            ]
            if case["pre_new"]:
                pre_args += [(6, case["pre_new"][0], 0), (7, case["pre_new"][1], 0)]
            pre_ret, pre_errs = o.run("CG", pre_args)
            assert pre_ret == 0 and not pre_errs, (
                case["name"],
                pre_ret,
                pre_errs,
            )
            pre.append(
                {
                    "command": "CG",
                    "args": [[a[0], a[1]] for a in pre_args],
                    "ret": pre_ret,
                    "errors": pre_errs,
                    "layer": snapshot(o, ":/W0/NEW"),
                }
            )

        source_before = snapshot(o, ":/W0/SRC")
        existed_before = o.layer_row(":/W0/NEW") is not None
        before = snapshot(o, ":/W0/NEW")

        args = [(0, "SRC", 0), (slots["RESIZE"], 1, 0)]
        args += [(slots[name], value, 0) for name, value in case["extra"]]
        if case["id2"]:
            args.append((1, "NEW", 0))
        o.resize_calls.clear()
        ret, errs = o.run("CGACT", args)
        target = "NEW" if case["id2"] else "SRC"
        exists_after = o.layer_row(":/W0/NEW") is not None
        after = snapshot(o, f":/W0/{target}")
        out[case["name"]] = {
            "args": [[a[0], a[1]] for a in args],
            "pre": pre,
            "ret": ret,
            "errors": errs,
            "target": target,
            "created": exists_after,
            "existed_before": existed_before,
            "created_now": exists_after and not existed_before,
            "before": before,
            "source": source_before,
            "layer": None if after is None else after["layer"],
            "sha256_bgra": None if after is None else after["sha256_bgra"],
            "first4_bgra": None if after is None else after["first4_bgra"],
            "resize_kernel_calls": o.resize_calls,
        }

    dst = EVIDENCE_ROOT / f"resize_id2_vectors{SUFFIX}.json"
    dst.write_text(json.dumps(out, indent=1) + "\n")
    print(f"resize ID2 vectors: {len(out)} cases -> {dst}")
    for name, row in out.items():
        layer = row["layer"]
        print(
            f"  {name}: ret={row['ret']} errors={row['errors']} "
            f"created={row['created']} existed={row['existed_before']} "
            f"args={row['resize_kernel_calls']} "
            f"layer={layer}"
        )
    if GAME:
        from uc_cmd import write_diff

        write_diff("resize_id2_vectors", out, {"resize_kernel": RESIZE_KERNEL})


if __name__ == "__main__":
    main()
