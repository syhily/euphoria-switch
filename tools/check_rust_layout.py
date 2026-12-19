#!/usr/bin/env python3
"""Fail when Rust layout regresses: oversized modules, tests under src/, or direct evidence paths.

The 300-line limit applies to every handwritten `.rs` file under `src/` and `tests/`.
Only `LINE_EXEMPT` entries (exact repo-relative paths for external constraints) are exempt.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAX_LINES = 300

# 300-line limit exemptions for external constraints only (exact paths, not prefixes):
# - bindgen bindings for deko3d (regenerated, not hand-maintained).
# - static sysvar ABI table data.
# - single `hal::CommandEncoder` and `hal::Device` trait implementations for deko3d.
LINE_EXEMPT = frozenset({
    "crates/yu-backend-deko3d/src/ffi.rs",
    "crates/yu-backend-deko3d/src/command/encoder.rs",
    "crates/yu-backend-deko3d/src/device.rs",
    "crates/yu-model/src/sysvar_abi/decls.rs",
})

TEST_PATTERN = re.compile(r"#\[(?:test|cfg\(test\))\]|^\s*(?:pub\s+)?mod\s+tests\b", re.MULTILINE)


def rust_files():
    for path in sorted(ROOT.joinpath("crates").rglob("*.rs")):
        yield path


def oversized():
    out = []
    for path in rust_files():
        rel = path.relative_to(ROOT).as_posix()
        if rel in LINE_EXEMPT:
            continue
        lines = len(path.read_text(encoding="utf-8").splitlines())
        if lines > MAX_LINES:
            out.append((rel, lines))
    return out


def tests_in_src():
    out = []
    for path in rust_files():
        rel = path.relative_to(ROOT).as_posix()
        if "/src/" not in f"/{rel}/":
            continue
        under_src = rel.split("/src/", 1)[1]
        if path.name == "test_evidence.rs" or "tests" in Path(under_src).parts[:-1]:
            out.append(rel)
            continue
        if TEST_PATTERN.search(path.read_text(encoding="utf-8")):
            out.append(rel)
    return out


def direct_evidence_paths():
    out = []
    for path in rust_files():
        rel = path.relative_to(ROOT).as_posix()
        if "/src/" in f"/{rel}/" and not rel.startswith("crates/yu-test-support/") and "reverse/evidence" in path.read_text(encoding="utf-8"):
            out.append(rel)
    return out


def main():
    problems = []
    for rel, lines in oversized():
        problems.append(f"{rel}: {lines} lines (limit {MAX_LINES})")
    for rel in sorted(set(tests_in_src())):
        problems.append(f"{rel}: test code under src/")
    for rel in direct_evidence_paths():
        problems.append(f"{rel}: direct reverse/evidence path under src/")
    if problems:
        print("rust layout violations:")
        for problem in problems:
            print("  ", problem)
        return 1
    print("rust layout ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
