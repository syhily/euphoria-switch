#!/usr/bin/env python3
"""Regenerate Cargo-Dependencies-License.txt from the live workspace graph.

For every third-party package in `cargo metadata` (workspace members are our
own GPL code and excluded), collect the license expression and the license
texts the crate ships. Texts are deduplicated; when a crate ships none, the
canonical SPDX text is fetched once into target/spdx-texts/.
"""

import json
import re
import subprocess
import sys
import textwrap
import urllib.request
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ENGINE = ROOT / "engine"
OUT = ROOT / "switch/assets/licenses/Cargo-Dependencies-License.txt"
CACHE = ROOT / "target/spdx-texts"

SPDX_IDS = {
    "MIT": "MIT",
    "Apache-2.0": "Apache-2.0",
    "BSD-2-Clause": "BSD-2-Clause",
    "BSD-3-Clause": "BSD-3-Clause",
    "ISC": "ISC",
    "Zlib": "Zlib",
    "0BSD": "0BSD",
    "Unicode-3.0": "Unicode-3.0",
    "Unicode-DFS-2016": "Unicode-DFS-2016",
    "CC0-1.0": "CC0-1.0",
    "MPL-2.0": "MPL-2.0",
    "BSL-1.0": "BSL-1.0",
    "MIT-0": "MIT-0",
    "Unlicense": "Unlicense",
    "CDLA-Permissive-2.0": "CDLA-Permissive-2.0",
    "Apache-2.0 WITH LLVM-exception": "Apache-2.0",
    "GPL-3.0-or-later": "GPL-3.0-or-later",
    "GPL-3.0": "GPL-3.0-or-later",
    "LGPL-3.0-or-later": "GPL-3.0-or-later",
    "Libpng": "Libpng",
}


def metadata():
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"],
        cwd=ENGINE,
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(out.stdout)


GPL_POINTER = (
    "GNU General Public License, version 3 or later.\n"
    "The full text is in the project LICENSE file; the dependency is licensed under\n"
    "the same terms (see the crate's repository for its own copy)."
)


def spdx_text(expression: str) -> str | None:
    if expression.startswith("GPL") or expression.startswith("LGPL"):
        return GPL_POINTER
    ids = [i.strip() for i in expression.split(" OR ")]
    for raw in ids:
        ident = SPDX_IDS.get(raw)
        if not ident:
            continue
        CACHE.mkdir(parents=True, exist_ok=True)
        cached = CACHE / f"{ident}.txt"
        if not cached.exists():
            url = f"https://raw.githubusercontent.com/spdx/license-list-data/main/text/{ident}.txt"
            try:
                with urllib.request.urlopen(url, timeout=30) as response:
                    cached.write_bytes(response.read())
            except Exception as error:
                print(f"cannot fetch {ident}: {error}", file=sys.stderr)
                continue
        return cached.read_text()
    return None


def license_files(crate_dir: Path) -> list[Path]:
    found = []
    if not crate_dir.is_dir():
        return found
    for path in crate_dir.rglob("*"):
        depth = len(path.relative_to(crate_dir).parts)
        if depth > 3:
            continue
        if path.is_file() and re.match(r"(?i)^(licen[sc]e|copying|notice)", path.name):
            found.append(path)
    return sorted(found)[:4]


def main() -> int:
    meta = metadata()
    members = set(meta["workspace_members"])
    crates = []
    texts = defaultdict(lambda: {"crates": [], "text": ""})
    missing = []

    def supported_ids(expression: str) -> list[str]:
        tokens = re.split(r"\s+(?:OR|AND|WITH)\s+|[()]", expression)
        return [SPDX_IDS[t] for t in tokens if t in SPDX_IDS]

    for pkg in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
        if pkg["id"] in members:
            continue
        expression = pkg.get("license") or "Unknown"
        crates.append((pkg["name"], pkg["version"], expression))
        ids = supported_ids(expression)
        if ids:
            for ident in ids:
                key = f"spdx:{ident}"
                if key not in texts:
                    text = spdx_text(ident)
                    if not text:
                        missing.append(f"{pkg['name']} {pkg['version']} ({expression})")
                        continue
                    texts[key] = {"crates": [], "text": text.strip()}
                texts[key]["crates"].append(pkg["name"])
            continue
        crate_dir = Path(pkg["manifest_path"]).parent
        chunks = []
        for path in license_files(crate_dir):
            try:
                chunks.append(path.read_text(errors="replace").strip())
            except OSError:
                continue
        if not chunks:
            missing.append(f"{pkg['name']} {pkg['version']} ({expression})")
            continue
        key = "text:" + pkg["name"]
        texts[key] = {"crates": [pkg["name"]], "text": "\n\n".join(chunks)}

    lines = [
        "Rust dependency licenses",
        "========================",
        "",
        "Third-party packages in the Cargo workspace dependency graph, with their",
        "license expressions and license texts. Workspace members are covered by",
        "the project's own GPL-3.0-or-later LICENSE and are not listed here.",
        "",
        "Crate inventory",
        "---------------",
    ]
    for name, version, expression in crates:
        lines.append(f"- {name} {version} — {expression}")
    lines += ["", "License texts", "-------------"]
    for key in sorted(texts):
        entry = texts[key]
        title = key.removeprefix("spdx:").removeprefix("text:")
        names = textwrap.fill(
            ", ".join(sorted(set(entry["crates"]))),
            width=76,
            initial_indent="  ",
            subsequent_indent="  ",
        )
        lines += ["", f"--- {title} ---", "", "Used by:", names, "", entry["text"]]
    lines.append("")
    OUT.write_text("\n".join(lines))

    print(f"{len(crates)} crates, {len(texts)} unique texts -> {OUT.relative_to(ROOT)}")
    if missing:
        print("no license text for:", *missing, sep="\n  ", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
