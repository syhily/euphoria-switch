#!/usr/bin/env python3
import argparse
import hashlib
import json
import os
import struct
import sys
import zlib
from pathlib import Path

from paths import (
    EXPECTED_BINARY_SHA256,
    BinaryIdentityError,
    bn_ypf_path,
    extracted_ysbin,
    game_exe_path,
    pe_timestamp,
    sdk_exe_path,
    work_root,
)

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
for _a, _b in SWAPS:
    NAME_LEN_TABLE[_a], NAME_LEN_TABLE[_b] = NAME_LEN_TABLE[_b], NAME_LEN_TABLE[_a]

EXPECTED_YPF_VERSION = 474
EXPECTED_YST_LIST_SIZE = 58438
EXPECTED_YST_LIST_SHA256 = "4812cbdeaa586dc28714a5a59c9c1f31add61c16bbde68b10f6ea4a0490583d8"
EXPECTED_YSC_SHA256 = "522bbe2ba884dcd030456fb4e01c779cf31b8611f52e8f056aa78b7efb644834"
EXPECTED_NO_SCRIPT_INDICES = [30, 31, 66, 69, 70, 113]
EXPECTED_SCRIPT_BODIES = 588
EXPECTED_YSE_ERRORS = 121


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


def parse_ypf_index(buf):
    if len(buf) < 32 or buf[:4] != b"YPF\x00":
        raise ValueError("not a YPF archive (expected magic 'YPF\\0')")
    version, count, index_size = struct.unpack_from("<III", buf, 4)
    entries = []
    at = 32
    meta_len = 22 if version >= 479 else 18
    for index in range(count):
        if at + 5 > len(buf):
            raise ValueError(f"truncated YPF index at entry {index}")
        name_hash = struct.unpack_from("<I", buf, at)[0]
        name_len = NAME_LEN_TABLE[0xFF - buf[at + 4]]
        end = at + 5 + name_len + meta_len
        if end > len(buf):
            raise ValueError(f"truncated YPF entry {index}")
        raw_name = bytes(b ^ 0xFF for b in buf[at + 5 : at + 5 + name_len])
        rel = raw_name.decode("cp932").replace("\\", "/")
        meta = at + 5 + name_len
        file_type, compressed, usize, csize = struct.unpack_from("<BBII", buf, meta)
        if meta_len == 22:
            offset = struct.unpack_from("<Q", buf, meta + 10)[0]
            payload_hash = struct.unpack_from("<I", buf, meta + 18)[0]
            hash_kind = "murmur2"
        else:
            offset = struct.unpack_from("<I", buf, meta + 10)[0]
            payload_hash = struct.unpack_from("<I", buf, meta + 14)[0]
            hash_kind = "adler32"
        if meta_len == 18 and name_hash != zlib.crc32(raw_name) & 0xFFFFFFFF:
            raise ValueError(f"YPF name CRC mismatch at entry {index}: {rel!r}")
        if offset + csize > len(buf):
            raise ValueError(f"YPF payload outside archive: {rel}")
        entries.append(
            {
                "path": rel,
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
        raise ValueError(f"YPF index does not close: {at:#x} vs header {index_size:#x}")
    return version, entries


def read_ypf_entry(buf, entry):
    stored = buf[entry["offset"] : entry["offset"] + entry["csize"]]
    if entry["hash_kind"] == "adler32":
        actual = zlib.adler32(stored) & 0xFFFFFFFF
    else:
        actual = murmur2(stored)
    if actual != entry["payload_hash"]:
        raise ValueError(f"YPF payload hash mismatch: {entry['path']}")
    payload = zlib.decompress(stored) if entry["compressed"] else stored
    if len(payload) != entry["usize"]:
        raise ValueError(f"YPF uncompressed size mismatch: {entry['path']}")
    return payload


def parse_yscm(buf):
    if buf[:4] != b"YSCM":
        raise ValueError(f"ysc.ybn magic is {buf[:4]!r}, expected b'YSCM'")
    version, count, word0c = struct.unpack_from("<III", buf, 4)
    at = 0x10
    commands = []
    for _ in range(count):
        end = buf.index(b"\x00", at)
        name = buf[at:end].decode("ascii")
        argc = buf[end + 1]
        p = end + 2
        args = []
        for _ in range(argc):
            ae = buf.index(b"\x00", p)
            aname = buf[p:ae].decode("ascii")
            flag, kind = buf[ae + 1], buf[ae + 2]
            args.append((aname, flag, kind))
            p = ae + 3
        commands.append({"name": name, "argc": argc, "args": args})
        at = p
    messages_start = at
    messages = []
    for _ in range(37):
        me = buf.index(b"\x00", at)
        messages.append(buf[at:me].decode("cp932"))
        at = me + 1
    key_table = buf[at : at + 0x100]
    at += 0x100
    return {
        "version": version,
        "count": count,
        "word0c": word0c,
        "commands": commands,
        "errno_messages": messages,
        "errno_start": messages_start,
        "key_table_len": len(key_table),
        "consumed": at,
        "size": len(buf),
    }


def parse_yse(buf):
    if buf[:4] != b"YSER":
        raise ValueError(f"yse.ybn magic is {buf[:4]!r}, expected b'YSER'")
    version, count = struct.unpack_from("<II", buf, 4)
    at = 0x10
    errors = []
    for _ in range(count):
        code = struct.unpack_from("<I", buf, at)[0]
        end = buf.index(b"\x00", at + 4)
        text = buf[at + 4 : end].decode("cp932")
        errors.append((code, text))
        at = end + 1
    return {"version": version, "count": count, "errors": errors, "consumed": at, "size": len(buf)}


def parse_ystl(buf, record_tail=20):
    if buf[:4] != b"YSTL":
        raise ValueError(f"yst_list.ybn magic is {buf[:4]!r}, expected b'YSTL'")
    version, count = struct.unpack_from("<II", buf, 4)
    at = 0x0C
    records = []
    for _ in range(count):
        idx, name_len = struct.unpack_from("<II", buf, at)
        name = buf[at + 8 : at + 8 + name_len].decode("cp932")
        tail = buf[at + 8 + name_len : at + 8 + name_len + record_tail]
        fields = struct.unpack("<" + "I" * (record_tail // 4), tail)
        records.append({"index": idx, "name": name, "tail_fields": list(fields)})
        at += 8 + name_len + record_tail
    return {"version": version, "count": count, "records": records, "consumed": at, "size": len(buf)}


def verify_extracted_fingerprints(ysbin_dir):
    ysbin_dir = Path(ysbin_dir)
    errors = []
    hashes = {}

    def record_hash(name, data):
        hashes[name] = {"size": len(data), "sha256": hashlib.sha256(data).hexdigest()}

    required = ["ysc.ybn", "yse.ybn", "yst_list.ybn", "ysl.ybn", "ysv.ybn"]
    for name in required:
        p = ysbin_dir / name
        if not p.is_file():
            errors.append(f"missing extracted file {p}")
            return hashes, errors
        record_hash(name, p.read_bytes())

    ysc_bytes = (ysbin_dir / "ysc.ybn").read_bytes()
    if hashlib.sha256(ysc_bytes).hexdigest() != EXPECTED_YSC_SHA256:
        errors.append("ysc.ybn SHA-256 differs from §0.2 expected value")
    ysc = parse_yscm(ysc_bytes)
    if ysc["version"] != 474 or ysc["count"] != 104:
        errors.append(f"ysc.ybn version/count {ysc['version']}/{ysc['count']} != 474/104")

    yl_bytes = (ysbin_dir / "yst_list.ybn").read_bytes()
    yl_sha = hashlib.sha256(yl_bytes).hexdigest()
    if len(yl_bytes) != EXPECTED_YST_LIST_SIZE or yl_sha != EXPECTED_YST_LIST_SHA256:
        errors.append(
            f"yst_list.ybn size/SHA-256 {len(yl_bytes)}/{yl_sha} differs from §0.2 expected "
            f"{EXPECTED_YST_LIST_SIZE}/{EXPECTED_YST_LIST_SHA256}"
        )
    yl = parse_ystl(yl_bytes, record_tail=20)
    if yl["consumed"] != len(yl_bytes) or yl["count"] != 594:
        errors.append(f"yst_list.ybn count/consumed {yl['count']}/{yl['consumed']} != 594/{len(yl_bytes)}")
    no_script = [
        r["index"]
        for r in yl["records"]
        if r["tail_fields"][2] == 0xFFFFFFFF and r["tail_fields"][3] == 0xFFFFFFFF
    ]
    if no_script != EXPECTED_NO_SCRIPT_INDICES:
        errors.append(f"yst_list no-script indices {no_script} != {EXPECTED_NO_SCRIPT_INDICES}")

    script_files = sorted(p for p in ysbin_dir.glob("yst[0-9]*.ybn") if p.name[3:8].isdigit())
    if len(script_files) != EXPECTED_SCRIPT_BODIES:
        errors.append(f"standalone ystNNNNN.ybn count {len(script_files)} != {EXPECTED_SCRIPT_BODIES}")
    disk_indices = {int(p.name[3:8]) for p in script_files}
    manifest_script_indices = {r["index"] for r in yl["records"]} - set(no_script)
    if disk_indices != manifest_script_indices:
        errors.append("standalone ystNNNNN.ybn index set differs from YSTL has_script indices")

    yse_bytes = (ysbin_dir / "yse.ybn").read_bytes()
    yse = parse_yse(yse_bytes)
    if yse["count"] != EXPECTED_YSE_ERRORS or len(yse["errors"]) != EXPECTED_YSE_ERRORS:
        errors.append(f"yse.ybn error count {yse['count']} != {EXPECTED_YSE_ERRORS}")
    if yse["consumed"] != len(yse_bytes):
        errors.append(f"yse.ybn consumed {yse['consumed']} != file size {yse['size']}")

    return hashes, errors, ysc, yse, yl


def extract_bn_archive(ypf_file, ysbin_dir, check_only=False):
    buf = Path(ypf_file).read_bytes()
    version, entries = parse_ypf_index(buf)
    if version != EXPECTED_YPF_VERSION:
        raise ValueError(f"{ypf_file}: YPF version {version} != {EXPECTED_YPF_VERSION}")
    wanted = {}
    for entry in entries:
        rel = entry["path"]
        base = Path(rel).name
        if not rel.lower().startswith("ysbin/") or not base.lower().endswith(".ybn"):
            continue
        payload = read_ypf_entry(buf, entry)
        wanted[base] = payload

    ysbin_dir = Path(ysbin_dir)
    extracted_count = 0
    if not check_only:
        ysbin_dir.mkdir(parents=True, exist_ok=True)
        for base, payload in sorted(wanted.items()):
            target = ysbin_dir / base
            if target.is_file() and target.read_bytes() == payload:
                continue
            target.write_bytes(payload)
            extracted_count += 1

    hashes, errors, ysc, yse, yl = verify_extracted_fingerprints(ysbin_dir)
    return version, len(wanted), extracted_count, hashes, errors


def main(argv=None):
    parser = argparse.ArgumentParser(description="Bootstrap self-contained reverse-engineering inputs into reverse/.work/")
    parser.add_argument("--sdk-exe", type=Path)
    parser.add_argument("--game-exe", type=Path)
    parser.add_argument("--game-data", type=Path)
    parser.add_argument("--local-config", type=Path)
    parser.add_argument("--work", type=Path, help="override reverse/.work root")
    parser.add_argument("--check-only", action="store_true", help="verify already-extracted files without writing")
    parser.add_argument("--allow-unverified-binary", action="store_true")
    parser.add_argument("--manual-dir", type=Path, help="optional SDK manual html directory (also YURIS_MANUAL_DIR) for optional manual reference checks")
    parser.add_argument("--skip-executables", action="store_true", help="extract game data without requiring exe files (not recommended)")
    args = parser.parse_args(argv)

    cli_ns = argparse.Namespace(
        sdk_exe=args.sdk_exe,
        game_exe=args.game_exe,
        game_data=args.game_data,
    )
    work = args.work.expanduser().resolve() if args.work else work_root()
    manual_dir = args.manual_dir or (Path(os.environ["YURIS_MANUAL_DIR"]) if os.environ.get("YURIS_MANUAL_DIR") else None)
    if manual_dir is not None:
        manual_dir = manual_dir.expanduser()
        if not (manual_dir / "cg" / "cg.html").is_file() and not (manual_dir / "cgact" / "cgact.html").is_file() and not manual_dir.is_dir():
            print(f"[FAIL] --manual-dir directory not found: {manual_dir}", file=sys.stderr)
            return 1
        found_html = list(manual_dir.rglob("*.html")) if manual_dir.is_dir() else []
        print(f"[OK] Optional manual directory: {manual_dir} ({len(found_html)} HTML files found)")
    ysbin_dir = work / "extracted" / "ysbin"

    try:
        if not args.skip_executables:
            sdk_path = sdk_exe_path(
                verify=True,
                allow_unverified=args.allow_unverified_binary,
                cli_opts=cli_ns,
            )
            game_path = game_exe_path(
                verify=True,
                allow_unverified=args.allow_unverified_binary,
                cli_opts=cli_ns,
            )
            sdk_ts = pe_timestamp(sdk_path)
            game_ts = pe_timestamp(game_path)
            print(f"[OK] SDK exe: {sdk_path} SHA-256 verified, TimeDateStamp={sdk_ts}")
            print(f"[OK] Game exe: {game_path} SHA-256 verified, TimeDateStamp={game_ts}")
        ypf_file = bn_ypf_path(cli_opts=cli_ns)
        if not ypf_file.is_file():
            raise FileNotFoundError(f"game archive bn.ypf not found under {ypf_file} (pass --game-data)")
        print(f"[OK] Game data archive: {ypf_file}")
        version, entry_count, written, hashes, errors = extract_bn_archive(
            ypf_file, ysbin_dir, check_only=args.check_only
        )
    except (BinaryIdentityError, OSError, ValueError, KeyError) as exc:
        print(f"[FAIL] bootstrap: {exc}", file=sys.stderr)
        return 1

    if errors:
        for err in errors:
            print(f"[FAIL] bootstrap fingerprint: {err}", file=sys.stderr)
        return 1

    manifest = {
        "source_archive": str(ypf_file),
        "source_archive_sha256": hashlib.sha256(ypf_file.read_bytes()).hexdigest(),
        "ypf_version": version,
        "ysbin_entries_in_archive": entry_count,
        "ysbin_dir": str(ysbin_dir),
        "script_bodies": 588,
        "no_script_indices": EXPECTED_NO_SCRIPT_INDICES,
        "ysc": {"version": 474, "commands": 104, "sha256": hashes["ysc.ybn"]["sha256"]},
        "yse": {"errors": 121},
        "yst_list": {"size": EXPECTED_YST_LIST_SIZE, "sha256": hashes["yst_list.ybn"]["sha256"]},
        "files": hashes,
    }
    if not args.check_only:
        work.mkdir(parents=True, exist_ok=True)
        manifest_path = work / "manifest.json"
        manifest_path.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    else:
        manifest_path = work / "manifest.json"

    print(
        f"[OK] ysbin verified at {ysbin_dir}: YPF v{version}, {entry_count} .ybn entries, "
        f"{written} newly written, 588 script bodies, ysc 104 commands, yse 121 errors, "
        f"yst_list 594 records (6 without body: {EXPECTED_NO_SCRIPT_INDICES})"
    )
    print(f"[OK] Manifest: {manifest_path}")
    print("Next steps:")
    print("  python3 reverse/scripts/verify_doc_claims.py")
    print("  python3 reverse/scripts/verify_doc_claims.py --with-binaries")
    print("  python3 reverse/scripts/verify_doc_claims.py --with-unicorn")
    return 0


if __name__ == "__main__":
    sys.exit(main())
