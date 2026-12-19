# Rust 代码结构 2.0 重构记录

本文完整记录本轮工作区代码重组的背景、诊断方法、执行过程、踩过的坑与根因、两轮方案演进，以及最终形成的模块划分原则与防退化门禁。目标读者是后续维护 `euphoria-switch` 工作区的工程师：希望能复用其中有效的方法，也能避开我们实际踩过的机械拆分陷阱。

> 适用范围：`crates/`、`tools/check_rust_layout.py`、`tools/check_crate_layers.py`、`Cargo.toml`/`Cargo.lock` 及构建脚本中的 crate/bin 调用。测试代码始终位于独立的 `crates/<crate>/tests/` 目录，`src/` 下不放置单元测试。

---

## 1. 背景与重构前的状态

项目是基于 YU-RIS 引擎的 Switch 移植版，Cargo workspace 下原本有 19 个 crate。此前项目里存在数千行的大文件，在动手之前已经经过几轮**机械拆分**。

到本轮开始时（基线 `be4ff453`），量化盘点结果如下：

| 指标 | 基线（`be4ff453`） |
| --- | --- |
| `src/*.rs` 平均行数 | 157.9 行（中位数 138 行，但分布两极分化） |
| 超过 1000 行的 `src` 文件 | 2 个（含非手写的 deko3d bindgen 文件 `ffi.rs` 3590 行） |
| 超过 500 行的 `src` 文件 | 10 个（如 `yu-render` 的 `pixels.rs` 1056 行、`plan/build.rs` 641 行） |
| 超过 450 行的测试文件 | `matrix/model.rs` 912 行，另有多个 360–495 行文件 |
| `src/` 中含 `#[test]` / `#[cfg(test)]` 的文件 | 2 个 |
| `check_rust_layout.py` 豁免表规模 | 约 30 项行数豁免（`LINE_EXEMPT` + `TEST_LINE_EXEMPT`），`TEST_EXEMPT` 非空 |
| 源码中的 `use super::*` | 大量存在，子模块隐式依赖父模块的 `use` 导入和私有类型 |
| 测试间跨 `*_tests.rs` 引用 | 32 个测试文件通过 `use super::xxx_tests::...` 互相借用 helper，甚至双向互引 |
| 目录与文件命名 | `text_composer.rs` + `text_composer/`、`frozen_surface.rs` + `frozen_surface/`、`*_tests.rs` 名称为整句英文描述 |

问题的核心不是单纯的“文件大”，而是**上一轮为了压行数进行的机械拆分留下了大量结构残渣**：

1. 用 `use super::*` 让被拆出去的文件继续共享父模块的所有 import，拆分只是把大文件物理剪开，并没有降低耦合。
2. 把一个大 `match`、一个大的 `impl Type` 按行数直接剪成几个文件，产生大量只有 1–3 个方法的 `impl` 碎片，或者层层嵌套的单链转发目录。
3. 测试 helper 留在以 `_tests` 结尾的文件里，被别的测试文件 `use`，导致测试之间形成隐式网状依赖。
4. 命名残留整句描述（如 `all_ordered_pairs_and_triples_tests.rs`）、同义近义重复（`actions.rs` vs `action.rs`、`misc.rs`、`encode_passes.rs` vs `encode_passes/`）和重复的目录壳。

---

## 2. 使用的工具与方法

### 2.1 诊断与验证工具

- **Cargo 工具链**（由 `rust-toolchain.toml` 固定为 `nightly-2026-11-25`）：
  - `cargo check --workspace --all-targets --locked`：编译所有目标（库、二进制、所有集成测试），确保测试代码也参与类型检查。
  - `cargo fix --workspace --all-targets --allow-dirty`：在移动或合并 `use` 语句后清理未使用的 import。
  - `cargo fmt --all --check`：按项目 `rustfmt.toml`（`style_edition = "2024"`、`imports_granularity = "Item"`、`group_imports = "StdExternalCrate"`）格式化。
  - `cargo test --workspace --tests --locked --no-fail-fast`：`--tests` 跳过 doctest（项目规范不使用 src 单元测试和 doctest）；`--no-fail-fast` 确保第一个 crate 失败不会掩盖后面 crate 的失败。
- **仓库自带门禁**：
  - `tools/check_rust_layout.py`：检查行数上限、测试是否放在 `src/`、`src/` 是否直接引用 `reverse/evidence`。
  - `tools/check_crate_layers.py`：检查 crate 间正常依赖与目标依赖是否严格指向更低层级，保证依赖图无环且分层不被破坏。
- **Git 与历史对照**：
  - `git worktree add /tmp/... HEAD`：建立隔离的基线工作树，验证某测试在修改前是否就已失败，避免把既有问题误判为重构引入（本次没有使用临时分支或重写历史，清理 worktree 用 `git worktree remove --force`）。
  - `git diff -U0` 配合自写 Python 脚本：做语义级对比（例如全仓扫描 `match` 守卫条件，确认机械拆分是否弄丢了 `if` 条件）。
- **Docker 交叉编译环境**：
  - 镜像 `euphoria-switch-devkit`（`tools/build/Dockerfile`），挂载仓库到 `/work`，使用 `tools/build/env.sh` 提供 `BUILD_STD="-Zbuild-std=std,panic_abort -Zjson-target-spec --target .../aarch64-nintendo-switch-newlib.json"`，验证 `#[cfg(target_os = "horizon")]` 代码路径。
- **AOT 专项路径**：
  - `cargo run -p yu-vm --bin yu-aot -- game target/yu-native.rs` 生成执行计划与归档 IR（`yu-native.rs` 和 `yu-native.yuir`）。
  - `YU_AOT_RS="$PWD/target/yu-native.rs" cargo test -p yu-vm --tests` 触发 `yu-vm/build.rs` 设置 `cfg(yu_aot)`，启用平时默认编译覆盖不到的 `#[cfg(yu_aot)]` 代码。
- **辅助脚本（临时编写，不进入仓库）**：
  - Python 3（标准库 `tomllib`、`pathlib`、`re`、`json`）批量盘点行数、import 图、跨测试引用、孤儿文件、未导出符号。
  - Rust 顶层 item 切分器（字符级花括号/括号平衡，先屏蔽字符串字面量、原始字符串 `r#""#`、字符字面量和嵌套块注释，再按 `use`/`mod`/`impl`/`fn`/`struct` 切分），用于回合并被拆散的 `impl` 块时保持语法树结构完整，而不是按行拼接。

---

## 3. 第一阶段：按职责拆分与清零非外部豁免

### 3.1 逐 crate 布局规则与底线

第一阶段遵守以下硬约束：

1. **测试必须在独立 `tests/` 目录**：绝不把 `#[test]` 移回 `src/`。测试目录内采用 `tests/<topic>/main.rs` 作为集成测试 crate 根（对应 Cargo 的测试目标名 `<topic>`），测试文件命名统一为 `<topic>_tests.rs`，共享夹具放在 `support.rs` 或 `fixtures.rs`（不带 `_tests` 后缀，自身不含 `#[test]`）。crate 根直接对应的少量测试放在 `tests/<name>.rs`。
2. **子模块显式导入，禁止 `use super::*`**：每个文件只 import 自己用到的符号，不依赖父模块的私有 `use` 列表。对于 `#[cfg(target_os = "horizon")]`、`#[cfg(yu_aot)]`、`#[cfg(feature = "...")]` 条件编译块里的 `use` 同样加上对应的 `#[cfg]` 属性，保证不开该 feature/cfg 时不产生 unused import 警告。
3. **按职责拆，不按类型名或行数切**：
   - 父模块（如 `src/state.rs`）定义或重导出本领域公共类型（`pub use`），并作为命名空间根。
   - 子模块按行为职责命名（如 `handlers/control/loops.rs`、`state/cgact/apply.rs`、`core/text/layout_cache.rs`），避免 `misc.rs`、重复的 `engine_options.rs`、单复数混用的 `action.rs`/`actions.rs` 以及以父模块名重复拼出的 `text_composer/*` 前缀。
   - 同一类型跨多个文件写 `impl` 在 Rust 中合法，但每个子模块的 `impl` 块必须对应一个连贯的职责（例如 `TextComposer` 分为 `decode`、`font_resolve`、`glyph_paint`、`layout_paint`、`layout_cache`、`compose_cache`、`base_cache`），而不是从一个大函数中间剪断。

### 3.2 测试整理：从互相引用到共享支撑模块

第一阶段结束时清理出 32 个跨 `*_tests.rs` 互相 import 的测试文件。这些测试文件之前把共享的构造函数（如 `state()`、`add()`、`snapshot_image_op()`、`int_snapshot()`、`temp_root()`、`strings()`）当成自己的私有工具，其他文件再通过 `use crate::xxx_tests::...` 借用，甚至还有双向引用。

解决方法：
- 将跨文件共享的 fixture 和纯辅助函数统一抽到独立支撑模块（例如 `yu-gfx/tests/state/support.rs`、`yu-render/tests/core/texture/fixtures.rs`、`yu-save/tests/state/support.rs`），可见性设为 `pub`。
- `matrix` 压测里的 `Stats`（含操作覆盖统计 `record`）从 `explore_tests.rs` 移出到专门的 `matrix/stats.rs`（再细分为 `op.rs`、`input.rs`、`sources.rs`），`campaign.rs` 通过 `pub(super) use super::stats::Stats;` 重导出以保持原有调用路径，`explore_tests.rs` 只剩 `explore` 测试入口。
- 最终跨 `*_tests` 引用降为 **0**。教训：**`*_tests.rs` 永远不 import 另一个 `*_tests.rs`**，共享代码必须放进非测试命名的支撑模块或测试 crate 根。

### 3.3 超长测试大函数的处理

剩下的超限测试主要是单个几百行的大函数：

- `Model::execute`（`matrix/model.rs`，912 行）：把 `match step` 的分支按领域分组（atlas/cell、picture/panel layer、group/screen、blend/transform、compose）拆到 `matrix/model/` 子模块的辅助方法中，入口 `execute` 用合并的 `|` 模式做少量分发。`model.rs` 最终降到 120 行。
- `mix_source`（`source_mix` 单个 355 行函数）：按场景阶段切成 `screen_text_mix`、`atlas_mix`、`alpha_cell_mix`、`nested_mix` 四个子函数。切分采用**连续语句块原样切分**（保留每个语句的先后次序和 `rng` 消费顺序），跨段的局部变量（如 `background`）显式作为参数传入，保证随机序列逐步等价。
- `step_event`（`event` 单个 423 行的 `match` 转 `VmEvent`）：把互不重叠的 `match` 臂集合拆到 `step_event/{bitmap,scene,layer,transform}.rs` 的辅助函数中（返回 `Option<VmEvent>`，`None` 表示继续传递给下一组，最后统一处理公共的 `bounds` 坐标填充与 `CGACT` 构造）。

### 3.4 第一阶段发现并修复的机械拆分严重回归

这一步最重要的经验是：**全 workspace 测试默认编译通过，不代表所有配置路径都没坏**。机械拆分删 `use super::*` 和复制代码时，有若干只在特定路径暴露的错误：

#### 问题 1：`match` 臂拆分时弄丢 `if` 守卫条件

`matrix/model.rs` 在拆 `Model::execute` 时，原代码：

```rust
CellDraw(src, dst, second, x, y) if self.alpha[src] < 256 || self.alpha[dst] < 256 => {
    self.merge(src, dst, second, x, y)?;
}
```

被拆成了无守卫的 `CellDraw(src, dst, second, x, y) => self.merge(...)`。这导致排在后面的无 alpha 绘制分支 `BitmapDraw | CellDraw` 变成不可达模式（unreachable pattern），引擎渲染和参考模型产生像素差异，`capture` 测试 4 项失败（`cropped_glyph_chain`、`random_sources_reach_real_consumers`、`stateful_sequences`、`glyph_layer_alpha`）。

排查方法：
- 先在未改动的 `HEAD` worktree 里运行同一测试，确认基线通过 → 确定是本轮重构引入而非历史遗留。
- 写 Python 脚本扫描 `git show HEAD:<file>` 中所有 `if <cond> =>` 的守卫表达式（去除全部空白字符规范化），再统计当前工作区全量文本中出现次数，找出“HEAD 有、当前少或消失”的守卫。全仓扫描确认丢守卫只有这一处；同时检查所有 `unreachable pattern` 编译警告，一并清零。
- 修复：恢复 `if` 守卫，把 44 个机器生成的单变体转发分支合并为 5 个按职责分组的 `|` 多模式分支。修复后 `capture` 100 个测试全过，10,000 种子压测通过。

**教训**：拆 `match` 时优先按互不相交的模式集合切分；带 `if` 守卫的模式绝不能在转发分发层提前匹配，否则原守卫失效。

#### 问题 2：`core/text` 拆分把本模块类型指向了 `crate::soft`

`yu-render` 的 `TextComposer` 定义在 `core::text`，`src/soft/text.rs` 只是为了兼容而写了 `pub use crate::core::text::*;`。机械替换 `use super::*` 时，把 `core/text/` 子模块里的类型引用改成了 `use crate::soft::...` 和 `use crate::soft::text::...`。

平时 `cargo test --workspace` 因为其他成员（`yu-host`/`yu-engine`）开启了 `backend-soft` feature，feature 合并掩盖了问题。直到单独运行 `cargo fix -p yu-render`（默认不开任何 feature），立刻报出 43 个错误：`unresolved import crate::soft`，连带 `layout_cache.rs` 中因为类型解析失败而产生的 `*cached_header` 解引用报错（一度像是逻辑错，实际上全是 `crate::soft` 解析失败的连锁反应）。

解决：把这 7 个文件的引用全部改回 `crate::core::text::...`，`Texture` 改回 `crate::core::texture::Texture`。同时发现 `try_promote_for_upload` 标了 `#[cfg(any(feature = "backend-wgpu", test))]`，而集成测试在 `tests/` 下编译 `lib` 时不会开启 `cfg(test)`，导致无 `backend-wgpu` 时测试调不到该方法；由于该函数只使用 `core` 内部字段，去掉该 cfg 限制使其成为通用 core 方法。之后验证 `yu-render` 在**无 feature、`backend-soft`、`backend-soft + backend-wgpu`** 三种组合下均独立编译 0 警告。

**教训**：验证 crate 独立性必须用 `cargo check -p <crate>` 单独跑，不能只依赖 `--workspace`（Cargo 的 feature 合并会让依赖该 crate 的其他成员“替它打开”feature）。`cfg(..., test)` 只对 `src/` 内单元测试有效，对 `tests/` 集成测试永远为假。

#### 问题 3：Switch Horizon 分支（`cfg(target_os = "horizon")`）漏 import

在宿主机 macOS 上，所有 `#[cfg(target_os = "horizon")]` 代码都不参与编译。第一阶段用 Docker `euphoria-switch-devkit` 镜像跑 Switch 目标 `cargo check`，发现 `yu-host/src/run.rs` 报找不到 `SystemSave` 和 `SWITCH_SAVE_ROOT`：因为之前把 `migrate_legacy_saves` 从 `lib.rs` 移到 `run.rs` 时，函数体使用的类型 import 被遗留在了 `lib.rs` 顶层（并产生一个 unused import 警告）。

解决：函数参数使用完整路径 `&yu_horizon::SystemSave`，函数内 `use crate::SWITCH_SAVE_ROOT;`。修复后 Switch 全 workspace 交叉检查 0 警告。

**教训**：改任何含 `horizon` cfg 的代码，宿主机测试通过不算数，必须用 Switch target 交叉编译验证。

#### 问题 4：AOT（`cfg(yu_aot)`）路径下 5000+ 编译错误

`yu-vm` 和 `yu-model` 的 `build.rs` 仅在环境变量 `YU_AOT_RS` 存在时输出 `cargo:rustc-cfg=yu_aot`，平时默认编译完全不启用。开启 AOT 后，`yu-vm` 一次性报出 5017 个错误，报错最集中的地方甚至指向生成的 `target/yu-native.rs`（4912 个）。

根因：
- `vm/plan/aot.rs` 原本使用 `use super::*;` 引入 `plan` 模块的 `Cmd`、`ExecState`、`Vm`、`HandlerKind`、`Domain`、`ExprRef` 等，并通过 `include!(env!("YU_AOT_PATH"))` 在 `aot` 模块作用域内展开生成代码。生成文件 `yu-native.rs` 本身不带 `use` 头，直接引用宿主模块作用域中的 `RUNTIME`、`Runtime`、`HandlerKind`、`ExprRef`、`int_binary` 等标识符。
- 拆分时删掉了 `aot.rs` 的 `use super::*` 但没补全显式导入；`aot/` 子模块（`chain.rs`、`native.rs`、`runtime.rs`、`block_values.rs`、`rows.rs`）的 import 也不全；`script/lower.rs` 和 `script.rs` 引用了 `aot::` 模块却没 `use crate::vm::plan::aot;`。
- 测试侧 `tests/vm/main.rs` 顶部原有的 5 行 `#[cfg(yu_aot)] use ...` 被机械删成了 5 行裸 `#[cfg(yu_aot)]` 叠在同一个 `fn scalar` 属性位置（产生 6 个连续重复属性），`scalar` 函数因缺 `ExprRef`/`Op`/`Plan`/`VarRef`/`VarSpace` 无法编译，而调用它的 AOT 测试文件又漏了 `use super::scalar;`。

解决：
- 用 `cargo check --message-format=json` 收集所有 `cannot find (type|value|module)` 错误的符号名与文件路径，建立符号到完整路径的显式映射表，给各文件补上带 `#[cfg(yu_aot)]` 的精确 `use`；生成代码 `include!` 用到的常量/函数（如 `RUNTIME`、`ABI`、`entries`、`archive_slot`）用 `super::` 或父模块内直接可见的导入补齐。
- 恢复 `tests/vm/main.rs` 的 5 行条件导入，去重重复属性，为 AOT 测试文件添加 `use super::scalar;`。
- 修好后 AOT 测试全绿；随后进一步排查并消除了拆分时 `cargo fix` 把未导入的枚举模式 `H`/`V`/`Invert` 自动改写成绑定变量 `_H`/`_V`/`_Invert` 的隐患（**绝不能让 `cargo fix` 在编译报错未清完时自动修复未解析的标识符**——它会把未导入的常量/变体模式当成未绑定变量重命名，悄悄改变 `match` 语义）。

**教训**：
1. `include!` 宏展开文件的作用域是**调用点的模块作用域**，拆分 `include!` 所在模块时必须核查生成文件引用的全部标识符。
2. 所有 `#[cfg]` 分支（`yu_aot`、`horizon`、`backend-soft`、`backend-wgpu`、`windows`）都要纳入 CI 或本地验证矩阵。
3. 运行 `cargo fix` 前先保证 `cargo check` 无 error，修完后再扫描一次有无新增的 `_[A-Z]` 模式绑定。

---

## 4. 第二阶段：按内聚与自洽收敛 crate 与模块

第一阶段把文件行数压下来后，回头看整体结构，出现了新的问题：**过度受 300 行一刀切指标驱动**。

- 源码 `.rs` 文件数涨到 860+，平均每个文件不到 200 行；同一类型的 `impl` 被切成很多 60–100 行、只含 1–3 个方法的碎片（例如 `state/frame/` 下 12 个文件全是 `impl GfxState`）。
- 出现了纯粹为了转发而存在的 3 行 `mod xxx;` 壳文件，以及 `wgpu/plan/text/apply/layer/gpu.rs` 这样的 5 层嵌套单链路径（每层只有一个 `mod` 声明或一个函数）。
- 同时扫描全仓 `mod` 声明树，发现 **4 个源码孤儿文件和 1 个测试孤儿壳文件**——它们被拆出来后从没被任何父模块 `mod` 引用，编译器不会编译它们，也不会报任何错误（其中 `strings_table.rs`、`value.rs` 只是已存在于 `read.rs` 中的逻辑的重复副本，另有 `encode_passes/commands.rs`、`plan/build/text_pass.rs` 这样的废弃草稿文件留在磁盘上）。这属于危险的死代码污染源。

### 4.1 Crate 层面的必要性与自洽性审查

以 Rust workspace 最佳实践（每个 crate 单一内聚职责、依赖最小化、避免薄壳 crate、避免“common/platform 杂物抽屉”）逐一审视 19 个 crate，结论如下：

| Crate | 是否保留 | 理由与处理 |
| --- | --- | --- |
| `yu-diag` | 保留 | Layer 0 基础诊断类型（`Diag`/`Boundary`）。内部自带 `Int(i64)` 精度的 JSON 编码器，与 `yu-format` 的 `f64` JSON 用途不同，且让 Layer 0 不反向依赖上层格式库，属合理自包含。 |
| `yu-test-support` | 保留 | 103 行纯测试工具（`evidence!`/`repo_str!` 宏与 evidence 行解码），被 17 个 crate 作为 `dev-dependency` 引用。Rust 工作区跨 crate 共享集成测试工具的标准做法就是独立 dev-only crate，不是冗余。 |
| `yu-shader` | 保留 | 仅依赖 `naga`，不依赖任何 `yu-*` crate，负责 WGSL→GLSL 转换、deko3d 阴影/uniform 适配以及 `dksh`/`dksh-check` 两个离线 shader 工具 CLI。被自研 deko3d HAL 依赖，内聚且避免了 HAL 与离线工具逻辑分叉。 |
| `yu-aot` | **删除独立 crate** | 只有一个 46 行 `main.rs` 和 `hot.tsv`，唯一作用是调用 `yu_vm::Vm::generate_aot`。核心逻辑本就在 `yu-vm` 内。移入 `yu-vm/src/bin/aot.rs`（二进制名仍为 `yu-aot`），`hot.tsv` 移至 `yu-vm/src/bin/aot/hot.tsv`。放进 `yu-vm` 而不是 `yu-devtools` 的原因：`yu-devtools` 无条件依赖桌面 `wgpu` 与 `yu-host`，AOT 生成只需要 `yu-vm`/`yu-vfs`/`yu-format`，放在 `yu-vm` 里编译最轻、内聚最高，Switch 构建脚本里调用也不拉桌面依赖。 |
| `yu-platform` | **拆解重构为 `yu-horizon`** | 原本是个 937 行的“平台杂物抽屉”，混装了四类用途：① libnx/Horizon 系统绑定（`horizon/`：存档挂载 `SystemSave`、`RomFs`、进程级 `getrandom`/pthread/`sysconf` 链接符号）；② 纯主机光标/鼠标按钮映射 `input.rs`（253 行，只有 `yu-host` 使用）；③ 磁盘剩余空间查询 `disk.rs`（36 行 FFI，只有 `yu-engine` 启动时用）；④ plmpeg 视频播放适配器 `PlmMovieHost`（343 行，实现 `MovieHost` trait，只有 `yu-engine` 使用）。这种按“platform”标签凑在一起的模块违反单一职责原则。 |

`yu-platform` 拆解后各归其主：

- **`horizon/` OS 绑定 → 新 crate `yu-horizon`**（Layer 3）：
  - 依赖收敛到仅在 `target_os = "horizon"` 下声明的 `libc`、`getrandom`（0.2 与 0.3）——这些都是 `register_custom_getrandom!`、`sysconf`、`__wrap_pthread_create` 等进程级符号所必需的链接期存在。
  - 非 Horizon 平台编译为极小的空 crate，不携带任何依赖和代码。原来放在非 Horizon 也导出的 `commit_save_device` 空桩不再需要，因为唯一调用方 `yu-save` 本身就在 `#[cfg(target_os = "horizon")]` 函数里调用它。
- **`input.rs` → `yu-host/src/input/pointer.rs`**：
  - 光标可见性、光标形状、鼠标按键映射完全属于主机输入层，`yu-host` 是唯一直接调用方。放进 `input::pointer` 子模块，避免与 `input.rs` 已有的手柄 `wheel_button(direction: i8)` 函数同名冲突。对应测试移至 `yu-host/tests/pointer_input.rs`。
- **`PlmMovieHost` → `yu-engine/src/movie/plm.rs`（`movie::plm` 模块）**：
  - 它是内建 `MovieHost` trait 的 plmpeg 实现，唯一组装点就是 `yu-engine` 的 `build_movie_host`。移过去后 `southstar-codecs` 依赖从中间商 `yu-platform` 转由实际使用它的 `yu-engine` 直接声明（依赖声明与实际 `use` 一致，这是 Cargo 的最佳实践）。
- **`disk.rs`（`free_bytes`）→ `yu-vfs/src/disk.rs`**：
  - 最初考虑放进 `yu-save/src/fs.rs` 或 `yu-engine`，但发现 `yu-save` 和 `yu-engine` 都声明了 `#![forbid(unsafe_code)]`，为 36 行 `libc::statvfs` / `GetDiskFreeSpaceExW` 打破安全约束很不值，也不能为了它给这两个大 crate 塞入 `libc`/`windows-sys` 依赖。
  - 它的实际用途是给 `yu-vm` 的 `DISKFREE` 脚本扩展指令提供存档所在文件系统的可用空间（`boot/run.rs` 注入 `BootConfig::disk_free_bytes`）。`yu-vfs` 本身就是文件系统/目录源抽象 crate 且不禁止 unsafe，放入 `yu-vfs::disk::free_bytes` 最自洽。这样 `yu-engine` 彻底不再依赖任何 OS 平台 crate。

**层级结果**：crate 总数从 19 个减为 **18 个**（删掉 `yu-aot` 和 `yu-platform`，新增内聚的 `yu-horizon`，净减 1 个，职责全部收敛）。`yu-engine` 直接依赖列表中也去掉了 `yu-platform`。

### 4.2 调整行数约束：从 300 一刀切到 450 / 500

项目原有 `MAX_LINES = 300` 对源码和测试一刀切。经过第二阶段分析，300 行对 Rust 来说偏严：一个中等复杂度的 trait impl 或状态机 handler 往往自然就有 250–400 行，强行卡在 300 会逼着开发者把一个 `impl Type` 按行剪成三四个文件、或造出一堆纯转发壳模块。

调整为：
- `src/` 下手写 `.rs` 文件上限 **450 行**
- `tests/` 下 `.rs` 文件上限 **500 行**
- 行数豁免 `LINE_EXEMPT` 缩到 **3 项**，且必须是精确文件路径（不能用 `startswith` 前缀匹配，否则同名前缀文件会被误豁免）：
  1. `{{SECRET_...}}/src/ffi.rs`：bindgen 自动生成的 deko3d 绑定（重新生成而非手工维护）
  2. `{{SECRET_...}}/src/command/encoder.rs`：单个 `hal::CommandEncoder` 外部 trait 的完整实现（Rust trait 实现块必须在同一个 `impl` 块内给出全部必需方法）
  3. `yu-model/src/sysvar_abi/decls.rs`：静态 sysvar ABI 表数据

最终非豁免源码最大只有 **435 行**，测试最大 **300 行**（所有文件均未超新上限），完全消除了几千行或上千行的巨型文件。

### 4.3 回合并“为拆分而拆分”的碎片模块

在放宽到 450/500 的同时，把之前纯粹因为 300 行限制或机械拆分而切散的高内聚单元合并回去。合并遵循严格原则：

- **合并对象**：同一个 `impl Type` 被剪开的片段、同一阶段的一条处理流水线、互逆的编解码对（`encode`/`decode`）、被切成 `apply -> layer -> gpu` 单链的纯转发目录。
- **保留对象**：有明确领域含义的命名空间聚合模块（如 `handlers/control.rs` 聚合条件/循环/跳转指令族、`state/frame/` 按 build/order/collect/emit 划分的职责子模块），即使其中文件只有 100 行也不强行合并——因为它们确实是不同职责。
- **消除无意义转发函数**：例如 `handlers/variables/array.rs` 里的 `resize_1d` 只是 `self.store.resize_1d(var, new_len)?; Ok(())` 的空壳转发（`if new_len == 0 { resize_1d(var, 0) }` 与直接传 `new_len` 完全等价），删掉这层间接包装让调用点直接调 `self.store`。
- **消除重复函数**：`encode_passes/pass.rs` 与 `pass/commands.rs` 各自复制了一份逐字相同的 `resolve_view_in`，合并时去重。

具体完成的合并与拍平：

1. `wgpu/text_gpu.rs` 吸收 `text_gpu/build.rs` 和 `text_gpu/encode.rs`（`TextGpuRenderer` 的构造/缓存淘汰与编码本来就是一体的 `impl`，合并后约 390 行）。
2. `wgpu/render.rs` 吸收 `render/frame.rs`（帧渲染入口与内部帧渲染流程），`render/encode.rs` 合并 `encode_passes` + `pass.rs` + `pass/commands.rs` + `encode_scale.rs`（同一渲染编码流水线的 `impl WgpuRenderer`，合并后约 420 行），删掉 `encode_passes/` 和 `pass/` 多余目录层级。
3. `wgpu/plan/text.rs` 吸收 `text/apply.rs` 的 `apply_text` 入口函数，把原来 5 层的 `text/apply/layer.rs` 和 `text/apply/layer/gpu.rs` 拍平为平级的 `text/layer.rs`（单层文本绘制）与 `text/layer_gpu.rs`（GPU 文本路径），彻底消除深目录单链。
4. `vm/plan/compile/variable/{declare,let_assign,varinfo}.rs` 合并回 `compile/variable.rs`（变量声明、赋值、变量信息编译本属一组操作，合并后约 330 行），消除 `compile/variable.rs` 只有 3 行 `mod` 声明的空壳状态。
5. `yu-format` 的 `codec/{decode,encode}.rs` 合回 `codec.rs`（336 行），`Codec` 字符编解码逻辑集中在一处（保留 `codec/auto.rs` 自动探测模块）。
6. `yu-vm` 的 `scriptpos/{decode,encode,reader}.rs` 合并为单个自包含的 `scriptpos.rs`（约 350 行），消除编码、解码、十六进制字节辅助函数三地分散。

---

## 5. 新增的防退化门禁

仅靠口头约定很容易在后续拆分中复发，因此把发现的问题固化到了脚本里：

### 5.1 `tools/check_rust_layout.py`

- **行数限制**：`MAX_SRC_LINES = 450`、`MAX_TEST_LINES = 500`，按文件是否位于 `/tests/` 下应用对应阈值。
- **精确路径豁免**：`LINE_EXEMPT` 改为 `frozenset` 精确匹配 `rel`（杜绝 `startswith` 把前缀相同的其它文件一并豁免），删除已清空的 `TEST_EXEMPT` 和 `TEST_LINE_EXEMPT`。
- **测试位置检查**：除 `#[test]` / `#[cfg(test)]` 外，同时检查 `mod tests`（含 `mod tests;` 声明），并禁止 `src/` 下任何名为 `tests` 的子目录（除非 `yu-test-support` 的 `test_evidence.rs`）。
- **孤儿文件检测（新增）**：解析每个 crate `src/` 的模块树（从 `lib.rs`、`main.rs`、`src/bin/*.rs` 以及 `src/bin/*/main.rs` 出发，跟踪 `mod name;` 与 `#[path = "..."]` 声明，正确区分 `foo.rs` 对应 `foo/` 子目录和 `mod.rs` 对应同级目录），凡是存在但**不能从任何 crate 根模块声明链到达的 `.rs` 文件**，一律报错 `orphaned module not declared by any parent mod`。测试目录 `tests/` 同样以每个测试 crate 根（`tests/*.rs` 与 `tests/*/main.rs`）做相同检测。这一规则直接防止了本次发现的“拆出来的文件忘了 `mod` 声明、留在磁盘上成为不被编译的僵尸代码”。
- **证据路径检查**：保留非 `yu-test-support` 的 `src/` 文件不得出现 `"reverse/evidence"` 字符串的约束（防止生产二进制嵌入测试证据文件路径）。

### 5.2 `tools/check_crate_layers.py`

- 改为直接读取根 `Cargo.toml` 的 `workspace.members` 作为 crate 清单（不再假设 `crates/` 下所有目录都是成员，能准确识别幽灵目录或未加入 workspace 的目录）。
- 检查每个成员的 `package.name` 都在 `LAYERS` 表中有层级分配，且 `LAYERS` 中没有已不存在的 crate（删除 crate 后忘记清理层表会立即失败）。
- 依赖解析支持**目标特定依赖**（`[target.'cfg(...)'.dependencies]`）、**依赖别名**（`foo = { package = "yu-..." }`）和 **`path` 依赖解析**（按相对路径解析到真实成员 crate，而不只是看依赖键名是否以 `yu-` 开头）。这保证了之前 `{{SECRET_...}}` 这类特殊包名或改别名时不会被漏检。
- `LAYERS` 表更新为收敛后的 18 个 crate：
  - Layer 0：`yu-diag`、`yu-test-support`
  - Layer 1：`yu-format`、`yu-font`、`yu-shader`
  - Layer 2：`yu-model`、`yu-vfs`
  - Layer 3：`yu-horizon`、`yu-sound`、`yu-backend-deko3d`
  - Layer 4：`yu-vm`、`yu-gfx`
  - Layer 5：`yu-save`、`yu-render`
  - Layer 6：`yu-engine`
  - Layer 7：`yu-host`
  - Layer 8：`yu-translate`、`yu-devtools`

### 5.3 Pre-commit 与仓库配置

`.pre-commit-config.yaml` 原本已配置了 `cargo fmt --all --check`、`check_rust_layout.py`、`check_crate_layers.py` 和翻译契约检查，本轮提交时全部在本地真实运行并通过。提交时严格只暂存代码与脚本文件（`git add -A crates/ tools/... Cargo.toml Cargo.lock`），不触碰并行修改中的 `docs/` 其他文档和 `.vscode/settings.json`。

---

## 6. 最终结构与量化结果

### 6.1 模块与目录规范（最终约定）

1. **模块文件用 `foo.rs` + `foo/` 子目录，不用 `mod.rs`**（Cargo 集成测试目录的 `main.rs` 除外；`yu-devtools/tests/common/mod.rs` 是 Cargo 不自动编译非 `main.rs` 子目录的惯例，可保留）。原先残留的 `shaders/mod.rs` 改为 `wgpu/shaders.rs`（内部 `include_str!("shaders/...")` 引用 `.wgsl` 资源），`perf/{checks,scenario,report}/mod.rs` 改为同名 `foo.rs`。
2. **父模块承担门面与类型归属**：定义本模块的核心类型或 `pub use` 子模块公共项；兄弟模块只共享 `pub(super)`/`pub(crate)` 可见性需要的接口，不通过父模块的私有 `use` 列表隐式传参。
3. **不写解释自己代码的注释**（遵循项目 `AGENTS.md`）：只靠清晰的命名、类型和模块结构表达意图；仅外部系统约束（如 deko3d ABI、bindgen、外部 trait 限制）保留必要说明。
4. **无 glob `use`**：源码中清除 `use super::*`、`use crate::*`，普通业务代码也尽量不用 `use module::*`（枚举变体匹配 `use ExprOp::*`、bindgen `ffi::*` 这类少量惯用场景保留）。
5. **测试三不原则**：
   - 不放进 `src/`；
   - 不 import 其它 `*_tests` 模块；
   - 不让一个测试函数膨胀成数百行不可读的步骤流水账（超长生成器按连续语义块拆成具名子函数，严格保持语句执行顺序与随机数消费顺序）。

### 6.2 前后指标对比

| 指标 | 重构前基线 `be4ff453` | 最终（第二阶段后） |
| --- | --- | --- |
| Workspace crate 数 | 19（含薄壳 `yu-aot`、杂物抽屉 `yu-platform`） | **18**（收敛出纯 OS 绑定的 `yu-horizon`） |
| `src/` 非豁免最大文件行数 | 1056（另有 776/641/638 等多处超 500） | **435** |
| 超过 500 行的非豁免源码文件 | 10 | **0** |
| 测试最大文件行数 | 912（另有多个 360–495 行） | **300** |
| `src/` 中的测试代码 | 2 处（`#[test]`/`#[cfg(test)]`） | **0** |
| 行数豁免项数量 | ~30 项 | **3 项**（全部为外部约束） |
| 源码 `use super::*` | 遍布各 crate | **0** |
| 测试跨 `*_tests.rs` import | 32 处（含双向互引） | **0** |
| 孤儿 `.rs` 文件（无 `mod` 声明挂载） | 拆分过程中产生 5 个 | **0**（且有脚本硬门禁） |

---

## 7. 验证清单（最终代码全部实跑通过）

每次提交前按此顺序完整执行，任何一步失败都不进入提交：

1. **格式与仓库门禁**
   ```bash
   cargo fmt --all --check
   python3 tools/check_rust_layout.py
   python3 tools/check_crate_layers.py
   ```
2. **全工作区编译检查（含所有测试目标，0 警告）**
   ```bash
   cargo check --workspace --all-targets --locked
   ```
3. **全工作区测试（`--no-fail-fast` 跑完所有套件，包括约 3.5 分钟的 10,000 种子渲染矩阵压测 `matrix::cold_sheet::stateful_sequences`）**
   ```bash
   cargo test --workspace --tests --locked --no-fail-fast
   ```
4. **渲染后端 feature 独立验证**
   ```bash
   cargo check -p yu-render --all-targets
   cargo check -p yu-render --features backend-soft --all-targets
   cargo check -p yu-render --features backend-soft,backend-wgpu --all-targets
   ```
5. **AOT 生成与开启 `cfg(yu_aot)` 的测试**
   ```bash
   cargo run --locked -p yu-vm --bin yu-aot -- game target/yu-native.rs
   YU_AOT_RS="$PWD/target/yu-native.rs" cargo test --locked -p yu-vm --tests
   ```
6. **Switch（Horizon）交叉编译（在 Docker `euphoria-switch-devkit` 容器内，覆盖默认与真机 `--no-default-features` + AOT）**
   ```bash
   cargo check --locked --workspace --target "$TARGET_SPEC" $BUILD_STD
   YU_AOT_RS=/work/target/yu-native.rs cargo check --locked -p yu-host --bin euphoria-switch --no-default-features $BUILD_STD
   ```

---

## 8. 经验教训总结（供后续重构参考）

1. **行数上限是手段，不是目的**。把几千行巨文件拆到几百行非常必要，但把上限压到不切实际的 300 行，会逼得执行者把一个语义内聚的 `impl` 或 `match` 按行剪碎。更合理的方式是“上限防巨兽（450/500）+ 职责内聚审查 + 依赖方向门禁”。
2. **警惕“假拆分”**：用 `use super::*` 把代码剪到另一个文件，耦合一点没减少；真正的拆分应该伴随着显式的输入参数、清晰的 `pub`/`pub(super)` 接口和明确的模块归属。
3. **配置矩阵必须全覆盖**：Rust 的 `feature` 合并、`cfg(target_os)`、`cfg(test)`（仅对单元测试生效）和项目自定义 `cfg(yu_aot)` 会让大量代码在默认 `cargo test --workspace` 中根本不被编译。拆分完成后一定要单独跑无 feature 编译、AOT 编译和 Switch 交叉编译。
4. **慎用自动修复工具处理未解析符号**：在 `match` 模式还有未导入枚举变体时跑 `cargo fix`，编译器建议可能把常量模式改成 `_Foo` 变量绑定而不报错，造成静默逻辑改变。永远先修完编译错误，再跑 `cargo fix` 清理未用 import，最后跑测试验证行为。
5. **拆完必查孤儿文件与重复实现**：Rust 编译器不会为“存在但没被 `mod` 引用”的文件报错，拆分时产生的重复副本或漏挂 `mod` 的文件会悄悄躺在仓库里。通过脚本从 crate 根遍历 `mod` 声明树，可以一次性抓出所有僵尸模块。
6. **crate 边界看内聚与真实依赖**：不要建 40 行代码的薄壳 CLI crate（用所属核心库的 `src/bin/`）；不要建什么都能往里塞的 `platform`/`common` crate（把纯逻辑放回调用方所在的领域 crate，把真正的 OS 系统调用收敛到唯一的 OS crate，让上层安全 crate 保持 `#![forbid(unsafe_code)]` 且不背无关依赖）；共享测试夹具放进 dev-only 支撑 crate 或 `tests/` 下的 `support.rs`。
