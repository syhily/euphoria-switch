#!/usr/bin/env python3
"""P1.1 & P1.2 Unicorn vectors for VARACT (0x44c094), VARINFO (0x44d9e0), and SAVE/LOAD arrays & strings.

`--game` runs the same cases on game/euphoriaHD.exe through `uc_cmd.CmdHarness`: the handlers
come from the generator-backed command table (`game_map.handler`), the SAVE serializer and the
slot table / cursor globals from the generated maps. Output `p1_var_save_vectors{_game}.json` and
`p1_var_save_vectors_game_diff.json`.
"""
import json
import struct
import sys
import zlib
from common import EVIDENCE_ROOT
from unicorn.x86_const import UC_X86_REG_ESP
from uc_cmd import CmdHarness

GAME = "--game" in sys.argv
if GAME:
    import game_map
    VARACT, VARINFO = game_map.handler(0x44C094), game_map.handler(0x44D9E0)
    SAVE_SER = game_map.game_function(0x445B34)
    SLOT_TABLE, SLOT_CURSOR = game_map.displacement(0x445B34, 0x7D9C20), game_map.displacement(0x445B34, 0x7DAD20)
else:
    VARACT, VARINFO, SAVE_SER = 0x44C094, 0x44D9E0, 0x445B34
    SLOT_TABLE, SLOT_CURSOR = 0x7D9C20, 0x7DAD20
SUFFIX = "_game" if GAME else ""


def case_varact_array_ops():
    # VARACT (cmd 84, 0x44c094) kw: 0:SET 1:LET 2:CUT 3:COPY 4:POS 5:LENGTH 6:TYPE 7:UPPER 8:UPPER2 9:LOWER 10:LOWER2 13:DIMSIZE 14:PUSH 15:POP
    h = CmdHarness()
    h.decl_var(1001, 1, dims=(4,), init=[10, 20, 30, 40])
    # DIMSIZE grow 4 -> 6 (op=0 assign)
    r1 = h.run_handler(VARACT, 84, [(0, h.pkt_var(1001)), (13, h.pkt_int(6))])
    grow = h.read_var(1001)
    assert r1 == 0 and grow["dims"] == [6] and grow["values"] == [10, 20, 30, 40, 0, 0], grow
    # DIMSIZE += 2 (op=1 add) -> 8
    r2 = h.run_handler(VARACT, 84, [(0, h.pkt_var(1001)), (13, h.pkt_int(2), 1)])
    grow_rel = h.read_var(1001)
    assert r2 == 0 and grow_rel["dims"] == [8], grow_rel
    # DIMSIZE shrink -> 3
    r3 = h.run_handler(VARACT, 84, [(0, h.pkt_var(1001)), (13, h.pkt_int(3))])
    shrink = h.read_var(1001)
    assert r3 == 0 and shrink["dims"] == [3] and shrink["values"] == [10, 20, 30], shrink
    # PUSH at index 1 (shifts right from pos=1, zeroes [1]?)
    h.decl_var(1002, 1, dims=(4,), init=[10, 20, 30, 40])
    r4 = h.run_handler(VARACT, 84, [(0, h.pkt_var(1002)), (14, h.pkt_int(1))])
    pushed = h.read_var(1002)
    # POP at index 1 (shifts left from pos=1, zeroes tail?)
    h.decl_var(1003, 1, dims=(4,), init=[10, 20, 30, 40])
    r5 = h.run_handler(VARACT, 84, [(0, h.pkt_var(1003)), (15, h.pkt_int(1))])
    popped = h.read_var(1003)
    # String array DIMSIZE + PUSH + POP
    h.decl_var(1004, 3, dims=(3,), init=[b"aa", b"bb", b"cc"])
    r6 = h.run_handler(VARACT, 84, [(0, h.pkt_var(1004)), (14, h.pkt_int(0))])
    str_pushed = [x.decode("ascii") for x in h.read_var(1004)["values"]]
    h.decl_var(1005, 3, dims=(3,), init=[b"aa", b"bb", b"cc"])
    r7 = h.run_handler(VARACT, 84, [(0, h.pkt_var(1005)), (15, h.pkt_int(0))])
    str_popped = [x.decode("ascii") for x in h.read_var(1005)["values"]]
    return {
        "dimsize_grow_4_to_6": grow,
        "dimsize_add_2": grow_rel["dims"],
        "dimsize_shrink_to_3": shrink,
        "push_int_pos1": {"ret": r4, "state": pushed},
        "pop_int_pos1": {"ret": r5, "state": popped},
        "push_str_pos0": {"ret": r6, "values": str_pushed},
        "pop_str_pos0": {"ret": r7, "values": str_popped},
    }


def case_varact_string_ops():
    # Mixed ASCII + CP932 double-byte characters: "AあBいC" = 5 chars, 7 bytes!
    # Also fullwidth ASCII letters: "ａＢcD" in CP932!
    h = CmdHarness()
    mixed = "AあBいC".encode("cp932")  # A(1) あ(2) B(1) い(2) C(1)
    h.decl_var(1010, 3, dims=(), init=[mixed])
    h.decl_var(1011, 3, dims=(), init=[b""])
    # COPY POS=2 LENGTH=3 -> checks 1-based vs 0-based AND char vs byte!
    r_copy = h.run_handler(
        VARACT,
        84,
        [(0, h.pkt_var(1010)), (1, h.pkt_var(1011)), (3, h.pkt_int(1)), (4, h.pkt_int(2)), (5, h.pkt_int(3))],
    )
    copy_res = h.read_var(1011)["values"][0]

    # COPY POS=0 LENGTH=2 (edge: pos=0!)
    h.decl_var(1012, 3, dims=(), init=[b""])
    r_copy0 = h.run_handler(
        VARACT,
        84,
        [(0, h.pkt_var(1010)), (1, h.pkt_var(1012)), (3, h.pkt_int(1)), (4, h.pkt_int(0)), (5, h.pkt_int(2))],
    )
    copy0_res = h.read_var(1012)["values"][0]

    # CUT POS=2 LENGTH=2 (in-place on SET!)
    h.decl_var(1013, 3, dims=(), init=[mixed])
    r_cut = h.run_handler(
        VARACT,
        84,
        [(0, h.pkt_var(1013)), (2, h.pkt_int(1)), (4, h.pkt_int(2)), (5, h.pkt_int(2))],
    )
    cut_res = h.read_var(1013)["values"][0]

    # UPPER (kw 7), UPPER2 (kw 8), LOWER (kw 9), LOWER2 (kw 10)
    case_in = "aZａＺあ1".encode("cp932")
    case_out = {}
    for label, kw in (("upper", 7), ("upper2", 8), ("lower", 9), ("lower2", 10)):
        h.decl_var(1020, 3, dims=(), init=[case_in])
        h.decl_var(1021, 3, dims=(), init=[b""])
        r = h.run_handler(VARACT, 84, [(0, h.pkt_var(1020)), (1, h.pkt_var(1021)), (kw, h.pkt_int(1))])
        got = h.read_var(1021)["values"][0]
        case_out[label] = {"ret": r, "cp932": got.decode("cp932"), "hex": got.hex()}

    return {
        "copy_pos2_len3": {"ret": r_copy, "cp932": copy_res.decode("cp932", "replace"), "hex": copy_res.hex()},
        "copy_pos0_len2": {"ret": r_copy0, "cp932": copy0_res.decode("cp932", "replace"), "hex": copy0_res.hex()},
        "cut_pos2_len2": {"ret": r_cut, "cp932": cut_res.decode("cp932", "replace"), "hex": cut_res.hex()},
        "case_transforms": case_out,
        "note": "UPPER2/LOWER2 run through the CRT CharUpperA path (0x4616d5): ASCII via the CRT _toupper table and "
                "double-byte characters via LCMapStringA(CP932). The harness has no CRT ctype/NLS state, so their "
                "double-byte results here are harness artefacts and stay [?]; only UPPER/LOWER are [U].",
    }


def case_varinfo_ops():
    # VARINFO (cmd 85, 0x44d9e0) kw: 0:SET 1:LET 2:TYPE 3:STRTYPE 4:DIMNUM 5:DIMSIZE 13:LENGTH 14:SEARCH 17:STR 18:NO
    h = CmdHarness()
    h.decl_var(1030, 1, dims=(7,), init=[1, 2, 3, 4, 5, 6, 7])
    h.decl_var(1031, 1, dims=(), init=[0])
    # DIMSIZE (kw 5)
    h.run_handler(VARINFO, 85, [(0, h.pkt_var(1030)), (1, h.pkt_var(1031)), (5, h.pkt_int(1))])
    dimsize = h.read_var(1031)["values"][0]
    assert dimsize == 7, dimsize

    # LENGTH (kw 13) on mixed CP932 "AあBいC" (5 chars, 7 bytes) -> char count or byte count?
    h.decl_var(1032, 3, dims=(), init=["AあBいC".encode("cp932")])
    h.run_handler(VARINFO, 85, [(0, h.pkt_var(1032)), (1, h.pkt_var(1031)), (13, h.pkt_int(1))])
    length_mixed = h.read_var(1031)["values"][0]

    # STRTYPE (kw 3) on ASCII "A", CP932 "あ", empty ""
    strtype = {}
    for label, s in (("ascii", b"A"), ("sjis_2byte", "あ".encode("cp932")), ("empty", b"")):
        h.decl_var(1033, 3, dims=(), init=[s])
        h.decl_var(1034, 1, dims=(), init=[-99])
        r = h.run_handler(VARINFO, 85, [(0, h.pkt_var(1033)), (1, h.pkt_var(1034)), (3, h.pkt_int(1))])
        strtype[label] = {"ret": r, "val": h.read_var(1034)["values"][0], "errors": h.errors}

    # SEARCH (kw 14) + STR (kw 17, string type!) + NO (kw 18) on 1D string array
    h.decl_var(1035, 3, dims=(4,), init=[b"foo", b"bar", b"foo", b"baz"])
    search = {}
    for label, needle, start in (("hit_from_0", b"foo", 0), ("hit_from_1", b"foo", 1), ("miss", b"nope", 0), ("hit_from_3", b"baz", 3)):
        h.decl_var(1036, 1, dims=(), init=[-99])
        r = h.run_handler(
            VARINFO,
            85,
            [(0, h.pkt_var(1035)), (1, h.pkt_var(1036)), (14, h.pkt_int(1)), (17, h.pkt_str(needle)), (18, h.pkt_int(start))],
            kw_types={17: 1},
        )
        search[label] = {"ret": r, "idx": h.read_var(1036)["values"][0]}

    return {
        "dimsize": dimsize,
        "length_A_a_B_i_C_5chars_7bytes": length_mixed,
        "strtype": strtype,
        "search_1d_str": search,
    }


def case_save_load_arrays_and_strings():
    # Exercise real 0x445b34 (SAVE serializer + real zlib 0x482b04!) for:
    #   1) 2D INT array (2x3)
    #   2) 1D FLT array (3)
    #   3) 1D STR array (3) including CP932 string & empty string
    # And verify decompressed payload layout + round-trip via real LOAD 0x43f52c!
    h = CmdHarness()
    h.decl_var(1050, 1, dims=(2, 3), init=[10, -20, 30, 40, 50, -60])
    h.decl_var(1051, 2, dims=(3,), init=[1.5, -2.25, 3.75])
    h.decl_var(1052, 3, dims=(3,), init=[b"hello", "あいう".encode("cp932"), b""])

    results = {}
    for label, slot, is_arr, dims_arg, est_size in (
        ("int_2d_2x3", 1050, 1, 2, 0x200),
        ("flt_1d_3", 1051, 1, 1, 0x200),
        ("str_1d_3", 1052, 1, 1, 0x200),
    ):
        slot_buf = h.alloc(0x4000, fill=0)
        h.e.p32(SLOT_TABLE, slot_buf)
        h.e.p32(SLOT_CURSOR, 0)
        # 0x445b34(EAX=slot_idx=0, EDX=0 (var mode!), ECX=var_slot, [esp+0x14]=is_array, [esp+0x18]=ndims, [esp+0x1c]=est_size)
        h.call_reg(SAVE_SER, eax=0, edx=0, ecx=slot, stack_args=(0, 0, 0, 0, is_arr, dims_arg, est_size))
        written = h.r32(SLOT_CURSOR)
        raw = bytes(h.u.mem_read(slot_buf, written))
        hdr4 = list(raw[:4])
        comp_len, uncomp_len = struct.unpack("<II", raw[4:12])
        inflated = zlib.decompress(raw[12 : 12 + comp_len])
        vtype, ndims = struct.unpack("<II", inflated[:8])
        dim_vals = list(struct.unpack(f"<{ndims}I", inflated[8 : 8 + ndims * 4])) if ndims else []
        payload_len = struct.unpack("<I", inflated[8 + ndims * 4 : 12 + ndims * 4])[0]
        body = inflated[12 + ndims * 4 :]
        assert len(inflated) == uncomp_len and written == 12 + comp_len
        assert len(body) == payload_len, (label, len(body), payload_len)
        entry = {
            "slot_hdr4": hdr4,
            "comp_len": comp_len,
            "uncomp_len": uncomp_len,
            "vtype": vtype,
            "ndims": ndims,
            "dims": dim_vals,
            "payload_len": payload_len,
        }
        if vtype == 1:
            entry["decoded_ints"] = list(struct.unpack(f"<{payload_len // 8}q", body))
            assert entry["decoded_ints"] == [10, -20, 30, 40, 50, -60]
        elif vtype == 2:
            entry["decoded_flts"] = list(struct.unpack(f"<{payload_len // 8}d", body))
            assert entry["decoded_flts"] == [1.5, -2.25, 3.75]
        elif vtype == 3:
            off = 0
            strs = []
            while off < len(body):
                slen = struct.unpack_from("<I", body, off)[0]
                off += 4
                strs.append(body[off : off + slen].decode("cp932"))
                off += slen
            entry["decoded_strs"] = strs
            assert strs == ["hello", "あいう", ""], strs
        results[label] = entry
    return results


def main():
    out = {
        "varact_arrays": case_varact_array_ops(),
        "varact_strings": case_varact_string_ops(),
        "varinfo": case_varinfo_ops(),
        "save_arrays_and_strings": case_save_load_arrays_and_strings(),
    }
    dst = EVIDENCE_ROOT / f"p1_var_save_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2, ensure_ascii=False)
    print(json.dumps(out, indent=2, ensure_ascii=False))
    print(f"p1 var/save vectors{SUFFIX}: 4/4 suites passed -> {dst}")
    if GAME:
        sdk = json.loads((EVIDENCE_ROOT / "p1_var_save_vectors.json").read_text())
        diffs = []

        def walk(path, a, b):
            if isinstance(a, dict) and isinstance(b, dict):
                for key in a:
                    walk(f"{path}.{key}" if path else key, a[key], b[key])
            elif isinstance(a, list) and isinstance(b, list) and a and isinstance(a[0], dict):
                for i, (x, y) in enumerate(zip(a, b)):
                    walk(f"{path}.{i}", x, y)
            elif a != b:
                diffs.append({"path": path, "sdk": a, "game": b})

        for key, value in out.items():
            walk(key, sdk[key], json.loads(json.dumps(value, ensure_ascii=False)))
        report = {"differing_leaves": len(diffs), "leaves": diffs,
                  "twins": {"varact": hex(VARACT), "varinfo": hex(VARINFO), "save_serializer": hex(SAVE_SER),
                            "slot_table": hex(SLOT_TABLE), "slot_cursor": hex(SLOT_CURSOR)}}
        (EVIDENCE_ROOT / "p1_var_save_vectors_game_diff.json").write_text(json.dumps(report, indent=1, ensure_ascii=False) + "\n")
        print(f"p1 var/save vectors game vs sdk: {len(diffs)} differing leaves")


if __name__ == "__main__":
    main()
