"""统一解析选择；回写合并到初始工作稿，提交合并到 HEAD。"""
import copy
from pathlib import Path

from .repository import (
    ReviewError, file_digest, load_jsonl_bytes, read_base_file, serialize_rows,
    write_file_bytes,
)


def _resolve_choice(change, key, choice):
    if choice in ("old", "new"):
        desired = change["before" if choice == "old" else "after"]
        return copy.deepcopy(desired) if desired is not None else None
    if (
        isinstance(choice, dict)
        and choice.get("kind") == "custom"
        and choice.get("base") in ("old", "new")
        and isinstance(choice.get("text"), str)
    ):
        base = choice["base"]
        desired = change["before" if base == "old" else "after"]
        if desired is None:
            desired = change["after" if base == "old" else "before"]
        desired = copy.deepcopy(desired)
        desired["translation"] = choice["text"]
        return desired
    raise ReviewError(f"条目 {key} 的选择必须是 old、new 或有效的自定义文本")


def _scenes(manifest, requested):
    if not isinstance(requested, dict):
        raise ReviewError("choices 必须是场景选择对象")
    by_id = {scene["id"]: scene for scene in manifest["scenes"]}
    for sid, choices in requested.items():
        if sid not in by_id:
            raise ReviewError(f"未知场景 {sid}")
        if not isinstance(choices, dict):
            raise ReviewError(f"场景 {sid} 的选择格式无效")
        yield by_id[sid], choices


def _snapshot(manifest, scene):
    root = Path(manifest["repoRoot"]).resolve()
    target = (root / scene["path"]).resolve()
    if root not in target.parents:
        raise ReviewError("回写路径超出仓库")
    data = target.read_bytes() if target.exists() else None
    if file_digest(data) != scene["digest"]:
        raise ReviewError(f"{scene['path']} 已在生成网页后发生变化，请重新生成审校页")
    return target, data


def selected_rows(scene, choices):
    changes = {entry["key"]: entry for entry in scene["changes"]}
    for key, choice in choices.items():
        if key not in changes:
            raise ReviewError(f"场景 {scene['id']} 包含未知条目 {key}")
        yield key, _resolve_choice(changes[key], key, choice)


def _merge(scene, choices, rows, order):
    result = {row["key"]: row for row in rows}
    for key, desired in selected_rows(scene, choices):
        if desired is None:
            result.pop(key, None)
        else:
            result[key] = desired
    keys = dict.fromkeys([*order, *scene["order"], *result])
    return [result[key] for key in keys if key in result]


def apply_decisions(manifest, decisions):
    if decisions.get("reviewId") != manifest["reviewId"]:
        raise ReviewError("审校会话不匹配，请使用本次生成器打开的网页")
    requested = decisions.get("choices")
    if not isinstance(requested, dict):
        raise ReviewError("choices 必须是场景选择对象")

    prepared = []
    previous = manifest.get("appliedChoices", {})
    affected = dict.fromkeys(previous, {})
    affected.update(requested)
    for scene, choices in _scenes(manifest, affected):
        target, current_bytes = _snapshot(manifest, scene)
        original = scene.setdefault("originalBytes", current_bytes)
        current_rows = load_jsonl_bytes(original)
        rows = _merge(scene, choices, current_rows, scene["order"])
        if rows == current_rows:
            output_bytes = original
        elif not rows and not scene["beforeExists"]:
            output_bytes = None
        else:
            output_bytes = serialize_rows(rows)
        prepared.append((scene, target, current_bytes, output_bytes))

    written = []
    try:
        for item in prepared:
            scene, target, current_bytes, output_bytes = item
            if output_bytes != current_bytes:
                write_file_bytes(target, output_bytes)
                written.append(item)
    except OSError:
        for _, target, previous, _ in reversed(written):
            write_file_bytes(target, previous)
        raise
    for scene, _, _, output_bytes in prepared:
        scene["digest"] = file_digest(output_bytes)
    manifest["appliedChoices"] = copy.deepcopy(requested)
    applied = sum(map(len, requested.values()))
    return {"applied": applied, "scenes": len(prepared)}


def selected_commit_files(manifest, revision, choices):
    repo_root = Path(manifest["repoRoot"])
    prepared = []
    for scene, selected in _scenes(manifest, choices):
        if not selected:
            continue
        target, current_bytes = _snapshot(manifest, scene)
        head_bytes = read_base_file(repo_root, revision, scene["path"])
        head_rows = load_jsonl_bytes(head_bytes)
        order = [row["key"] for row in head_rows]
        rows = _merge(scene, selected, head_rows, order)
        output_bytes = None if not rows and head_bytes is None else serialize_rows(rows)
        if output_bytes != head_bytes:
            prepared.append((scene, target, current_bytes, output_bytes))
    return prepared
