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
- Git 译文审校：运行 `python3 switch/tools/translate/git_review.py`，默认比较场景 JSONL
  的工作区版本与 `HEAD`，生成左右对照网页、启动本机服务并打开浏览器。每条变更可选择
  原版或润色版，选择按本次审校 ID 存入 localStorage；刷新后保留，重新生成则使用全新记录。
  标签显示各场景审校进度和 H 行数，可按全部、H、非 H、关键情感及剧情阶段组合筛选；
  分类依据为 `scene-index.tsv` 的 `h_lines` 与 `scenes.md` 的剧情阶段、关键情感场景清单。
  支持整场景批量选择、仅看差异及当前分类内的下一条待审。点击“应用选择”
  会把已审选择按 key 回写到原 JSONL，未审条目保留工作区版本；文件在生成后如有新编辑，
  回写会整体停止。点击“提交审核并更新页面”可直接应用当前选择、创建本地 commit，
  再以新审核 ID 重建并刷新页面；只提交本次审校涉及的译文文件，其他工作区或已暂存改动
  不会包含在 commit 中。本轮变更全部提交后，页面显示完成状态。`--base <rev>` 指定旧版本，
  位置参数可限定路径，`--generate-only` 只生成静态页（可选择但不能回写或提交），
  `--no-browser` 禁止自动打开浏览器。
- PR 审校：运行 `python3 switch/tools/translate/git_review.py --pr <编号或URL>`，通过 `gh`
  读取 PR，在 `target/review/git-review-worktrees/` 创建隔离 worktree，并比较 PR 基准与头部
  提交，不混入当前工作区改动。同仓库和 fork PR 均可生成。点击“提交并推送 PR”并输入
  提交说明后，会应用当前选择、只暂存本次审校的译文文件、创建 commit、普通推送到 PR
  来源分支，再以新 HEAD 重建并刷新审核页面。远端新增提交会触发非快进拒绝；权限或推送失败时
  本地 commit 会保留并显示错误。PR 模式不能与 `--base` 同用；停止服务不会删除 worktree，
  以便保留未提交工作。
- 约束上下文：生成器读取同一工作区的 `docs/translate/` 与场景 `.jp.jsonl`，分别检查原版和
  润色版，展示日文相邻上下文、QA 修复／新增状态、术语候选、显式 key 决策和文档行号。
  普通术语匹配只作为待判断候选；机械 QA 与 H 禁用词才进入确定性状态。对照校、冷读、
  声线／H、朗读四种视角复用三审流程；角色区展示规范摘要与正例，连续块按最多 25 个 key
  提供准确性、自然度、声线、节奏、场景五维评分。约束处置、评分和译文选择均按审校 ID
  保存在 localStorage。本地与 PR 提交都会重新检查最终磁盘译文，hard/contract 必须清零，
  其他 high 必须修复或标记误报／有意保留；文档修订哈希嵌入网页用于追溯。
- 直译风险候选:`switch/tools/translate/special_scan.py` 扫描日文特殊表达(惯用语/反讽/拟态词/
  委婉隐语/授受句式/片假名特殊义/女性语气)与真人译文大幅分歧的行,输出到
  `target/review/special/`。候选是线索不是判决,按 hot → marker → diverge
  顺序人工复核。
