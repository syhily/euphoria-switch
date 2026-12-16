#!/usr/bin/env python3
"""Phase-III `CG` creation/update vectors (RE-EUPHORIA.md §7.1): the real `CG` handler
(`0x42041c` SDK / `0x420900` game) on the Oracle layer tree, with a host file loader for
`FILE=`. Covers FILE+Z creation, missing-Z error `0x18790`, neither FILE nor RID creating no
node, `FILE=''` (1x1 `(128,128,128,0)` without a loader call), FILE rebind preserving pending
E/A and dirty flags, RID sharing the source image object, A= compound operators and the record
type/operator bytes, and T/TID/TA mask properties. Output
`reverse/evidence/p3_cg_vectors{_game}.json` and the game diff report."""

import json
import struct
import sys

from common import EVIDENCE_ROOT
from uc_cmd import GAME, write_diff
from uc_oracle import Oracle, HANDLERS
import run_p3_decoder_table as dec

IMG = [
    (10, 20, 30, 40),
    (50, 60, 70, 80),
    (90, 100, 110, 120),
    (130, 140, 150, 160),
]
OTHER = [(1, 2, 3, 4)] * 4

if GAME:
    import game_map
    import uc_oracle as oc
    from uc_cgact_game import G
else:
    import uc_oracle as oc

SUFFIX = "_game" if GAME else ""
T_OFF = oc.ALPHA + 2
TA_OFF = oc.ALPHA + 4


def make_oracle():
    o = Oracle()
    calls = []

    def loader(name):
        calls.append(name)
        if name == "img":
            return 2, 2, IMG, 1
        if name == "other":
            return 2, 2, OTHER, 0
        return 1, 1, [(128, 128, 128, 0)], 0

    o.file_loader = loader
    o.calls = calls
    return o


def find_node(o, name):
    node = o.r32(o.root)
    while node:
        ptr = o.r32(node + 0x14)
        if ptr and o.cstr(ptr) == name:
            return node
        node = o.r32(node + 0xC)
    return None


def u16(o, addr):
    return struct.unpack("<H", o.u.mem_read(addr, 2))[0]


def image_info(o, name):
    node = find_node(o, name)
    if node is None:
        return None
    img = o.r32(node + 0x34)
    buf = o.r32(img + oc.BUF)
    w = o.i32(img + oc.W)
    h = o.i32(img + oc.H)
    mask_ptr = o.r32(img + oc.MASK)
    return {
        "exists": True,
        "z": o.i64(node + 0x28),
        "w": w,
        "h": h,
        "pixels": [list(o.u.mem_read(buf + i * 4, 4)) for i in range(min(w * h, 16))],
        "live_e": o.u.mem_read(img + oc.E, 1)[0],
        "live_a": u16(o, img + oc.ALPHA),
        "pending_e": o.u.mem_read(img + oc.PEND_E, 1)[0],
        "pending_e_flag": o.u.mem_read(img + oc.PEND_E_FLAG, 1)[0],
        "pending_a": u16(o, img + oc.PEND_A),
        "pending_a_flag": o.u.mem_read(img + oc.PEND_A_FLAG, 1)[0],
        "t": u16(o, img + T_OFF),
        "ta": u16(o, img + TA_OFF),
        "mode": o.u.mem_read(img + oc.MODE, 1)[0],
        "flag7e": o.u.mem_read(img + oc.FLAG, 1)[0],
        "mask": o.cstr(mask_ptr) if mask_ptr else None,
        "refcount": o.i64(img + 0x50),
    }


def absent(o):
    return {"exists": False, "layer_count": len(o.layers()) - 1}


def run_case(o, name, args):
    ret, errors = o.run(name, args)
    return ret, errors


def case_create():
    out = {}
    o = make_oracle()
    ret, err = run_case(
        o,
        "CG",
        [(0, "A"), (29, "img"), (5, 7), (1, 1), (2, 128)],
    )
    out["file_creates_layer"] = {
        "ret": ret,
        "errors": err,
        "loader_calls": list(o.calls),
        "layer": image_info(o, "A"),
    }
    o = make_oracle()
    ret, err = run_case(o, "CG", [(0, "A"), (29, "img")])
    out["file_missing_z"] = {
        "ret": ret,
        "errors": err,
        "loader_calls": list(o.calls),
        "layer": absent(o),
    }
    for key, extra in (
        ("no_file_no_rid_a0", [(2, 0)]),
        ("no_file_no_rid_a0_z1", [(2, 0), (5, 1)]),
        ("no_file_no_rid_z1", [(5, 1)]),
    ):
        o = make_oracle()
        ret, err = run_case(o, "CG", [(0, "missing")] + extra)
        out[key] = {
            "ret": ret,
            "errors": err,
            "loader_calls": list(o.calls),
            "layer": absent(o),
        }
    o = make_oracle()
    ret, err = run_case(o, "CG", [(0, "A"), (29, ""), (5, 1), (1, 1)])
    out["empty_file"] = {
        "ret": ret,
        "errors": err,
        "loader_calls": list(o.calls),
        "layer": image_info(o, "A"),
    }
    return out


def case_file_rebind():
    o = make_oracle()
    run_case(o, "CG", [(0, "A"), (29, "img"), (5, 1), (1, 1)])
    run_case(o, "CG", [(0, "A"), (1, 0), (2, 128)])
    before = image_info(o, "A")
    ret, err = run_case(o, "CG", [(0, "A"), (29, "other")])
    after = image_info(o, "A")
    return {
        "before": before,
        "after": after,
        "ret": ret,
        "errors": err,
        "loader_calls": list(o.calls),
        "pending_preserved": (
            before["pending_e"] == after["pending_e"]
            and before["pending_e_flag"] == after["pending_e_flag"]
            and before["pending_a"] == after["pending_a"]
            and before["pending_a_flag"] == after["pending_a_flag"]
        ),
    }


def case_rid():
    o = make_oracle()
    run_case(o, "CG", [(0, "A"), (29, "img"), (5, 1), (1, 1)])
    a_node = find_node(o, "A")
    a_img = o.r32(a_node + 0x34)
    ret, err = run_case(o, "CG", [(0, "B"), (30, "A"), (5, 2), (1, 1)])
    b_node = find_node(o, "B")
    b_img = o.r32(b_node + 0x34) if b_node else 0
    return {
        "ret": ret,
        "errors": err,
        "loader_calls": list(o.calls),
        "a": image_info(o, "A"),
        "b": image_info(o, "B"),
        "same_image_object": bool(a_img and a_img == b_img),
        "same_buffer": (
            o.r32(a_img + oc.BUF) == o.r32(b_img + oc.BUF) if b_img else False
        ),
    }


def case_alpha_operators():
    out = {"operators": {}}
    for op in range(5):
        o = make_oracle()
        run_case(o, "CG", [(0, "A"), (29, "img"), (5, 1), (1, 1)])
        img = o.r32(find_node(o, "A") + 0x34)
        o.u.mem_write(img + oc.ALPHA, struct.pack("<H", 200))
        o.u.mem_write(img + oc.PEND_A, struct.pack("<H", 0))
        o.u.mem_write(img + oc.PEND_A_FLAG, b"\0")
        ret, err = run_case(o, "CG", [(0, "A"), (2, 30, op)])
        info = image_info(o, "A")
        out["operators"][f"op_{op}"] = {
            "ret": ret,
            "errors": err,
            "operator": op,
            "rhs": 30,
            "live_a": info["live_a"],
            "pending_a": info["pending_a"],
            "pending_a_flag": info["pending_a_flag"],
        }
    o = make_oracle()
    run_case(o, "CG", [(0, "A"), (29, "img"), (5, 1), (1, 1)])
    img = o.r32(find_node(o, "A") + 0x34)
    o.u.mem_write(img + oc.ALPHA, struct.pack("<H", 200))
    run_case(o, "CG", [(0, "A"), (2, 77)])
    ret, err = run_case(o, "CG", [(0, "A"), (2, 0, 4)])
    info = image_info(o, "A")
    out["divide_by_zero"] = {
        "ret": ret,
        "errors": err,
        "pending_a": info["pending_a"],
        "pending_a_flag": info["pending_a_flag"],
    }
    return out


def case_alpha_record_bytes():
    o = make_oracle()
    run_case(o, "CG", [(0, "A"), (29, "img"), (5, 1), (1, 1)])
    img = o.r32(find_node(o, "A") + 0x34)
    out = {}
    handler = HANDLERS["CG"][1]
    cmd_id = HANDLERS["CG"][0]
    id_raw = dec.str_literal(b"A")

    def raw_a(value, typ, op):
        raw = dec.PUSH_I64 + struct.pack("<q", value)
        o.errors = []
        ret = o.run_handler(
            handler,
            cmd_id,
            [(0, id_raw, 0, 1), (2, raw, op, typ)],
            kw_types={0: 1},
        )
        return (
            ret,
            list(o.errors),
            struct.unpack("<H", o.u.mem_read(img + oc.PEND_A, 2))[0],
        )

    for label, value, typ, op in (
        ("int_type0_assign", 30, 0, 0),
        ("int_type0_add", 30, 0, 1),
        ("float_type2_assign", 30.7, 2, 0),
    ):
        if isinstance(value, float):
            raw = b"\x46\x08\x00" + struct.pack("<d", value)
            o.u.mem_write(img + oc.ALPHA, struct.pack("<H", 200))
            o.errors = []
            ret = o.run_handler(
                handler,
                cmd_id,
                [(0, id_raw, 0, 1), (2, raw, op, typ)],
                kw_types={0: 1},
            )
            errors = list(o.errors)
            pend = struct.unpack("<H", o.u.mem_read(img + oc.PEND_A, 2))[0]
        else:
            o.u.mem_write(img + oc.ALPHA, struct.pack("<H", 200))
            ret, errors, pend = raw_a(value, typ, op)
        out[label] = {
            "ret": ret,
            "errors": errors,
            "record_type": typ,
            "operator": op,
            "type_word": (op << 8) | typ,
            "pending_a": pend,
        }
    return out


def case_mask_properties():
    o = make_oracle()
    ret, err = run_case(
        o,
        "CG",
        [(0, "A"), (29, "img"), (5, 1), (1, 1), (33, 128), (34, "M"), (35, 64)],
    )
    info = image_info(o, "A")
    return {
        "ret": ret,
        "errors": err,
        "loader_calls": list(o.calls),
        "layer": info,
        "mask_properties": {
            "t": info["t"],
            "ta": info["ta"],
            "tid": info["mask"],
        },
    }


def main():
    out = {
        "creation": case_create(),
        "file_rebind": case_file_rebind(),
        "rid": case_rid(),
        "alpha_operators": case_alpha_operators(),
        "alpha_record_bytes": case_alpha_record_bytes(),
        "mask_properties": case_mask_properties(),
    }
    dst = EVIDENCE_ROOT / f"p3_cg_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
        f.write("\n")
    print(json.dumps(out, indent=2))
    if GAME:
        write_diff(
            "p3_cg_vectors",
            out,
            {
                "cg": game_map.game_function(0x42041C),
                "lookup": game_map.game_function(0x422B61),
            },
        )
    print(f"p3 CG vectors -> {dst}")


if __name__ == "__main__":
    main()
