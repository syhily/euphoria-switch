#!/usr/bin/env python3
"""Flatten every JSON evidence file into `<name>.flat.tsv` (`path<TAB>value`) so Rust tests can
read them without a JSON parser (RE-GOAL.md phase Ⅰ). `path` is the dotted route to the leaf,
`value` the compact JSON of the scalar or list (lists parse with the small `ints`/`floats` helpers
in the Rust test modules). Run after the suites; SHA256SUMS covers the output.
"""

import json

from common import EVIDENCE_ROOT

SKIP = {"corpus_coverage_audit.json", "strict-review-summary.json", "sdk_game_map.json"}


def leaves(obj, prefix=""):
    if isinstance(obj, dict):
        for key, value in obj.items():
            yield from leaves(value, f"{prefix}.{key}" if prefix else str(key))
    elif isinstance(obj, list) and any(isinstance(item, dict) for item in obj):
        for index, item in enumerate(obj):
            yield from leaves(item, f"{prefix}.{index}")
    else:
        yield prefix, obj


def main():
    written = 0
    for path in sorted(EVIDENCE_ROOT.glob("*.json")):
        if path.name in SKIP:
            continue
        obj = json.loads(path.read_text())
        rows = [
            (p, json.dumps(v, separators=(",", ":"), ensure_ascii=False))
            for p, v in leaves(obj)
        ]
        dst = path.with_name(path.stem + ".flat.tsv")
        dst.write_text("".join(f"{p}\t{v}\n" for p, v in rows), encoding="utf-8")
        written += 1
    print(f"flattened {written} evidence files")


if __name__ == "__main__":
    main()
