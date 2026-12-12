# 文本翻译结构

风格契约、术语、决策、流程与场景索引文档位于 `docs/translate/`（见 `docs/translate/README.md`）。

```text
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
