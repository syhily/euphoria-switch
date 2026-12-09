# 翻译文档索引

## 规范

| 文件 | 角色 | 是否规范 |
| --- | --- | --- |
| `style-guide.md` | 输出契约、标点、GBK、角色语气、拟声、成人场景规则 | 是，唯一风格契约源 |
| `glossary.md` | 术语、称呼、机制名词、UI 用语 | 是，唯一术语源 |
| `decisions.md` | 反复出现的歧义与判定理由 | 是，决策记录 |
| `translation-style.md` | 三审流程、QA 严重度、批次工作流 | 流程说明 |
| `rubric.md` | 五维质量评分与轮次退出标准 | 流程说明 |

## 参考与记录

| 文件 | 角色 |
| --- | --- |
| `examples.md` | 角色正例/反例库，冷读与声线校准用 |
| `scenes.md` | 剧情阶段、关键场景、H 场景地图 |
| `scene-index.tsv` | 453 个 script_id 的完整索引（行号、H 行数、主要说话人） |
| `h-scene-review.md` | H 场景按角色与阶段的审校记录 |
| `qa-review-log.md` | QA 各类别的清账结果与剩余候选定性 |
| `read-aloud-review.md` | 朗读校（第三轮）逐批记录：换气、语序、赘词与文学性 |
| `review-rounds.md` | 分轮审校记录：每批范围、分数、问题与修复 |

## 新审校者顺序

1. `style-guide.md`：先知道什么不能做。
2. `glossary.md`：固定术语和称呼。
3. `decisions.md`：看反复争论过的词怎么定。
4. `examples.md`：校准角色声线。
5. `scenes.md`：知道这场戏是谁、什么阶段。
6. `rubric.md`：知道这一轮怎么打分、什么时候算过。

## 冲突时看哪里

1. 术语、称呼、机制名词：`glossary.md`
2. 标点、输出格式、角色语气、H 场景规则：`style-guide.md`
3. 某个词到底怎么定：`decisions.md`
4. 这个角色应该是什么感觉：`examples.md`
5. 这场戏是谁、什么阶段：`scenes.md` + `scene-index.tsv`
6. 这一轮该打几分、什么时候算过：`rubric.md`

## 工具

```bash
python3 tools/qa.py                 # 生成 QA 报告
python3 tools/scene_index.py        # 重新生成 scene-index.tsv
python3 tools/keyalign.py           # 跨 key 错位候选（输出 target/review/keyalign/report.txt）
python3 tools/keyalign.py --selftest 500   # 用合成错误校准检出率
python3 tools/coldread.py 1 700     # 导出纯中文文本供冷读（第二遍）
python3 tools/readbatch.py 1 700 --out target/review/read-aloud/batch.txt  # 导出朗读批（第三遍）
```

## QA 报告

由 `tools/qa.py` 生成，输出在 `target/review/qa/`：

- `summary.md`：总表、重复句 Top、高危样例
- `format.tsv` / `contract.tsv` / `term.tsv`
- `negation.tsv` / `direction.tsv` / `number.tsv`
- `translationese.tsv` / `length.tsv` / `voice.tsv`
- `hscene.tsv` / `h_scenes.tsv` / `duplicate.tsv`
