#!/usr/bin/env python3
import argparse
import json
from pathlib import Path

GROUPS = ("characters", "choices", "literals", "text")


def load_entries(path):
    entries = []
    with path.open(encoding="utf-8") as source:
        for line_number, line in enumerate(source, 1):
            if not line.strip():
                continue
            try:
                entry = json.loads(line)
            except json.JSONDecodeError as error:
                raise ValueError(f"{path}:{line_number}: {error.msg}") from error
            if not isinstance(entry, dict):
                raise ValueError(f"{path}:{line_number}: each line must contain a JSON object")
            entries.append(entry)
    return entries


def pack(input_dir, output):
    metadata = json.loads((input_dir / "metadata.json").read_text(encoding="utf-8"))
    data = {group: load_entries(input_dir / f"{group}.jsonl") for group in GROUPS[:3]}
    data.update(metadata)
    data["text"] = load_entries(input_dir / "text.jsonl")

    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(
        json.dumps(data, ensure_ascii=False, separators=(",", ":")) + "\n",
        encoding="utf-8",
    )


def main():
    parser = argparse.ArgumentParser(description="Pack editable JSONL translations into translate.json")
    parser.add_argument("--input", type=Path, default=Path("translate"))
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        pack(args.input, args.output)
    except (OSError, ValueError, KeyError, json.JSONDecodeError) as error:
        raise SystemExit(f"failed to pack translations: {error}") from error
    print(f"wrote {args.output}")


if __name__ == "__main__":
    main()
