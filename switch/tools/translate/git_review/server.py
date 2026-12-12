"""本机审校页和串行化请求处理。"""
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import sys
import threading
from urllib.parse import urlparse

from . import constraints, library, session
from .builder import build_review
from .commit import apply_and_commit
from .render import render_html
from .repository import ReviewError

MAX_REQUEST_BYTES = 10 * 1024 * 1024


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
    index = constraints.ConstraintIndex(manifest["repoRoot"])

    def dispatch(route, payload):
        if not isinstance(payload, dict):
            raise ReviewError("请求必须为对象")
        if payload.get("reviewId") != manifest["reviewId"]:
            raise ReviewError("审校会话已更新，请刷新页面")
        if "previous" in payload and payload["previous"] != manifest.get("appliedChoices", {}):
            raise ReviewError("回写记录已变化，请刷新页面再操作")
        if route in ("/api/session", "/api/commit", "/api/apply") and "revision" in payload:
            if payload["revision"] != manifest["sessionRevision"]:
                raise ReviewError("进度已在另一页面更新，请重新生成")
        if route == "/api/session":
            return {"revision": session.store(manifest, payload["state"], payload["preferences"])}
        if route == "/api/check":
            return constraints.check_draft(manifest, payload, index)
        if route == "/api/notebook":
            return {"revision": library.save_notebook(manifest["repoRoot"], payload)}
        if route == "/api/apply":
            return session.apply_and_store(manifest, payload)
        if route == "/api/commit":
            result = apply_and_commit(manifest, payload)
            if regenerate:
                try:
                    regenerated, page["bytes"] = regenerate(result)
                except (ReviewError, ValueError, OSError) as error:
                    result.update(regenerated=False, regenerationError=str(error))
                else:
                    manifest.clear()
                    manifest.update(regenerated)
                    result.update(regenerated=True, reviewId=manifest["reviewId"])
            return result
        raise ReviewError("接口不存在")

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
            elif route in ("/MiSans.ttf", "/OPPOSans.ttf", "/OPPOSerif.ttf"):
                font = Path(manifest["repoRoot"]) / "switch/assets/fonts" / route[1:]
                if not font.is_file():
                    self.send_error(404)
                    return
                data = font.read_bytes()
                self.send_response(200)
                self.send_header("Content-Type", "font/ttf")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)
            elif route == "/api/status":
                json_response(self, 200, {"reviewId": manifest["reviewId"]})
            else:
                json_response(self, 404, {"error": "页面不存在"})

        def do_POST(self):
            route = urlparse(self.path).path
            if route not in ("/api/apply", "/api/commit", "/api/notebook", "/api/session", "/api/check"):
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
                    result = dispatch(route, payload)
                json_response(self, 200, result)
            except (ReviewError, ValueError, KeyError, TypeError, UnicodeError, OSError) as error:
                json_response(self, 409, {"error": str(error)})

        def log_message(self, fmt, *args):
            sys.stderr.write(f"[review] {self.address_string()} {fmt % args}\n")

    return ReviewHandler
