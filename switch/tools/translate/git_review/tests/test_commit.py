from pathlib import Path
import subprocess
import tempfile

from switch.tools.translate.git_review import constraints
from switch.tools.translate.git_review.commit import check_commit_constraints, commit_local, commit_pr
from switch.tools.translate.git_review.decisions import apply_decisions
from switch.tools.translate.git_review.repository import ReviewError, load_jsonl_bytes, read_base_file
from switch.tools.translate.git_review.server import regenerate_review
from switch.tools.translate.git_review.tests.fixtures import ReviewCase, row, write_rows


class CommitTest(ReviewCase):
    def test_local_commit_includes_only_explicit_choices(self):
        second_relative = "switch/assets/translate/scenes/s2.jsonl"
        second_target = self.repo / second_relative
        write_rows(second_target, [row("word:s2:pc1", "另一页原文")])
        subprocess.run(["git", "add", second_relative], cwd=self.repo, check=True)
        subprocess.run(["git", "commit", "-qm", "second scene base"], cwd=self.repo, check=True)
        write_rows(second_target, [row("word:s2:pc1", "另一页未审译文")])

        _, manifest = self.build()
        choices = {
            "s1": {
                "word:s1:pc1": {"kind": "custom", "base": "new", "text": "只提交这条自定义译文"}
            }
        }
        apply_decisions(
            manifest,
            {"reviewId": manifest["reviewId"], "choices": choices},
        )
        commit_local(
            manifest,
            {
                "reviewId": manifest["reviewId"],
                "message": "chore(translate): selected entries only",
                "choices": choices,
            },
        )

        committed_bytes = subprocess.check_output(
            ["git", "show", f"HEAD:{self.relative}"], cwd=self.repo
        )
        committed = {
            entry["key"]: entry["translation"]
            for entry in load_jsonl_bytes(committed_bytes)
        }
        self.assertEqual(
            committed,
            {
                "word:s1:pc1": "只提交这条自定义译文",
                "word:s1:pc2": "原来的乙",
                "word:s1:pc3": "保持不变",
                "word:s1:pc4": "被删除的句子",
            },
        )
        self.assertEqual(self.translations()["word:s1:pc2"], "润色的乙")
        self.assertNotIn("word:s1:pc4", self.translations())
        self.assertIn("word:s1:pc5", self.translations())
        second_committed = subprocess.check_output(
            ["git", "show", f"HEAD:{second_relative}"], cwd=self.repo, text=True
        )
        self.assertIn("另一页原文", second_committed)
        self.assertNotIn("另一页未审译文", second_committed)
        self.assertIn("另一页未审译文", second_target.read_text(encoding="utf-8"))

    def test_local_commit_preserves_unrelated_staged_changes_and_regenerates(self):
        _, manifest = self.build()
        unrelated = self.repo / "unrelated.txt"
        unrelated.write_text("保留在其他提交中\n", encoding="utf-8")
        subprocess.run(["git", "add", "unrelated.txt", self.relative], cwd=self.repo, check=True)
        choices = {"s1": {"word:s1:pc1": "new"}}
        apply_decisions(
            manifest,
            {"reviewId": manifest["reviewId"], "choices": choices},
        )
        result = commit_local(
            manifest,
            {
                "reviewId": manifest["reviewId"],
                "message": "chore(translate): checkpoint",
                "choices": choices,
            },
        )
        self.assertEqual(self.translations()["word:s1:pc1"], "润色的甲")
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
        public, regenerated = regenerate_review(
            manifest, ["switch/assets/translate/scenes"], output, result
        )
        self.assertEqual(len(public["scenes"]), 1)
        remaining = [
            entry["key"]
            for entry in public["scenes"][0]["entries"]
            if entry["changed"]
        ]
        self.assertEqual(remaining, ["word:s1:pc2", "word:s1:pc5", "word:s1:pc4"])
        self.assertEqual(public["lastCommit"]["hash"], result["commit"])
        self.assertEqual(regenerated["headCommit"], result["commit"])
        self.assertNotEqual(regenerated["reviewId"], manifest["reviewId"])
        page = output.read_text(encoding="utf-8")
        self.assertIn(regenerated["reviewId"], page)

    def test_local_commit_rejects_head_changed_after_generation(self):
        _, manifest = self.build()
        (self.repo / "unrelated.txt").write_text("其他提交\n", encoding="utf-8")
        subprocess.run(["git", "add", "unrelated.txt"], cwd=self.repo, check=True)
        subprocess.run(["git", "commit", "-qm", "other commit"], cwd=self.repo, check=True)
        with self.assertRaisesRegex(ReviewError, "已有其他提交"):
            commit_local(
                manifest,
                {"reviewId": manifest["reviewId"], "message": "should not commit"},
            )

    def test_custom_qa_and_selected_only_commit(self):
        self.current_rows[0]["translation"] = "「未选错误」"
        write_rows(self.target, self.current_rows)
        _, manifest = self.build()
        payload = {"scene": "s1", "key": "word:s1:pc3", "text": "「测试」"}
        index = constraints.ConstraintIndex(self.repo)
        cards = constraints.check_draft(manifest, payload, index)["cards"]
        self.assertEqual(cards[0]["rule"], "jp_quote")
        edit = {"kind": "custom", "base": "new", "text": payload["text"]}
        request = {"reviewId": manifest["reviewId"], "choices": {"s1": {payload["key"]: edit}}, "message": "review"}
        with self.assertRaisesRegex(ReviewError, "提交阻断约束"):
            check_commit_constraints(manifest, request)
        edit["text"] = "补改已校验"
        apply_decisions(manifest, request)
        commit_local(manifest, request)
        committed = read_base_file(self.repo, "HEAD", self.relative).decode()
        self.assertIn(edit["text"], committed)
        self.assertNotIn("未选错误", committed)
        self.assertIn("未选错误", self.target.read_text())

    def test_pr_commit_blocks_hard_constraint(self):
        _, manifest, _ = self.prepare_pr()
        rows = load_jsonl_bytes(self.target.read_bytes())
        rows[0]["translation"] = "「未修复」"
        write_rows(self.target, rows)
        with self.assertRaisesRegex(ReviewError, "提交阻断约束"):
            commit_pr(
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
        apply_decisions(
            manifest,
            {"reviewId": manifest["reviewId"], "choices": {"s1": {"word:s1:pc1": "old"}}},
        )
        result = commit_pr(
            manifest,
            {
                "reviewId": manifest["reviewId"],
                "message": "chore(translate): apply review",
                "choices": {"s1": {"word:s1:pc1": "old"}},
            },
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
        parent = subprocess.check_output(
            ["git", "--git-dir", str(remote), "show", f"{result['commit']}^:{self.relative}"],
            text=True,
        )
        parent_rows = load_jsonl_bytes(parent.encode("utf-8"))
        committed_rows = load_jsonl_bytes(committed.encode("utf-8"))
        changed_keys = [
            key
            for key in {row["key"] for row in parent_rows + committed_rows}
            if next((row for row in parent_rows if row["key"] == key), None)
            != next((row for row in committed_rows if row["key"] == key), None)
        ]
        self.assertEqual(changed_keys, ["word:s1:pc1"])
        self.assertIn("原来的甲", committed)
        self.assertIn("润色的乙", committed)
        status = subprocess.check_output(["git", "status", "--porcelain"], cwd=self.repo, text=True)
        self.assertEqual(status, "")

    def test_pr_commit_regenerates_review_with_new_head(self):
        _, manifest, _ = self.prepare_pr()
        manifest["base"] = manifest["baseCommit"]
        apply_decisions(
            manifest,
            {"reviewId": manifest["reviewId"], "choices": {"s1": {"word:s1:pc1": "old"}}},
        )
        result = commit_pr(
            manifest,
            {
                "reviewId": manifest["reviewId"],
                "message": "chore(translate): apply review",
                "choices": {"s1": {"word:s1:pc1": "old"}},
            },
        )
        output = self.repo / "review.html"
        public, regenerated = regenerate_review(
            manifest, ["switch/assets/translate/scenes"], output, result
        )
        self.assertEqual(len(public["scenes"]), 1)
        self.assertEqual(public["pr"]["headRefOid"], result["commit"])
        self.assertEqual(regenerated["pr"]["headRefOid"], result["commit"])
        self.assertEqual(regenerated["base"], manifest["base"])
        self.assertNotEqual(regenerated["reviewId"], manifest["reviewId"])

    def test_pr_commit_rejects_out_of_scope_changes(self):
        _, manifest, remote = self.prepare_pr()
        apply_decisions(
            manifest,
            {"reviewId": manifest["reviewId"], "choices": {"s1": {"word:s1:pc1": "old"}}},
        )
        (self.repo / "unrelated.txt").write_text("不要提交", encoding="utf-8")
        with self.assertRaisesRegex(ReviewError, "审校范围外"):
            commit_pr(
                manifest,
                {"reviewId": manifest["reviewId"], "message": "should not commit"},
            )
        remote_refs = subprocess.check_output(["git", "--git-dir", str(remote), "for-each-ref"], text=True)
        self.assertIn("refs/heads/pr-branch", remote_refs)
        self.assertEqual(len(remote_refs.splitlines()), 1)

    def test_commit_requires_pr_mode(self):
        _, manifest = self.build()
        with self.assertRaisesRegex(ReviewError, "不是 PR 模式"):
            commit_pr(manifest, {"reviewId": manifest["reviewId"], "message": "test"})
