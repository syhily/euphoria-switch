#!/usr/bin/env python3
"""Fail when Rust layout regresses: oversized files, tests under src/, or direct evidence paths.

Handwritten `.rs` files under `src/` are limited to 450 lines and files under `tests/` to 500
lines, so modules stay reviewable without forcing cohesive implementations apart. Only
`LINE_EXEMPT` entries (exact repo-relative paths for external constraints) are exempt.
"""
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAX_SRC_LINES = 450
MAX_TEST_LINES = 500

# Line-limit exemptions for external constraints only (exact paths, not prefixes):
# - bindgen bindings for deko3d (regenerated, not hand-maintained).
# - static sysvar ABI table data.
# - single `hal::CommandEncoder` trait implementation for deko3d (impl blocks for a
#   foreign trait cannot be split arbitrarily without duplicating signature surface).
LINE_EXEMPT = frozenset({
    "crates/yu-backend-deko3d/src/ffi.rs",
    "crates/yu-backend-deko3d/src/command/encoder.rs",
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
        is_test = "/tests/" in f"/{rel}/"
        limit = MAX_TEST_LINES if is_test else MAX_SRC_LINES
        lines = len(path.read_text(encoding="utf-8").splitlines())
        if lines > limit:
            out.append((rel, lines, limit))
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


MOD_DECL_RE = re.compile(
    r'(?:#\[path\s*=\s*"([^"]+)"\]\s*)?(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z0-9_]+)\s*;'
)


def orphan_files_in_tree(root_dir: Path, root_entries: list[tuple[Path, bool]]) -> list[str]:
    if not root_dir.is_dir():
        return []
    all_files = {p.resolve() for p in root_dir.rglob("*.rs")}
    reached = set()
    stack = list(root_entries)
    while stack:
        file_path, dir_owner = stack.pop()
        file_path = file_path.resolve()
        if file_path in reached or not file_path.is_file():
            continue
        reached.add(file_path)
        text = file_path.read_text(encoding="utf-8")
        child_base = file_path.parent if dir_owner else file_path.with_suffix("")
        for attr_path, mod_name in MOD_DECL_RE.findall(text):
            if attr_path:
                target = (file_path.parent / attr_path).resolve()
                stack.append((target, target.name == "mod.rs"))
                continue
            as_file = child_base / f"{mod_name}.rs"
            as_mod = child_base / mod_name / "mod.rs"
            target = as_file if as_file.is_file() else as_mod
            if target.is_file():
                stack.append((target.resolve(), target.name == "mod.rs"))
    root_resolved = ROOT.resolve()
    return [p.relative_to(root_resolved).as_posix() for p in sorted(all_files - reached)]


def orphan_src_files() -> list[str]:
    out = []
    for src_dir in sorted(ROOT.glob("crates/*/src")):
        roots = []
        for entry in ("lib.rs", "main.rs"):
            if (src_dir / entry).is_file():
                roots.append(((src_dir / entry).resolve(), True))
        bin_dir = src_dir / "bin"
        if bin_dir.is_dir():
            for b in bin_dir.glob("*.rs"):
                roots.append((b.resolve(), False))
            for bm in bin_dir.glob("*/main.rs"):
                roots.append((bm.resolve(), True))
        out.extend(orphan_files_in_tree(src_dir, roots))
    return out


def orphan_test_files() -> list[str]:
    out = []
    for tests_dir in sorted(ROOT.glob("crates/*/tests")):
        roots = []
        for f in tests_dir.glob("*.rs"):
            roots.append((f.resolve(), True))
        for m in tests_dir.glob("*/main.rs"):
            roots.append((m.resolve(), True))
        out.extend(orphan_files_in_tree(tests_dir, roots))
    return out


def main() -> int:
    problems = []
    for rel, lines, limit in oversized():
        problems.append(f"{rel}: {lines} lines (limit {limit})")
    for rel in sorted(set(tests_in_src())):
        problems.append(f"{rel}: test code under src/")
    for rel in direct_evidence_paths():
        problems.append(f"{rel}: direct reverse/evidence path under src/")
    for rel in sorted(set(orphan_src_files() + orphan_test_files())):
        problems.append(f"{rel}: orphaned module not declared by any parent `mod`")
    if problems:
        print("rust layout violations:")
        for problem in problems:
            print("  ", problem)
        return 1
    print("rust layout ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
