#!/usr/bin/env python3
"""Regenerate patch/translate/docs/scene-index.tsv from the text and segments."""

from __future__ import annotations

import argparse
import collections
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TEXT_PATH = ROOT / "patch/translate/text.jsonl"
SEG_DIR = ROOT / "target/review/segments"
DEFAULT_OUT = ROOT / "patch/translate/docs/scene-index.tsv"

H_TERMS = re.compile(
    "肉棒|小穴|精液|龟头|子宫|射精|高潮|绝顶|屁穴|阴道|乳房|乳头|阴蒂|"
    "爱液|调教|凌辱|强奸|侵犯|抽送|顶弄|中出|内射"
)
SPEAKER = re.compile(r"^([^：\s]{1,8})：“")


def load_text() -> tuple[dict[str, str], dict[str, dict]]:
    translations: dict[str, str] = {}
    meta: dict[str, dict] = {}
    with TEXT_PATH.open(encoding="utf-8") as handle:
        for raw in handle:
            if not raw.strip():
                continue
            record = json.loads(raw)
            translations[record["key"]] = record.get("translation") or ""
            meta[record["key"]] = record
    return translations, meta


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default=str(DEFAULT_OUT))
    args = parser.parse_args()

    translations, meta = load_text()
    rows: list[tuple[int, str, str, str]] = []
    for path in sorted(SEG_DIR.glob("seg*.tsv")):
        segment = path.name[:5]
        with path.open(encoding="utf-8") as handle:
            for raw in handle:
                parts = raw.rstrip("\n").split("\t", 3)
                if len(parts) < 4:
                    continue
                rows.append((int(parts[0]), segment, parts[1], translations.get(parts[1], "")))

    by_script: dict[int | None, list[tuple[int, str, str, str]]] = collections.defaultdict(list)
    for row in rows:
        by_script[meta.get(row[2], {}).get("script_id")].append(row)

    output = [
        "script_id\tsegment\tfirst_line\tlast_line\ttotal_lines\th_lines\tspeakers\tsample"
    ]
    for script_id in sorted(by_script, key=lambda value: by_script[value][0][0]):
        group = by_script[script_id]
        texts = [row[3] for row in group if row[3]]
        if not texts:
            continue
        h_lines = sum(1 for text in texts if H_TERMS.search(text))
        speakers = collections.Counter(
            match.group(1) for text in texts for match in [SPEAKER.match(text)] if match
        )
        sample = next((text for text in texts if len(text) >= 8), texts[0])
        output.append(
            "\t".join(
                [
                    str(script_id),
                    group[0][1],
                    str(min(row[0] for row in group)),
                    str(max(row[0] for row in group)),
                    str(len(group)),
                    str(h_lines),
                    "、".join(name for name, _ in speakers.most_common(3)),
                    sample[:50].replace("\t", " "),
                ]
            )
        )

    out_path = Path(args.out)
    out_path.write_text("\n".join(output) + "\n", encoding="utf-8")
    print(f"wrote {out_path} ({len(output) - 1} scripts)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
