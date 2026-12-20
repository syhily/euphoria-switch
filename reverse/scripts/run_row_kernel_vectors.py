#!/usr/bin/env python3
"""Record exact compositor row-kernel outputs (jobs 0x65/0x67 and masked 0x66/0x68) on both builds.

Calls the real row-kernel pointers installed in the four compositor dispatch tables
(SDK 0x787560/0x787600/0x7876a0/0x787740; game 0x789300/0x7893a0/0x789440/0x7894e0) through
the Unicorn harness `cdecl` (FPCW 0x027F, real CRT startup CPU dispatch slots installed). Each
case starts from zeroed MMX registers; its two rows then run consecutively on the same Unicorn
instance so physical `mm1`/`mm3`/`mm5` carry across rows exactly as in a single worker thread.
Masked LUTs are built by executing the real compositor once per (T, TA, layer A) tuple.

Writes reverse/evidence/row_kernel_vectors{_game}.json only with --write-evidence; `--check`
verifies committed evidence read-only; default writes to reverse/.work/results/.
"""

import struct
import sys

import json

from evidence_io import emit_text

GAME = "--game" in sys.argv
SUFFIX = "_game" if GAME else ""

if GAME:
    from uc_compositor_game import Compositor

    JOB65_TABLE = 0x789300
    JOB67_TABLE = 0x7893A0
    JOB66_TABLE = 0x789440
    JOB68_TABLE = 0x7894E0
    LUT_ADDR = 0x768E00
else:
    from uc_compositor import Compositor

    JOB65_TABLE = 0x787560
    JOB67_TABLE = 0x787600
    JOB66_TABLE = 0x7876A0
    JOB68_TABLE = 0x787740
    LUT_ADDR = 0x767060

from unicorn.x86_const import UC_X86_REG_ESP

MODES = tuple(range(19))
RESET_BASE = 0x3F000000


def reset_mmx(comp):
    u = comp.u
    if RESET_BASE not in comp._rkv_mapped:
        u.mem_map(RESET_BASE, 0x10000)
        comp._rkv_mapped.add(RESET_BASE)
    code = bytes.fromhex("0fefe00fefc90fefd20fefdb0feff40feff50feff60feff70f77c3")
    u.mem_write(RESET_BASE, code)
    u.mem_write(RESET_BASE + 0x100, b"\xc3")
    sp = RESET_BASE + 0x1000
    u.mem_write(sp, struct.pack("<I", RESET_BASE + 0x100))
    saved = u.reg_read(UC_X86_REG_ESP)
    u.reg_write(UC_X86_REG_ESP, sp)
    u.emu_start(RESET_BASE, RESET_BASE + 0x100, count=1000)
    u.reg_write(UC_X86_REG_ESP, saved)


def read_ptr(comp, addr):
    return struct.unpack("<I", bytes(comp.u.mem_read(addr, 4)))[0]


def pixel_seq(n, seed):
    out = bytearray()
    v = seed & 0xFFFFFFFF
    for i in range(n):
        v = (v * 1664525 + 1013904223) & 0xFFFFFFFF
        base = (v >> 24) & 0xFF
        out.extend(((base + i * 17 + k * 11) & 0xFF) for k in range(4))
    return bytes(out)


def build_unmasked(comp, job):
    table = JOB65_TABLE if job == "0x65" else JOB67_TABLE
    out = []
    widths = (4, 8, 12, 16, 20, 24, 28, 32, 36)
    alphas = (1, 64, 127, 128, 129, 200, 255, 256, 257, 300)
    max_stride = max(widths) + 32
    dst_buf = comp.alloc(max_stride * 4, fill=0xA5)
    src_buf = comp.alloc(max_stride * 4, fill=0)
    for mode in MODES:
        for offset in (0, 4):
            for width_bytes in widths:
                for a in alphas:
                    slot = (a >> 8) & 0xFF
                    fn = read_ptr(comp, table + mode * 8 + slot * 4)
                    if fn == 0:
                        continue
                    dst_rows, src_rows, got_rows = [], [], []
                    reset_mmx(comp)
                    for r in range(2):
                        seed = mode * 1000003 + offset * 1009 + width_bytes * 17 + a * 31 + r * 9973 + (0 if job == "0x65" else 5)
                        d = pixel_seq(width_bytes // 4, seed ^ 0x55AA1234)
                        s = pixel_seq(width_bytes // 4, seed ^ 0xA55A9876)
                        comp.u.mem_write(dst_buf + offset, bytes(d))
                        comp.u.mem_write(src_buf + offset, bytes(s))
                        comp.e.cdecl(fn, [dst_buf + offset, src_buf + offset, a, width_bytes])
                        got = bytes(comp.u.mem_read(dst_buf + offset, width_bytes))
                        dst_rows.append(d.hex())
                        src_rows.append(s.hex())
                        got_rows.append(got.hex())
                    out.append(
                        {
                            "job": job,
                            "kernel": hex(fn),
                            "mode": mode,
                            "dst_offset": offset,
                            "a": a,
                            "width_bytes": width_bytes,
                            "dst": dst_rows,
                            "src": src_rows,
                            "out": got_rows,
                        }
                    )
    return out


def masked_params():
    return [
        (128, 65, 256),
        (128, 65, 128),
        (192, 128, 256),
        (64, 256, 256),
        (128, 256, 128),
        (128, 0, 256),
        (0, 65, 256),
        (255, 1, 200),
        (128, 300, 256),
        (200, 64, 257),
    ]


def build_masked(comp):
    luts = {}
    for t, ta, a in masked_params():
        c = Compositor()
        c.add_node("W", None, 2, 1, is_group=True)
        c.add_node("M", "W", 2, 1, z=1, e=0, pixels=[[64, 64, 64, 255], [200, 200, 200, 255]])
        c.add_node("D", "W", 2, 1, z=10, pixels=[[20, 40, 60, 255]] * 2, flag7e=0)
        c.add_node("S", "W", 2, 1, z=20, pixels=[[220, 200, 180, 255]] * 2, flag7e=0, alpha=a, mask_name="M", ta=t, t_param=ta)
        c.mark_full_dirty("W")
        c.compose("W")
        luts[f"{t}_{ta}_{a}"] = list(struct.unpack("<256i", bytes(c.u.mem_read(LUT_ADDR, 1024))))

    out = []
    widths_px = (1, 2, 3, 4, 5, 7, 8, 9, 16)
    max_stride = max(widths_px) * 4 + 32
    dst_buf = comp.alloc(max_stride * 4, fill=0xA5)
    src_buf = comp.alloc(max_stride * 4, fill=0)
    mask_buf = comp.alloc(max_stride * 4, fill=0)
    for mode in MODES:
        for offset in (0, 4):
            for (t, ta, a) in masked_params():
                lkey = f"{t}_{ta}_{a}"
                comp.u.mem_write(LUT_ADDR, struct.pack("<256i", *luts[lkey]))
                slot = (a >> 8) & 0xFF
                fn66 = read_ptr(comp, JOB66_TABLE + mode * 8 + slot * 4)
                fn68 = read_ptr(comp, JOB68_TABLE + mode * 8)
                for job, fn in (("0x66", fn66), ("0x68", fn68)):
                    if fn == 0:
                        continue
                    for wp in widths_px:
                        width_bytes = wp * 4
                        dst_rows, src_rows, mask_rows, got_rows = [], [], [], []
                        reset_mmx(comp)
                        for r in range(2):
                            seed = mode * 77777 + offset * 131 + width_bytes * 7 + t * 13 + ta * 3 + a * 17 + wp * 4099 + r * 1237
                            d = pixel_seq(wp, seed ^ 0x11223344)
                            s = pixel_seq(wp, seed ^ 0x55667788)
                            m = pixel_seq(wp, seed ^ 0x99AABBCC)
                            comp.u.mem_write(dst_buf + offset, bytes(d))
                            comp.u.mem_write(src_buf + offset, bytes(s))
                            comp.u.mem_write(mask_buf + offset, bytes(m))
                            comp.e.cdecl(fn, [dst_buf + offset, src_buf + offset, mask_buf + offset, t, ta, width_bytes])
                            got = bytes(comp.u.mem_read(dst_buf + offset, width_bytes))
                            dst_rows.append(d.hex())
                            src_rows.append(s.hex())
                            mask_rows.append(m.hex())
                            got_rows.append(got.hex())
                        out.append(
                            {
                                "job": job,
                                "kernel": hex(fn),
                                "mode": mode,
                                "dst_offset": offset,
                                "t": t,
                                "ta": ta,
                                "a": a,
                                "lut_key": lkey,
                                "width_bytes": width_bytes,
                                "dst": dst_rows,
                                "src": src_rows,
                                "mask": mask_rows,
                                "out": got_rows,
                            }
                        )
    return out, luts


def main():
    comp = Compositor()
    comp._rkv_mapped = set()
    unmasked = build_unmasked(comp, "0x65") + build_unmasked(comp, "0x67")
    masked, luts = build_masked(comp)
    changed = sum(1 for c in unmasked + masked for d, o in zip(c["dst"], c["out"]) if d != o)
    payload = {
        "build": "game" if GAME else "sdk",
        "luts": luts,
        "unmasked": unmasked,
        "masked": masked,
        "summary": {
            "unmasked_cases": len(unmasked),
            "unmasked_pixels": sum(len(o) // 8 for c in unmasked for o in c["out"]),
            "masked_cases": len(masked),
            "masked_pixels": sum(len(o) // 8 for c in masked for o in c["out"]),
            "rows_that_changed_dst": changed,
        },
    }
    print(payload["summary"])
    text = json.dumps(payload, separators=(",", ":"), ensure_ascii=False) + "\n"
    emit_text(f"row_kernel_vectors{SUFFIX}.json", text)


if __name__ == "__main__":
    main()
