# Switch 2.0.0 · 定型设计与技术验收

[GOAL-2.0.md](GOAL-2.0.md) 管理队列与状态。本文只保留现行设计、硬门槛、复现入口和最近证据。完整语义与渲染逆向依据为 [RE-EUPHORIA.md](RE-EUPHORIA.md)（渲染管线与契约见 §8.2）；历史测量用 `git show <SHA>:docs/RENDER-2.0.md` 追溯。路径相对 `engine/crates/`。

## 1. 语义权威与 2.0.0 范围

1. 以 Euphoria 游戏内 0.474 构建为权威；SDK 构建用于交叉证明。逆向 `[S]`、真实指令 Unicorn `[U]` 和语料 `[C]` 优先于上游 0.495 规则、旧实现注释及实现推断。
2. 不做 Windows 运行时、微脚本、截图或 GDI 差分。正确性来源是静态控制流/整数公式、Unicorn 向量、独立数学参考、真实游戏回放和人工核准关键帧。参考执行器不得调用生产像素内核生成预期。
3. 已证实的六项结论直接采用：SIZE2 不建立新别名；COPY2 命令期复制并持有独立像素；MERGE 读旧源/目标后原地写；TEXT 与图像共用表面且无独立底图保留；SAVE 在命令位置捕获；物理缓冲分配策略可按本 port 优化，但可观察结果必须一致。
4. RESIZE、BNO/FONT、两条 SIZE2 路径、SIZE4、SAIDO 和 ROTATION=1 已静态/Unicorn 闭合，公式和向量见 `RE-EUPHORIA.md`。编译语料只在 SAIDO SET=32/128、RZ=0 处出现证据，但 SD/RZ 存档不夹取，高增益和 ROTATION 属 reachable-by-state，兼容实现须保留，绝对不可达需完整官方运行 trace。ROTATION 的 RZ 可随效果写入与存档保存，不能排除运行时命中。原版没有预烘焙位图 Atlas；本 port 字体栈负责普通/位图文字布局与栅格化，作为独立契约验收，不要求 GDI 像素一致。

## 2. 命令、图层与像素协议

### CG / 图层状态

- 缺失图片层没有 FILE/RID 时，CG 不创建节点，A、E 及其他属性均不例外；`FILE=''` 才创建 1×1 `(128,128,128,0)` 透明灰像素。创建还要求 0.474 规定的 Z，错误模式按 ERROR 配置处理。删除旧 A-rule 及其参考模型分支。
- FILE 在已存在层上同步换成一个新逻辑内容代，执行尺寸、文字及相关状态重置；可以共享不可变解码缓存，不能复用上一个可写图层版本。RID 是唯一原版对象别名，Euphoria 未使用，2.0.0 不新增其资源树实现。
- E/A 分 pending 与 live。CG 普通属性写入只改 pending；普通 CGACT/FILE/RESIZE/SIZE 不提交，帧边界、组 ID 的 CGACT 和组 SX/SY 才冲刷整棵树。相对 A 基于 live，连续相对写不累加 pending；CGINFO[E/A] 与帧合成读 live。COPY 保留目标 pending E，完整状态表见 `RE-EUPHORIA.md §7.1a`。
- E=0 的层在进入帧 Pass 规划前排除；隐藏不跳过 CGACT 写入。零尺寸层保留 ID、属性、存在性和空内容版本，但不创建纹理或 Pass；Alpha=0 可省略最终不可见绘制，不能省略后续可读取的表面写入。
- CGEND 解除路径所有权。 frozen copy、组、文字、保存读回和在途 GPU 工作各自持引用；最后读者释放且 GPU 完成后才入池。同名重建和 FILE 重绑使用新代际。

### CGACT / 文字 / SAVE

- CGACT 使用 0.474 固定关键字优先级，一条命令最多执行一个像素操作；SIZE/MEIDO 成功后立即结束，不得顺序执行后续 MEIDO/RECTPAINT。ID 只解析一次。普通 X/Y/X2/Y2 clamp 到 w−1/h−1，只有指定 12 个几何/混合关键字保留原始有符号区域，RECTPAINT/TEXT 不在其中。空区域按具体操作处理：反向 RECTPAINT3 可设置透明标志，反向 MERGE2 不改变标志，不能统一短路。
- 一般区域端点包含 X2/Y2；RESIZE 例外，X/X2/Y/Y2 分别是左/右/上/下相对扩边或裁边量。COPY 复制像素及逆向列出的 live/pending 属性，COPY2 只复制像素；二者都先 clamp 普通区域并输出紧凑 w/h，冻结命令位置，源随后改写、销毁或同名重建不影响副本。后续操作、SAVE 和读回只消费副本逻辑尺寸，不恢复源 canvas 或补透明 padding。
- MERGE/MERGE2 严格按 `RE-EUPHORIA.md §7.5` 四条整数公式执行，包含 S=256 的 MERGE2 专用分支、除法舍入及所有结果低字节回绕。禁止以 saturating/clamp 替代。
- TRANSITION 按 `f=min(SET,255)+1` 分三段，四通道共用同一整数规则：`f<128` 为 `A+((B−A)·f>>8)`，`f=128` 为 `(A+B+1)>>1`，`f>128` 为 `B+((A−B)·(256−f)>>8)`；负数使用算术右移，不能用旧的 Alpha 加权插值或普通中点公式替代。
- RESIZE 填透明灰；SIZE2 direct/threaded 舍入分别验证，默认 Modern 固定使用 threaded，direct 仅属显式 Legacy profile。SIZE4=4 实现实际整数箱式滤波、宽度比和 X/Y 偏移，默认 `r=2` 使用 pavgb，divide 仅属显式 Legacy；通用比率保留 signed 16-bit 累加回绕和低字节存储（未用的 SIZE4=1 只写部分输出）。SAIDO 实现完整 SET 域（含语料中的 32/128 与高增益递减），ROTATION 按原版 96 组内核向量保留完整实现。ROTATION 在命令期生成不可变 Snapshot，GPU 不重新解释像素；自身负角度使用新分配的 `0xCC`，复用目标保留原像素。SAIDO 的 SET 前端只有 0…256 无符号检查，不会夹到 32/128；RZ 没有范围检查。两者都属 reachable-by-state，不得因语料少而删减分支。REMALLOC 复用原分配但仍运行像素内核，向量见 §7.7b–§7.8c。
- 每个图片解码出口把 Alpha=0 的像素归一化为 RGBA `(128,128,128,0)`；空文件 1×1 透明层同样遵守。`FILE=''` 同时指定 SX/SY 时，仅 `(0,0)` 保留该透明灰，所有扩展像素为 `(0,0,0,255)`，并发布可后续改写的不可变 Snapshot。RECTPAINT2 只改 Alpha，因此透明 RGB 和扩展区都可通过后续命令观察。
- TEXT 选择文字层但不清空。普通字体和 BNO 所选字体槽各自完成布局/字形生成，随后向同一可写表面顺序绘制。Euphoria 的 BNO=1 使用 ANTIALIASING=0、BOLD=0、默认 DRAWMODE=0：1-bpp 路径写整个字格，墨迹为前景色、非墨迹为背景色，Alpha 均为 255；可选 DRAWMODE=1 才只写墨迹并保留非墨迹目标像素。字格越界整体拒绝，不做 source-over。PageClear 将当前文字层整个表面清为全零 RGBA，同时清理文字派生状态；页满停止前进但不自动清页。
- CGINFO[COLOR] 的 SET/SET2 是图层本地坐标，直接索引当前 CPU 表面并打包 `B|G<<8|R<<16`；负坐标或 `x>=w/y>=h` 返回 −1，不减图层 X/Y。ONMOUSE 系列仍使用世界坐标。
- SAVE 捕获命令执行时 ID 对应层的完整冻结版本，不等待帧末、不做整帧软件重建。Euphoria 的 112×84 是脚本预先缩小的源，保存的是当时内容。
- LOAD 不是整机快照：变量 LOAD 只写已声明变量且不触发 LET 系统变量副作用；图像 LOAD 立即重建目标层，只恢复 w/h/像素，其他保存头字段丢弃，新图像为 live E=1/A=256、pending 清零。任务、控制流、文字进度、声音、随机数和输入锁存不由 LOAD 隐式恢复。本 port 同版本全游戏快照必须按 `RE-EUPHORIA.md §9.2` 显式保存这些状态及冻结图层版本，并验证读档后从下一条命令继续运行。

### 合成与混合

- 组与屏幕在命令位置固定有序子层、变换、裁剪、混合和内容版本。静态子树可缓存，复杂子层独立求值并在原 Z 位合入；任一不支持子层不得使整组退回历史重放。
- 固定管线严格使用逆向 D3D9 状态。wgpu 的 MODE=2 是 `ZERO / INVSRCCOLOR / REVSUBTRACT`，颜色为 `dst*(1-src)`。CPU 路径（软件主路径、GfxState 组/屏幕冻结合成）按 RE-EUPHORIA.md §8.2.3 的 CPU 内核逐行执行 `kernel(dst_row, src_row, A, w*4)`，MODE=2 为 `max(src−dst,0)`；独立 Model 以自己的行作业实现复现同一内核并通过同一份游戏版证据。Euphoria 实际只用 MODE=1，已证实通式仍保留并测试。
- 未使用 shader 模式保留现状及明确诊断，不作为新增适配任务。层 Alpha 与像素 Alpha 的用途由对应命令/合成公式决定，不另造统一近似公式。

## 3. Surface 与 GPU 架构（X1、X6、H1–H4）

```text
CG / CGACT / WORD / SAVE
        ↓ 命令期冻结输入、属性、参数和顺序
发布不可变逻辑版本 ── 无读者：保留可恢复表示，可省物理计算
        ↓             小操作：按实测 CPU 直接执行
局部失效传播           大表面：GPU 合并编码、批量提交
        ↓
目标读回 / 同 tick SAVE / CGINFO 只等待目标依赖
        ↓
最终可见集合成 → GPU 完成 → 最后引用释放 → 资源入池
```

1. **一次解析**：Asset Runtime 把 FILE 解析为不可变内容键和代际；Surface Runtime 把图片、纯色、空表面、副本、裁剪、文字、组和屏幕解析为冻结输入。名称、路径和纹理 ID 都不是像素版本。
2. **一次权威写入**：`SurfaceEdit` 定义操作，`update_surface` 负责先读后写、写时复制和版本发布。独占且顺序安全时可复用物理存储；逻辑上不要求模拟原版 malloc/realloc。
3. **可恢复延迟**：有效版本至少持有不可变 CPU 像素、受保护 GPU 资源、固定代际可重载原始数据或完整不可变依赖之一。无法保证时在依赖失效前实体化。隐藏、0×0、1×1 和常量表面用轻量表示，不改变 CGINFO/SAVE/后续操作结果。
4. **局部执行**：本地内容/属性版本向祖先传播失效，缓存静态子树；不得以每帧全量日志、文字和 Pass 哈希构建 `screen_contract_key`。记录重算子树、缓存命中及无关全量遍历次数。
5. **有界依赖**：无读者且完全被覆盖的写入可消除；完成后断依赖，限制依赖深度、在途资源和缓存字节。禁止逐命令提交、普通图像操作整纹理读回及 CPU/GPU 反复搬运。
6. **单一路径**：已迁移操作进入旧日志/历史重放为 0，冻结后回查当前源为 0，保存整帧软件重建为 0。逐项核销 `push_copy_log`、`push_image_log`、`replay_snapshot` 等最后读者并删除废状态。GPU 与独立 CPU 参考消费同一冻结语义，但数学预期独立实现。
   现状（G054p）：像素操作只有 `update_surface` 一个执行权威。命令期因源像素未驻留而进入 `image_log` 的操作，在下一帧 `FrameStart` 按日志顺序经同一 `cgact_image` 路径重试（`retry_deferred_image_ops`：与更早仍推迟操作共享图层的后续操作保持在其后，重试期间后续同层操作临时离开日志），成功即离开日志，渲染器不再重放；`FX/FY/FX2/FY2` 区域在命令期按百分之一像素执行（`scaled_hundredths`），删除帧期按图层位置小数重算区域的 0.495 旧规则；同一目标上相同缩放读取相同源像素时复用当前冻结版本。真实四场景锚点 `image_log`：sprites/hover 0、title 3–4、settings 3（原 4/5/7）；`copy_log` 9–11 为屏幕拷贝与文字层列拷贝（文字像素属渲染器）。剩余日志读者：文字层来源的 SIZE/RECTPAINT、屏幕 `COPY2`。

## 4. AOT 与资产优化（A1–A8、C4、X5）

### 编译与执行

- 构建期完成指令/参数预绑定、结构化控制流、IR 校验和 AArch64 代码生成。正常脚本原生、预编译归档 IR 与绑定运行时覆盖 100%；generic/unbound/运行时 lower 为 0。缺包、损坏和 ABI 不匹配有诊断及安全回退。
- 原生控制流精确保留 `(script, pc, task, if_depth, loop_depth, gosub_depth, counters/limits, return slots)`。IF/LOOP/GOSUB 上限、LOOP 0、BREAK/CONTINUE、GO 标签深度和 RETURN 不恢复 IF/LOOP 等均按逆向执行。
- 优先融合整数转字符串、拼接和路径规范化，稳定 intern 字符串/路径并预绑定 CG 参数；再完成嵌套回边、静态调用/返回、归纳变量、跨片段 forwarding/CSE/DCE。屏障、合流、别名、异常、让出和保存点按规则物化。
- 常量折叠与运行时 `int_binary` 共用语义：除/模零返回 0，有符号整数环绕，`INT64_MIN/-1` 回绕，NaN/Inf/超范围浮点转整数返回 `INT64_MIN`，数组越界和未声明变量按 0.474 错误路径处理。字符串 4 KiB 与超深 break/continue 属于原版内存破坏，不伪造成截断/正常跳转；完整向量见 `RE-EUPHORIA.md §15.3a`。
- 75 个系统变量根写入分为 24 个专用存储与 51 个通用输入计数器写入。专用存储清零/空串并清窗口事件、菜单码、键鼠 LAST 锁存或文字上下文，不执行窗口/菜单动作，不清层或重建字形；通用写入保留 `_INP` 索引限制和状态相关的正数写回，后续输入事件继续更新同一计数器，不注入输入。逐站点表见 `RE-EUPHORIA.md §15.4/§15.4a`。
- 每个融合/链接前缀只执行一次。`--unfused`、`--pump-cap 200000` 及组合对照 PC、变量、栈、返回值、事件、等待、调度和首差；`--native-profile` 关闭时无额外分配。
- `LetStrParts`/`DeclareStrParts` 可进入普通及分段原生循环和直接链。原生写入复用 `eval_str_parts_into` 与同一 scratch，字面量、变量、数组、系统字符串和整数十进制共用既有语义；求值或写入失败不推进当前 PC，已成功前缀保持一次提交并由后续原路径恢复。
- 预绑定 `Plan::Cg` 使用同一原生规则。运行时 IR 与生成代码共享 `apply_compiled_cg`，包括动态 ID/IDNO、参数值、offset/取负、scratch 回收和宿主调用；失败时不推进当前 PC，不能在原生块外重复执行已成功 CG。
- `Plan::CgAct(index)` 将四组 ID/IDNO、slot 和参数存于 `CgActPlan` 表，保持 `Op<=24` 字节。运行时与原生共享 `apply_compiled_cgact`，只构造一条宿主 CGACT；固定关键字优先级、一次 ID 解析、冻结和像素操作仍由 `GfxState` 执行。PGO 对直接 CGACT 使用 100 次最低命中及独立成本权重，保留原 960 块并增加最多 32 块，避免新增站点挤掉旧热点。
- CGACT 路径通过容量 4096 的 `PathInterner` 按原始 ID 内容复用不可变 `ParsedPath`；IDNO 和目录路径继续执行完整规范化。缓存只保存 Arc 与原始字节副本，不拥有图层代际、不参与存档；同名销毁/重建、脚本改字和翻译后的不同内容不会命中旧像素状态。perf 的 `path_intern` 分别报告 hits、misses、entries。

### 资产与长帧

- FILE 命令语义不能被缓存跳过；缓存键指向不可变文件字节/代际，解码结果可共享，图层版本与可写状态每次新建。分开统计首读、重复读取、首解码、重复解码、上传、驱逐和重传。
- 构建期提取场景/菜单资源集、热点顺序、尺寸和下一场景提示；首用前异步读取/解码，上传受时间与字节预算约束。空文件、纯色、零尺寸和 1×1 表面不进入无谓 GPU 分配。
- 设置按钮的优化来源是 AOT 字符串/路径消除、无伪节点、空操作轻量化和局部帧失效；不跨帧缓存脚本有意创建的可写切片结果。
- 分启动、设置开/关/重开、剧情文字、菜单按钮、动画、大立绘、存读档和 CG 鉴赏报告 VM、分派、宿主、字符串、I/O、解码、上传、表面、GPU、同步及呈现。微基准和分派下降不能外推端到端倍数。

## 5. 正确性与探索（C1–C4、E1–E8）

### 操作 × 来源矩阵

矩＝参数化独立像素；例＝专项/局部组合；待＝待补；—＝该操作不接受此来源。图片默认驻留，文字含普通与位图；组/屏幕覆盖其合法子层。每新增来源同批扩展独立模型、生成器、缩减和真实后续消费。

| 操作 | 图片 | 纯色 | COPY | 裁剪 | 文字 | 组 | 屏幕 |
|---|---|---|---|---|---|---|---|
| COPY / COPY2 | 矩 | 矩 | 矩 | 矩 | 例 | 例 | 例 |
| RECTPAINT 系列 | 矩 | 矩 | 矩 | 矩 | 例 | — | 例 |
| HORIZONTAL / VERTICAL / REVERSE | 矩 | 矩 | 矩 | 矩 | 例 | — | 例 |
| SIZE / SIZE2 | 矩 | 矩 | 矩 | 矩 | 例 | — | 例 |
| SIZE4=4 / SAIDO（完整 SET 域） | 矩 | 矩 | 矩 | 矩 | 例 | — | 例 |
| ROTATION | 矩 | 例 | 例 | 例 | 例 | — | 例 |
| MERGE / MERGE2 | 矩 | 矩 | 矩 | 矩 | 例 | 例 | 例 |
| MASK（同尺寸 MID） | 矩 | 矩 | 矩 | 矩 | 例 | 例 | 例 |
| TRANSITION | 例 | 例 | 例 | 例 | 例 | 例 | 例 |
| SAVE | 矩 | 矩 | 矩 | 矩 | 例 | 例 | 例 |

- **C1/E3**：真实 CG/CGACT/CGEND 交错 COPY/COPY2、自拷贝、共享改写、同名重建；逐步检查像素、存在、live/pending 属性及 CGINFO。E3a 覆盖合法双/三事件；E3b 穷举来源 × 同/跨帧 × 显隐 × 独占/共享 × 实体/延迟 × 源存在/销毁/重建 × 渲染前后读 × 池复用，列出合法性和跳过原因。
- **C2/E4**：3×3、4×4、7×5 异色异 Alpha；Alpha 枚举 0/1/2/63/64/127/128/129/254/255/256，坐标含 -1/0/1/末像素/边界/越界。验双翻转、双反色、180°、重复填充、只改 Alpha、MERGE 低字节回绕、透明 RGB、混合、重叠、最近邻/双线性、遮罩转场首中末、分辨率和复用串色。生产软/GPU 分别对独立预期，采样容差逐项声明。
- **C3**：同 tick COPY2→SAVE、隐藏目标、分配失败重试、载入重置、旧副本。`save_roundtrip` 从实际 `SLTEMP` 副本核对 1024×768 冻结源和 DNO3 的 112×84 BGRA，独立执行三次 SIZE4 pavgb 半尺寸及一次 threaded SIZE2；四通道逐像素精确相等，不使用旧 64:7 中心双线性或半整数容差，并核对槽位、剧情、文字和续跑。
- **C4**：普通/AOT、unfused、capped、capped+unfused 的真实四场景逐步差分，关键帧 PNG、诊断、critical 和脚本状态一致；另验默认与 AOT 工作区。

### 随机、穷举与压力

- **E1/E2**：每次提交固定 `[0,10000)`；每轮迁移至少 50,000 新种子；快速 1,000、深度 1,000,000、发布 10,000,000。持久化加锁预留区间，记录生成器摘要、Git、后端、区间、命令/帧/序列、覆盖及首错；仅 `status=passed` 通过。首错保存代际、首差和最小序列，核准后进入独立永久案例库。
- **E5/E6**：有限深度搜索按属性、像素、代际引用图、所有权、待执行和 GPU 在途/完成/复用全状态判等，哈希命中复核完整状态。覆盖引导提高低频组合权重，同时保留无偏探索；真实轨迹脱敏变异并记录来源。
- **E7**：短 10–50、中 100–1,000、长 10,000–100,000、持续数百万命令；同一实例跨千帧持有副本并重复创建/销毁/复用。`matrix::soak` 20 点末尾等待并再提交静态帧，在途清零、池 ≤4 张，第 6–10 与最后 5 次中位数对照，表面、物理纹理、字节、所有者和冻结数不增长；RSS 增量上限为 5% 与 4 MiB 的较大者。E7b 验真实游戏和 Switch 数小时。
- **E8**：0.474 已证实且游戏使用的来源矩阵、合法双操作和三操作类别各 100%；属性/永久案例全过；静态帧差异、非预期跳过/不支持、冻结违规、已迁移重放、独立像素差异均为 0。固定时钟、输入和帧号对照人工核准的标题、设置、菜单、剧情、存读档、CG 鉴赏、转场和销毁截图，差异逐项解释，基准更新需人工核准。

## 6. 资源、性能与平台硬门槛

- **X2–X4/L**：两组各 20 轮（设置开关；菜单、存读档与 CG 鉴赏），比较第 6–10 与 16–20 轮退出中位数。逻辑节点、实体层、冻结、所有者、在途、池、唯一物理分配数量/字节、高水位、缓存和 RSS 分列。未释放代、孤立表面、无读者冻结增长为 0；RSS >5% 或连涨 5 轮须定位。记录最后使用/完成序号，提前入池、串色、无驱逐或换代时同键重复解码/上传均为 0。
- **X3/L1**：设置首次退出不得因 9,600 个 `A=0` 和 96 个 `E=0,A=0` 创建节点；已存在层仍正常写 pending 属性。核对 CGINFO[EXIST]、父子、Z、命中、空表面和同名新代。批量 CGEND 去重并合并文字/排序失效，读写与重建为屏障。
- **R5/L3**：验证异步完成前重建、失败重试、隐藏引用、低内存恢复、GPU 完成前禁止复用；重复进入不得造成无归因缓存抖动。
- **正确性硬门槛**：上述适用 C/X/H/E 项全部通过，未解释像素/状态/存读档差异为 0；正常脚本 100% AOT，原生动态占比 ≥70%，初始化较 `1.1.0` (`c145a33`) 降低 ≥50%。
- **正式优化目标**：原生动态 ≥95%、间接分派较 G040 降 ≥70%、初始化/首次退出/再次退出 ≤30/25/35 ms。它们是阶段优化目标，不替代最低硬门槛。性能测试同 RomFS/译文、GPU、fast、固定时钟 `2026-11-12T12:34:20` 和输入，串行旧新新旧旧新；首对四场景含预热/截图，后两对设置双场景。每轮取 open-0/1、config-0/1/2 五个 max_ms 的最大值，再取三轮中位数，保留样本，禁止相加异帧峰值。
- **S1**：按 DEVELOPMENT/BUILD/SHADER-SMOKE 验默认与 AOT 工作区、相关 ignored、同包回放、ARM64 ELF、NSO、NPDM、NACP、归档、着色器清单、NSP 与哈希。Switch 记录机型、构建、输入、冷启、帧分布、设置/转场 P95/P99、指针先慢后快、点击延迟、deko3d 同步、代码体积/指令缓存、内存、睡眠唤醒、长时稳定和存读档。

## 7. 常用复现入口

在 `engine/` 串行执行；AOT 使用匹配 RomFS、脚本和翻译的 `YU_AOT_RS`，变更后重新生成。失败件在 `target/render-failures/`，`YU_MATRIX_GPU=1` 加 GPU 对照，探索级别为 `quick/incremental/deep/release`。

```sh
cargo fmt --all --check && cargo check --workspace --all-targets --locked
cargo test --profile fast --locked -p yu-engine -p yu-gfx -p yu-render --lib -- --test-threads=1
cargo test --profile fast --locked -p yu-engine --lib matrix::gpu_command_oracle -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-render --features backend-soft,backend-wgpu --lib -- --ignored --test-threads=1
YU_MATRIX_TIER=fixed cargo test --profile fast --locked -p yu-engine --lib matrix::campaign::explore -- --ignored --nocapture --test-threads=1
YU_MATRIX_SEED=42 cargo test --profile fast --locked -p yu-engine --lib matrix::replay_seed -- --ignored --nocapture
cargo test --profile fast --locked -p yu-engine --lib matrix::exhaustive -- --include-ignored --test-threads=1
YU_MATRIX_CYCLES=200000 cargo test --profile fast --locked -p yu-engine --lib matrix::soak::continuous -- --ignored --test-threads=1
export YU_AOT_RS="$PWD/../target/aot2/g046/span.rs"
YU_SMOKE_GAME=target/nsp/romfs/game cargo test --profile fast --locked -p yu-host-switch --test save_roundtrip -- --ignored --test-threads=1
cargo test --profile fast --locked -p yu-host-switch --test resource_lifecycle -- --ignored --nocapture --test-threads=1
cargo build --profile fast --locked -p yu-host-switch --bin euphoria-perf
cd ..
out=$(mktemp -d target/aot2/replay.XXXXXX)
target/fast/euphoria-perf target/nsp/romfs/game --gpu --scenario title-config,menu-config,s139-sprites,hover-buttons --shots --out "$out"
```

## 8. 最近验收

- G050f：新增共享缩放内核，默认 Modern 固定选择 threaded SIZE2 和 `r=2` pavgb SIZE4，direct/divide 仅在显式 Legacy profile 使用，不读取宿主 CPU 特征。SIZE 使用 16.16 步长；SIZE2 按 `rx=X2−X` 映射并保留两种截断顺序，CPU 与物化 WGSL 默认公式一致。
- SIZE4 已替代旧的 display-only 行为，按宽度整数比对两轴取样，支持 X/Y 偏移、`r=1`、奇数余量忽略及通用 signed 16-bit 累加回绕/低字节存储；`r=0` 不发布结果。独立专项覆盖 direct 权重、3×3→5×4 与 5×4→3×3、两种 profile 的越界零填充、pavgb/divide 差异和通用比率；随机 Model 同步真实 SIZE4 与区域偏移。
- `save_roundtrip` 直接捕获实际 `SLTEMP` 冻结副本，以独立三次 SIZE4 半尺寸加一次 threaded SIZE2 重放 1024×768→512×384→256×192→128×96→112×84，DNO3 BGRA 四通道全部精确匹配，删除旧 64:7 中心双线性及半整数容差。
- 格式、全目标检查通过；engine/gfx/render 分别 209/49/132 项通过，GPU 命令矩阵（27.34s）、renderer ignored 7 项、AOT `save_roundtrip`（21.24s）通过。固定 10,000 组 3,952,445 条命令、增量 `[2560000,2610000)` 50,000 组 19,760,098 条命令通过；不支持、跳过、重放均为 0，报告为 `target/render-campaigns/{fixed-0-10000-1797214590835579000,incremental-2560000-2610000-1797214621078525000}.tsv`。
- `target/aot2/g050f-aot.ITnSKB` 与 `g050f-unfused.uNO8Q0` 四场景 critical=0，normal generic/unbound=0；normal→unfused 的 opcode、审计、逻辑命令和诊断一致。G050e→G050f 除实际 SIZE4 执行留下的 `image_log` 计数外审计字段一致，layers/textures/resident_bytes 不变；`s139-sprites.png` SHA-256 均为 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`，无真实游戏像素差异。G050e 证据见 `git show 9ef3722:docs/RENDER-2.0.md`。
- G050g：`FILE=''` 新建和重绑均发布 1×1 透明灰 `(128,128,128,0)`；当时暂按全表面透明灰处理 SX/SY 扩展，该假设后由 G050h 按新增官方证据修正。随机 Model 和屏幕重放辅助测试同步更新。
- 全目标检查及 engine/gfx/render 209/49/132 项通过，GPU 命令矩阵 26.82s、renderer ignored 7 项通过。固定 10,000 组 3,952,445 条命令、新增 `[2610000,2660000)` 50,000 组 19,760,317 条命令通过，不支持、跳过、重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797237502405473000,incremental-2610000-2660000-1797237524497373000}.tsv`。
- AOT `save_roundtrip` 21.38s 通过；`target/aot2/g050g-aot.9WSvlH` 与 `g050g-unfused.RuPwe3` 四场景 critical=0，normal generic/unbound/lowered=0，normal→unfused 的 opcode、审计、逻辑命令和诊断一致。相对 G050f 仅 title-config 的 `image_log` 7→5，其余审计一致；三个版本的 `s139-sprites.png` SHA-256 均为 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。
- G051a：真实 native profile 未命中 `_inttostr`，实际选择通用 StrParts 原生写入。`target/aot2/g051/str.rs` 保持 960 个块，直接链 90→100，含 33 处字符串写入、27 个相关站点；14 个站点在四场景执行 1,447,279 次。原生指令 150,427,066→151,844,402（+1,417,336），动态占比 87.6288%→88.4545%，归档指令相应减少；原生链 8,125,139→6,774,617（-16.6%），间接分派 32,210,760→31,220,087。生成 Rust 771,668→783,389 字节，YUIR 均为 11,039,026 字节。
- 格式、全目标检查通过；yu-rt 默认/AOT 229/231 项、engine/gfx/render 209/49/132 项通过。固定 10,000 组 3,952,445 条命令、新增 `[2660000,2710000)` 50,000 组 19,760,149 条命令通过，不支持、跳过、重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797239338566573000,incremental-2660000-2710000-1797239362430439000}.tsv`。AOT `save_roundtrip` 20.93s 通过。
- `target/aot2/g051-final-aot.oY0F9E` 的无 profiler 四场景与 `g051-str-unfused.pD3FQS` 的 opcode、审计、逻辑命令和诊断一致；`g051-capped.7WjvFF` 与同限额 `g051-capped-unfused.vHUaog` 同样一致。critical=0，normal generic/unbound/lowered=0，精灵图哈希不变。普通单轮初始化峰值有涨有落，本切片只记录覆盖和分派收益，不据此声明帧时间门槛达成。
- G051b：`target/aot2/g051b/cg.rs` 保持 960 个块，29 个 CG 原生站点中 16 个实际执行 979,069 次。原生指令 151,844,402→153,339,881（+1,495,479），动态占比 88.4545%→89.3257%；原生链 6,774,617→5,171,089（-23.7%），间接分派 31,220,087→29,597,021。生成 Rust 778,473 字节，YUIR 11,039,026 字节。graphics profile 基线为 `target/aot2/g051b-gfx-profile.7FvEak`。
- 全目标检查通过；yu-rt 默认/AOT 230/232 项、engine/gfx/render 210/50/132 项通过（包含并行 compositor 修正后的测试树）。固定 10,000 组、新增 `[2710000,2760000)` 50,000 组 19,760,115 条命令通过，不支持、跳过、重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797240685550074000,incremental-2710000-2760000-1797240708661913000}.tsv`。AOT `save_roundtrip` 22.02s 通过。
- `target/aot2/g051b-final-aot.TyMJC7` 与 `g051b-cg-unfused.SKcDeb`、`g051b-capped.Ap5t8r` 与 `g051b-capped-unfused.EJQbJr` 的 opcode、审计、逻辑命令和诊断一致；critical=0，normal generic/unbound/lowered=0，精灵图哈希不变。
- G050h：按 `render_compositor_vectors.json`/`render_residual_vectors.json` 修正空文件扩展画布及 CGINFO[COLOR] 本地坐标。专项覆盖 3×3、7×5、1×4、4×1，首像素透明灰、其余黑色扩展区，RECTPAINT2 后仅 Alpha 改变；图层 X/Y=10/20 时本地 `(0,0)` 仍可读，世界 `(10,20)` 越界返回 −1。独立 Model 同步非均匀空白画布，MEIDO=0 验证有效 Snapshot 不被快速路径跳过。
- 全目标检查及 engine/gfx/render 210/50/132 项通过，GPU 命令矩阵 28.01s 通过。固定 10,000 组、新增 `[2760000,2810000)` 50,000 组 19,758,965 条命令通过，不支持、跳过、重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797241980987464000,incremental-2760000-2810000-1797242004032819000}.tsv`。AOT `save_roundtrip` 21.81s 通过。
- `target/aot2/g050h-aot.CMhX1n` 与 `g050h-unfused.5ldaf7` 四场景 critical=0，normal generic/unbound/lowered=0；二者及 G051b 基线的 opcode、审计、逻辑命令和诊断一致，`s139-sprites.png` SHA-256 仍为 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。
- G051c：`target/aot2/g051c/cgact.rs` 使用索引化 CgActPlan，默认 PGO 合并 13 个低阈值真实站点；生成 960+13 块，11 个站点执行 7,852 次。原生指令 153,339,881→153,356,175（+16,294），动态占比 89.3257%→89.3351%；归档减少 7,940、绑定运行时减少 8,354，原生链增加 7,852。Rust 778,473→783,457 字节，YUIR 11,039,026→11,084,599 字节。低阈值采集入口为 `YU_AOT_PROFILE_MIN`，报告为 `target/aot2/g051c-fresh-profile.HToj5s`。
- 全目标检查通过；yu-rt 默认/AOT 231/233 项、engine/gfx/render 210/51/132 项通过。固定 10,000 组、新增 `[2810000,2860000)` 50,000 组 19,759,399 条命令通过，不支持、跳过、重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797245510994044000,incremental-2810000-2860000-1797245537141626000}.tsv`。AOT `save_roundtrip` 22.15s 通过。
- `target/aot2/g051c-final-aot.CpMS0S` 与 `g051c-final-unfused.NsGvVr`、`g051c-capped.CxY6gf` 与 `g051c-capped-unfused.oVQ3NQ` 的 opcode、审计、逻辑命令和诊断一致；critical=0，normal generic/unbound/lowered=0，精灵图哈希不变。
- G051d：CGACT PathInterner 上限 4096，真实报告 `target/aot2/g051d-path-aot.NypJmR` 的 hits/misses/entries 分别为 title-config 4,579/610/610、s139-sprites 3,191/596/596、menu-config 6,990/616/616、hover-buttons 3,219/599/599。相对 `g051b-gfx-profile.7FvEak`，菜单三个 config 样本 CGACT 宿主时间约下降 5–11%；标题及整帧峰值有噪声，不作端到端倍数结论。
- 全目标检查及 engine/gfx/render 210/53/132 项通过，GPU 命令矩阵 28.64s 通过。固定 10,000 组、新增 `[2860000,2910000)` 50,000 组 19,759,062 条命令通过，不支持、跳过、重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797246590391123000,incremental-2860000-2910000-1797246613112045000}.tsv`。AOT `save_roundtrip` 21.06s 通过。
- `g051d-path-aot.NypJmR` 与 `g051d-path-unfused.MdebqO`、`g051d-capped.8IBqSa` 与 `g051d-capped-unfused.jotZK8` 的 opcode、审计、逻辑命令和诊断一致；critical=0，精灵图 SHA-256 不变。
- G051e 最终汇总：相对 G050g，原生指令 150,427,066→153,356,175（+2,929,109），动态占比 87.6288%→89.3351%；原生块 52,981,517→50,376,390（-4.92%），原生链 8,125,139→5,178,941（-36.26%），间接分派 32,210,760→29,607,201（-8.08%），直接分派基本持平。字符串/CG/CGACT 原生执行分别为 1,447,279、979,069、7,852 次；路径 intern 合计 hits=17,979、misses=2,421、命中率 88.13%。
- 三轮无 profiler 报告为 `target/aot2/{g051e-final-0.LcVn9d,g051e-final-1.IivEYR,g051e-final-2.uKZVbM}`。四场景 p50/p95/p99/max 中位数（ms）：title-config 1.330/8.660/11.056/71.563，menu-config 1.274/2.304/7.509/43.779，s139-sprites 0.567/1.104/1.921/2.554，hover-buttons 0.752/1.376/1.834/36.274。五步初始化峰值 46.518/44.739/46.008，中位数 46.008 ms；该长帧及正式性能目标移交 G052，不能记作已达 30/25/35 ms。
- G051 生成 Rust 771,668→783,457 字节（+11,789），YUIR 11,039,026→11,084,599 字节（+45,573），块数 960→973。三轮 critical=0、generic/unbound/lowered=0，路径计数与精灵图哈希一致；G051d 的 normal/unfused/capped、存读档、固定 10,000 和新增 50,000 为最终正确性证据，G051 完成并进入 G052。
- G052a：空文件扩展画布改用带独立 padding 的轻量 FrozenFill，首像素仍为 `(128,128,128,0)`，扩展区仍为 `(0,0,0,255)`；局部填充的 CPU 合成、透明早退、像素查询和 MEIDO 物化同步适配，GPU 先清 padding 再绘 1×1 covered，不再上传完整 RGBA。
- 全目标检查及 engine/gfx/render 210/53/132 项通过，GPU 命令矩阵 27.21s 通过。固定 10,000 组 3,952,445 条命令、新增 `[2910000,2960000)` 50,000 组 19,759,838 条命令通过，不支持、跳过、重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797250242343437000,incremental-2910000-2960000-1797250266507602000}.tsv`。AOT `save_roundtrip` 21.52s 通过。
- `target/aot2/{g052a-normal.0JlT6l,g052a-unfused.MxQfqz}` 及 `{g052a-capped.RbKkiu,g052a-capped-unfused.qyBKK7}` 四场景 critical=0，normal generic/unbound/lowered=0；两组的 opcode、审计、逻辑命令和诊断一致。`open-0` 首开渲染峰值 14.713→3.012 ms，`config-0` 13.168→2.676 ms，二者 uploads/upload_asset_bytes 均由 3/9,437,184 降为 0/0；精灵图 SHA-256 保持 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。
- G052b：`target/aot2/g052b-hash.iJHfUp` 记录标题 135 次 `cg/bg/black` 冻结上传均为 1025×769、相同 RGBA。TextureCache 新增最多 8 项 LRU 内容缓存，资源名+`content_hash_rgba` 定位后逐字节比较；保留 CPU 像素用于碰撞复核，GPU 纹理计入资源遍历，transient 清理同步失效管线绑定。
- 全目标检查及 engine/gfx/render 210/53/132 项通过，GPU 命令矩阵 28.40s、renderer ignored 7 项通过。固定 10,000 组、新增 `[2960000,3010000)` 50,000 组 19,759,653 条命令通过，不支持、跳过、重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797251608024121000,incremental-2960000-3010000-1797251631255517000}.tsv`。AOT `save_roundtrip` 19.74s 通过。
- `target/aot2/{g052b-normal.J4TZei,g052b-unfused.mfU2KF}` 及 `{g052b-capped.LKD3SA,g052b-capped-unfused.H9eXjs}` 四场景 critical=0，normal generic/unbound/lowered=0，两组 opcode、审计、逻辑命令和诊断一致，精灵图哈希不变。相对 G052a，标题 warm-title-idle 上传 3,152,900→0 字节、峰值 5.266→1.901 ms；s139 warm-enter 6,305,800→0、9.796→3.316 ms；菜单 back-1 6,298,628→0、10.851→5.543 ms。其他资源上传及 close/query/preload 长帧继续由 G052c 处理。
- G052c：查询 trace 将 close-1 的 1,854 次 CGINFO 分解为约 609 组 SX/SY/COLOR；两个慢查询实际资源为 `cgsys/title/back_43/back_53`。StoreSampler 复用和延迟 Composite 单像素采样均无实测收益，已撤回；最终让 Asset 查询优先读取 renderer ResidentAssets，并把两张标题背景加入现有预热，消除独立 sampler 的重复解码。
- 全目标检查及 engine/gfx/render 210/53/132 项通过，GPU 命令矩阵 28.39s 通过。固定 10,000 组、新增 `[3010000,3060000)` 50,000 组 19,758,618 条命令通过，不支持、跳过、重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797253427905360000,incremental-3010000-3060000-1797253452089140000}.tsv`。AOT `save_roundtrip` 20.94s 通过。
- `target/aot2/{g052c-normal.VFV8dR,g052c-unfused.ziwu9Z}` 及 `{g052c-capped.KFIIiv,g052c-capped-unfused.8bOpzp}` 四场景 critical=0，normal generic/unbound/lowered=0，两组 opcode、审计、逻辑命令和诊断一致，精灵图哈希不变。标题 close-1 查询 27.746→2.000 ms，整帧峰值 76.788→44.736 ms；`g052c-resident-query.4gg61L` 的独立复测为 46.025 ms。
- G052d：`emit_links` 的 `MIN_LINK_SCORE` 从 150,000 调整为 50,000，覆盖 close-1 实测的按钮/精灵热边。`target/aot2/g052d/cgact.rs` 保持 973 块且 YUIR SHA-256 与 G051c 完全一致，链接入口 100→151，Rust 783,457→801,651 字节。四场景间接分派分别减少 543,640、369,053、1,142,086、428,554，合计 2,519,333 次；原生指令和链数不变。
- `yu-rt` 默认/AOT 237/239 项、engine/gfx/render 210/54/132 项通过，GPU 命令矩阵 29.06s 通过。固定 10,000 组、新增 `[3060000,3110000)` 50,000 组 19,759,197 条命令通过，不支持、跳过、重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797256085621991000,incremental-3060000-3110000-1797256109151743000}.tsv`。AOT `save_roundtrip` 20.68s 通过。
- `target/aot2/{g052d-links-normal.15Fom1,g052d-links-unfused.YwBmF0}` 及 `{g052d-capped.NHUPbi,g052d-capped-unfused.iRf0hX}` 四场景 critical=0，normal generic/unbound/lowered=0，两组 opcode、审计、逻辑命令和诊断一致，精灵图哈希不变。三轮无 profiler 报告为 `{g052c-base-run0.poMbEF,g052c-base-run1.UrakNe,g052c-base-run2.9Ar80S}` 与 `{g052d-links-run0.6dqLhk,g052d-links-run1.C2xRln,g052d-links-run2.WQIM2E}`；标题 p50/p95/max 中位数 1.424/8.244/49.352→1.388/7.714/45.619 ms，菜单 p99 和离群峰值不记作收益。
- G052e：`emit_links` 新增同脚本静态 GOSUB 目标，来自 `builder.calls` 的 LabelTarget；只进入已编译 callee 的首块，不展开其链接，跨脚本和未编译目标不生成边。新增 `call_links_enter_only_selected_same_script_callees` 覆盖同脚本链接、跨脚本排除及首块调用形式。`target/aot2/g052e/cgact.rs` 链接入口 151→161，YUIR 不变，Rust 801,651→804,229 字节（+2,578）。
- `yu-rt` 默认/AOT 238/240 项通过，AOT `save_roundtrip` 21.28s 通过。固定 10,000 组、新增 `[3110000,3160000)` 50,000 组 19,760,183 条命令通过，不支持、跳过、重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797258765630908000,incremental-3110000-3160000-1797258788286850000}.tsv`。
- `target/aot2/{g052e-calls-normal.yf2HsQ,g052e-calls-unfused.lpwzaJ}` 及 `{g052e-capped.YcrDkL,g052e-capped-unfused.eVNazm}` 四场景 critical=0，normal generic/unbound/lowered=0，两组 opcode、审计、逻辑命令和诊断一致，精灵图哈希不变。相对 G052d，间接分派分别减少 45,806、24,145、93,142、29,865，合计 192,958 次；原生指令与链数不变，单轮整帧波动不记作收益。
- G052f：跨脚本 GOSUB 首块链接在 50,000 阈值下没有新增生产边，实验代码撤回。`MIN_LINK_SCORE` 按真实中频热边调整为 20,000，`target/aot2/g052f/cgact.rs` 链接入口 161→269，YUIR 不变，Rust 804,229→835,442 字节（+31,213）。四场景间接分派分别再减少 530,586、306,176、643,460、306,606，合计 1,786,828 次；原生指令和链数不变。
- AOT `save_roundtrip` 20.58s 通过。固定 10,000 组、新增 `[3160000,3210000)` 50,000 组 19,761,355 条命令通过，不支持、跳过、重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797259650496079000,incremental-3160000-3210000-1797259672661721000}.tsv`。
- `target/aot2/{g052f-links-normal.I1j2aB,g052f-links-unfused.62IAyH}` 及 `{g052f-capped.19TeGT,g052f-capped-unfused.AYg8eP}` 四场景 critical=0，normal generic/unbound/lowered=0，两组 opcode、审计、逻辑命令和诊断一致，精灵图哈希不变。标题 close-1 单轮 46.214 ms、菜单整体 p95 2.365 ms，仅记录本次分布，不作稳定倍数结论；后续不再以单纯降低阈值作为专项。
- G052g：`resource_lifecycle settings_cycles` 20 轮通过。第 6–10 与 16–20 轮退出中位数：nodes=425、surfaces=2、textures=154、bytes=108,234,376、owners=57、frozen=27，全部不变；RSS 1,363,088→1,367,228 KiB（+0.30%）。`save_load_gallery_cycles` 20 轮通过：nodes=403、surfaces=3、textures=231、bytes=134,360,112、owners=89、frozen=38，全部不变；RSS 1,472,428→1,512,764 KiB（+2.74%）。两组均低于 5% RSS 门槛，GPU 完成序号、池 64 MiB 上限、场景恢复及同版本存读档断言通过。
- G052h：DKSH 不再接受不存在的 `x1/y1` uniform 字段，WGSL 由 `x0+cw−1/y0+ch−1` 推导端点，CPU 公式及 36 字节布局不变；编译错误附着色器路径。`is_loop/is_fragmented_loop` 改为跨平台共享，Horizon AOT 归档安装通过，DKSH 共 41 阶段。
- 格式、workspace、yu-rt 默认/AOT 238/240 项及 engine/gfx/render 210/54/132 项通过；GPU oracle 27.62s、exhaustive、seed=42、200,000 周期 soak（2,000,004 命令、800,002 帧，RSS 4,788→5,336 KiB）通过。固定 10,000 组 3,952,445 条命令、新增 `[3210000,3260000)` 50,000 组 19,759,748 条命令通过，不支持/跳过/重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797260721114083000,incremental-3210000-3260000-1797260745030433000}.tsv`。AOT 同包 `save_roundtrip` 19.99s 通过。
- 基于并行修正后的 `a1ad262` 最终复验：`target/aot2/{g052h-final-normal.T3l6Ew,g052h-final-unfused.utJUqu}` 及 `{g052h-final-capped.rEqitQ,g052h-final-capped-unfused.QU3bdO}` 四场景 critical=0；normal generic/unbound/lowered=0，两组 opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 保持 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。本轮 close-1 max=45.607 ms、首窗声音解码 11.713 ms，继续移交后续切片。
- AOT 与 `EUPHORIA_AOT=0` 默认构建均产出 ARM aarch64 static-pie ELF、NSO0、META、16 KiB NACP 和三文件 PFS0 NSP。AOT SHA-256：ELF `1411287839222f6a6b7bff4f3520350fb0fac6e389185d7c6de608f0a8e71ab6`、NSO `0ad07cd674cb1bbda4c4c4501b876a58ae6744055e599d73af3459d9d3a1095b`、NSP `c7a2f22948bc1e818e3985158efcdbdf18da90de05f7818a89bb5747743347cb`；默认：ELF `aa1ed42bb0fac2065077eb543ccbaad66361a61cb6086e1742d67430d64d6993`、NSO `09cd9de7a8118e74111076f5c2699df3c8cff77446458752a5ecdfc39ddfecda`、NSP `4ea51f88e32ed77a1f9320d96dc6f575727bec920a646ab92fa1af0862d3bdfb`。两者 NPDM/NACP 分别为 `9e4224c4c51a1c36d5867d0297f80c1a785f366a0b7f5d75ea586ca489879326`、`a6520bb4cfc96ff43c058d908871708ef1f7c1e9b79fbff78f8f578cd2c3c27e`。
- G052i：`prewarm_sound` 用独立 VFS loader 在后台预开六个系统 SE、`bgm/op` 和关闭设置语音，每项保留完整 `Stream` 的解码器、压缩流位置及 1.5 秒 PCM 窗口；缓存最多 8 个流式音频，命中即移除，统计重绑到主 SoundState，PCM 全解码资源不进入此缓存。预热线程在重复调用及 Engine 退出时 join。固定资源表见 `yu-host-switch/src/lib.rs`。
- 新增 10,301 字节本地合成 Vorbis 夹具，逐帧逐声道比较普通与预热流的全部 96,000 帧，并按混音器 250 ms 安全边距丢弃窗口，覆盖预热后的压缩包与 decoder 连续性。格式、全目标检查、workspace、yu-rt 默认/AOT 245/247 项、engine/gfx/render 210/56/132 项及 sound 23 项通过；GPU oracle 28.33s、exhaustive 23.81s、seed=42 通过。
- 固定 10,000 组 3,952,445 条命令、新增 `[3260000,3310000)` 50,000 组 19,761,293 条命令通过，不支持/跳过/重放均为 0；报告为 `target/render-campaigns/{fixed-0-10000-1797280484827565000,incremental-3260000-3310000-1797280506999540000}.tsv`。AOT 同包 `save_roundtrip` 20.83s 通过。
- `target/aot2/{g052i-normal.FQL1dC,g052i-unfused.AvEjnj}` 及 `{g052i-capped.zo1c4u,g052i-capped-unfused.CNFg7J}` 四场景 critical=0，normal generic/unbound/lowered=0；两组及 G052h normal 基线的 opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 不变。close-1 max=38.021 ms、声音解码 11.713→0.141 ms，underruns/slow_seeks=0；较早同实现单轮为 33.230 ms，正式 35 ms 目标仍按多轮中位数验收。
- 当前 AOT ARM64/NSP 构建通过，ELF 为 ARM aarch64 static-pie，NSO/NPDM/NSP 魔数、三文件 PFS0、16 KiB NACP 与 41 阶段 DKSH 均核验。SHA-256：ELF `5765bd751a20a9ae99f6752a7dd31b05c115e6c8bb1cd872b20c0e63f37ff5ee`、NSO `65adba6e76f14967efb2ca65bb51a1c85b1cab716c8a715469fbf21c9a880338`、NSP `b9fac3ea93254f9b0f938e42dd10f757a8a311bd3bf7f35a08169041658ccbc2`；NPDM/NACP 哈希与 G052h 相同。
- G053a：`shift_end` 改为 `Uninitialized/Full/End` 三态，`usize::MAX` 不再同时表示未初始化与全量写入。全量写入保持 `Full`，普通稀疏写入推进 `End`，resize 仅截断 `End`，克隆恢复 `Uninitialized`。稀疏移位 240 轮全类型覆盖及 workspace 通过。
- 固定 10,000 组 3,952,445 条命令、新增 `[10000,60000)` 50,000 组 19,759,667 条命令通过，不支持/跳过/重放均为 0；报告为 `target/q-shift/target/render-campaigns/{fixed-0-10000-1797296880074885000,incremental-10000-60000-1797296911170852000}.tsv`。AOT 同包 `save_roundtrip` 28.39s 通过。
- `target/q-shift/engine/target/aot2/{g053a-normal.WG3wd0,g053a-unfused.xFq6qA}` 及 `{g053a-capped.xERNLw,g053a-capped-unfused.Pc4fGg}` 四场景 critical=0，normal generic/unbound/lowered=0；两组 opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 保持 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。
- G053b：预热上传时间预算改为 `warm_upload_budget_us`，默认 2,000 微秒；字节预算为 `warm_upload_max_bytes`，默认 `usize::MAX`。0 微秒在排队时清空请求并关闭预热；超字节项在共享像素解析后跳过 GPU 预热上传，后续按需加载仍可执行。专项覆盖关闭、1,999/2,000/2,001 微秒边界、默认字节饱和、超预算及真实请求不创建 GPU 纹理。
- 重定到并行 COPY/COPY2 与 RECTPAINT 修正后的 `52d71e7` 基线，格式与 workspace lib 全过。固定 10,000 组 3,952,445 条命令、新增 `[210000,260000)` 50,000 组 19,759,156 条命令通过，不支持/跳过/重放均为 0；报告为 `target/q-shift/target/render-campaigns/{fixed-0-10000-1797300250275495000,incremental-210000-260000-1797300274104977000}.tsv`。AOT 同包 `save_roundtrip` 24.60s 通过。
- `target/q-shift/engine/target/aot2/{g053b-latest-normal.VWRuge,g053b-latest-unfused.o5r1iX}` 及 `{g053b-latest-capped.szsu5f,g053b-latest-capped-unfused.Afkn7k}` 四场景 critical=0，normal generic/unbound/lowered=0；两组及重定前 normal 的 opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 保持 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。
- G053c：删除 `replay_snapshot`、`snapshot_replays` 及对应测试计数。快照读取仅使用后端冻结读回和最多八层的精确副本裁剪链；失败诊断改为 readback + copy chain，请求保留在 `wanted` 中等待后续重试。新增无读回时返回空且 `observe` 继续请求同一 CopyId 的专项，engine 212 项通过。
- 新增专项在 `66b8bae` 旧代码上按预期失败，在 G053c 通过。格式与 workspace lib 全过；固定 10,000 组 3,952,445 条命令、新增 `[10000,60000)` 50,000 组 19,759,667 条命令通过，不支持/跳过/重放均为 0；报告为 `target/q-history/target/render-campaigns/{fixed-0-10000-1797301109827478000,incremental-10000-60000-1797301134366974000}.tsv`。AOT 同包 `save_roundtrip` 28.97s 通过。
- `target/q-history/engine/target/aot2/{g053c-normal.m7gONy,g053c-unfused.M0hA5U}` 及 `{g053c-capped.cusTx5,g053c-capped-unfused.aa8MuN}` 四场景 critical=0，normal generic/unbound/lowered=0；两组及 G053b normal 的 opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 保持 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。
- G053d：`TextureStore` 以 `frame_load_attempts` 限制 `asset.missing` 每帧最多一次读取；DECODE/UNSUPPORTED 保持终止缓存。预热跳过成功或终端失败但允许缺失重试，成功完成仅因已有成功缓存而丢弃，上传提升仅短路已驻留成功项。同步晚到、异步晚到及上传提升恢复、损坏 PNG 跨帧只读取一次均有专项。
- 格式与 workspace lib 全过（render 139 项），renderer ignored 7 项、GPU 命令矩阵（41.60s）及条件穷举 6 项（25.08s）通过。固定 10,000 组 3,952,445 条命令、新增 `[60000,110000)` 50,000 组 19,757,345 条命令通过，不支持/跳过/重放均为 0；报告为 `target/q-history/target/render-campaigns/{fixed-0-10000-1797302818737269000,incremental-60000-110000-1797302907526810000}.tsv`。AOT 同包 `save_roundtrip` 22.88s 通过。
- `resource_lifecycle` 4 项、两组各 20 轮通过（113.57s）。设置循环 nodes/surfaces/textures/bytes/owners/frozen 中位数为 425/2/154/108,234,376/57/27，存读档与鉴赏循环为 403/3/231/134,360,112/89/38，首尾全部不变；RSS 分别 +0.003% 与 +0.95%，低于 5% 门槛。
- `target/q-history/engine/target/aot2/{g053d-normal.MQNciF,g053d-unfused.ceH3ce}` 及 `{g053d-capped.SKbQUA,g053d-capped-unfused.LJVJ7b}` 四场景 critical=0，normal generic/unbound/lowered=0；两组及 G053c normal 的 opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 保持 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。
- 包含并行 `42a8a93` 的最终 `fa0ddd1` 复验：workspace、renderer ignored 7 项、GPU 命令矩阵（30.61s）、条件穷举 6 项（29.27s）通过。固定 10,000 组、新增 `[110000,160000)` 50,000 组 19,760,083 条命令通过，报告为 `target/q-history/target/render-campaigns/{fixed-0-10000-1797303749375144000,incremental-110000-160000-1797303774537121000}.tsv`；同包存读档 21.06s。最终 resource_lifecycle 4 项（114.90s）通过，RSS 增幅低于 1%，逻辑资源中位数不变。
- 最终 `target/q-history/engine/target/aot2/{g053d-final-normal.OhMsJH,g053d-final-unfused.vvPoVl}` 及 `{g053d-final-capped.qiHEFw,g053d-final-capped-unfused.hwhzBf}` 四场景 critical=0，normal generic/unbound/lowered=0；两组及并行修正前 normal 的 opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 不变。
- G053e：删除 `YU_GFX_COMPACT_IMAGE_LOG` 与全局 `OnceLock`，`GfxConfig` 新增默认 false 的 `compact_image_log` 及 `with_compact_image_log`，`FrameStart` 仅读取当前状态配置。专项实际写入 4,096 条已烘焙日志，默认状态全部保留，启用状态在 frame 60 清零并重建索引。
- 格式与 workspace lib 全过（gfx 62 项），renderer ignored 7 项、GPU 命令矩阵（28.19s）、条件穷举 6 项（24.33s）通过。固定 10,000 组 3,952,445 条命令、新增 `[160000,210000)` 50,000 组 19,759,011 条命令通过，不支持/跳过/重放均为 0；报告为 `target/q-history/target/render-campaigns/{fixed-0-10000-1797304956822315000,incremental-160000-210000-1797304982115121000}.tsv`。AOT 同包 `save_roundtrip` 21.27s 通过。
- `target/q-history/engine/target/aot2/{g053e-normal.YlgRzd,g053e-unfused.RrmQMU}` 及 `{g053e-capped.ji72yd,g053e-capped-unfused.PnMh7n}` 四场景 critical=0，normal generic/unbound/lowered=0；两组及 G053d normal 的 opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 保持 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。
- 包含并行 `3cf44ed` 的最终 `b40276b` 复验：workspace、renderer ignored 7 项、GPU 命令矩阵（27.30s）、条件穷举 6 项（23.59s）通过。固定 10,000 组、新增 `[210000,260000)` 50,000 组 19,759,156 条命令通过，报告为 `target/q-history/target/render-campaigns/{fixed-0-10000-1797305895887219000,incremental-210000-260000-1797305919026074000}.tsv`；同包存读档 19.75s。
- 最终 `target/q-history/engine/target/aot2/{g053e-final-normal.K6CHGh,g053e-final-unfused.2p40NX}` 及 `{g053e-final-capped.7fAfvk,g053e-final-capped-unfused.v3x26x}` 四场景 critical=0，normal generic/unbound/lowered=0；两组及并行修正前 normal 的 opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 不变。
- G053f：新增 `lint_and_lint2_queries_match_numbered_and_scalar_writes`，以真实 CGINFO 参数表验证标量 CG 写入 LINT=11/LINT2=22、批量编号 CG 各写 1 后按原槽读取，且两种路径的缺失层 LINT/LINT2 都返回 0。
- 格式与 workspace lib 全过（gfx 63 项），renderer ignored 7 项、GPU 命令矩阵（27.50s）、条件穷举 6 项（23.70s）通过。固定 10,000 组 3,952,445 条命令、新增 `[260000,310000)` 50,000 组 19,759,219 条命令通过，不支持/跳过/重放均为 0；报告为 `target/q-history/target/render-campaigns/{fixed-0-10000-1797306969222256000,incremental-260000-310000-1797306992344568000}.tsv`。AOT 同包 `save_roundtrip` 20.31s 通过。
- `target/q-history/engine/target/aot2/{g053f-normal.WnYM6q,g053f-unfused.wfzZlc}` 及 `{g053f-capped.IPwGGd,g053f-capped-unfused.ZgjYqO}` 四场景 critical=0，normal generic/unbound/lowered=0；两组及 G053e normal 的 opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 保持 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。
- G053g：`screen_history_builds` 全部更名为 `screen_snapshot_requests`，明确其统计不可变屏幕快照请求而非软件历史重放；`screen_copy_prefers_backend_screen_surface` 仍要求一次请求，矩阵继续把该请求数纳入冷路径历史检查。
- 格式与 workspace lib 全过，renderer ignored 7 项、GPU 命令矩阵（27.24s）、条件穷举 6 项（23.67s）通过。固定 10,000 组 3,952,445 条命令、新增 `[310000,360000)` 50,000 组 19,757,365 条命令通过，不支持/跳过/重放均为 0；报告为 `target/q-history/target/render-campaigns/{fixed-0-10000-1797307958720630000,incremental-310000-360000-1797307981055746000}.tsv`。AOT 同包 `save_roundtrip` 20.18s 通过。
- `target/q-history/engine/target/aot2/{g053g-normal.SeUTJ0,g053g-unfused.UfIXIt}` 及 `{g053g-capped.HH0DLz,g053g-capped-unfused.IGXrzh}` 四场景 critical=0，normal generic/unbound/lowered=0；两组及 G053f normal 的 opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 保持 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。
- 包含并行 `7e6052e` 的最终 `c5705dd` 复验：workspace（render 142 项）、renderer ignored 7 项、GPU 命令矩阵（28.04s）、条件穷举 6 项（24.47s）通过。固定 10,000 组、新增 `[360000,410000)` 50,000 组 19,758,424 条命令通过，报告为 `target/q-history/target/render-campaigns/{fixed-0-10000-1797308738008791000,incremental-360000-410000-1797308760988457000}.tsv`；同包存读档 20.24s。
- 最终 `target/q-history/engine/target/aot2/{g053g-final-normal.emZD5d,g053g-final-unfused.buyblh}` 及 `{g053g-final-capped.i4tsYU,g053g-final-capped-unfused.J93lFT}` 四场景 critical=0，normal generic/unbound/lowered=0；两组及并行修正前 normal 的 opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 不变。
- G054a：默认与 AOT 工作区通过（yu-rt 245/247 项），all-targets 检查通过。`save_roundtrip` 用 `option_env!("YU_AOT_RS")` 选择 AOT 或默认原生断言，默认 20.87s、AOT 20.64s 均通过。固定 10,000 组 3,952,445 条命令、新增 `[10000,60000)` 50,000 组 19,759,667 条命令通过，报告为 `target/q-release/target/render-campaigns/{fixed-0-10000-1797311334040867000,incremental-10000-60000-1797311357636347000}.tsv`。
- 两种 ARM64/NSP 均为 ARM aarch64 static-pie、NSO0、META、16 KiB NACP、三文件 PFS0 与 41 阶段 DKSH。AOT SHA-256：ELF `454af38dae4bd74350aecf58f9e41e916933d04a7aef2d125be9f200589766be`、NSO `a0355a86059423c0efffccd5355ce352f5e1ade25b6a6906b67107aaefc008fd`、NSP `73c625c02d2645b3f4baa843db9e4b446f239660b8d7211dc14a54610f6b1483`；默认：ELF `d148ff892f6c141b4176efc75756ecd378ec4c1d1d67f4e28fd54c795c0701c8`、NSO `1f1d49729e4227d17dafb0edbfc39aff0eb33172141469db255beff2dfecd139`、NSP `782100bbb90133c30deed91bfb220a9fffbd184a992391aff7143897b156837c`。NPDM/NACP 分别为 `9e4224c4c51a1c36d5867d0297f80c1a785f366a0b7f5d75ea586ca489879326`、`a6520bb4cfc96ff43c058d908871708ef1f7c1e9b79fbff78f8f578cd2c3c27e`。
- 默认解释器报告为 `target/q-release/engine/target/aot2/g054a-default/report.json`，四场景 critical=0，`aot_commands=0` 且 generic/unbound/lowered 均按预期执行；与 AOT normal 的 opcode、审计、逻辑命令和诊断逐项一致，精灵图 SHA-256 保持 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。
- G054b 当前候选 `c74e8cc`：workspace（yu-rt 248 项、gfx 66 项）、renderer ignored 7 项、GPU 命令矩阵（28.01s）、条件穷举 6 项（24.28s）通过。固定 10,000 组、新增 `[60000,110000)` 50,000 组 19,757,345 条命令通过，报告为 `target/q-release/target/render-campaigns/{fixed-0-10000-1797312203584090000,incremental-60000-110000-1797312226959246000}.tsv`；AOT 同包存读档 21.47s。最终四场景 `target/q-release/engine/target/aot2/{g054a-final-normal.vUQBTI,g054a-final-unfused.beSYBI}` 及 `{g054a-final-capped.3GRkYn,g054a-final-capped-unfused.ECdSBY}` critical=0，normal generic/unbound/lowered=0，opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 不变。
- 当前版本最终 ARM64/NSP 哈希：AOT ELF `25106c196b4283324d07f54f539361501defc22dc9babe016bf3e78423f629a5`、NSO `caa610a51c508ca47cc4d2eccbd2a968fdf6430d30e8dcabdb170798823f98be`、NSP `1c02ee1e236b6382758a8b944ad164a1f6ce3a24d99c3ef8931081788b68712c`；默认 ELF `fb7fc2a9971859ad768252cf94e5b24dc59feda4133f7d7bd9f41b582924d312`、NSO `9b606b0d05d2ebf45402bf0705a74b31a0f80131cba41f74954ae414b253c1e6`、NSP `2ac29cec040735fe2bc001d7bfe7fe6150a47b0f338c5628c4e16cd7b7825971`。NPDM/NACP 哈希不变，ELF/NSO/NPDM/NACP/PFS0 与 41 阶段 DKSH 均核验。
- G054c `0b51c00`：workspace（gfx 71 项）、renderer ignored 7 项、GPU 命令矩阵（27.80s）、条件穷举 6 项（24.30s）通过。固定 10,000 组、新增 `[10110000,10160000)` 50,000 组 19,762,192 条命令通过，报告为 `target/q-release/target/render-campaigns/{fixed-0-10000-1797316213837417000,incremental-10110000-10160000-1797316236833054000}.tsv`；AOT 同包存读档 20.32s。最终四场景 `target/q-release/engine/target/aot2/{g054b-final-normal.Vx8IbU,g054b-final-unfused.IQQEv8}` 及 `{g054b-final-capped.WwsYPF,g054b-final-capped-unfused.407jyK}` critical=0，normal generic/unbound/lowered=0，opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 不变。
- 当前版本最终 ARM64/NSP 哈希：AOT ELF `213dfba2c51e3833203af440ee9597c0cf0ca46f5dffd6f41128aeb42895665e`、NSO `f0e607b594ed623fa2433ccc0460a21ce58555ac6587c0a55698c5c34faff873`、NSP `a8f93eb87a87a09590267c941b11bca9e5d23206f9aca4778a976656e55cf0f2`；默认 ELF `b0fdd96da331be5abe92e299af67b596516e9b4a2fffda1c6aa19ff31e176f03`、NSO `232be94bf2dc9d9f5c51163225e97b94f536a30107e6ca5c3edded44cd13d23b`、NSP `9285d526f7f6ee4ae20843db81934147fb46bd3d1b90992ebde0c512160ebf96`。NPDM/NACP 哈希不变，ELF/NSO/NPDM/NACP/PFS0 与 41 阶段 DKSH 均核验。
- G054d `5740dcf`：workspace（gfx 76 项）、renderer ignored 7 项、GPU 命令矩阵（30.29s）、条件穷举 6 项（25.62s）通过。固定 10,000 组、新增 `[20160000,20210000)` 50,000 组 19,761,137 条命令通过，报告为 `target/q-release/target/render-campaigns/{fixed-0-10000-1797318093330987000,incremental-20160000-20210000-1797318118057111000}.tsv`；AOT 同包存读档 20.06s。最终四场景 `target/q-release/engine/target/aot2/{g054c-final-normal.cAQ6wK,g054c-final-unfused.KUZfmN}` 及 `{g054c-final-capped.C5wD3d,g054c-final-capped-unfused.FkJT3c}` critical=0，normal generic/unbound/lowered=0，opcode、审计、逻辑命令和诊断一致，精灵图 SHA-256 不变。
- 当前版本最终 ARM64/NSP 哈希：AOT ELF `e55e3f1d195b5813593fd3cd7a9afe0914608a022ec82ffe74b809076d665129`、NSO `3f8ad65c3b09a7f44bd1bcd88e5a5c8fdc5d1e8f400c56f989514a078a2f610d`、NSP `586559c62edfcbac3b73cbf3c0565fb98879d2ef1136195e887e2559822f9934`；默认 ELF `57551a21e5695212585496d1a04dfe1a7b7fb1484a592ccaf4572ae576c746bd`、NSO `1f4b602d3e71f732c1497b7243cdd0f913a2f9280afe491cba02ffe9b5e49753`、NSP `8b1dde276220dbf2ad20f880bf4687b76611f222886f959d7806ab9c2a69c1fb`。NPDM/NACP 哈希不变，ELF/NSO/NPDM/NACP/PFS0 与 41 阶段 DKSH 均核验。
- 200,000 周期 soak 12.97s、resource_lifecycle 4 项 105.24s 通过；两组逻辑资源中位数全部不变，RSS 设置 +0.19%、存读档与鉴赏 +1.36%。发布级随机已切换到当前基线，尚未完成。
- G054e：TRANSITION 七类来源在 SET=63/127/200 与有/无落点下通过软件/GPU 对照，2×1 中点保持配对 `pavgb`；无落点 GPU 输出改为 ID3 目标尺寸，奇数目标行末像素走标量公式。主屏幕组 RECTPAINT/ROTATION 双路径保持原画面并产生去重后的不支持诊断。
- `screen_contract_key` 直接使用 `invalidate_frame` 推进的输入代际，删除 400 余行 Pass/copy/image/text 哈希实现；同一代际仍复用缓存，`copy_log`/`image_log` 的冻结、依赖与精确重放读者保持不变。`yu-gfx` 82 项、engine capture 92 项及 `yu-render` 43 项通过；发布级随机留待行为稳定后重跑。
- G054f：CG 的 `*=`/`/=` 在解释和编译路径保留操作码，Gfx 按 live 属性求值后执行原范围钳制，零除保持原值；`ea_sequence_matches_0474_vectors` 覆盖全部五种操作和 `/=0`。`yu-gfx` 82 项、`yu-rt` 251 项、engine 213 项及 workspace 全目标检查通过。
- G054g：普通/位图字格右下越界整格拒绝，独立 Model 同步。GPU Normal 逐像素路径按目标行选择 MMX/标量并保留 `src_R` 因子；opaque masked Normal 使用逆覆盖目标乘法 + 源覆盖加法两阶段，RGB 写掩码且不写 alpha。`gpu_glyph_copy_pixels`、`gpu_masked_transition_pixels`、全部 36 个 ignored、workspace 单元测试和全目标检查通过。
- G054h：`FPS[SKIP]` 每 tick 消耗一次，复用旧输出且保留 `last_frame` 与 baked pending；Switch 只在 `report.rendered` 时 present。真实 Engine 用例验证跳过帧后同一新内容仍重新合成；VM 单元测试验证标志一次性清零，workspace 与全目标检查通过。
- G054i：固定 10,000 组 3,952,445 条命令、增量 `[30210000,30260000)` 50,000 组 19,760,004 条命令通过，报告为 `target/render-campaigns/{fixed-0-10000-1797329492691466000,incremental-30210000-30260000-1797329492753734000}.tsv`，不支持/跳过/重放均为 0。默认存读档 22.23s、AOT 21.97s、AOT 最终包 RomFS 24.11s 通过；缩略图兼容 `0x600/0x640` 描述头并逐像素核对，续跑一致。
- 四组合 `target/aot2/{g054i-normal.UG3BVk,g054i-unfused.021e7t,g054i-capped.k3bcKh,g054i-capped-unfused.lWyKAl}` 的 opcode、审计、逻辑命令和诊断逐项一致，normal generic/unbound/lowered=0；默认 `g054i-default.TF0Lqg` 与 AOT normal 也一致。精灵图 SHA-256 均为 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。
- renderer ignored 7 项、engine ignored 36 项、条件穷举 6 项通过；resource_lifecycle 4 项 117.55s、200,000 周期 soak 13.54s 通过。AOT ARM64/NSP 为 ARM aarch64 static-pie、NSO0、16 KiB NACP、三文件 PFS0 与 44 阶段 DKSH，ELF `4caa8c47f883987856c2bc84c89aa3d47ed3268435c1d6fccb9ec88c3a8096f3`、NSO `627c0e34a390fe2c824f11e683f97dcba5270120387e73c37d2438b3aa83bb8c`、NSP `70d16a952ee7abfa53ef6ae27dd8ea34805e5dbf8ea2e1ba0c1216899838341c`；NPDM/NACP 为 `9e4224c4c51a1c36d5867d0297f80c1a785f366a0b7f5d75ea586ca489879326`、`a6520bb4cfc96ff43c058d908871708ef1f7c1e9b79fbff78f8f578cd2c3c27e`。默认包同为 ARM aarch64 static-pie、NSO0、16 KiB NACP、三文件 PFS0 与 44 阶段 DKSH（manifest 引用 28 个去重文件，包内共 38 个），ELF `05a1193d10465c716c4a0f94cced3e9eebe705c9fb5675bd50b15ad72f654c2d`、NSO `e647bb236119b9f6a51f93ddf02a0ad666d6998b3f2afd0aa846faa2107ebc00`、NSP `7ddbd238e24468e757a7a32a3c265299c3e8c1fd86df0f783a7b0f2f5e03f657`，NPDM/NACP 不变；最终包 RomFS 默认存读档 31.03s 通过。后续发布级随机任务被终止，没有形成通过结果。
- G054j 对齐 `15f092d`/`36e22dd`：软件主路径使用游戏版 `KernelBuild::Game`；`game_build_blend_grids_match_the_kernels_and_the_sdk_run`、`transition_matches_game_build_handler_for_every_t`（all-features）、`draw_image_matches_game_build_compositor_grid`、`draw_image_matches_game_build_compositor_rows`、`game_build_compositor_vectors_diff_report_matches_the_evidence`、`soft_screen_blend_pixels` 通过。GPU Normal MMX 改用游戏版干净逐通道公式，`gpu_normal_mmx_matches_game_capture_within_fixed_pipeline_rounding` 覆盖 8 个像素并明确 ±1 固定管线舍入残差，`gpu_normal_pixel_does_not_leak_source_red` 通过；`gpu_glyph_copy_pixels`、`gpu_masked_transition_pixels` 与既有 GPU 契约通过。GfxState Composite/矩阵旧浮点实现、其他 GPU 模式、masked 精确算术和首行 `mm3` 入口状态仍开放，旧 G054g 关闭结论由本项取代。
- G054k 前置：`ResidentAssets` 新增共享 `alpha_channels`，`TextureStore::set_alpha_channel` 同步发布/清除，`resident_assets_track_source_alpha_channel` 通过（1 项）。本切片仅打通元数据，不改变渲染行为；GfxState Composite/矩阵仍待迁移。
- G054l：`FrozenSurface::pixel()` 改用局部坐标，消除裁剪 `origin` 的重复偏移；非 Normal 裁剪资产使用 `RowKernel`，COPY2 从 `ResidentAssets` 同步源透明标志。`non_normal_composite_uses_cropped_asset_origin` 通过，`yu-gfx` 89 项、`yu-engine` 214 项（38 ignored）、`yu-render` 149 项（7 ignored）及固定 10,000 组通过。增量 `[40260000,40310000)` 50,000 组、19,759,540 条命令通过，unsupported/skipped/replay=0；报告为 `target/render-campaigns/incremental-40260000-40310000-1797340174379248000.tsv`。完整 Composite/矩阵迁移仍待 G054n。
- G054m：VARINFO 共享 `apply_compiled_varinfo` 与 `Sink::VarInfo`，默认/AOT `yu-rt` 255/257 项通过。AOT：594 脚本、973 原生块、50 原生循环、270 链接入口；四场景原生命令 154,465,800/161,223,709，动态覆盖率 95.808365%（+0.8488 pp），`menu-config` 原生命令 +535,402，`s0@2890` 不再退出原生链。`target/aot2/{g054m-normal.uAWUKE,g054m-unfused.NdZRTM,g054m-capped.GADXkp,g054m-capped-unfused.DltMPs}`：normal 与 unfused、capped 与 capped+unfused 的 opcode、审计、逻辑命令和诊断一致；默认 `g054m-default.jGmzXa` 与 AOT normal 也一致。精灵图 SHA-256 均为 `fe3f1ffed4610debf6676888f0e45679fec36887fd7a13248070027f019f61dd`。默认/AOT 存读档分别 21.81s/22.44s 通过。原生采样报告为 `g054m-varinfo.qlIVzW`。
- G054o：GfxState 组/屏幕冻结合成（`surface/composite.rs`）从旧浮点混合迁到游戏版 `RowKernel` 行作业：每行一次 `kernel(dst_row, src_row, A, w*4)`，按行字节偏移决定标量头/尾与 MMX 对，`mm3` 跨作业行传递；子组按 `in_DL=1` 强制 `img+0x7e=0` 不透明合成（含 alpha 字节原样拷贝/插值，`root_pixels_opaque_group`/`root_pixels_alpha128_group`）；图片层 flag 取自 `ResidentAssets` 透明通道元数据；`FILE=''` 画布按 RE 文档的“透明灰”语义标记 `alpha_aware`（CG[FILE] 重绑清 flag）；填充折叠只对 `flag7e=0` 且 `A>=256` 的整层不透明像素成立（逐像素标量内核不写 alpha）。矩阵 Model 删除浮点 `reference_over`/`blend::reference`/`reference_crop`，改为独立行作业 `blend::Job`（不调用生产内核），`job_matches_game_build_evidence` 通过游戏版 23,040 格 + 1,200 行像素 + 76 capture 像素；NestedImage、屏幕组、ScreenCopy、GroupCopy 全部按子层×行作业建模，MODE=2 统一为 CPU 内核。GPU 对 `FILE=''` 画布改走逐像素 Normal 路径（固定管线 ±1 残差，`gpu_layer_alpha_boundaries` 按该契约断言）。`yu-gfx` 90 项、`yu-engine` 215 项（38 ignored）、`yu-render` 149 项（7 ignored）、GPU 命令矩阵（31.79s）、renderer ignored 7 项、条件穷举 6 项、seed=42、200,000 周期 soak 通过；固定 10,000 组 3,952,445 条命令、增量 `[40360000,40410000)` 50,000 组 19,759,923 条命令通过，unsupported/skipped/replay=0；报告为 `target/render-campaigns/{fixed-0-10000-1797348254483861000,incremental-40360000-40410000-1797348346557897000}.tsv`。`target/aot2/{g054p-verify-normal.UvO9xJ,g054p-verify-unfused.ykDVvE,g054p-verify-capped.GqHFKU,g054p-verify-capped-unfused.dVJ1Yq}` 与默认 `g054p-verify-default.fiHOUY`（用本切片提交后的二进制重跑；首轮 `g054o-composite-*` 误用了上一片的旧二进制，已作废）的 opcode、审计、逻辑命令、诊断一致，critical=0，精灵图 SHA-256 不变，全部审计字段与 G054n 相同；默认/AOT 存读档 23.13s/22.34s 通过。
- G055 探针（未改行为）：屏幕拷贝的命令期冻结结果与上一帧呈现表面在 title/settings 的 close 站点全部像素不同（见 GOAL-2.0.md 待闭合差异）。按 RE-EUPHORIA.md §7.1a/§8.2.3，屏幕拷贝应读上一帧末的窗口缓冲；修复需要矩阵 Model 在 Render 时忠实组合屏幕，留待 G056。 逆向向量 `screen_copy_timing_vectors{,_game}.json`（RE-EUPHORIA.md §7.3e）已证明图层集 CGACT 会先冲刷 E/A 并同步合成（`in_dl=1`）再拷贝：屏幕拷贝读的是命令期合成，G054p 的命令期冻结方向正确，G056 的“读上一帧末缓冲”前提不成立。
- G055（进行中）：当前版本 ARM64/NSP 重建与核验。AOT（`EUPHORIA_AOT=1`）与默认（`EUPHORIA_AOT=0`）均为 ARM aarch64 static-pie ELF、NSO0、META、16 KiB NACP、三文件 PFS0 与 44 阶段 DKSH（manifest 44 行，romfs 47 个文件）。AOT SHA-256：ELF `0bfc9a24e05a77cbfe799da908f7868dd11d091c2a9549ec9ff2b7e744c57dd9`、NSO `ba3536b9003fe3b85f5d73c55f87536aebf003b9b43390f6599d453c43e53fbf`、NSP `6a7ed55de9dc34de89119abae20c66a172a5e277090f54ce4a18c1311de6e5dc`；默认：ELF `e8f234265eb8d1d0a0f6d630a6f2927ea87861b9b4c850152299ff9002992c94`、NSO `14056bf7dc782afd231906bad87b7a5187d716965d5755461400826267ec5c03`、NSP `33b41e44b662576bf289ea690f1e3fd3c2bd430b28685b3eb0848ce257153073`；NPDM `9e4224c4c51a1c36d5867d0297f80c1a785f366a0b7f5d75ea586ca489879326`、NACP `a100b88a0029d614eede36ac907768a1ebf868aff14230b503a564d585c5ae2e` 两者相同（NACP 较 G054i 的 `a6520bb4…` 变化，来自 main 上打包资源的更新）。同包回放 `target/aot2/{g055-normal.v6tnNX,g055-unfused.KzqIe9,g055-capped.dCaD6o,g055-capped-unfused.5nWHeY}` 与默认 `g055-default.5j97nU`（G054q 二进制、AOT 包 RomFS）的 opcode、审计、逻辑命令、诊断一致，critical=0，原生动态 96.092359%，精灵图 SHA-256 不变；默认/AOT 宿主对默认包 RomFS 的 `save_roundtrip` 19.84s/18.06s 通过。发布级随机 `[40510000,50510000)` 1,000 万组以后台 nohup 运行中（报告 `target/render-campaigns/release-40510000-50510000-1797357987531668000.tsv`，每 1 万组写 checkpoint）。记录：一轮五次回放中 `capped-unfused` 在 docker 构建、发布级随机与回放三重并发下出现一次 exit 101，输出未留档；其后 15 次回放（含 6 次双实例并发 GPU）全部通过，未能复现，按未解释现象保留待查。
- G054q：`RowKernel::blend_row` 的逐像素满 alpha 路径改为按行形状（标量头/MMX 对/标量尾）的紧循环，`0x4020f8` 对 sa=255 是精确拷贝（mm3 清零）、sa=0 是精确保留（mm3=[dB,0,dG,0]），直接短路；探针 13.0→11.0 ns/px（不透明满 alpha 4.3）。title `close-1` 的屏幕冻结合成退出慢帧前三，title max 44.5–45.3 ms、p99 39.5→19.4–20.1 ms（G054o 为 12.8），hover max 46.8→35.8–37.3，settings max 60.7→44.4–46.3；慢帧全部回到 VM 主导（open/close 40–45 ms）。`yu-gfx` 98、`yu-engine` 216（38 ignored）、`yu-render` 152（7 ignored）、GPU 命令矩阵（29.71s）、renderer ignored 7、条件穷举 6、seed=42、200,000 周期 soak 通过；固定 10,000 组、增量 `[40460000,40510000)` 50,000 组 19,759,965 条命令通过，unsupported/skipped/replay=0；报告为 `target/render-campaigns/{fixed-0-10000-1797357313548124000,incremental-40460000-40510000-1797357340245506000}.tsv`。默认/AOT 存读档 18.57s/17.91s，`resource_lifecycle` 4 项通过（逻辑资源中位数不变，RSS +0.5%/+0.3%）。单一路径的剩余读者定性：`copy_log` 的屏幕 `COPY2` 与文字层列拷贝、`image_log` 的文字层来源 SIZE/RECTPAINT（settings 3、title 3–4 条）都是"从冻结输入合成文字像素"的请求，由渲染器的文字引擎执行；把它们回传为 GfxState 冻结版本（渲染器合成结果 → `publish_layer_pixels` → 下一帧重试离开日志）留作后续项，当前每帧成本为 GPU `text_us` 2 µs 量级。
- G054p：延迟图像操作改为命令路径重试（§3 第 6 条现状）。`retry_deferred_image_ops` 在 `FrameStart` 按日志顺序重试 `image_log` 中的 Executable 操作，仍推迟的操作放回原位；渲染器的烘焙条目在成功时失效、失败时恢复。`SIZE/SIZE2` 的 `FX/FY/FX2/FY2` 区域按 RE-EUPHORIA.md §7.8a 在命令期以百分之一像素执行（`SurfaceEdit::ScaleHundredths` → `FrozenSurface::scaled_hundredths` → `bilinear_hundredths`，与渲染器回退路径同一映射），删除帧构建期按图层位置小数平移区域的 0.495 规则。`update_surface` 记录每个目标最近一次缩放的编辑与源像素身份，相同缩放读取相同像素时复用当前冻结版本（`image_results`，随 `retire_frozen_pixels` 回收）。`Composite::execute` 增加不透明满 alpha Normal 的整行拷贝、均匀/画布填充的直接读取与资产行的 `RowKernel::blend_row`（每行一次模式分派；`blend_row_matches_per_pixel_blend` 逐像素等价，覆盖全部模式、flag、alpha 槽与行形状）；软渲染直接路径同样使用 `blend_row`。新增 `deferred_image_ops_execute_when_their_asset_arrives`：源资产未驻留时三个操作等待，资产到达后下一帧首按序执行且与命令期结果逐像素一致，仍未驻留的操作保持原位并继续阻塞同目标后续操作。真实锚点 `image_log`：title 5→3、4→4，sprites 4→0，settings 7→3，hover 4→0；`copy_log` 不变。`yu-gfx` 91、`yu-engine` 216（38 ignored）、`yu-render` 149（7 ignored）、GPU 命令矩阵（29.93s）、renderer ignored 7、条件穷举 6、seed=42、200,000 周期 soak 通过；固定 10,000 组 3,952,445 条命令、增量 `[40410000,40460000)` 50,000 组 19,760,422 条命令通过，unsupported/skipped/replay=0；报告为 `target/render-campaigns/{fixed-0-10000-1797355898675689000,incremental-40410000-40460000-1797355925154266000}.tsv`。`target/aot2/{g054p-final-normal.iecHgS,g054p-final-unfused.UJG5mp,g054p-final-capped.XUX9hB,g054p-final-capped-unfused.eFLpEt}` 与默认 `g054p-final-default.LeiZxl` 的 opcode、审计、逻辑命令、诊断一致，critical=0，原生动态 96.092359%，精灵图 SHA-256 不变；默认/AOT 存读档 19.60s/18.53s，`resource_lifecycle` 4 项通过（逻辑资源中位数不变，RSS +1.8%/+0.1%）。帧时间：title `close-1` 的屏幕 `COPY2` 现在在命令期冻结并物化（此前因子层有推迟操作而改读后端已呈现表面），两个全屏逐像素输入的合成约 31–33 ms，title max 47.8–49.1 ms（G054n 48.8、G054o 42.3），p99 12.8→39.5 ms；该合成吞吐与设置长帧一并留给性能阶段。
- G054n：多返回值 `RETURN` 使用共享原生 `Sink::Return`，按顺序求值后原子写回 caller；默认/AOT `yu-rt` 257/259 项通过。AOT 594 脚本、973 原生块、49 原生循环、279 链接入口；四场景原生命令 154,923,665/161,223,709，动态覆盖率 96.092359%。`target/aot2/{g054n-return-normal.MjLNYN,g054n-return-unfused.3xrHSY,g054n-return-capped.L2bgUx,g054n-return-capped-unfused.PVQYiP}`：normal/unfused 与 capped/capped+unfused 的 opcode、审计、逻辑命令、诊断一致；默认 `g054n-return-default.QqwbyH` 与 AOT normal 一致，精灵图 SHA-256 不变。默认/AOT 存读档 21.11s/21.29s，固定 10,000 组与 `yu-engine` 214 项（38 ignored）通过。增量 `[40310000,40360000)` 50,000 组、19,758,220 条命令通过，unsupported/skipped/replay=0；报告为 `target/render-campaigns/incremental-40310000-40360000-1797343928077336000.tsv`。设置长帧仍约 43–46 ms（`g054n-return-graphics.JzWHzR`），未达到性能门槛；1,160 主块预算实验无稳定收益，已恢复 960。
