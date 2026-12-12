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

## 使用 yu-translate

从仓库根目录构建一次，Cargo 会一起编译 `yu-rt`，并把网页和扫描规则嵌入可执行文件：

```bash
(cd engine && cargo build --locked -p yu-translate)
export PATH="$PWD/target/debug:$PATH"
yu-translate --help
yu-translate validate
yu-translate qa
yu-translate review
```

也可以直接在 `engine/` 下运行 `cargo run --locked -p yu-translate -- review`。各命令都有 `--help`。

| 命令 | 用途 | 对应的旧入口 |
| --- | --- | --- |
| `pack` | 生成游戏使用的 JSON | `pack-translation`，Switch 构建仍可调用 |
| `review` | 网页审校、批注、审阅 Git 变更 | `git_review.py` |
| `validate` | 检查数据结构、条数与文本识别规则 | `validate_translate.py` |
| `qa` | 检查译文质量与一致性 | `qa.py` |
| `split` | 从合并文件拆出场景或校验三稿 | `split_scenes.py` |
| `merge` | 对照、导出、辅助审校、采纳和记录进度 | `merge_*.py` |
| `normalize` | 统一标点及中西文间距 | `pangu.py`、`merge_lib.py` 的标点处理 |
| `scan` | 筛选特殊表达和参考译文分歧 | `special_scan.py` |

以上命令原生运行于 Rust。`switch/tools/translate/` 中的 Python 脚本和资源保留给原有工作流，包括单独的角色名转换脚本 `true_name_apply.py`。两套工具共用默认译文目录、报告和合并决策。并行工作时请分别使用独立的译稿副本和报告目录，例如：

```bash
yu-translate qa --input ./draft --reports ./draft-reports
yu-translate scan 138 140 --input ./draft --reports ./draft-reports
```

`validate`、`qa`、`split`、`merge`、`normalize`、`scan` 默认从当前目录向上找 `switch/assets/translate/`，报告根目录为仓库的 `target/review/`。显式传入的相对路径按当前工作目录解析。`qa` 和 `scan` 可用 `--output DIR` 直接指定报告子目录；`qa` 仍从 `--reports` 下的 `merge/decisions/` 读取决策。

### 日常审校

- `yu-translate review` 从 `HEAD` 对比工作区。`--base REV` 切换基准，`--full` 打开全稿，`--no-browser` 只打印地址，`--generate-only` 生成离线 HTML。`--pr NUMBER` 通过 `gh` 在隔离工作树审校，提交后推送到 PR 来源分支。会话和备份见[开发文档](../../../docs/DEVELOPMENT.md#translation-tools)。
- `yu-translate validate --strict` 核对 schema、`metadata.json` 已登记的计数、场景三版本 key、名签、识别记号及 ruby（注音）。按 `meta.text_pipeline` 校验；可重复传入 `--mark`、`--source-mark`，也可用 `--two-part-separator`、`--ruby-open`、`--ruby-mid`、`--ruby-close` 临时覆盖规则。
- `yu-translate qa --strict` 生成 `qa/summary.md`。`all_issues.tsv` 列出场景中的假名、GBK、标点、遮蔽符等问题，`pipeline.tsv` 列出文本识别及计数问题。以本次摘要列出的分规则 TSV 为准。`duplicate.tsv` 按同一句日文汇集不同译文，交给译者判断语境；`decision_dup.tsv` 只列已应用决策与同原文其他句子的分歧。
- `yu-translate scan` 输出 `special/summary.md`、`by_scene.tsv`、`candidates.tsv` 和含完整原文、现译及参考译文的 `candidates.jsonl`。`scan 138 140` 只扫这两个场景并打印前 40 条。局部扫描会覆盖同目录的全量报告，可用 `--output` 分开保存。优先看 `hot`（命中标记且两译相似度低）与 `diverge`（相似度低于 0.10）；`marker` 为普通标记，`rule` 提示按既有规范核对，`same` 表示与参考接近。
- `yu-translate pack` 将主稿打包到 `target/translate/translate.json`，可指定 `--input DIR --output FILE`。无子命令时默认打包，`.jp` 和 `.human` 仅供参考。

### 三稿合并

`merge` 中两个场景号代表含端点的范围。JP 为日文，MT 为现译，HU 为真人参考。审校候选仅供人工判断。

```bash
yu-translate merge dump 138                  # 终端逐句对照，<<< 标出低相似度
yu-translate merge export 138 140            # 输出 merge/review/s138.txt 等
yu-translate merge scan 138 140              # 人名、数字、句首省略号、日文符号
yu-translate merge proof negation 138 140    # 否定极性
yu-translate merge proof direction           # 全稿被动、使役方向
yu-translate merge decide 138 < s138.tsv     # 替换这一场的决策文件
yu-translate merge apply 138 --check         # 预览待改条数及同句分歧
yu-translate merge apply 138                 # 写回这一场主稿
yu-translate merge progress 138 mix 已核对   # mt、hu 或 mix，备注可省略
yu-translate merge export --todo             # 按 merge/progress.tsv 导出未完成场景
```

`s138.tsv` 为 UTF-8 文本，无表头，每行是原始 key、一个制表符、采纳的完整译文。`decide` 校验本场主稿和日文中的 key，规整标点后写入 `merge/decisions/s138.jsonl`（字段 `key`、`text`）。空输入、重复 key、首尾空白、假名或无法编码的文本会使整批被拒绝。`apply` 省略范围时处理所有决策，先验证整批，再逐文件替换；发生写入错误时尝试回滚已写文件。`progress` 单独记录完成状态。数字检查会对比全半角及常用中文数词，提示两边均有数字但数值集合不相交的句子。

### 规范化和拆分

```bash
yu-translate normalize --check
yu-translate normalize --spacing-only --apply
yu-translate split --check
yu-translate split --apply
```

- `normalize` 默认同时检查标点和间距，`--spacing-only` 对应盘古空格，`--punctuation-only` 只处理标点和全角英数。只改主稿的 `translation`、`match_translation`、`name_translation`。保留摩尔斯码等纯符号行；省略号补为偶数，`...` 规整为 `……`。
- `split` 读取 `text.jsonl`、`text.jp.jsonl`、`text.human.jsonl`，按 `script_id` 分组，要求三份源文件 key 与场景号一一对应。保留各自行序及主稿全部字段，参考稿仅保留 key 和 `japanese` 或 `human`。存在合并源时 `--check` 比较磁盘差异；无合并源时检查现有场景。`--apply` 会覆盖对应场景的三份文件，遇到过期场景会要求先移走。

### 自动化退出码

六个新命令成功返回 `0`；参数错误、输入无法解析或写入失败返回 `2`。以下情况返回 `1`：

- `validate` 发现硬错误或场景完整性检查失败，`--strict` 还包括中等问题。
- `qa --strict` 发现质量、流程问题或已应用决策分歧。普通同句异译及 `scan` 候选仅作提示。
- `normalize`、`split` 和 `merge apply --check` 检出待写差异。前两者默认等同 `--check`，只有 `--apply` 才写入；`merge apply` 本身就是写入命令。
