#!/usr/bin/env python3
import argparse
import json
import re
from collections import defaultdict
from pathlib import Path

SCHEMA = "euphoria-translation-shard-1"
KANA = re.compile(r"[\u3040-\u30ff]")
FORBIDDEN = set("\n\r\t≪≫・･〟都♪")


def load_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def validate(work, stage="translated", allow_partial=False):
    manifest = load_json(work / "manifest.json")
    source_dir = work / "shards" / "source"
    result_dir = work / "shards" / stage
    errors = []
    translated = {}
    source_text = {}
    stats = {"shards": 0, "entries": 0, "translated": 0, "technical_skip": 0}
    consistency = defaultdict(set)

    for filename in manifest["shards"]:
        source_path = source_dir / filename
        result_path = result_dir / filename
        source = load_json(source_path)
        if not result_path.is_file():
            if allow_partial:
                continue
            errors.append(f"missing shard: {filename}")
            continue

        result = load_json(result_path)
        stats["shards"] += 1
        if result.get("schema") != SCHEMA:
            errors.append(f"{filename}: wrong schema")
        if result.get("id") != source["id"] or result.get("group") != source["group"]:
            errors.append(f"{filename}: id/group mismatch")

        entries = result.get("entries", [])
        keys = [entry.get("key") for entry in entries]
        expected = [entry["key"] for entry in source["entries"]]
        if keys != expected:
            errors.append(f"{filename}: keys are missing, duplicated, or out of order")
            if len(keys) != len(set(keys)):
                errors.append(f"{filename}: duplicate output keys")

        result_by_key = {entry["key"]: entry for entry in entries if "key" in entry}
        for source_entry in source["entries"]:
            key = source_entry["key"]
            text = source_entry["text"]
            source_text[key] = text
            stats["entries"] += 1
            result_entry = result_by_key.get(key)
            if result_entry is None:
                continue
            translation = result_entry.get("translation", "")
            notes = str(result_entry.get("notes", ""))
            technical_skip = "technical-skip" in notes

            if not translation:
                if source["group"] != "literal" or not technical_skip:
                    errors.append(f"{filename}:{key}: empty translation without technical-skip")
                else:
                    stats["technical_skip"] += 1
            else:
                stats["translated"] += 1
                translated[key] = translation
                if source["group"] in {"literal", "special"}:
                    consistency[text].add(translation)

            for char in sorted(FORBIDDEN.intersection(translation)):
                errors.append(f"{filename}:{key}: forbidden character {char!r}")
            if KANA.search(translation):
                errors.append(f"{filename}:{key}: residual Japanese kana")
            if translation and translation.count("■") != text.count("■"):
                errors.append(f"{filename}:{key}: ■ count mismatch")
            if translation.startswith((" ", "\t")) or translation.endswith((" ", "\t")):
                errors.append(f"{filename}:{key}: ASCII leading/trailing whitespace")
            try:
                translation.encode("gbk")
            except UnicodeEncodeError as error:
                errors.append(f"{filename}:{key}: not GBK encodable at {error.start}: {translation!r}")

    for text, variants in consistency.items():
        if len(variants) > 1:
            errors.append(f"inconsistent translation for {text!r}: {sorted(variants)!r}")

    return translated, source_text, stats, errors


def main():
    parser = argparse.ArgumentParser(description="Validate Euphoria translation shards")
    parser.add_argument("--work", type=Path, default=Path("target/translation"))
    parser.add_argument("--stage", default="translated", choices=["translated", "reviewed"])
    parser.add_argument("--allow-partial", action="store_true")
    args = parser.parse_args()
    _, _, stats, errors = validate(args.work, args.stage, args.allow_partial)
    print(json.dumps(stats, ensure_ascii=False))
    for error in errors[:100]:
        print(error)
    if len(errors) > 100:
        print(f"... {len(errors) - 100} more errors")
    raise SystemExit(bool(errors))


if __name__ == "__main__":
    main()
