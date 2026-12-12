from switch.tools.translate.git_review.decisions import apply_decisions
from switch.tools.translate.git_review.repository import ReviewError, load_jsonl_bytes
from switch.tools.translate.git_review.tests.fixtures import ReviewCase, write_rows


class DecisionsTest(ReviewCase):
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
        result = apply_decisions(manifest, {"reviewId": manifest["reviewId"], "choices": choices})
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
        second = apply_decisions(
            manifest,
            {"reviewId": manifest["reviewId"], "choices": {"s1": {"word:s1:pc5": "new", "word:s1:pc4": "new"}}},
        )
        self.assertEqual(second["applied"], 2)
        self.assertEqual(self.translations()["word:s1:pc5"], "新增的句子")
        self.assertNotIn("word:s1:pc4", self.translations())

    def test_apply_custom_choices_from_either_version(self):
        for current in self.current_rows:
            current["revision"] = "new"
        write_rows(self.target, self.current_rows)
        _, manifest = self.build()
        choices = {
            "s1": {
                "word:s1:pc1": {"kind": "custom", "base": "old", "text": "基于原版的自定义甲"},
                "word:s1:pc2": {"kind": "custom", "base": "new", "text": "基于润色版的自定义乙"},
                "word:s1:pc4": {"kind": "custom", "base": "old", "text": "恢复并修改原句"},
                "word:s1:pc5": {"kind": "custom", "base": "new", "text": "修改新增句"},
            }
        }
        result = apply_decisions(
            manifest,
            {"reviewId": manifest["reviewId"], "choices": choices},
        )
        self.assertEqual(result["applied"], 4)
        rows = {entry["key"]: entry for entry in load_jsonl_bytes(self.target.read_bytes())}
        self.assertEqual(rows["word:s1:pc1"]["translation"], "基于原版的自定义甲")
        self.assertEqual(rows["word:s1:pc2"]["translation"], "基于润色版的自定义乙")
        self.assertEqual(rows["word:s1:pc4"]["translation"], "恢复并修改原句")
        self.assertEqual(rows["word:s1:pc5"]["translation"], "修改新增句")
        self.assertNotIn("revision", rows["word:s1:pc1"])
        self.assertEqual(rows["word:s1:pc2"]["revision"], "new")
        self.assertNotIn("revision", rows["word:s1:pc4"])
        self.assertEqual(rows["word:s1:pc5"]["revision"], "new")

    def test_invalid_custom_choices_are_rejected(self):
        _, manifest = self.build()
        invalid_choices = [
            {"kind": "custom", "base": "other", "text": "无效起点"},
            {"kind": "custom", "base": "old", "text": 1},
            {"kind": "edit", "base": "old", "text": "无效类型"},
        ]
        for choice in invalid_choices:
            with self.subTest(choice=choice):
                with self.assertRaisesRegex(ReviewError, "自定义文本"):
                    apply_decisions(
                        manifest,
                        {
                            "reviewId": manifest["reviewId"],
                            "choices": {"s1": {"word:s1:pc1": choice}},
                        },
                    )

    def test_unreviewed_rows_stay_at_worktree_version(self):
        _, manifest = self.build()
        apply_decisions(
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
        with self.assertRaisesRegex(ReviewError, "发生变化"):
            apply_decisions(
                manifest,
                {"reviewId": manifest["reviewId"], "choices": {"s1": {"word:s1:pc1": "old"}}},
            )
        self.assertEqual(self.target.read_text(encoding="utf-8"), "外部的新编辑\n")
        self.assertNotEqual(self.target.read_bytes(), stale_bytes)

    def test_wrong_review_and_unknown_key_are_rejected(self):
        _, manifest = self.build()
        with self.assertRaisesRegex(ReviewError, "不匹配"):
            apply_decisions(manifest, {"reviewId": "wrong", "choices": {}})
        with self.assertRaisesRegex(ReviewError, "未知条目"):
            apply_decisions(
                manifest,
                {"reviewId": manifest["reviewId"], "choices": {"s1": {"unknown": "old"}}},
            )

    def test_reapply_full_selection_and_undo_to_original_bytes(self):
        original = self.target.read_bytes().replace(b"\n", b"\r\n")
        self.target.write_bytes(original)
        _, manifest = self.build()
        def apply(choices):
            apply_decisions(manifest, {"reviewId": manifest["reviewId"], "choices": choices})
        apply({"s1": {"word:s1:pc1": "old"}})
        apply({"s1": {"word:s1:pc2": "old"}})
        self.assertEqual(self.translations()["word:s1:pc1"], "润色的甲")
        apply({})
        self.assertEqual(self.target.read_bytes(), original)
