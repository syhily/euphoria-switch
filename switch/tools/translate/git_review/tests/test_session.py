from switch.tools.translate.git_review import library, session
from switch.tools.translate.git_review.decisions import apply_decisions
from switch.tools.translate.git_review.tests.fixtures import ReviewCase, write_rows


class SessionTest(ReviewCase):
    def test_notebook_survives_regeneration_and_rejects_stale_writes(self):
        public, _ = self.build()
        notes = {"word:s1:pc1": {"kind": "疑问", "body": "请核对称谓"}}
        changes = dict(public["notebook"], notes=notes, approved={"word:s1:pc1": {"jp": "解錠者", "cn": "解锁者"}})
        revision = library.save_notebook(self.repo, changes)
        with self.assertRaisesRegex(ValueError, "已更新"):
            library.save_notebook(self.repo, changes)
        regenerated, _ = self.build()
        self.assertEqual(regenerated["notebook"], dict(changes, revision=revision))

    def test_session_restores_extra_edit_and_undo_after_restart(self):
        _, manifest = self.build()
        original = self.target.read_bytes()
        edit = {"kind": "custom", "base": "new", "text": "通读时补改"}
        choices = {"s1": {"word:s1:pc3": edit}}
        apply_decisions(manifest, {"reviewId": manifest["reviewId"], "choices": choices})
        state = {"choices": choices, "applied": choices, "past": [{"disk": True}], "cursor": "word:s1:pc3"}
        session.store(manifest, state, {"size": 20})
        public, restored = self.build()
        self.assertEqual(public["resume"]["past"], state["past"])
        self.assertEqual(public["preferences"]["size"], 20)
        self.assertEqual(restored["appliedChoices"], choices)
        apply_decisions(restored, {"reviewId": restored["reviewId"], "choices": {}})
        self.assertEqual(self.target.read_bytes(), original)

    def test_restore_skips_only_stale_drafts(self):
        _, manifest = self.build()
        choices = {"s1": {"word:s1:pc1": "new", "word:s1:pc2": "old"}}
        drafts = {"word:s1:pc1:new": "手改", "word:s1:pc2:old": "保留"}
        session.store(manifest, {"choices": choices, "drafts": drafts}, {})
        self.current_rows[0]["translation"] = "外部变动"
        write_rows(self.target, self.current_rows)
        public, _ = self.build()
        self.assertEqual(public["resume"]["choices"], {"s1": {"word:s1:pc2": "old"}})
        self.assertEqual(public["resume"]["drafts"], {"word:s1:pc2:old": "保留"})
        self.assertEqual(public["stale"], ["word:s1:pc1"])
