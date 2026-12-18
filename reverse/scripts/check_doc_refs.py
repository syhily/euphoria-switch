#!/usr/bin/env python3
"""Every reference in docs/*.md must resolve: evidence / script / source files, Rust/Python
symbols (tests, functions, modules - `path::name` or bare identifiers), script names. Archive
members (`ysbin/*.ybn`, `ystNNNNN.ybn`) are checked against the extracted game tree when
`/tmp/yure/gamefull` (or `$YURIS_RE_WORK/gamefull`) exists, otherwise reported as archive
members. Exit status 1 when anything dangles. Doc examples of generated artifact names
and non-repository planned symbols in design assessments are listed as explicit exemptions.
"""

import functools
import os
import re
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
DOCS = sorted((REPO / "docs").glob("*.md"))
WORK = Path(os.environ.get("YURIS_RE_WORK", "/tmp/yure"))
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
SEARCH = [
    str(REPO / "crates"),
    str(REPO / "reverse"),
    str(REPO / "switch"),
    str(REPO / "docs"),
]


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


def main():
    bad = []
    file_count = 0
    sym_count = 0
    imports = set()
    try:
        sys.path.insert(0, str(REPO / "reverse" / "scripts"))
        import game_map

        for slot, (dll, name) in game_map.iat()[0].items():
            imports.add(name)
    except Exception:
        pass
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
    spans = []
    try:
        import pefile

        from common import SDK_EXE
        from map_sdk_to_game import GAME_EXE

        for exe in (SDK_EXE, GAME_EXE):
            pe = pefile.PE(str(exe), fast_load=True)
            base = pe.OPTIONAL_HEADER.ImageBase
            spans += [
                (
                    base + sec.VirtualAddress,
                    base
                    + sec.VirtualAddress
                    + max(sec.Misc_VirtualSize, sec.SizeOfRawData),
                )
                for sec in pe.sections
            ]
    except Exception as e:
        print(f"address check skipped: {e}")
    for doc_path in DOCS:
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
            if "/" in f and any(
                os.path.exists(str(REPO / p / f))
                for p in ("", "reverse", "docs", "crates", "switch")
            ):
                continue
            if find(base):
                continue
            if base.endswith(".ybn"):
                if re.fullmatch(r"ystNNNNN\.ybn", base):
                    continue
                members = [WORK / "gamefull" / f] if "/" in f else []
                members += [
                    WORK / "gamefull" / "ysbin" / base,
                    WORK / "gamefull" / base,
                ]
                if any(m.exists() for m in members):
                    continue
                if not (WORK / "gamefull").exists():
                    continue
            doc_bad.append(f"file {f}")
        syms = set(re.findall(r"`([a-z_][A-Za-z0-9_]*(?:::[A-Za-z0-9_]+)+)`", doc))
        syms |= set(re.findall(r"`([a-z][a-z0-9]*(?:_[a-z0-9]+){2,})`", doc))
        syms |= set(re.findall(r"`([A-Z][a-z]+[A-Z][A-Za-z0-9]*)`", doc))
        for sym in sorted(syms):
            if sym in PLANNED_SYMBOLS:
                continue
            leaf = sym.split("::")[-1]
            if re.fullmatch(r"[0-9a-fx]+", leaf) or "." in leaf or leaf in imports:
                continue
            if not (
                find_symbol(leaf)
                or find_symbol(leaf, "--include=*.py", SEARCH[1])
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
        f"documentation references resolve ({len(DOCS)} docs, {file_count} file refs, "
        f"{sym_count} Rust/Python symbol refs)"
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


if __name__ == "__main__":
    sys.exit(main())
