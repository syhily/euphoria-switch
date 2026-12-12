"""从工作区或隔离的 PR 工作树构建页面数据和回写清单。"""
from datetime import datetime, timezone
import difflib
import json
from pathlib import Path
import re
import secrets
import subprocess
from urllib.parse import urlparse

from . import constraints, library, session
from .repository import (
    DEFAULT_PATH, REPO_ROOT, ReviewError, changed_jsonl_paths, file_digest,
    load_jsonl_bytes, read_base_file, run_git,
)


def diff_opcodes(before, after):
    if before is None or after is None or before == after:
        return None
    matcher = difflib.SequenceMatcher(a=before, b=after, autojunk=False)
    return [list(opcode) for opcode in matcher.get_opcodes()]


def classify_stage(scene_id):
    number = scene_id[1:].split(".", 1)[0]
    if not number.isdigit():
        return "其他剧情"
    sid = int(number)
    if 138 <= sid <= 170:
        return "OP／序章"
    if 171 <= sid <= 239:
        return "初期游戏"
    if 240 <= sid <= 340:
        return "中盘"
    if 341 <= sid <= 356:
        return "梨香崩坏"
    if 357 <= sid <= 399 or 530 <= sid <= 544:
        return "菜月段落"
    if 400 <= sid <= 487 or 519 <= sid <= 529 or 545 <= sid <= 554:
        return "后期游戏"
    if 488 <= sid <= 500:
        return "凛音教团"
    if 501 <= sid <= 518:
        return "梨香之死／天台"
    if 555 <= sid <= 563:
        return "叶的真相"
    if 564 <= sid <= 584:
        return "终局／乐园"
    if 585 <= sid <= 591:
        return "后日谈"
    return "其他剧情"


def is_emotional_scene(scene_id):
    number = scene_id[1:].split(".", 1)[0]
    if not number.isdigit():
        return False
    sid = int(number)
    return sid in {184, 185, 203, 312, 418, 419, 489, 490} or 501 <= sid <= 518 or 564 <= sid <= 584 or 589 <= sid <= 591


def scene_index(repo_root):
    path = repo_root / "docs/translate/scene-index.tsv"
    index = {}
    try:
        lines = path.read_text(encoding="utf-8").splitlines()
    except OSError:
        return index
    for line in lines[1:]:
        columns = line.split("\t")
        if len(columns) >= 8 and columns[0].isdigit():
            index[f"s{columns[0]}"] = {
                "segment": columns[1],
                "hLines": int(columns[5]) if columns[5].isdigit() else 0,
                "speakers": columns[6],
                "sample": columns[7],
            }
    return index


def build_review(repo_root=REPO_ROOT, base="HEAD", paths=None):
    repo_root = Path(repo_root).resolve()
    paths = paths or [DEFAULT_PATH]
    base_commit = run_git(repo_root, "rev-parse", base).stdout.strip()
    head_commit = run_git(repo_root, "rev-parse", "HEAD").stdout.strip()
    checkpoint = session.checkpoint(repo_root, base, paths)
    saved = session.load(checkpoint)
    if saved.get("head") != head_commit:
        saved.pop("files", None)
    index = scene_index(repo_root)
    constraint_index = constraints.ConstraintIndex(repo_root)
    scenes = []
    manifest_scenes = []

    changed_paths = set(changed_jsonl_paths(repo_root, base, paths))
    restored_paths = {name for name in saved.get("files", {}) if re.fullmatch(r"switch/assets/translate/scenes/s[0-9]+\.jsonl", name)}
    for relative_path in sorted(changed_paths | restored_paths):
        try:
            before_bytes = read_base_file(repo_root, base, relative_path)
            target = repo_root / relative_path
            after_bytes = target.read_bytes() if target.exists() else None
            before_rows = load_jsonl_bytes(before_bytes)
            original = session.original(saved, relative_path, after_bytes)
            after_rows = load_jsonl_bytes(original)
            jp_rows = constraints.load_jsonl(
                constraints.jp_path_for_scene(repo_root, {"path": relative_path})
            )
        except (OSError, UnicodeError, ReviewError) as error:
            raise ReviewError(f"读取 {relative_path} 失败: {error}") from error

        before_by_key = {row["key"]: row for row in before_rows}
        after_by_key = {row["key"]: row for row in after_rows}
        order = [row["key"] for row in after_rows]
        order.extend(key for key in before_by_key if key not in after_by_key)
        entries = []
        change_count = 0
        for key in order:
            before = before_by_key.get(key)
            after = after_by_key.get(key)
            before_text = before.get("translation", "") if before else None
            after_text = after.get("translation", "") if after else None
            changed = before_text != after_text
            reference = after or before
            entries.append(
                {
                    "key": key,
                    "pc": reference.get("pc"),
                    "line": reference.get("line"),
                    "before": before_text,
                    "after": after_text,
                    "changed": changed,
                    "diff": diff_opcodes(before_text, after_text),
                }
            )
            if changed:
                change_count += 1

        if not change_count:
            continue
        scene_id = Path(relative_path).stem
        details = index.get(scene_id, {})
        scene = {
            "id": scene_id,
            "path": relative_path,
            "segment": details.get("segment", ""),
            "stage": classify_stage(scene_id),
            "hLines": details.get("hLines", 0),
            "emotional": is_emotional_scene(scene_id) and not details.get("hLines", 0),
            "speakers": details.get("speakers", ""),
            "sample": details.get("sample", ""),
            "changeCount": change_count,
            "entries": entries,
        }
        constraints.enrich_scene(scene, before_rows, after_rows, jp_rows, constraint_index)
        scenes.append(scene)
        manifest_scenes.append(
            {
                "id": scene_id,
                "path": relative_path,
                "digest": file_digest(after_bytes),
                "beforeExists": before_bytes is not None,
                "order": order,
                "changes": [{"key": key, "before": before_by_key.get(key), "after": after_by_key.get(key)} for key in order],
                "jp": {row["key"]: row.get("japanese", "") for row in jp_rows},
                "originalBytes": original,
                "hLines": scene["hLines"],
            }
        )

    scenes.sort(key=lambda scene: scene["path"])
    review_id = secrets.token_urlsafe(18)
    generated_at = datetime.now(timezone.utc).isoformat()
    public = {
        "schema": 1,
        "reviewId": review_id,
        "title": "Euphoria 译文审校",
        "base": base,
        "baseCommit": base_commit,
        "generatedAt": generated_at,
        "constraints": constraint_index.public_metadata(),
        "stages": {sid: classify_stage(sid) for sid in index},
        "terms": constraint_index.glossary_terms,
        "corpus": library.build_corpus(repo_root, scenes, base_commit, head_commit, constraint_index),
        "notebook": library.load_notebook(repo_root),
        "scenes": scenes,
    }
    manifest = {
        "schema": 1,
        "reviewId": review_id,
        "base": base,
        "baseCommit": base_commit,
        "headCommit": head_commit,
        "repoRoot": str(repo_root),
        "scenes": manifest_scenes,
        "checkpoint": str(checkpoint),
    }
    session.restore(manifest, saved, public)
    return public, manifest


def load_pr_metadata(repo_root, pr):
    fields = (
        "number,title,url,state,baseRefName,baseRefOid,headRefName,headRefOid,"
        "headRepository,headRepositoryOwner,isCrossRepository,maintainerCanModify"
    )
    result = subprocess.run(
        ["gh", "pr", "view", str(pr), "--json", fields],
        cwd=repo_root,
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    if result.returncode:
        raise ReviewError(result.stderr.strip() or f"无法读取 PR {pr}")
    metadata = json.loads(result.stdout)
    if metadata.get("state") != "OPEN":
        raise ReviewError(f"PR #{metadata.get('number')} 不是开放状态")
    return metadata


def build_pr_review(repo_root, pr, paths=None):
    repo_root = Path(repo_root).resolve()
    metadata = load_pr_metadata(repo_root, pr)
    number = metadata["number"]
    run_git(repo_root, "fetch", "origin", metadata["baseRefName"])
    run_git(repo_root, "fetch", "origin", f"pull/{number}/head")
    fetched_head = run_git(repo_root, "rev-parse", "FETCH_HEAD").stdout.strip()
    if fetched_head != metadata["headRefOid"]:
        raise ReviewError("PR 在读取期间已更新，请重新运行生成器")
    run_git(repo_root, "cat-file", "-e", metadata["baseRefOid"])
    merge_base = run_git(
        repo_root, "merge-base", metadata["baseRefOid"], metadata["headRefOid"]
    ).stdout.strip()
    if not merge_base:
        raise ReviewError("PR 基准与头部没有共同祖先")

    worktree = repo_root / "target/review/git-review-worktrees" / f"pr-{number}-{secrets.token_hex(4)}"
    worktree.parent.mkdir(parents=True, exist_ok=True)
    run_git(repo_root, "worktree", "add", "--detach", str(worktree), metadata["headRefOid"])
    public, manifest = build_review(worktree, merge_base, paths)
    repository = metadata["headRepository"]["nameWithOwner"]
    host = urlparse(metadata["url"]).hostname or "github.com"
    push_url = f"https://{host}/{repository}.git"
    public_pr = {
        "number": number,
        "title": metadata["title"],
        "url": metadata["url"],
        "baseRefName": metadata["baseRefName"],
        "headRefName": metadata["headRefName"],
        "headRefOid": metadata["headRefOid"],
        "repository": repository,
        "isCrossRepository": metadata["isCrossRepository"],
    }
    public["pr"] = public_pr
    manifest["pr"] = {
        **public_pr,
        "worktree": str(worktree),
        "pushUrl": push_url,
        "maintainerCanModify": metadata["maintainerCanModify"],
    }
    return public, manifest
