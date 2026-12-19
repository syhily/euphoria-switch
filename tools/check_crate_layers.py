#!/usr/bin/env python3
"""Check that every workspace crate only depends on strictly lower layers.

Layer numbers are the single source of truth. Normal dependencies and
target-specific dependencies must point to a crate with a smaller layer number,
which keeps the workspace graph acyclic and keeps lower layers free of imports
from the layers above them. Dev-dependencies are exempt because tests may
exercise a crate together with the layers that consume it.
"""

import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

LAYERS = {
    0: ["yu-diag", "yu-test-support"],
    1: ["yu-format", "yu-font", "yu-shader"],
    2: ["yu-model", "yu-vfs"],
    3: ["yu-horizon", "yu-sound", "yu-backend-deko3d"],
    4: ["yu-vm", "yu-gfx"],
    5: ["yu-save", "yu-render"],
    6: ["yu-engine"],
    7: ["yu-host"],
    8: ["yu-translate", "yu-devtools"],
}

LAYER_OF = {name: layer for layer, names in LAYERS.items() for name in names}


def main() -> int:
    root_manifest = tomllib.loads((ROOT / "Cargo.toml").read_text())
    members = sorted(root_manifest.get("workspace", {}).get("members", []))
    problems = []
    known = set()
    path_packages = {}
    for member in members:
        manifest_path = ROOT / member / "Cargo.toml"
        if not manifest_path.is_file():
            problems.append(f"{member}: listed in workspace members without Cargo.toml")
            continue
        manifest = tomllib.loads(manifest_path.read_text())
        name = manifest["package"]["name"]
        known.add(name)
        rel_dir = str(Path(member).as_posix())
        path_packages[rel_dir] = name
        if name not in LAYER_OF:
            problems.append(f"{name}: missing layer assignment in tools/check_crate_layers.py")

    for member in members:
        manifest_path = ROOT / member / "Cargo.toml"
        if not manifest_path.is_file():
            continue
        manifest = tomllib.loads(manifest_path.read_text())
        name = manifest["package"]["name"]
        if name not in LAYER_OF:
            continue
        sections = [manifest.get("dependencies", {})]
        for values in manifest.get("target", {}).values():
            sections.append(values.get("dependencies", {}))
        for deps in sections:
            for key, spec in deps.items():
                pkg = key
                if isinstance(spec, dict):
                    pkg = spec.get("package", key)
                    path = spec.get("path")
                    if path:
                        resolved_path = (ROOT / member / path).resolve()
                        root_resolved = ROOT.resolve()
                        if resolved_path.is_relative_to(root_resolved):
                            resolved = resolved_path.relative_to(root_resolved).as_posix()
                            if resolved in path_packages:
                                pkg = path_packages[resolved]
                if pkg in LAYER_OF and LAYER_OF[pkg] >= LAYER_OF[name]:
                    problems.append(
                        f"{name} (layer {LAYER_OF[name]}) depends on {pkg} (layer {LAYER_OF[pkg]})"
                    )
    for name in sorted(set(LAYER_OF) - known):
        problems.append(f"{name}: assigned a layer but no crate exists")
    if problems:
        print("crate layer violations:")
        for problem in problems:
            print(f"  {problem}")
        return 1
    print("crate layers ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
