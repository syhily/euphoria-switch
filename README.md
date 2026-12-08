# euphoria-switch

Euphoria HD 的 Nintendo Switch 原生移植，基于 `NotFaceGUI/yuris-kernel` 的源码快照。上游基准提交为 `8b48cf1144b8d53d337f6a33f6401619007c1a8e`；本仓库不保留原项目的 Git 历史，默认分支为 `main`。

## 当前状态

项目处于 Switch 移植初始化阶段，**尚不能生成可运行的 NRO**。当前保留并整理运行时内核，后续工作为 Switch 宿主、deko3d、Joy-Con/触摸输入和音频设备适配。

已移除桌面 CLI、Android/iOS/wasm 宿主、trace、E-mote、上游文档、集成测试和示例。Euphoria HD 使用 PNG 立绘，不需要 E-mote/PSB 运行时。

保留的模块：

- YU-RIS 0.474 脚本、变量、标签、任务和存档支持；
- YPF、PNG/JPEG/BMP、Ogg Vorbis、字体和 MPEG-1 影片支持；
- soft/wgpu 渲染接口及 Switch 后端所需的输入、文件和磁盘抽象；
- GPL 与第三方许可文件。

## 本地目录

```text
crates/          Switch 移植保留的 Rust 内核
third_party/     本地 swash 与依赖许可
patch/           允许提交的汉化补丁及规则
game/            用户自备的 HD 日文版（本地，Git 忽略）
patch-source/    汉化启动器与 DLL（仅用于离线提取，Git 忽略）
tools/release/   第三方许可清单生成工具
```

`game/` 当前包含原引擎、运行资源、影片和本地存档。`patch-source/` 只用于分析、提取汉化，不是 Switch 的运行依赖。

## 数据分发规则

仓库不附带游戏本体，用户必须自行准备合法取得的 Euphoria HD 日文版并构建。

只允许提交 `patch/` 下的汉化内容：GBK `ysbin/` 脚本、`translate.json`，以及许可明确允许再分发的中文补丁字体。禁止提交 EXE/DLL、日文脚本、原始或替换 CG、语音、音乐、影片、存档、PSB/MDF 和游戏密钥。完整规则见 [`patch/README.md`](patch/README.md)。

## 构建检查

当前阶段可检查精简后的 Rust workspace：

```bash
cargo check --workspace --locked
```

Switch 工具链和 NRO 构建入口尚未落地，不能用本仓库单独生成游戏。

## 许可

主项目继续使用 **GPL-3.0-or-later**，与 `yuris-kernel` 一致，见 [`LICENSE`](LICENSE) 和 [`NOTICE`](NOTICE)。第三方组件保持各自许可，见 [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md)。

游戏及汉化素材的权利归各自权利人所有，不因本项目的开源许可而改变。
