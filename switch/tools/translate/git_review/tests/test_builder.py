from switch.tools.translate.git_review.builder import build_review, classify_stage, is_emotional_scene
from switch.tools.translate.git_review.render import render_html
from switch.tools.translate.git_review.tests.fixtures import ReviewCase, row, write_rows


class BuilderTest(ReviewCase):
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

    def test_corpus_keeps_git_and_human_examples_separate_across_scenes(self):
        extra = self.target.with_name("s2.jsonl")
        write_rows(extra, [row("word:s2:pc1", "另一种译法")])
        write_rows(extra.with_name("s2.jp.jsonl"), [{"key": "word:s2:pc1", "japanese": "解錠者"}])
        write_rows(extra.with_name("s2.human.jsonl"), [{"key": "word:s2:pc1", "human": "人工参考"}])
        public, _ = build_review(self.repo, paths=[self.relative])
        matches = {key: (cn, refs) for key, jp, cn, refs in public["corpus"] if jp == "解錠者"}
        self.assertEqual(matches["word:s2:pc1"], ("另一种译法", [["旧人工稿", "人工参考"]]))
        self.assertEqual(matches["word:s1:pc1"][0], "润色的甲")
        self.assertEqual(matches["word:s1:pc1"][1], [[f"Git {public['baseCommit'][:9]}", "原来的甲"]])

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
            self.assertEqual(classify_stage(f"s{sid}"), expected)
        for sid in (184, 203, 312, 418, 489, 501, 564, 589):
            self.assertTrue(is_emotional_scene(f"s{sid}"))
        for sid in (138, 192, 400, 555):
            self.assertFalse(is_emotional_scene(f"s{sid}"))

    def test_each_generation_has_isolated_review_id(self):
        first, _ = self.build()
        second, _ = self.build()
        self.assertNotEqual(first["reviewId"], second["reviewId"])
        output = self.repo / "review.html"
        render_html(first, output)
        page = output.read_text(encoding="utf-8")
        self.assertIn(first["reviewId"], page)
        self.assertIn('role="tablist"', page)
        self.assertIn('aria-selected="true"', page)
