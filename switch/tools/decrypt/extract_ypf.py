#!/usr/bin/env python3
import argparse
import hashlib
import json
import struct
import zlib
from pathlib import Path, PurePosixPath

SWAPS = [
    (3, 0x48),
    (6, 0x35),
    (9, 0x0B),
    (0x0C, 0x10),
    (0x0D, 0x13),
    (0x11, 0x19),
    (0x15, 0x1B),
    (0x1C, 0x1E),
    (0x20, 0x23),
    (0x26, 0x29),
    (0x2C, 0x2F),
    (0x2E, 0x32),
]
NAME_LEN_TABLE = list(range(256))
for a, b in SWAPS:
    NAME_LEN_TABLE[a], NAME_LEN_TABLE[b] = NAME_LEN_TABLE[b], NAME_LEN_TABLE[a]


def murmur2(data, seed=0):
    m = 0x5BD1E995
    h = (seed ^ len(data)) & 0xFFFFFFFF
    end = len(data) & ~3
    for at in range(0, end, 4):
        k = int.from_bytes(data[at : at + 4], "little")
        k = k * m & 0xFFFFFFFF
        k ^= k >> 24
        k = k * m & 0xFFFFFFFF
        h = h * m & 0xFFFFFFFF
        h ^= k
    tail = data[end:]
    if len(tail) == 3:
        h ^= tail[2] << 16
    if len(tail) >= 2:
        h ^= tail[1] << 8
    if tail:
        h ^= tail[0]
        h = h * m & 0xFFFFFFFF
    h ^= h >> 13
    h = h * m & 0xFFFFFFFF
    h ^= h >> 15
    return h & 0xFFFFFFFF


def parse(data):
    if len(data) < 32 or data[:4] != b"YPF\0":
        raise ValueError("not a YPF archive")
    version, count, index_size = struct.unpack_from("<III", data, 4)
    entries = []
    at = 32
    for index in range(count):
        if at + 5 > len(data):
            raise ValueError(f"truncated index at entry {index}")
        name_hash = struct.unpack_from("<I", data, at)[0]
        name_len = NAME_LEN_TABLE[0xFF - data[at + 4]]
        meta_len = 22 if version >= 479 else 18
        end = at + 5 + name_len + meta_len
        if end > len(data):
            raise ValueError(f"truncated entry {index}")
        raw_name = bytes(b ^ 0xFF for b in data[at + 5 : at + 5 + name_len])
        name = raw_name.decode("cp932")
        meta = at + 5 + name_len
        file_type, compressed, usize, csize = struct.unpack_from("<BBII", data, meta)
        if meta_len == 22:
            offset = struct.unpack_from("<Q", data, meta + 10)[0]
            payload_hash = struct.unpack_from("<I", data, meta + 18)[0]
            hash_kind = "murmur2"
        else:
            offset = struct.unpack_from("<I", data, meta + 10)[0]
            payload_hash = struct.unpack_from("<I", data, meta + 14)[0]
            hash_kind = "adler32"
        if name_hash != zlib.crc32(raw_name) and meta_len == 18:
            raise ValueError(f"name CRC mismatch at entry {index}: {name!r}")
        if offset + csize > len(data):
            raise ValueError(f"payload outside archive at entry {index}: {name!r}")
        entries.append(
            {
                "path": name.replace("\\", "/"),
                "file_type": file_type,
                "compressed": compressed,
                "usize": usize,
                "csize": csize,
                "offset": offset,
                "payload_hash": payload_hash,
                "hash_kind": hash_kind,
            }
        )
        at = end
    if index_size and at not in (index_size, 32 + index_size):
        raise ValueError(
            f"index does not close: parsed {at:#x}, header data start {index_size:#x}"
        )
    return version, entries


def safe_path(root, name):
    path = PurePosixPath(name)
    if path.is_absolute() or ".." in path.parts:
        raise ValueError(f"unsafe archive path: {name}")
    return root.joinpath(*path.parts)


def extract(data, output, source, check_only=False):
    """Verify every entry and optionally write it out; returns (version, manifest)."""
    version, entries = parse(data)
    manifest = []
    for entry in entries:
        stored = data[entry["offset"] : entry["offset"] + entry["csize"]]
        if entry["hash_kind"] == "adler32":
            actual_hash = zlib.adler32(stored) & 0xFFFFFFFF
        else:
            actual_hash = murmur2(stored)
        if actual_hash != entry["payload_hash"]:
            raise ValueError(f"payload hash mismatch: {entry['path']}")
        payload = zlib.decompress(stored) if entry["compressed"] else stored
        if len(payload) != entry["usize"]:
            raise ValueError(f"size mismatch: {entry['path']}")
        manifest.append({**entry, "sha256": hashlib.sha256(payload).hexdigest()})
        if not check_only:
            target = safe_path(output, entry["path"])
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(payload)
    if not check_only:
        output.mkdir(parents=True, exist_ok=True)
        (output / "manifest.json").write_text(
            json.dumps(
                {"source": source, "version": version, "entries": manifest},
                ensure_ascii=False,
                indent=2,
            )
            + "\n",
            encoding="utf-8",
        )
    return version, manifest


def main():
    parser = argparse.ArgumentParser(description="Extract YU-RIS YPF archives")
    parser.add_argument("archive", type=Path)
    parser.add_argument("output", type=Path, nargs="?")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    data = args.archive.read_bytes()
    if not args.check and args.output is None:
        parser.error("output is required unless --check is used")
    version, manifest = extract(
        data, args.output, str(args.archive), check_only=args.check
    )
    print(f"YPF version={version} entries={len(manifest)} verified={len(manifest)}")


if __name__ == "__main__":
    main()
