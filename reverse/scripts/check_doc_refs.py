#!/usr/bin/env python3
"""Check documentation references to files, Rust/Python symbols, and code addresses in PEs.

Default mode scans `docs/*.md` (top-level) and stays backward compatible with basename fallback.
`--strict-paths` (or `DOC_REFS_STRICT_PATHS=1`) requires `.rs` paths containing `/` to exist at that
exact repository-relative path and `crate::module::sym` paths whose first segment is a Cargo package
name to resolve inside that crate's `src/` tree with the symbol present in the target module.
`--reverse` restricts the scan to `docs/RE-EUPHORIA.md` and all `docs/reverse/*.md` volumes.
"""

import argparse
import functools
import json
import os
import re
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
EXAMPLE_FILES = {
    "manifest.tsv",
    "translate.json",
    "pump_cap.txt",
    "true_names.txt",
    "report.json",
    "error.txt",
}
PLANNED_SYMBOLS = {
    "BufferedCanvas",
    "BytePath",
    "CanvasManager",
    "LmLogger",
    "RwLock",
    "SvcOutputLogger",
    "get_mut_unchecked",
    "get_released_buffers",
    "linked_list_allocator::LockedHeap",
    "nx::rand",
    "nx::rrt0",
    "register_buffer_event",
    "simple_panic_handler",
    "svc::get_system_tick",
}


def build_search():
    return [
        str(REPO / "crates"),
        str(REPO / "reverse"),
        str(REPO / "switch"),
        str(REPO / "docs"),
    ]


SEARCH = build_search()


@functools.lru_cache(maxsize=1)
def crate_packages():
    packages = {}
    crates_dir = REPO / "crates"
    if crates_dir.is_dir():
        for toml in sorted(crates_dir.glob("*/Cargo.toml")):
            text = toml.read_text(encoding="utf-8", errors="replace")
            m = re.search(r'^\s*name\s*=\s*"([^"]+)"', text, re.M)
            if m:
                packages[m.group(1).replace("-", "_")] = toml.parent
    return packages


def strict_rs_path_ok(f):
    rel = f
    for prefix in ("docs/", "reverse/"):
        if rel.startswith(prefix) and (REPO / rel).exists():
            return True
    if (REPO / rel).is_file():
        return True
    if "/" in rel:
        return False
    return True


def strict_rust_symbol_ok(sym):
    parts = sym.split("::")
    if len(parts) < 2:
        return None
    pkg = crate_packages().get(parts[0])
    if pkg is None:
        return None
    mods = parts[1:-1]
    leaf = parts[-1]
    src = pkg / "src"
    candidates = []
    if mods:
        candidates.extend([
            src.joinpath(*mods).with_suffix(".rs"),
            src.joinpath(*mods) / "mod.rs",
        ])
    else:
        candidates.append(src / "lib.rs")
        candidates.extend(src.rglob("*.rs"))
    for c in candidates:
        if c.is_file():
            txt = c.read_text(encoding="utf-8", errors="replace")
            if re.search(r"\b" + re.escape(leaf) + r"\b", txt):
                return True
    return False


@functools.lru_cache(maxsize=None)
def is_git_ignored(rel):
    proc = subprocess.run(
        ["git", "check-ignore", "-q", "--", rel],
        cwd=str(REPO),
        capture_output=True,
    )
    return proc.returncode == 0


@functools.lru_cache(maxsize=None)
def find(name):
    out = subprocess.run(
        [
            "find",
            str(REPO),
            "-name",
            name,
            "-not",
            "-path",
            "*/target/*",
            "-not",
            "-path",
            "*/third_party/*",
            "-not",
            "-path",
            "*/.git/*",
        ],
        capture_output=True,
        text=True,
    ).stdout
    return bool(out.strip())


def default_doc_list():
    return sorted((REPO / "docs").glob("*.md"))


def reverse_doc_list():
    docs = [REPO / "docs" / "RE-EUPHORIA.md"]
    docs.extend(sorted((REPO / "docs" / "reverse").glob("*.md")))
    return [d for d in docs if d.is_file()]


def check_documents(docs, strict_paths=False):
    bad = []
    file_count = 0
    sym_count = 0
    imports = set()
    try:
        sys.path.insert(0, str(REPO / "reverse" / "scripts"))
        import game_map

        for slot, (dll, name) in game_map.iat()[0].items():
            imports.add(name)
    except Exception as e:
        print(f"warning: IAT whitelist not loaded ({e})")
    imports |= {"DialogProc", "WinMain"}
    imports |= {
        "DrawPrimitiveUP",
        "GetRenderTargetData",
        "LockRect",
        "SetFVF",
        "SetRenderState",
        "SetSamplerState",
        "SetVertexDeclaration",
        "UpdateSurface",
    }
    from paths import extracted_root, work_root

    spans = []
    try:
        import pefile

        from paths import game_exe_path, sdk_exe_path

        for exe in (sdk_exe_path(verify=False), game_exe_path(verify=False)):
            if exe.is_file():
                pe = pefile.PE(str(exe), fast_load=True)
                base = pe.OPTIONAL_HEADER.ImageBase
                spans += [
                    (
                        base + sec.VirtualAddress,
                        base + sec.VirtualAddress + max(sec.Misc_VirtualSize, sec.SizeOfRawData),
                    )
                    for sec in pe.sections
                ]
    except Exception as e:
        print(f"address check skipped: {e}")
    extracted = extracted_root(work_root())
    for doc_path in docs:
        doc = doc_path.read_text(encoding="utf-8")
        doc_bad = []
        files = set(
            re.findall(
                r"`([A-Za-z0-9_./-]+\.(?:json|tsv|py|rs|wgsl|md|txt|ybn|dat|toml))`",
                doc,
            )
        )
        for f in sorted(files):
            base = os.path.basename(f)
            if base in EXAMPLE_FILES:
                continue
            if strict_paths and f.endswith(".rs") and "/" in f:
                if (REPO / f).is_file():
                    continue
                doc_bad.append(f"strict-path {f} (not an existing repository-relative path)")
                continue
            if "/" in f and any(
                os.path.exists(str(REPO / p / f))
                for p in ("", "reverse", "docs", "crates", "switch")
            ):
                continue
            if "/" in f and is_git_ignored(f):
                continue
            if find(base):
                continue
            if base.endswith(".ybn"):
                if re.fullmatch(r"ystNNNNN\.ybn", base) or base in ("ysc.ybn", "yse.ybn", "yst_list.ybn", "ysl.ybn", "ysv.ybn"):
                    continue
                members = [extracted / f, extracted / "ysbin" / base, extracted / base]
                if any(m.exists() for m in members):
                    continue
                if not (extracted / "ysbin").exists():
                    continue
            doc_bad.append(f"file {f}")
        syms = set(re.findall(r"`([a-z_][A-Za-z0-9_]*(?:::[A-Za-z0-9_]+)+)`", doc))
        syms |= set(re.findall(r"`([a-z][a-z0-9]*(?:_[a-z0-9]+){2,})`", doc))
        syms |= set(re.findall(r"`([A-Z][a-z]+[A-Z][A-Za-z0-9]*)`", doc))
        for sym in sorted(syms):
            if sym in PLANNED_SYMBOLS:
                continue
            if strict_paths:
                ok = strict_rust_symbol_ok(sym)
                if ok is False:
                    doc_bad.append(f"strict-crate-symbol {sym}")
                    continue
            leaf = sym.split("::")[-1]
            if re.fullmatch(r"[0-9a-fx]+", leaf) or "." in leaf or leaf in imports:
                continue
            if not (
                find_symbol(leaf)
                or find_symbol(leaf, "--include=*.py", SEARCH[1])
                or find_symbol(leaf, "--include=*.wgsl", SEARCH[0])
                or find_symbol(leaf, where=str(REPO / "third_party"))
            ):
                doc_bad.append(f"symbol {sym}")
        if spans:
            for hexaddr in re.findall(r"`0x([0-9a-f]{6})`", doc):
                a = int(hexaddr, 16)
                if not any(lo <= a < hi for lo, hi in spans):
                    doc_bad.append(f"address 0x{hexaddr} (in neither image)")
        file_count += len(files)
        sym_count += len(syms)
        for item in sorted(set(doc_bad)):
            bad.append(f"{doc_path.name}: {item}")
    if bad:
        print("dangling documentation references:")
        for b in sorted(set(bad)):
            print("  ", b)
        return 1
    print(
        f"documentation references resolve ({len(docs)} docs, {file_count} file refs, "
        f"{sym_count} Rust/Python symbol refs, strict_paths={strict_paths})"
    )
    return 0


@functools.lru_cache(maxsize=None)
def find_symbol(leaf, include="--include=*.rs", where=None):
    out = subprocess.run(
        ["grep", "-rlw", include, leaf, where or SEARCH[0]],
        capture_output=True,
        text=True,
    ).stdout
    return bool(out.strip())


def main(argv=None):
    parser = argparse.ArgumentParser(description="Check documentation references")
    parser.add_argument("--strict-paths", action="store_true")
    parser.add_argument("--reverse", action="store_true", help="check RE-EUPHORIA.md and all docs/reverse/*.md")
    args, unknown = parser.parse_known_args(argv)
    strict = args.strict_paths or os.environ.get("DOC_REFS_STRICT_PATHS") == "1"
    docs = reverse_doc_list() if args.reverse else default_doc_list()
    return check_documents(docs, strict_paths=strict)


if __name__ == "__main__":
    sys.exit(main())
