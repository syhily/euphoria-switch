# 文本翻译结构

风格契约、术语、决策、流程与场景索引文档位于 `docs/translate/`（见 `docs/translate/README.md`）。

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
└── metadata.json          文本翻译元信息, 避免翻译内容后期修改漏行多行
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
