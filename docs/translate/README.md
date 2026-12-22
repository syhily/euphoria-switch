# 汉化精校

## 打开全稿

从仓库根目录运行：

```bash
./tools/build/review.sh --full
```

脚本使用优化构建的 `target/fast/yu-translate`，只在二进制缺失或工具源码更新时自动重新构建，日常启动不编译。打开 Review 后选一场，按[汉化文本精校流程](translation-style.md)连读原文、现稿和前后回应。能指出错在哪里，或能说清改后哪一句更自然，再动笔。

## Build

需要自行构建，或使用 `qa`、`validate` 等其他子命令时，从仓库根目录运行：

```bash
cargo build --locked --profile fast -p yu-translate
export PATH="$PWD/target/fast:$PATH"
yu-translate review --full
```

构建后也可以直接运行 `yu-translate <命令>`；日常审校仍推荐 `./tools/build/review.sh`。

## 按任务查找

| 想做什么 | 从这里开始 |
| --- | --- |
| 判断一句话怎么改 | [精校流程与中文风格](translation-style.md) · [中文词表](contracts/glossary.md) · [角色档案](contracts/voices.md) |
| 联审选项、查上下文、审核 PR | [Review 操作](yu-translate.md#在-review-里审校) · [术语和关联译文](yu-translate.md#术语和关联译文) |
| 按人物线从头连读到尾审校 | [按人物线连读](yu-translate.md#按人物线连读) · [人物线区间表](contracts/scenes.md#人物线连读) |
| 暂缓、盲审、局部融合 | [连续走读与逐句取舍](yu-translate.md#连续走读与逐句取舍) |
| 查游戏换行、导出审校记录 | [排版与交付](yu-translate.md#排版与交付) |
| 检查译稿、排查问题 | [日常审校命令](yu-translate.md#日常审校) · [看报告](yu-translate.md#看报告) · [恢复会话](yu-translate.md#恢复会话) |
| 修改词表、声线或判例 | [维护翻译契约](maintenance.md) · [提交前校验](maintenance.md#提交前校验) · [处理规范变更](yu-translate.md#处理规范变更) |

## 文档分两类

- **顶层指南**：可自由增删文件、调整标题和表格。只改这些文档时不触发 `translation-contracts` 提交钩子（`markdownlint` 仍会检查所有 `.md` 文件）。
- **[contracts/](contracts/)**：`yu-translate` 编译的规则与 Review 引用的审校资料。按[维护说明](maintenance.md#修改规范时)编辑，提交时校验暂存内容。
