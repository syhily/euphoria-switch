# euphoria-switch

Euphoria HD 的 Nintendo Switch 原生移植，基于 `NotFaceGUI/yuris-kernel` 的源码快照。上游基准提交为 `8b48cf1144b8d53d337f6a33f6401619007c1a8e`；本仓库不保留原项目的 Git 历史，默认分支为 `main`。

## 当前状态

已打通第一个移植闭环：

- Rust/newlib + devkitA64 交叉编译，可生成 `dist/euphoria-switch.nro`；
- SDL2 RGBA 帧显示，soft 后端运行原始 YU-RIS 0.474 脚本；
- Joy-Con、键盘和触摸输入；
- `sdmc:/switch/euphoria/game` 数据路径与 `sdmc:/switch/euphoria/save` 可写存档路径；
- OFL Noto CJK 字体注入；
- 桌面 smoke 已使用真实 HD 数据执行 900 帧并生成正确截图。

**尚未进行 Switch 真机验证。** 当前版本静音，deko3d 和汉化启动器内数据的提取仍是后续工作，不能把 NRO 的构建成功视为真机已完全可玩。

## 构建

最简单的方式是使用 Docker：

```bash
./switch/docker-build.sh
```

该命令构建 `devkitpro/devkita64` 衍生工具链并输出：

```text
dist/euphoria-switch.nro
```

也可以在装有 devkitA64、libnx、switch-tools、switch-sdl2 和 Rust nightly-2026-11-25 的 `/opt/devkitpro` 环境直接运行：

```bash
./switch/build.sh
```

普通 Rust workspace 检查：

```bash
cargo check --workspace --all-targets --locked
```

真实数据的桌面冒烟测试：

```bash
cargo run --profile fast -p yu-host-switch --bin euphoria-smoke -- \
  game 900 target/euphoria-smoke.png
```

## 部署数据

仓库不附带游戏本体，用户必须自行准备合法取得的 Euphoria HD 日文版。

将本地 `game/` **目录中的内容**复制到 SD 卡：

```text
sdmc:/switch/euphoria/game/
```

将生成的 `euphoria-switch.nro` 放入 `sdmc:/switch/euphoria/`，从 Homebrew Menu 启动。存档写入 `sdmc:/switch/euphoria/save/`。当前 `game/` 包含原引擎、资源包、影片和本地存档；`patch-source/` 只用于离线分析汉化，不是运行依赖。

基本输入：A/触摸 = 左键，B = 右键，Start/Back = Esc，方向键 = 方向输入，肩键 = 滚轮，左摇杆 = 光标。

## 源码目录

```text
crates/yu-engine/              共用引擎装配
crates/yu-platform/host-switch SDL2 宿主、显示、输入和 C shim
crates/yu-platform/horizon    Horizon getrandom 后端
switch/                       newlib 目标、构建脚本和来源记录
third_party/                  swash、Horizon libc 与依赖许可
patch/                        允许提交的汉化内容及字体
game/                         用户自备游戏（本地，Git 忽略）
patch-source/                 汉化源程序（本地，Git 忽略）
tools/release/                第三方许可清单生成工具
```

只允许提交 `patch/` 下的汉化内容：GBK `ysbin/` 脚本、`translate.json`，以及许可明确允许再分发的中文补丁字体。禁止提交 EXE/DLL、日文脚本、原始或替换 CG、语音、音乐、影片、存档、PSB/MDF 和游戏密钥。完整规则见 [`patch/README.md`](patch/README.md)。

## 许可

主项目继续使用 **GPL-3.0-or-later**，与 `yuris-kernel` 一致，见 [`LICENSE`](LICENSE) 和 [`NOTICE`](NOTICE)。第三方组件保持各自许可，见 [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md)。游戏及汉化素材的权利归各自权利人所有，不因本项目的开源许可而改变。
