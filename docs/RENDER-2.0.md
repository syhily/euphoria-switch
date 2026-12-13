# Switch 2.0.0 · 管线与技术验收

[GOAL-2.0.md](GOAL-2.0.md) 管理队列与状态。本文只保留设计约束、验收定义、复现入口及最近证据。早期测量和专项记录见 `git show a513d99:docs/RENDER-2.0.md`。路径相对 `engine/crates/`。

## 表面协议（X1、X6）

按 [Goal 执行队列](GOAL-2.0.md#执行队列) 迁移。`SurfaceEdit` 描述操作，`FrozenVersion` 绑定所有者与结果，`FrozenSurface` 承载可恢复内容，`Composite` 固定有序输入。依赖只指向命令执行前的版本；禁止按图层名回查和按帧展开历史。

```text
CGACT / COPY → 冻结输入和参数 → 发布逻辑版本 → 按读者及成本选择物理执行
                                               ├─ 无读者：延迟，完全覆盖后可丢弃
                                               ├─ 小操作：实测合适时直接 CPU 计算
                                               └─ 大表面：GPU 合并编码、批量提交
```

1. **解析一次**：路径映射生存代和当前版本。把图片、纯色、裁剪、文字、组、屏幕解析为冻结输入。资源键、图层名和纹理 ID 不能代表像素版本。FILE 重绑和同名重建隔离新旧代。
2. **先读后写**：命令确定输入、顺序、裁剪、采样、显示尺寸和透明边界。COPY/COPY2 持有当时版本；自读写、遮罩与转场先冻结所有输入。组和屏幕固定有序子层及合成参数，区分上一帧和命令位置。延迟工作只引用已固定的版本。
3. **写入一次**：普通字体负责布局和栅格化，位图负责取格和增益。`GfxState::draw_pixels` 把 RGBA 切片及宽高交给绘制函数。`SurfaceEdit::Draw` 与其他操作经 `update_surface` 校验、写时复制和发布；独占且顺序安全时复用。图层 Alpha、混合与采样由对应操作决定。失败保留旧版本并报告命令与依赖。
4. **按需提交**：软渲染与 GPU 消费相同版本，帧末合成可见层；隐藏写入和读回独立于可见性。GPU 可以批量编码，仅在同步查询、捕获、保存时等待目标依赖。逻辑画布、有效矩形和物理像素存储分别计量。
5. **按引用释放**：CGEND 立即解除路径和子树所有权。快照、组、文字、待提交命令、保存读回和在途 GPU 工作分别持有引用。最后一个读者释放且 GPU 完成后才入池。按代际清理，缓存淘汰独立于销毁。

H1–H4 为迁移硬门槛：已迁移操作入旧日志及重放 0（含隐藏、帧复用和重试）；冻结后重新查询当前源 0；保存捕获整帧软件重建 0；逐项核销 `push_copy_log`、`push_image_log`、`replay_snapshot` 等最后读者，删除废生产者、索引和缓存。每个操作一个权威写入路径。未迁移的依赖、延迟文字、复杂合成和整帧回退仍需核销。

### 执行与回收约束

- 一个逻辑图层只有一个当前内容版本，读者可同时持有多个旧版本。版本发布不要求新建纹理。命令只记录必要的有序输入与操作；先按本地版本号向祖先传播失效，缓存静态子树，复杂子层单独求值并在原 Z 位合入。移动指针或悬停时核对重算子树数、缓存命中及全量哈希次数。
- 执行时消除无读者且完全被覆盖的写入，结果共享；完成后断开不再需要的依赖，限制依赖深度、在途资源与缓存字节。禁止逐命令提交、普通图像操作整纹理读回、CPU/GPU 反复搬运或每步分配大幅 RGBA。CGINFO 像素查询、同 tick SAVE、缩略图、截图及其他 CPU 可观察结果是屏障，只完成目标依赖。
- **可恢复性 P0（DIV-GFX-097）**：每个有效版本必须持有不可变 CPU 像素、受保护的 GPU 资源、固定代际且可重载的原始数据或完整不可变依赖之一。仅存名字、ID 或可变缓存无效；无法保证时须在依赖失效前实体化。必测隐藏立绘 COPY2 后分别 CGEND、源重建、图片驱逐、GPU 复用再 TRANSITION，以及数千帧后读和同帧 SAVE。立绘消失、Alpha 异常、串色和旧版丢失均为 0。
- **入池 P0**：按资源代际和提交序号关联创建、持有、最后使用、提交、完成、释放、入池、再分配。逻辑持有者、冻结读者、待执行依赖和待读回均归零，且 GPU 已完成才可复用。可见性、删除或引用计数单独均不足。X2 另列内容版本、CPU 像素和 GPU 内存。
- 文字与图像共用像素顺序。不得按上次绘制类型分支或按全历史文字去重。软件渲染器只在迁移期间提供尚未替代的能力及对照；功能、捕获、存档、平台兼容和独立像素均通过后，删除对应软件重建、历史重放、重复状态和操作。保留独立测试参考，GPU 迁移按正确性、端到端收益和维护成本评估。

## 原版语义证据

[Issue 14 原作者回复](https://github.com/NotFaceGUI/yuris-kernel/issues/14#issuecomment-7669764335) 转述的反汇编/跟踪：`FUN_0042f809` 尾部写图层表面；COPY2 命令期写入且同 tick SAVE 可读；`FUN_004056b8`（调用点 `0x42e22f`）在 CGACT[TEXT] 执行时绘制字形。逐项标注证据来源：原版反汇编/跟踪、原版差分、游戏回放、独立参考、实现推断。独立模型只能验证当前假设，例如普通混合 Alpha 平方仍需原版证据。六项均保留外部差分，记录版本、输入、命令位置、预期和首差：

| 问题 | 当前模型与证据 | 原版待核实 |
|---|---|---|
| SIZE2 Alias | 创建时冻结（独立参考） | 等尺寸和异尺寸是否别名、后写可见性 |
| COPY2 Ordering | 命令位置冻结（原作者跟踪、回放） | 同帧修改、销毁及 SAVE 的完整顺序 |
| MERGE Read Order | 先读源和目标旧版本（独立参考） | 重叠自合成、两模式整数舍入与 Alpha |
| Text Base Retention | 同表面顺序写（原作者反汇编、VM 回放） | GDI 字进、位图及混合布局、跨层保留 |
| Thumbnail Timing | 复制命令位置取样（游戏回放） | 原版菜单时序和缩略图采样位置 |
| CGACT Allocation | 版本与物理分配分离（实现推断） | 原版指针变化、分配与复用 |

## 图像操作 × 表面来源

矩＝参数化独立像素；例＝专项或局部组合；待＝待核实并补齐；—＝提议排除，需原版确认。矩阵记录已验子集，E3b 单列全部条件组合。图片默认驻留，纯色默认已填充；文字包括已实体化替换文字和位图字形。组及屏幕列覆盖纯色、原尺寸驻留图片、完整冻结副本、裁剪图片、紧凑字格与嵌套组；屏幕另验裁剪纯色。限整数平移、原尺寸仿射翻转及整数倍缩放；旋转、分数位置和其他效果字段仍回退。已分别验证最近邻与双线性采样；已实体化普通文字和位图文字、同尺寸普通图层转场已接入组/屏幕合成输入。层 Alpha 已验屏幕图片、纯色和组/屏幕嵌套子组。已验固定管线加法、减法、乘法、滤色、变亮、变暗、排除及普通混合；着色器专用路径仍独立处理。SAVE 指保存前捕获。

| 操作 | 图片 | 纯色 | COPY | 裁剪 | 文字 | 组 | 屏幕 |
|---|---|---|---|---|---|---|---|
| COPY / COPY2 | 矩 | 矩 | 矩 | 矩 | 例 | 例 | 例 |
| RECTPAINT 系列 | 矩 | 矩 | 矩 | 矩 | 例 | — | 待 |
| HORIZONTAL | 矩 | 矩 | 矩 | 矩 | 例 | — | 例 |
| VERTICAL | 矩 | 矩 | 矩 | 矩 | 例 | — | 例 |
| REVERSE | 矩 | 矩 | 矩 | 矩 | 例 | — | 例 |
| SIZE / SIZE2 | 矩 | 矩 | 矩 | 矩 | 例 | — | 例 |
| MERGE / MERGE2 | 矩 | 矩 | 矩 | 矩 | 例 | 例 | 例 |
| MASK（同尺寸 MID） | 矩 | 矩 | 矩 | 矩 | 例 | 例 | 例 |
| TRANSITION | 例 | 待 | 待 | 待 | 待 | 待 | 待 |
| SAVE | 矩 | 矩 | 矩 | 矩 | 例 | 例 | 例 |

### 正确性与验证（C1–C3、E1–E8）

- C1/E3：通过真实 CG、CGACT、CGEND 交错多次 COPY/COPY2、连续裁剪、自拷贝、共享改写、同名重建。每步检查捕获像素、存在、显隐、属性及 CGINFO。E3a 基础 23 类有序双/三事件 529/12,167，随新增操作扩展合法前置条件和缺失列表。E3b 穷举来源 × 同/跨帧 × 显隐 × 独占/共享 × 实体/延迟 × 源存在/销毁/重建 × 渲染前后读 × 池复用，列出合法性与跳过原因。
- C2/E4：3×3、4×4、7×5 异色异 Alpha。枚举通道极值、非对称色、透明非零 RGB，Alpha 0/1/2/63/64/127/128/129/254/255/256，坐标 -1/0/1/末像素/边界/越界。验证双翻转、双反色、180°、重复填充、只改 Alpha、跨层文字、混合模式、重叠合并、最近邻/双线性、遮罩转场首中末、影片槽、分辨率切换和复用串色。软/GPU 分别与独立预期比较，逐项声明采样容差。
- C3：同帧保存、隐藏目标、分配失败重试、载入重置和旧副本。`save_roundtrip` 核对 DNO 3 的 112×84 BGRA 缩略图与保存画面的 1024×768 冻结版本，独立 64:7 像素中心双线性，RGB 仅精确半整数允许相邻舍入，Alpha=255；核对槽位、解压、剧情位置、文字和续跑。
- E1/E2：每次提交固定 `[0,10000)`；每轮迁移至少 50,000 个新种子；快速 1,000、深度 1,000,000、发布 10,000,000。`target/render-campaigns/` 或持久化 `YU_MATRIX_DIR` 加锁预留区间，中断不复用。记录生成器摘要、Git、后端、区间、命令/帧/序列、覆盖及首错；仅 `status=passed` 算通过。每个新增来源同步扩展独立模型、专项、随机和合法缩减；真实后续消费零命中即失败。首错保留帧、步骤、图层代、首差像素和最小序列。补独立于生成器的永久案例库，核准后自动回归。
- E5/E6：有限深度搜索按属性、像素、代际引用图、所有权、待执行和 GPU 在途/完成/复用全状态判等。哈希命中复核完整状态，信息不足保留路径。低频及未命中组合加权，保留无偏探索；脱敏实际轨迹变异顺序、裁剪、帧、共享和销毁时机，记录来源及权重。
- E7：短 10–50、中 100–1,000、长 10,000–100,000、持续数百万命令。长测同一引擎与渲染器，跨千帧持有副本，检查重建、日志、缓存、内存和池复用。`matrix::soak` 20 个采样点，末尾等待并再提交静态帧；在途清零、池 ≤4 张，第 6–10 和最后 5 次中位数对照，表面、物理纹理、字节、所有者和冻结数不增长；RSS 增量上限取 5% 与 4 MiB 较大者。E7b 另验真实游戏及 Switch 数小时。
- E8：原版确认支持的矩阵、合法双操作和三操作类别各 100%；属性及永久案例全过；静态帧差异、非预期跳过/不支持、冻结违规、已迁移重放、独立像素差异均为 0，长测无异常增长。Windows 微脚本对比 RGBA、CGINFO、属性，核对颜色编码、COPY 属性、混合、遮罩、组序。固定时钟、输入及帧号对照人工核准截图：标题动画、设置各页和重开、菜单、剧情与精灵、存读档弹窗、CG 鉴赏、转场和销毁。自动出差异报告，逐一解释，基准更新需人工核准。

## 资源、AOT 与平台

- X2–X4/L：两组各 20 轮（设置开关；菜单、存读档与 CG 鉴赏），比较第 6–10 与 16–20 轮退出中位数。逻辑节点、实体层、冻结、所有者、在途、池、唯一物理分配数量/字节、高水位、缓存和 RSS 分列。未释放代、孤立表面、无读者冻结版本增长为 0；物理分配和池受预算约束。RSS 增长 >5% 或连涨 5 轮须定位复测。记录最后使用与完成序号，提前入池/复用、串色、无驱逐或换代时同键重复解码/上传均为 0。按键、代际和原因解释驱逐与重传，验证低内存恢复。
- X3/L1（原作者 DIV-GFX-016/102）：缺失层且无 FILE/RID 时以 **A 是否出现** 判定。仅 ID 或只带 E/X/Y/MODE 不创建；带 A（含 0、E+A）创建逻辑 1×1 空白层。首次退出 9,600 个 `A=0`、96 个 `E=0,A=0` 保留路径、父子、生存代、创建序号和 E/A，按需升级。核对 CGINFO、相对赋值、Z 序、命中和实体化率。批量删除去重、合并引用与文字清理及排序失效；读写和重建为屏障。验证父子重复删除、旧副本和同帧新代。
- R5/L3：构建期提取场景/菜单资源集、热点顺序、下一场景提示、尺寸及透明区域。运行时索引路径、异步读取、后台解码、首用前预热、预算上传、缓存高复用资源。分列首次读取/解码/上传、重复解码/上传、驱逐、临时分配和离开重进抖动。平台格式、压缩和大规模预处理按收益候选；有损转换另验画面和像素查询。
- A8/L0：按启动初始化、设置打开/关闭/重开、文字剧情、菜单按钮、动画转场、大立绘首现、存读档、CG 鉴赏分报 VM 自耗、原生分派、图形宿主、变量、I/O、解码、上传、表面操作、GPU 编码/执行、同步与呈现。区分逻辑数、原生调用数和端到端帧时间；微基准、分派降幅或单次最佳值不能外推全游戏。A2 另报首载、解码、校验、安装、首次进入剧情及 ABI/脚本/翻译变化时的失效。
- C4/X5：Switch AArch64 生成期编译。正常脚本 100% AOT（原生、预编译归档 IR、绑定运行时），generic/unbound/运行时重新 lower 均为 0。缺包、损坏和不兼容有诊断及安全回退。分报原生动态占比、逻辑命令、块/链、宿主调用和预算；与 `--unfused`、`--pump-cap 200000` 及两者组合对照 PC、变量、循环栈、返回值、翻译、事件、错误位置、等待和调度。融合、GOSUB、失败和恢复的成功前缀只执行一次。`--native-profile` 开关等价，关闭时无额外分配。
- 性能：同 RomFS 和译文摘要、GPU、fast、固定时钟 `2026-11-12T12:34:20` 和输入，串行旧新新旧旧新。首对四场景含预热和截图，后两对设置双场景。每轮取 open-0/1、config-0/1/2 五个 max_ms 最大值，再取三轮中位数。保留所有样本，禁止相加异帧峰值。最低线：原生动态 ≥70%，初始化较 `1.1.0` (`c145a33`) 降低 ≥50%。单列首开、重开、退出和分阶段耗时。建议值待确认：原生 ≥95%、间接分派降 ≥70%、初始化/首次退出/再次退出 ≤30/25/35 ms；整体倍数须定义分母。
- S1：按 [DEVELOPMENT](DEVELOPMENT.md#checks)、[BUILD](BUILD.md)、[SHADER-SMOKE](SHADER-SMOKE.md) 验证默认和 AOT 工作区、相关 ignored、同包回放、ARM64 ELF、NSO、NPDM、NACP、归档、着色器清单、NSP 容器与哈希。记录 Switch 机型、构建、输入、冷启、帧分布、设置与转场 P95/P99、指针先慢后快和点击延迟、deko3d 同步、代码体积/指令缓存、内存、睡眠唤醒、长时稳定及存读档。

## 常用复现入口

在 `engine/` 串行执行；AOT 使用与 RomFS、脚本和翻译匹配的 `YU_AOT_RS`，变更后重新生成。单种子失败件在 `target/render-failures/`，`YU_MATRIX_GPU=1` 加 GPU 对照。探索级别 `quick/incremental/deep/release`。

```sh
cargo fmt --all --check && cargo check --workspace --all-targets --locked
cargo test --profile fast --locked -p yu-engine -p yu-gfx -p yu-render --lib -- --test-threads=1
cargo test --profile fast --locked -p yu-engine --lib matrix::gpu_command_oracle -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-render --features backend-soft,backend-wgpu --lib -- --ignored --test-threads=1
YU_MATRIX_TIER=incremental cargo test --profile fast --locked -p yu-engine --lib matrix::campaign::explore -- --ignored --nocapture
YU_MATRIX_SEED=42 cargo test --profile fast --locked -p yu-engine --lib matrix::replay_seed -- --ignored --nocapture
cargo test --profile fast --locked -p yu-engine --lib matrix::exhaustive -- --include-ignored --test-threads=1
YU_MATRIX_CYCLES=200000 cargo test --profile fast --locked -p yu-engine --lib matrix::soak::continuous -- --ignored --test-threads=1
YU_MATRIX_GPU=1 YU_MATRIX_CYCLES=9500 cargo test --profile fast --locked -p yu-engine --lib matrix::soak::continuous -- --ignored --test-threads=1
export YU_AOT_RS="$PWD/../target/aot2/g010/span.rs"
YU_SMOKE_GAME=target/nsp/romfs/game cargo test --profile fast --locked -p yu-host-switch --test save_roundtrip -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-host-switch --test resource_lifecycle -- --ignored --nocapture --test-threads=1
cargo build --profile fast --locked -p yu-host-switch --bin euphoria-perf
cd ..
out=$(mktemp -d target/aot2/replay.XXXXXX)
target/fast/euphoria-perf target/nsp/romfs/game --gpu --scenario title-config,menu-config,s139-sprites,hover-buttons --shots --out "$out"
```

## 最近验收

- G034：核查确认 `layer.clip` 没有脚本生产者且渲染器无对应实现；同尺寸 MID 已由 `update_surface` 在命令期执行，因此不新增未证实路径。`simple_transitions_freeze_at_command_position` 原报 History(1)，现冻结普通图层的源、遮罩、T/TA 与混合参数，按 256 级遮罩覆盖执行，完成后释放两端输入。软/GPU 快照各验 24 组首/中/末帧、TA=2/64、组/屏幕、跨帧及源/遮罩销毁。组转场、异尺寸、历史遮罩变换与复杂效果仍回退。
- 工作区格式及全目标、三库 356 测、GPU 矩阵/延迟/隐藏裁剪 3 测、渲染 GPU 7 测通过。固定 10,000 组 3,759,899 条命令，增量 `[1610000,1660000)` 50,000 组 18,796,998 条；转场组与屏幕两来源 × 十类消费每格至少 947 / 4,905 次。矩阵历史构造、重放、跳过、不支持和独立像素差异均为 0。报告 `target/render-campaigns/{fixed-0-10000-1797169993709724000,incremental-1610000-1660000-1797170065145062000}.tsv`。
- AOT `save_roundtrip` 通过，核对命令位置冻结版、磁盘缩略图、重启读档及续跑。`target/aot2/g034.vFDiUl/report.json` 对照 `g033.YvJbtT` 四场景 39 步，脚本计数、帧号、VARACT、审计、诊断和精灵 PNG 一致，critical=0；两轮各有 18 条突发帧、5 条命令密集告警。菜单/悬停预热后半段 p50 为前半段 1.65×，留 L0 复测。此前证据见 `git show 5ca38c4:docs/RENDER-2.0.md`。
