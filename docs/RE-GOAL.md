# 逆向覆盖 Goal · 从"向量为证"到"全程可差分"

唯一执行入口（逆向侧）。目标：让 Euphoria 实际执行的每一条命令、每一个渲染结果，都有"二进制执行 → 证据文件 → Rust 测试机械读取"的闭环，并把真实脚本全程纳入自动差分，使移植正确性不再依赖手抄向量与人工审校。与 [GOAL-2.0](GOAL-2.0.md) 的Ⅰ（正确性纠偏）共享发现，执行互不阻塞：本文只管取证与差分，性能归 GOAL-2.0。

正确性来源沿用 [RENDER-2.0](RENDER-2.0.md) 的约定：静态控制流与整数公式、Unicorn 向量、独立数学参考、真实游戏回放、人工核准关键帧；不做 Windows 运行时/GDI 差分。逆向运行结果是唯一确信，其余都是假设。

## 基线（2026-12-15，提交 `2ac6802`）

- 文档 56 个带等级小节：35 个含 Unicorn 执行，13 个仅静态 [S]，另 4 个 [S,C]/[S,C,M]/[M]。
- Euphoria 实际执行 70 种命令，51 种出现在 [U] 小节；19 种没有任何动态证据提及：`S_INT`(1175)、`END`(660)、`S_STR`(203)、`S_FLT`(92)、`FILEACT`(24)、`SOUNDINFO`(24)、`TASK`(9)、`MOVIE`(8)、`SYSTEM`(6)、`SYSTEMINFO`、`MENU`、`SAVEEND`、`YMV`、`MOVIEEND`、`PRODUCT`、`TRAY`、`SOUNDEND`、`ERROR`、`FLASHINFO`、`FLASHEND`、`CLIPACT`、`YMVEND`、`LABELINFO`、`MENUINFO`。
- 48 个证据文件里只有 6 个被 Rust 机械读取（rotation、cgact_pixels、merge_golden、render_state_table、p0_var_save、p0_flow_let_ops 的部分值）；其余测试的期望值是手抄的，证据更新测试不会跟着变。
- 游戏版 `euphoriaHD.exe` 上实际执行过的只有 MATH3D、CPU 混合和 CGACT 像素向量；其他全部是"SDK 执行 + 静态比对"。而仅有的几次游戏版执行就发现了静态比对没发现的事实（image 结构 +8 偏移、两处地址映射错误）。
- 本轮每建立一条机械链路或做一次游戏版执行，都抓到真实偏差：x87 控制字伪影（污染全部浮点证据）、旋转 45° 补丁、FLT `&=` 未实现、`0.1 %= 0.2` panic、RECTPAINT 部分区域（24 处）、RESIZE 填充色、SIZE2 小数起点、wgpu 固定区域全白。这是"覆盖不足"最硬的证据。
- 没有原版全程运行的任何 oracle：真实脚本回放只有移植自己在跑，端到端只靠人工核准关键帧。

## 阶段与验收

### Ⅰ · 闭合现有证据（预计 2–3 轮）

范围：把所有手抄向量改成机械读取，缺失的 Rust 消费者补齐。

- `cgact_matrix_vectors.json`（COPY2/RESIZE/SIZE2/RECTPAINT/MERGE2 的 41 个命令级向量）：导出 TSV，接入 `cgact_pixels_match_0474_unicorn_vectors` 的回放框架。
- `render_compositor_vectors.json`：套件同时导出节点设置（名称、父子、z、E、alpha、mode、flag7e、像素）与结果，yu-engine 用 `GfxState` 重放并比对屏幕像素；覆盖 Z 序、同 Z 重插、遮挡剔除、嵌套组、坐标裁剪、CPU 混合 MODE 0/1/2/3/5/6/7/9、`T/TID/TA` 掩码、奇尺寸面。
- `render_dirty / render_frame_timing / render_samplers / render_boundaries / default_paths / reachability / transition_mask / cginfo / tone_kernels / word_font_math_win / system_media / dialog_underscore / window / let / flow / load / ea / merge_copy / scheduler`：每个 JSON 配一个读取它的 Rust 测试；纯状态类（调度、E/A、LOAD）比对状态字段，像素类比对像素。
- `p0_fpcw / p0_flow_let_ops / math3d / let_vectors` 中手抄进 `helpers.rs`、`value.rs` 的期望值改为读文件。

验收：`grep -rn 'fn .*0474\|fn .*unicorn' engine/crates` 列出的测试，期望值全部来自 `reverse/evidence/`；`reverse/README.md` 列出的每个证据文件都有对应的 Rust 测试名；`SHA256SUMS` 变化时测试必须能感知（改一个字节即失败，抽 3 个文件验证）。

**进度（2026-12-15）**：CPU 合成器混合内核已完整闭合——`run_cpu_blend_grid.py` 产出 `cpu_blend_grid/rows/capture`（24 316 个引擎像素，MMX 分发与现代 CPU 一致），`blend_reference.py` 整数参考 0 偏差，`yu-gfx::surface::kernels::RowKernel` 0 偏差并接入 `soft/render.rs`；发现并修正：Lighten/Darken 为 `lerp` 形式、Subtract 为 `max(src−dst,0)`、不透明内核会改写 alpha 通道、MMX 逐像素 Normal 的 R 分量泄漏（完全不透明像素也降 1）、Screen 满效内核的寄存器残留、MODE 4/8 有独立内核（移植此前映射为 Normal）。后续：capture 探针的 1 像素用例改为真实 1×1 节点（引擎走标量路径），`soft_screen_blend_pixels`/`soft_glyph_copy_pixels` 按引擎语义（含行几何、窗口 alpha 恒为 255）通过；COPY/COPY2 现在随像素复制透明标志（`0x42ab47`，`kind != 6`）。仍遗留：GfxState 层合成（`surface/composite.rs`）与矩阵战役参考模型仍为旧浮点混合；蒙版作业（`CG[T/TID/TA]`）的 LUT 权重经 u8 coverage 二次取整（±1 LSB，§15 已记）。手抄测试：除用户 WIP 文件 `vm/plan.rs` 的 `loop_limit_*` 外全部改为证据读取（hundredth、window、pan、LET ops、MATH3D、TRANSITION 内核行精确、saido、meido、DIMSIZE/PUSH/POP）。GPU 固定函数路径与引擎的结构性偏差（Lighten/Darken/Subtract/alpha 通道）记入 RE-EUPHORIA.md §15，待重新开放。

**进度（2026-12-15，证据消费者批次 2）**：链接检查 44 → 23 个 stem 已被 Rust 读取。新接入：`p0_cginfo_vectors`（onmouse 13 例 + 隐藏/透明层仍答 alpha、basic queries）、`render_state_vectors`（逐条纹理阶段与 TEXTUREFACTOR；修正固定管线模型——Normal 的 stage 1 为 DISABLE、Multiply 的 stage 0 alpha 为 SELECTARG1(TEXTURE)、仅 MODE 0/3/7 写 TEXTUREFACTOR）、`scheduler_vectors` + `flow_sequence_vectors.task_z_insertion`（`0x457c44` 等 Z 追加在旧节点之后，调度尾→头 ⇒ **等优先级后建任务先运行**；端口此前按创建顺序，已修正）、`p0_fpcw_vectors`（CRT 字 0x27f 下表达式为 IEEE double；4×4@45° 旋转向量）、`default_paths`（ScaleProfile ↔ 启动 CPU 级别）、`p0_arg_range_vectors`（`cg.float_args` 走 CG 快/慢两条路径；慢路径此前对 `X/Y` 保留小数、`Z` 四舍五入、`A/T` 拒绝非整数，已统一为 x87 截断并让 `X/Y` 保留 int32 低位；`WAIT FRAME=0`/`TIME=0`/裸 `WAIT` 引擎返回 0 继续执行，端口此前挂起，已修正 `op_wait`）。

**进度（2026-12-15，证据消费者批次 3）**：链接检查 44 → 26 个 stem 已被 Rust 读取。新接入：`merge_copy_vectors`（MERGE2 从 (X,Y) 到右/下边缘的区域、源 alpha 128 走双 alpha 内核、COPY2 冻结）、`merge_overflow_vectors`（0x402514 标量 alpha、0x402340 直调探针——端口在 S=256 时走 0x402444 而非双 alpha 内核，与分发一致；S>256 行为解码器禁止的输入，端口保持 clamp）、`render_boundary_vectors`（RESIZE 增量、SIZE2 退化尺寸、RECTPAINT 裁剪/反向区域、2×3 旋转、COPY2 区域窗口）。手抄的 merge dispatch 用例（yu-gfx `reverse_engineered_kernel_vectors`、yu-engine 矩阵模型 `reverse_engineered_merge_vectors`/`direct_dual_alpha_probe…`）改为按 (kernel, dst, src, D, S) 查 `merge_golden_full.tsv`。修正端口偏差：RECTPAINT 反向区域此前被预检判为 unsupported 而跳过整条命令（引擎不报错、不写像素、RECTPAINT2/3 仍置标志）；"整层覆盖"此前只认坐标缺省，显式 (0,0)-(w-1,h-1) 现同样视为整层（RECTPAINT2 alpha 255 清标志）。记录的偏差：反向 COPY2 区域引擎存回绕尺寸 `0xfffffffe`，端口取 1×1 角像素。

**进度（2026-12-15，证据消费者批次 4）**：链接检查 44 → 31 个 stem 已被 Rust 读取。新接入：`ea_lifecycle_vectors`（同 tick 重复 E、普通 CGACT 不刷新、帧刷新前序、组 ID CGACT 提前刷新 A,B,C,A、FILE 重绑保留 pending）、`ea_sequence_vectors`（CGINFO 读 live、相对 A 基于 live、COPY 保留目标 pending E、A/Z 写缺失层不建节点；`cg_alpha_operator_matrix`）、`cgact_command_vectors`（无操作坐标仅查层——端口此前报 unsupported，改为 verbose 空操作；带操作时坐标保持原值；SIZE/MEIDO 终结优先级；反向 RECTPAINT3 置标志）、`cgact_matrix_vectors`（RESIZE 5 例、SIZE2（分发器在 `0x5b34ec==0` 时走直连内核＝Legacy profile）、3×3@90°、MEIDO/SAIDO/AKARUSA/REVERSE、TRANSITION 63/127/200 与 ID→ID2→ID3）、`bno_command_vectors`（TEXT 单元格像素规则、9 次描边 blit 顺序——端口 `composite_offsets` 已改为 x=+1,0,−1 / y=−1,0,+1）。修正：X/Y 为 int64 字段（撤回上一批的 int32 回绕；harness 只读低 32 位）。新残留 §15 #12 `*=`/`/=` 复合运算（`ArgValue` 无算子字段，被用户 WIP 字面量冻结，现报未实现并跳过）、#13 文字单元越界整格拒绝（端口逐像素裁剪）。

**进度（2026-12-15，证据消费者批次 5）**：链接检查 44 → 36 个 stem 已被 Rust 读取。新接入：`render_frame_timing_vectors`（rerun 标志——引擎在同一帧时间戳下重跑调度器，已运行任务被跳过、仅新任务运行、E/A 刷新一次；端口此前当作新逻辑帧让所有任务重跑并多刷新一次，已修正 `tick_frame`；组 `SX/SY` 提前提交）、`render_residual_vectors`（CGINFO COLOR 读像素/越界 −1；存档缩略图字节一致）、`p0_transition_mask_vectors`（LUT 17 920 项精确；**修正**：逐通道蒙版读仅用于不透明层（alpha 256），alpha<256 走 alpha 作业只读蓝通道——端口三处合成路径与矩阵模型此前对任何 alpha 都逐通道；alpha 通道不写）、`render_sampler_vectors`（呈现路径采样：默认 LINEAR/POINT mip ↔ `FilterKind::Linear`）、`render_dirty_vectors`（脏矩形传播规则作为参考；端口逐帧重合成）。新残留 §15 #14 `FPS[SKIP]` 帧跳过未实现、#15 GPU 过渡着色器仅读蓝通道。

**进度（2026-12-15，证据消费者批次 6 — 阶段Ⅰ证据链接闭合）**：链接检查 **44/44** 个 stem 全部被 Rust 读取；`0474`/`unicorn` 命名的手抄测试只剩用户 WIP `vm/plan.rs` 的 `loop_limit_*`。新接入：`p0_dialog_underscore_vectors`（MessageBox 按钮族/DEFBUTTON/ICON 标志、Win32 返回→LET 映射——OK/OKCANCEL 用 IDOK/IDCANCEL，YESNO* 用 IDYES/IDNO/IDCANCEL，其余 −99；`_` 文本输出的控制字节折叠、INT/FLT 格式、0x400/0x1FFE 长度门限）、`flow_command_vectors`（IFBREAK/IFCONTINUE n=2/n=0，替换手抄的 if_break 用例）、`input_loop_vectors`（计数器 producer：按住 +1、释放 −1、空闲 −1；按住时写入保留、松开时正数清零）、`reachability_vectors`（SAIDO 32/128/200、ROTATION 0/45/90/180/270/360）、`p1_word_font_math_win_vectors`（FONTINFO 读回、WINDOWINFO 主窗口、MATH IEEE 结果、RND 的 MT19937 种子 5489）、`text_state_vectors`（P 翻页清屏、C 点击等待、R 换行按字高、满页预检不绘制）、`let_command_vectors`（鼠标计数器写入、MENU 浮点截断、系统字节槽写入）、`load_command_vectors`（LOAD[ID] 重建图层尺寸/像素、清 pending 标志、忽略存档头 E/A、其他层不变；运行态字段为 VM 级属性，端口 LOAD 只发存档域事件）。阶段Ⅰ剩余：GfxState 侧 Composite 与矩阵参考模型转 `RowKernel`（几何行）、蒙版内核精确算术（±1 LSB 残留）。

**进度（2026-12-15，阶段Ⅱ起步 — 映射器）**：新增 `map_normalized.py`（归一化反汇编形状匹配：助记符 + 操作数类型，绝对地址/调用目标/结构体位移全部作为配对操作数而非手记），与修复了函数边界判定（按指令边界而非原始 `c3` 字节扫描；掩码内核 `0x402f40` 此前被截成 70 字节）的 `map_sdk_to_game.py` 一起，机械生成 43 对 SDK→游戏函数（合成器链、脏树、E/A 刷新、Z 插入、查找、调度器、CG/CGACT 入口与分发器、loader/release、eval int、四个 worker、各内核）；`check_game_addresses.py` 断言 `uc_cgact_game.G` 的每个地址都来自映射（code 27/28、kernels 4/4、workers 7/7、data 32/38；未配对：浮点求值器 `0x41d940` 正文有变、以及仅被未匹配 handler 引用的关键字/求值表）。纠正文档两处手记错误：Z 插入的游戏版入口是 `0x459df4`（`0x4592d4` 是另一函数），混合表初始化入口是 `0x454f2c`（`0x454f33` 是其 prologue 之后的第一条指令）。两份映射各有 Rust 消费者（`tables.rs::game_build_function_pairs_come_from_the_generator`、`game_harness_addresses_are_generator_backed`）。

### Ⅱ · 游戏版二进制全量执行（预计 3–4 轮）

范围：用 `map_sdk_to_game.py` + `uc_cgact_game.py` 的模式，把所有命令级套件搬到 `euphoriaHD.exe` 上重跑。

- 控制流（IF/ELSE/IFBLEND/IFBREAK/LOOP*/GOSUB/RETURN/GO）、LET/VAR/VARACT/VARINFO、LOAD/SAVE、TEXT/WORD/FONT/BNO、CG 创建（FILE/RID/Z/IDNO）、CGEND/CGINFO、WINDOW/WINDOWINFO、DIALOG/`_`、MATH/MATH3D、合成器（`0x421ecd`）、呈现器状态、调度器。
- 映射器扩展：相对调用配对（`map_calls.py`）与结构体字段配对并入主脚本，输出每套件的 `sdk_game_map` 分片；`image` 结构 +8 偏移等差异自动写成 harness 常量而不是手记。
- 每个套件的结果与 SDK 结果逐项相同；不同的地方就是 2014 游戏版相对 2012 SDK 的语义变化，逐条写进文档并修移植。

验收：`reverse/README.md` 中每个命令级套件都输出 `*_game.*` 证据且与 SDK 版相同或有文档记录的差异；§15.1b 表格全部升为 [U]；§1/§2/§8.2.4 的地址与结构表由映射器生成。

**进度（2026-12-15，阶段Ⅱ — 合成器与混合内核）**：`uc_compositor_game.py` 是 `uc_compositor.py` 的地址级孪生（地址全部来自映射器；img 字段 +8 偏移、JOB 块 +0x1DA0 由配对操作数给出），烟雾场景与 SDK 逐像素/事件一致；`run_cpu_blend_grid.py --game` 在 `euphoriaHD.exe` 上重跑网格/行/capture/过渡四个探针（24 316 像素），`cpu_blend_grid_game_diff.json` 记录 1 030 格 + 58 行 + 10 capture 像素不同、过渡内核全同。逐内核反汇编定位到 2014 运行时改写的三处 MMX 循环：逐像素 Normal `A<256`（`0x401d8c`，权重 `e/255−e` → `e+1/256−e`）、逐像素 Normal `A>=256`（SDK `0x4020d4` 的 `(sa<<8)|src_R` 红色泄漏核 → 游戏 `0x4020f8` 的干净逐通道 `s·(sa+1)>>8 + d·(256−sa)>>8`，其 `punpcklbw mm3, mm0` 复用上一次调用残留的 mm3）、满效 Screen（`0x4028c4`，`P = d·(s+1)>>8`）；其余内核指令级相同。移植：`kernels.rs` 以 `KernelBuild::{Sdk, Game}` 建模两者并发布 `Game`，`RowKernel` 跨像素/跨行传递 mm3（软渲染器与 capture 按作业穿线），harness 经 x87 `FP3` 读出入口状态写入 `cpu_blend_mm3_game.json`，四个探针在两个运行时上均 0 偏差（SDK 24 316 + 游戏 24 316）。阶段Ⅳ注意：SDK 与游戏运行时的混合内核不同，渲染差分预言机必须跑游戏版。 `run_render_compositor.py --game`：合成器十个行为用例（Z 顺序与重插、可见性/遮挡剔除、嵌套组与 flag7e、裁剪与子矩形脏区、CG FILE+SX+SY、混合模式、蒙版作业、奇数/一维表面、CGACT 蒙版变换）在游戏版全部通过，结构结果与 SDK 完全一致，仅 7 个像素叶子落在上述两处内核（`render_compositor_vectors_game_diff.json`，Rust 消费者从两份 flat 文件重算）；渲染器级消费者（`draw_image` 网格/行探针、r7、蒙版作业）与 GfxState 的 Z 顺序测试改读游戏证据（游戏网格 TSV 追加组内另外 3 个输出像素，供渲染器级逐像素比对）。 `scripts/game_map.py` 让每个 `--game` 套件在运行时从映射器取函数孪生与结构位移（不再手记）：`run_render_dirty.py --game` 的脏区传播/触摸 8 个用例在游戏版全部与 SDK 一致（`0x408670`/`0x426628`，img x/y/w/h +8，脏矩形与节点字段不变）。TASKEND 解链 `0x449f14→0x44b268` 加入匹配器后已配对（形状配对 45 对）；`run_scheduler_vectors.py --game` 六个调度场景（基本顺序、WAIT 帧、点击等待、帧时间戳跳过、TASKEND 解链、新建任务首跑）在游戏版全部与 SDK 一致（循环 `0x4042b8`，全局 +0x4000 区，任务/管理器/上下文布局逐字段配对不变）。 `run_ea_vectors.py --game`：E/A 生命周期六个场景（同 tick 重复 E、普通 CGACT 不冲刷、帧冲刷前序、组 ID CGACT 提前冲刷、FILE 重绑定保留 pending、CGEND release 路径）在游戏版全部与 SDK 一致（处理器 `0x420900`、冲刷入口 `0x426730`、release `0x43700c`，E/A 字段 +8，`game_map.paired` 以映射器的配对确认每条位移规则；孪生补上 loader 钩子的 w/h 偏移与 0x408320 冲刷边界记录）。仅经分发器分支到达的处理器不在函数索引里：`game_map.instruction`（配对函数内第 i 条指令，形状逐条核对）与 `game_map.following_function`（配对函数 `ret` 后的下一个函数，prologue 形状核对）把它们机械推导出来——CGEND `0x437400→0x436f14`、CGINFO `0x437600→0x437114`、CGINFO 取值点 `0x44d3c8→0x44e6ec`（记入 `sdk_game_address_check.json` 的 `derived` 段，Rust 交叉核对）；`run_ea_sequences.py --game` 九个场景在游戏版全部与 SDK 一致。 `run_p0_cginfo.py --game`：CGINFO 基本/ONMOUSE*/TRIM 三组在游戏版全部一致，但发现一处真实的编号差异——2014 处理器把 LET/SET/SET2 读在 `arg_types[21/22/23]`（0.474 为 `[20/21/22]`，游戏脚本命令表在 20 处多了一个关键字）；经 `game_map.function_pairs`（派生处理器对的逐指令位移配对，带再同步）从处理器的操作数对机械得出，记入地址检查的 `keywords` 段；端口按名字解析关键字，不受影响。 `run_render_states.py --game`：DXDRAW 呈现器（`0x40d390`，假 D3D9 设备）十个 MODE 的渲染/采样/纹理阶段状态、FVF/声明/着色器与绘制调用在游戏版 10/10 与 SDK 一致（设备全局 `0x7e4af8`、img alpha +8 经映射）。 `run_render_boundaries.py --game`（RESIZE/ROTATION/SIZE2/RECTPAINT/COPY2，21/21 一致）与 `run_render_samplers.py --game`（4/4 一致）；匹配器把 D3D 呈现器 `0x4599f8` 配到 `0x45ba18`（1990 字节逐字节相同），纠正文档手记的 `0x45bb20`（函数中段地址）。各套件经 `game_map` 运行时解析的函数对记入地址检查的 `paired` 段（12/12）。`run_render_residuals.py --game`：CGINFO COLOR 一致；SAVE 槽序列化器缩略图分支（`0x445b34→0x446a6c`）仅 112×84 缩略图的 zlib 压缩长度差 1 字节——复制进槽的 0x600 字节图像头是 2014 的 +8 字段布局（已记入 §9）。 `run_p0_transition_mask.py --game`：过渡 LUT（游戏版 `0x768e00`，17920 项与整数参考全等）、蒙版作业通道读取、图像构造器默认值（`0x45e9c4`）与 CG[MID] 字节 0 复制，2/2 一致。 `run_render_frame_timing.py --game`：帧循环四个场景（正常帧的各阶段顺序与 blit 像素、`0x7e06c0` 重跑标志、`0x5b3600` 帧跳过时 E/A 仍提交而合成/呈现/脏清除跳过、组 `SX` 提前冲刷与合成）在游戏版 4/4 一致——帧入口 `0x403fdc`、八个阶段函数、呈现器内的 blit 指令（`game_map.instruction`）与全部全局经映射解析（`paired` 25/25）。渲染/CG 家族的命令级套件至此全部在游戏版执行完毕。共享命令 harness `uc_cmd.py` 加 `--game`：求值器分发表直接从游戏版自己的启动代码读出（`startup_loop` 配对 `0x458cd5→0x45acf5`，锁步解出 16 个 `mov [slot], imm`——浮点求值器 `0x41D940→0x41DE24` 的正文变了、匹配器无法配对，但启动代码机械给出），CRT 钩子（operator new/delete、`_getptd`、缓冲分配器、free IAT 槽）经配对调用点推导（`game_map.call_target` / `indirect_call_slot`），变量表/lvalue 表/名字表取自 G；地址检查新增 `evaluators`（16/16）与 `crt`（5/5）段，`eval_flt`、`dispatch`、`streval` 三条原“未配对”项由此闭合（code 28/28，data 34/38，余下四项仅被未匹配 handler 引用）。 `run_p0_fpcw.py --game`：游戏版浮点求值器（正文已变的 2014 版）与旋转内核在三种 x87 控制字下与 SDK 逐值一致——游戏版的引擎算术同样是 IEEE double。 **命令处理器表**：两版启动代码都用 `mov [slot], imm32` 填命令表（SDK 基址 `0x788ba0`，游戏 `0x78a940`），表按命令号索引（处理器自报的 `mov eax, cmd_id` 与槽位一致）。**2014 命令集在 77 号处插入了一条新命令**（`0x449594`，17 个关键字），77 号起所有 SDK 命令在游戏表里后移一格，表尾另有新命令 99（`0x452b38`）；按槽位直接对齐曾是错的（第一版用“处理器自报编号一致”做见证，但那是平凡成立的）。正确见证是每个处理器的**关键字结构**（它测试的 `arg_types[kw]` 字节序列）：50 个处理器的结构在映射槽位上相同或仅多出 ≤3 个 2014 新关键字，16 个有所增减（已逐条记入 `handlers.<cmd>.structure`），其余 23 个不读关键字。`game_map.handler()` 据此给出任意命令处理器的孪生（VARACT `0x44c094→0x44d3b8`、VARINFO `0x44d9e0→0x44ed04`、WINDOW `0x44e4f0→0x44f814`、WINDOWINFO `0x450130→0x4514a8`、`_` `0x44e138→0x44f45c`），地址检查记入 `handlers`（89/89）、每命令的结构判定与 `game_extra_commands`；命令 harness 的关键字类型表按游戏命令号索引（`game_map.game_command`）。`run_p1_var_and_save.py --game`：VARACT/VARINFO/SAVE 数组与字符串四个套件在游戏版全部通过，与 SDK 仅差错误上报器自身的地址（`0x45cb10→0x45eef0`，错误码相同）。 **尚未解决的全局**：命令套件（窗口/对话框/系统媒体/字词字体数学）还引用 13 个引擎全局，其引用函数（RNG 状态 `0x5c5040`/`0x5966d8`、窗口管理 `0x7e0594`/`0x7e0498`/`0x7e036c`/`0x7e01c4`/`0x7e061c`、对话框参数块 `0x7e0a74..0x7e0a84`、`0x7e0914`/`0x7e0b14`）不在匹配器列表里，经处理器对的操作数配对（含 `game_map.transitive_pairs` 沿已映射调用点下探两层）也到不了——把这些引用函数加入匹配器后形状配对从 46 升到 104，其中 11 个全局由此配对（RNG 状态 `0x5c5040→0x5c6c40`、MT 索引、对话框参数块 `0x7e0a74..84→0x7e4a2c..3c` 等）；`run_p0_dialog_underscore.py --game`：DIALOG（`MessageBoxA` 序数、输入对话框参数）与 `_`（格式化追加）三个套件在游戏版全部一致——hInstance 与对话框过程指针按游戏处理器自己压栈的参数取（`DialogBoxParamA` 调用点前，IAT 槽按导入名配对），错误上报器与过程指针在证据里保留 0.474 标签以便比对；同一全局被不同函数配到两个候选时（`0x7e0328`、`0x7e0360`、`0x7e06ec`）以处理器自身的操作数/相邻标志（FULLSCREEN2）为准。`run_p1_word_font_math_win.py --game`：WORD/FONTINFO/MATH（含 MT19937 的 RND，游戏版 RNG 状态 `0x5c6c40`）/WINDOWINFO 一致，MATH3D 唯一差异是 2014 处理器新增的位置缩放常数 1.28（`0x572570`，0.474 没有这个常数）——端口 `math3d_project` 以 1.0/1.28 分别复现 SDK/游戏两版输出，Switch 主机配置的 1.28 由此得到游戏版实跑证据。 `run_p2_system_media.py --game`：SOUND/MOVIE 音量与声像、FPS/INPUT/MOUSE、MOVIEINFO/YMVINFO/TASKINFO、FILEINFO 四个套件在游戏版全部一致（4/4，0 个叶子差异）——音量/声像辅助函数 `0x41c418→0x41c8d0`、`0x41c588→0x41ca40`、`0x4440d4→0x444f70` 与路径解析器 `0x45646c→0x4585f4` 记入地址检查 `paired`（29/29）；2014 的 VFS 查找正文随文件系统层改写、无形状配对，其孪生 `0x43ba95→0x43b704` 由 FILEINFO 处理器自身的直接调用目标按首次调用顺序配对得出（`game_map.handler_callees`，四对中三对独立见证；记入 `derived` 4/4）。约定也变了：游戏版路径经 ECX 传入（保留正斜杠）、返回状态码 0 才是存在（1/−1 走写 0 路径），0.474 是 EAX 传路径、非零即存在——探针按各自约定建模，脚本可见结果相同；Rust 消费者 `yu-sound::mixer::system_media_vectors_are_identical_on_the_game_build`。 **映射器修正**：字节匹配器用 `ins.group(1) in ("call","jmp")` 判断控制转移，而 Capstone 的 `group()` 返回布尔值（x86 的 call 组是 7），`call rel32` 目标从未被通配——166 个函数里 154 个落到 48 字节前缀回退，却仍按指令序号配对全部操作数（例如把错误上报器 `0x40cb98` 配到数据地址 `0x7e98a0`）；归一化匹配器的精确命中分支同样在形状分歧之后继续配对。修正：按助记符判定控制转移，前缀回退记 `prefix`、形状分歧记 `diverges_after`，操作数只配到分歧指令之前（字节图 22 个整体匹配 + 56 个前缀记录，并集里不再有数据↔代码的配对；`hInstance` 由此唯一配到 `0x7e42c8`，此前"窗口管理 byte 对 `0x7e42cc`"是漂移产物）；新增 `game_map.operand_pairs`（调用点按序为锚、段内两端对齐、导入槽按导入名校验），供正文有增删的处理器（WINDOW）取自己的操作数对；地址检查新增 `error_reporters`（5/5，dispatcher 操作数对），`--game` 套件里的 0.474 错误上报器标签由此有据；全部 18 个 `--game` 套件在新映射上重跑通过，VARINFO 的错误上报器现在按 0.474 标签记录（差异 1 → 0）。 `run_p0_window.py --game`：WINDOW/WINDOWINFO 三个套件在游戏版全部一致——2014 处理器（`0x44f814`，比 0.474 多 0x4d 字节）调用点逐一同序、窗口结构位移不变、`ShowWindow` 调用 3 次（0.474 为 1 次）但脚本可见结果相同；25 个 Win32 导入槽按导入名配对。 `run_p0_arg_ranges.py --game`：解码器关键字范围种类（1–28，经 WAIT/DIALOG/SOUND/VARACT/FPS/FONT/LOAD/SAVE/MOUSE/WINDOW）与 CG 的浮点型整数关键字在游戏版全部一致（2/2，0 个叶子差异；解码器 `0x41ff31→0x420415`）。顺带纠正一处结构事实：2014 图像结构的 +8 位移从 `X`/`Y` 就开始（`+0x68/+0x70`，CG 分发器的结构复制 `0x42abb3/0x42abbf→0x42a653/0x42a65f` 为证），此前文档只写了 `w/h/alpha/flag/E`；Rust 消费者 `yu-rt::control::arg_range_vectors_are_identical_on_the_game_build`。

### Ⅲ · 静态小节动态化（预计 2 轮）

- §7.1 `CG` 创建/更新：FILE/RID/Z 规则、`Z` 缺失错误 `0x18790`、IDNO 查找、`A=` 运算符与数值类型字节、T/TID/TA 掩码创建——全部通过真实 `0x42041c`/`0x420900` 执行并出向量。
- §7.6 TRANSITION2：`p` 的角色（SET2 vs ID4 alpha）、四层语义；即使 Euphoria 不用，也要给出确定语义或明确"未实现且不可达"的证据。
- §3.1 命令表与 §4 解码：对 104 条命令逐条执行解码器（无参数、满参数、越界参数），确认 `kw_table`/类型/范围检查与表一致；特别是 19 种没有动态证据的命令。
- §15.3 求值器：所有 tag 处理器（`eval_tags.json` 31 项）各出一个向量，含嵌套括号、数组索引越界、字符串拼接 4 KiB 边界。

验收：文档中仅 [S] 的小节只剩天然静态的（§1、§2、§3、§3.1 表、§8.2.4、§14、§12 手册）；其余全部带 [U]。

### Ⅳ · 真实脚本全程差分（预计 4–6 轮，本 Goal 的核心）

目标：给整局游戏一个自动 oracle，而不是只靠人工关键帧。

- 离线：解码全部 595 个脚本，按控制流展开成命令流（含条件分支的静态近似：先沿主路径，再用回放记录的真实分支）。
- Oracle：Unicorn 加载 SDK（以及游戏版）二进制，按命令流逐条调用真实处理器（`uc_cmd.CmdHarness.run_handler` 的推广：真实分配器、真实变量表、真实层表、文件加载器接到移植解码出的像素），每条命令后导出状态快照（层属性与缓冲摘要、变量值、调度器、文本状态）。
- 被测：yu-rt/yu-engine 以同一命令流（`euphoria-perf` 回放）执行，同样导出快照。
- 比较：按命令逐条比对，第一条分歧即报告（命令、pc、两侧状态）。先用 4 个性能场景的回放输入，再扩展到标题→设置→存读档→长段落。
- 随机与覆盖：对分支近似不达的路径，用脚本的 `IF` 条件在两侧同步求值（两侧状态相同则分支相同），使整局无需人工分支记录即可走同一条路径。

验收：至少一条覆盖标题、设置、游戏内对话、CG 特效、存档/读档的完整回放，两侧每条命令后的快照零分歧；分歧修复后要有对应的向量套件固化；`audit_corpus_coverage.py` 报告的每个 `(command, keyword_set)` 组合都在回放中至少执行过一次，或被记录为不可达并给出原因。

### Ⅴ · 收口与持续守卫（预计 1 轮）

- 证据→测试的链接检查脚本：CI 式本地命令列出"有证据无消费者"和"手抄期望值"两类欠账。
- §15.5 剩余项重写：每一项要么关闭，要么写明不可验证的原因（GPU/GDI/时序）与人工核准方式。
- README/RE-EUPHORIA 的等级标记按实际证据重算，所有"pending"措辞清零。

验收：上述检查脚本输出为空；文档等级与证据文件一一对应；全量 Rust 套件与 37+ 个 Unicorn 套件绿。

## 执行协议

每轮按阶段顺序取下一项；每项完成后：证据文件机械可读 → Rust 消费者 → 发现的偏差先修移植（并在 GOAL-2.0 Ⅰ 记录）→ 文档等级更新 → SHA256SUMS → 提交。不得用手抄值替代机械链接；不得为通过测试而修改证据；harness 新增的任何桩或近似必须写进文档并说明对结果的影响。
