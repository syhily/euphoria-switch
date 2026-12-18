#!/usr/bin/env python3
"""Offline unpacker for the QUICKBOX / STELPACK virtual file system appended to 乐园.exe.

End of the exe:

    [ file data: independent blocks, Blowfish-CBC (IV 0) then zlib ]
    [ STELPACK directory block ]
    [ stream header, 0x30 bytes ]
    [ catalog ]
    [ trailer, 8 bytes: size + crc32 of the catalog ]

Every layer is Blowfish with little-endian dwords (see modcipher.py), key length 15:

    catalog key = MD5("7233DA04FCF24B388408701CB1F874F3")[:15]
    stream key  = the 16-byte digest stored in the catalog,[:15]  (MD5 of "password")

Entries are named by MD5 over the UTF-16LE upper-cased path (module 0x10029E20).
"""

import argparse
import collections
import hashlib
import json
import struct
import sys
import zlib
from pathlib import Path, PurePosixPath

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from modcipher import ModCipher, cbc, expand_key
import extract_ypf

CATALOG_SECRET = b"7233DA04FCF24B388408701CB1F874F3"
QUICKBOX = b"QUICKBOX"
STELPACK = b"STELPACK"

KNOWN_PATHS = [
    r"PAC\UPDATE2.YPF",
    r"PAC\UPDATE3.YPF",
    "1.TTF",
    "2.TTF",
    "LOGPRINT.DLL",
    "AUTOSUB.DLL",
    "OP.ASS",
    "RIN_COMMENT.ASS",
    "NAT_COMMENTE.ASS",
    "MIY_COMMENT.ASS",
    "RIK_COMMENT.ASS",
    "NEM_COMMENT.ASS",
    "KAN_COMENT.ASS",
    "YSHPD.DAT",
    r"DUMMY012345678901234\DUMMY1.PNG",
    r"DUMMY012345678901234\DUMMY2.PNG",
    r"DUMMY012345678901234\DUMMY3.PNG",
]


def _crc16_table():
    """CRC-16/ARC (module offset 0xF550)."""
    table = []
    for i in range(256):
        crc = i
        for _ in range(8):
            crc = (crc >> 1) ^ 0xA001 if crc & 1 else crc >> 1
        table.append(crc)
    return tuple(table)


_CRC16 = _crc16_table()


def crc16(data):
    crc = 0
    for b in data:
        crc = _CRC16[(crc ^ b) & 0xFF] ^ (crc >> 8)
    return crc


def path_md5(name):
    return hashlib.md5(name.upper().encode("utf-16-le")).hexdigest()


def key_of(seed):
    return hashlib.md5(seed).digest()[:15]


def read_catalog(exe, pos):
    size, crc = struct.unpack(
        "<II", ModCipher(expand_key(key_of(CATALOG_SECRET))).decrypt(exe[pos : pos + 8])
    )
    if not 0 < size <= 0x10000 or pos - size < 0:
        raise ValueError(f"catalog trailer at {pos:#x} is not valid (size={size:#x})")
    cat = cbc(ModCipher(expand_key(key_of(CATALOG_SECRET))), exe[pos - size : pos])
    if zlib.crc32(cat) & 0xFFFFFFFF != crc:
        raise ValueError("catalog crc mismatch")
    return cat


def parse_catalog(cat):
    off1, cnt1, off2, cnt2 = struct.unpack_from("<4I", cat, 0)

    def cstr(at):
        return cat[at : cat.index(b"\0", at)].decode("ascii")

    streams = []
    for i in range(cnt1):
        offset, name_at = struct.unpack_from("<2I", cat, off1 + 8 * i)
        streams.append({"offset": offset, "name": cstr(name_at), "key": None})
    for i in range(cnt2):
        _id, name_at, digest = struct.unpack_from("<2I16s", cat, off2 + 0x18 * i)
        name = cstr(name_at)
        for s in streams:
            if s["name"] == name:
                s["key"] = digest[:15]
    return streams


def open_stream(exe, stream):
    """0x10039D50: the header sits at the stream offset, or one indirection away
    (QUICKBOX magic at +4, then a u32 at +8) when the first header fails STELPACK."""
    base = stream["offset"]
    if stream["key"] is None:
        raise ValueError(f"stream {stream['name']!r} has no key in the catalog")
    cipher = ModCipher(expand_key(stream["key"]))
    if cipher.decrypt(b"\0" * 4 + exe[base + 4 : base + 8]) == QUICKBOX:
        x = struct.unpack_from("<I", exe, base + 8)[0]
        redirect = base + (x - 4 if x >= 4 else x)
    else:
        redirect = base
    candidates = [base, redirect + struct.unpack_from("<I", exe, base)[0]]
    head = b""
    for cand in candidates:
        head_enc = exe[cand : cand + 0x30]
        if len(head_enc) != 0x30:
            break
        head = cbc(cipher, head_enc)
        if head[0x28:0x30] == STELPACK:
            break
    if head[0x28:0x30] != STELPACK:
        raise ValueError(f"stream {stream['name']!r}: STELPACK check failed")
    base = cand
    dir_off, dir_size, _names_off, data_ref, dir_crc, table_off, table_cnt = (
        struct.unpack_from("<7I", head, 0)
    )
    if dir_off + dir_size > base:
        raise ValueError(
            f'stream {stream["name"]!r}: directory block not in front of the header'
        )
    blk = cbc(cipher, exe[dir_off : dir_off + dir_size])
    if zlib.crc32(blk) & 0xFFFFFFFF != dir_crc:
        raise ValueError(f'stream {stream["name"]!r}: directory crc mismatch')
    return {
        "cipher": cipher,
        "blk": blk,
        "delta": base - data_ref,
        "records": [
            struct.unpack_from("<I", blk, table_off + 4 * i)[0]
            for i in range(table_cnt)
        ],
    }


def parse_record(blk, off):
    """0x34-byte header (five u32, MD5[16], crc32, flags, size, count) followed by
    either 12-byte block descriptors or, for directories, child offsets."""
    f0, f4, f8, fc, f10, md5, crc32, flags, size, count = struct.unpack_from(
        "<5I16s4I", blk, off
    )
    rec = {
        "off": off,
        "md5": md5.hex(),
        "flags": flags,
        "size": size,
        "count": count,
        "crc32": crc32,
    }
    if flags & 0x80000000:
        rec["children"] = [
            struct.unpack_from("<I", blk, off + 0x34 + 4 * i)[0] for i in range(count)
        ]
    else:
        rec["blocks"] = [
            struct.unpack_from("<HHHHI", blk, off + 0x34 + 12 * i) for i in range(count)
        ]
    return rec


def read_file(exe, st, rec):
    out = bytearray()
    for i, (stored, orig, bflags, bcrc, boff) in enumerate(rec["blocks"]):
        pos = boff + st["delta"]
        raw = exe[pos : pos + stored]
        if len(raw) != stored:
            raise ValueError(f'block {i} of {rec["md5"]} is outside the file')
        if bflags & ~6:
            raise ValueError(f'block {i} of {rec["md5"]}: unknown flags {bflags:#x}')
        data = cbc(st["cipher"], raw) if bflags & 4 else raw
        if bflags & 2:
            data = zlib.decompress(data)
        data = data[:orig]
        if crc16(data) != bcrc:
            raise ValueError(
                f'block {i} of {rec["md5"]}: crc16 mismatch '
                f"({crc16(data):#06x} != {bcrc:#06x})"
            )
        out += data
    if len(out) != rec["size"]:
        raise ValueError(f'{rec["md5"]}: size {len(out):#x} != header {rec["size"]:#x}')
    if rec["crc32"] and zlib.crc32(out) & 0xFFFFFFFF != rec["crc32"]:
        raise ValueError(f'{rec["md5"]}: file crc32 mismatch')
    return bytes(out)


def sniff_ext(data):
    if data[:4] == b"YPF\0":
        return ".ypf"
    if data[:4] == b"\x89PNG":
        return ".png"
    if data[:2] == b"MZ":
        return ".dll"
    if data[:4] in (b"\x00\x01\x00\x00", b"true", b"OTTO", b"ttcf"):
        return ".ttf"
    if data.startswith(b"\xef\xbb\xbf[Script Info]"):
        return ".ass"
    return ".bin"


def main():
    ap = argparse.ArgumentParser(
        description="Extract the STELPACK virtual file system from 乐园.exe"
    )
    ap.add_argument("exe", type=Path)
    ap.add_argument("output", type=Path)
    ap.add_argument(
        "--names",
        type=Path,
        help="text file with extra candidate VFS paths, one per line",
    )
    args = ap.parse_args()

    exe = args.exe.read_bytes()
    streams = parse_catalog(read_catalog(exe, len(exe) - 8))
    print(
        f"catalog: {len(streams)} stream(s): " + ", ".join(s["name"] for s in streams),
        flush=True,
    )
    known = {path_md5(p): p for p in KNOWN_PATHS}
    if args.names:
        for line in args.names.read_text(encoding="utf-8").splitlines():
            if line.strip():
                known[path_md5(line.strip())] = line.strip()

    vfs_dir = args.output / "vfs"
    manifest, archives = [], []
    for stream in streams:
        st = open_stream(exe, stream)
        recs = {off: parse_record(st["blk"], off) for off in st["records"] if off}
        parent = {
            child: off for off, rec in recs.items() for child in rec.get("children", [])
        }
        print(
            f'stream {stream["name"]}: delta={st["delta"]:#x} records={len(recs)}',
            flush=True,
        )
        for off, rec in sorted(recs.items()):
            if "blocks" not in rec:
                continue
            data = read_file(exe, st, rec)
            name = known.get(rec["md5"], f'_unnamed/{rec["md5"]}{sniff_ext(data)}')
            target = vfs_dir.joinpath(*name.split("\\"))
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
            entry = {
                "name": name,
                "md5": rec["md5"],
                "size": len(data),
                "blocks": rec["count"],
                "sha256": hashlib.sha256(data).hexdigest(),
                "directory": (
                    known.get(recs[parent[off]]["md5"], recs[parent[off]]["md5"]).split(
                        "\\"
                    )[0]
                    if off in parent
                    else ""
                ),
            }
            if data[:4] == b"YPF\0":
                entry["ypf_entries"] = len(extract_ypf.parse(data)[1])
                archives.append((data, target, entry))
            manifest.append(entry)
            print(
                f'  {len(data):>10} B  blocks={rec["count"]:<4} {name}'
                + (
                    f"  [YPF, {entry['ypf_entries']} entries]"
                    if "ypf_entries" in entry
                    else ""
                ),
                flush=True,
            )

    for data, target, entry in archives:
        version, entries = extract_ypf.parse(data)
        tops = collections.Counter(
            (
                PurePosixPath(e["path"]).parts[0]
                if len(PurePosixPath(e["path"]).parts) > 1
                else target.stem
            )
            for e in entries
        )
        dest = args.output / tops.most_common(1)[0][0]
        version, entries_out = extract_ypf.extract(data, dest, source=str(target))
        entry["unpacked_to"] = str(dest)
        print(
            f"  {target.name}: YPF v{version}, {len(entries_out)} entries verified -> {dest}",
            flush=True,
        )

    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / "vfs_manifest.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    main()
