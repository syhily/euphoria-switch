#!/usr/bin/env python3
"""Export a read-aloud batch with the current translations in reading order."""

from __future__ import annotations

import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ORDER = ROOT / "target/review/order.tsv"
TEXT = ROOT / "patch/translate/text.jsonl"
SCENES = ROOT / "patch/translate/docs/scene-index.tsv"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("start", type=int)
    parser.add_argument("end", type=int)
    parser.add_argument("--out", required=True)
    args = parser.parse_args()

    translations: dict[str, str] = {}
    script_of: dict[str, int] = {}
    for raw in TEXT.open(encoding="utf-8"):
        record = json.loads(raw)
        translations[record["key"]] = record.get("translation") or ""
        script_of[record["key"]] = record["script_id"]

    scenes: dict[int, tuple[str, str, str, str, str]] = {}
    with SCENES.open(encoding="utf-8") as handle:
        next(handle)
        for raw in handle:
            parts = raw.rstrip("\n").split("\t")
            if len(parts) < 7:
                continue
            scenes[int(parts[0])] = (parts[1], parts[2], parts[3], parts[4], parts[6])

    lines: list[str] = []
    last: int | None = None
    with ORDER.open(encoding="utf-8") as handle:
        for raw in handle:
            index, key, _path, _line, _pc, fallback = raw.rstrip("\n").split("\t", 5)
            index = int(index)
            if index < args.start:
                continue
            if index > args.end:
                break
            script_id = script_of[key]
            if script_id != last:
                segment, first, last_line, _total, speakers = scenes[script_id]
                lines.append(f"=== s{script_id} {segment} {first}-{last_line} {speakers}")
                last = script_id
            lines.append(f"{index}\t{key}\t{translations.get(key, fallback)}")

    Path(args.out).write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"{args.out}: {len(lines)} lines ({args.start}-{args.end})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
