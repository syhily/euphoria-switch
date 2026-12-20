#!/usr/bin/env python3
"""Record deterministic full-image CGACT filter vectors on SDK and game builds.

Each case runs `CGACT[ID=A [<ID2=B>] <KW>=1 [SET=...] [SET2=...]]` on a source image with
non-uniform BGRA channels and alpha (and `flag7e` explicitly set to `source_flag7e`)
through the real handler (`0x426fd4` SDK / `0x426a20` game) in Unicorn. Every case is run
twice (`malloc_fill` 0x00 and 0xAB); `pixel_mask` marks per-pixel channel bytes identical
across both fills (bytes deterministically written by the engine). Cases rejected by the
front-end (`ret != 0`) are recorded with their return value and error codes. Writes
`cgact_full_filter_vectors{_game}.json` (`--write-evidence` to update `reverse/evidence/`,
`--check` to verify).
"""

import json
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT_DIR))

from unicorn import UC_HOOK_CODE

from common import EVIDENCE_ROOT
from evidence_io import emit_text, check_mode_enabled
from run_cgact_subregion_survey import ERR_LOG
from uc_cgact import CGAct as SdkCGAct
from uc_cgact_game import GameCGAct

GAME = "--game" in sys.argv
SUFFIX = "_game" if GAME else ""

# (tag, kw_id, set_val, set2_val)
ACTIONS = [
    ("SAIDO", 27, [0, 64, 127, 128, 192, 200, 255, 256], []),
    ("MEIDO", 28, [0x806040, 0x000000, 0xffffff, 0x808080, 0x4080c0], []),
    ("SEPIA", 29, [128, 0, 255], []),
    ("MERGE", 30, [], []),
    ("MERGE2", 31, [], []),
    ("TRIM", 36, [0, 1, 2, 4, 8, 15], []),
    ("AKARUSA", 38, [0, 64, 128, 192, 256], []),
    ("MONO", 39, [0, 64, 128, 192, 255, 256], []),
    ("VERTICAL", 40, [1], []),
    ("HORIZONTAL", 41, [1], []),
    ("MOSAIC", 42, [1, 2, 3, 4, 5], []),
    ("BLUR", 43, [1, 2, 3, 4], []),
    ("BLUR2", 44, [1, 2, 3, 4], []),
    ("BLUR3", 45, [1, 2, 3, 4], []),
    ("BLUR4", 46, [1, 2, 3, 4], []),
    ("RASTER", 48, [2, 12, 30], [0, 5, 17]),
    ("RASTER2", 49, [2, 12, 30], [0, 5, 17]),
    ("RASTER3", 50, [2, 12, 30], [0, 5, 17]),
    ("REVERSE", 51, [], []),
    ("RECTPAINT", 52, [0x11223344, 0xffeedd00], []),
    ("RECTPAINT2", 53, [0x00, 0x80, 0xff], []),
    ("RECTPAINT3", 54, [0x11223380, 0xa1b2c3ff], []),
]

SOURCE_DIMS = [(7, 5), (4, 6)]


def make_source(w, h, f7e):
    out = []
    for y in range(h):
        for x in range(w):
            out.append((
                (17 + x * 23 + y * 7) & 255,
                (31 + x * 11 + y * 19) & 255,
                (47 + x * 5 + y * 29) & 255,
                (x * 53 + y * 37) & 255 if f7e else 255,
            ))
    return out


_INSTANCE = None


def get_instance():
    global _INSTANCE
    if _INSTANCE is None:
        c = GameCGAct() if GAME else SdkCGAct()
        if not GAME:
            from unicorn.x86_const import UC_X86_REG_ESP

            def on_err(uc, a, s, _):
                esp = uc.reg_read(UC_X86_REG_ESP)
                c._cur_err.append(hex(int.from_bytes(uc.mem_read(esp + 4, 4), "little")))
                c.ret(0)

            c.u.hook_add(UC_HOOK_CODE, on_err, begin=ERR_LOG, end=ERR_LOG)
            from unicorn.x86_const import UC_X86_REG_EDX

            for site in (0x4294F8, 0x42951C, 0x429556, 0x42957A, 0x4295A8, 0x4295BE):
                c.u.hook_add(
                    UC_HOOK_CODE,
                    lambda uc, a, s, _: uc.reg_write(UC_X86_REG_EDX, 0x12180200),
                    begin=site,
                    end=site,
                )
        _INSTANCE = c
    inst = _INSTANCE
    if not GAME:
        scratch = 0x12180000
        inst.u.mem_write(scratch, b"\x00" * 0x1000)
        inst.e.p32(0x7E04E0, scratch)
        inst.e.p32(0x7E04E4, scratch)
        inst.e.p32(scratch + 8, scratch + 0x200)
    return inst


def run_once(kw_id, set_val, set2_val, w, h, f7e, with_id2, fill):
    c = get_instance()
    c._cur_err = []
    c.malloc_fill = fill
    if not GAME:
        scratch = 0x12180000
        c.u.mem_write(scratch, b"\x00" * 0x1000)
        c.e.p32(0x7E04E0, scratch)
        c.e.p32(0x7E04E4, scratch)
        c.e.p32(scratch + 8, scratch + 0x200)
    c.u.mem_write(c.LAYERS["A"], b"\x00" * 0x8000)
    c.u.mem_write(c.LAYERS["B"], b"\x00" * 0x8000)
    c.next_alloc = 0x14000000
    c.calls = []
    c.errors = []


    src_px = make_source(w, h, f7e)
    c.setup_layer("A", w, h, src_px)
    flag_off = getattr(c, "FLAG", 0x7E)
    c.u.mem_write(c.LAYERS["A"] + 0x1000 + flag_off, bytes([f7e]))
    if with_id2:
        c.setup_layer("B", w + 1, h, [(9, 19, 29, 39)] * ((w + 1) * h))
        c.u.mem_write(c.LAYERS["B"] + 0x1000 + flag_off, b"\x00")

    args = [(0, b"A")]
    if with_id2:
        args.append((1, b"B"))
    if set_val is not None:
        args.append((5, set_val))
    if set2_val is not None:
        args.append((6, set2_val))
    args.append((kw_id, 1))

    try:
        ret = c.command(args) & 0xFFFFFFFF
    except Exception as exc:
        return {"ret": -999, "errors": [str(exc)], "flag7e": {}, "layers": {}}
    sret = ret - (1 << 32) if ret >= (1 << 31) else ret
    errs = list(c.errors) if GAME else sorted(set(c._cur_err))

    layers = {}
    flag7e = {}
    for name in ("A", "B"):
        if name == "B" and not with_id2:
            continue
        try:
            st = c.state(name)
        except Exception as exc:
            return {"ret": -999, "errors": [str(exc)], "flag7e": {}, "layers": {}}
        lw, lh = st["w"], st["h"]
        flag7e[name] = st["flag7e"]
        layers[name] = {
            "w": lw,
            "h": lh,
            "pixels": [list(p) for p in st["pixels"]],
        }
    return {"ret": sret, "errors": errs, "flag7e": flag7e, "layers": layers}


def build_payload():
    cases = []
    faulted = []
    for w, h in SOURCE_DIMS:
        for f7e in (0, 1):
            for name, kw_id, set_list, set2_list in ACTIONS:
                s_list = set_list or [None]
                s2_list = set2_list or [None]
                for sv in s_list:
                    for s2v in s2_list:
                        for with_id2 in (False, True):
                            r0 = run_once(kw_id, sv, s2v, w, h, f7e, with_id2, 0x00)
                            r1 = run_once(kw_id, sv, s2v, w, h, f7e, with_id2, 0xAB)
                            assert r0["ret"] == r1["ret"], (name, sv, w, h, f7e, r0["ret"], r1["ret"])
                            assert r0["flag7e"] == r1["flag7e"], (name, sv, "flag7e depends on fill")
                            tag = f"{name}_w{w}h{h}_f{f7e}_s{sv}_s2{s2v}_id2{int(with_id2)}"
                            if r0["ret"] == -999 or r1["ret"] == -999:
                                faulted.append({"tag": tag, "kw": name, "w": w, "h": h, "f7e": f7e, "set": sv, "set2": s2v, "id2": with_id2, "ret": r0["ret"], "errors": r0["errors"]})
                                continue
                            if r0["ret"] != 0:
                                cases.append({
                                    "tag": tag,
                                    "kw": name,
                                    "w": w,
                                    "h": h,
                                    "f7e": f7e,
                                    "set": sv,
                                    "set2": s2v,
                                    "id2": with_id2,
                                    "ret": r0["ret"],
                                    "errors": r0["errors"],
                                })
                                continue
                            entry = {
                                "tag": tag,
                                "kw": name,
                                "w": w,
                                "h": h,
                                "f7e": f7e,
                                "set": sv,
                                "set2": s2v,
                                "id2": with_id2,
                                "ret": 0,
                                "errors": r0["errors"],
                                "out_flag7e": r0["flag7e"],
                                "layers": {},
                                "pixel_mask": {},
                            }
                            for k in r0["layers"]:
                                l0, l1 = r0["layers"][k], r1["layers"][k]
                                assert (l0["w"], l0["h"]) == (l1["w"], l1["h"])
                                masks = [
                                    [1 if a == b else 0 for a, b in zip(p0, p1)]
                                    for p0, p1 in zip(l0["pixels"], l1["pixels"])
                                ]
                                entry["layers"][k] = {"w": l0["w"], "h": l0["h"], "pixels": l0["pixels"]}
                                entry["pixel_mask"][k] = masks
                            cases.append(entry)

    det_channel_counts = {}
    for c in cases:
        if c["ret"] != 0:
            continue
        det = sum(1 for masks in c["pixel_mask"].values() for m in masks for v in m if v == 1)
        tot = sum(1 for masks in c["pixel_mask"].values() for m in masks for _ in m)
        det_channel_counts[c["kw"]] = det_channel_counts.get(c["kw"], [0, 0])
        det_channel_counts[c["kw"]][0] += det
        det_channel_counts[c["kw"]][1] += tot

    return {
        "build": "game" if GAME else "sdk",
        "source_alpha_rule": "alpha = ((x*53 + y*37) & 255) when f7e=1 else 255; B=(17+23x+7y)&255, G=(31+11x+19y)&255, R=(47+5x+29y)&255",
        "initial_id2": {"bgra": [9, 19, 29, 39], "w_delta": 1, "h_delta": 0},
        "deterministic_channel_bytes_by_kw": det_channel_counts,
        "harness_unmapped_fault_cases": faulted,
        "cases": cases,
    }


def main():
    payload = build_payload()
    text = json.dumps(payload, separators=(",", ":")) + "\n"
    if check_mode_enabled(sys.argv):
        p = EVIDENCE_ROOT / f"cgact_full_filter_vectors{SUFFIX}.json"
        assert p.is_file() and p.read_text(encoding="utf-8") == text, "full filter vectors mismatch"
        print(f"[OK] --check cgact_full_filter_vectors{SUFFIX}.json matches")
        return
    dst = EVIDENCE_ROOT / f"cgact_full_filter_vectors{SUFFIX}.json"
    dst.write_text(text, encoding="utf-8")
    accepted = sum(1 for c in payload["cases"] if c["ret"] == 0)
    rejected = len(payload["cases"]) - accepted
    print(f"recorded {len(payload['cases'])} cases (accepted={accepted}, rejected={rejected})")


if __name__ == "__main__":
    main()
