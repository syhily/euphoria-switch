# Switch 2.0.0 · 管线与技术验收

[GOAL-2.0.md](GOAL-2.0.md) 管理队列与状态。本文只保留设计约束、验收定义、复现入口及最近证据。早期测量和专项记录见 `git show a513d99:docs/RENDER-2.0.md`。路径相对 `engine/crates/`。

## 表面协议（X1、X6）

G022 起按 [Goal 执行队列](GOAL-2.0.md#执行队列) 推进。每次迁移同步交付受影响来源的独立像素、属性、随机消费、版本释放和旧路径清理证据。架构收口后统一执行 E8 全矩阵、长期压力与平台验收。

```text
字体栅格化 / 位图字格 → 像素绘制接口 ┐
图像操作 → 读取输入版本与参数 ────────┴→ 可写表面 → 发布版本 → 帧末合成 / 指定读回
```

1. **解析一次**：路径映射生存代和当前版本。把图片、纯色、裁剪、文字、组、屏幕解析为冻结输入。资源键、图层名和纹理 ID 不能代表像素版本。FILE 重绑和同名重建隔离新旧代。
2. **先读后写**：命令确定输入、顺序、裁剪、采样、显示尺寸和透明边界。COPY/COPY2 持有当时版本；自读写、遮罩与转场先冻结所有输入。组和屏幕固定有序子层及合成参数，区分上一帧和命令位置。延迟工作只引用已固定的版本。
3. **写入一次**：普通字体负责布局和栅格化，位图负责取格和增益。`GfxState::draw_pixels` 把 RGBA 切片及宽高交给绘制函数。`SurfaceEdit::Draw` 与其他操作经 `update_surface` 校验、写时复制和发布；独占且顺序安全时复用。图层 Alpha、混合与采样由对应操作决定。失败保留旧版本并报告命令与依赖。
4. **按需提交**：软渲染与 GPU 消费相同版本，帧末合成可见层；隐藏写入和读回独立于可见性。GPU 可以批量编码，仅在同步查询、捕获、保存时等待目标依赖。逻辑画布、有效矩形和物理像素存储分别计量。
5. **按引用释放**：CGEND 立即解除路径和子树所有权。快照、组、文字、待提交命令、保存读回和在途 GPU 工作分别持有引用。最后一个读者释放且 GPU 完成后才入池。按代际清理，缓存淘汰独立于销毁。

H1–H4 为迁移硬门槛：已迁移操作入旧日志及重放 0（含隐藏、帧复用和重试）；冻结后重新查询当前源 0；保存捕获整帧软件重建 0；逐项核销 `push_copy_log`、`push_image_log`、`replay_snapshot` 等最后读者，删除废生产者、索引和缓存。每个操作一个权威写入路径。未迁移的依赖、延迟文字、复杂合成和整帧回退仍需核销。

## 图像操作 × 表面来源

矩＝参数化独立像素；例＝专项或局部组合；待＝待核实并补齐；—＝提议排除，需原版确认。矩阵记录已验子集，E3b 单列全部条件组合。图片默认驻留，纯色默认已填充；文字包括已实体化替换文字和位图字形。组及屏幕列覆盖纯色、原尺寸驻留图片与完整冻结副本，限普通混合、整数平移和满层 Alpha。SAVE 指保存前捕获。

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
- 首次退出新增 9,600 个 `A=0`、96 个 `E=0,A=0` 空 FILE 叶。轻量占位保留路径、父子、代际、序号、默认尺寸和 E/A。核对 CGINFO、相对赋值、Z 序、命中和实体化率。批量删除去重、合并引用与文字清理及排序失效；读写和重建为屏障。验证父子重复删除、旧副本和同帧新代。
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

- G024：普通组和全屏 COPY/COPY2 共用有序合成，全部输入可用后才写结果；全覆盖不透明填充可丢弃此前输入。驻留图片及完整冻结副本在 `picture_group_copy` / `picture_screen_copy` 原报 History(1)/(2)，现软/GPU 共 72 组场景通过。覆盖前后遮挡、同 Z、负偏移、透明/半透明、换代、销毁和版本清零。四种图片来源各十类消费，固定 10,000 组每格至少 455 次，增量 `[1160000,1210000)` 50,000 组至少 2,404 次。矩阵历史构造、重放、跳过、不支持和独立像素差异均为 0。报告 `target/render-campaigns/{fixed-0-10000-1797155452626912000,incremental-1160000-1210000-1797155519233301000}.tsv`。
- G024 真实存档首帧的临时 `SLTEMP_` 已在帧末销毁，原测试依赖历史 COPY 日志；前一帧屏幕也与命令位置不同。测试专用 `capture-probe` 保留指定全屏 COPY 发布的冻结版本，原 1024×768 → 112×84 独立缩略图核对、重启读档和续跑通过。三库 345 测、GPU 矩阵、渲染 GPU 7 测、工作区格式及全目标通过。`target/aot2/g024.SQMCWh/report.json` 对照 G023 四场景 39 步，脚本、帧、VARACT、诊断和精灵 PNG 一致；菜单/悬停审计仅 COPY 日志减少 2–4、图像日志及操作各少 1，符合命令期冻结；critical=0，精灵后半段 p50 为前半段 1.69 倍，留 L0 复测。

- G023：`cgact_copy` 在修改目标前取得冻结输入，直接发布可用版本；只有回退路径构造历史屏幕快照、复制文字队列与跟踪旧字形链。`screen_history_builds` 在构造入口计数，包含缓存命中前的遍历。原测试画面变化时多一次构造，静态帧多一次构造和一条 COPY 日志。`screen_copy_after_unchanged_frame_freezes_without_backbuffer` 与 `screen_snapshot_uses_command_pixels_and_survives_source_deletion` 复测通过，末读者销毁后冻结版本归零。`screen_copy_prefers_backend_screen_surface` 验证回退仍可读。
- 固定 10,000 组及增量 `[1110000,1160000)` 50,000 组：FRAME/RECTPAINT → SCREEN_COPY/SCREEN_COPY2 四格各至少 2,478 / 12,360 次，历史构造、重放、跳过、不支持和独立像素差异均为 0。报告 `target/render-campaigns/{fixed-0-10000-1797154059623510000,incremental-1110000-1160000-1797154117729747000}.tsv`。三库 343 测、GPU 矩阵、渲染 GPU 7 测、工作区格式与全目标、AOT 存读档通过。`target/aot2/g023.aM1Sug/report.json` 对照 G020 四场景 39 步执行、审计、帧、VARACT、诊断和精灵 PNG 一致，critical=0；菜单后半段 p50 为前半段 1.67 倍，留 L0 复测。

- G022：`vm_variable_text` / `vm_variable_text_gpu` 扩至九帧，两个 LET 变量分别控制图层 ID 与文字。共享 EF 后分别改写为 XF、EY；同帧 CGEND→COPY2 重建并写成 EYZ。逐帧检查两个变量、两层、历次副本、渲染前捕获和两次软/GPU 读回，重放为 0。默认与配套 AOT 构建均通过；合成脚本沿用 G021 注入方式。三库 342 测、工作区格式和全目标通过，固定 10,000 组见 `target/render-campaigns/fixed-0-10000-1797153430434229000.tsv`。

- G021：`engine/` 运行 `cargo test --profile fast --locked -p yu-engine --lib vm_variable_text -- --ignored --test-threads=1`，默认及配套 `YU_AOT_RS` 构建均通过。用本机 RomFS 表启动 VM，注入合成 YSTB，LET 改写字符串变量，经 GfxHost 执行 CGACT。六帧逐步验证 ABC→DBC→空串保留→RECTPAINT3 清空→E→EF。固定单像素字形，手写预期对照渲染前捕获和两遍软/GPU 副本读回，历史重放为 0。合成脚本在运行时注入，不计入预生成原生覆盖。三库 342 测、工作区格式及全目标、真实 AOT 存读档通过，固定 10,000 组见 `target/render-campaigns/fixed-0-10000-1797152916733489000.tsv`。

- G020：`freeze_glyph_input` 统一整图 MEIDO 和字格 COPY/COPY2 的冻结输入。`failed_meido_does_not_replay_on_rebound_pixels` 复现损坏 PNG 留下历史操作；现报告 `TEXTURE_MISSING`，重绑有效像素后新旧副本各自正确，重放为 0。三库 342 测、GPU 矩阵与冷图集、渲染 GPU 7 测、工作区格式及全目标、AOT 存读档通过。固定 10,000 组见 `target/render-campaigns/fixed-0-10000-1797152058267973000.tsv`。`target/aot2/g020.TREKzr/report.json` 对照 G019 四场景 39 步执行、审计、帧范围和精灵 PNG 一致，critical=0；菜单后半段 p50 为前半段 1.85 倍，留 L0 复测。

- G019：`shared_glyph_surface` 最初在位图后写普通文字读到旧像素 42，预期 65。统一 `draw_pixels`，删除 `LayerTexts.painted`、按来源限制写入和独立 Text/Glyph 写入分支。三尺寸 × 驻留图片/空画布/裁剪副本 × 两种绘制顺序，验证中间副本、跨帧续写、负坐标及销毁。未解码基面、复杂文字样式及待布局队列另验。
- 参考模型修复种子 0 暴露的同名图片重建代际。固定 10,000 组 1,792,922 条，增量 `[1060000,1110000)` 50,000 组 8,963,548 条。图片/裁剪→文字分别 4,984/5,016 和 25,147/24,853 次，文字与位图双向各 10,000/50,000 次。跳过、不支持、重放、像素差异均 0。报告 `target/render-campaigns/{fixed-0-10000-1797151064962578000,incremental-1060000-1110000-1797151130239767000}.tsv`。
- 三库 341 测、GPU 矩阵和位图 4 测、渲染 GPU 7 测、工作区格式和全目标、AOT 存读档通过。`target/aot2/g019.gohGVc/report.json` 对照 G018 四场景 39 步，逻辑命令、调度、审计、帧、VARACT、诊断和精灵 PNG 一致，critical=0。精灵/菜单/悬停后半段 p50 为前半段 1.60/1.76/1.83 倍，归 L0 复测。
