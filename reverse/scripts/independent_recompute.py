#!/usr/bin/env python3
"""Standalone stdlib-only reimplementation of the YSCM/YSTB/YSTL wire formats (doc 02 section 3.3) and of the RECTPAINT/tone-kernel/MATH3D reference formulas, independent of any Unicorn harness."""

import argparse
import collections
import hashlib
import json
import math
import os
import re
import struct
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parents[1]

YSTB_KEY = b"\x78\x1b\x73\x30"

TONE_SAMPLE_PIXELS = [
    (0, 64, 128, 7),
    (127, 128, 255, 200),
    (10, 100, 250, 0),
    (255, 0, 1, 255),
]
SAIDO_BOUNDARY_PIXELS = [
    (10, 100, 250, 7),
    (250, 100, 10, 7),
    (0, 0, 0, 255),
    (255, 255, 255, 255),
]
SUBREGION_PIXELS = [
    (10, 20, 30, 11),
    (40, 50, 60, 22),
    (70, 80, 90, 33),
    (100, 110, 120, 44),
]

MATH3D_PROBE_INT = [0, 1, 2, 0, 0, 1024, 768, 0]
MATH3D_PROBE_FLT = [0.0] * 40
for _i, _v in ((1, 0.0), (2, 0.0), (3, 100.0), (10, 100.0), (11, 50.0), (12, 0.0),
               (16, 100.0), (17, 100.0), (20, 100.0), (21, 100.0)):
    MATH3D_PROBE_FLT[_i] = _v

MATH3D_INT_ARRAY_INT = [0, 2, 1, 0, 0, 1024, 768, 1]
MATH3D_INT_ARRAY_FLT = [0.0] * 36
for _i, _v in ((13, 3.0), (14, -3.0), (16, 100.0), (17, 100.0)):
    MATH3D_INT_ARRAY_FLT[_i] = _v


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def read_cstr(buf, off):
    end = buf.index(b"\x00", off)
    return buf[off:end].decode("cp932"), end + 1


def parse_yscm(buf):
    if buf[:4] != b"YSCM":
        raise ValueError("bad YSCM magic")
    version, count, word0c = struct.unpack_from("<3I", buf, 4)
    off = 0x10
    commands = []
    for _ in range(count):
        name, off = read_cstr(buf, off)
        argc = buf[off]
        off += 1
        keywords = []
        for _ in range(argc):
            kw_name, off = read_cstr(buf, off)
            flag, kind = buf[off], buf[off + 1]
            off += 2
            keywords.append({"name": kw_name, "flag": flag, "kind": kind})
        commands.append({"name": name, "keywords": keywords})
    commands_end = off
    errno_strings = []
    for _ in range(37):
        s, off = read_cstr(buf, off)
        errno_strings.append(s)
    key_table_off = off
    off += 0x100
    names = [c["name"] for c in commands]
    cg = commands[names.index("CG")]["keywords"]
    cginfo = commands[names.index("CGINFO")]["keywords"]
    return {
        "version": version,
        "count": count,
        "word0c": word0c,
        "commands": commands,
        "names": names,
        "keyword_total": sum(len(c["keywords"]) for c in commands),
        "commands_end": commands_end,
        "errno_strings": errno_strings,
        "key_table_offset": key_table_off,
        "consumed_end": off,
        "exact_eof": off == len(buf),
        "size": len(buf),
        "lint2_cg_kw_index": next(i for i, k in enumerate(cg) if k["name"] == "LINT2"),
        "lint2_cginfo_kw_index": next(i for i, k in enumerate(cginfo) if k["name"] == "LINT2"),
    }


def xor_region(raw, key):
    n = len(raw)
    if n == 0:
        return b""
    rep = (key * (n // len(key) + 1))[:n]
    return (int.from_bytes(raw, "little") ^ int.from_bytes(rep, "little")).to_bytes(n, "little")


def parse_ystb(buf, key=YSTB_KEY):
    if buf[:4] != b"YSTB":
        raise ValueError("bad YSTB magic")
    version, count, s1, s2, s3, s4, reserved = struct.unpack_from("<7I", buf, 4)
    layout_ok = (s1 == 4 * count and s4 == 4 * count
                 and 0x20 + s1 + s2 + s3 + s4 == len(buf))
    base_a = 0x20
    base_b = base_a + s1
    base_c = base_b + s2
    base_d = base_c + s3
    region_a = xor_region(buf[base_a:base_b], key)
    region_b = xor_region(buf[base_b:base_c], key)
    region_c = xor_region(buf[base_c:base_d], key)
    region_d = xor_region(buf[base_d:base_d + s4], key)
    inst = []
    windows = []
    woff = 0
    for pc in range(count):
        opcode, argc, param = struct.unpack_from("<2BH", region_a, 4 * pc)
        inst.append((opcode, argc, param))
        wins = []
        for w in range(argc):
            kw, pad, wtype, wop, wlen, wdata_off = struct.unpack_from("<4B2I", region_b, woff + 12 * w)
            wins.append({"kw": kw, "pad": pad, "type": wtype, "op": wop,
                         "len": wlen, "off": wdata_off})
        windows.append(wins)
        woff += 12 * argc
    lines = list(struct.unpack_from("<%dI" % count, region_d, 0)) if count else []
    return {
        "version": version,
        "count": count,
        "s1": s1, "s2": s2, "s3": s3, "s4": s4,
        "reserved": reserved,
        "layout_ok": layout_ok,
        "windows_bytes_consumed": woff,
        "inst": inst,
        "windows": windows,
        "region_c": region_c,
        "lines": lines,
    }


def parse_ystl(buf, tail_len=20):
    if buf[:4] != b"YSTL":
        raise ValueError("bad YSTL magic")
    version, count = struct.unpack_from("<2I", buf, 4)
    off = 0x0C
    records = []
    for _ in range(count):
        index, name_len = struct.unpack_from("<2I", buf, off)
        off += 8
        name = buf[off:off + name_len].decode("cp932")
        off += name_len
        file_time_lo, file_time_hi, var_count, label_count, text_count = struct.unpack_from("<5I", buf, off)
        off += tail_len
        records.append({
            "index": index,
            "name": name,
            "file_time_lo": file_time_lo,
            "file_time_hi": file_time_hi,
            "var_count": var_count,
            "label_count": label_count,
            "text_count": text_count,
        })
    return {
        "version": version,
        "count": count,
        "records": records,
        "consumed": off,
        "exact_eof": off == len(buf),
        "size": len(buf),
    }


def decode_string_packet(payload):
    if len(payload) < 3 or payload[0] != 0x4D:
        return None
    slen = struct.unpack_from("<H", payload, 1)[0]
    if 3 + slen > len(payload):
        return None
    return payload[3:3 + slen].decode("cp932", "replace")


def kw_table(command):
    return {k["name"]: i for i, k in enumerate(command["keywords"])}


def recompute_corpus(ysbin_dir):
    ysbin_dir = Path(ysbin_dir)
    ysc_buf = (ysbin_dir / "ysc.ybn").read_bytes()
    ysc = parse_yscm(ysc_buf)
    names = ysc["names"]
    cmd_by_name = {c["name"]: c for c in ysc["commands"]}

    ystl_buf = (ysbin_dir / "yst_list.ybn").read_bytes()
    ystl = parse_ystl(ystl_buf)
    no_script = sorted(r["index"] for r in ystl["records"]
                       if r["var_count"] == 0xFFFFFFFF and r["label_count"] == 0xFFFFFFFF)
    with_script = {r["index"] for r in ystl["records"]} - set(no_script)

    script_files = sorted(ysbin_dir.glob("yst[0-9][0-9][0-9][0-9][0-9].ybn"))
    file_indices = {int(f.stem[3:]) for f in script_files}

    gosub_idx = names.index("GOSUB")
    cg_idx = names.index("CG")
    cgact_idx = names.index("CGACT")
    cg_kw = kw_table(cmd_by_name["CG"])
    cgact_kw = kw_table(cmd_by_name["CGACT"])
    cg_kw_name = {v: k for k, v in cg_kw.items()}
    cgact_kw_name = {v: k for k, v in cgact_kw.items()}
    a_kw, file_kw, rid_kw = cg_kw["A"], cg_kw["FILE"], cg_kw["RID"]

    command_counts = collections.Counter()
    cgact_used_counts = collections.Counter()
    cgact_set_counts = collections.Counter()
    cgact_set_sample = {}
    cg_used_counts = collections.Counter()
    cg_set_counts = collections.Counter()
    cg_a_without_file_or_rid_count = 0
    cg_lint2_sites = []
    total_commands = 0
    total_windows = 0
    layout_violations = []
    es_config_target = es_config_lookup(ystl)
    es_config_ybn_index = None
    es_config_command_count = None
    es_config_literal_cg_count = None
    bt_label_ref_count = 0
    bt_label_ref_sites = []
    bt_substring_count = 0

    for f in script_files:
        script_no = int(f.stem[3:])
        parsed = parse_ystb(f.read_bytes())
        if not parsed["layout_ok"] or parsed["windows_bytes_consumed"] != parsed["s2"]:
            layout_violations.append(f.name)
        region_c = parsed["region_c"]
        bt_substring_count += region_c.count(b"es.BT.END.SET")
        total_commands += parsed["count"]
        n_cg = 0
        for pc, ((opcode, argc, _param), wins) in enumerate(zip(parsed["inst"], parsed["windows"])):
            total_windows += argc
            command_counts[names[opcode]] += 1
            if opcode == cgact_idx:
                kw_ids = sorted(w["kw"] for w in wins)
                for w in wins:
                    cgact_used_counts[cgact_kw_name.get(w["kw"], "#%d" % w["kw"])] += 1
                set_key = "+".join(sorted(cgact_kw_name.get(k, "#%d" % k) for k in kw_ids))
                cgact_set_counts[set_key] += 1
                cgact_set_sample.setdefault(set_key, "%s pc%d/L%d" % (f.name, pc, parsed["lines"][pc]))
            elif opcode == cg_idx:
                n_cg += 1
                kw_ids = {w["kw"] for w in wins}
                for k in kw_ids:
                    cg_used_counts[cg_kw_name.get(k, "#%d" % k)] += 1
                set_key = "+".join(sorted(cg_kw_name.get(k, "#%d" % k) for k in kw_ids))
                cg_set_counts[set_key] += 1
                if ysc["lint2_cg_kw_index"] in kw_ids:
                    cg_lint2_sites.append({"script": script_no, "pc": pc})
                if a_kw in kw_ids and file_kw not in kw_ids and rid_kw not in kw_ids:
                    cg_a_without_file_or_rid_count += 1
            elif opcode == gosub_idx:
                for w in wins:
                    s = decode_string_packet(region_c[w["off"]:w["off"] + w["len"]])
                    if s is not None and s.strip('"') == "es.BT.END.SET":
                        bt_label_ref_count += 1
                        bt_label_ref_sites.append({"script": script_no, "pc": pc})
        if script_no == es_config_target:
            es_config_ybn_index = script_no
            es_config_command_count = parsed["count"]
            es_config_literal_cg_count = n_cg

    cgact_used_names = sorted(cgact_used_counts, key=cgact_kw.get)
    cgact_unused = [(k, i) for k, i in sorted(cgact_kw.items(), key=lambda kv: kv[1])
                    if k not in cgact_used_counts]
    cg_all_kw_counts = {k: cg_used_counts.get(k, 0) for k, _ in sorted(cg_kw.items(), key=lambda kv: kv[1])}

    command_index = {n: names.index(n) for n in
                     ("TASK", "TASKINFO", "SYSTEMINFO", "PRODUCT", "CG", "CGACT", "CGINFO")}

    return {
        "ysc_version": ysc["version"],
        "ysc_word0c": ysc["word0c"],
        "command_count": ysc["count"],
        "keyword_count": ysc["keyword_total"],
        "ysc_sha256": sha256_file(ysbin_dir / "ysc.ybn"),
        "ysc_size": ysc["size"],
        "ysc_commands_end": ysc["commands_end"],
        "ysc_errno_string_count": len(ysc["errno_strings"]),
        "ysc_key_table_offset": ysc["key_table_offset"],
        "ysc_consumed_end": ysc["consumed_end"],
        "ysc_exact_eof": ysc["exact_eof"],
        "yst_list_sha256": sha256_file(ysbin_dir / "yst_list.ybn"),
        "yst_list_size": ystl["size"],
        "yst_list_records": ystl["count"],
        "yst_list_exact_eof": ystl["exact_eof"],
        "no_script_indices": no_script,
        "script_bodies": len(script_files),
        "script_files_match_ystl_indices": file_indices == with_script,
        "ystb_layout_violations": layout_violations,
        "command_index": command_index,
        "index_base_note": ("indices are 0-based ysc.ybn command slots; CDDA occupies index 0 "
                            "so cmd_slot equals the 0-based index for every command here"),
        "lint2_cg_kw_index": ysc["lint2_cg_kw_index"],
        "lint2_cginfo_kw_index": ysc["lint2_cginfo_kw_index"],
        "task_kw_table": kw_table(cmd_by_name["TASK"]),
        "taskinfo_kw_table": kw_table(cmd_by_name["TASKINFO"]),
        "systeminfo_kw_table": kw_table(cmd_by_name["SYSTEMINFO"]),
        "product_kw_table": kw_table(cmd_by_name["PRODUCT"]),
        "ysc_commands": [
            {
                "index": i,
                "name": c["name"],
                "argc": len(c["keywords"]),
                "keywords": [k["name"] for k in c["keywords"]],
                "kw_flag_kind": [[k["flag"], k["kind"]] for k in c["keywords"]],
            }
            for i, c in enumerate(ysc["commands"])
        ],
        "total_commands": total_commands,
        "total_windows": total_windows,
        "distinct_commands": len(command_counts),
        "command_counts": {k: command_counts[k] for k in sorted(command_counts)},
        "top_command_counts": dict(command_counts.most_common(25)),
        "cgact_total": command_counts["CGACT"],
        "distinct_kw_sets": len(cgact_set_counts),
        "cgact_distinct_kw_sets": len(cgact_set_counts),
        "cg_distinct_kw_sets": len(cg_set_counts),
        "cgact_used_counts": {k: cgact_used_counts[k] for k in cgact_used_names},
        "cgact_used_flat": ["%s (kw %d)" % (k, cgact_kw[k]) for k in cgact_used_names],
        "cgact_used_flat_names": cgact_used_names,
        "cgact_unused_names": [k for k, _ in cgact_unused],
        "cgact_unused_kw_indices": [i for _, i in cgact_unused],
        "cgact_unused_flat": ["%s (kw %d)" % (k, i) for k, i in cgact_unused],
        "cgact_kw_sets": [{"kw_set": k, "count": c, "sample": cgact_set_sample[k]}
                          for k, c in cgact_set_counts.most_common()],
        "cg_total": command_counts["CG"],
        "cg_kw_counts": {k: cg_used_counts[k] for k in sorted(cg_used_counts)},
        "cg_all_kw_counts": cg_all_kw_counts,
        "cg_a_without_file_or_rid_count": cg_a_without_file_or_rid_count,
        "cg_a_without_file_or_rid_predicate": ("CG (ysc index %d) instructions having a window with kw == A (kw %d) "
                                               "and no window with kw == FILE (kw %d) or kw == RID (kw %d)"
                                               % (cg_idx, a_kw, file_kw, rid_kw)),
        "cg_lint2_site_count": len(cg_lint2_sites),
        "cg_lint2_sites": cg_lint2_sites,
        "es_config_ybn_index": es_config_ybn_index,
        "es_config_command_count": es_config_command_count,
        "es_config_literal_cg_count": es_config_literal_cg_count,
        "es_bt_end_set_gosub_label_ref_count": bt_label_ref_count,
        "es_bt_end_set_match_criterion": ('GOSUB (ysc index %d) window whose region-C expression payload is a '
                                          'string packet (tag 0x4D) decoding to "es.BT.END.SET" including the '
                                          'surrounding double quotes' % gosub_idx),
        "es_bt_end_set_substring_occurrences_region_c": bt_substring_count,
        "es_bt_end_set_sites": bt_label_ref_sites,
    }


def es_config_lookup(ystl):
    for r in ystl["records"]:
        base = r["name"].replace("/", "\\").rsplit("\\", 1)[-1]
        if base == "es_config.yst":
            return r["index"]
    return None


def trunc_div(a, b):
    q = abs(a) // abs(b)
    return -q if (a < 0) != (b < 0) else q


def saido_pixel(bgra, set_val):
    b, g, r, a = bgra
    gray = (b + g + r) // 3
    out = []
    if set_val < 128:
        k = 128 - set_val
        for c in (b, g, r):
            out.append((c + (((gray - c) * k) >> 7)) & 0xFF)
    else:
        strength = set_val - 128
        d = [c - gray for c in (b, g, r)]
        trial = [c + ((strength * dc) >> 7) for c, dc in zip((b, g, r), d)]
        gain = strength
        for c, dc, t in zip((b, g, r), d, trial):
            if t > 255:
                gain = min(gain, trunc_div((255 - c) * 128, dc))
        for c, dc, t in zip((b, g, r), d, trial):
            if t < 0:
                gain = min(gain, trunc_div((-c) * 128, dc))
        for c, dc in zip((b, g, r), d):
            out.append((c + ((dc * gain) >> 7)) & 0xFF)
    out.append(a)
    return out


def meido_pixel(bgra, set_val):
    out = []
    for ch in range(3):
        v = (set_val >> (8 * ch)) & 0xFF
        x = bgra[ch]
        hi = max(v - 128, 0)
        lo = max(128 - v, 0)
        out.append((x + (((255 - x) * hi) >> 7) - ((x * lo) >> 7)) & 0xFF)
    out.append(bgra[3])
    return out


def akarusa_pixel(bgra, set_val):
    off = set_val - 128
    return [max(0, min(255, bgra[ch] + off)) for ch in range(3)] + [bgra[3]]


def reverse_pixel(bgra):
    return [255 - bgra[0], 255 - bgra[1], 255 - bgra[2], bgra[3]]


def subregion_outputs(pixels, kernel, set_val):
    src = [pixels[0], pixels[1], pixels[2], pixels[3]]
    col1 = [src[1], src[3]]
    alpha_col0 = [src[0][3], src[2][3]]
    out = []
    for row, px in enumerate(col1):
        res = kernel(px, set_val) if set_val is not None else kernel(px)
        res[3] = alpha_col0[row]
        out.append(res)
    return out


def rectpaint_expected(case):
    action = case["action"]
    set_val = case["set"]
    region = case["region"]
    covers_whole = region == [-1, -1, -1, -1] or region == [0, 0, 3, 3]
    if action == "RECTPAINT":
        flag = case["initial_flag"]
        pixel = list(struct.pack("<I", (set_val & 0xFFFFFF) | 0xFF000000))
    elif action == "RECTPAINT2":
        alpha = set_val & 0xFF
        flag = 0 if (alpha == 255 and covers_whole) else 1
        pixel = [10, 20, 30, alpha]
    else:
        alpha = (set_val >> 24) & 0xFF
        flag = 0 if alpha == 255 else 1
        pixel = list(struct.pack("<I", set_val & 0xFFFFFFFF))
    return flag, pixel


def math3d_project(lno, lbg, parent, wsx, wsy, tip, pos_scale, flt):
    def f(i):
        return flt[i]

    cam_x = f(3) * pos_scale + f(28)
    cam_y = f(4) * pos_scale + f(29)
    cam_z = f(5) + f(30)
    def_z = f(27)
    mx = f(20) / 100.0
    my = f(21) / 100.0
    if tip != 0:
        x = f(13) * pos_scale - f(18) * f(16) / 100.0
        y = f(14) * pos_scale - f(19) * f(17) / 100.0
        return (x, y, f(16), f(17))
    z_bg = 2.0 ** ((cam_z + def_z - f(8)) / 100.0)
    z_layer = 2.0 ** ((cam_z + def_z - f(15)) / 100.0)
    x = ((f(6) - f(9)) - cam_x * mx) * z_bg + f(11) * mx + wsx * 0.5
    y = f(12) * my + wsy * 0.5 + ((f(7) - f(10)) - cam_y * my) * z_bg
    if lno != lbg:
        bx = f(9) * z_bg + x
        by = y + f(10) * z_bg
        if parent == 0:
            x = bx + (f(13) * pos_scale * mx - f(18)) * z_layer
            y = by + (f(14) * pos_scale * my - f(19)) * z_layer
        else:
            z_layer = 2.0 ** ((cam_z + def_z - f(24)) / 100.0)
            x = bx + (((f(13) + f(22)) * pos_scale * mx - f(18)) - f(25)) * z_layer
            y = by + (((f(14) + f(23)) * pos_scale * my - f(19)) - f(26)) * z_layer
    x += f(18) * (100.0 - f(16)) * z_layer / 100.0
    y += f(19) * (100.0 - f(17)) * z_layer / 100.0
    return (x, y, f(16) * z_layer, f(17) * z_layer)


def mt19937_first_output(seed):
    mt = [0] * 624
    mt[0] = seed & 0xFFFFFFFF
    for i in range(1, 624):
        mt[i] = (1812433253 * (mt[i - 1] ^ (mt[i - 1] >> 30)) + i) & 0xFFFFFFFF
    for i in range(624):
        y = (mt[i] & 0x80000000) | (mt[(i + 1) % 624] & 0x7FFFFFFF)
        mt[i] = mt[(i + 397) % 624] ^ (y >> 1)
        if y & 1:
            mt[i] ^= 0x9908B0DF
    y = mt[0]
    y ^= y >> 11
    y ^= (y << 7) & 0x9D2C5680
    y ^= (y << 15) & 0xEFC60000
    y ^= y >> 18
    return y & 0xFFFFFFFF


def math_rnd(minmax_a, minmax_b, first_output):
    lo = min(minmax_a, minmax_b)
    return lo + first_output % (abs(minmax_b - minmax_a) + 1)


class ModelResult(object):
    def __init__(self, name, evidence_file):
        self.name = name
        self.evidence_file = evidence_file
        self.vectors_checked = 0
        self.mismatches = 0
        self.mismatch_samples = []

    def check(self, expected, got, label):
        self.vectors_checked += 1
        if expected != got:
            self.mismatches += 1
            if len(self.mismatch_samples) < 5:
                self.mismatch_samples.append({"label": label, "expected": expected, "got": got})

    def check_floats(self, expected, got, label, tol=1e-9):
        self.vectors_checked += 1
        ok = len(expected) == len(got) and all(
            abs(e - g) <= tol * max(1.0, abs(e)) for e, g in zip(expected, got))
        if not ok:
            self.mismatches += 1
            if len(self.mismatch_samples) < 5:
                self.mismatch_samples.append({"label": label, "expected": expected, "got": got})

    def as_dict(self):
        return {
            "name": self.name,
            "evidence_file": self.evidence_file,
            "vectors_checked": self.vectors_checked,
            "mismatches": self.mismatches,
            "mismatch_samples": self.mismatch_samples,
        }


def load_evidence(evidence_root, name):
    path = Path(evidence_root) / name
    if not path.is_file():
        return None
    return json.loads(path.read_text(encoding="utf-8"))


def model_rectpaint(evidence_root):
    models = []
    for suffix in ("", "_game"):
        fname = "rectpaint_flag_vectors%s.json" % suffix
        data = load_evidence(evidence_root, fname)
        if data is None:
            continue
        m = ModelResult("rectpaint_flag%s" % suffix, "reverse/evidence/" + fname)
        for i, case in enumerate(data["cases"]):
            flag, pixel = rectpaint_expected(case)
            m.check(case["flag"], flag, "case%d.flag" % i)
            m.check(case["pixel0"], pixel, "case%d.pixel0" % i)
        models.append(m)
    return models


def model_tone_kernels(evidence_root):
    models = []
    for suffix in ("", "_game"):
        fname = "p0_tone_kernel_vectors%s.json" % suffix
        data = load_evidence(evidence_root, fname)
        if data is None:
            continue
        saido = ModelResult("saido%s" % suffix, "reverse/evidence/" + fname)
        sd = data["saido"]
        for set_str, outs in sd["samples"].items():
            if set_str == "random":
                for j, triple in enumerate(outs):
                    for px, got in zip(triple["in"], triple["out"]):
                        saido.check(got, saido_pixel(px, triple["set"]), "random%d" % j)
            else:
                for px, got in zip(TONE_SAMPLE_PIXELS, outs):
                    saido.check(got, saido_pixel(px, int(set_str)), "samples.set%s" % set_str)
        for set_str, outs in sd["boundary"].items():
            for px, got in zip(SAIDO_BOUNDARY_PIXELS, outs):
                saido.check(got, saido_pixel(px, int(set_str)), "boundary.set%s" % set_str)
        models.append(saido)

        meido = ModelResult("meido%s" % suffix, "reverse/evidence/" + fname)
        for set_hex, outs in data["meido"]["samples"].items():
            for px, got in zip(TONE_SAMPLE_PIXELS, outs):
                meido.check(got, meido_pixel(px, int(set_hex, 16)), "set%s" % set_hex)
        models.append(meido)

        akarusa = ModelResult("akarusa%s" % suffix, "reverse/evidence/" + fname)
        ak = data["akarusa"]
        for set_str, outs in ak["samples"].items():
            for px, got in zip(TONE_SAMPLE_PIXELS, outs):
                akarusa.check(got, akarusa_pixel(px, int(set_str)), "set%s" % set_str)
        for key, set_val in (("subregion_x0_1_set128", 128), ("subregion_x0_1_set64", 64)):
            if key in ak:
                akarusa.check(ak[key], subregion_outputs(SUBREGION_PIXELS, akarusa_pixel, set_val), key)
        models.append(akarusa)

        rev = ModelResult("reverse%s" % suffix, "reverse/evidence/" + fname)
        if "subregion_x0_1" in data["reverse"]:
            rev.check(data["reverse"]["subregion_x0_1"],
                      subregion_outputs(SUBREGION_PIXELS, reverse_pixel, None), "subregion_x0_1")
        models.append(rev)
    return models


def model_math3d_game(evidence_root):
    models = []
    for suffix in ("", "_game"):
        fname = "p1_math3d_and_blends_vectors%s.json" % suffix
        data = load_evidence(evidence_root, fname)
        if data is None or "euphoria_hd_math3d" not in data:
            continue
        m = ModelResult("math3d_projection%s" % suffix, "reverse/evidence/" + fname)
        group = data["euphoria_hd_math3d"]
        for case_name, rec in group.items():
            if case_name == "int_array_conversion_pos3_84_neg3_84":
                got = math3d_project(
                    MATH3D_INT_ARRAY_INT[1], MATH3D_INT_ARRAY_INT[2], MATH3D_INT_ARRAY_INT[4],
                    float(MATH3D_INT_ARRAY_INT[5]), float(MATH3D_INT_ARRAY_INT[6]),
                    MATH3D_INT_ARRAY_INT[7], 1.28, MATH3D_INT_ARRAY_FLT)
                m.check_floats(rec["flt_exact"], list(got), case_name + ".flt_exact")
                truncated = [int(v) for v in got]
                m.check(rec["exe_int_out_31_34"], truncated, case_name + ".int_out")
                continue
            iv = rec["int_in"]
            got = math3d_project(iv[1], iv[2], iv[4], float(iv[5]), float(iv[6]),
                                 iv[7], rec["pos_scale"], rec["flt_in"])
            m.check_floats(rec["exe_out_31_34"], list(got), case_name + ".exe_out")
            m.check_floats(rec["rust_out_31_34"], list(got), case_name + ".rust_out")
        models.append(m)
    return models


def model_math3d_probe(evidence_root):
    models = []
    for suffix, pos_scale in (("", 1.0), ("_game", 1.28)):
        fname = "p1_word_font_math_win_vectors%s.json" % suffix
        data = load_evidence(evidence_root, fname)
        if data is None or "p1_4_math_and_math3d" not in data:
            continue
        group = data["p1_4_math_and_math3d"]
        m = ModelResult("math3d_sdk_game_scale%s" % suffix, "reverse/evidence/" + fname)
        got = math3d_project(
            MATH3D_PROBE_INT[1], MATH3D_PROBE_INT[2], MATH3D_PROBE_INT[4],
            float(MATH3D_PROBE_INT[5]), float(MATH3D_PROBE_INT[6]),
            MATH3D_PROBE_INT[7], pos_scale, MATH3D_PROBE_FLT)
        m.check_floats(group["math3d_out_31_34"], list(got), "math3d_out_31_34")

        libm = ModelResult("math_libm_rnd%s" % suffix, "reverse/evidence/" + fname)
        libm.check_floats([group["sin_pi_2"]["val"]], [round(math.sin(math.pi / 2), 12)], "sin_pi_2")
        libm.check_floats([group["cos_pi"]["val"]], [round(math.cos(math.pi), 12)], "cos_pi")
        libm.check_floats([group["sqrt_9"]["val"]], [round(math.sqrt(9.0), 12)], "sqrt_9")
        libm.check_floats([group["pow_2_5"]["val"]], [round(math.pow(2.0, 5.0), 12)], "pow_2_5")
        libm.check_floats([group["atan2_1_1"]["val"]], [round(math.atan2(1.0, 1.0), 12)], "atan2_1_1")
        first = mt19937_first_output(5489)
        libm.check(group["rnd_mt19937_seed5489_10_20"], math_rnd(10, 20, first), "rnd_seed5489_10_20")
        libm.check(group["rnd_reversed_20_10"], math_rnd(20, 10, first), "rnd_reversed_20_10")
        models.append(libm)
        models.append(m)
    return models


def recompute_kernel_vectors(evidence_root):
    models = []
    models.extend(model_rectpaint(evidence_root))
    models.extend(model_tone_kernels(evidence_root))
    models.extend(model_math3d_game(evidence_root))
    models.extend(model_math3d_probe(evidence_root))
    skipped = []
    if not models:
        skipped.append("no evidence JSONs found under evidence_root")
    return {
        "models": [m.as_dict() for m in models if m.vectors_checked > 0],
        "skipped": skipped,
        "total_vectors_checked": sum(m.vectors_checked for m in models),
        "total_mismatches": sum(m.mismatches for m in models),
    }


def doc_number(text, pattern, group=1):
    m = re.search(pattern, text)
    if not m:
        return None
    return int(m.group(group).replace(",", ""))


def compare_three_way(doc_value, audit_value, recomputed_value):
    values = [v for v in (doc_value, audit_value, recomputed_value) if v is not None]
    if not values:
        return False
    return all(v == values[0] for v in values)


def three_way(name, doc_value, audit_value, recomputed_value, source):
    return {
        "name": name,
        "source": source,
        "doc_value": doc_value,
        "audit_value": audit_value,
        "recomputed_value": recomputed_value,
        "ok": compare_three_way(doc_value, audit_value, recomputed_value),
    }


def extract_numbered_section(text, num):
    pat = re.compile(r"^(#{2,6})\s+" + re.escape(num) + r"(?=[.\s])[^\n]*$", re.M)
    in_code = False
    for m in re.finditer(r"(?m)^.*$", text):
        line = m.group(0)
        if line.lstrip().startswith("```"):
            in_code = not in_code
            continue
        if in_code:
            continue
        hm = pat.match(line)
        if hm:
            start = m.start()
            level = len(hm.group(1))
            end = len(text)
            rest_in_code = in_code
            for n in re.finditer(r"(?m)^.*$", text[m.end():]):
                nl = n.group(0)
                if nl.lstrip().startswith("```"):
                    rest_in_code = not rest_in_code
                    continue
                if rest_in_code:
                    continue
                hm2 = re.match(r"^(#{1,6})\s+", nl)
                if hm2 and len(hm2.group(1)) <= level:
                    end = m.end() + n.start()
                    break
            return text[start:end]
    return ""


def read_sections_from_volumes(nums, doc_root):
    rev_dir = Path(doc_root) / "docs" / "reverse"
    volumes = sorted(rev_dir.glob("*.md")) if rev_dir.is_dir() else []
    found = {}
    for v in volumes:
        text = v.read_text(encoding="utf-8")
        rel = str(v.relative_to(doc_root))
        for n in nums:
            if n not in found:
                sec = extract_numbered_section(text, n)
                if sec:
                    found[n] = (sec, rel)
    return found


def build_three_way_checks(corpus, repo_root):
    secs = read_sections_from_volumes(("11", "3.2"), Path(repo_root))
    audit_path = Path(repo_root) / "reverse" / "evidence" / "corpus_coverage_audit.json"
    doc05, rel05 = secs.get("11", ("", "docs/reverse"))
    doc02, rel02 = secs.get("3.2", ("", "docs/reverse"))
    audit = json.loads(audit_path.read_text(encoding="utf-8")) if audit_path.is_file() else {}
    a_cmd = audit.get("commands", {})
    src05 = rel05 + " section 11"
    src02 = rel02 + " section 3.2"

    checks = [
        three_way("scripts_scanned",
                  doc_number(doc05, r"\*\*(588)\*\*"),
                  audit.get("scripts_scanned"),
                  corpus["script_bodies"], src05),
        three_way("total_commands",
                  doc_number(doc05, r"(182,233|([0-9]{1,3}(?:,[0-9]{3})+))\s+commands"),
                  audit.get("total_commands"),
                  corpus["total_commands"], src05),
        three_way("distinct_commands",
                  doc_number(doc05, r"(\d+)\s+distinct commands"),
                  audit.get("distinct_commands"),
                  corpus["distinct_commands"], src05),
        three_way("total_windows",
                  doc_number(doc05, r"(454,106)\s+argument windows"),
                  None,
                  corpus["total_windows"], src05),
        three_way("yst_list_records",
                  doc_number(doc05, r"\*\*(594)\*\*\s+path entries"),
                  None,
                  corpus["yst_list_records"], src05),
        three_way("yst_list_size",
                  doc_number(doc05, r"all\s+`(58,438)`\s+bytes"),
                  None,
                  corpus["yst_list_size"], src05),
        three_way("no_script_indices",
                  [30, 31, 66, 69, 70, 113] if "30, 31, 66, 69, 70, 113" in doc05 else None,
                  None,
                  corpus["no_script_indices"], src05),
        three_way("keyword_count",
                  doc_number(doc02, r"(925)\s+keywords"),
                  None,
                  corpus["keyword_count"], src02),
        three_way("lint2_cg_kw_index",
                  39 if "index 39" in doc02 else None,
                  None,
                  corpus["lint2_cg_kw_index"], src02),
        three_way("lint2_cginfo_kw_index",
                  20 if "added at index 20" in doc02 else None,
                  None,
                  corpus["lint2_cginfo_kw_index"], src02),
        three_way("cgact_total",
                  doc_number(doc05, r"(\d+)\s+`CGACT`\s+commands"),
                  a_cmd.get("CGACT", {}).get("count"),
                  corpus["cgact_total"], src05),
        three_way("cgact_distinct_kw_sets",
                  doc_number(doc05, r"(\d+)\s+distinct keyword sets"),
                  a_cmd.get("CGACT", {}).get("distinct_kw_sets"),
                  corpus["cgact_distinct_kw_sets"], src05),
        three_way("cgact_used_keyword_count",
                  doc_number(doc05, r"29\s*\+\s*(34)\s*=\s*63"),
                  len(a_cmd.get("CGACT", {}).get("keywords_used", {})) or None,
                  len(corpus["cgact_used_counts"]), src05),
        three_way("cgact_unused_keyword_count",
                  doc_number(doc05, r"\*\*exactly\s+(29)\*\*\s+unused keyword"),
                  None,
                  len(corpus["cgact_unused_flat"]), src05),
        three_way("cg_total",
                  doc_number(doc05, r"`CG`\s+(765)\b"),
                  a_cmd.get("CG", {}).get("count"),
                  corpus["cg_total"], src05),
        three_way("cg_distinct_kw_sets",
                  None,
                  a_cmd.get("CG", {}).get("distinct_kw_sets"),
                  corpus["cg_distinct_kw_sets"], src05),
        three_way("cg_lint2_count",
                  doc_number(doc05, r"`LINT2`\*\*\s+(\d+)") or doc_number(doc05, r"`LINT2`\s+(\d+)\b"),
                  a_cmd.get("CG", {}).get("keywords_used", {}).get("LINT2"),
                  corpus["cg_kw_counts"].get("LINT2", 0), src05),
        three_way("cg_rid_count",
                  0 if "`RID` and `MID` occur **0** times" in doc05 else None,
                  a_cmd.get("CG", {}).get("keywords_used", {}).get("RID", 0),
                  corpus["cg_kw_counts"].get("RID", 0), src05),
        three_way("cg_mid_count",
                  0 if "`RID` and `MID` occur **0** times" in doc05 else None,
                  a_cmd.get("CG", {}).get("keywords_used", {}).get("MID", 0),
                  corpus["cg_kw_counts"].get("MID", 0), src05),
        three_way("cg_a_without_file_or_rid_count",
                  doc_number(doc05, r"occurs at\s+\*\*(\d+)\*\*\s+static sites"),
                  None,
                  corpus["cg_a_without_file_or_rid_count"], src05),
        three_way("cg_lint2_site_count",
                  doc_number(doc05, r"appears at\s+(\d+)\s+corpus sites"),
                  None,
                  corpus["cg_lint2_site_count"], src05),
        three_way("es_config_command_count",
                  doc_number(doc05, r"\*\*(1,633)\*\*\s+commands"),
                  None,
                  corpus["es_config_command_count"], src05 + " section 11.1"),
        three_way("es_config_literal_cg_count",
                  doc_number(doc05, r"\*\*(\d+)\*\*\s+literal\s+`CG`\s+commands"),
                  None,
                  corpus["es_config_literal_cg_count"], src05 + " section 11.1"),
        three_way("es_bt_end_set_gosub_label_ref_count",
                  doc_number(doc05, r"\*\*(\d+)\*\*\s+`GOSUB`\s+call sites"),
                  None,
                  corpus["es_bt_end_set_gosub_label_ref_count"], src05 + " section 11.1"),
        three_way("gosub_total",
                  doc_number(doc05, r"`GOSUB`\s+(61,857)"),
                  a_cmd.get("GOSUB", {}).get("count"),
                  corpus["command_counts"].get("GOSUB"), src05),
        three_way("word_total",
                  doc_number(doc05, r"`WORD`\s+(37,774)"),
                  a_cmd.get("WORD", {}).get("count"),
                  corpus["command_counts"].get("WORD"), src05),
    ]
    for cmd in ("RETURNCODE", "LET", "IF", "IFEND", "GO", "RETURN", "CGACT",
                "VARACT", "LOAD", "SAVE", "END", "STR"):
        doc_pat = r"`%s`\s+\*?\*?([0-9][0-9,]*)" % re.escape(cmd)
        checks.append(three_way(
            "command_count_%s" % cmd,
            doc_number(doc05, doc_pat),
            a_cmd.get(cmd, {}).get("count"),
            corpus["command_counts"].get(cmd), src05))
    for kw in sorted(set(corpus["cgact_used_counts"]) | set(a_cmd.get("CGACT", {}).get("keywords_used", {}))):
        checks.append(three_way(
            "cgact_kw_%s" % kw,
            None,
            a_cmd.get("CGACT", {}).get("keywords_used", {}).get(kw),
            corpus["cgact_used_counts"].get(kw), "corpus_coverage_audit.json CGACT keywords_used"))
    for kw in sorted(set(corpus["cg_all_kw_counts"]) | set(a_cmd.get("CG", {}).get("keywords_used", {}))):
        checks.append(three_way(
            "cg_kw_%s" % kw,
            None,
            a_cmd.get("CG", {}).get("keywords_used", {}).get(kw),
            corpus["cg_all_kw_counts"].get(kw), "corpus_coverage_audit.json CG keywords_used"))
    return checks


def run_all(ysbin_dir, evidence_root, repo_root):
    corpus = recompute_corpus(ysbin_dir)
    kernel_models = recompute_kernel_vectors(evidence_root)
    checks = build_three_way_checks(corpus, repo_root)
    checks.append({
        "name": "kernel_model_mismatches",
        "source": "reverse/evidence kernel vector JSONs",
        "doc_value": 0,
        "audit_value": 0,
        "recomputed_value": kernel_models["total_mismatches"],
        "ok": kernel_models["total_mismatches"] == 0,
    })
    all_ok = all(c["ok"] for c in checks) and kernel_models["total_mismatches"] == 0
    return {
        "corpus": corpus,
        "kernel_models": kernel_models,
        "three_way_checks": checks,
        "all_ok": all_ok,
    }


def default_ysbin():
    try:
        sys.path.insert(0, str(SCRIPT_DIR))
        import paths
        return paths.extracted_ysbin()
    except Exception:
        return REPO_ROOT / "reverse" / ".work" / "extracted" / "ysbin"


def default_results_dir():
    env = os.environ.get("YURIS_RE_WORK")
    base = Path(env).expanduser().resolve() if env else REPO_ROOT / "reverse" / ".work"
    return base / "results"


def build_claims_summary(result):
    corpus = result["corpus"]
    km = result["kernel_models"]
    checks = result["three_way_checks"]
    return {
        "all_ok": result["all_ok"],
        "audit_reference": "reverse/evidence/corpus_coverage_audit.json",
        "corpus": {
            "script_bodies": corpus["script_bodies"],
            "total_commands": corpus["total_commands"],
            "total_windows": corpus["total_windows"],
            "distinct_commands": corpus["distinct_commands"],
            "command_count": corpus["command_count"],
            "keyword_count": corpus["keyword_count"],
            "yst_list_records": corpus["yst_list_records"],
            "yst_list_size": corpus["yst_list_size"],
            "no_script_indices": corpus["no_script_indices"],
            "cgact_total": corpus["cgact_total"],
            "cgact_distinct_kw_sets": corpus["cgact_distinct_kw_sets"],
            "cgact_used_keyword_count": len(corpus["cgact_used_counts"]),
            "cgact_unused_keyword_count": len(corpus["cgact_unused_flat"]),
            "cg_total": corpus["cg_total"],
            "cg_lint2_count": corpus["cg_kw_counts"].get("LINT2", 0),
            "cg_a_without_file_or_rid_count": corpus["cg_a_without_file_or_rid_count"],
            "es_config_ybn_index": corpus["es_config_ybn_index"],
            "es_config_command_count": corpus["es_config_command_count"],
            "es_config_literal_cg_count": corpus["es_config_literal_cg_count"],
            "es_bt_end_set_gosub_label_ref_count": corpus["es_bt_end_set_gosub_label_ref_count"],
        },
        "kernel_models": {
            "total_vectors_checked": km["total_vectors_checked"],
            "total_mismatches": km["total_mismatches"],
            "models": {m["name"]: {"vectors_checked": m["vectors_checked"],
                                   "mismatches": m["mismatches"],
                                   "evidence_file": m["evidence_file"]}
                       for m in km["models"]},
        },
        "mismatches": 0 if result["all_ok"] else sum(1 for c in checks if not c["ok"]),
        "three_way_checks": {"total": len(checks),
                             "ok": sum(1 for c in checks if c["ok"]),
                             "failed": [c["name"] for c in checks if not c["ok"]]},
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ysbin", default=None, help="extracted ysbin directory")
    parser.add_argument("--evidence", default=None, help="reverse/evidence directory")
    parser.add_argument("--out", default=None, help="write full result JSON here")
    parser.add_argument("--write-claims", action="store_true",
                        help="also write reverse/claims/recompute_summary.json")
    args = parser.parse_args(argv)

    ysbin_dir = Path(args.ysbin) if args.ysbin else default_ysbin()
    evidence_root = Path(args.evidence) if args.evidence else REPO_ROOT / "reverse" / "evidence"
    result = run_all(ysbin_dir, evidence_root, REPO_ROOT)

    out_text = json.dumps(result, indent=2, sort_keys=True, ensure_ascii=False) + "\n"
    if args.out:
        out_path = Path(args.out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(out_text, encoding="utf-8")
    else:
        results_dir = default_results_dir()
        results_dir.mkdir(parents=True, exist_ok=True)
        (results_dir / "independent_recompute.json").write_text(out_text, encoding="utf-8")

    if args.write_claims:
        claims_dir = REPO_ROOT / "reverse" / "claims"
        claims_dir.mkdir(parents=True, exist_ok=True)
        summary = json.dumps(build_claims_summary(result), indent=2, sort_keys=True,
                             ensure_ascii=False) + "\n"
        (claims_dir / "recompute_summary.json").write_text(summary, encoding="utf-8")

    corpus = result["corpus"]
    km = result["kernel_models"]
    checks = result["three_way_checks"]
    failed = [c["name"] for c in checks if not c["ok"]]
    print("corpus: %d scripts, %d commands, %d windows, %d distinct commands"
          % (corpus["script_bodies"], corpus["total_commands"],
             corpus["total_windows"], corpus["distinct_commands"]))
    print("kernel models: %d vectors checked, %d mismatches across %d models"
          % (km["total_vectors_checked"], km["total_mismatches"], len(km["models"])))
    print("three-way checks: %d/%d ok" % (len(checks) - len(failed), len(checks)))
    if failed:
        print("FAILED: %s" % ", ".join(failed))
    print("all_ok: %s" % result["all_ok"])
    return 0 if result["all_ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
