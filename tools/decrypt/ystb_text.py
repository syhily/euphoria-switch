#!/usr/bin/env python3
"""Dump the text of YU-RIS YSTB (v474) scripts to UTF-8.

YSTB layout after the 32-byte header: four regions, each XORed with the 4-byte key
starting at key[0] (engine code at 0x44A963):
    A  count * 4       {u8 command id, u8 argc, u16}
    B  sum(argc) * 12  per argument {u8 type, u8 pad, u16, u32 length, u32 offset into C}
    C  data            argument expressions: [tag u8][u16 length][bytes] items,
                       tag 0x4D = quoted string, tag 0xD5 = run of bytes >= 0x80
    D  count * 4       source line number per command

Command 0x5B carries one argument: a whole line of dialogue or narration, as GBK.
"""

import argparse
import json
import struct
from pathlib import Path

XOR_KEY = bytes([0x78, 0x1B, 0x73, 0x30])
DIALOGUE_CMD = 0x5B
STRING_TAG = 0x4D


def xor(buf):
    return bytes(b ^ XOR_KEY[i & 3] for i, b in enumerate(buf))


def load_ybn(data):
    """Return (version, count, region A, region B, region C, region D, file offset of region C)."""
    if data[:4] != b"YSTB":
        raise ValueError("not a YSTB script")
    _magic, version, count, size_a, size_b, size_c, size_d, _r = struct.unpack_from(
        "<8I", data, 0
    )
    base = 0x20
    sizes = (size_a, size_b, size_c, size_d)
    regions = []
    for n in sizes:
        regions.append(xor(data[base : base + n]))
        base += n
    if any(len(r) != n for r, n in zip(regions, sizes)):
        raise ValueError("truncated script")
    return (version, count, *regions, 0x20 + size_a + size_b)


def items(buf):
    i = 0
    while i < len(buf):
        tag = buf[i]
        if tag == 0xD5:
            j = i + 1
            while j < len(buf) and buf[j] >= 0x80:
                j += 1
            yield tag, buf[i + 1 : j]
            i = j
        elif i + 3 > len(buf):
            break
        else:
            n = struct.unpack_from("<H", buf, i + 1)[0]
            yield tag, buf[i + 3 : i + 3 + n]
            i += 3 + n


def decode(raw):
    """Quoted strings are either Shift-JIS (left-over Japanese) or GBK (Chinese)."""
    for enc in ("cp932", "gbk"):
        try:
            text = raw.decode(enc)
        except UnicodeDecodeError:
            continue
        if enc == "cp932" and not any(
            "\u3040" <= ch <= "\u30ff" or "\uff61" <= ch <= "\uff9f" for ch in text
        ):
            continue
        return text.rstrip("\0"), enc
    return raw.rstrip(b"\0").decode("gbk", "replace"), "gbk?"


def commands(ybn):
    version, count, a, b, c, d, c_base = load_ybn(ybn)
    at = 0
    for i in range(count):
        cmd, argc = a[i * 4], a[i * 4 + 1]
        args = []
        for _ in range(argc):
            typ, _pad, _idx, length, offset = struct.unpack_from("<BBHII", b, at)
            at += 12
            args.append((typ, offset, c[offset : offset + length]))
        yield {
            "index": i,
            "id": cmd,
            "line": struct.unpack_from("<I", d, i * 4)[0],
            "args": args,
            "c_base": c_base,
        }
    if at != len(b):
        raise ValueError(f"argument table is {len(b)} bytes but {at} were consumed")


def extract(path):
    """Return (dialogue lines, other non-ASCII strings) for one script."""
    lines, strings = [], []
    for cmd in commands(path.read_bytes()):
        for arg_index, (typ, offset, raw) in enumerate(cmd["args"]):
            if cmd["id"] == DIALOGUE_CMD and arg_index == 0:
                lines.append(
                    {
                        "script": path.name,
                        "cmd": cmd["index"],
                        "line": cmd["line"],
                        "text": raw.decode("gbk"),
                        "file_offset": cmd["c_base"] + offset,
                        "length": len(raw),
                        "xor_phase": offset & 3,
                    }
                )
                continue
            for tag, payload in items(raw):
                if tag != STRING_TAG:
                    continue
                text, enc = decode(payload)
                if any(ord(ch) > 0x7F for ch in text):
                    strings.append(
                        {
                            "script": path.name,
                            "cmd": cmd["index"],
                            "line": cmd["line"],
                            "id": cmd["id"],
                            "arg": arg_index,
                            "arg_type": typ,
                            "text": text,
                            "enc": enc,
                        }
                    )
    return lines, strings


def main():
    ap = argparse.ArgumentParser(description="Dump dialogue text from YSTB scripts")
    ap.add_argument("scripts", type=Path, help="directory of .ybn files")
    ap.add_argument("output", type=Path)
    ap.add_argument("--key", default="781b7330", help="YSTB XOR key, big-endian hex")
    args = ap.parse_args()
    global XOR_KEY
    XOR_KEY = bytes.fromhex(args.key)

    scripts = sorted(args.scripts.glob("*.ybn"))
    out_lines = args.output / "by_script"
    out_lines.mkdir(parents=True, exist_ok=True)
    total = strings_total = with_text = 0
    with open(
        args.output / "scenario_text.txt", "w", encoding="utf-8"
    ) as all_text, open(
        args.output / "scenario_text.jsonl", "w", encoding="utf-8"
    ) as all_json, open(
        args.output / "strings.jsonl", "w", encoding="utf-8"
    ) as str_json:
        for path in scripts:
            lines, strings = extract(path)
            all_text.write(f"===== {path.name}  ({len(lines)} lines) =====\n")
            body = "".join(f"L{rec['line']:<5d} {rec['text']}\n" for rec in lines)
            all_text.write(body)
            if lines:
                with_text += 1
                (out_lines / (path.stem + ".txt")).write_text(body, encoding="utf-8")
            for rec in lines:
                all_json.write(json.dumps(rec, ensure_ascii=False) + "\n")
            for rec in strings:
                str_json.write(json.dumps(rec, ensure_ascii=False) + "\n")
            total += len(lines)
            strings_total += len(strings)
    print(
        f"scripts={len(scripts)} with_dialogue={with_text} dialogue_lines={total} other_strings={strings_total}"
    )


if __name__ == "__main__":
    main()
