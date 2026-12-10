#!/usr/bin/env python3
"""Dump the reference corpora beside patch/translate/text.jsonl.

  text.jp.jsonl     the game's original Japanese line for every translation key
  text.human.jsonl  the original human localization (old Chinese patch) of the
                    same lines

Sources
  Japanese : target/review/segments/seg*.tsv — the review pipeline's canonical
             Japanese corpus, one line per key in corpus order.
  Human    : extracted/text/scenario_text.jsonl, keyed by (ystNNNNN.ybn, cmd).
             The human dump's cmd corresponds to our key's pc; the two sides
             were verified 1:1 across all 453 scripts (tools/humanalign.py).

Output rows keep text.jsonl's identity fields and line order, so all three
files are row-for-row joinable.  The runtime packer (yu-translate) only reads
characters/choices/literals/text.jsonl by exact filename, so these reference
files never reach the bundled translate.json.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TEXT_PATH = ROOT / "patch/translate/text.jsonl"
SEG_DIR = ROOT / "target/review/segments"
HUMAN_PATH = ROOT / "extracted/text/scenario_text.jsonl"
OUT_JP = ROOT / "patch/translate/text.jp.jsonl"
OUT_HUMAN = ROOT / "patch/translate/text.human.jsonl"


def dumps(obj: dict) -> str:
    return json.dumps(obj, ensure_ascii=False, sort_keys=True)


def main() -> int:
    rows = [json.loads(raw) for raw in
            TEXT_PATH.read_text(encoding="utf-8").splitlines()]

    jp: dict[str, str] = {}
    for path in sorted(SEG_DIR.glob("seg*.tsv")):
        for raw in path.read_text(encoding="utf-8").splitlines():
            parts = raw.split("\t")
            if len(parts) >= 3 and parts[1] not in jp:
                jp[parts[1]] = parts[2]

    human: dict[tuple[int, int], str] = {}
    import re
    script_re = re.compile(r"^yst(\d+)\.ybn$", re.IGNORECASE)
    for raw in HUMAN_PATH.read_text(encoding="utf-8").splitlines():
        item = json.loads(raw)
        m = script_re.match(item["script"])
        if not m:
            continue
        slot = (int(m.group(1)), int(item["cmd"]))
        if slot not in human:
            human[slot] = item["text"]

    missing_jp = [r["key"] for r in rows if r["key"] not in jp]
    missing_human = [r["key"] for r in rows
                     if (r["script_id"], r["pc"]) not in human]
    if missing_jp:
        print(f"ERROR: {len(missing_jp)} keys missing Japanese source "
              f"(first: {missing_jp[:3]})", file=sys.stderr)
        return 1
    if missing_human:
        print(f"ERROR: {len(missing_human)} keys missing human translation "
              f"(first: {missing_human[:3]})", file=sys.stderr)
        return 1

    identity = ("codec", "key", "line", "pc", "script_id", "source", "unit")
    with OUT_JP.open("w", encoding="utf-8") as fjp, \
            OUT_HUMAN.open("w", encoding="utf-8") as fh:
        for row in rows:
            base = {k: row[k] for k in identity if k in row}
            fjp.write(dumps({**base, "japanese": jp[row["key"]]}) + "\n")
            fh.write(dumps({**base,
                            "human": human[(row["script_id"], row["pc"])]}) + "\n")

    print(f"wrote {OUT_JP.relative_to(ROOT)} ({len(rows)} rows)")
    print(f"wrote {OUT_HUMAN.relative_to(ROOT)} ({len(rows)} rows)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
