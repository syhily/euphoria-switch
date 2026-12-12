#!/usr/bin/env python3
"""生成基于 Git 变更的场景译文审校页，并提供本机回写服务。

用法:
  python3 switch/tools/translate/git_review.py
  python3 switch/tools/translate/git_review.py --base HEAD~1
  python3 switch/tools/translate/git_review.py --generate-only
  python3 switch/tools/translate/git_review.py --pr 123
  python3 switch/tools/translate/git_review.py switch/assets/translate/scenes/s138.jsonl

默认比较指定路径的工作区内容与 HEAD，包含已暂存、未暂存和未跟踪的 JSONL。
网页可应用当前选择并创建本地 commit，随后重建审校会话并刷新页面。
--pr 使用 GitHub PR 的基准和头部提交，在 target/review 下建立隔离 worktree；
提交后推送到 PR 来源分支，并同样重建审校会话。
每次生成使用新的 review id，网页选择按该 id 独立保存在 localStorage。
"""

import argparse
import copy
from datetime import datetime, timezone
import difflib
import hashlib
import html
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import threading
import webbrowser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review_constraints

REPO_ROOT = Path(__file__).resolve().parents[3]
ASSET_DIR = Path(__file__).resolve().parent / "git_review_assets"
DEFAULT_PATH = "switch/assets/translate/scenes"
DEFAULT_OUTPUT = "target/review/git-review/index.html"
MAX_REQUEST_BYTES = 10 * 1024 * 1024


class ReviewError(Exception):
    pass


def run_git(repo_root, *args, check=True):
    result = subprocess.run(
        ["git", *args], cwd=repo_root, capture_output=True, text=True, encoding="utf-8"
    )
    if check and result.returncode:
        raise ReviewError(result.stderr.strip() or f"git {' '.join(args)} 失败")
    return result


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
    index = scene_index(repo_root)
    constraint_index = review_constraints.ConstraintIndex(repo_root)
    scenes = []
    manifest_scenes = []

    for relative_path in changed_jsonl_paths(repo_root, base, paths):
        try:
            before_bytes = read_base_file(repo_root, base, relative_path)
            target = repo_root / relative_path
            after_bytes = target.read_bytes() if target.exists() else None
            before_rows = load_jsonl_bytes(before_bytes)
            after_rows = load_jsonl_bytes(after_bytes)
            jp_rows = review_constraints.load_jsonl(
                review_constraints.jp_path_for_scene(repo_root, {"path": relative_path})
            )
        except (OSError, UnicodeError, ReviewError) as error:
            raise ReviewError(f"读取 {relative_path} 失败: {error}") from error

        before_by_key = {row["key"]: row for row in before_rows}
        after_by_key = {row["key"]: row for row in after_rows}
        order = [row["key"] for row in after_rows]
        order.extend(key for key in before_by_key if key not in after_by_key)
        entries = []
        changed_entries = []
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
                changed_entries.append({"key": key, "before": before, "after": after})

        if not changed_entries:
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
            "changeCount": len(changed_entries),
            "entries": entries,
        }
        review_constraints.enrich_scene(scene, before_rows, after_rows, jp_rows, constraint_index)
        scenes.append(scene)
        manifest_scenes.append(
            {
                "id": scene_id,
                "path": relative_path,
                "digest": file_digest(after_bytes),
                "beforeExists": before_bytes is not None,
                "order": order,
                "changes": changed_entries,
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
    }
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

    session = f"pr-{number}-{secrets.token_hex(4)}"
    worktree = repo_root / "target/review/git-review-worktrees" / session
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


def initial_tabs(scenes):
    parts = []
    for index, scene in enumerate(scenes):
        selected = index == 0
        h_badge = (
            f'<span class="h-badge" title="H 文本 {scene["hLines"]} 行">H {scene["hLines"]}</span>'
            if scene["hLines"] else ""
        )
        parts.append(
            f'<button type="button" role="tab" id="tab-{html.escape(scene["id"])}" '
            f'data-scene="{html.escape(scene["id"])}" aria-selected="{str(selected).lower()}" '
            f'tabindex="{0 if selected else -1}">'
            f'<span class="tab-name">{html.escape(scene["id"])}{h_badge}</span>'
            f'<span class="tab-status">0/{scene["changeCount"]}</span></button>'
        )
    return "\n".join(parts)


def render_html(public, output_path):
    template = (ASSET_DIR / "review.html").read_text(encoding="utf-8")
    css = (ASSET_DIR / "review.css").read_text(encoding="utf-8")
    js = (ASSET_DIR / "review.js").read_text(encoding="utf-8")
    data = json.dumps(public, ensure_ascii=False, separators=(",", ":"))
    data = data.replace("&", "\\u0026").replace("<", "\\u003c").replace(">", "\\u003e")
    data = data.replace("\u2028", "\\u2028").replace("\u2029", "\\u2029")
    first_id = public["scenes"][0]["id"] if public["scenes"] else ""
    replacements = {
        "{{TITLE}}": html.escape(public["title"]),
        "{{CSS}}": css,
        "{{JS}}": js,
        "{{DATA}}": data,
        "{{TABS}}": initial_tabs(public["scenes"]),
        "{{FIRST_SCENE_ID}}": f"tab-{html.escape(first_id)}",
        "{{BASE}}": html.escape(public["base"]),
        "{{BASE_COMMIT}}": html.escape(public["baseCommit"][:12]),
        "{{SCENE_COUNT}}": str(len(public["scenes"])),
        "{{CHANGE_COUNT}}": str(sum(s["changeCount"] for s in public["scenes"])),
    }
    for token, value in replacements.items():
        template = template.replace(token, value)
    output_path = Path(output_path)
    output_path.parent.mkdir(parents=True, exist_ok=True)
    temporary = output_path.with_suffix(output_path.suffix + ".tmp")
    temporary.write_text(template, encoding="utf-8")
    os.replace(temporary, output_path)
    return output_path


def serialize_rows(rows):
    if not rows:
        return b""
    return (
        "\n".join(json.dumps(row, ensure_ascii=False, sort_keys=True) for row in rows) + "\n"
    ).encode("utf-8")


def apply_decisions(manifest, decisions):
    if decisions.get("reviewId") != manifest["reviewId"]:
        raise ReviewError("审校会话不匹配，请使用本次生成器打开的网页")
    requested = decisions.get("choices")
    if not isinstance(requested, dict):
        raise ReviewError("choices 必须是场景选择对象")

    by_scene = {scene["id"]: scene for scene in manifest["scenes"]}
    prepared = []
    for scene_id, scene_choices in requested.items():
        scene = by_scene.get(scene_id)
        if scene is None:
            raise ReviewError(f"未知场景 {scene_id}")
        if not isinstance(scene_choices, dict):
            raise ReviewError(f"场景 {scene_id} 的选择格式无效")
        changes = {entry["key"]: entry for entry in scene["changes"]}
        for key, choice in scene_choices.items():
            if key not in changes:
                raise ReviewError(f"场景 {scene_id} 包含未知条目 {key}")
            if choice not in ("old", "new"):
                raise ReviewError(f"条目 {key} 的选择必须是 old 或 new")

        target = (Path(manifest["repoRoot"]) / scene["path"]).resolve()
        repo_root = Path(manifest["repoRoot"]).resolve()
        if repo_root != target and repo_root not in target.parents:
            raise ReviewError("回写路径超出仓库")
        current_bytes = target.read_bytes() if target.exists() else None
        if file_digest(current_bytes) != scene["digest"]:
            raise ReviewError(f"{scene['path']} 已在生成网页后发生变化，请重新生成审校页")
        current_rows = load_jsonl_bytes(current_bytes)
        result = {row["key"]: copy.deepcopy(row) for row in current_rows}
        for key, choice in scene_choices.items():
            desired = changes[key]["before" if choice == "old" else "after"]
            if desired is None:
                result.pop(key, None)
            else:
                result[key] = copy.deepcopy(desired)
        order = scene["order"] + [key for key in result if key not in scene["order"]]
        rows = [result[key] for key in order if key in result]
        if not rows and not scene["beforeExists"]:
            output_bytes = None
        else:
            output_bytes = serialize_rows(rows)
        prepared.append((scene, target, current_bytes, output_bytes))

    applied = 0
    for scene, target, current_bytes, output_bytes in prepared:
        if output_bytes != current_bytes:
            if output_bytes is None:
                target.unlink()
            else:
                target.parent.mkdir(parents=True, exist_ok=True)
                temporary = target.with_suffix(target.suffix + ".review-tmp")
                temporary.write_bytes(output_bytes)
                os.replace(temporary, target)
        scene["digest"] = file_digest(output_bytes)
        applied += sum(
            1
            for entry in scene["changes"]
            if entry["key"] in requested.get(scene["id"], {})
        )
    return {"applied": applied, "scenes": len(prepared)}


def validate_commit_request(manifest, request):
    if request.get("reviewId") != manifest["reviewId"]:
        raise ReviewError("审校会话不匹配，请使用本次生成器打开的网页")
    message = str(request.get("message", "")).strip()
    if not message or len(message) > 200 or "\x00" in message:
        raise ReviewError("提交说明需为 1–200 个字符")
    return message


def check_commit_constraints(manifest, request):
    constraint_issues = review_constraints.commit_constraint_issues(
        manifest, request.get("dispositions", {})
    )
    if constraint_issues:
        preview = "; ".join(
            f"{issue['key']}:{issue['rule']}" for issue in constraint_issues[:6]
        )
        raise ReviewError(
            f"仍有 {len(constraint_issues)} 条提交阻断约束: {preview}。"
            "hard/contract 必须修复，其他 high 可标记误报或有意保留"
        )


def commit_local(manifest, request):
    if manifest.get("pr"):
        raise ReviewError("PR 审校请使用 PR 提交模式")
    message = validate_commit_request(manifest, request)
    repo_root = Path(manifest["repoRoot"])
    current_head = run_git(repo_root, "rev-parse", "HEAD").stdout.strip()
    if current_head != manifest["headCommit"]:
        raise ReviewError("仓库已有其他提交，请重新生成审校页")

    allowed = sorted({scene["path"] for scene in manifest["scenes"]})
    changed = run_git(
        repo_root, "diff", "--name-only", "HEAD", "--", *allowed
    ).stdout.splitlines()
    changed += run_git(
        repo_root, "ls-files", "--others", "--exclude-standard", "--", *allowed
    ).stdout.splitlines()
    if not changed:
        raise ReviewError("没有可提交的改动，请先在网页中选择并提交审核")
    check_commit_constraints(manifest, request)
    run_git(repo_root, "diff", "--check", "HEAD", "--", *allowed)
    run_git(repo_root, "add", "--all", "--", *allowed)
    staged = run_git(
        repo_root, "diff", "--cached", "--quiet", "HEAD", "--", *allowed, check=False
    )
    if staged.returncode == 0:
        raise ReviewError("没有可提交的审校改动")
    if staged.returncode != 1:
        raise ReviewError(staged.stderr.strip() or "无法检查暂存的审校改动")
    run_git(repo_root, "commit", "-m", message, "--only", "--", *allowed)
    commit = run_git(repo_root, "rev-parse", "HEAD").stdout.strip()
    return {"commit": commit, "message": message}


def commit_pr(manifest, request):
    pr = manifest.get("pr")
    if not pr:
        raise ReviewError("本次审校不是 PR 模式")
    message = validate_commit_request(manifest, request)
    worktree = Path(pr["worktree"])
    current_head = run_git(worktree, "rev-parse", "HEAD").stdout.strip()
    if current_head != pr["headRefOid"]:
        raise ReviewError("PR 工作区已有其他提交，请重新生成审校页")

    allowed = sorted({scene["path"] for scene in manifest["scenes"]})
    changed = run_git(worktree, "diff", "--name-only", "HEAD", "--").stdout.splitlines()
    changed += run_git(
        worktree, "ls-files", "--others", "--exclude-standard", "--"
    ).stdout.splitlines()
    unexpected = sorted(set(changed) - set(allowed))
    if unexpected:
        raise ReviewError("工作区包含审校范围外的改动: " + ", ".join(unexpected[:5]))
    if not changed:
        raise ReviewError("没有可提交的改动，请先在网页中应用选择")
    check_commit_constraints(manifest, request)
    run_git(worktree, "diff", "--check", "HEAD", "--", *allowed)
    run_git(worktree, "add", "--all", "--", *allowed)
    staged = run_git(worktree, "diff", "--cached", "--quiet", check=False)
    if staged.returncode == 0:
        raise ReviewError("没有可提交的审校改动")
    run_git(worktree, "commit", "-m", message)
    commit = run_git(worktree, "rev-parse", "HEAD").stdout.strip()
    push = run_git(
        worktree,
        "push",
        pr["pushUrl"],
        f"HEAD:refs/heads/{pr['headRefName']}",
        check=False,
    )
    if push.returncode:
        detail = push.stderr.strip() or "git push 失败"
        raise ReviewError(f"本地提交 {commit[:12]} 已创建，但推送失败: {detail}")
    pr["headRefOid"] = commit
    commit_url = pr["pushUrl"][:-4] + f"/commit/{commit}"
    return {"commit": commit, "commitUrl": commit_url, "message": message}


def regenerate_review(manifest, paths, output, commit):
    pr = manifest.get("pr")
    if pr:
        public, regenerated = build_review(pr["worktree"], manifest["base"], paths)
        public["pr"] = {
            key: value
            for key, value in pr.items()
            if key not in {"worktree", "pushUrl", "maintainerCanModify"}
        }
        regenerated["pr"] = pr
    else:
        public, regenerated = build_review(manifest["repoRoot"], manifest["base"], paths)
    public["lastCommit"] = {
        "hash": commit["commit"],
        "url": commit.get("commitUrl"),
        "message": commit["message"],
    }
    render_html(public, output)
    return public, regenerated


def make_regenerator(manifest, paths, output):
    def regenerate(commit):
        _, regenerated = regenerate_review(manifest, paths, output, commit)
        return regenerated, Path(output).read_bytes()

    return regenerate


def json_response(handler, status, payload):
    data = json.dumps(payload, ensure_ascii=False).encode("utf-8")
    handler.send_response(status)
    handler.send_header("Content-Type", "application/json; charset=utf-8")
    handler.send_header("Content-Length", str(len(data)))
    handler.send_header("Cache-Control", "no-store")
    handler.end_headers()
    handler.wfile.write(data)


def make_handler(manifest, page_bytes, regenerate=None):
    apply_lock = threading.Lock()
    page = {"bytes": page_bytes}

    class ReviewHandler(BaseHTTPRequestHandler):
        server_version = "TranslationReview/1"

        def end_headers(self):
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Referrer-Policy", "no-referrer")
            super().end_headers()

        def do_GET(self):
            route = urlparse(self.path).path
            if route in ("/", "/index.html"):
                self.send_response(200)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Content-Length", str(len(page["bytes"])))
                self.send_header("Cache-Control", "no-store")
                self.end_headers()
                self.wfile.write(page["bytes"])
            elif route == "/api/status":
                json_response(self, 200, {"reviewId": manifest["reviewId"]})
            else:
                json_response(self, 404, {"error": "页面不存在"})

        def do_POST(self):
            route = urlparse(self.path).path
            if route not in ("/api/apply", "/api/commit"):
                json_response(self, 404, {"error": "接口不存在"})
                return
            origin = self.headers.get("Origin")
            if origin and origin != f"http://{self.headers.get('Host', '')}":
                json_response(self, 403, {"error": "请求来源不匹配"})
                return
            try:
                length = int(self.headers.get("Content-Length", "0"))
            except ValueError:
                length = 0
            if length <= 0 or length > MAX_REQUEST_BYTES:
                json_response(self, 413, {"error": "请求为空或过大"})
                return
            try:
                payload = json.loads(self.rfile.read(length).decode("utf-8"))
                with apply_lock:
                    if route == "/api/apply":
                        result = apply_decisions(manifest, payload)
                    else:
                        if "choices" in payload:
                            apply_decisions(manifest, payload)
                        result = (
                            commit_pr(manifest, payload)
                            if manifest.get("pr")
                            else commit_local(manifest, payload)
                        )
                        if regenerate:
                            try:
                                regenerated, page["bytes"] = regenerate(result)
                            except (ReviewError, ValueError, UnicodeError, OSError) as error:
                                result["regenerated"] = False
                                result["regenerationError"] = str(error)
                            else:
                                manifest.clear()
                                manifest.update(regenerated)
                                result["regenerated"] = True
                                result["reviewId"] = manifest["reviewId"]
                json_response(self, 200, result)
            except (ReviewError, ValueError, UnicodeError, OSError) as error:
                json_response(self, 409, {"error": str(error)})

        def log_message(self, fmt, *args):
            sys.stderr.write(f"[review] {self.address_string()} {fmt % args}\n")

    return ReviewHandler


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", nargs="*", help=f"要比较的 Git 路径，默认 {DEFAULT_PATH}")
    parser.add_argument("--base", default="HEAD", help="变更前的 Git 修订版本，默认 HEAD")
    parser.add_argument("--pr", help="GitHub PR 编号、分支或 URL；使用隔离 worktree 并启用提交推送")
    parser.add_argument("--output", default=DEFAULT_OUTPUT, help=f"网页路径，默认 {DEFAULT_OUTPUT}")
    parser.add_argument("--host", default="127.0.0.1", help="回写服务监听地址")
    parser.add_argument("--port", type=int, default=0, help="回写服务端口，默认自动分配")
    parser.add_argument("--generate-only", action="store_true", help="只生成网页，不启动回写服务")
    parser.add_argument("--no-browser", action="store_true", help="启动服务但不自动打开浏览器")
    return parser.parse_args(argv)


def main(argv=None):
    args = parse_args(argv)
    review_paths = args.paths or [DEFAULT_PATH]
    try:
        if args.pr:
            if args.base != "HEAD":
                raise ReviewError("--pr 会自动使用 PR 基准，不能同时指定 --base")
            public, manifest = build_pr_review(REPO_ROOT, args.pr, review_paths)
        else:
            public, manifest = build_review(REPO_ROOT, args.base, review_paths)
    except (ReviewError, ValueError, OSError) as error:
        print(f"生成失败: {error}", file=sys.stderr)
        return 1
    if not public["scenes"]:
        print("指定路径没有可审校的 translation 变更", file=sys.stderr)
        return 1
    output = Path(args.output)
    if not output.is_absolute():
        output = REPO_ROOT / output
    render_html(public, output)
    total = sum(scene["changeCount"] for scene in public["scenes"])
    print(f"已生成 {len(public['scenes'])} 个场景、{total} 处变更: {output}")
    if public.get("pr"):
        print(f"PR #{public['pr']['number']}: {public['pr']['title']} ({public['pr']['url']})")
        print(f"隔离工作区: {manifest['pr']['worktree']}")
    if args.generate_only:
        return 0

    regenerate = make_regenerator(manifest, review_paths, output)
    server = ThreadingHTTPServer(
        (args.host, args.port), make_handler(manifest, output.read_bytes(), regenerate)
    )
    url = f"http://{args.host}:{server.server_address[1]}/"
    print(f"本机回写服务: {url}")
    print("在网页中完成选择后可直接提交审核；提交成功会重建并刷新页面。按 Ctrl+C 停止服务。")
    if not args.no_browser:
        webbrowser.open(url)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\n审校服务已停止；网页中的选择仍保留在 localStorage。")
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
