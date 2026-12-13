# 用 yu-translate 精校现稿

## 打开全稿

从仓库根目录运行：

```bash
(cd engine && cargo build --locked -p yu-translate)
export PATH="$PWD/target/debug:$PATH"
yu-translate review --full
```

按[精校流程](../../../docs/translate/translation-style.md)走读一场。游戏使用 `scenes/s<场号>.jsonl` 的主稿。选项、匹配片段和角色表分别在 `choices/`、`literals/`、`characters/`。`.jp.jsonl` 是日文原文，`.human.jsonl` 是真人参考。

- **看本次修改**：`yu-translate review` 默认对比 `HEAD` 与工作区。用“基准稿对照”查改动，用“真人三稿对照”查日文、真人参考和当前采用稿。`--base REV` 切换基准。
- **查上下文**：默认场景目录可在变更与全文间切换。指定路径时从 Git 仓库根目录写起。`--no-browser` 只打印本机地址，`--generate-only` 生成离线页。
- **联审选项与匹配点**：`yu-translate review --full --with-choices` 同时载入正文、选项和匹配片段。选项按同场日文原文关联到分支判断；纯省略号选项独立审校。展开「关联译文」填入同组、核对后一起采用。回写按工作区核对，选择性提交按 HEAD 核对。名签按角色表核对前缀和注册值。
- **审 PR**：`--pr NUMBER` 使用 `gh` 和隔离工作树，提交后推送到 PR 来源分支。会话和备份见[开发文档](../../../docs/DEVELOPMENT.md#translation-tools)。

## 核对人物声线

选择“声线”视图，场景资料会先显示本场角色、转折和细读判例。点坐标跳到台词，展开角色卡可对照常用口吻、阶段变化和例句。逐句审校时先看当前说话人及命中的判例，冷读时隐藏声线提示。维护规则见[精校索引](../../../docs/translate/README.md#review-如何关联原文)。

## 术语和关联译文

```bash
yu-translate rules --related クリア
yu-translate rules --check
```

`--related` 按日文查同词和关联词形，列出 `key`、日文、现稿和依据。Review 的“关联译文”可按实际译法筛选；修改会勾选该句，切换筛选会保留勾选。确认所选条数后点击“采用所选”。本机服务先校验整批，通过后可一起采用或撤销，再按常规流程写回。离线页和本次范围外的条目只读。

修改[中文词表](../../../docs/translate/glossary.md)或[语境规则](../../../docs/translate/terminology.md)后，用 `--check` 查格式、冲突和失效范围，再重启 Review。引用坐标见[文档关联](../../../docs/translate/README.md#review-如何关联原文)。

### 处理规范变更

本机会话首次保存时记录当时的 Markdown 和绑定关系。以相同基准和路径重开 Review，展开目录中的「规范变更」，按「明确违反」「需重审」「现稿符合」筛选。点击坐标查看新旧依据，按当前采用稿复核后点「确认已复核」。这一操作可撤销。已选但尚未复核的条目会在提交预检中列出。

只有受影响的句子需要重新核对。选稿、手改草稿、锁定和批注保留。若修改了文档或角色表，重新生成页面后再写回。

## 日常审校

| 命令 | 何时用 |
| --- | --- |
| `yu-translate qa --strict` | 改稿后查质量问题、识别流程和已采纳决策分歧。先读 `target/review/qa/summary.md` |
| `yu-translate validate --strict` | 核对三稿 key、登记条数、名签、识别记号和注音 |
| `yu-translate sync-names --check` | 改角色表后核对已有注册点和台词前缀。确认后可用 `--apply` 同步 |
| `yu-translate normalize --check` | 查标点、全角英数和中西文间距。仅查间距加 `--spacing-only` |
| `yu-translate scan 138 140` | 查指定的两个场景，省略场号扫描全稿。局部报告用 `--output DIR` 另存 |
| `yu-translate pack` | 需要在游戏中预览时打包主稿，默认输出 `target/translate/translate.json` |

### 看报告

- [逐句关联](../../../docs/translate/scenes.md#逐句关联)中，“逐字”组的译文差异会列入 `qa/replay.tsv`，严格检查、应用合并决策和 Review 提交会核对整组。“对读”组可逐句保留变体。`rules --check` 同时检查样例和关联坐标。
- `qa/all_issues.tsv` 列正文问题，`pipeline.tsv` 列识别和计数问题。`terms.tsv` 同时列术语冲突与人工提示。`review` 级提示按语境判断。
- `qa/examples.tsv` 列出与正例引文不符的正文和命中构造反例的句子。`qa/address.tsv` 列出相邻称呼的变化和前句坐标。两者交给编辑复核。
- `qa/duplicate.tsv` 按相同日文汇集不同译文；`decision_dup.tsv` 只列已应用的合并决策与其他同原文条目的分歧。
- `special/candidates.jsonl` 保留完整三稿。`term_required` 表示术语冲突，`term_review` 表示需结合语境复核。`hot` 包括固定规则冲突和带标记的较大分歧，`diverge` 表示两译相似度低于 0.10。

## 按需维护

- **专项复核**：`yu-translate merge proof negation 138 140` 检查含两端的场景范围；将 `negation` 换成 `direction` 检查使役与被动。`merge scan` 查人名、数字、符号和术语。
- **应用审定稿**：`merge decide 138 < s138.tsv` 替换该场决策。输入为无表头的 UTF-8 文本，每行用制表符分隔 `key` 和完整译文。先用 `merge apply 138 --check` 预览，再用 `merge apply 138` 写回。两步均核对固定译法和禁用词。
- **检查分场**：`split --check` 在没有合并源时核对现有三稿。`split --apply` 会从合并源重建并覆盖三稿，仅供重新拆分时使用。
- **副本和报告**：检查命令可用 `--input DIR` 指定译稿，`--reports DIR` 指定报告根目录，默认分别为 `switch/assets/translate/` 和 `target/review/`。`qa` 和 `scan` 的 `--output DIR` 只改变本次报告位置。相对路径按当前工作目录解析。

具体参数见 `yu-translate <命令> --help`。检查命令成功返回 `0`，发现需修正的问题或待写差异时返回 `1`，参数、解析或写入错误返回 `2`。
