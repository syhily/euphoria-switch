#!/usr/bin/env python3
"""Validate the optional external Windows/Wine reference-frame anchor set.

External captures are supplementary evidence for the GDI glyph/GPU pixel boundary documented in
RE-GOAL.md Phase IV extension; they are never part of the pure-Unicorn replay loop. The manifest
lives at `<root>/manifest.json` (default root `reverse/evidence/reference_frames`). Each frame
entry must carry: file, sha256, scene, frame, width, height, format (`png` or `raw_bgra`), alpha
(`opaque` or `straight`), source (`windows` or `wine`), os_version, locale, font_files (name plus
sha256), game_sha256, data_sha256, capture_tool, and approval (reviewer, commit, date, regions,
tolerance). A missing manifest means no external anchors have been recorded yet.
"""

import argparse
import hashlib
import json
from pathlib import Path

REQUIRED = (
    "file",
    "sha256",
    "scene",
    "frame",
    "width",
    "height",
    "format",
    "alpha",
    "source",
    "os_version",
    "locale",
    "font_files",
    "game_sha256",
    "data_sha256",
    "capture_tool",
    "approval",
)
APPROVAL = ("reviewer", "commit", "date", "regions", "tolerance")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def validate(root):
    manifest_path = root / "manifest.json"
    if not manifest_path.is_file():
        return [], ["manifest.json is missing"]
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as error:
        return [], [f"manifest.json is not valid JSON: {error}"]
    frames = manifest.get("frames")
    if not isinstance(frames, list):
        return [], ["manifest.json has no frames list"]
    errors = []
    seen = set()
    for index, entry in enumerate(frames):
        label = f"frames[{index}]"
        if not isinstance(entry, dict):
            errors.append(f"{label} is not an object")
            continue
        for key in REQUIRED:
            if key not in entry or entry[key] in ("", None):
                errors.append(f"{label} missing {key}")
        name = entry.get("file", "")
        if isinstance(name, str) and name:
            path = (root / name).resolve()
            if root.resolve() not in path.parents:
                errors.append(f"{label} file escapes root: {name}")
            elif name in seen:
                errors.append(f"{label} duplicate file: {name}")
            elif not path.is_file():
                errors.append(f"{label} file missing: {name}")
            else:
                seen.add(name)
                actual = digest(path)
                if entry.get("sha256") != actual:
                    errors.append(f"{label} sha256 mismatch for {name}")
        if entry.get("format") not in ("png", "raw_bgra"):
            errors.append(f"{label} format must be png or raw_bgra")
        if entry.get("alpha") not in ("opaque", "straight"):
            errors.append(f"{label} alpha must be opaque or straight")
        if entry.get("source") not in ("windows", "wine"):
            errors.append(f"{label} source must be windows or wine")
        dims = entry.get("width"), entry.get("height")
        if not all(isinstance(v, int) and v > 0 for v in dims):
            errors.append(f"{label} width/height must be positive integers")
        if isinstance(name, str) and name and not isinstance(entry.get("frame"), int):
            errors.append(f"{label} frame must be an integer")
        fonts = entry.get("font_files")
        if not isinstance(fonts, list) or any(
            not isinstance(f, dict) or not f.get("name") or not f.get("sha256")
            for f in fonts
        ):
            errors.append(f"{label} font_files must list name and sha256")
        approval = entry.get("approval")
        if not isinstance(approval, dict):
            errors.append(f"{label} approval must be an object")
        else:
            for key in APPROVAL:
                if key not in approval or approval[key] in ("", None):
                    errors.append(f"{label} approval missing {key}")
    return frames, errors


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--root",
        default="reverse/evidence/reference_frames",
        help="directory holding manifest.json and the captured frames",
    )
    args = parser.parse_args()
    root = Path(args.root)
    frames, errors = validate(root)
    if not root.joinpath("manifest.json").is_file():
        print("no external reference frames recorded (declared GDI/GPU boundary)")
        return 0
    if errors:
        for error in errors:
            print(f"error: {error}")
        print(f"reference frames invalid: {len(errors)} error(s)")
        return 1
    print(f"reference frames valid: {len(frames)} anchor(s) in {root}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
