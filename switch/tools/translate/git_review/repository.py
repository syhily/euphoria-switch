"""仓库路径、Git 快照和 JSONL 文件读写。"""
import hashlib
import json
import os
from pathlib import Path
import subprocess

REPO_ROOT = Path(__file__).resolve().parents[4]
DEFAULT_PATH = "switch/assets/translate/scenes"


class ReviewError(Exception):
    pass


def run_git(repo_root, *args, check=True):
    result = subprocess.run(
        ["git", *args], cwd=repo_root, capture_output=True, text=True, encoding="utf-8"
    )
    if check and result.returncode:
        raise ReviewError(result.stderr.strip() or f"git {' '.join(args)} 失败")
    return result


def read_base_file(repo_root, base, relative_path):
    result = run_git(repo_root, "show", f"{base}:{relative_path}", check=False)
    if result.returncode:
        probe = run_git(
            repo_root, "cat-file", "-e", f"{base}:{relative_path}", check=False
        )
        if probe.returncode == 0:
            raise ReviewError(result.stderr.strip() or f"无法读取 {base}:{relative_path}")
        return None
    return result.stdout.encode("utf-8")


def changed_jsonl_paths(repo_root, base, paths):
    changed = run_git(
        repo_root, "diff", "--name-only", "--diff-filter=ACDMRTUXB", base, "--", *paths
    ).stdout.splitlines()
    untracked = run_git(
        repo_root, "ls-files", "--others", "--exclude-standard", "--", *paths
    ).stdout.splitlines()
    return sorted({path for path in changed + untracked if path.endswith(".jsonl")})


def file_digest(data):
    return hashlib.sha256(data).hexdigest() if data is not None else None


def load_jsonl_bytes(data):
    if data is None:
        return []
    text = data.decode("utf-8-sig")
    rows = []
    for line_number, line in enumerate(text.splitlines(), 1):
        if not line.strip():
            continue
        try:
            row = json.loads(line)
        except ValueError as error:
            raise ReviewError(f"JSONL 第 {line_number} 行无效: {error}") from error
        if not isinstance(row, dict) or not isinstance(row.get("key"), str):
            raise ReviewError(f"JSONL 第 {line_number} 行缺少字符串 key")
        rows.append(row)
    keys = [row["key"] for row in rows]
    if len(keys) != len(set(keys)):
        raise ReviewError("JSONL 中存在重复 key")
    return rows


def serialize_rows(rows):
    if not rows:
        return b""
    return (
        "\n".join(json.dumps(row, ensure_ascii=False, sort_keys=True) for row in rows) + "\n"
    ).encode("utf-8")


def write_file_bytes(target, data):
    if data is None:
        if target.exists():
            target.unlink()
        return
    target.parent.mkdir(parents=True, exist_ok=True)
    temporary = target.with_suffix(target.suffix + ".review-tmp")
    temporary.write_bytes(data)
    os.replace(temporary, target)
