# 用 yu-translate 审校译稿

以下命令从仓库根目录运行。Review 统一使用 `./switch/review.sh`，脚本会在首次运行时自动构建工具；其他子命令所需的手动构建见 [Build](README.md#build)。想判断一句话是否需要改，见[汉化文本精校流程](translation-style.md)。

## 在 Review 里审校

| 想做什么 | 命令或操作 |
| --- | --- |
| 看本次修改 | `./switch/review.sh` 默认对比 HEAD 与工作区。用 `--base REV` 切换基准，用“基准稿对照”查改动 |
| 查上下文 | 默认场景目录可在变更与全文间切换。指定路径时从仓库根目录写起。“真人三稿对照”按 `key` 展示日文、真人参考和采用稿 |
| 核对人物声线 | 选择“声线”视图，点转折或细读判例的坐标跳到台词。展开角色卡对照常用口吻、阶段变化和例句。冷读时隐藏提示 |
| 联审选项与匹配点 | `./switch/review.sh --full --with-choices` 同时载入正文、选项和匹配片段。选项按同场日文关联分支判断，纯省略号选项单独审校。名签按角色表核对前缀和注册值 |
| 审核 GitHub PR | `./switch/review.sh --pr 1` 打开[四稿对照](#审校-github-pr)，采用的改动可提交到本地主分支，丢弃的改动可提交回 PR |
| 手动打开或离线阅读 | `--no-browser` 只打印本机地址；`--generate-only` 生成离线页 |

### 连续走读与逐句取舍

普通审校和 PR 审校默认连续显示场内全文。想缩小范围时，勾选“变更及上下文”或选一个筛选条件。命中的片段会带上同屏其余片段及相邻段落，批选只处理命中项。例如搜 `word:s165:pc48`，仍能读到 `pc46` 的“叶伸手指向天空，”。

| 任务 | 操作 |
| --- | --- |
| 连读采用稿 | 选“焦点校对”，点击句子或用 `J` / `K` 移动，侧栏按完整段落比较两稿 |
| 只比较表达 | 选“盲审 A/B”。同一段的片段保持相同顺序。`O` 选 A，`P` 选 B，采用后在侧栏查看来源 |
| 处理当前队列 | `N` / `Shift+N` 前后跳转，保留筛选和连续块范围。`D` 暂缓，稍后从目录“暂缓”集中复查。`Alt+←` 返回上一个阅读位置 |
| 吸收另一稿的局部改动 | 双击译文，在“逐处融合”勾选差异，连读整段预览。点“填入编辑框”后可继续改，也可“撤销填入”。最后点“采用修改”或按 `Ctrl` / `⌘` + `Enter` |
| 集中复核同类问题 | 展开“按问题复核”，选择一组。逐项填写可选理由并点“确认此项”。同句的其他问题仍在队列中 |

## 审校 GitHub PR

在项目仓库中登录 `gh`，确认 `origin` 指向目标仓库，运行 `./switch/review.sh --pr 1`。也可以传当前仓库的 PR 链接。工具读取开放 PR 最新 HEAD 的 Git 快照，以共同祖先识别整份 PR 改过的译文，按完整 `key` 与本地工作区比较。PR 审校不提供逐 Commit 筛选，提交细节直接查看 Git 或 GitHub Diff。日文、真人参考、角色表和契约取自本地。PR 内的规范和代码列在排除清单中。

| 目标 | 命令 | 结果 |
| --- | --- | --- |
| 采用到主分支（默认） | `./switch/review.sh --pr 1` | 回写本地主稿，或把采用的 PR 译文和手改稿提交到 PR 对应的本地基准分支（通常是 `main`）。需先切换到该分支；选“主稿 / Discard”的句子不进入此次提交 |
| Discard 到来源分支 | 在同一审阅页将“提交目的地”切换为“Discard 到 PR” | 在 PR HEAD 上用主稿或手改稿替换选中的译文，确认后创建提交并推送到作者分支。选“PR 建议 / 采用”的句子不进入此次提交；也可用 `--target source` 默认打开此目的地 |
| 向 GitHub 反馈 | `./switch/review.sh --pr 1 --target feedback` | 在提交面板编辑意见，可附上带 `key` 的待处理批注。确认后发表一次整份 PR 的评论、请求修改或批准。批准前还需检查范围外文件 |

1. 展开目录中的 PR 摘要，按“PR 修改”“双方修改”“已一致”筛选。默认连续显示有改动场景的全文。筛选时保留完整同屏句和前后各一段，批选仅作用于命中项。`--full` 也列出无改动场景，`--with-choices` 加载选项和匹配片段。`--generate-only` 可离线对读。
2. 在“PR 四稿对照”里连读日文、真人参考、本地主稿和 PR 建议。点句子展开“PR 修改前（整体基准）”，判断改动意图。`O` 选“主稿 / Discard”，`P` 选“PR 建议 / 采用”；双击译文可基于该稿手改。双方修改的条目逐句判断，日文或结构变化时禁止直接采用 PR。
3. 在“回写与提交”选择目的地。“采用到 main”只提交 PR 建议及手改稿；“Discard 到 PR”只提交保留主稿及手改稿。按钮旁显示按目标 HEAD 计算的拟改条数，在“实际提交稿”里核对写入范围后分别确认。主分支提交只写入本地 Git，Discard 提交会推送来源分支。PR 更新后重新运行同一命令，变化的条目会重新进入待审。各 PR、目标和路径的进度及批注分别保存。

## 译稿位置与游戏预览

[译稿目录](../../switch/assets/translate/)使用 [`yuris-translate-2` 格式](https://github.com/NotFaceGUI/yuris-kernel/blob/44a0f459138a0f62c5bf8e5fcfa1dec1f3b760f4/.agents/skills/yuris-translation/references/schema.md)。游戏使用 `scenes/s<场号>.jsonl` 的主稿，`.jp.jsonl` 是日文原文，`.human.jsonl` 是真人参考。选项、匹配片段和角色表分别在 `choices/`、`literals/`、`characters/`。Switch 构建时用 `pack-translation` 把译稿打包进 NSP。

Review 的游戏预览可调整窗口尺寸和字体。本机服务用 `yu_rt::TextState` 计算字形位置，离线页由浏览器估算。读取到 `game/pac/bn.ypf` 时，预览会显示脚本中的动态称呼插入位置。

### 术语和关联译文

点击侧栏日文里带下划线的词，查看默认译法、本句裁决及跨条落点。修改时展开“术语依据”，点译法替换选区或插入光标处。命令行用 `yu-translate rules --explain word:s554:pc454` 核对“后辈”在 `pc456` 译出的依据。

译例会区分同句、去名签或注音匹配和字面相似，并结合审定记录、说话人、称呼对象、路线和相邻原文排序。点击“完整上下文”连读前后段；短句要先看语境再选译法。

用 `yu-translate rules --related クリア` 查同词和关联词形，结果列出 `key`、日文、现稿和依据。在 Review 展开“关联译文”，按实际译法筛选。修改会勾选该句，切换筛选会保留勾选。逐字组可以把本句填入同组可编辑项。

核对条数后点击“采用所选”。本机服务校验整批，通过后可一起采用或撤销。回写按工作区核对，选择性提交按 HEAD 核对。离线页和本次范围外的条目只读。

### 处理规范变更

本机会话首次保存时记录契约与绑定关系。[修改契约](maintenance.md#修改规范时)或角色表后，以相同基准和路径重开 Review。展开目录中的“规范变更”，按“明确违反”“需重审”“现稿符合”筛选。点坐标查看新旧依据，核对当前采用稿后点“确认已复核”。这一步可撤销。

只需重审受影响的句子。选稿、手改草稿、锁定和批注会保留。提交预检会列出已选但尚未复核的条目。

### 恢复会话

`.translation-review/` 保存本机会话和批注，首次使用时从 `target/review/` 导入旧记录。每份记录在其所在目录的 `backups/` 中最多保留 20 个历史快照。恢复时先停止 Review，另存当前 JSON 文件，再用对应快照覆盖它并重启。

同步失败时，进入“回写与提交 → 草稿与恢复”，重试进度同步或导出 JSON。备份包含选稿、编辑草稿、批注草稿和已保存批注。重新打开同一项目或 PR 后选择“导入草稿”。工具按 `key` 和日文核对，只恢复到空闲草稿位，跳过已有选择、锁定和结案条目。已保存批注可在备份中查阅。恢复后逐条核对再采用。

## 排版与交付

1. **在 Review 查采用稿**：设置游戏预览的字体、宽高、字号和行高，在目录展开“排版检查”，点击“检查当前采用稿”。扫描范围是本次载入的正文场景。点击结果跳到整段预览，核对改稿增加的分页和两种动态称呼。改稿或更换参数后重新检查。
2. **在命令行查工作区**：运行 `yu-translate layout --check`，查看 `target/review/layout/layout.jsonl`。默认使用 `MiSans`，宽 704、高 100、字号 20、行高 24，单位均为像素。可用 `--font OPPOSans` 或 `--font OPPOSerif` 换字体，用 `--width`、`--height`、`--size`、`--leading` 改尺寸。缺字或名签超宽会使检查失败；孤立标点、断行和分页提示交给编辑复读。动态称呼检查需要 `game/pac/bn.ypf`。
3. **核对本次提交**：展开“回写与提交 → 交付摘要”，按来源、待办和排版提示回查坐标。已选条数包含保留原稿等决定，拟改条数只计算会进入提交且与目标 HEAD 不同的译文。用“预览实际提交稿”连读最终版本。
4. **留存审校记录**：提交前点“导出审校记录 JSON”，保存采用来源、修改前后文本、关联规则、核对理由、批注、Git 版本和契约指纹。排版记录取自最近完成的采用稿扫描。

## 日常审校

| 命令 | 何时用 |
| --- | --- |
| `yu-translate qa --strict` | 改稿后查质量问题、识别流程和已采纳决策分歧。先读 `target/review/qa/summary.md` |
| `yu-translate validate --strict` | 核对登记条数、名签、识别记号和注音 |
| `yu-translate sync-names --check` | 核对角色表、注册点和台词前缀。可加 `--export FILE` 或 `--registrations FILE`，用导出 JSON 或注册日志核对原名。确认后用 `--apply` 按本地审定角色表同步 |
| `yu-translate normalize --check` | 查标点、全角英数和中西文间距。仅查间距加 `--spacing-only` |
| `yu-translate scan 138 140` | 扫描指定的两个场景。省略场号扫描全稿，局部报告用 `--output DIR` 另存 |
| `yu-translate pack` | 打包主稿供游戏预览，默认输出 `target/translate/translate.json` |

### 看报告

以下路径相对于 `target/review/`。检查命令可用 `--input DIR` 指定译稿副本，用 `--reports DIR` 指定报告根目录。`qa` 和 `scan` 的 `--output DIR` 只改变本次报告位置。相对路径按当前工作目录解析。

| 报告 | 看什么 |
| --- | --- |
| `qa/all_issues.tsv`、`qa/pipeline.tsv` | 分别列出正文问题、识别与计数问题 |
| `qa/terms.tsv` | 术语冲突与人工提示。`review` 级提示按语境判断 |
| `qa/replay.tsv` | 逐字回放差异。严格检查、应用合并决策和 Review 提交时核对整组 |
| `qa/examples.tsv`、`qa/address.tsv` | 正例漂移、正文命中构造反例，以及称呼变化和前句坐标 |
| `qa/duplicate.tsv`、`qa/decision_dup.tsv` | 同一句日文的不同译法；后者仅列已应用决策与其他同原文条目的分歧 |
| `special/candidates.jsonl` | 三稿及扫描提示。`term_required` 表示术语冲突，`term_review` 表示语境复核。`hot` 包括固定规则冲突和带标记的较大分歧，`diverge` 表示两译相似度低于 0.10 |

## 按需维护

- **专项复核**：`yu-translate merge proof negation 138 140` 检查第 138 至 140 场，含两端。将 `negation` 换成 `direction` 检查使役与被动。`yu-translate merge scan 138` 查人名、数字、符号和术语。
- **应用审定稿**：`yu-translate merge decide 138 < s138.tsv` 替换该场决策。输入为无表头的 UTF-8 文本，每行用制表符分隔 `key` 和完整译文。先用 `yu-translate merge apply 138 --check` 预览，再用 `yu-translate merge apply 138` 写回。两步均核对固定译法和禁用词。
- **检查分场**：`yu-translate split --check` 在没有合并源时核对现有三稿。`yu-translate split --apply` 会从合并源重建并覆盖三稿，仅供重新拆分时使用。
- **测试工具**：从 `engine/` 运行 `cargo test --locked -p yu-translate`。Review 页面资源内嵌在二进制中，修改后按 [Build](README.md#build) 重新构建。

Review 参数见 `./switch/review.sh --help`，其他子命令见 `yu-translate <命令> --help`。检查命令成功返回 `0`，发现需修正的问题或待写差异时返回 `1`，参数、解析或写入错误返回 `2`。
