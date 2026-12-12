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
每次生成使用新 review id，本机按基准、路径和条目快照从 target/review/sessions 恢复审校进度。
本机服务将批注、审定译例和异译判断保存到 target/review/translation-notebook.json。
记忆库读取场景目录的旧人工稿、当前 HEAD、比较基准和基准最近三次相关提交。
"""

import argparse
from http.server import ThreadingHTTPServer
from pathlib import Path
import sys
import webbrowser

from .builder import build_pr_review, build_review
from .render import render_html
from .repository import DEFAULT_PATH, REPO_ROOT, ReviewError
from .server import make_handler, make_regenerator

DEFAULT_OUTPUT = "target/review/git-review/index.html"


def parse_args(argv=None):
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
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
        print("\n审校服务已停止；已同步的审校进度保存在 target/review/sessions。")
    finally:
        server.server_close()
    return 0
