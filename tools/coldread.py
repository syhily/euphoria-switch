"""Dump Chinese-only text in reading order for cold reading.

Usage:
  python3 tools/coldread.py 1 700        # global line range
  python3 tools/coldread.py --scene 138  # one script
  python3 tools/coldread.py --list       # scene index with line ranges
"""

import argparse
import csv
import json
import pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
ORDER = ROOT / "target/review/order.tsv"
INDEX = ROOT / "patch/translate/docs/scene-index.tsv"
TEXT = ROOT / "patch/translate/text.jsonl"


def load_translations() -> tuple[dict[str, str], dict[str, str]]:
    out = {}
    sid = {}
    with TEXT.open(encoding="utf-8") as handle:
        for line in handle:
            entry = json.loads(line)
            out[entry["key"]] = entry["translation"]
            sid[entry["key"]] = str(entry["script_id"])
    return out, sid


def load_order() -> list[tuple[int, str, str]]:
    rows = []
    with ORDER.open(encoding="utf-8") as handle:
        for line in handle:
            parts = line.rstrip("\n").split("\t")
            if len(parts) < 4:
                continue
            rows.append((int(parts[0]), parts[1], parts[2]))
    return rows


def load_index() -> dict[str, dict]:
    out = {}
    with INDEX.open(encoding="utf-8") as handle:
        for row in csv.DictReader(handle, delimiter="\t"):
            out[row["script_id"]] = row
    return out


def script_id_of(path: str) -> str:
    return path.split("\\")[-1].split("・")[0]


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("start", nargs="?", type=int)
    parser.add_argument("end", nargs="?", type=int)
    parser.add_argument("--scene", type=int)
    parser.add_argument("--list", action="store_true")
    args = parser.parse_args()

    index = load_index()
    if args.list:
        for sid, row in sorted(index.items(), key=lambda kv: int(kv[0])):
            print(f"{sid}\t{row['first_line']}-{row['last_line']}\t{row['total_lines']}行\tH{row['h_lines']}\t{row['speakers']}")
        return

    order = load_order()
    translations, script_ids = load_translations()

    if args.scene is not None:
        row = index[str(args.scene)]
        start, end = int(row["first_line"]), int(row["last_line"])
    else:
        start = args.start or 1
        end = args.end or order[-1][0]

    current = None
    for number, key, path in order:
        if number < start or number > end:
            continue
        sid = script_ids.get(key) or script_id_of(path)
        if sid != current:
            current = sid
            row = index.get(sid, {})
            speakers = row.get("speakers", "")
            print(f"\n=== s{sid} {row.get('segment','')} {row.get('first_line','')}-{row.get('last_line','')} {speakers}")
        print(f"{number}\t{key}\t{translations.get(key, '')}")


if __name__ == "__main__":
    main()
