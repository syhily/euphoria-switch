#!/usr/bin/env python3
"""Link check between reverse/evidence and the Rust tests (RE-GOAL.md phase Ⅴ guard, used as the
phase Ⅰ worklist).

Debt classes:
  no-consumer   an evidence file listed in reverse/README.md (or present in evidence/) that no
                Rust source reads (include_str!/include_bytes! of that file name)
  hand-copied   a Rust test whose name says it matches 0474/Unicorn vectors but whose body reads
                no evidence file (its expectations were typed in by hand)
Exit status is non-zero when either list is non-empty, so the check can gate a commit.
"""

import re
import sys
from pathlib import Path

from common import EVIDENCE_ROOT, REVERSE_ROOT

ENGINE = REVERSE_ROOT.parent / "crates"
SKIP_EVIDENCE = {
    "SHA256SUMS",
    "corpus_coverage_audit.json",
    "corpus",
    "sdk_game_map.json",
    "strict-review-summary.json",
    "target_commands.tsv",
    "target_sites.tsv",
    "sd_calls.tsv",
    "system_lets.tsv",
    "font_commands.tsv",
    "RESIZE-VECTORS.txt",
    "SIZE-VECTORS.txt",
    "cgact_pixels_game.tsv",
}


def rust_sources():
    for path in ENGINE.rglob("*.rs"):
        if "target" in path.parts or "third_party" in path.parts:
            continue
        yield path


def main():
    sources = {
        path: path.read_text(encoding="utf-8", errors="replace")
        for path in rust_sources()
    }
    included = set()
    for text in sources.values():
        included.update(
            re.findall(r'include_(?:str|bytes)!\(\s*"[^"]*evidence/([^"]+)"', text)
        )
        included.update(
            re.findall(r'include_(?:str|bytes)!\(\s*concat!\([^)]*reverse/evidence/\s*"\s*,\s*"([^"]+)"', text)
        )
        included.update(
            re.findall(r'\bevidence!\(\s*"([^"]+)"\s*\)', text)
        )
        included.update(
            re.findall(r'\brepo_(?:str|bytes)!\(\s*"/reverse/evidence/([^"]+)"\s*\)', text)
        )
        for block in re.findall(r'include_(?:str|bytes)!\(\s*concat!\((.*?)\)\s*\)', text, re.S):
            included.update(
                re.findall(r'reverse/evidence/([^"\n]+)\s*"', block)
            )

    stems = {}
    for path in EVIDENCE_ROOT.iterdir():
        if (
            not path.is_file()
            or path.name in SKIP_EVIDENCE
            or path.name.endswith(".flat.tsv")
        ):
            continue
        stem = path.name.rsplit(".", 1)[0]
        stems.setdefault(stem, []).append(path.name)
    consumed_stems = set()
    for name in included:
        stem = (
            name[: -len(".flat.tsv")]
            if name.endswith(".flat.tsv")
            else name.rsplit(".", 1)[0]
        )
        consumed_stems.add(stem)
    evidence = sorted(stems)
    no_consumer = [name for name in evidence if name not in consumed_stems]

    hand_copied = []
    test_fn = re.compile(
        r"\n\s*(?:pub\s+)?fn\s+([a-z0-9_]+)\s*\([^)]*\)\s*(?:->\s*[^{]+)?\{", re.I
    )
    fn_body = {}
    for path, text in sources.items():
        for match in test_fn.finditer(text):
            start = match.end()
            nxt = re.search(
                r"\n\s*#\[(?:test|cfg\(test\))\]|\n\s*fn\s+[a-z0-9_]+\s*\(",
                text[start:],
            )
            fn_body[(path, match.group(1))] = text[
                start : start + (nxt.start() if nxt else len(text))
            ]

    def linked(path, name, depth=0):
        body = fn_body.get((path, name), "")
        if "evidence/" in body or "evidence!(" in body:
            return True
        if depth == 0:
            for callee in set(re.findall(r"\b([a-z][a-z0-9_]*)\(", body)) - {
                "assert",
                "assert_eq",
                "Some",
                "None",
                "Ok",
                "Err",
                "vec",
                "format",
            }:
                if (path, callee) in fn_body and linked(path, callee, 1):
                    return True
        return False

    pattern = re.compile(
        r"#\[test\][\s\S]*?\n\s*fn\s+([a-z0-9_]*(?:0474|unicorn)[a-z0-9_]*)\s*\(\)\s*\{",
        re.I,
    )
    for path, text in sources.items():
        for match in pattern.finditer(text):
            if not linked(path, match.group(1)):
                line = text.count("\n", 0, match.start()) + 1
                hand_copied.append(
                    f"{path.relative_to(REVERSE_ROOT.parent)}:{line} {match.group(1)}"
                )

    print(
        f"evidence files: {len(evidence)}; read by Rust: {len(evidence) - len(no_consumer)}"
    )
    for name in no_consumer:
        print(f"  no-consumer  {name}")
    print(f"0474/unicorn-named tests without an evidence read: {len(hand_copied)}")
    for item in hand_copied:
        print(f"  hand-copied  {item}")
    return 1 if (no_consumer or hand_copied) else 0


if __name__ == "__main__":
    sys.exit(main())
