# euphoria-switch

Euphoria HD 的 Nintendo Switch 原生移植，基于 `NotFaceGUI/yuris-kernel` 的源码快照。上游基准提交为 `8b48cf1144b8d53d337f6a33f6401619007c1a8e`；本仓库不保留原项目的 Git 历史，默认分支为 `main`。

## 当前状态

已打通第一个移植闭环：

- Rust/newlib + devkitA64 交叉编译，可生成 Application `dist/euphoria-switch.nsp`，同时保留 `dist/euphoria-switch.nro`；
- NSP 可直接从 Switch 主界面启动，本地游戏资源可打入 RomFS，也可从 SD 卡读取；
- soft 后端运行原始 YU-RIS 0.474 脚本，直接 Normal 混合路径使用整数优化；
- SDL2 优先使用加速渲染器并回退到软件模式，以 1280×720 宽屏呈现 1024×768 游戏画面；
- Joy-Con、键盘和触摸输入，指针坐标保持原始游戏逻辑尺寸；
- `sdmc:/switch/euphoria/game` 数据路径与 `sdmc:/switch/euphoria/save` 可写存档路径；
- OFL Noto CJK 字体注入；
- 桌面 smoke 已使用真实 HD 数据执行 900 帧并生成正确截图。

**已确认 Switch 真机可以启动。** 当前版本仍静音，性能优化和汉化启动器内数据的提取尚未完成，不能视为完全可玩。每 300 帧写入 `sdmc:/switch/euphoria/runtime.txt`，记录实际 SDL 渲染器及 tick/render 平均耗时，供真机性能复测。

## 准备游戏数据

仓库不附带游戏本体，用户必须自行准备合法取得的 Euphoria HD 日文版。将日文版的 `pac/`、`yscfg.dat` 和 `yssfs.dat` 放入本仓库的本地 `game/`：

```text
game/
├── pac/
│   ├── bn.ypf
│   ├── cg.ypf
│   └── ...
├── yscfg.dat
└── yssfs.dat
```

`game/` 和 `patch-source/` 均被 Git 忽略。构建脚本只复制运行数据，不会把 Windows EXE/DLL、旧存档、`.bak` 或 `.DS_Store` 打入 NSP。`patch/ysbin/` 和 `patch/translate.json` 存在时会叠加到 RomFS 游戏数据中。

## 构建 NSP

NSP 打包需要从**自己的 Switch** 导出的 `prod.keys`。密钥只通过只读挂载传给本地构建容器，不进入镜像、Git 或远程仓库。默认读取 `~/.switch/prod.keys`，也可显式指定：

```bash
export SWITCH_KEYSET=/path/to/prod.keys
./switch/docker-build.sh
```

输出：

```text
dist/euphoria-switch.nsp
dist/euphoria-switch.nro
```

本地存在 `game/pac/` 时，默认生成包含游戏数据的单文件 NSP；没有游戏数据时生成仅含程序的 NSP，运行数据需按下节放到 SD 卡。可用环境变量调整：

```bash
# 强制要求内嵌游戏，缺少 game/pac 时直接失败
EUPHORIA_BUNDLE_GAME=1 ./switch/docker-build.sh

# 不内嵌游戏，使用 SD 卡数据
EUPHORIA_BUNDLE_GAME=0 ./switch/docker-build.sh

# 只构建 NRO，不需要 prod.keys
EUPHORIA_NSP=0 ./switch/docker-build.sh
```

也可以在装有 devkitA64、libnx、switch-tools、switch-sdl2、hacBrewPack、rsync 和 Rust nightly-2026-11-25 的 `/opt/devkitpro` 环境直接运行：

```bash
./switch/build.sh
```

首次构建或依赖目录被清理后，先获取第三方源码；Switch 构建脚本会自动执行这一步：

```bash
./switch/prepare-third-party.sh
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

## 安装与数据路径

在支持自制 NSP 的 Switch 环境中，用 DBI 等安装器安装 `euphoria-switch.nsp`，然后从主界面启动。存档始终写入 `sdmc:/switch/euphoria/save/`，RomFS 只读。

若构建时未内嵌游戏，将本地 `game/` **目录中的运行数据**复制到：

```text
sdmc:/switch/euphoria/game/
```

NRO 是辅助调试产物，可放入 `sdmc:/switch/euphoria/` 并从 Homebrew Menu 启动；它使用 SD 卡游戏数据。`patch-source/` 只用于离线分析汉化，不是运行依赖。

基本输入：右摇杆 = 以可变速度移动可见指针，A/触摸 = 在指针位置左键点击，B = 右键，Start/Back = Esc，方向键 = 方向输入，肩键 = 滚轮。

## 源码目录

```text
crates/yu-engine/              共用引擎装配
crates/yu-platform/host-switch SDL2 宿主、显示、输入和 C shim
crates/yu-platform/horizon    Horizon getrandom 后端
switch/                       newlib 目标、依赖准备及 NRO/NSP 构建脚本
patches/                      第三方源码的最小修复补丁
third_party/                  构建时下载的源码（Git 忽略）及必要许可
patch/                        允许提交的汉化内容及字体
game/                         用户自备游戏（本地，Git 忽略）
patch-source/                 汉化源程序（本地，Git 忽略）
```

只允许提交 `patch/` 下的汉化内容：GBK `ysbin/` 脚本、`translate.json`，以及许可明确允许再分发的中文补丁字体。禁止提交 EXE/DLL、日文脚本、原始或替换 CG、语音、音乐、影片、存档、PSB/MDF、NSP 和游戏密钥。完整规则见 [`patch/README.md`](patch/README.md)。

## 许可

主项目继续使用 **GPL-3.0-or-later**，与 `yuris-kernel` 一致，见 [`LICENSE`](LICENSE) 和 [`NOTICE`](NOTICE)。第三方组件保持各自许可，下载的源码包保留其原始许可文本。游戏及汉化素材的权利归各自权利人所有，不因本项目的开源许可而改变。
