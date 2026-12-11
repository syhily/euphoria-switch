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

## 文本翻译结构

```
switch/assets/translate/
├── characters/            角色名称翻译
│   ├── characters.jsonl        机翻(游戏使用)
│   ├── characters.jp.jsonl     日文原文(参考)
│   └── characters.human.jsonl  真人翻译(参考)
├── choices/               游戏选项翻译(文件命名同上)
├── literals/              游戏片段文本翻译(文件命名同上)
├── scenes/                游戏剧情翻译, 按场景拆分
│   ├── s<sid>.jsonl            机翻(游戏使用, 保留全部字段)
│   ├── s<sid>.jp.jsonl         日文原文(参考)
│   └── s<sid>.human.jsonl      真人翻译(参考)
├── metadata.json          文本翻译元信息, 避免翻译内容后期修改漏行多行
└── docs/                  风格契约、术语、决策与场景索引
```

工具脚本在仓库的 `switch/tools/translate/` 目录。

- `scenes/` 由 `switch/tools/translate/split_scenes.py` 从合并的 `text*.jsonl` 拆分生成；
  每个 `script_id` 一组三个文件，行序与合并文件一致，key 三版本一一对应。
- 审校决策(`target/review/merge/decisions/s*.jsonl`)由 `switch/tools/translate/merge_apply.py`
  直接应用到 `scenes/s<sid>.jsonl`。
- 打包(`yu-translate` 的 pack-translation)只读各目录的无后缀 `*.jsonl` 与
  `metadata.json`，组装成运行时 `translate.json`；`.jp` / `.human` 参考文件
  一律忽略。
- QA:`switch/tools/translate/qa.py` 检查全部 jsonl,输出到 `target/review/qa/`。
- 直译风险候选:`switch/tools/translate/special_scan.py` 扫描日文特殊表达(惯用语/反讽/拟态词/
  委婉隐语/授受句式/片假名特殊义/女性语气)与真人译文大幅分歧的行,输出到
  `target/review/special/`。候选是线索不是判决,按 hot → marker → diverge
  顺序人工复核。
