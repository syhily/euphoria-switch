#!/usr/bin/env python3
"""Self-test for `check_reference_frames.py`: validates the empty boundary, a valid anchor
manifest, and rejection of a manifest whose file digest was altered."""

import hashlib
import json
import tempfile
from pathlib import Path

import check_reference_frames as checker


def write_manifest(root, digest):
    (root / "frame.png").write_bytes(b"reference-frame-bytes")
    manifest = {
        "frames": [
            {
                "file": "frame.png",
                "sha256": digest,
                "scene": "title",
                "frame": 1,
                "width": 1024,
                "height": 768,
                "format": "png",
                "alpha": "opaque",
                "source": "windows",
                "os_version": "10.0",
                "locale": "ja-JP",
                "font_files": [{"name": "font.ttc", "sha256": "0" * 64}],
                "game_sha256": "1" * 64,
                "data_sha256": "2" * 64,
                "capture_tool": "selftest",
                "approval": {
                    "reviewer": "self-test",
                    "commit": "0000000",
                    "date": "2026-12-17",
                    "regions": [{"x": 0, "y": 0, "w": 4, "h": 4}],
                    "tolerance": {"max_delta": 0},
                },
            }
        ]
    }
    (root / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
    return manifest["frames"][0]["sha256"]


def main():
    with tempfile.TemporaryDirectory() as raw:
        root = Path(raw)
        frames, errors = checker.validate(root)
        assert frames == [] and errors == ["manifest.json is missing"]
        data = b"reference-frame-bytes"
        digest = hashlib.sha256(data).hexdigest()
        write_manifest(root, digest)
        frames, errors = checker.validate(root)
        assert len(frames) == 1 and errors == [], errors
        write_manifest(root, "f" * 64)
        frames, errors = checker.validate(root)
        assert len(frames) == 1 and any("sha256 mismatch" in e for e in errors)
        manifest = json.loads((root / "manifest.json").read_text(encoding="utf-8"))
        manifest["frames"] = [manifest["frames"][0], dict(manifest["frames"][0])]
        (root / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
        frames, errors = checker.validate(root)
        assert any("duplicate file" in e for e in errors), errors
        manifest["frames"] = [dict(manifest["frames"][0], file="../outside.png")]
        (root / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
        frames, errors = checker.validate(root)
        assert any("escapes root" in e for e in errors), errors
        write_manifest(root, digest)
        manifest = json.loads((root / "manifest.json").read_text(encoding="utf-8"))
        manifest["frames"][0]["approval"]["tolerance"]["max_delta"] = -1
        manifest["frames"][0]["approval"]["date"] = "17-12-2026"
        manifest["frames"][0]["approval"]["regions"] = [
            {"x": 0, "y": 0, "w": 0, "h": 4, "class": "unknown"}
        ]
        manifest["frames"][0]["game_sha256"] = "not-hex"
        (root / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
        frames, errors = checker.validate(root)
        assert any("max_delta" in e for e in errors), errors
        assert any("date must be" in e for e in errors), errors
        assert any("positive w/h" in e for e in errors), errors
        assert any("class must be" in e for e in errors), errors
        assert any("game_sha256" in e for e in errors), errors
    print("reference frame validator self-test passed")


if __name__ == "__main__":
    main()
