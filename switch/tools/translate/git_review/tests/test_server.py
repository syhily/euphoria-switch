import json
import subprocess
import threading
from http.server import ThreadingHTTPServer
from urllib.error import HTTPError
from urllib.request import urlopen, Request

from switch.tools.translate.git_review.decisions import apply_decisions
from switch.tools.translate.git_review.render import render_html
from switch.tools.translate.git_review.repository import load_jsonl_bytes
from switch.tools.translate.git_review.server import make_handler, make_regenerator
from switch.tools.translate.git_review.tests.fixtures import ReviewCase


class ServerTest(ReviewCase):
    def test_http_server_applies_real_request(self):
        public, manifest = self.build()
        output = self.repo / "index.html"
        render_html(public, output)
        server = ThreadingHTTPServer(("127.0.0.1", 0), make_handler(manifest, output.read_bytes()))
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            base_url = f"http://127.0.0.1:{server.server_address[1]}"
            with urlopen(base_url + "/api/status") as response:
                status = json.load(response)
            self.assertEqual(status["reviewId"], public["reviewId"])
            payload = json.dumps(
                {"reviewId": public["reviewId"], "choices": {"s1": {"word:s1:pc1": "old"}}}
            ).encode("utf-8")
            request = Request(
                base_url + "/api/apply",
                data=payload,
                headers={"Content-Type": "application/json", "Origin": base_url},
                method="POST",
            )
            with urlopen(request) as response:
                result = json.load(response)
            self.assertEqual(result, {"applied": 1, "scenes": 1})
            self.assertEqual(self.translations()["word:s1:pc1"], "原来的甲")
        finally:
            server.shutdown()
            server.server_close()
            thread.join()

    def test_http_blocked_commit_restores_previous_write_and_undo(self):
        public, manifest = self.build()
        original = self.target.read_bytes()
        previous = {"s1": {"word:s1:pc1": "old"}}
        apply_decisions(manifest, {"reviewId": public["reviewId"], "choices": previous})
        applied = self.target.read_bytes()
        with ThreadingHTTPServer(("127.0.0.1", 0), make_handler(manifest, b"")) as server:
            thread = threading.Thread(target=server.handle_request, daemon=True)
            thread.start()
            payload = json.dumps({
                "reviewId": public["reviewId"], "message": "review", "previous": previous,
                "choices": {"s1": {"word:s1:pc2": {"kind": "custom", "base": "new", "text": "「错误」"}}},
            }).encode()
            with self.assertRaises(HTTPError) as error:
                urlopen(f"http://127.0.0.1:{server.server_port}/api/commit", data=payload)
            with error.exception as response:
                self.assertIn("提交阻断约束", json.load(response)["error"])
            thread.join()
        self.assertEqual(self.target.read_bytes(), applied)
        self.assertEqual(manifest["appliedChoices"], previous)
        apply_decisions(manifest, {"reviewId": public["reviewId"], "choices": {}})
        self.assertEqual(self.target.read_bytes(), original)

    def test_http_commit_applies_regenerates_and_serves_new_review(self):
        public, manifest = self.build()
        output = self.repo / "index.html"
        render_html(public, output)
        regenerate = make_regenerator(
            manifest, ["switch/assets/translate/scenes"], output
        )
        server = ThreadingHTTPServer(
            ("127.0.0.1", 0),
            make_handler(manifest, output.read_bytes(), regenerate),
        )
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            base_url = f"http://127.0.0.1:{server.server_address[1]}"
            payload = json.dumps(
                {
                    "reviewId": public["reviewId"],
                    "message": "chore(translate): checkpoint from page",
                    "choices": {
                        "s1": {
                            "word:s1:pc1": {
                                "kind": "custom",
                                "base": "old",
                                "text": "网页提交的自定义甲",
                            }
                        }
                    },
                    "dispositions": {},
                }
            ).encode("utf-8")
            request = Request(
                base_url + "/api/commit",
                data=payload,
                headers={"Content-Type": "application/json", "Origin": base_url},
                method="POST",
            )
            with urlopen(request) as response:
                result = json.load(response)
            self.assertTrue(result["regenerated"])
            self.assertNotEqual(result["reviewId"], public["reviewId"])
            self.assertEqual(self.translations()["word:s1:pc1"], "网页提交的自定义甲")
            self.assertEqual(self.translations()["word:s1:pc2"], "润色的乙")
            committed_bytes = subprocess.check_output(
                ["git", "show", f"HEAD:{self.relative}"], cwd=self.repo
            )
            committed = {
                entry["key"]: entry["translation"]
                for entry in load_jsonl_bytes(committed_bytes)
            }
            self.assertEqual(committed["word:s1:pc1"], "网页提交的自定义甲")
            self.assertEqual(committed["word:s1:pc2"], "原来的乙")
            self.assertIn("word:s1:pc4", committed)
            self.assertNotIn("word:s1:pc5", committed)
            head = subprocess.check_output(
                ["git", "rev-parse", "HEAD"], cwd=self.repo, text=True
            ).strip()
            self.assertEqual(head, result["commit"])
            with urlopen(base_url + "/api/status") as response:
                status = json.load(response)
            self.assertEqual(status["reviewId"], result["reviewId"])
            with urlopen(base_url + "/") as response:
                page = response.read().decode("utf-8")
            self.assertIn(result["reviewId"], page)
            self.assertIn(result["commit"], page)
            marker = '<script id="review-data" type="application/json">'
            next_public = json.loads(page.split(marker, 1)[1].split("</script>", 1)[0])
            self.assertEqual(next_public["scenes"][0]["changeCount"], 3)
            self.assertEqual(next_public["lastCommit"]["hash"], result["commit"])
        finally:
            server.shutdown()
            server.server_close()
            thread.join()
