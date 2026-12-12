#!/usr/bin/env python3

import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import threading
import unittest
from http.server import ThreadingHTTPServer
from urllib.request import urlopen, Request

MODULE_PATH = Path(__file__).with_name("git_review.py")
SPEC = importlib.util.spec_from_file_location("git_review", MODULE_PATH)
git_review = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(git_review)


def row(key, translation, **extra):
    return {"key": key, "translation": translation, **extra}


def write_rows(path, rows):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(git_review.serialize_rows(rows))


class GitReviewTest(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.repo = Path(self.temporary.name)
        index = self.repo / "docs/translate/scene-index.tsv"
        index.parent.mkdir(parents=True)
        index.write_text(
            "script_id\tsegment\tfirst_line\tlast_line\ttotal_lines\th_lines\tspeakers\tsample\n"
            "1\tseg01\t1\t4\t4\t2\t测试角色\t测试样例\n",
            encoding="utf-8",
        )
        subprocess.run(["git", "init", "-q"], cwd=self.repo, check=True)
        subprocess.run(["git", "config", "user.email", "review@example.com"], cwd=self.repo, check=True)
        subprocess.run(["git", "config", "user.name", "Review Test"], cwd=self.repo, check=True)
        self.relative = "switch/assets/translate/scenes/s1.jsonl"
        self.target = self.repo / self.relative
        self.base_rows = [
            row("word:s1:pc1", "原来的甲", pc=1, script_id=1),
            row("word:s1:pc2", "原来的乙", pc=2, script_id=1),
            row("word:s1:pc3", "保持不变", pc=3, script_id=1),
            row("word:s1:pc4", "被删除的句子", pc=4, script_id=1),
        ]
        write_rows(self.target, self.base_rows)
        self.jp_target = self.target.with_name("s1.jp.jsonl")
        jp_rows = [
            {"key": "word:s1:pc1", "japanese": "解錠者"},
            {"key": "word:s1:pc2", "japanese": "乙です"},
            {"key": "word:s1:pc3", "japanese": "変わらない"},
            {"key": "word:s1:pc4", "japanese": "削除された文"},
            {"key": "word:s1:pc5", "japanese": "追加された文"},
        ]
        write_rows(self.jp_target, jp_rows)
        subprocess.run(["git", "add", "."], cwd=self.repo, check=True)
        subprocess.run(["git", "commit", "-qm", "base"], cwd=self.repo, check=True)
        self.current_rows = [
            row("word:s1:pc1", "润色的甲", pc=1, script_id=1),
            row("word:s1:pc2", "润色的乙", pc=2, script_id=1),
            row("word:s1:pc3", "保持不变", pc=3, script_id=1),
            row("word:s1:pc5", "新增的句子", pc=5, script_id=1),
        ]
        write_rows(self.target, self.current_rows)

    def tearDown(self):
        self.temporary.cleanup()

    def build(self):
        return git_review.build_review(self.repo, paths=["switch/assets/translate/scenes"])

    def translations(self):
        return {entry["key"]: entry["translation"] for entry in git_review.load_jsonl_bytes(self.target.read_bytes())}

    def test_build_matches_keys_and_marks_only_translation_changes(self):
        public, manifest = self.build()
        self.assertEqual(len(public["scenes"]), 1)
        scene = public["scenes"][0]
        self.assertEqual(scene["changeCount"], 4)
        self.assertEqual([entry["key"] for entry in scene["entries"]], [r["key"] for r in self.current_rows] + ["word:s1:pc4"])
        unchanged = next(entry for entry in scene["entries"] if entry["key"] == "word:s1:pc3")
        self.assertFalse(unchanged["changed"])
        changed = next(entry for entry in scene["entries"] if entry["key"] == "word:s1:pc1")
        self.assertTrue(any(opcode[0] != "equal" for opcode in changed["diff"]))
        self.assertEqual(manifest["baseCommit"], public["baseCommit"])
        self.assertEqual(scene["hLines"], 2)
        self.assertEqual(scene["stage"], "其他剧情")
        self.assertFalse(scene["emotional"])
        self.assertEqual(scene["entries"][0]["japanese"], "解錠者")
        self.assertEqual(len(scene["blocks"]), 1)
        self.assertIn("compare", [mode["id"] for mode in public["constraints"]["modes"]])

    def test_story_and_emotional_classification(self):
        stages = {
            138: "OP／序章",
            192: "初期游戏",
            280: "中盘",
            341: "梨香崩坏",
            360: "菜月段落",
            490: "凛音教团",
            510: "梨香之死／天台",
            530: "菜月段落",
            558: "叶的真相",
            580: "终局／乐园",
            589: "后日谈",
            420: "后期游戏",
        }
        for sid, expected in stages.items():
            self.assertEqual(git_review.classify_stage(f"s{sid}"), expected)
        for sid in (184, 203, 312, 418, 489, 501, 564, 589):
            self.assertTrue(git_review.is_emotional_scene(f"s{sid}"))
        for sid in (138, 192, 400, 555):
            self.assertFalse(git_review.is_emotional_scene(f"s{sid}"))

    def test_each_generation_has_isolated_review_id(self):
        first, _ = self.build()
        second, _ = self.build()
        self.assertNotEqual(first["reviewId"], second["reviewId"])
        output = self.repo / "review.html"
        git_review.render_html(first, output)
        page = output.read_text(encoding="utf-8")
        self.assertIn(first["reviewId"], page)
        self.assertIn('role="tablist"', page)
        self.assertIn('aria-selected="true"', page)

    def test_apply_mixed_choices_and_restore_additions_and_deletions(self):
        _, manifest = self.build()
        choices = {
            "s1": {
                "word:s1:pc1": "old",
                "word:s1:pc2": "new",
                "word:s1:pc4": "old",
                "word:s1:pc5": "old",
            }
        }
        result = git_review.apply_decisions(manifest, {"reviewId": manifest["reviewId"], "choices": choices})
        self.assertEqual(result["applied"], 4)
        self.assertEqual(
            self.translations(),
            {
                "word:s1:pc1": "原来的甲",
                "word:s1:pc2": "润色的乙",
                "word:s1:pc3": "保持不变",
                "word:s1:pc4": "被删除的句子",
            },
        )
        second = git_review.apply_decisions(
            manifest,
            {"reviewId": manifest["reviewId"], "choices": {"s1": {"word:s1:pc5": "new", "word:s1:pc4": "new"}}},
        )
        self.assertEqual(second["applied"], 2)
        self.assertEqual(self.translations()["word:s1:pc5"], "新增的句子")
        self.assertNotIn("word:s1:pc4", self.translations())

    def test_unreviewed_rows_stay_at_worktree_version(self):
        _, manifest = self.build()
        git_review.apply_decisions(
            manifest,
            {"reviewId": manifest["reviewId"], "choices": {"s1": {"word:s1:pc1": "old"}}},
        )
        self.assertEqual(self.translations()["word:s1:pc2"], "润色的乙")
        self.assertEqual(self.translations()["word:s1:pc5"], "新增的句子")
        self.assertNotIn("word:s1:pc4", self.translations())

    def test_stale_snapshot_rejects_write(self):
        _, manifest = self.build()
        stale_bytes = self.target.read_bytes()
        self.target.write_text("外部的新编辑\n", encoding="utf-8")
        with self.assertRaisesRegex(git_review.ReviewError, "发生变化"):
            git_review.apply_decisions(
                manifest,
                {"reviewId": manifest["reviewId"], "choices": {"s1": {"word:s1:pc1": "old"}}},
            )
        self.assertEqual(self.target.read_text(encoding="utf-8"), "外部的新编辑\n")
        self.assertNotEqual(self.target.read_bytes(), stale_bytes)

    def test_wrong_review_and_unknown_key_are_rejected(self):
        _, manifest = self.build()
        with self.assertRaisesRegex(git_review.ReviewError, "不匹配"):
            git_review.apply_decisions(manifest, {"reviewId": "wrong", "choices": {}})
        with self.assertRaisesRegex(git_review.ReviewError, "未知条目"):
            git_review.apply_decisions(
                manifest,
                {"reviewId": manifest["reviewId"], "choices": {"s1": {"unknown": "old"}}},
            )

    def test_local_commit_preserves_unrelated_staged_changes_and_regenerates(self):
        _, manifest = self.build()
        unrelated = self.repo / "unrelated.txt"
        unrelated.write_text("保留在其他提交中\n", encoding="utf-8")
        subprocess.run(["git", "add", "unrelated.txt"], cwd=self.repo, check=True)
        git_review.apply_decisions(
            manifest,
            {"reviewId": manifest["reviewId"], "choices": {"s1": {"word:s1:pc1": "old"}}},
        )
        result = git_review.commit_local(
            manifest,
            {"reviewId": manifest["reviewId"], "message": "chore(translate): checkpoint"},
        )
        self.assertEqual(self.translations()["word:s1:pc1"], "原来的甲")
        committed_paths = subprocess.check_output(
            ["git", "diff-tree", "--no-commit-id", "--name-only", "-r", "HEAD"],
            cwd=self.repo,
            text=True,
        ).splitlines()
        self.assertEqual(committed_paths, [self.relative])
        staged_paths = subprocess.check_output(
            ["git", "diff", "--cached", "--name-only"], cwd=self.repo, text=True
        ).splitlines()
        self.assertEqual(staged_paths, ["unrelated.txt"])

        output = self.repo / "review.html"
        public, regenerated = git_review.regenerate_review(
            manifest, ["switch/assets/translate/scenes"], output, result
        )
        self.assertEqual(public["scenes"], [])
        self.assertEqual(public["lastCommit"]["hash"], result["commit"])
        self.assertEqual(regenerated["headCommit"], result["commit"])
        self.assertNotEqual(regenerated["reviewId"], manifest["reviewId"])
        page = output.read_text(encoding="utf-8")
        self.assertIn(regenerated["reviewId"], page)
        self.assertIn("本轮审核已完成", page)

    def test_local_commit_rejects_head_changed_after_generation(self):
        _, manifest = self.build()
        (self.repo / "unrelated.txt").write_text("其他提交\n", encoding="utf-8")
        subprocess.run(["git", "add", "unrelated.txt"], cwd=self.repo, check=True)
        subprocess.run(["git", "commit", "-qm", "other commit"], cwd=self.repo, check=True)
        with self.assertRaisesRegex(git_review.ReviewError, "已有其他提交"):
            git_review.commit_local(
                manifest,
                {"reviewId": manifest["reviewId"], "message": "should not commit"},
            )

    def test_constraint_index_links_documents_terms_keys_and_examples(self):
        docs = self.repo / "docs/translate"
        (docs / "style-guide.md").write_text(
            "# 规范\n\n## 主要角色\n\n- **惠辅**：短句、自嘲。\n\n## 输出契约\n\n保留遮蔽符。\n",
            encoding="utf-8",
        )
        (docs / "glossary.md").write_text(
            "# 词表\n\n## 游戏机制与播报\n\n| 日文 | 简体中文 |\n| --- | --- |\n| 解錠者 | 解锁者 |\n",
            encoding="utf-8",
        )
        (docs / "decisions.md").write_text(
            "# 决策\n\n## 术语决策\n\n- `word:s1:pc1` 必须按机制语境判断。\n",
            encoding="utf-8",
        )
        (docs / "examples.md").write_text(
            "# 正例\n\n## 惠辅\n\n### 正例\n\n- `word:s1:pc1`\n  > 真够狼狈的。\n  —— 短句、自嘲。\n",
            encoding="utf-8",
        )
        index_path = docs / "scene-index.tsv"
        index_path.write_text(index_path.read_text(encoding="utf-8").replace("测试角色", "惠辅"), encoding="utf-8")
        public, _ = self.build()
        scene = public["scenes"][0]
        entry = scene["entries"][0]
        kinds = {card["kind"] for card in entry["constraints"]}
        self.assertIn("term", kinds)
        self.assertIn("decision", kinds)
        self.assertIn("example", kinds)
        self.assertEqual(scene["voiceGuides"][0]["character"], "惠辅")
        self.assertEqual(scene["voiceGuides"][0]["examples"][0]["text"], "真够狼狈的。")
        self.assertTrue(public["constraints"]["revisions"])

    def test_qa_comparison_distinguishes_fixed_introduced_and_both(self):
        index = git_review.review_constraints.ConstraintIndex(self.repo)
        scene = {
            "id": "s1",
            "speakers": "",
            "hLines": 0,
            "entries": [
                {"key": "word:s1:pc1", "before": "「旧」", "after": "修复", "changed": True},
                {"key": "word:s1:pc2", "before": "正常", "after": "…", "changed": True},
                {"key": "word:s1:pc3", "before": "「旧」", "after": "「新」", "changed": True},
            ],
        }
        git_review.review_constraints.enrich_scene(
            scene,
            [row("word:s1:pc1", "「旧」"), row("word:s1:pc2", "正常"), row("word:s1:pc3", "「旧」")],
            [row("word:s1:pc1", "修复"), row("word:s1:pc2", "…"), row("word:s1:pc3", "「新」")],
            [],
            index,
        )
        statuses = [entry["constraints"][0]["status"] for entry in scene["entries"]]
        self.assertEqual(statuses, ["fixed", "introduced", "both"])
        self.assertEqual(scene["constraintSummary"]["fixed"], 1)
        self.assertEqual(scene["constraintSummary"]["introduced"], 1)
        self.assertEqual(scene["constraintSummary"]["both"], 1)

    def test_continuous_blocks_have_at_most_25_entries(self):
        entries = [{"key": f"word:s1:pc{index}", "changed": False} for index in range(60)]
        blocks = git_review.review_constraints._blocks(entries)
        self.assertEqual([block["endIndex"] - block["startIndex"] + 1 for block in blocks], [25, 25, 10])
        self.assertEqual(blocks[1]["startKey"], "word:s1:pc25")

    def test_pr_commit_blocks_hard_constraint(self):
        _, manifest, _ = self.prepare_pr()
        rows = git_review.load_jsonl_bytes(self.target.read_bytes())
        rows[0]["translation"] = "「未修复」"
        write_rows(self.target, rows)
        with self.assertRaisesRegex(git_review.ReviewError, "提交阻断约束"):
            git_review.commit_pr(
                manifest,
                {"reviewId": manifest["reviewId"], "message": "should not commit", "dispositions": {}},
            )

    def prepare_pr(self):
        public, manifest = self.build()
        subprocess.run(["git", "add", "."], cwd=self.repo, check=True)
        subprocess.run(["git", "commit", "-qm", "PR head"], cwd=self.repo, check=True)
        remote_temp = tempfile.TemporaryDirectory()
        self.addCleanup(remote_temp.cleanup)
        remote = Path(remote_temp.name) / "remote.git"
        subprocess.run(["git", "init", "--bare", "-q", str(remote)], cwd=self.repo, check=True)
        subprocess.run(["git", "remote", "add", "origin", str(remote)], cwd=self.repo, check=True)
        subprocess.run(["git", "push", "-q", "origin", "HEAD:pr-branch"], cwd=self.repo, check=True)
        head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=self.repo, text=True).strip()
        public["pr"] = {"number": 1, "title": "Test PR", "url": "https://example.test/pr/1"}
        manifest["pr"] = {
            "number": 1,
            "headRefName": "pr-branch",
            "headRefOid": head,
            "worktree": str(self.repo),
            "pushUrl": str(remote),
        }
        return public, manifest, remote

    def test_pr_commit_pushes_only_reviewed_paths(self):
        _, manifest, remote = self.prepare_pr()
        git_review.apply_decisions(
            manifest,
            {"reviewId": manifest["reviewId"], "choices": {"s1": {"word:s1:pc1": "old"}}},
        )
        result = git_review.commit_pr(
            manifest,
            {"reviewId": manifest["reviewId"], "message": "chore(translate): apply review"},
        )
        self.assertEqual(result["message"], "chore(translate): apply review")
        self.assertEqual(manifest["pr"]["headRefOid"], result["commit"])
        remote_head = subprocess.check_output(
            ["git", "--git-dir", str(remote), "rev-parse", "refs/heads/pr-branch"], text=True
        ).strip()
        self.assertEqual(remote_head, result["commit"])
        committed = subprocess.check_output(
            ["git", "--git-dir", str(remote), "show", f"{result['commit']}:{self.relative}"], text=True
        )
        self.assertIn("原来的甲", committed)
        self.assertIn("润色的乙", committed)
        status = subprocess.check_output(["git", "status", "--porcelain"], cwd=self.repo, text=True)
        self.assertEqual(status, "")

    def test_pr_commit_regenerates_review_with_new_head(self):
        _, manifest, _ = self.prepare_pr()
        manifest["base"] = manifest["baseCommit"]
        git_review.apply_decisions(
            manifest,
            {"reviewId": manifest["reviewId"], "choices": {"s1": {"word:s1:pc1": "old"}}},
        )
        result = git_review.commit_pr(
            manifest,
            {"reviewId": manifest["reviewId"], "message": "chore(translate): apply review"},
        )
        output = self.repo / "review.html"
        public, regenerated = git_review.regenerate_review(
            manifest, ["switch/assets/translate/scenes"], output, result
        )
        self.assertEqual(len(public["scenes"]), 1)
        self.assertEqual(public["pr"]["headRefOid"], result["commit"])
        self.assertEqual(regenerated["pr"]["headRefOid"], result["commit"])
        self.assertEqual(regenerated["base"], manifest["base"])
        self.assertNotEqual(regenerated["reviewId"], manifest["reviewId"])

    def test_pr_commit_rejects_out_of_scope_changes(self):
        _, manifest, remote = self.prepare_pr()
        git_review.apply_decisions(
            manifest,
            {"reviewId": manifest["reviewId"], "choices": {"s1": {"word:s1:pc1": "old"}}},
        )
        (self.repo / "unrelated.txt").write_text("不要提交", encoding="utf-8")
        with self.assertRaisesRegex(git_review.ReviewError, "审校范围外"):
            git_review.commit_pr(
                manifest,
                {"reviewId": manifest["reviewId"], "message": "should not commit"},
            )
        remote_refs = subprocess.check_output(["git", "--git-dir", str(remote), "for-each-ref"], text=True)
        self.assertIn("refs/heads/pr-branch", remote_refs)
        self.assertEqual(len(remote_refs.splitlines()), 1)

    def test_commit_requires_pr_mode(self):
        _, manifest = self.build()
        with self.assertRaisesRegex(git_review.ReviewError, "不是 PR 模式"):
            git_review.commit_pr(manifest, {"reviewId": manifest["reviewId"], "message": "test"})

    def test_http_server_applies_real_request(self):
        public, manifest = self.build()
        output = self.repo / "index.html"
        git_review.render_html(public, output)
        server = ThreadingHTTPServer(("127.0.0.1", 0), git_review.make_handler(manifest, output.read_bytes()))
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

    def test_http_commit_applies_regenerates_and_serves_new_review(self):
        public, manifest = self.build()
        output = self.repo / "index.html"
        git_review.render_html(public, output)
        regenerate = git_review.make_regenerator(
            manifest, ["switch/assets/translate/scenes"], output
        )
        server = ThreadingHTTPServer(
            ("127.0.0.1", 0),
            git_review.make_handler(manifest, output.read_bytes(), regenerate),
        )
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            base_url = f"http://127.0.0.1:{server.server_address[1]}"
            payload = json.dumps(
                {
                    "reviewId": public["reviewId"],
                    "message": "chore(translate): checkpoint from page",
                    "choices": {"s1": {"word:s1:pc1": "old"}},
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
            self.assertEqual(self.translations()["word:s1:pc1"], "原来的甲")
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
            self.assertIn("本轮审核已完成", page)
        finally:
            server.shutdown()
            server.server_close()
            thread.join()


if __name__ == "__main__":
    unittest.main()
