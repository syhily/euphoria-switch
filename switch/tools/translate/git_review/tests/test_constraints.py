from switch.tools.translate.git_review import constraints
from switch.tools.translate.git_review.tests.fixtures import ReviewCase, row


class ConstraintsTest(ReviewCase):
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

    def test_term_pairs_overlap_and_line_citations(self):
        docs = self.repo / "docs/translate"
        (docs / "glossary.md").write_text(
            "## 游戏机制与播报\n| 解錠 | 解锁 |\n| 解錠者／個室 | 解锁者／单间。请区分 |\n",
            encoding="utf-8",
        )
        (docs / "decisions.md").write_text(
            "## 总则\n### 机制\n- s2:pc1 无关\n- s1:pc1–2 对照\n", encoding="utf-8"
        )
        public, _ = self.build()
        entries = public["scenes"][0]["entries"]
        terms = [c for c in entries[0]["constraints"] if c["kind"] == "term"]
        self.assertEqual([(c["source"], c["expected"]) for c in terms], [("解錠者", "解锁者")])
        documents = public["constraints"]["documents"]
        self.assertEqual(documents[terms[0]["doc"]]["line"], 3)
        for entry in entries[:2]:
            refs = [documents[c["doc"]] for c in entry["constraints"] if c["kind"] == "decision"]
            self.assertEqual([(d["line"], d["excerpt"]) for d in refs], [(4, "- s1:pc1–2 对照")])

    def test_qa_comparison_distinguishes_fixed_introduced_and_both(self):
        index = constraints.ConstraintIndex(self.repo)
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
        constraints.enrich_scene(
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
        blocks = constraints._blocks(entries)
        self.assertEqual([block["endIndex"] - block["startIndex"] + 1 for block in blocks], [25, 25, 10])
        self.assertEqual(blocks[1]["startKey"], "word:s1:pc25")
