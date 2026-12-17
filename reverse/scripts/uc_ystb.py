"""YSTB v5 script reader used by the VM task-loop harness.

The 2014 game scripts are XOR-encrypted in four segments with a per-image key
recoverable from the first argument window, the Yu-ris default key, or the game key.
Argument-free scripts have no window key and use the fallback keys. This module decrypts
one `ystNNNNN.ybn` into its pre-bound instruction, argument-window, expression and line-number
segments so the harness can load real scenario script tables instead of synthetic ones.
"""

import struct
from pathlib import Path

DEFAULT_KEY = bytes((0xD3, 0x6F, 0xAC, 0x96))
GAME_KEY = bytes((0x78, 0x1B, 0x73, 0x30))


def _valid(data, key, count, s1, s2, names):
    if len(data) < 0x20 + s1 + s2:
        return False
    try:
        for pc in range(count):
            if (data[0x20 + pc * 4] ^ key[0]) >= len(names):
                return False
        if sum(data[0x20 + pc * 4 + 1] ^ key[1] for pc in range(count)) * 12 != s2:
            return False
    except IndexError:
        return False
    return True


def _xor(segment, key):
    return bytes(b ^ key[i & 3] for i, b in enumerate(segment))


def read_ystb(path, names):
    data = Path(path).read_bytes()
    if data[:4] != b"YSTB":
        raise ValueError(f"{path}: not an YSTB file")
    version = struct.unpack_from("<I", data, 4)[0]
    if 200 < version < 300:
        raise ValueError(f"{path}: YSTB V2 layout is not supported by the task-loop reader")
    count, s1, s2, s3, s4 = struct.unpack_from("<IIIII", data, 8)
    offset = 0x20 + s1
    candidates = []
    if s2 >= 12 and len(data) >= offset + 12:
        candidates.append(data[offset + 8 : offset + 12])
    candidates.extend((DEFAULT_KEY, GAME_KEY, b"\x00\x00\x00\x00"))
    key = next(
        (k for k in candidates if len(k) == 4 and _valid(data, k, count, s1, s2, names)),
        None,
    )
    if key is None:
        raise ValueError(f"{path}: cannot resolve the YSTB XOR key")
    a1 = 0x20 + s1
    a2 = a1 + s2
    a3 = a2 + s3
    end = a3 + s4
    if end > len(data):
        raise ValueError(f"{path}: truncated YSTB segments")
    inst = _xor(data[0x20:a1], key)
    args_index = _xor(data[a1:a2], key)
    args_data = _xor(data[a2:a3], key)
    lines = _xor(data[a3:end], key)
    for slot in range(len(args_index) // 12):
        w = args_index[slot * 12 : slot * 12 + 12]
        ty = struct.unpack_from("<H", w, 2)[0]
        size, off = struct.unpack_from("<II", w, 4)
        if ty != 0 and size > 0 and off + size > len(args_data):
            raise ValueError(f"{path}: argument window {slot} exceeds the expression pool")
    return {
        "version": version,
        "count": count,
        "key": key.hex(),
        "inst": inst,
        "args_index": args_index,
        "args_data": args_data,
        "lines": lines,
    }
