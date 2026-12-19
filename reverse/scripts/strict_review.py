#!/usr/bin/env python3
import os, re, struct, json, collections
from pathlib import Path
from common import WORK_ROOT, EVIDENCE_ROOT, COMMAND_ROOT
from paths import extracted_root

ROOT = extracted_root(WORK_ROOT)
from paths import results_dir
OUT = str(results_dir())
Path(OUT).mkdir(parents=True, exist_ok=True)
KEY = bytes.fromhex("781b7330")
PATHS = (COMMAND_ROOT / "YST-LIST-GAME.txt").read_text().splitlines()
CMD = {}
KW = {}
for line in (COMMAND_ROOT / "YSC-GAME-0474.txt").open():
    m = re.match(r"\s*(\d+) (\S+)\s+\(\s*(\d+)\)\s*(.*)", line)
    if not m:
        continue
    c = int(m.group(1))
    CMD[c] = m.group(2)
    KW[c] = {
        int(x.group(1)): x.group(2) for x in re.finditer(r"(\d+):([^ ]+)", m.group(4))
    }


def xor(b):
    return bytes(x ^ KEY[i & 3] for i, x in enumerate(b))


def load(path):
    d = open(path, "rb").read()
    if d[:4] != b"YSTB":
        return None
    ver, count, s1, s2, s3, s4 = struct.unpack_from("<6I", d, 4)
    a1 = 0x20 + s1
    a2 = a1 + s2
    a3 = a2 + s3
    end = a3 + s4
    if not (400 <= ver < 500) or end > len(d) or count * 4 > s1:
        return None
    return ver, count, xor(d[0x20:a1]), xor(d[a1:a2]), xor(d[a2:a3]), xor(d[a3:end])


def packets(b):
    out = []
    i = 0
    while i < len(b):
        if i + 3 > len(b):
            raise ValueError(f"truncated packet header at {i}/{len(b)}")
        tag = b[i]
        n = struct.unpack_from("<H", b, i + 1)[0]
        if i + 3 + n > len(b):
            raise ValueError(f"truncated packet {tag:02x} length {n} at {i}/{len(b)}")
        out.append((tag, b[i + 3 : i + 3 + n]))
        i += 3 + n
    return out


def value(b):
    try:
        ps = packets(b)
    except Exception as e:
        return ("PARSE_ERROR", str(e))
    if len(ps) != 1:
        return ("expr", [(f"{t:02x}", d.hex()) for t, d in ps])
    tag, d = ps[0]
    try:
        if tag == 0x42 and len(d) == 1:
            return ("const", struct.unpack("<b", d)[0])
        if tag == 0x49 and len(d) == 4:
            return ("const", struct.unpack("<i", d)[0])
        if tag == 0x4C and len(d) == 8:
            return ("const", struct.unpack("<q", d)[0])
        if tag == 0x57 and len(d) == 2:
            return ("const", struct.unpack("<h", d)[0])
        if tag == 0x46 and len(d) == 8:
            return ("const", struct.unpack("<d", d)[0])
        if tag == 0x4D:
            return ("str", d.decode("cp932", "backslashreplace"))
        if tag in (0x48, 0x56, 0x76) and len(d) >= 3:
            return ("ref", tag, d[0], struct.unpack_from("<H", d, 1)[0])
    except Exception as e:
        return ("PARSE_ERROR", str(e))
    return ("expr", [(f"{tag:02x}", d.hex())])


def fmt(v):
    if v[0] == "const":
        return str(v[1])
    if v[0] == "str":
        return repr(v[1])
    if v[0] == "ref":
        return f"ref(tag={v[1]:02x},scope={v[2]},slot={v[3]})"
    if v[0] == "PARSE_ERROR":
        return "ERROR:" + v[1]
    return "expr(" + ",".join(t + ":" + d for t, d in v[1]) + ")"


TARGET = {
    20: "SIZE",
    21: "SIZE2",
    23: "SIZE4",
    25: "ROTATION",
    27: "SAIDO",
    37: "RESIZE",
    56: "BNO",
    58: "COPY",
    59: "COPY2",
}
counts = collections.Counter()
values = collections.defaultdict(collections.Counter)
sites = []
errors = []
lets = []
cginfo = collections.Counter()
totals = collections.Counter()
target_commands = []
font_commands = []
sd_calls = []
for root, _, files in os.walk(ROOT):
    for fn in files:
        if not (fn.startswith("yst") and fn.endswith(".ybn")):
            continue
        r = load(os.path.join(root, fn))
        if not r:
            continue
        ver, n, inst, aidx, adata, lines = r
        m = re.search(r"\d+", fn)
        if not m:
            continue
        idx = int(m.group())
        path = PATHS[idx] if idx < len(PATHS) else fn
        at = 0
        for pc in range(n):
            cmd, argc = inst[pc * 4], inst[pc * 4 + 1]
            totals[cmd] += 1
            records = []
            for k in range(argc):
                if at + 12 > len(aidx):
                    errors.append((path, pc, "arg index overrun"))
                    break
                kind, b1, scratch, alen, aoff = struct.unpack_from("<BBHII", aidx, at)
                at += 12
                if aoff + alen > len(adata):
                    errors.append((path, pc, "arg data overrun"))
                    continue
                raw = adata[aoff : aoff + alen]
                v = value(raw)
                if v[0] == "PARSE_ERROR":
                    errors.append((path, pc, k, v[1]))
                records.append((kind, v, raw))
            line = (
                struct.unpack_from("<I", lines, pc * 4)[0]
                if pc * 4 + 4 <= len(lines)
                else -1
            )
            if (
                cmd == 29
                and records
                and any(
                    x in fmt(records[0][1])
                    for x in ("es.CM.SD.SET", "es.SP.SD.SET", "es.EF.COM.SD")
                )
            ):
                sd_calls.append(
                    (
                        path,
                        pc,
                        line,
                        " ".join(
                            f"{KW[29].get(k,k)}={fmt(v)}" for k, v, raw in records
                        ),
                    )
                )
            if cmd in (21, 22):
                font_commands.append(
                    (
                        path,
                        pc,
                        line,
                        CMD[cmd],
                        " ".join(
                            f"{KW[cmd].get(k,k)}={fmt(v)}" for k, v, raw in records
                        ),
                    )
                )
            if cmd == 2:
                present = set()
                if any(k in TARGET for k, v, raw in records):
                    target_commands.append(
                        (
                            path,
                            pc,
                            line,
                            " ".join(
                                f"{KW[2].get(k,k)}={fmt(v)}" for k, v, raw in records
                            ),
                        )
                    )
                for kind, v, raw in records:
                    if kind in TARGET:
                        name = TARGET[kind]
                        counts[name] += 1
                        present.add(name)
                        values[name][fmt(v)] += 1
                        sites.append((path, pc, line, name, fmt(v), raw.hex()))
                    if kind in (58, 59):
                        present.add(TARGET[kind])
                if 58 in [x[0] for x in records] and 59 in [x[0] for x in records]:
                    errors.append((path, pc, "COPY and COPY2 together"))
            elif cmd == 4:
                for kind, v, raw in records:
                    if kind in (2, 3):
                        cginfo[KW[4][kind]] += 1
            elif cmd == 39:
                for k in range(0, len(records) - 1, 2):
                    tk, tv, traw = records[k]
                    vv = records[k + 1][1]
                    try:
                        tps = packets(traw)
                    except Exception:
                        continue
                    if tps:
                        tag, d = tps[0]
                        if tag in (0x48, 0x56) and len(d) >= 3:
                            slot = struct.unpack_from("<H", d, 1)[0]
                            if slot < 1000:
                                lets.append(
                                    (path, pc, line, tag, d[0], slot, fmt(vv), fmt(tv))
                                )
with open(f"{OUT}/target_sites.tsv", "w") as f:
    f.write("script\tpc\tline\tkeyword\tvalue\traw_hex\n")
    for row in sites:
        f.write("\t".join(map(str, row)) + "\n")
with open(f"{OUT}/system_lets.tsv", "w") as f:
    f.write("script\tpc\tline\ttag\tscope\tslot\trhs\ttarget\n")
    for row in lets:
        f.write("\t".join(map(str, row)) + "\n")
with open(f"{OUT}/target_commands.tsv", "w") as f:
    f.write("script\tpc\tline\targuments\n")
    for row in target_commands:
        f.write("\t".join(map(str, row)) + "\n")
with open(f"{OUT}/font_commands.tsv", "w") as f:
    f.write("script\tpc\tline\tcommand\targuments\n")
    for row in font_commands:
        f.write("\t".join(map(str, row)) + "\n")
with open(f"{OUT}/sd_calls.tsv", "w") as f:
    f.write("script\tpc\tline\targuments\n")
    for row in sd_calls:
        f.write("\t".join(map(str, row)) + "\n")
summary = {
    "commands": sum(totals.values()),
    "target_counts": counts,
    "target_values": {k: dict(v) for k, v in values.items()},
    "cginfo_EA": cginfo,
    "system_let_count": len(lets),
    "system_let_slots": dict(collections.Counter(x[5] for x in lets)),
    "parse_error_count": len(errors),
    "parse_error_note": "The generic all-argument walker treats raw TEXT payloads as packets. Focused CGACT and LET decoders are authoritative; see RE-EUPHORIA.md.",
}
json.dump(
    summary,
    open(f"{OUT}/strict-review-summary.json", "w"),
    indent=2,
    ensure_ascii=False,
    default=dict,
)
print(json.dumps(summary, indent=2, ensure_ascii=False, default=dict))
