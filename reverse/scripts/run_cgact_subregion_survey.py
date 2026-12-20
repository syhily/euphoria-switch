#!/usr/bin/env python3
"""Record CGACT sub-region and full-region handler results on the real 0.474 handlers.

Runs `CGACT[ID=A ID2=B ... <KW> SET=...]` on a 5x4 source with non-uniform BGRA channels and
alpha, on both SDK and game builds through Unicorn. Each accepted case is run twice with
different `malloc` fill bytes (`0x00` and `0xAB`) so `pixel_mask` can mark exactly the output
bytes the engine deterministically writes (bytes equal in both runs), separating engine
writes from untouched caller-buffer bytes (e.g. BLUR2 leaves alpha untouched). Handler
front-end rejections (return -1 with error codes `0x18bb2`/`0x18ba3`) are also recorded from
live runs (`ret: -1` cases). Writes `cgact_subregion_survey{_game}.json` (`--write-evidence` to
update `reverse/evidence/`, `--check` to verify).
"""

import json
import struct
import sys

import pefile
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EDX

from common import EVIDENCE_ROOT
from evidence_io import emit_text, check_mode_enabled
from paths import game_exe_path
from uc_cgact import CGAct as SdkCGAct
from uc_cgact_game import GameCGAct

GAME = "--game" in sys.argv
SUFFIX = "_game" if GAME else ""

KEYWORDS = [
    ("SAIDO", 27, 200), ("MEIDO", 28, 0x806040), ("SEPIA", 29, 128),
    ("MERGE", 30, None), ("MERGE2", 31, None), ("TRIM", 36, 1), ("RESIZE", 37, None),
    ("AKARUSA", 38, 150), ("MONO", 39, 128), ("VERTICAL", 40, 1),
    ("HORIZONTAL", 41, 1), ("MOSAIC", 42, 2), ("BLUR", 43, 2),
    ("BLUR2", 44, 2), ("BLUR3", 45, 2), ("BLUR4", 46, 2),
    ("RASTER", 48, 2), ("RASTER2", 49, 2), ("RASTER3", 50, 2),
    ("REVERSE", 51, None), ("RECTPAINT", 52, 0x11223344),
    ("RECTPAINT2", 53, 0x80), ("RECTPAINT3", 54, 0x11223380),
]


def game_error_logger():
    pe = pefile.PE(str(game_exe_path(verify=True)))
    base = pe.OPTIONAL_HEADER.ImageBase
    raw = game_exe_path(verify=True).read_bytes()
    pat = bytes([0x68, 0x88, 0x8A, 0x01, 0x00])
    pos = raw.find(pat)
    while pos != -1:
        va = base + pe.get_rva_from_offset(pos)
        if 0x429000 < va < 0x42B000:
            for j in range(pos + 5, pos + 40):
                if raw[j] == 0xE8:
                    rel = struct.unpack("<i", raw[j + 1 : j + 5])[0]
                    call_site = base + pe.get_rva_from_offset(j)
                    return (call_site + 5 + rel) & 0xFFFFFFFF
            break
        pos = raw.find(pat, pos + 1)
    raise RuntimeError("game error log function not found")


ERR_LOG = game_error_logger() if GAME else 0x45CB10
# Rejection dispatch blocks that push error context fields before calling ERR_LOG:
# hook these sites to point edx at a readable scratch area so execution reaches ERR_LOG cleanly.
REJ_DEREF_SITES = () if GAME else (0x4294F8, 0x42951C, 0x429556, 0x42957A, 0x4295A8, 0x4295BE)
SCRATCH_PTR = 0x12180000


def src_pixels(w, h):
    return [
        (
            (10 + x * 7 + y * 3) & 255,
            (30 + x * 5 + y * 11) & 255,
            (50 + x * 13 + y * 2) & 255,
            (40 + x * 13 + y * 17) & 255,
        )
        for y in range(h)
        for x in range(w)
    ]


def run_case(kw_id, set_val, region, with_id2, fill):
    c = GameCGAct() if GAME else SdkCGAct()
    c.malloc_fill = fill
    seen_err = []

    from unicorn.x86_const import UC_X86_REG_ESP

    def on_err(uc, a, s, _):
        esp = uc.reg_read(UC_X86_REG_ESP)
        err_id = int.from_bytes(uc.mem_read(esp + 4, 4), "little")
        seen_err.append(hex(err_id))
        c.ret(0)

    if not GAME:
        c.u.hook_add(UC_HOOK_CODE, on_err, begin=ERR_LOG, end=ERR_LOG)
        c.e.p32(0x7E04E0, SCRATCH_PTR)
        c.e.p32(0x7E04E4, SCRATCH_PTR)
        c.u.mem_write(SCRATCH_PTR, b"\x00" * 0x1000)
        c.e.p32(SCRATCH_PTR + 8, SCRATCH_PTR + 0x200)

        def fix_edx(uc, a, s, _):
            uc.reg_write(UC_X86_REG_EDX, SCRATCH_PTR + 0x200)

        for site in REJ_DEREF_SITES:
            c.u.hook_add(UC_HOOK_CODE, fix_edx, begin=site, end=site)

    px = src_pixels(5, 4)
    c.setup_layer("A", 5, 4, [tuple(p) for p in px])
    if with_id2:
        c.setup_layer("B", 4, 4, [(9, 19, 29, 39)] * 16)
    args = [(0, b"A")]
    if with_id2:
        args.append((1, b"B"))
    if region is not None:
        x0, y0, x1, y1 = region
        args += [(8, x0), (9, y0), (10, x1), (11, y1)]
    if set_val is not None:
        args.append((5, set_val))
    args.append((kw_id, 1))
    ret = c.command(args) & 0xFFFFFFFF
    signed_ret = ret - (1 << 32) if ret >= (1 << 31) else ret

    out = {"ret": signed_ret, "flag7e": {}, "layers": {}}
    for name in ("A", "B"):
        if name == "B" and not with_id2:
            continue
        st = c.state(name)
        w, h = st["w"], st["h"]
        out["flag7e"][name] = st["flag7e"]
        out["layers"][name] = {
            "w": w,
            "h": h,
            "pixels": [list(p) for p in st["pixels"]],
        }
    out["errors"] = list(c.errors) if GAME else sorted(set(seen_err))
    return out


def build_payload():
    cases = {}
    rejected = {}
    for name, kw_id, set_val in KEYWORDS:
        for rname, region in (("full", None), ("sub", (1, 1, 2, 2))):
            for id2 in (False, True):
                tag = f"{name}.{rname}.id2_{int(id2)}"
                r0 = run_case(kw_id, set_val, region, id2, 0x00)
                r1 = run_case(kw_id, set_val, region, id2, 0xAB)
                assert r0["ret"] == r1["ret"], (tag, r0["ret"], r1["ret"])
                assert r0["errors"] == r1["errors"], (tag, r0["errors"], r1["errors"])
                assert r0["layers"].keys() == r1["layers"].keys()
                if r0["ret"] != 0:
                    assert r0["ret"] == -1, (tag, r0["ret"])
                    assert r0["flag7e"] == r1["flag7e"]
                    for k in r0["layers"]:
                        assert r0["layers"][k]["pixels"] == r1["layers"][k]["pixels"]
                    rejected[tag] = {"ret": -1, "errors": r0["errors"], "unchanged_layers": r0["layers"]}
                    continue
                assert not r0["errors"], (tag, r0["errors"])
                entry = {"ret": 0, "errors": [], "flag7e": r0["flag7e"], "layers": {}, "pixel_mask": {}}
                for k in r0["layers"]:
                    l0, l1 = r0["layers"][k], r1["layers"][k]
                    assert (l0["w"], l0["h"]) == (l1["w"], l1["h"]), (tag, k, "shape depends on malloc fill")
                    tw, th = l0["w"], l0["h"]
                    assert len(l0["pixels"]) == tw * th and len(l1["pixels"]) == tw * th
                    masks = []
                    for p0, p1 in zip(l0["pixels"], l1["pixels"]):
                        masks.append([1 if a == b else 0 for a, b in zip(p0, p1)])
                    entry["layers"][k] = {"w": tw, "h": th, "pixels": l0["pixels"]}
                    entry["pixel_mask"][k] = masks
                cases[tag] = entry

    all_clean = all(m == 1 for v in cases.values() for masks in v["pixel_mask"].values() for px in masks for m in px)
    def expected_initial_pixels(k, id2_flag):
        if k == "A" or not id2_flag:
            return [list(p) for p in src_pixels(5, 4)]
        return [[9, 19, 29, 39]] * 16

    all_unchanged_rej = True
    for tag, v in rejected.items():
        id2_flag = tag.endswith("id2_1")
        for k, layer in v["unchanged_layers"].items():
            if layer["pixels"] != expected_initial_pixels(k, id2_flag):
                all_unchanged_rej = False

    return {
        "build": "game" if GAME else "sdk",
        "source": {"w": 5, "h": 4, "bgra_formula": ["10+7x+3y", "30+5x+11y", "50+13x+2y", "40+13x+17y"]},
        "region_sub": [1, 1, 2, 2],
        "malloc_fill_pair": [0, 171],
        "all_accepted_bytes_deterministic": all_clean,
        "all_rejected_layers_untouched": all_unchanged_rej,
        "cases": cases,
        "rejected_cases": rejected,
    }


def main():
    payload = build_payload()
    text = json.dumps(payload, separators=(",", ":")) + "\n"
    path = EVIDENCE_ROOT / f"cgact_subregion_survey{SUFFIX}.json"
    if check_mode_enabled(sys.argv):
        assert path.is_file() and path.read_text(encoding="utf-8") == text, "survey evidence mismatch"
        print(f"[OK] --check cgact_subregion_survey{SUFFIX}.json matches")
        return
    emit_text(f"cgact_subregion_survey{SUFFIX}.json", text)
    print(
        f"recorded {len(payload['cases'])} accepted cases (all bytes deterministic={payload['all_accepted_bytes_deterministic']}) "
        f"and {len(payload['rejected_cases'])} rejected cases (layers untouched={payload['all_rejected_layers_untouched']})"
    )


if __name__ == "__main__":
    main()
