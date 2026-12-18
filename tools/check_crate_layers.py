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
    3: ["yu-platform", "yu-sound", "yu-backend-deko3d"],
    4: ["yu-vm", "yu-gfx"],
    5: ["yu-save", "yu-render"],
    6: ["yu-engine"],
    7: ["yu-host"],
    8: ["yu-translate", "yu-aot", "yu-devtools"],
}

LAYER_OF = {name: layer for layer, names in LAYERS.items() for name in names}


def internal_dependencies(manifest: dict) -> list[str]:
    sections = [("dependencies", manifest.get("dependencies", {}))]
    for target, values in manifest.get("target", {}).items():
        if "dependencies" in values:
            sections.append((f"{target}.dependencies", values["dependencies"]))
    out = []
    for _, deps in sections:
        out.extend(name for name in deps if name.startswith("yu-"))
    return out


def main() -> int:
    crate_dirs = sorted((ROOT / "crates").iterdir())
    problems = []
    known = set()
    for crate_dir in crate_dirs:
        manifest_path = crate_dir / "Cargo.toml"
        if not manifest_path.is_file():
            continue
        name = tomllib.loads(manifest_path.read_text())["package"]["name"]
        known.add(name)
        if name not in LAYER_OF:
            problems.append(f"{name}: missing layer assignment in tools/check_crate_layers.py")
            continue
        for dep in internal_dependencies(tomllib.loads(manifest_path.read_text())):
            if dep not in LAYER_OF:
                problems.append(f"{name}: dependency {dep} has no layer assignment")
            elif LAYER_OF[dep] >= LAYER_OF[name]:
                problems.append(
                    f"{name} (layer {LAYER_OF[name]}) depends on {dep} (layer {LAYER_OF[dep]})"
                )
    for name in sorted(set(LAYER_OF) - known):
        problems.append(f"{name}: assigned a layer but no crate directory exists")
    if problems:
        print("crate layer violations:")
        for problem in problems:
            print(f"  {problem}")
        return 1
    print("crate layers ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
