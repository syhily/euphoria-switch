#!/usr/bin/env python3
"""Audit a built reverse/wine Docker image for copyrighted game assets.

Scans (1) `docker history` command text, (2) a container filesystem (names, `.ypf` files,
and SHA-256 of blacklisted archives/exes), and (3) every layer blob in `docker save` tar
output without extracting executable files to the host filesystem. Writes only to
reverse/.work/results/ and exits non-zero on any hit.
"""

import argparse
import hashlib
import io
import json
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from paths import results_dir

BLACKLIST_SHA256 = {
    "828bdccc53981608c8c65181ed01af3e0b811db03c328c73ff384eedfd9262ad": "yu-ris.exe (SDK)",
    "e77a11486b6d94a42f9d7d39fd768b4e763f163b977d3eaed94cf9e13217f995": "euphoriaHD.exe (game)",
    "5182ab95b5845ded3860678bfbd685b126efb02cc76857ff13477eabc0767008": "bn.ypf",
}
BLACKLIST_NAMES = {"yu-ris.exe", "euphoriahd.exe", "bn.ypf"}


def run(args, timeout=120):
    return subprocess.run(args, capture_output=True, text=True, timeout=timeout)


def audit_history(image):
    p = run(["docker", "history", "--no-trunc", "--format", "{{.CreatedBy}}", image])
    if p.returncode != 0:
        raise RuntimeError(f"docker history failed: {p.stderr}")
    text = p.stdout
    hits = [w for w in ("yu-ris", "euphoriahd", "bn.ypf", ".ypf") if w in text.lower()]
    lines_scanned = len(text.splitlines())
    return {"history_lines_scanned": lines_scanned, "blacklist_name_substrings": hits, "ok": not hits}


def audit_container_fs(image):
    code = r"""
import os, hashlib, json
bad_sha = set(__import__("sys").argv[1:])
bad_names = {"yu-ris.exe", "euphoriahd.exe", "bn.ypf"}
name_hits, sha_hits, ypf_hits = [], [], []
hashed = 0
skip = ("/proc", "/sys", "/dev")
for root, dirs, files in os.walk("/", topdown=True):
    dirs[:] = [d for d in dirs if not os.path.join(root, d).startswith(skip)]
    for f in files:
        p = os.path.join(root, f)
        if f.lower() in bad_names:
            name_hits.append(p)
        if f.lower().endswith(".ypf"):
            ypf_hits.append(p)
        if p.startswith(("/opt/venv", "/usr/lib/wine", "/usr/share/wine")):
            continue
        try:
            if os.path.islink(p) or not os.path.isfile(p) or os.path.getsize(p) > 100_000_000:
                continue
            h = hashlib.sha256(open(p, "rb").read()).hexdigest()
            hashed += 1
            if h in bad_sha:
                sha_hits.append(p)
        except OSError:
            pass
print(json.dumps({"files_hashed": hashed, "blacklist_name_hits": name_hits,
                  "blacklist_sha256_hits": sha_hits, "ypf_files": ypf_hits}))
"""
    p = run(["docker", "run", "--rm", "--platform", "linux/amd64", "--entrypoint", "python3",
             image, "-c", code, *BLACKLIST_SHA256.keys()], timeout=180)
    if p.returncode != 0:
        raise RuntimeError(f"container fs scan failed: {p.stderr[-400:]}")
    data = json.loads(p.stdout.strip().splitlines()[-1])
    data["ok"] = not data["blacklist_name_hits"] and not data["blacklist_sha256_hits"] and not data["ypf_files"]
    return data


def audit_saved_layers(image):
    with tempfile.NamedTemporaryFile(suffix=".tar", delete=False) as tmp:
        tar_path = Path(tmp.name)
    try:
        p = run(["docker", "save", "-o", str(tar_path), image], timeout=600)
        if p.returncode != 0:
            raise RuntimeError(f"docker save failed: {p.stderr[-400:]}")
        layers = []
        with tarfile.open(tar_path, "r") as tf:
            names = tf.getnames()
            blob_names = [n for n in names if (n.startswith("blobs/sha256/") or n.endswith("/layer.tar")) and not n.endswith(".json")]
            if not blob_names:
                blob_names = [n for n in names if n.endswith(".tar") and "manifest" not in n]
            for bn in sorted(blob_names):
                member = tf.getmember(bn)
                fobj = tf.extractfile(member)
                if fobj is None:
                    continue
                data = fobj.read()
                if len(data) < 512 or data[257:262] != b"ustar":
                    continue
                layer_hash = hashlib.sha256(data).hexdigest()
                files_hashed = 0
                name_hits, sha_hits, ypf_hits = [], [], []
                with tarfile.open(fileobj=io.BytesIO(data), mode="r:*") as ltf:
                    for m in ltf:
                        if not m.isfile() or m.size > 100_000_000:
                            continue
                        base = Path(m.name).name.lower()
                        if base in BLACKLIST_NAMES:
                            name_hits.append(m.name)
                        if base.endswith(".ypf"):
                            ypf_hits.append(m.name)
                        if m.name.startswith(("usr/lib/wine", "usr/share/wine", "opt/venv")):
                            continue
                        ef = ltf.extractfile(m)
                        if ef is None:
                            continue
                        content = ef.read()
                        h = hashlib.sha256(content).hexdigest()
                        files_hashed += 1
                        if h in BLACKLIST_SHA256:
                            sha_hits.append(f"{m.name}:{BLACKLIST_SHA256[h]}")
                layers.append({
                    "blob_sha256": layer_hash,
                    "files_hashed": files_hashed,
                    "blacklist_name_hits": name_hits,
                    "blacklist_sha256_hits": sha_hits,
                    "ypf_files": ypf_hits,
                    "ok": not name_hits and not sha_hits and not ypf_hits,
                })
        return {
            "layers_scanned": len(layers),
            "files_hashed": sum(l["files_hashed"] for l in layers),
            "ok": bool(layers) and all(l["ok"] for l in layers),
            "layer_details": layers,
        }
    finally:
        if tar_path.exists():
            tar_path.unlink()


def main(argv=None):
    ap = argparse.ArgumentParser(description="Audit reverse/wine Docker image for copyrighted files (zero hits required)")
    ap.add_argument("--image", default="yuris-re-wine:latest")
    ap.add_argument("--skip-layers", action="store_true")
    ap.add_argument("--out", type=Path)
    args = ap.parse_args(argv)
    res = {
        "image": args.image,
        "history": audit_history(args.image),
        "container_fs": audit_container_fs(args.image),
        "image_tar_layers": audit_saved_layers(args.image) if not args.skip_layers else {"ok": True, "skipped": True},
    }
    res["ok"] = res["history"]["ok"] and res["container_fs"]["ok"] and res["image_tar_layers"]["ok"]
    out = args.out or (results_dir() / "wine_image_copyright_audit.json")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(res, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps({k: (v.get("ok") if isinstance(v, dict) else v) for k, v in res.items()}, sort_keys=True))
    print(f"wrote {out}")
    return 0 if res["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
