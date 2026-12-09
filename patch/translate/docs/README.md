# 翻译文档索引

| 文件 | 角色 | 是否规范 |
| --- | --- | --- |
| `style-guide.md` | 输出契约、标点、GBK、角色语气、拟声、成人场景规则 | 是，唯一风格契约源 |
| `glossary.md` | 术语、称呼、机制名词、UI 用语 | 是，唯一术语源 |
| `translation-style.md` | 三审流程、QA 严重度、批次工作流 | 流程说明 |
| `h-scene-review.md` | H 场景按角色与阶段的审校记录 | 记录，不是规范 |
| `qa-review-log.md` | QA 各类别的清账结果与剩余候选定性 | 记录，不是规范 |

出现冲突时：术语看 `glossary.md`，其余看 `style-guide.md`，流程看 `translation-style.md`。

QA 报告由 `tools/qa.py` 生成，输出在 `target/review/qa/`：

- `summary.md`：总表、重复句 Top、高危样例
- `format.tsv` / `contract.tsv` / `term.tsv`
- `negation.tsv` / `direction.tsv` / `number.tsv`
- `translationese.tsv` / `length.tsv` / `voice.tsv`
- `hscene.tsv` / `h_scenes.tsv` / `duplicate.tsv`
