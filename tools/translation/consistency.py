#!/usr/bin/env python3
import argparse
import json
from collections import Counter, defaultdict
from pathlib import Path

NAME_VARIANTS = {
    "恵輔": "惠辅",
    "凜音": "凛音",
    "合歓": "合欢",
}


def main():
    parser = argparse.ArgumentParser(description="Unify repeated system announcements in translation shards")
    parser.add_argument("--work", type=Path, default=Path("target/translation"))
    args = parser.parse_args()
    manifest = json.loads((args.work / "manifest.json").read_text(encoding="utf-8"))
    source_dir = args.work / "shards" / "source"
    result_dir = args.work / "shards" / "translated"

    occurrences = defaultdict(list)
    for filename in manifest["shards"]:
        source = json.loads((source_dir / filename).read_text(encoding="utf-8"))
        result = json.loads((result_dir / filename).read_text(encoding="utf-8"))
        translations = {entry["key"]: entry["translation"] for entry in result["entries"]}
        for entry in source["entries"]:
            text = entry["text"]
            translation = translations[entry["key"]]
            if text.startswith("合成声") and translation:
                occurrences[text].append((filename, entry["key"], translation))

    changed = 0
    phrases = 0
    for text, entries in occurrences.items():
        variants = {translation for _, _, translation in entries}
        if len(variants) < 2:
            continue
        counts = Counter(translation for _, _, translation in entries)
        canonical = min(counts, key=lambda translation: (-counts[translation], len(translation), translation))
        for filename, key, translation in entries:
            if translation == canonical:
                continue
            path = result_dir / filename
            result = json.loads(path.read_text(encoding="utf-8"))
            for entry in result["entries"]:
                if entry["key"] == key:
                    entry["translation"] = canonical
                    entry["notes"] = f"{entry.get('notes', '')}; system-consistency".strip("; ")
            path.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
            changed += 1
        phrases += 1

    for filename in manifest["shards"]:
        path = result_dir / filename
        result = json.loads(path.read_text(encoding="utf-8"))
        dirty = False
        for entry in result["entries"]:
            translation = entry["translation"]
            for old, new in NAME_VARIANTS.items():
                if old in translation:
                    translation = translation.replace(old, new)
            if translation != entry["translation"]:
                entry["translation"] = translation
                dirty = True
        if dirty:
            path.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    print(f"unified {phrases} announcements across {changed} entries")


if __name__ == "__main__":
    main()
