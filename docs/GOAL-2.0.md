# Switch 2.0.0 开发 Goal · 0.474 架构基线 / G052

唯一执行入口。目标是固定游戏的 Switch 2.0.0：正常脚本 100% AOT，图像命令只有一条权威执行路径，资源可长期复用且稳定回收，满足[技术与发布验收](RENDER-2.0.md)。未解释回归为零；除本文明示的发布硬门槛外，优化目标不作为删减正确性工作的理由。

## 恢复检查点

- G049b 已完成 pending/live E/A、组冲刷与 COPY 属性时序，全量、随机、存读档及真实回放通过。
- G050a 已用 `CGACT_PRIORITY` 取代脚本参数顺序和 COPY/TEXT 特判，一条命令只分派最高优先级操作，多操作不再报不支持；SIZE/MEIDO/REVERSE 覆盖后续 RECTPAINT，BNO 仅为 TEXT 选槽。RECTPAINT/TEXT 等非 COPY 普通操作在分派前 clamp 到冻结 canvas 的 w−1/h−1，12 个指定关键字保留 raw。专项直接复现 Unicorn 坐标与优先级；矩阵 Model、生成器、campaign、合法缩减加入 Priority 和 clamp，全量、GPU、固定/新增随机、存读档及真实回放通过。
- G050b 已完成 COPY/COPY2 clamp 与紧凑副本：普通层、组和屏幕共用逻辑尺寸与紧凑 output；FrozenAsset/FrozenFill 的 canvas/display 同步缩小，SAVE、软件/GPU 重放、后续 MERGE/SCALE 和独立模型均按副本 w/h 消费。Composite 的全表面判断补齐原点及延迟输出尺寸，避免后续写操作落到未裁剪底图。全量、GPU、固定/新增随机、存读档及真实回放通过。
- G050c 已完成 TRANSITION 0.474 三段整数内核：`f<128` 从 A 正向计算，`f=128` 四通道 `pavgb` 向上平均，`f>128` 从 B 反向计算，RGB/Alpha 不再使用旧的 Alpha 加权公式。CPU 与两份 WGSL 同步；独立向量覆盖 `SET=63/127/200`、奇数中点、透明 RGB，以及图片、COPY、紧凑裁剪和纯色来源的全图/落点软件与 GPU 路径。全量、GPU、固定/新增随机、存读档及真实回放通过。
- G050d 已收口 SAIDO：高增益分支按原始 trial 让所有通道共同取最小增益，CPU/GPU 删除串行溢出特判；SET 0…256 均保留，Alpha 不变。官方向量覆盖 0/127/128/129/200/255，独立标量对照覆盖 32/256 及多组透明、彩色和边界输入；真实 CGACT 软件/GPU 全域通过。
- G050e 已完成 ROTATION：共享 Rust 内核实现象限扫描线、零填充、x87 对称边界和 `0xCC` 未写分配，96 组真实内核向量全部匹配。命令期发布不可变 Snapshot，软件和 GPU 只读取同一结果；自身负角度输出 `0xCC`，复用目标保留原像素。矩阵生成器、独立 Model、campaign 与合法缩减已加入 0/180/负角度，全量、GPU、固定/新增随机、存读档及真实回放通过。
- G050f 已完成默认缩放路径：Modern 固定选择 threaded SIZE2 与 `r=2` pavgb SIZE4，direct/divide 仅在显式 Legacy profile 使用；SIZE 使用 16.16 步长。SIZE4 实做宽度比、X/Y 偏移、`r=1`、signed 16-bit 通用累加回绕及低字节存储，`r=0` 不发布结果。CPU 与物化 WGSL 同步默认公式，独立向量覆盖两条舍入路径、越界区域和通用比率。`save_roundtrip` 改用真实 `SLTEMP` 冻结源，独立执行三次 SIZE4 半尺寸和一次 SIZE2，全通道精确匹配；全量、GPU、固定/新增随机、存读档及真实回放通过。
- G050g 已按当时 `RE-EUPHORIA.md` 复核渲染行为，并修正 `FILE=''` 的 1×1 像素为 `(128,128,128,0)`；RECTPAINT2 只改 Alpha，CGINFO[COLOR]、COPY/SAVE、软件/GPU 与独立 Model 读取同一 RGB。旧黑色预期及依赖它强制历史重放的测试已修正。MODE=2 的 CPU/wgpu/Model 自 G048 起已与 §8.1 一致，本次清除文档里的旧分歧记录。扩展画布规则由 G050h 按新增官方证据继续修正。
- G050h 已采用最新 CPU compositor/CGINFO 证据：`FILE='' SX=w SY=h` 仅 `(0,0)` 为透明灰，其余扩展像素为 `(0,0,0,255)`；多像素画布发布不可变 Snapshot，RECTPAINT2、COPY/SAVE、软件/GPU 和独立 Model 全部同步。CGINFO[COLOR] 改用本地坐标，不再减图层世界位移，ONMOUSE 不变；同时修复有效非字形 Snapshot 的 MEIDO 快速路径失败后静默跳过。旧测试改为官方输出像素与有界冻结计数，全量、GPU、固定/新增随机、存读档及真实回放通过。
- G051a 已完成首个字符串 AOT 切片：native profile 确认固定四场景未命中 `_inttostr`（`s67@161`），不做无实测收益的专用分支；实际热点由现有 `LetStrParts`/`DeclareStrParts` 进入原生块，复用统一 `eval_str_parts_into`、十进制边界与 scratch，成功才写变量并推进 PC，失败精确回退。普通/分段循环和直接链均支持。生成 33 处写入、27 个含字符串写入的原生站点，14 个站点实际执行 1,447,279 次；四场景原生指令 +1,417,336，动态占比 87.63%→88.45%，链数 -16.6%。默认/AOT 单测、unfused/capped、存读档、固定/新增随机及真实回放通过。
- G051b 已完成预绑定 CG 原生融合：graphics profile 测得设置初始化约 3,500 次 CG/帧、宿主约 2 ms；`Plan::Cg` 的运行时与原生执行共享 `apply_compiled_cg`，完整保留动态 ID/IDNO、参数、offset/取负、scratch 和失败回退。29 个生成站点中 16 个实际执行 979,069 次；四场景原生指令再 +1,495,479，动态占比 88.45%→89.33%，链数再降 23.7%。默认/AOT 单测、unfused/capped、存读档、固定/新增随机及真实回放通过。
- G051c 已完成 CGACT 参数绑定与原生执行：四组 ID/IDNO、slot 和普通参数进入索引化 `CgActPlan`，归档 tag 28 保持 `Op<=24` 字节；运行时与原生共享 `apply_compiled_cgact`，宿主仍负责固定优先级和像素语义。完整 profile 找到 13 个动态站点，采用 960 个原块 + 最多 32 个 CGACT 保留块，实际生成 973 块，11 个站点执行 7,852 次；原生指令净增 16,294，动态占比 89.3257%→89.3351%，链数增加 7,852，孤立站点邻接仍待后续优化。默认/AOT 单测、unfused/capped、存读档、固定/新增随机及真实回放通过。
- G051d 已完成有界不可变路径 intern：CGACT 以原始 ID 内容缓存 `ParsedPath`，IDNO/目录路径保持原规范化，容量 4096，缓存不进入存档；四路径临时 Vec 改为固定数组。真实四场景 hits/misses 为 4,579/610、3,191/596、6,990/616、3,219/599，命中率约 88–92%，缓存约 600 项；菜单 CGACT 宿主样本下降约 5–11%，整帧噪声不记为收益。容量、内容复制、同名/改字、GPU、固定/新增随机、存读档及 normal/unfused/capped 回放通过。
- G051/G051e 已完成按钮与路径专项：四场景原生指令较 G050g 增加 2,929,109，动态占比 87.6288%→89.3351%（+1.7063 pp），原生链下降 36.26%，间接分派下降 8.08%；路径 intern 命中 17,979/20,400（88.13%）。三轮无 profiler 回放已记录帧分布，生成 Rust +11,789 字节、YUIR +45,573 字节。初始化五步峰值中位数仍为 46.01 ms，标题 close-1 与菜单/查询长帧尚未达到正式优化目标，明确移交 G052；本专项 normal/unfused/capped、存读档、逐片固定/新增随机及真实回放全部通过，无未解释回归。
- 下一实现项 G052：进入Ⅱ的初始化与资源专项。先对五步初始化和 close/query 长帧做同口径资源归因，构建期资源集与首用顺序、首用前读取/解码和预算上传；随后优化轻量空/纯色表示、批量 CGEND 与局部失效。FILE 重绑只复用不可变解码结果，不跳过命令或缓存可写图层；继续核对 1.1.0 初始化降低 ≥50% 的硬门槛及 30/25/35 ms 正式目标。
- G052a 已完成空文件画布轻量化：不可变 Snapshot 由完整 RGBA 改为带独立 padding 的 FrozenFill，仅 `(0,0)` 绘制透明灰，扩展区清成不透明黑；CPU 合成、像素查询、SAVE、MEIDO 物化与 GPU 路径保持同一输出。真实 `open-0`/`config-0` 首开上传由 3 次 9,437,184 字节降为 0，渲染峰值 14.713/13.168 ms 降至 3.012/2.676 ms；全量、GPU、固定/新增随机、存读档及 normal/unfused/capped 回放通过。
- G052b 已完成有界冻结内容复用：标题回放 135 次 `cg/bg/black` 新分配均为相同 RGBA；GPU 以资源名+内容哈希索引最多 8 个最近使用条目，命中后逐字节复核，避免碰撞错图，条目纳入资源统计并随 transient 清理。多处 3.15/6.31 MB 上传降为 0，`warm-enter` 峰值 9.796→3.316 ms、菜单 `back-1` 10.851→5.543 ms；全量、GPU、固定/新增随机、存读档及 normal/unfused/capped 回放通过。
- G052c 已收口查询重复解码：CGINFO COLOR/ONMOUSE 对 Asset 优先复用 renderer ResidentAssets，缺失时才回退独立 sampler；预热新增实测 `cgsys/title/back_43/back_53`。标题 close-1 的 1,854 次查询由 27.746 ms 降至 2.000 ms，整帧峰值 76.788→44.736 ms，脚本与声音长帧仍需继续处理；全量、GPU、固定/新增随机、存读档及 normal/unfused/capped 回放通过。
- G052d 已完成热边直连扩展：真实 close/profile 显示按钮与精灵热块低于旧 150,000 阈值，`MIN_LINK_SCORE` 调整为 50,000；同一 YUIR/973 块生成链接入口 100→151，四场景间接分派合计减少 2,519,333 次（约 8.5%），原生指令与链数不变，Rust +18,194 字节。三轮标题 p50/p95/max 中位数 1.424/8.244/49.352→1.388/7.714/45.619 ms；菜单 p99 和离群峰值不作收益结论。默认/AOT、GPU、固定/新增随机、存读档及 normal/unfused/capped 回放通过。
- G052e 已完成同脚本静态 GOSUB 首块直连：从 `builder.calls` 收集 LabelTarget，仅链接已编译同脚本 callee，跨脚本/未编译目标保持原路径；callee 只执行首块，不递归展开链接，避免调用栈增长。链接入口 151→161，四场景间接分派再减少 192,958 次，原生指令与链数不变，Rust +2,578 字节；默认/AOT、存读档、固定/新增随机及 normal/unfused/capped 回放通过。
- G052f 已完成中频热边覆盖：跨脚本调用在 50,000 阈值无新增生产边，支持代码撤回；按真实分派将 `MIN_LINK_SCORE` 调至 20,000，链接入口 161→269，四场景间接分派再减少 1,786,828 次，原生指令与链数不变，Rust +31,213 字节。存读档、固定/新增随机及 normal/unfused/capped 回放通过；不再以单纯降阈值作为后续专项。
- G052g 已完成两组各 20 轮资源生命周期验收：设置开关的节点/表面/纹理/GPU 字节/所有者/冻结中位数全部不变，RSS +0.30%；存读档与 CG 鉴赏对应指标全部不变，RSS +2.74%（均低于 5%）。GPU 完成后才回收、池上限、同版本存读档和场景恢复均通过，无未释放代或无读者冻结增长。
- G052h 已收口 Switch 构建与回放：resample 在既有 36 字节 uniform 内推导右下端点，DKSH 41 阶段通过；循环 IR 判定跨主机/Horizon 共享，AOT 归档可完成 ARM64 安装。AOT 与默认解释器版 ELF/NSO/NPDM/NACP/NSP 均构建并核验；全量、GPU、固定/新增随机、soak、同包存读档及 normal/unfused/capped 四场景通过，渲染行为与诊断一致。
- G052i 已完成完整首窗音频流预热：后台独立 loader 预读固定 SE/BGM/语音，保留 Vorbis 解码器、压缩流游标与 PCM 窗口，最多 8 项，转移后重绑统计且不进存档；Engine 退出回收线程。96,000 帧双声道及窗口丢弃逐样本一致。最终 close-1 声音解码 11.713→0.141 ms、整帧 45.607→38.021 ms，脚本、诊断、像素及四组合回放一致。
- G052j 覆盖率冲刺已暂停，未提交的 wrapper/扩块实验全部撤回；先吸收逆向与双运行证据，清零 yu-rt、渲染和存读档的未解释差异，再完成历史重放清理、异步失败恢复、Q1–Q6、发布级本地验收与 Switch 真机验收。原生动态 ≥95%、初始化改善 ≥50% 及 30/25/35 ms 性能目标最后依据本地与真机数据回补，Goal 不提前完成。
- G053a 已完成 `shift_end` 三态化：`Uninitialized/Full/End` 分别表示惰性初始化、全量写入与稀疏有效长度，消除 `usize::MAX` 同时充当两种哨兵的歧义；克隆重置、全量/稀疏写入和缩放截断语义保持。干净 worktree 的 workspace、固定/新增随机、存读档和 normal/unfused/capped 四场景全部通过。
- G053b 已收口预热上传预算：`warm_upload_budget_us` 默认 2,000 微秒，`warm_upload_max_bytes` 默认不限；0 微秒清空并关闭预热请求，时间边界按微秒判断，超字节项仅跳过预热上传并保留按需加载。关闭、默认、饱和、超预算及真实请求均有专项覆盖。
- G053c 已删除 `replay_snapshot` 软件历史重放及独立计数：SAVE/CGINFO 只读冻结读回或精确副本链，二者缺失时保留 `wanted` 并延迟重试，不再用当前帧重建历史像素。专项覆盖无读回时返回空且后续观察仍请求同一 CopyId，完整 engine 测试通过。
- G053d 已修复资源失败恢复：`asset.missing` 每帧最多重读一次，终端解码错误保持缓存；失败键可在后续帧重新预热，异步成功结果可替换旧失败并用于上传提升，不再被 cached 早退或完成丢弃阻断。同步晚到、异步晚到及损坏资源不重复读取均有专项覆盖。
- G053e 已把历史图像日志压缩从进程级 `YU_GFX_COMPACT_IMAGE_LOG`/`OnceLock` 迁移为 `GfxConfig::compact_image_log`，每个 `GfxState` 独立配置，默认仍关闭。4,096 条已烘焙日志专项验证默认保留、显式启用后下一帧清除。
- G053f 已补齐 LINT/LINT2 读取对照：标量 CG 的 11/22 与批量编号 CG 的 1/1 均按原槽返回，不互相串值；两条路径的缺失层查询均返回 0。生产代码未发现仍依赖 Debug 字符串分派的落点。
- G053g 已将 `screen_history_builds` 更名为 `screen_snapshot_requests`：该值统计不可变屏幕快照请求（含缓存命中），不再与已删除的软件历史重放混淆；既有冷路径与矩阵历史断言保持。
- G054a 已完成默认/AOT 工作区、ARM64/NSP 与同包存读档：两种构建均为 ARM aarch64 static-pie、NSO0、META、16 KiB NACP、三文件 PFS0 和 41 阶段 DKSH。`save_roundtrip` 按编译期 `YU_AOT_RS` 区分原生断言，默认与 AOT 均通过；默认解释器四场景与 AOT 的 opcode、审计、逻辑命令、诊断和像素一致；长期资源与 200,000 周期 soak 通过。发布级 1,000 万随机仍在运行，Goal 不提前完成。
- G054b 已在当前候选 `c74e8cc` 完成组合复验：workspace、固定/新增随机、同包存读档、GPU 矩阵、条件穷举和四组合全部通过；默认/AOT ARM64/NSP 已按当前版本重建并核验最终哈希。发布级 `[110000,10110000)` 随机正在运行。
- G054c 已在 `0b51c00` 完成 RECTPAINT/MERGE 修正版组合复验，脚本、诊断、逻辑命令和像素均一致；默认/AOT ARM64/NSP 已重建并核验。发布级随机已切换到该基线并正在运行。
- G054d 已在 `5740dcf` 完成 E/A、CGACT 与 BNO 修正版组合复验，四组合脚本、诊断和像素一致；默认/AOT ARM64/NSP 已重建并核验。发布级随机已切换到该基线并正在运行。
- G054e 已继续渲染行为收口：TRANSITION 扩展为资产、副本、裁剪、填充、文字、组和屏幕七类来源，GPU 按 ID3 目标行宽处理奇数标量尾；主屏幕组的 RECTPAINT/ROTATION 保持不支持诊断且不破坏可见层。`screen_contract_key` 改用输入代际，删除每次全量 Pass、copy/image 日志和文字哈希，保留日志的冻结与精确重放职责。
- G054f 已闭合 CG 参数复合写入：`ArgValue` 在解释与编译 CG 中保留操作码，Gfx 按 live 属性执行 `*=`/`/=`，随后应用原范围钳制，`/=0` 保持不变。五种操作码及零除向量通过；其他域仍保留明确的不支持诊断，等待各自逆向证据。
- G054g 已修正 BNO 字格边界：`ImageGlyph::paint` 与 `GlyphImage::draw_onto` 在任何写入前检查右/下端点，越界整格拒绝并保持目标不变，与 `bno_command_vectors` 一致；独立 Model 同步该规则。GPU Normal 逐像素合成区分 MMX/标量及 `src_R` 因子，opaque masked job 以双阶段逐通道混合关闭该渲染 Open 项。
- G054h 已实现 `FPS[SKIP]`：每次 tick 消耗一次标志，复用旧输出，保留 `last_frame` 与 baked pending，Switch 只呈现实际合成帧；真实 Engine 用例证明跳过帧不清 dirty，下一帧重新合成。当前 RE 中的字格、CG 复合写入、Normal masked 与帧跳过 Open 项均已关闭。
- G054i 已完成 `8136bf5` 候选的主要本地验收：固定 10,000 与增量 50,000、AOT/默认存读档、资源生命周期、长期 soak、normal/unfused/capped/capped+unfused 及默认解释器四场景全部一致；renderer ignored、engine ignored 与条件穷举通过。AOT 与默认完整包均已重建并核验，默认最终包 RomFS 存读档通过；后续发布级随机任务被终止，没有形成通过结果。
- G054j 已同步 `15f092d`/`36e22dd` 的真实游戏二进制证据：软件主路径采用 `KernelBuild::Game`，CPU 网格、行、capture、TRANSITION 与合成器行为向量在两个运行时的证据均闭合，首行非零 `mm3` 由带入口状态的内核模型单独验证。GPU Normal MMX 删除 SDK 的 `src_R` 泄漏公式，改用游戏版 `A<256`/`A>=256` 逐通道内核；8 个游戏版 capture 像素在固定管线 ±1 残差内通过，源红色不影响 G/B 的性质测试通过。GfxState 组合成与矩阵模型仍是旧浮点实现，masked ±1、其他 GPU 混合模式及首行 `mm3` 入口状态已明确重开，不再沿用 G054g 的关闭结论。
- G054k 已补齐 `ResidentAssets` 的透明通道元数据：RGBA 插入、普通替换和资源移除会同步更新共享的 `alpha_channels`，`resident_assets_track_source_alpha_channel` 覆盖发布、替换与清除。该切片不改变渲染行为，为后续 GfxState/矩阵迁移提供所需元数据。
- G054l 已修正非 Normal 裁剪合成：`FrozenSurface::pixel()` 使用局部坐标，避免 `origin` 被重复加入；非 Normal 裁剪资产改用游戏版 `RowKernel`，COPY2 同步源透明标志。`non_normal_composite_uses_cropped_asset_origin`、固定混合、固定 10,000 组及增量 `[40260000,40310000)` 50,000 组（19,759,540 条命令，unsupported/skipped/replay=0）通过。
- G054m 已完成 VARINFO 通用原生化：解释与 AOT 共用 `apply_compiled_varinfo`，`Sink::VarInfo` 覆盖 TYPE、DIMNUM、DIMSIZE、LENGTH、STRTYPE 与三种 SEARCH，失败保持精确回退；`compiled_varinfo_stays_in_native_blocks_and_advances_pc` 通过，默认/AOT `yu-rt` 255/257 项通过。真实 AOT 链接入口 269→270，四场景原生命令 154,465,800/161,223,709，动态覆盖率 94.9596%→95.808365%，已达到 ≥95%；`menu-config` 原生命令 +535,402，`s0@2890` 不再退出原生链。normal/unfused/capped/capped+unfused、默认解释器及默认/AOT 存读档（21.81s/22.44s）全部一致。
- G054n 已完成多返回值 `RETURN` 原生化：`Sink::Return` 不再限于单个返回值，返回前按顺序求值并原子写回 caller，失败保持回退；`multi_value_return_uses_shared_native_sink` 通过，默认/AOT `yu-rt` 257/259 项通过。AOT：594 脚本、973 原生块、49 原生循环、279 链接入口；四场景原生命令 154,923,665/161,223,709，动态覆盖率 96.092359%。normal/unfused、capped/capped+unfused、默认解释器及默认/AOT 存读档（21.11s/21.29s）全部一致。主块预算 960→1,160 的实验未带来稳定长帧收益且增加 guard，已撤回。增量 `[40310000,40360000)` 50,000 组、19,758,220 条命令通过，unsupported/skipped/replay=0。
- G054o 已完成 GfxState Composite 与矩阵参考模型迁移：组/屏幕冻结合成按游戏版 `RowKernel` 行作业执行，子组不透明（`img+0x7e=0`，含 alpha 字节），图片层 flag 来自资产透明通道元数据，`FILE=''` 画布标记透明；矩阵 Model 改为独立行作业 `blend::Job` 并通过游戏版全部混合证据，浮点参考删除，MODE=2 的 CPU 路径统一为 CPU 内核。`yu-gfx` 90、`yu-engine` 215、`yu-render` 149 项及 GPU 命令矩阵、穷举、seed、soak、固定 10,000 组与增量 `[40360000,40410000)` 50,000 组（19,759,923 条命令）通过，unsupported/skipped/replay=0；四组合与默认回放一致，精灵图哈希不变，默认/AOT 存读档通过。设置长帧仍约 43–46 ms，性能门槛未达成。
- 下一实现项 G054p：`copy_log`/`image_log` 最后读者的历史重放清理（单一路径 §3.6），随后恢复发布级本地验收（发布级随机、ARM64/NSP 重建）；初始化/首次退出/再次退出 ≤30/25/35 ms 依据本地与真机数据最后回补。

## 固定范围与证据

1. 目标语义是 **Euphoria HD Remaster 使用的 YU-RIS 0.474 游戏构建**。`RE-EUPHORIA.md` 的 `[S]/[U]` 为已证实行为，`[C]` 决定实际优先级，`[M]` 只解释意图，`[?]` 不得写成已证实结论。
2. 不做 Windows 运行时、微脚本、截图或 GDI 差分核验，也不把它列为外部发布缺口。已逆向公式用独立数学参考和 Unicorn 向量验证；实际游戏用固定输入、关键帧、CGINFO、存读档及长期回放验收。
3. RESIZE 填充、BNO/FONT、两条 SIZE2 舍入路径、SIZE4、SAIDO 和 ROTATION=1 已由静态反汇编/Unicorn 闭合，证据见 `RE-EUPHORIA.md §7.7b–§7.9a`。编译语料只在 SAIDO SET=32/128、RZ=0 处出现证据；SD/RZ 存档不夹取，高增益与 ROTATION 属 reachable-by-state，必须保留，绝对不可达需完整官方运行 trace。ROTATION 的 RZ 会被效果写入并随存档保存，不能证明不可达。原版没有预烘焙位图 Atlas；本 port 的普通/位图字体布局与栅格化是独立契约，验收布局性质和人工核准关键帧，不追求 Windows GDI 像素一致。
4. 保留现有通用能力；TRANSITION2、RID、未使用着色器混合及其他语料未命中功能不安排新的 2.0.0 适配。若真实回放命中缺失语义，立即重开对应项。
5. Switch 正常路径只用构建期 AArch64 AOT，无 JIT、动态可执行内存或运行时重新 lower。2.0.0 尚未发布，不兼容旧版归档、存档或 AOT ABI；同版本存读档必须精确保留可恢复状态。

## 固定架构

四个深 Module 复用现有 crate，Interface 小而稳定，复杂语义留在 Implementation 内；不搬目录、不增加并行生产管线。

- **Script Compiler / Runtime**：构建期完成解码、参数绑定、控制流验证和可移植 IR；生成原生控制流、变量及宿主调用。运行时只维护 0.474 的任务、IF/LOOP/GOSUB、变量、调度和图形状态。原生代码在相同命令边界更新相同可观察状态。
- **Asset Runtime**：按内容键和代际提供不可变 RGBA、尺寸和加载状态；读取、解码、上传分别计量。`CG[FILE]` 每次都发布新图层版本并执行规定的重置，但固定资源可复用已解码像素，禁止重复解码和按可写图层缓存结果。
- **Surface Runtime**：每层一个当前逻辑版本；命令期冻结全部输入、参数及顺序并发布结果。写时复制、不可变旧版本、空表面、文字像素、组依赖和同步读取共用一套所有权。物理分配与逻辑发布分离，延迟结果必须可恢复。
- **GPU Renderer**：只消费冻结版本和有序 Composite，负责局部失效、批量编码、最终合成、读回及完成后回收。它不重新解释 CG 语义、不按图层名查当前源、不展开历史。CPU 独立参考只用于测试；软件生产路径按 H1–H4 核销。

## 执行队列

### Ⅰ · 0.474 正确性纠偏（当前 P0）

按依赖顺序交付，每项同步改独立参考、随机模型和真实回放，不用“游戏未触发”代替已证实差异的修复。

1. **CG 生命周期**：缺失层无 FILE/RID 不创建，返回值、诊断及 `FILE=''` 的 1×1 透明层符合 0.474；消除设置退出 9,696 个伪节点。E=0 在帧规划前跳过，零尺寸保留逻辑状态但不分配纹理/Pass，Alpha=0 只省略不可见绘制。
2. **像素内核**：按逆向逐整数实现四种 MERGE/MERGE2，包含 opaque-source MERGE2 分支、低字节回绕和精确舍入；所有解码出口统一把 Alpha=0 归一化为 RGB=128。RESIZE 扩展区填 `(128,128,128,0)`；SIZE2 明确选择并测试 direct/threaded 舍入路径，SIZE4=4 实现实际整数箱式滤波及两条 CPU 舍入路径（未用的 SIZE4=1 另有部分写出规则），SAIDO 实现完整 SET 域（含高增益递减），ROTATION 按 96 组内核向量保留完整实现；两者均不因语料稀疏而删减分支。REMALLOC 复用分配但仍执行内核。固定管线 MODE=2 改为 ZERO/INVSRCCOLOR/REVSUBTRACT。独立向量直接来自 `RE-EUPHORIA.md`，不得从生产实现生成预期。
3. **文字与图像同面**：TEXT 只选择层，不清像素；PageClear 清零整个当前文字层表面而非仅清字形列表；普通文字、位图文字和后续图像操作保持命令顺序。补脚本改字、位图字、图像→文字→清页和 COPY/SAVE 读取。
4. **状态时序与 CGACT**：分离 pending/live E/A；普通 CGACT/FILE/RESIZE/SIZE 保留 pending 到帧边界，组 CGACT 与组 SX/SY 提前提交，相对 A 基于 live，CGINFO 读 live。CGACT 按固定优先级只选择一个像素操作，SIZE/MEIDO 成功后终止本条命令；不得实现 SIZE→MEIDO→RECTPAINT 链。普通坐标 clamp 到 w−1/h−1，只有指定 12 个关键字保留原始有符号区域。COPY 保留目标 pending E，COPY2 纯像素和 SAVE 命令期捕获分别验证。
5. **收尾**：复杂子层独立求值，静态子树缓存，局部版本向祖先传播；删除受影响旧日志、重放、重复状态和全量屏幕哈希。以 X1/X6、H1–H4、C1–C4、E1–E8 和真实设置/按钮/字体/存档回放退出本阶段。

### Ⅱ · A4/A5/A8 脚本与初始化性能

AOT 深化按真实语料收益排序，不再只以原生块数判断收益：

1. **按钮与路径热点**：融合 `_inttostr`、整数转十进制、字符串拼接和层路径规范化；稳定字符串/路径 intern，预绑定 CG/CGACT 参数及源/目标槽。保证脚本改字、错误和读档恢复语义，消除每帧临时字符串与重复查表。
2. **初始化与资源**：构建期资源集和首用顺序，首用前读取/解码、预算上传；FILE 重绑只复用不可变解码结果，不缓存可写图层或跳过命令。轻量空/纯色表示、批量 CGEND 和局部失效共同降低设置开关长帧。
3. **完整原生控制流**：break/continue 的 IF/LOOP 深度恢复、嵌套回边、静态 GOSUB/RETURN、GO 标签深度及任务让出；之后做归纳变量、跨片段 forwarding/CSE/DCE。LOOP=-2、超深 break/continue 和字符串 4 KiB 溢出按 `RE-EUPHORIA.md §15.3a` 区分有效语义与原版内存破坏。合流、别名、异常、让出、存档和宿主屏障前物化。
4. **系统变量与数值边界**：75 个根写入分为 24 个专用存储与 51 个通用输入计数器写入。前者清零/空串并走专用 setter 清窗口事件、菜单码、键鼠锁存或文字上下文，不触发窗口/菜单命令，也不清层或重建字形；后者按 `RE-EUPHORIA.md §15.4a` 保留 `_INP` 索引限制、状态相关的正数写回及后续事件更新，不能注入输入或与 LAST 锁存混淆。整数环绕、`INT64_MIN/-1`、NaN/Inf 转整数等按 §15.3a 向量验收；LOAD 变量恢复不经过 LET 副作用分派，图像 LOAD 只重建 w/h/像素和默认图像属性。
5. **跨指令与常量**：常量池、字符串折叠、借用和路径/数字拼接优先；纯整数常量传播和死写消除沿用 G046 lowering。删除已被原生实现替代的分派和变量读写，不保留双份计数或影子执行。

退出：C4/X5 的 unfused/capped 四组合逐步差分、恢复、同版本存读档、固定真实场景和固定随机全过；报告原生动态占比、直接与间接分派、VM 自耗、字符串/路径分配、解码/上传、帧分布、代码体积和生成成本。达到硬门槛并证明优化没有只移动瓶颈后进入Ⅲ。

### Ⅲ · 统一架构上的资源、长尾与工程收口

| 专项 | 完成条件 |
|---|---|
| R1/R4/R5 | 动态文字样式、遮罩转场、失败重试、同名重建及异步持有均在统一版本管线验收；剩余软件生产依赖有明确删除证据。 |
| L0–L3 / Asset | 两组各 20 轮及长测定位首读、解码、上传、空操作、缓存抖动和集中释放；代际全链可追踪，GPU 完成后才入池，内存与物理资源趋稳。 |
| A1/A2/A3/A6/A7 | 热边直连、稳定槽位/数组、版本化结构化 IR、预生成索引/翻译依赖、短静态调用特化均按真实收益完成；正常路径无 generic/unbound/运行时 lower。 |
| Q1–Q6 | 消除跨 crate 配置路径耦合、Debug 字符串判断、`shift_end` 哨兵、LINT/LINT2 分歧和计数歧义；预热/上传预算配置化并测关闭、默认、饱和及超预算。 |

### Ⅳ · E1–E8 / S1 发布验收

统一执行完整支持矩阵、条件穷举、属性、固定 10,000、新增探索、永久案例、长序列和长期资源压力；再做人工核准真实关键帧、默认/AOT 工作区、ARM64 ELF/NSO/NPDM/NACP/NSP 和 Switch 实机。Windows 差分不属于验收。所有技术表硬门槛及专项通过方可结束，有缺口逐项重开。

## 每轮执行协议

1. 先核对本文、技术表、`git status --short --branch`、Goal 最近提交及其后差异、`origin/main`。只沿当前里程碑选择一个可验证切片；定位后进入实现，禁止无限细分纯分析/文档轮。
2. 正确性迁移同步更新专项、独立模型、生成器和合法缩减；每次提交固定 10,000 组，每轮迁移至少 50,000 新序列。仅复跑受影响昂贵检查，真实命令必须实际消费新路径，跳过和不支持单独计错。
3. 每项独立提交并推送 `origin/main`，核对 SHA，保护并行改动和暂存区。密钥、游戏资源、原始轨迹、截图、归档与 NSP 留在本机；发布及 tag 另行授权。
4. 文档只保留现行设计、门槛、最近证据、缺口和下一入口。历史用 `git log` / `git show <SHA>:docs/RENDER-2.0.md` 追溯；新证据推翻旧假设时先改本文再改代码。
