#!/usr/bin/env python3
import argparse
import json
import re
from pathlib import Path

JAPANESE = re.compile(r"[\u3040-\u30ff\u3400-\u9fff]")
SCHEMA = "euphoria-translation-shard-1"


def has_japanese(value):
    return bool(JAPANESE.search(str(value or "")))


def compact(row, fields=("script_id", "pc", "line", "command", "context")):
    item = {"key": row["key"], "text": row.get("text", "")}
    for field in fields:
        if field in row:
            item[field] = row[field]
    item["translation"] = ""
    return item


def shard_rows(group, rows, size, source_file, output_dir):
    paths = []
    for shard_index, start in enumerate(range(0, len(rows), size)):
        chunk = rows[start : start + size]
        shard_id = f"{group}-{shard_index:03d}"
        payload = {
            "schema": SCHEMA,
            "id": shard_id,
            "group": group,
            "source_file": source_file,
            "context_before": rows[max(0, start - 4) : start],
            "context_after": rows[start + size : start + size + 4],
            "entries": chunk,
        }
        path = output_dir / f"{shard_id}.json"
        path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        paths.append(path)
    return paths


def main():
    parser = argparse.ArgumentParser(description="Prepare Euphoria translation analysis and shards")
    parser.add_argument("--source", type=Path, default=Path("target/script-export/translate.json"))
    parser.add_argument("--work", type=Path, default=Path("target/translation"))
    parser.add_argument("--shard-size", type=int, default=240)
    args = parser.parse_args()

    data = json.loads(args.source.read_text(encoding="utf-8"))
    analysis = args.work / "analysis"
    shard_dir = args.work / "shards" / "source"
    analysis.mkdir(parents=True, exist_ok=True)
    shard_dir.mkdir(parents=True, exist_ok=True)

    characters = [row for row in data["characters"] if has_japanese(row["display"]) or has_japanese(row["name"])]
    choices = [compact(row) for row in data["choices"] if has_japanese(row["text"])]
    literals = [compact(row) for row in data["literals"] if has_japanese(row["text"])]
    body = [compact(row) for row in data["text"] if has_japanese(row["text"])]

    (analysis / "characters.json").write_text(
        json.dumps(characters, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    (analysis / "choices.json").write_text(
        json.dumps(choices, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    (analysis / "ui-literals.json").write_text(
        json.dumps(literals, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )

    character_lines = [
        f"{row['key']}\t{row['display']}\t{row['name']}" for row in characters
    ]
    (analysis / "characters.tsv").write_text("\n".join(character_lines) + "\n", encoding="utf-8")

    by_script = {}
    for row in data["text"]:
        by_script.setdefault(row["script_id"], []).append(row)
    route_lines = []
    for script_id, rows in sorted(by_script.items()):
        japanese = [row for row in rows if has_japanese(row["text"])]
        if not japanese:
            continue
        route_lines.append(
            "\t".join(
                [
                    str(script_id),
                    str(len(japanese)),
                    rows[0]["script_path"],
                    japanese[0]["text"],
                    japanese[-1]["text"],
                ]
            )
        )
    (analysis / "routes.tsv").write_text("\n".join(route_lines) + "\n", encoding="utf-8")

    opening = by_script.get(138, [])
    (analysis / "opening.txt").write_text(
        "\n".join(f"{row['key']}\t{row['text']}" for row in opening) + "\n",
        encoding="utf-8",
    )

    special_entries = []
    for row in characters:
        for field in ("display", "name"):
            if has_japanese(row[field]):
                special_entries.append(
                    {
                        "key": f"{row['key']}:{field}",
                        "text": row[field],
                        "translation": "",
                    }
                )
    special_entries.extend(choices)

    paths = []
    paths.extend(shard_rows("body", body, args.shard_size, str(args.source), shard_dir))
    paths.extend(shard_rows("literal", literals, args.shard_size, str(args.source), shard_dir))
    paths.extend(shard_rows("special", special_entries, args.shard_size, str(args.source), shard_dir))

    manifest = {
        "schema": SCHEMA,
        "source": str(args.source),
        "counts": {
            "characters": len(characters),
            "choices": len(choices),
            "literals": len(literals),
            "body": len(body),
            "special": len(special_entries),
            "total": len(body) + len(literals) + len(special_entries),
        },
        "shards": [path.name for path in paths],
    }
    (args.work / "manifest.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(json.dumps(manifest["counts"], ensure_ascii=False))
    print(f"wrote {len(paths)} shards to {shard_dir}")


if __name__ == "__main__":
    main()
