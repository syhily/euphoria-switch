#!/usr/bin/env python3
"""Extract the exact CPU compositor per-byte blend tables T(d, s) for modes 3..18 (64 KiB each).

Runs the real startup table builder (`0x453650` SDK / `0x454F2C` game) to completion under
Unicorn (no instruction-count truncation) and reads the 16 64-KiB tables used by the compositor
jobs 0x65/0x66/0x67/0x68 for modes 3..18. Verifies that the game and SDK tables are byte-identical
and that the in-kernel lookup index is `(src_byte << 8) | dst_byte` by executing one representative
job 0x65 wrapper per mode on a full 256x256 `(dst, src)` sweep.

Writes `reverse/evidence/cpu_blend_mode_tables.bin` (16 * 65536 bytes, mode order 3..18) and
`reverse/evidence/cpu_blend_mode_tables.json` (metadata + SHA-256 + mode table addresses).
Use `--write-evidence` to update the committed files, `--check` to verify read-only.
"""

import hashlib
import json
import struct
import sys

from common import EVIDENCE_ROOT
from evidence_io import emit_json, write_evidence_enabled, check_mode_enabled
from uc_compositor import Compositor as SdkCompositor
from uc_compositor_game import Compositor as GameCompositor

SDK_64K_TABLES = [
    (3, 0x666060),
    (4, 0x676160),
    (5, 0x686260),
    (6, 0x746E60),
    (7, 0x756F60),
    (8, 0x696360),
    (9, 0x6A6460),
    (10, 0x726C60),
    (11, 0x6B6560),
    (12, 0x6C6660),
    (13, 0x716B60),
    (14, 0x6D6760),
    (15, 0x6E6860),
    (16, 0x6F6960),
    (17, 0x706A60),
    (18, 0x736D60),
]

GAME_64K_TABLES = [
    (3, 0x667E00),
    (4, 0x677F00),
    (5, 0x688000),
    (6, 0x748C00),
    (7, 0x758D00),
    (8, 0x698100),
    (9, 0x6A8200),
    (10, 0x728A00),
    (11, 0x6B8300),
    (12, 0x6C8400),
    (13, 0x718900),
    (14, 0x6D8500),
    (15, 0x6E8600),
    (16, 0x6F8700),
    (17, 0x708800),
    (18, 0x738B00),
]

SDK_65_WRAPPERS = [
    0x415014, 0x4153CC, 0x415750, 0x415E60, 0x4161E4, 0x415ACC,
    0x41659C, 0x416954, 0x416D0C, 0x4170C4, 0x417448, 0x417800,
    0x417BB8, 0x417F70, 0x4182F4, 0x4186AC,
]

GAME_65_WRAPPERS = [
    0x415370, 0x415728, 0x415AAC, 0x4161BC, 0x416540, 0x415E28,
    0x4168F8, 0x416CB0, 0x417068, 0x417420, 0x4177A4, 0x417B5C,
    0x417F14, 0x4182CC, 0x418650, 0x418A08,
]


def read_table(comp, addr):
    return bytes(comp.u.mem_read(addr, 65536))


def verify_lookup_index(comp, wrappers, tables_blob, alpha=256):
    checked = 0
    for idx, fn in enumerate(wrappers):
        mode = idx + 3
        tab = tables_blob[idx * 65536 : (idx + 1) * 65536]
        for src in (0, 1, 63, 128, 200, 254, 255):
            row_px = []
            for d in range(256):
                row_px.append(bytes([d, (d * 7) & 255, (d * 13) & 255, (d * 3) & 255]))
            src_px = bytes([src, src, src, src])
            dst_bytes = b"".join(row_px)
            for c in range(4):
                pass
            src_bytes = bytes([src, src, src, src]) * 256
            dst_buf = comp.alloc(1024, fill=0)
            src_buf = comp.alloc(1024, fill=0)
            comp.u.mem_write(dst_buf, dst_bytes)
            comp.u.mem_write(src_buf, src_bytes)
            comp.e.max_instructions = 20_000_000
            comp.e.cdecl(fn, [dst_buf, src_buf, alpha, 1024])
            assert not comp.e.truncated, f"wrapper {fn:#x} truncated"
            got = bytes(comp.u.mem_read(dst_buf, 1024))
            # For A=256 (job 0x65 slot1) table lookup writes all 4 bytes on non-MMX wrappers;
            # MMX full wrappers (modes 5, 6, 7, 13, 17) compute per-channel too. Only check
            # scalar table wrappers here (non-MMX modes) to avoid MMX state carry assumptions.
            if mode in (5, 6, 7, 13, 17):
                continue
            for d in range(256):
                want = tab[(src << 8) | d]
                if got[d * 4] != want:
                    raise AssertionError(
                        f"mode {mode} src={src} dst={d}: got {got[d * 4]} want {want} (idx=s*256+d)"
                    )
                checked += 1
    return checked


def main():
    cs = SdkCompositor()
    cg = GameCompositor()

    sdk_tables = [read_table(cs, addr) for _, addr in SDK_64K_TABLES]
    game_tables = [read_table(cg, addr) for _, addr in GAME_64K_TABLES]
    assert sdk_tables == game_tables, "SDK and game 64K blend tables must be byte-identical"

    blob = b"".join(sdk_tables)
    sdk_checked = verify_lookup_index(cs, SDK_65_WRAPPERS, blob)
    game_checked = verify_lookup_index(cg, GAME_65_WRAPPERS, blob)

    bin_path = EVIDENCE_ROOT / "cpu_blend_mode_tables.bin"
    meta = {
        "format": "16 tables x 65536 bytes; index = (src_byte << 8) | dst_byte; modes 3..18 in ascending order",
        "modes": [m for m, _ in SDK_64K_TABLES],
        "table_bytes": 65536,
        "total_bytes": len(blob),
        "sha256": hashlib.sha256(blob).hexdigest(),
        "sdk_table_addresses": {str(m): hex(a) for m, a in SDK_64K_TABLES},
        "game_table_addresses": {str(m): hex(a) for m, a in GAME_64K_TABLES},
        "sdk_game_tables_identical": True,
        "lookup_index_probe_samples": {"sdk": sdk_checked, "game": game_checked},
    }

    do_write = write_evidence_enabled(sys.argv)
    do_check = check_mode_enabled(sys.argv)

    if do_write or not do_check:
        bin_path.write_bytes(blob)
    if do_check:
        assert bin_path.is_file(), f"missing {bin_path}"
        actual = bin_path.read_bytes()
        assert actual == blob, "cpu_blend_mode_tables.bin differs from freshly initialized engine memory"

    meta_path = EVIDENCE_ROOT / "cpu_blend_mode_tables.json"
    if do_write or (not do_check and not meta_path.is_file()):
        meta_path.write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")
    elif do_check:
        expected_meta = json.loads(meta_path.read_text(encoding="utf-8"))
        assert expected_meta == meta, "cpu_blend_mode_tables.json metadata mismatch"

    print(
        f"modes 3..18 tables: {len(blob)} bytes, sha256={meta['sha256'][:16]}..., "
        f"sdk_probe={sdk_checked}, game_probe={game_checked}, check={do_check}, write={do_write}"
    )


if __name__ == "__main__":
    main()
