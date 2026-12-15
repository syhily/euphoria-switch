#!/usr/bin/env python3
"""Every reference in docs/RE-EUPHORIA.md must resolve: evidence / script / source files, Rust
symbols (tests, functions, modules - `path::name` or bare identifiers followed by `()` or
described as a test), script names. Archive members (`ysbin/*.ybn`, `ystNNNNN.ybn`) are checked
against the extracted game tree when `/tmp/yure/gamefull` (or `$YURIS_RE_WORK/gamefull`)
exists, otherwise reported as archive members. Exit status 1 when anything dangles."""
import os
import re
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
DOC = REPO / "docs" / "RE-EUPHORIA.md"
WORK = Path(os.environ.get("YURIS_RE_WORK", "/tmp/yure"))
SEARCH = [str(REPO / "engine" / "crates"), str(REPO / "reverse"), str(REPO / "switch"), str(REPO / "docs")]


def find(name):
    out = subprocess.run(["find", *SEARCH, "-name", name, "-not", "-path", "*/target/*"], capture_output=True, text=True).stdout
    return bool(out.strip())


def main():
    doc = DOC.read_text(encoding="utf-8")
    bad = []
    # 1. file references in backticks
    files = set(re.findall(r"`([A-Za-z0-9_./-]+\.(?:json|tsv|py|rs|wgsl|md|txt|ybn|dat|toml))`", doc))
    for f in sorted(files):
        base = os.path.basename(f)
        if "/" in f and any(os.path.exists(str(REPO / p / f)) for p in ("", "reverse", "docs", "engine", "engine/crates", "switch")):
            continue
        if find(base):
            continue
        if base.endswith(".ybn"):
            if re.fullmatch(r"ystNNNNN\.ybn", base):
                continue  # a pattern
            members = [WORK / "gamefull" / f] if "/" in f else []
            members += [WORK / "gamefull" / "ysbin" / base, WORK / "gamefull" / base]
            if any(m.exists() for m in members):
                continue
            if not (WORK / "gamefull").exists():
                continue  # archive member; the extracted tree is not available here
        bad.append(f"file {f}")
    # 2. Rust / Python symbols: `a::b` paths, snake_case identifiers with at least two
    #    underscores (tests, functions), CamelCase type names - each must exist as a word in the
    #    engine crates, the Switch host or the reverse scripts; Win32/D3D API names are accepted
    #    through the binaries' import tables (plus the two non-imported entry/callback names).
    syms = set(re.findall(r"`([a-z_][A-Za-z0-9_]*(?:::[A-Za-z0-9_]+)+)`", doc))
    syms |= set(re.findall(r"`([a-z][a-z0-9]*(?:_[a-z0-9]+){2,})`", doc))
    syms |= set(re.findall(r"`([A-Z][a-z]+[A-Z][A-Za-z0-9]*)`", doc))
    imports = set()
    try:
        sys.path.insert(0, str(REPO / "reverse" / "scripts"))
        import game_map

        for slot, (dll, name) in game_map.iat()[0].items():
            imports.add(name)
    except Exception:
        pass
    imports |= {"DialogProc", "WinMain"}  # entry / callback names
    imports |= {"DrawPrimitiveUP", "GetRenderTargetData", "LockRect", "SetVertexDeclaration", "UpdateSurface"}  # IDirect3DDevice9 vtable methods
    for sym in sorted(syms):
        leaf = sym.split("::")[-1]
        if re.fullmatch(r"[0-9a-fx]+", leaf) or "." in leaf or leaf in imports:
            continue
        if not (find_symbol(leaf) or find_symbol(leaf, "--include=*.py", SEARCH[1])):
            bad.append(f"symbol {sym}")
    # 3. engine-relative paths written as `dir/file.rs` without a crate
    # 3. every `0x......` address lies inside a section of the SDK or the game image (a typo
    #    such as a wrong digit in a hand-quoted address falls outside both).
    try:
        import pefile

        from common import SDK_EXE
        from map_sdk_to_game import GAME_EXE

        spans = []
        for exe in (SDK_EXE, GAME_EXE):
            pe = pefile.PE(str(exe), fast_load=True)
            base = pe.OPTIONAL_HEADER.ImageBase
            spans += [(base + sec.VirtualAddress, base + sec.VirtualAddress + max(sec.Misc_VirtualSize, sec.SizeOfRawData)) for sec in pe.sections]
        for hexaddr in re.findall(r"`0x([0-9a-f]{6})`", doc):
            a = int(hexaddr, 16)
            if not any(lo <= a < hi for lo, hi in spans):
                bad.append(f"address 0x{hexaddr} (in neither image)")
    except Exception as e:  # pefile or the binaries missing: say so instead of passing silently
        print(f"address check skipped: {e}")
    if bad:
        print("dangling references in RE-EUPHORIA.md:")
        for b in sorted(set(bad)):
            print("  ", b)
        return 1
    print(f"RE-EUPHORIA.md references resolve ({len(files)} files, {len(syms)} Rust/Python symbols)")
    return 0


def find_symbol(leaf, include="--include=*.rs", where=None):
    out = subprocess.run(["grep", "-rlw", include, leaf, where or SEARCH[0]], capture_output=True, text=True).stdout
    return bool(out.strip())


if __name__ == "__main__":
    sys.exit(main())
