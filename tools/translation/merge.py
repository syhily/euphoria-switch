#!/usr/bin/env python3
import argparse
import json
from pathlib import Path

from validate import validate


def main():
    parser = argparse.ArgumentParser(description="Merge Euphoria translation shards into translate.json")
    parser.add_argument("--source", type=Path, default=Path("target/script-export/translate.json"))
    parser.add_argument("--work", type=Path, default=Path("target/translation"))
    parser.add_argument("--stage", default="translated", choices=["translated", "reviewed"])
    parser.add_argument("--output", type=Path, default=Path("target/translation/translate.json"))
    parser.add_argument("--allow-partial", action="store_true")
    args = parser.parse_args()

    translations, _, stats, errors = validate(args.work, args.stage, args.allow_partial)
    if errors:
        for error in errors[:100]:
            print(error)
        raise SystemExit(f"validation failed with {len(errors)} errors")

    data = json.loads(args.source.read_text(encoding="utf-8"))
    for row in data["characters"]:
        for field, output_field in (("display", "display_translation"), ("name", "name_translation")):
            key = f"{row['key']}:{field}"
            if key in translations:
                row[output_field] = translations[key]
            row.pop(field, None)
        row.pop("table", None)
    for group in ("choices", "literals", "text"):
        for row in data[group]:
            row["translation"] = translations.get(row["key"], "")
            for field in ("text", "script_path", "command", "context"):
                row.pop(field, None)

    for field in ("project_root", "data_root", "script_key", "script_key_source"):
        data["meta"].pop(field, None)

    data["characters"] = [
        row for row in data["characters"] if row["display_translation"] or row["name_translation"]
    ]
    for group in ("choices", "literals", "text"):
        data[group] = [row for row in data[group] if row["translation"]]

    data["meta"]["translation_status"] = {
        "stage": args.stage,
        "complete": not args.allow_partial,
        **stats,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(
        json.dumps(data, ensure_ascii=False, separators=(",", ":")) + "\n",
        encoding="utf-8",
    )
    print(json.dumps(stats, ensure_ascii=False))
    print(f"wrote {args.output}")


if __name__ == "__main__":
    main()
