"""审校提交、PR 推送及提交失败时的工作区恢复。"""
from pathlib import Path

from .constraints import commit_constraint_issues
from .decisions import apply_decisions, selected_commit_files
from .repository import ReviewError, run_git, write_file_bytes


def validate_commit_request(manifest, request):
    if request.get("reviewId") != manifest["reviewId"]:
        raise ReviewError("审校会话不匹配，请使用本次生成器打开的网页")
    message = str(request.get("message", "")).strip()
    if not message or len(message) > 200 or "\x00" in message:
        raise ReviewError("提交说明需为 1–200 个字符")
    return message


def check_commit_constraints(manifest, request):
    constraint_issues = commit_constraint_issues(
        manifest, request.get("dispositions", {}), request.get("choices")
    )
    if constraint_issues:
        preview = "; ".join(
            f"{issue['key']}:{issue['rule']}" for issue in constraint_issues[:6]
        )
        raise ReviewError(
            f"仍有 {len(constraint_issues)} 条提交阻断约束: {preview}。"
            "hard/contract 必须修复，其他 high 可标记误报或有意保留"
        )


def commit_selected_files(repo_root, prepared, message):
    if not prepared:
        raise ReviewError("所选条目与当前提交一致，没有可提交的审校改动")
    allowed = sorted({scene["path"] for scene, _, _, _ in prepared})
    try:
        for _, target, _, output_bytes in prepared:
            write_file_bytes(target, output_bytes)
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
    finally:
        for _, target, current_bytes, _ in prepared:
            write_file_bytes(target, current_bytes)
    return run_git(repo_root, "rev-parse", "HEAD").stdout.strip()


def commit_local(manifest, request):
    if manifest.get("pr"):
        raise ReviewError("PR 审校请使用 PR 提交模式")
    message = validate_commit_request(manifest, request)
    repo_root = Path(manifest["repoRoot"]).resolve()
    current_head = run_git(repo_root, "rev-parse", "HEAD").stdout.strip()
    if current_head != manifest["headCommit"]:
        raise ReviewError("仓库已有其他提交，请重新生成审校页")

    check_commit_constraints(manifest, request)
    prepared = selected_commit_files(
        manifest, current_head, request.get("choices", {})
    )
    commit = commit_selected_files(repo_root, prepared, message)
    return {"commit": commit, "message": message}


def commit_pr(manifest, request):
    pr = manifest.get("pr")
    if not pr:
        raise ReviewError("本次审校不是 PR 模式")
    message = validate_commit_request(manifest, request)
    worktree = Path(pr["worktree"]).resolve()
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
    prepared = selected_commit_files(
        manifest, current_head, request.get("choices", {})
    )
    commit = commit_selected_files(worktree, prepared, message)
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


def apply_and_commit(manifest, request):
    validate_commit_request(manifest, request)
    if not isinstance(request.get("dispositions", {}), dict):
        raise ReviewError("约束处置格式无效")
    root = manifest["repoRoot"]
    head = run_git(root, "rev-parse", "HEAD").stdout.strip()
    if head != manifest["headCommit"]:
        raise ReviewError("仓库已有其他提交，请重新生成审校页")
    previous = manifest.get("appliedChoices", {})
    apply_decisions(manifest, request)
    try:
        commit = commit_pr if manifest.get("pr") else commit_local
        return commit(manifest, request)
    except (ReviewError, ValueError, OSError):
        if run_git(root, "rev-parse", "HEAD").stdout.strip() == head:
            apply_decisions(manifest, {"reviewId": manifest["reviewId"], "choices": previous})
        raise
