"""跨场景译例与本机校勘记录。"""

from collections import defaultdict
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess


def _snapshot(root, revision, directories):
    tree = subprocess.check_output(
        ["git", "ls-tree", "-r", "-z", revision, "--", *directories], cwd=root
    )
    blobs = {}
    for item in tree.split(b"\0"):
        if not item:
            continue
        info, path = item.split(b"\t", 1)
        if re.fullmatch(rb"s\d+(?:\.jp)?\.jsonl", path.split(b"/")[-1]):
            blobs[path.decode()] = info.split()[-1]
    stream = io.BytesIO(subprocess.check_output(
        ["git", "cat-file", "--batch"], input=b"".join(oid + b"\n" for oid in blobs.values()), cwd=root
    ))
    result = {}
    for path in blobs:
        size = int(stream.readline().split()[-1])
        result[path] = stream.read(size)
        stream.read(1)
    return result


def _values(data, field):
    rows = (json.loads(line) for line in data.decode("utf-8-sig").splitlines() if line.strip())
    return {row["key"]: row[field] for row in rows if isinstance(row.get(field), str)}


def build_corpus(root, scenes, base, head, index):
    if not scenes:
        return []
    directories = sorted({str(Path(scene["path"]).parent) for scene in scenes})
    records = {}
    sources = defaultdict(list)
    for directory in directories:
        for path in sorted((root / directory).glob("s*.jp.jsonl")):
            if not re.fullmatch(r"s\d+\.jp\.jsonl", path.name):
                continue
            jp = _values(path.read_bytes(), "japanese")
            cn = path.with_name(path.name.replace(".jp.", "."))
            human = path.with_name(path.name.replace(".jp.", ".human."))
            current = _values(cn.read_bytes(), "translation") if cn.exists() else {}
            legacy = _values(human.read_bytes(), "human") if human.exists() else {}
            for key, text in jp.items():
                if not text.strip():
                    continue
                records[key] = [key, text, current.get(key), sources[key]]
                if legacy.get(key):
                    sources[key].append(["旧人工稿", legacy[key]])
    for examples in index.examples.values():
        for example in examples:
            key = example["key"]
            if key in records and records[key][2] == example["text"]:
                sources[key].insert(0, ["定稿正例", example["text"]])
    history = subprocess.check_output(
        ["git", "log", "-3", "--format=%H", base, "--", *directories], cwd=root, text=True
    ).splitlines()
    for revision in dict.fromkeys([head, base, *history]):
        snapshot = _snapshot(root, revision, directories)
        for path, data in snapshot.items():
            if path.endswith(".jp.jsonl"):
                continue
            jp = _values(snapshot.get(path[:-6] + ".jp.jsonl", b""), "japanese")
            for key, translation in _values(data, "translation").items():
                text = jp.get(key)
                if not text or not translation:
                    continue
                identifier = key if key in records and records[key][1] == text else (key, text)
                records.setdefault(identifier, [key, text, None, sources[identifier]])
                if not any(value == translation and label.startswith("Git") for label, value in sources[identifier]):
                    sources[identifier].append([f"Git {revision[:9]}", translation])
    return list(records.values())


def notebook_path(root):
    return Path(root) / "target/review/translation-notebook.json"


def load_notebook(root):
    path = notebook_path(root)
    data = path.read_bytes() if path.exists() else b"{}"
    book = json.loads(data)
    return {"notes": book.get("notes", {}), "accepted": book.get("accepted", {}),
            "approved": book.get("approved", {}), "revision": hashlib.sha256(data).hexdigest()}


def save_notebook(root, changes):
    book = load_notebook(root)
    if changes.get("revision") != book.pop("revision"):
        raise ValueError("校勘记录在另一页面已更新，请导出批注后重新载入")
    for name in ("notes", "accepted", "approved"):
        if name in changes:
            if not isinstance(changes[name], dict):
                raise ValueError("校勘记录格式无效")
            book[name] = changes[name]
    path = notebook_path(root)
    path.parent.mkdir(parents=True, exist_ok=True)
    temp = path.with_suffix(".tmp")
    temp.write_text(json.dumps(book, ensure_ascii=False, indent=2), encoding="utf-8")
    os.replace(temp, path)
    return load_notebook(root)["revision"]
