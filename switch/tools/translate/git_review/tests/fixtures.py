from pathlib import Path
import subprocess
import tempfile
import unittest

from switch.tools.translate.git_review.builder import build_review
from switch.tools.translate.git_review.repository import load_jsonl_bytes, serialize_rows


def row(key, translation, **extra):
    return {"key": key, "translation": translation, **extra}


def write_rows(path, rows):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(serialize_rows(rows))


class ReviewCase(unittest.TestCase):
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
        return build_review(self.repo, paths=["switch/assets/translate/scenes"])

    def translations(self):
        return {entry["key"]: entry["translation"] for entry in load_jsonl_bytes(self.target.read_bytes())}
