# 评估报告：移除 `std`、基于 libnx / aarch64-switch-rs 构建运行时

评估日期：2026-12-16

## 1. 结论摘要

**直接回答：no-std 在技术上可行，但对当前项目的全量落地属于中高难度平台重写，不是低风险的小改动。**

| 问题 | 结论 |
| --- | --- |
| 能不能在 Switch 上运行纯 `no_std` Rust 程序？ | **能。** `aarch64-switch-rs/nx` 0.6.0 已经是完整的 `#![no_std]` + `alloc` 用户态运行时示例，含 `rrt0` 启动、堆分配器、线程、同步、HID 输入、文件系统和纯 Rust IPC。 |
| 能不能彻底摆脱 `rust-libc` 补丁？ | **能，但前提是最终二进制不链接 `std`。** 只把部分 crate 改成 `no_std`、最终仍用 `std`，补丁仍然需要。 |
| 用 `aarch64-switch-rs/nx` 替换当前运行时是否可行？ | **有条件可行，高风险。** 最大障碍是当前渲染栈依赖 `wgpu` + 自研 deko3d HAL + libnx `nwindow` + SDL2 + libpng/FreeType/zlib；`nx` 只提供纯 Rust 的 2D framebuffer canvas，没有 deko3d/wgpu 后端，也未提供现成的音频输出和存档挂载上层封装。 |
| 全部改造需要多久？ | 粗估全职 **10–18 人周**（约 2–4 个月），其中先做 1–2 周 PoC 验证高风险点。若为了省掉 300 行 libc 补丁，投入产出比很低。 |
| 推荐方案 | 若没有强制“零 std”目标：**保留当前 std + libc 补丁**。若确实要走向纯 Rust：**先做 1–2 周 PoC 证明 `nx` + `wgpu`/deko3d 能共存并出画面**，再分阶段迁移；不要一次性大爆炸重写。 |

## 2. 当前基线与 `std` 依赖盘点

当前 Switch 目标：

- 自定义 target `aarch64-nintendo-switch-newlib`，链接 devkitA64 newlib 和 libnx。
- nightly 2026-11-25，`-Zbuild-std=std,panic_abort` 重建 `std`。
- 通过约 300 行 `libc-switch.patch` 修正 aarch64 Horizon newlib ABI。
- C 运行时垫片：`switch` 侧的 `horizon.c`（sysconf/getrandom/romfs/save）、`tls.c`（线程指针与退出）、`sdl_shim.c`（SDL2 控制器/触摸/音频/事件），以及 libpng、zlib、deko3d 静态库。
- 渲染：`yu-backend-deko3d` 实现 `wgpu-hal` trait，`wgpu 31` 使用默认特性，`pollster` 驱动异步调用。

全 workspace 约 1600 处 `std::` 引用（含测试与宿主工具，测试和 `yu-translate` 等宿主工具可继续保留 std）。运行时实际依赖的 `std` 能力：

| 能力 | 典型位置 | 运行时用途 |
| --- | --- | --- |
| `std::thread` / `scope` | `yu-host-switch/src/audio.rs`、`yu-engine/src/engine.rs`、`yu-render/src/core/texture.rs`、`yu-log/src/console.rs` | 音频混音线程、音效预热线程、资源预取线程、并行纹理解码、日志落盘线程 |
| `std::sync` | 各 crate | `Arc`/`Mutex`/`OnceLock`/`LazyLock`/`mpsc`/atomic |
| `std::fs` / `std::path` | `yu-engine/project.rs`、`patch.rs`、`keys.rs`、`uif.rs`、`yu-vfs`、`yu-save` | 游戏目录扫描、补丁加载、存档文件、资源读取、日志/错误输出 |
| `std::time` | `yu-engine/engine.rs`、`yu-render`、`yu-host-switch`、`yu-sound` | `Instant` 帧计时/性能统计，`SystemTime` 主要出现在测试 |
| `std::env` / `std::io` | `yu-engine`、`yu-log`、`host-switch` | 调试开关（`EUPHORIA_COMMAND_TRACE` 等）、stderr/stdout |
| 浮点数学 | `yu-render`、`yu-rt`、`yu-font`、`yu-gfx` | `.sqrt/.sin/.cos/.round/.floor/.abs` 等约 230 处，需要 `libm` |
| `Hash` 集合 | `yu-gfx`、`yu-rt`、`yu-render`、`yu-font`、`yu-format` | 可换成 `alloc` + `hashbrown` |

第三方依赖的 `std` 依赖情况：

| 依赖 | 当前用途 | no-std 状态 | 处理代价 |
| --- | --- | --- | --- |
| `wgpu` 31 / `wgpu-hal` 31 / `naga` 31 | GPU 抽象与着色器 | 源码本身已是 `#![no_std]`，但当前默认特性启用 `std`、dx12/metal/vulkan/gles 等 | 关闭默认特性，只启用自定义 HAL 所需项，需要验证 `wgpu-core` no-std 组合 |
| `pollster` | 阻塞等待 wgpu future | 使用 std | 很小，可替换为自写 `block_on` |
| `image` 0.25 | PNG/JPEG/GIF/WebP 解码与 PNG 编码 | 使用 std | 较大；需换纯 Rust no-std 解码器或保留 libpng C 桥接 |
| `freetype-rs` + C FreeType | 字形光栅化 | Rust 封装和 C 库走 newlib | 较大；换纯 Rust 光栅化或保留 C 桥 |
| `fontdb` 0.24 | 字体枚举/匹配 | 源码依赖 std（特性 `std`/`fs`） | 中等；项目已用 `ttf-parser`（本身 no-std），可替换为轻量自建字体索引 |
| `ttf-parser` | 字体解析/度量 | 已支持 no-std | 无需处理 |
| `hound`、`lewton`、`opus-pure` | WAV/Vorbis/Opus 解码 | 当前均依赖 std（`Cursor`、`io::Read` 等） | 中等；WAV 可自写，Vorbis/Opus 需 fork 改 no-std 或换实现 |
| `flate2` / zlib C | YPF 解压 | 可用 C FFI 或 no-std 后端 | 小到中等，项目已有 `zlib_horizon.c` |
| `time` 0.3 | `host_clock::local_now` 本地时间 | 启用 `local-offset` 依赖 std/libc | 小；改用 newlib/`localtime_r` 或 nx RTC/设置服务 |
| `parking_lot` | 自研 HAL 内锁 | 依赖 std | 小；换 `nx::sync`、`spin` 或 `lock_api` 自实现 |
| `log`、`sha1`、`sha2`、`memchr`、`bytemuck`、`hashbrown`、`smallvec` | 通用库 | 均有 no-std/alloc 能力 | 小 |

## 3. aarch64-switch-rs 技术栈评估

本次实际拉取并检查了 `nx`（tag `0.6.0`）、`cargo-nx`、`examples`、`setup-guide` 源码。

### 3.1 已提供的能力（正面）

- **运行时入口**：`nx::rrt0`、`mod0.s`、`rrt0.s`，支持 NRO（HBL）和 NSO 启动，弱符号自定义入口/版本初始化/模块名。
- **堆分配器**：全局 `linked_list_allocator::LockedHeap`，通过 `svcSetHeapSize` 获取内存，可自定义 `initialize_heap`。
- **线程**：`thread::Builder`、`spawn`、`JoinHandle`、`scope`、`park/unpark`、`sleep/yield`，基于 Horizon 内核线程和 futex。
- **同步**：`Mutex`、`RwLock`、futex 等待队列；基于 `lock_api`/原子操作。
- **panic/诊断**：`simple_panic_handler`、`abort` 分级、`LmLogger`/`SvcOutputLogger`/文件日志。
- **服务 IPC**：纯 Rust 的 CMIF/hipc 实现，覆盖 `fsp-srv`、`hid`、`applet`、`nv`、`vi`、`audout:u` 等客户端定义。
- **输入**：`nx::input::Context` 直接读取 HID 共享内存，提供按键、摇杆、触摸、键盘状态，可覆盖当前 `sdl_shim.c` 的大部分控制器/触摸输入。
- **文件系统**：`nx::fs` 通过 fsp IPC 挂载 SD 卡，提供打开/读写/目录遍历/创建/删除/重命名等；使用 `embedded-io` 风格的错误和读写。
- **GPU 基础**：`nx::gpu` 提供 vi/nv 服务、binder、graphic buffer、`Surface`、`CanvasManager`/`BufferedCanvas`（CPU 写 framebuffer 的 2D canvas）。
- **随机数**：`nx::rand` 基于 `spl` CSRNG 服务。

### 3.2 对当前项目的缺口与风险

| 缺口 | 影响 | 说明 |
| --- | --- | --- |
| **没有 deko3d / wgpu 后端** | 最高风险 | `nx` README TODO 明确写 “Actual hw-rendering? (maybe as a separate lib like deko3d)”。`gpu::canvas` 是 2D framebuffer 绘制，不是 deko3d 命令队列、管线、shader 资源。当前游戏渲染器必须保留 deko3d + wgpu-hal 路线，否则等于重写整个渲染器或降级软渲染。 |
| **与 libnx/SDL2/deko3d 混用未验证** | 高 | deko3d 与当前 C 依赖围绕 libnx/newlib 构建；`nx` 有自己的 `rrt0`、IPC 服务状态、分配器和线程实现。同时链接 libnx 和 nx 可能造成启动/服务/符号冲突，需要专门 PoC。 |
| **音频只有底层 IPC** | 中高 | `nx::service::audio` 只定义了 `IAudioOutManagerClient`/`IAudioOut` trait 和 `append_buffer`/`register_buffer_event`/`get_released_buffers` 等原始命令；没有现成环形缓冲、混音线程、事件等待封装。需要自行实现并测试延迟/卡顿。 |
| **文件系统 API 不是 `std::fs`** | 中 | 路径是 `&str` + `mount:/path`，无 `Path/PathBuf`，无 `std::io::Read/Seek`；当前 `yu-engine`/`yu-vfs`/`yu-save` 300+ 处路径与文件操作要迁到新的 `BytePath`/VFS trait。 |
| **没有现成 SaveData 挂载封装** | 中 | 需通过 fsp IPC 自己实现 System SaveData 挂载/创建/提交，或保留一小段 C/libnx 桥接；`nx` README 仍列有未完成的 fs 服务 TODO。 |
| **同步/通信基础设施不齐** | 中 | `nx::sync` 只有 Mutex/RwLock，没有 `Condvar`、`mpsc` channel；现有日志写线程、资源预取、纹理并行解码都依赖 channel，需要自建或改用其他并发模型。 |
| **时间/本地时区** | 小到中 | 只有 `svc::get_system_tick`；没有 `SystemTime`/`Instant`/本地时区封装，需要自行封装 tick、RTC、时区。 |
| **nightly 特性与版本演进** | 中 | `nx` 使用 `allocator_api`、`linkage`、`get_mut_unchecked`、`try_blocks`（applet/gpu 特性）等不稳定特性，仓库未固定 nightly 版本。与项目当前 `nightly-2026-11-25` 是否兼容需要验证；长期需 pin 住 `nx` commit + nightly。 |
| **打包流程不同** | 低到中 | `cargo-nx` 0.2.0 支持 NRO/NSP 元数据与 linkle 打包，但当前项目使用 hacbrewpack 生成含 control NCA/romfs 的完整 NSP。是否继续用 hacbrewpack 处理 nx 产出的 ELF / 还是迁到 cargo-nx，需要单独验证。 |
| **成熟度** | 中 | `nx` 约 143 个源文件、1.3 MB 代码，0.6.0 仍是 0.x API，社区规模较小；适合作为基础库，但关键游戏运行时路径需要自己兜底。 |

### 3.3 结论性判断

`aarch64-switch-rs` **足以作为纯 Rust no-std 运行时的骨架**，如果项目是纯 2D framebuffer 小工具，迁移会相当顺畅。但本项目是 **deko3d + wgpu-hal + FreeType/libpng/SDL2 + 多线程资源管线** 的重型游戏运行时，`nx` 当前没有覆盖最关键的 3D 渲染互操作层，因此不能把“接入 nx”看作简单替换。

## 4. 三条可行性路线对比

### 路线 A：保留当前 `std` + libc 补丁（现状基线）

- 工作量：约 0；补丁仅 300 行，升级 rust-libc 时按文档 rebase。
- 优点：现有渲染、音频、输入、存档、测试全部保留；性能与行为已调通；SDK/工具链成熟。
- 缺点：rust-libc ABI 补丁需要随 nightly 维护；依赖 newlib `std` 运行时（TLS、线程、panic、文件系统路径抽象）；二进制体积和抽象层开销更大。
- 适用：没有强制“运行时零 std”要求时的默认选择。

### 路线 B1：全量 no-std + aarch64-switch-rs `nx`（纯 Rust 运行时）

- 可行条件：必须接受改造 `yu-host-switch`、`yu-engine`、`yu-render`、`yu-sound`、`yu-font`、`yu-vfs`、`yu-save`、`yu-log` 等全部运行时 crate，并替换或 fork 所有依赖 std 的第三方库；必须解决 deko3d 接入问题。
- 最大风险点：`nx` 与 deko3d/libnx 共存，或者把 deko3d 移植到 `nx` 的 nv/vi 服务之上。后者不是小工程，因为 deko3d 是 C 库，内部依赖 libnx 的 nv 服务/窗口机制。
- 音频、存档、时间、线程通信都要补齐；没有现成方案的地方需要自研。
- 结论：**技术可行、长期架构纯粹，但按当前代码体量是一次 2–4 个月的重构项目，不适合直接切换。**

### 路线 B2：全量 no-std + 保留 libnx/newlib C 运行时栈（混合 FFI 路线）

思路：最终 Rust 二进制 `#![no_std]` + `alloc`，不使用 `std` 和 `rust-libc` crate；但仍通过 devkitA64 newlib + libnx 启动，用少量手写 C ABI 声明或小型 C shim 调用：

- 分配器：`malloc/free/memalign` 实现 `GlobalAlloc`（或者 `svcSetHeapSize` 自管堆）。
- 线程/同步：直接调用 pthread/newlib（复用现有 `tls.c` 的 TPIDR0 包装）或用 libnx `threadCreate`；Mutex 用 futex/原子。
- 文件/时间：调用 newlib POSIX `fopen/opendir/stat/clock_gettime`，或保留现有 C shim；不需要 Rust `std::fs`/`std::path`。
- 渲染/字体/图像/音频：**完整保留** deko3d、SDL2 shim、libpng、zlib、FreeType，不必移植到 `nx`。
- 需要改造的仅是 Rust 侧：所有 crate 改成 `no_std + alloc`，消除 `std::thread/fs/path/time/env/io/sync` 等用法，补齐自写线程/通道/时间/文件包装。

优点：

- 去掉 `std` 和 rust-libc 补丁，满足“no-std”目标。
- 规避了 `nx` 与 deko3d/libnx 不兼容、C 库全部替换、音频/存档重写等最大风险。
- 仍能保留当前已验证的渲染和输入/音频路径，迁移可以按 crate 逐步编译验证。

缺点：

- 仍链接 newlib C 运行时，不是“纯 Rust 零 C”，只是“Rust 侧不使用 std/libc crate”。
- 仍然要改造全部 std 用法和第三方 std crate（`image`、`fontdb`、`freetype-rs`、`hound`、`lewton`、`opus-pure` 等仍需替换或最小化封装），这部分工作量与 B1 大部分重叠。
- 需要手写少量 C/POSIX FFI，长期维护成本存在，但规模可控。

### 路线对比

| 维度 | A 现状 std+patch | B1 nx 纯 Rust no-std | B2 no-std + libnx/newlib FFI |
| --- | --- | --- | --- |
| 初始工作量 | 0 | 10–18 人周 | 8–14 人周 |
| 去掉 rust-libc 补丁 | 否 | 是 | 是 |
| 去掉 newlib/libc C 依赖 | 否 | 是 | 否（可继续用 C 库） |
| 复用现有 deko3d/wgpu 渲染栈 | 是 | 风险高/需桥接或重写 | 是 |
| 复用 SDL2/libpng/FreeType | 是 | 基本不能，需纯 Rust 替代 | 是 |
| 平台 API 成熟度 | 高 | 中低（nx 0.6.0 需补齐） | 高（libnx/newlib 成熟） |
| 长期纯 Rust 方向 | 差 | 最好 | 中 |
| 当前阶段推荐 | **默认推荐** | 仅在明确长期投入时考虑 | 若必须 no-std，优先做此路线 PoC |

**关键判断**：如果目标是“用 aarch64-switch-rs 重写运行时以获得纯 Rust 架构”，需要先接受 deko3d/wgpu 这块会决定项目成败；如果目标只是“去掉 std/libc 补丁并减少 ABI 依赖”，B2 路线比 B1 更快、更稳，不必为了 no-std 放弃已经调通的 C 渲染栈。

## 5. 推荐的分阶段落地计划（以可行性验证优先）

### Phase 0：1–2 周技术 PoC（强制 gate）

目标不是完整迁移，而是快速验证三个决定性问题：

1. **构建链 PoC**：用 `aarch64-switch-rs/nx` + `cargo-nx`（或自建 target）在当前 pinned nightly 上构建一个最小 hello-world NSP，确认 rrt0/NSP 安装启动正常。
2. **渲染互操作 PoC**：
   - B1：最小 `no_std` 程序同时接入 `nx` 与 deko3d，创建 `nwindowGetDefault` swapchain 并清屏/画三角形；验证是否能解决启动/服务/链接冲突。
   - B2：最小 `no_std` 程序走现有 libnx/newlib + deko3d，确认 `#![no_main]`/C `main`、`#[panic_handler]`、`GlobalAlloc`、pthread 包装可工作。
3. **运行能力 PoC**：nx 的 `input::Context` 读取 Joy-Con/触摸；`audout:u` 播放 100 ms PCM；挂载 SD 卡读写文件；System SaveData 挂载或回退 libnx；`svcGetSystemTick`/RTC 提供时间。

Gate 结论：
- 若 B1 的 nx+deko3d 不能稳定出画面，放弃 B1 纯 nx 方案，改走 B2 或保持 A。
- 若 B2 PoC 顺利，可按阶段推进 B2；如果连 B2 的线程/TLS/panic 稳定性都不能保证，则保持 A。

### Phase 1：纯逻辑 crate 无痛去 std（约 2–3 周）

把最容易移植、影响面大的逻辑 crate 改成 `#![cfg_attr(no_std, no_std)]` + `alloc` 风格，并保留宿主 `std` feature 跑全部测试：

- `yu-rt`、`yu-gfx`、`yu-format`：替换 `std::collections`/`OnceLock`/prelude 为 `alloc`/`hashbrown`/手写 OnceLock 或 `spin`；
- `yu-vfs`/`yu-save`：抽象出独立于 `std::fs` 的 `BytePath`/`FileSystem` trait（其实 `SaveFs` 已是好起点），宿主提供 std 实现，Switch 提供 nx 或 newlib 实现；
- `yu-sound`：自写 WAV 解析，Vorbis/Opus 评估 fork/替换；
- `yu-font`：用已存在的 `ttf-parser` 替换 `fontdb`；FreeType 光栅化保留 C 桥或找纯 Rust 光栅器；
- 所有浮点数学接入 `libm` 或 C libm FFI；为 no_std 的 panic/alloc 错误提供统一钩子。

验收：宿主 `cargo test` 全部保持绿色，crate 能在 `no_std + alloc` 下编译通过（不必立刻进最终二进制）。

### Phase 2：平台层与引擎核心适配（约 3–5 周）

- 新建/扩展 `yu-platform` 作为唯一平台抽象：线程、同步、时间、文件、随机、日志输出、环境参数读取。
- `yu-engine`/`yu-render` 去除 `std::fs`/`std::env`/`std::thread`/`std::time` 直接依赖，改用平台层。
- 预取线程、并行纹理解码、音效预热、音频混音线程改用平台线程/通道；明确是否使用 `std::thread::scope` 等价实现。
- 清理 `OnceLock`/`LazyLock` 初始化路径，避免首次帧分配竞争。
- 测试策略：保留宿主 std 测试，增加 `no_std` 目标编译检查（`cargo check --target ...`）。

### Phase 3：渲染栈与宿主运行时（约 3–5 周）

- `wgpu`：改用 `default-features = false`，仅保留所需特性；验证无 std 的 `wgpu-core`/`wgpu-hal` 与自研 deko3d HAL 组合；`pollster` 换成自有 block_on。
- `yu-backend-deko3d`：标准库容器改 `alloc`，`parking_lot` 换平台锁，shader manifest/读取改平台文件接口；保留 deko3d FFI。
- `yu-host-switch`：替换 `main`/启动、SDL shim、错误上报、音频/输入/保存挂载；若 B2 路线则只需薄 C 桥接现成 SDL/deko3d。
- 打包：验证 ELF→NSO/NSP 流程和 romfs/control/存档权限与当前一致。

### Phase 4：集成、性能与稳定性回归（约 2–4 周）

- 全流程启动、开场视频、音频延迟、存档迁移、触摸/指针、长时间运行内存稳定性。
- 对比现有 std 构建的帧率、内存占用、启动时间与二进制大小。
- 删除临时桥接、锁定工具链和 `nx` 版本、更新文档与构建脚本。

## 6. 主要风险与缓解

| 风险 | 等级 | 缓解 |
| --- | --- | --- |
| `nx` 与 deko3d/libnx 启动/服务冲突 | 高 | Phase 0 用最小样例验证；不能解决则切 B2 或保留 A |
| `wgpu 31` 关闭 std 特性后无法用自定义 HAL | 中高 | PoC 中单独 `cargo check` + 上机验证；必要时给 wgpu 提 issue/补丁或评估只保留 deko3d 直连层 |
| FreeType/libpng/SDL2 被新的 no-std 工具链阻断 | 中高 | B2 保留 newlib C 调用；B1 需准备纯 Rust 替代并评估字形/图片差异 |
| 替换 `image`/Vorbis/Opus 造成行为/性能回归 | 中 | 保留解码回归样本；先做特性比对，必要时 fork 最小 no-std 支持 |
| 线程/TLS/panic/分配器在 Horizon 上崩溃 | 中高 | 复用已验证的 `tls.c` 或 nx thread；Phase 0 做压力 PoC；保留 error.txt 诊断 |
| nightly/`nx` API 漂移 | 中 | 固定 toolchain 和 nx commit；CI/Docker 内验证；不要把“latest nightly”作为依赖 |
| 工作量低估 | 中 | 以 Phase 0 gate 决定是否继续；按 crate 分批合入，不切大分支 |

## 7. 最终建议

1. **结论不是“no-std 做不到”**：`aarch64-switch-rs` 已经证明 Horizon 上的纯 Rust `no_std + alloc` 运行时完全能跑，rrt0、堆、线程、同步、输入、FS、IPC 都有现成基础。
2. **但对本项目，“全量切换到 nx no-std”目前不划算也不低风险**：核心阻塞不是 Rust 语法改造，而是 **deko3d/wgpu 渲染栈、SDL2/FreeType/libpng C 依赖、音频/存档服务封装**。
3. 如果决定推进 no-std，推荐顺序是：
   - 先做 **Phase 0 PoC**，同时验证 B1（nx+deko3d）和 B2（no-std+libnx/newlib FFI）；
   - 若目标是尽快去掉 `std` 且保留现有渲染/音频资产，**B2 更现实**；
   - 若目标是长期纯 Rust 生态且愿意接受补齐 `nx` 的 GPU/音频/存档能力，再走 **B1**，并预算 10–18 人周；
   - 若只是消除 libc patch 带来的麻烦，继续 **A（现状 std + 300 行补丁）** 的收益最高。
