//! 性能 smoke 套件(`euphoria-perf`)。
//!
//! 用真实的页面入口标签(与宿主按键同一路径)把游戏驱动到各主要界面,
//! 逐帧采集 `FrameReport`(tick/render/命令数/层/op/声音)与 `frame_build_ms`/
//! `preload_ms`,每个场景结束后做一次状态审计(层数/op/任务/纹理预算/
//! 图像与复制日志/诊断),并对可疑项输出 findings。
//!
//! 目标不是"截图对比",而是回答:哪个场景、在哪一帧、把时间花在
//! VM 命令、合成建帧、渲染还是资产装载上;有没有随操作次数增长的
//! 层/日志/内存/任务;有没有一次性尖峰(页面打开、场景切换)。
//!
//! ```text
//! cargo build --profile fast -p yu-host-switch --bin euphoria-perf
//! ./target/fast/euphoria-perf game                    # 全部常规场景
//! ./target/fast/euphoria-perf game --long             # 加长时间剧情扫描
//! ./target/fast/euphoria-perf game --scenario menu-config --shots
//! ./target/fast/euphoria-perf game --baseline target/perf/report.json
//! ```
//!
//! 默认输出 `target/perf/report.json`;`--save-baseline` 写基线、
//! `--baseline` 与基线逐步骤比对(p50/p99/max 涨幅 >25% 记为回归)。
//! `--fail-on warn|critical|never` 控制退出码(默认 critical:只在泄漏/
//! Fatal 时失败;严格性能门禁用 `--fail-on warn`)。
//!
//! 注意:桌面宿主用 soft 后端(与真机 wgpu 的 GPU 侧不同),但 VM、
//! 合成建帧、层/op 结构、资产装载是同一套代码;报告里的 `commands`、
//! `layers`、`ops`、`build_ms` 对真机同样成立。`sound_*` 指标需要真机
//! 音频线程,桌面上为 0。

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use yu_engine::engine::{Engine, FrameOpSummary, FrameReport};
use yu_host_switch::create_engine_with_gpu;
use yu_format::json::Value as Json;

// ------------------------------------------------------------------ 命令行

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum FailOn {
    Never,
    Critical,
    Warn,
}

#[derive(Clone)]
struct Options {
    root: PathBuf,
    out: PathBuf,
    only: Vec<String>,
    long: bool,
    shots: bool,
    vm_profile: bool,
    strict_transitions: bool,
    true_names: bool,
    pump_cap: Option<usize>,
    /// VM 墙钟预算(毫秒;`Some(0)` 视为关闭)。验证帧预算泵对突发帧的
    /// 摊薄效果用;基线口径必须保持默认(无预算)。
    frame_budget_ms: Option<u64>,
    baseline: Option<PathBuf>,
    save_baseline: Option<PathBuf>,
    fail_on: FailOn,
}

fn parse_args() -> Options {
    let mut opts = Options {
        root: PathBuf::from("game"),
        out: PathBuf::from("target/perf"),
        only: Vec::new(),
        long: false,
        shots: false,
        vm_profile: false,
        strict_transitions: false,
        true_names: false,
        pump_cap: None,
        frame_budget_ms: None,
        baseline: None,
        save_baseline: None,
        fail_on: FailOn::Critical,
    };
    let mut args = std::env::args().skip(1);
    let mut positional = true;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--long" => opts.long = true,
            "--shots" => opts.shots = true,
            "--vm-profile" => opts.vm_profile = true,
            "--strict" => opts.strict_transitions = true,
            "--true-names" => opts.true_names = true,
            "--pump-cap" => {
                opts.pump_cap = Some(
                    args.next()
                        .expect("--pump-cap requires a command count")
                        .parse()
                        .expect("--pump-cap requires an integer"),
                )
            }
            "--frame-budget-ms" => {
                let value: u64 = args
                    .next()
                    .expect("--frame-budget-ms requires a millisecond count")
                    .parse()
                    .expect("--frame-budget-ms requires an integer");
                opts.frame_budget_ms = if value == 0 { None } else { Some(value) };
            }
            "--scenario" => {
                let value = args.next().expect("--scenario requires a name");
                opts.only.extend(
                    value
                        .split(',')
                        .filter(|s| !s.is_empty())
                        .map(str::to_string),
                );
            }
            "--out" => opts.out = PathBuf::from(args.next().expect("--out requires a directory")),
            "--baseline" => {
                opts.baseline = Some(PathBuf::from(args.next().expect("--baseline requires a file")))
            }
            "--save-baseline" => {
                opts.save_baseline = Some(PathBuf::from(
                    args.next().expect("--save-baseline requires a file"),
                ))
            }
            "--fail-on" => {
                opts.fail_on = match args.next().expect("--fail-on requires a level").as_str() {
                    "never" => FailOn::Never,
                    "critical" => FailOn::Critical,
                    "warn" => FailOn::Warn,
                    other => panic!("--fail-on accepts only never|critical|warn, got {other}"),
                }
            }
            "--list" => {
                for scenario in scenario_defs() {
                    println!("{}", scenario.name);
                }
                std::process::exit(0);
            }
            "-h" | "--help" => {
                print_help();
                std::process::exit(0);
            }
            other if positional && !other.starts_with('-') => {
                opts.root = PathBuf::from(other);
                positional = false;
            }
            other => panic!("unknown argument {other} (--help for usage)"),
        }
    }
    opts
}

fn print_help() {
    println!(
        "euphoria-perf <game-root> [--scenario a,b] [--long] [--shots] [--vm-profile]\n\
         \x20             [--out dir] [--baseline file] [--save-baseline file] [--strict]\n\
         \x20             [--pump-cap n]\n\
         \x20             [--fail-on never|critical|warn] [--list]"
    );
}

// ------------------------------------------------------------------ 场景动作

#[derive(Clone)]
enum Action {
    /// 纯等待(逻辑帧)。
    Wait { name: &'static str, frames: u32 },
    /// 每隔 `every` 帧在 `(x,y)` 点击一次(按下 1 帧、松开 1 帧)。
    Click {
        name: &'static str,
        frames: u32,
        every: u32,
        x: i64,
        y: i64,
    },
    /// 依次把光标移到每个点并点击一次,每个点停留 `frames_each` 帧。
    ClickPoints {
        name: &'static str,
        points: &'static [(i64, i64)],
        frames_each: u32,
    },
    /// 只移动光标(悬停),每个点 `frames_each` 帧。
    Hover {
        name: &'static str,
        points: &'static [(i64, i64)],
        frames_each: u32,
    },
    /// 滚轮:每 `every` 帧一次上/下滚。
    Wheel {
        name: &'static str,
        frames: u32,
        every: u32,
        down: bool,
    },
    /// 按住一个键/按钮 `frames` 帧。
    Hold {
        name: &'static str,
        button: &'static str,
        frames: u32,
    },
    /// 按住 `button` 的同时每 `every` 帧点击一次;每次点击轮流落在 `points`
    /// 的下一项(用于既要推进对话、又要越过选项框的长扫描)。
    HoldClick {
        name: &'static str,
        button: &'static str,
        frames: u32,
        every: u32,
        points: &'static [(i64, i64)],
    },
    /// 调一次宿主页面入口标签,再等待 `frames` 帧(测量该页面的入场/退出尖峰)。
    Call {
        name: &'static str,
        label: &'static [u8],
        frames: u32,
    },
    /// 直接把主任务重置到指定脚本位置(诊断用,精确重放一段剧情)。
    Jump {
        name: &'static str,
        script: u32,
        pc: u32,
    },
    /// 写一张截图(不推进帧)。
    Shot {
        name: &'static str,
        file: &'static str,
    },
    /// 状态审计(不推进帧)。`anchor` 相同的审计才互相比较(判断增长);
    /// 不同阶段的状态(例如读档后)不应和读档前比。
    Audit {
        name: &'static str,
        anchor: Option<&'static str>,
    },
}

struct StepDef {
    action: Action,
    /// 步骤本身是一次页面/场景切换(单帧批量脚本),不是稳态输入。
    transition: bool,
    warm: bool,
}

struct Scenario {
    name: &'static str,
    steps: Vec<StepDef>,
}

fn step(action: Action) -> StepDef {
    let transition = matches!(action, Action::Call { .. });
    StepDef {
        action,
        transition,
        warm: false,
    }
}

fn scenario(name: &'static str, warm: Vec<Action>, steps: Vec<Action>) -> Scenario {
    let mut all = Vec::with_capacity(warm.len() + steps.len());
    all.extend(warm.into_iter().map(|action| {
        let transition = matches!(action, Action::Call { .. });
        StepDef {
            action,
            transition,
            warm: true,
        }
    }));
    all.extend(steps.into_iter().map(step));
    Scenario { name, steps: all }
}

// 画面坐标(1024×768,与宿主视口一致)。
const ADVANCE: (i64, i64) = (820, 405);
const CONFIG_TABS: &[(i64, i64)] = &[(240, 45), (392, 45), (548, 45), (724, 45)];
const BOTTOM_BUTTONS: &[(i64, i64)] = &[
    (320, 740),
    (420, 740),
    (520, 740),
    (620, 740),
    (720, 740),
    (820, 740),
    (920, 740),
];
/// 长扫描的点击落点:正文推进 + 两个选项(有选项时点第一个/第二个)。
const SCAN_POINTS: &[(i64, i64)] = &[ADVANCE, (500, 287), (500, 363)];
/// 存档页的 10 个槽位(左列/右列 × 5 行)与 CG 鉴赏缩略图网格。
const SAVE_SLOTS: &[(i64, i64)] = &[
    (130, 190),
    (610, 190),
    (130, 285),
    (610, 285),
    (130, 385),
    (610, 385),
    (130, 480),
    (610, 480),
    (130, 570),
    (610, 570),
];
const CG_THUMBS: &[(i64, i64)] = &[
    (160, 190),
    (360, 190),
    (560, 190),
    (760, 190),
    (160, 360),
    (360, 360),
    (560, 360),
    (760, 360),
    (160, 530),
    (360, 530),
    (560, 530),
    (760, 530),
];
const MENU_BUTTONS: &[(i64, i64)] = &[(760, 390), (760, 440), (760, 490), (760, 550), (760, 610)];

/// 标题画面(不点击)。
fn warm_title() -> Vec<Action> {
    vec![
        Action::Wait {
            name: "warm-boot",
            frames: 420,
        },
        Action::Wait {
            name: "warm-title-idle",
            frames: 120,
        },
    ]
}

/// 从标题点击进入游戏主画面(序章对话中)。
fn warm_game() -> Vec<Action> {
    let mut warm = warm_title();
    warm.push(Action::Click {
        name: "warm-start",
        frames: 520,
        every: 10,
        x: ADVANCE.0,
        y: ADVANCE.1,
    });
    warm.push(Action::Wait {
        name: "warm-enter",
        frames: 60,
    });
    warm
}

fn scenario_defs() -> Vec<Scenario> {
    vec![
        // 启动到标题,再空转一段时间看标题动画/循环。
        scenario(
            "boot-title",
            warm_title(),
            vec![
                Action::Wait {
                    name: "title-hold",
                    frames: 240,
                },
                Action::Shot {
                    name: "shot-title",
                    file: "boot-title.png",
                },
                Action::Audit {
                    name: "title",
                    anchor: None,
                },
            ],
        ),
        // 标题画面的设置页:打开 → 四个标签页 → 关闭,重复两轮。
        scenario(
            "title-config",
            warm_title(),
            vec![
                Action::Call {
                    name: "open-0",
                    label: b"ES.TITLE.BTN.CONFIG.ON",
                    frames: 120,
                },
                Action::ClickPoints {
                    name: "tabs-0",
                    points: CONFIG_TABS,
                    frames_each: 40,
                },
                Action::Call {
                    name: "close-0",
                    label: b"ES.CONFIG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle0",
                    anchor: Some("cycle"),
                },
                Action::Call {
                    name: "open-1",
                    label: b"ES.TITLE.BTN.CONFIG.ON",
                    frames: 120,
                },
                Action::Call {
                    name: "close-1",
                    label: b"ES.CONFIG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle1",
                    anchor: Some("cycle"),
                },
            ],
        ),
        // 正文推进 + 快进:文本排版、场景切换、CG/声音装载的主路径。
        scenario(
            "dialogue",
            warm_game(),
            vec![
                Action::Click {
                    name: "advance",
                    frames: 480,
                    every: 8,
                    x: ADVANCE.0,
                    y: ADVANCE.1,
                },
                Action::Hold {
                    name: "fast-forward",
                    button: "KEY_CTRL",
                    frames: 360,
                },
                Action::Click {
                    name: "advance-2",
                    frames: 240,
                    every: 8,
                    x: ADVANCE.0,
                    y: ADVANCE.1,
                },
                Action::Shot {
                    name: "shot-dialogue",
                    file: "dialogue.png",
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        // 人物介绍段:逐行切换立绘(st/x/y/z/set/wa/del/nop SET),
        // 用调试跳转直达 s139 pc211,避开几十分钟的常规推进。
        scenario(
            "s139-sprites",
            warm_game(),
            vec![
                Action::Jump {
                    name: "jump-s139",
                    script: 139,
                    pc: 211,
                },
                Action::Click {
                    name: "intro-lines",
                    frames: 240,
                    every: 8,
                    x: ADVANCE.0,
                    y: ADVANCE.1,
                },
                Action::Shot {
                    name: "shot-s139",
                    file: "s139-sprites.png",
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        // 历史规模检测:先快进 ~1500 帧把消息历史/已读状态堆起来,再开
        // LOG 翻页返回——捕捉「随游玩时长线性变贵」的开销(LOG 重建、
        // 已读落盘、历史层重建)。
        scenario(
            "log-scale",
            warm_game(),
            vec![
                Action::HoldClick {
                    name: "build-history",
                    button: "KEY_CTRL",
                    frames: 1500,
                    every: 12,
                    points: SCAN_POINTS,
                },
                Action::Audit {
                    name: "mid",
                    anchor: Some("scale"),
                },
                Action::Call {
                    name: "log",
                    label: b"ES.GAMEMAIN.BTN.LOG.ON",
                    frames: 120,
                },
                Action::Wheel {
                    name: "scroll-down",
                    frames: 90,
                    every: 6,
                    down: true,
                },
                Action::Call {
                    name: "back",
                    label: b"ES.LOG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "after",
                    anchor: Some("scale"),
                },
            ],
        ),
        // 存档风暴:连续 4 次快速存档 + 每次后审计。真机上每次存档都要过
        // 系统 SaveData 提交;历史/已读状态增长后存档成本会爬升,这里直接
        // 把逐次成本摆出来。
        scenario(
            "save-storm",
            warm_game(),
            vec![
                Action::Call {
                    name: "qsave-0",
                    label: b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
                    frames: 90,
                },
                Action::Audit {
                    name: "qs0",
                    anchor: Some("qs"),
                },
                Action::Call {
                    name: "qsave-1",
                    label: b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
                    frames: 90,
                },
                Action::Audit {
                    name: "qs1",
                    anchor: Some("qs"),
                },
                Action::Call {
                    name: "qsave-2",
                    label: b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
                    frames: 90,
                },
                Action::Audit {
                    name: "qs2",
                    anchor: Some("qs"),
                },
                Action::Call {
                    name: "qsave-3",
                    label: b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
                    frames: 90,
                },
                Action::Audit {
                    name: "qs3",
                    anchor: Some("qs"),
                },
            ],
        ),
        // 影片路径:跳到 es.MOVIEPLAY.SET 的真实调用点(s188@164,视频在
        // pac/normal_bad.ypf)。桌面 perf 宿主未接影片后端,MOVIE 命令静默
        // 不播放(movie_frames 保持 0),本场景覆盖的是宏设置/信息轮询/
        // 让出回路;真机接 builtin 后端后 movie_frames>0 才是解码路径本身。
        // 此前没有任何场景走进这条重路径(OPEN/LOST 检测仍需真机)。
        scenario(
            "movie",
            warm_game(),
            vec![
                Action::Jump {
                    name: "jump-movie",
                    script: 188,
                    pc: 164,
                },
                Action::Wait {
                    name: "play",
                    frames: 600,
                },
                Action::Shot {
                    name: "shot-movie",
                    file: "movie.png",
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        // 游戏内菜单 → 环境设置:四个标签页、上下滚动、返回;三轮看增长。
        scenario(
            "menu-config",
            warm_game(),
            vec![
                Action::Call {
                    name: "menu-0",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "config-0",
                    label: b"ES.MENU.BTN.CONFIG.ON",
                    frames: 120,
                },
                Action::ClickPoints {
                    name: "tabs-0",
                    points: CONFIG_TABS,
                    frames_each: 40,
                },
                Action::Wheel {
                    name: "scroll-down",
                    frames: 90,
                    every: 6,
                    down: true,
                },
                Action::Wheel {
                    name: "scroll-up",
                    frames: 90,
                    every: 6,
                    down: false,
                },
                Action::Call {
                    name: "back-0",
                    label: b"ES.CONFIG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-back-0",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle0",
                    anchor: Some("cycle"),
                },
                Action::Call {
                    name: "menu-1",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "config-1",
                    label: b"ES.MENU.BTN.CONFIG.ON",
                    frames: 120,
                },
                Action::Call {
                    name: "back-1",
                    label: b"ES.CONFIG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-back-1",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle1",
                    anchor: Some("cycle"),
                },
                Action::Call {
                    name: "menu-2",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "config-2",
                    label: b"ES.MENU.BTN.CONFIG.ON",
                    frames: 120,
                },
                Action::Call {
                    name: "back-2",
                    label: b"ES.CONFIG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-back-2",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle2",
                    anchor: Some("cycle"),
                },
            ],
        ),
        // 存档页:翻页 + 选槽 + 返回,两轮。
        scenario(
            "save-page",
            warm_game(),
            vec![
                Action::Call {
                    name: "menu-0",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "save-0",
                    label: b"ES.MENU.BTN.SAVE.ON",
                    frames: 120,
                },
                Action::Shot {
                    name: "shot-save",
                    file: "save-page.png",
                },
                Action::Hover {
                    name: "slots-hover",
                    points: SAVE_SLOTS,
                    frames_each: 12,
                },
                Action::Call {
                    name: "page-next-0",
                    label: b"ES.SAVE.BTN.PAGENEXT.ON",
                    frames: 45,
                },
                Action::Call {
                    name: "page-prev-0",
                    label: b"ES.SAVE.BTN.PAGEPREV.ON",
                    frames: 45,
                },
                Action::Call {
                    name: "plate-0",
                    label: b"ES.SAVE.BTN.PLATE.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "back-0",
                    label: b"ES.SAVE.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-back-0",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle0",
                    anchor: Some("cycle"),
                },
                Action::Call {
                    name: "menu-1",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "save-1",
                    label: b"ES.MENU.BTN.SAVE.ON",
                    frames: 120,
                },
                Action::Call {
                    name: "back-1",
                    label: b"ES.SAVE.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-back-1",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle1",
                    anchor: Some("cycle"),
                },
            ],
        ),
        // 读档页:翻页/返回,再做一次真实读档(先快速存档保证有档)。
        scenario(
            "load-page",
            warm_game(),
            vec![
                Action::Call {
                    name: "qsave",
                    label: b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-0",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "load-0",
                    label: b"ES.MENU.BTN.LOAD.ON",
                    frames: 120,
                },
                Action::Shot {
                    name: "shot-load",
                    file: "load-page.png",
                },
                Action::Call {
                    name: "page-next-0",
                    label: b"ES.LOAD.BTN.PAGENEXT.ON",
                    frames: 45,
                },
                Action::Call {
                    name: "page-prev-0",
                    label: b"ES.LOAD.BTN.PAGEPREV.ON",
                    frames: 45,
                },
                Action::Call {
                    name: "back-0",
                    label: b"ES.LOAD.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-back-0",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle0",
                    anchor: Some("cycle"),
                },
                Action::Call {
                    name: "menu-1",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "load-1",
                    label: b"ES.MENU.BTN.LOAD.ON",
                    frames: 120,
                },
                Action::Call {
                    name: "plate-load",
                    label: b"ES.LOAD.BTN.PLATE.ON",
                    frames: 150,
                },
                Action::Audit {
                    name: "loaded",
                    anchor: None,
                },
            ],
        ),
        // 快速存档/快速读档(不经菜单的存档路径)。
        scenario(
            "qsave-qload",
            warm_game(),
            vec![
                Action::Call {
                    name: "qsave",
                    label: b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
                    frames: 90,
                },
                Action::Call {
                    name: "qload-dialog",
                    label: b"ES.GAMEMAIN.BTN.QLOADDLG.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "qload-dialog-no",
                    label: b"ES.QLOAD.BTN.NO.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "qload",
                    label: b"ES.GAMEMAIN.BTN.QLOAD.ON.LEnd",
                    frames: 150,
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        // 消息历史(LOG)页:翻页 + 返回。
        scenario(
            "log-page",
            warm_game(),
            vec![
                Action::Call {
                    name: "log",
                    label: b"ES.GAMEMAIN.BTN.LOG.ON",
                    frames: 120,
                },
                Action::Wheel {
                    name: "scroll-down",
                    frames: 90,
                    every: 6,
                    down: true,
                },
                Action::Wheel {
                    name: "scroll-up",
                    frames: 60,
                    every: 6,
                    down: false,
                },
                Action::Call {
                    name: "back",
                    label: b"ES.LOG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        // CG 鉴赏:CGMODE 打开 → 缩略图悬停 → 点开一张 → 逐级返回。
        scenario(
            "cgmode",
            warm_game(),
            vec![
                Action::Call {
                    name: "open",
                    label: b"ES.GAMEMAIN.BTN.CGMODE.ON",
                    frames: 120,
                },
                Action::Shot {
                    name: "shot-cgmode",
                    file: "cgmode.png",
                },
                Action::Hover {
                    name: "thumbs",
                    points: CG_THUMBS,
                    frames_each: 15,
                },
                Action::ClickPoints {
                    name: "open-cg",
                    points: &[(560, 360)],
                    frames_each: 120,
                },
                Action::Call {
                    name: "view-back",
                    label: b"ES.CGMODE.BTN.VIEW.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "back",
                    label: b"ES.CGMODE.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        // 悬停:底部按钮栏 + 菜单按钮逐个划过(按钮 hover 会重画/合成缩略图)。
        scenario(
            "hover-buttons",
            warm_game(),
            vec![
                Action::Hover {
                    name: "bottom-bar",
                    points: BOTTOM_BUTTONS,
                    frames_each: 20,
                },
                Action::Call {
                    name: "menu",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 45,
                },
                Action::Hover {
                    name: "menu-buttons",
                    points: MENU_BUTTONS,
                    frames_each: 20,
                },
                Action::Call {
                    name: "menu-back",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 60,
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        // 长空闲:没有输入时的逐帧成本与状态漂移。
        scenario(
            "idle",
            warm_game(),
            vec![
                Action::Audit {
                    name: "start",
                    anchor: Some("idle"),
                },
                Action::Wait {
                    name: "idle",
                    frames: 900,
                },
                Action::Audit {
                    name: "end",
                    anchor: Some("idle"),
                },
            ],
        ),
    ]
}

fn long_scenario() -> Scenario {
    scenario(
        "story-scan",
        warm_game(),
        vec![
            Action::HoldClick {
                name: "fast-scan",
                button: "KEY_CTRL",
                frames: 3000,
                every: 12,
                points: SCAN_POINTS,
            },
            Action::Shot {
                name: "shot-scan",
                file: "story-scan.png",
            },
            Action::Audit {
                name: "after",
                anchor: None,
            },
        ],
    )
}

// ------------------------------------------------------------ 统计与结果

/// 字形缓存计数快照(诊断;`Engine::glyph_cache_stats` 的平面视图,
/// perf 二进制不直接依赖 yu-font 类型)。
#[derive(Clone, Copy, Default)]
struct GlyphSnap {
    misses: u64,
    insertions: u64,
    evictions: u64,
    entries: usize,
}

fn glyph_snap(engine: &Engine) -> GlyphSnap {
    engine.glyph_cache_stats().map_or_else(
        GlyphSnap::default,
        |stats| GlyphSnap {
            misses: stats.misses,
            insertions: stats.insertions,
            evictions: stats.evictions,
            entries: stats.entries,
        },
    )
}

/// `VARACT` 字符串子操作计数快照(`Engine::varact_op_stats` 的平面视图)。
#[derive(Clone, Copy, Default)]
struct VaractSnap {
    ops: u64,
    bytes: u64,
}

fn varact_snap(engine: &Engine) -> VaractSnap {
    let (ops, bytes) = engine.varact_op_stats();
    VaractSnap {
        ops: ops.iter().sum(),
        bytes,
    }
}

struct StepStats {
    name: &'static str,
    warm: bool,
    transition: bool,
    times: Vec<f64>,
    wall: Vec<f64>,
    commands: u64,
    max_commands: u32,
    max_ops: u32,
    max_layers: u32,
    max_active: u32,
    max_visible: u32,
    max_tick: f64,
    max_vm: f64,
    sum_vm: f64,
    max_build: f64,
    max_render: f64,
    max_preload: f64,
    max_decode: f64,
    budget_breaks: u64,
    sum_build: f64,
    sum_render: f64,
    sum_preload: f64,
    underruns: u64,
    slow_seeks: u64,
    start_frame: u64,
    end_frame: u64,
    movie_frames: u32,
}

impl StepStats {
    fn new(name: &'static str, warm: bool, transition: bool, start_frame: u64) -> Self {
        Self {
            name,
            warm,
            transition,
            times: Vec::new(),
            wall: Vec::new(),
            commands: 0,
            max_commands: 0,
            max_ops: 0,
            max_layers: 0,
            max_active: 0,
            max_visible: 0,
            max_tick: 0.0,
            max_vm: 0.0,
            sum_vm: 0.0,
            max_build: 0.0,
            max_render: 0.0,
            max_preload: 0.0,
            max_decode: 0.0,
            budget_breaks: 0,
            sum_build: 0.0,
            sum_render: 0.0,
            sum_preload: 0.0,
            underruns: 0,
            slow_seeks: 0,
            start_frame,
            end_frame: start_frame,
            movie_frames: 0,
        }
    }

    fn push(&mut self, report: &FrameReport, wall_ms: f64, build_ms: f64, preload_ms: f64) {
        self.times.push(report.ms);
        self.wall.push(wall_ms);
        self.commands = self.commands.saturating_add(u64::from(report.commands));
        self.max_commands = self.max_commands.max(report.commands);
        self.max_ops = self.max_ops.max(report.ops);
        self.max_layers = self.max_layers.max(report.layers);
        self.max_active = self.max_active.max(report.active_layers);
        self.max_visible = self.max_visible.max(report.visible);
        self.max_tick = self.max_tick.max(report.tick_ms);
        let vm_ms = (report.tick_ms - build_ms - preload_ms).max(0.0);
        self.max_vm = self.max_vm.max(vm_ms);
        self.sum_vm += vm_ms;
        self.max_build = self.max_build.max(build_ms);
        self.max_render = self.max_render.max(report.render_ms);
        self.max_preload = self.max_preload.max(preload_ms);
        self.max_decode = self.max_decode.max(report.sound_decode_ms);
        self.sum_build += build_ms;
        self.sum_render += report.render_ms;
        self.sum_preload += preload_ms;
        self.underruns = self
            .underruns
            .saturating_add(u64::from(report.sound_underruns));
        self.slow_seeks = self
            .slow_seeks
            .saturating_add(u64::from(report.sound_slow_seeks));
        self.budget_breaks = self
            .budget_breaks
            .saturating_add(u64::from(report.budget_breaks));
        self.end_frame = report.frame;
    }

    fn pct(sorted: &[f64], q: f64) -> f64 {
        if sorted.is_empty() {
            0.0
        } else {
            sorted[((sorted.len() - 1) as f64 * q) as usize]
        }
    }

    fn finish(
        &self,
        glyph0: GlyphSnap,
        glyph1: GlyphSnap,
        varact0: VaractSnap,
        varact1: VaractSnap,
    ) -> StepResult {
        let mut sorted = self.times.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = sorted.len().max(1) as f64;
        let mean = self.times.iter().sum::<f64>() / n;
        let mut wall = self.wall.clone();
        wall.sort_by(|a, b| a.partial_cmp(b).unwrap());
        // 步内漂移:前 1/3 与后 1/3 的 p50 比值(够长才有意义)。
        let drift = if self.times.len() >= 180 {
            let third = self.times.len() / 3;
            let mut head = self.times[..third].to_vec();
            let mut tail = self.times[self.times.len() - third..].to_vec();
            head.sort_by(|a, b| a.partial_cmp(b).unwrap());
            tail.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let h = Self::pct(&head, 0.5);
            let t = Self::pct(&tail, 0.5);
            if h > 0.01 {
                t / h
            } else {
                1.0
            }
        } else {
            1.0
        };
        StepResult {
            name: self.name,
            warm: self.warm,
            transition: self.transition,
            frames: self.times.len() as u32,
            p50_ms: Self::pct(&sorted, 0.5),
            p90_ms: Self::pct(&sorted, 0.9),
            p99_ms: Self::pct(&sorted, 0.99),
            max_ms: sorted.last().copied().unwrap_or(0.0),
            mean_ms: mean,
            wall_p99_ms: Self::pct(&wall, 0.99),
            wall_max_ms: wall.last().copied().unwrap_or(0.0),
            commands: self.commands,
            max_commands: self.max_commands,
            max_ops: self.max_ops,
            max_layers: self.max_layers,
            max_active: self.max_active,
            max_visible: self.max_visible,
            max_tick_ms: self.max_tick,
            max_vm_ms: self.max_vm,
            mean_vm_ms: self.sum_vm / n,
            max_build_ms: self.max_build,
            mean_build_ms: self.sum_build / n,
            max_render_ms: self.max_render,
            mean_render_ms: self.sum_render / n,
            max_preload_ms: self.max_preload,
            mean_preload_ms: self.sum_preload / n,
            max_sound_decode_ms: self.max_decode,
            underruns: self.underruns,
            slow_seeks: self.slow_seeks,
            budget_breaks: self.budget_breaks,
            glyph_misses: glyph1.misses.saturating_sub(glyph0.misses),
            glyph_insertions: glyph1.insertions.saturating_sub(glyph0.insertions),
            glyph_evictions: glyph1.evictions.saturating_sub(glyph0.evictions),
            glyph_entries: glyph1.entries,
            varact_ops: varact1.ops.saturating_sub(varact0.ops),
            varact_bytes: varact1.bytes.saturating_sub(varact0.bytes),
            drift,
            start_frame: self.start_frame,
            end_frame: self.end_frame,
            movie_frames: self.movie_frames,
        }
    }
}

struct StepResult {
    name: &'static str,
    warm: bool,
    transition: bool,
    frames: u32,
    p50_ms: f64,
    p90_ms: f64,
    p99_ms: f64,
    max_ms: f64,
    mean_ms: f64,
    wall_p99_ms: f64,
    wall_max_ms: f64,
    commands: u64,
    max_commands: u32,
    max_ops: u32,
    max_layers: u32,
    max_active: u32,
    max_visible: u32,
    max_tick_ms: f64,
    max_vm_ms: f64,
    mean_vm_ms: f64,
    max_build_ms: f64,
    mean_build_ms: f64,
    max_render_ms: f64,
    mean_render_ms: f64,
    max_preload_ms: f64,
    mean_preload_ms: f64,
    max_sound_decode_ms: f64,
    underruns: u64,
    slow_seeks: u64,
    budget_breaks: u64,
    glyph_misses: u64,
    glyph_insertions: u64,
    glyph_evictions: u64,
    glyph_entries: usize,
    varact_ops: u64,
    varact_bytes: u64,
    drift: f64,
    start_frame: u64,
    end_frame: u64,
    movie_frames: u32,
}

struct Audit {
    name: &'static str,
    anchor: Option<&'static str>,
    frame: u64,
    layers: u32,
    ops: u32,
    active: u32,
    visible: u32,
    tasks: usize,
    resident_bytes: usize,
    evicted: u64,
    textures: usize,
    image_log: usize,
    copy_log: usize,
    position: Option<String>,
}

struct SlowFrame {
    report: FrameReport,
    step: &'static str,
    warm: bool,
    wall_ms: f64,
    build_ms: f64,
    preload_ms: f64,
    position: Option<String>,
    op_summary: Option<FrameOpSummary>,
}

struct VmProfile {
    step: &'static str,
    total_ns: u64,
    rows: Vec<(String, u64, u64)>,
    /// 采样到的热点调用点 `(命令, script_id, pc, hits)`。
    sites: Vec<(String, u32, u32, u64)>,
}

#[derive(Default)]
struct DiagAgg {
    severity: String,
    count: u64,
    sample: String,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Info,
    Warn,
    Critical,
}

impl Level {
    fn as_str(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Critical => "critical",
        }
    }
}

struct Finding {
    level: Level,
    scenario: &'static str,
    step: &'static str,
    kind: &'static str,
    detail: String,
}

struct ScenarioResult {
    name: &'static str,
    steps: Vec<StepResult>,
    audits: Vec<Audit>,
    /// 非预热步骤里最慢的帧(真机体验口径)。
    slow_frames: Vec<SlowFrame>,
    /// 预热/启动阶段最慢的帧(启动耗时口径)。
    warm_frames: Vec<SlowFrame>,
    profiles: Vec<VmProfile>,
    diags: BTreeMap<String, DiagAgg>,
    findings: Vec<Finding>,
    labels_missing: Vec<String>,
    /// 场景内全部帧 `(是否预热, ms)`(用于场景级分位数;有界:几千帧)。
    times: Vec<(bool, f64)>,
    wall_s: f64,
}

impl ScenarioResult {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            steps: Vec::new(),
            audits: Vec::new(),
            slow_frames: Vec::new(),
            warm_frames: Vec::new(),
            profiles: Vec::new(),
            diags: BTreeMap::new(),
            findings: Vec::new(),
            labels_missing: Vec::new(),
            times: Vec::new(),
            wall_s: 0.0,
        }
    }

    fn find(&mut self, level: Level, step: &'static str, kind: &'static str, detail: String) {
        self.findings.push(Finding {
            level,
            scenario: self.name,
            step,
            kind,
            detail,
        });
    }

    fn observe_slow(
        &mut self,
        report: &FrameReport,
        step: &'static str,
        warm: bool,
        wall_ms: f64,
        build_ms: f64,
        preload_ms: f64,
        engine: &Engine,
    ) {
        const TOP: usize = 6;
        let list = if warm {
            &mut self.warm_frames
        } else {
            &mut self.slow_frames
        };
        if list.len() >= TOP && report.ms <= list.last().map_or(0.0, |f| f.report.ms) {
            return;
        }
        let position = engine
            .current_position()
            .map(|(script, pc, task)| format!("{script}@{pc} [{task}]"));
        let op_summary = engine.frame_op_summary(6);
        list.push(SlowFrame {
            report: report.clone(),
            step,
            warm,
            wall_ms,
            build_ms,
            preload_ms,
            position,
            op_summary,
        });
        list.sort_by(|a, b| b.report.ms.partial_cmp(&a.report.ms).unwrap());
        list.truncate(TOP);
    }
}

// ------------------------------------------------------------ 执行

fn display_label(label: &[u8]) -> String {
    String::from_utf8_lossy(label).into_owned()
}

fn host_call(engine: &mut Engine, label: &[u8], result: &mut ScenarioResult) {
    // 与宿主 `sdl.rs::activate` 同口径:标题态用 `es.IDSubTask`,其余用
    // `es.IDBtnTask`;入口标签由场景显式给出。
    let title = engine.script_running("scenario_start.txt");
    let task = if title {
        "es.IDSubTask"
    } else {
        "es.IDBtnTask"
    };
    match engine.call_task_at_label(task, label) {
        Ok(true) => {}
        Ok(false) => result
            .labels_missing
            .push(format!("{} (task `{task}` does not exist)", display_label(label))),
        Err(error) => result
            .labels_missing
            .push(format!("{}: {error}", display_label(label))),
    }
}

fn tick_sample(engine: &mut Engine, stats: &mut StepStats, result: &mut ScenarioResult) {
    let wall = Instant::now();
    let out = engine.tick().expect("failed to run a game frame");
    let wall_ms = wall.elapsed().as_secs_f64() * 1000.0;
    let build_ms = engine.frame_build_ms();
    let preload_ms = engine.preload_ms();
    stats.push(&out.report, wall_ms, build_ms, preload_ms);
    if engine.movie_active() {
        stats.movie_frames += 1;
    }
    result.times.push((stats.warm, out.report.ms));
    result.observe_slow(
        &out.report,
        stats.name,
        stats.warm,
        wall_ms,
        build_ms,
        preload_ms,
        engine,
    );
}

fn run_action(engine: &mut Engine, def: &StepDef, result: &mut ScenarioResult, opts: &Options) {
    let action = &def.action;
    match action {
        Action::Jump { script, pc, .. } => {
            // 目标任务:当前执行位 → 主任务 → 其余存活任务(按快照顺序)。
            let mut candidates: Vec<String> = Vec::new();
            if let Some((_, _, task)) = engine.current_position() {
                candidates.push(task);
            }
            candidates.push("SYSTEM".to_string());
            for (name, _, _) in engine.task_positions() {
                if !candidates.contains(&name) {
                    candidates.push(name);
                }
            }
            let mut jumped: Option<String> = None;
            for task in &candidates {
                match engine.debug_jump_task(task, *script, *pc) {
                    Ok(true) => {
                        jumped = Some(task.clone());
                        break;
                    }
                    Ok(false) => {}
                    Err(error) => {
                        println!("  jump s{script} pc{pc} -> `{task}` failed: {error}")
                    }
                }
            }
            match jumped {
                Some(task) => {
                    let after = engine
                        .current_position()
                        .map_or_else(String::new, |(s, p, _)| format!("{s}@{p}"));
                    println!("  jump: `{task}` -> s{script} pc{pc} ({after})");
                }
                None => {
                    let names: Vec<&str> = candidates.iter().map(String::as_str).collect();
                    println!("  jump s{script} pc{pc}: no task to jump to ({names:?})");
                    result
                        .labels_missing
                        .push(format!("debug jump s{script} pc{pc}: no task to jump to"));
                }
            }
        }
        Action::Shot { name, file } => {
            if opts.shots {
                let path = opts.out.join(file);
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                match engine.write_png(&path) {
                    Ok(_) => println!("  shot {name}: {}", path.display()),
                    Err(error) => println!("  shot {name} failed: {error}"),
                }
            }
        }
        Action::Audit { name, anchor } => {
            let audit = take_audit(engine, name, *anchor, &mut result.diags);
            println!(
                "  audit {name}: frame={} layers={} ops={} active={} tasks={} resident={:.1}MB evicted={} img={} copy={}",
                audit.frame,
                audit.layers,
                audit.ops,
                audit.active,
                audit.tasks,
                audit.resident_bytes as f64 / (1024.0 * 1024.0),
                audit.evicted,
                audit.image_log,
                audit.copy_log
            );
            result.audits.push(audit);
        }
        _ => {
            let start_frame = engine.last_report().frame;
            let glyph0 = glyph_snap(engine);
            let varact0 = varact_snap(engine);
            let mut stats =
                StepStats::new(step_name(action), def.warm, def.transition, start_frame);
            let profiling = opts.vm_profile
                && (matches!(action, Action::Call { .. })
                    || std::env::var_os("EUPHORIA_PROFILE_ALL").is_some());
            // 页面入口的批量脚本集中在头几帧;只对前几帧采样,避免把整段
            // 等待的稳态命令混进画像(也避免计时器拖慢整段)。
            let profile_frames = 3u32;
            if profiling {
                engine.set_command_profile(true);
                engine.set_command_profile_sample(1);
            }
            match action {
                Action::Wait { frames, .. } => {
                    for _ in 0..*frames {
                        tick_sample(engine, &mut stats, result);
                    }
                }
                Action::Click {
                    frames,
                    every,
                    x,
                    y,
                    ..
                } => {
                    let every = (*every).max(2);
                    for i in 0..*frames {
                        if i % every == 0 {
                            engine.set_cursor(*x, *y);
                            engine.set_input("MOUSE_L", true);
                        } else if i % every == 1 {
                            engine.set_input("MOUSE_L", false);
                        }
                        tick_sample(engine, &mut stats, result);
                        if profiling && i + 1 == profile_frames {
                            engine.set_command_profile(false);
                        }
                    }
                }
                Action::ClickPoints {
                    points,
                    frames_each,
                    ..
                } => {
                    let frames_each = (*frames_each).max(2);
                    for point in points.iter() {
                        engine.set_cursor(point.0, point.1);
                        engine.set_input("MOUSE_L", true);
                        tick_sample(engine, &mut stats, result);
                        engine.set_input("MOUSE_L", false);
                        for _ in 1..frames_each {
                            tick_sample(engine, &mut stats, result);
                        }
                    }
                }
                Action::Hover {
                    points,
                    frames_each,
                    ..
                } => {
                    for point in points.iter() {
                        engine.set_cursor(point.0, point.1);
                        for _ in 0..*frames_each {
                            tick_sample(engine, &mut stats, result);
                        }
                    }
                }
                Action::Wheel {
                    frames,
                    every,
                    down,
                    ..
                } => {
                    let every = (*every).max(1);
                    let button = if *down { "MOUSE_D" } else { "MOUSE_U" };
                    for i in 0..*frames {
                        if i % every == 0 {
                            engine.pulse_input(button);
                        }
                        tick_sample(engine, &mut stats, result);
                    }
                }
                Action::Hold { button, frames, .. } => {
                    engine.set_input(button, true);
                    for _ in 0..*frames {
                        tick_sample(engine, &mut stats, result);
                    }
                    engine.set_input(button, false);
                }
                Action::HoldClick {
                    button,
                    frames,
                    every,
                    points,
                    ..
                } => {
                    let every = (*every).max(2);
                    let mut point = 0usize;
                    engine.set_input(button, true);
                    if points.is_empty() {
                        engine.set_input(button, true);
                    }
                    for i in 0..*frames {
                        if i % every == 0 && !points.is_empty() {
                            let (x, y) = points[point % points.len()];
                            point += 1;
                            engine.set_cursor(x, y);
                            engine.set_input("MOUSE_L", true);
                        } else if i % every == 1 {
                            engine.set_input("MOUSE_L", false);
                        }
                        tick_sample(engine, &mut stats, result);
                    }
                    engine.set_input("MOUSE_L", false);
                    engine.set_input(button, false);
                }
                Action::Call { label, frames, .. } => {
                    host_call(engine, label, result);
                    for i in 0..*frames {
                        tick_sample(engine, &mut stats, result);
                        if profiling && i + 1 == profile_frames {
                            engine.set_command_profile(false);
                        }
                    }
                }
                Action::Shot { .. } | Action::Audit { .. } | Action::Jump { .. } => unreachable!(),
            }
            if profiling {
                engine.set_command_profile(false);
                let (rows, total_ns) = engine.take_command_profile(10);
                let sites = engine.take_profile_sites(12);
                result.profiles.push(VmProfile {
                    step: stats.name,
                    total_ns,
                    rows,
                    sites,
                });
            }
            let finished = stats.finish(
                glyph0,
                glyph_snap(engine),
                varact0,
                varact_snap(engine),
            );
            evaluate_step(result, &finished, opts.strict_transitions);
            println!(
                "  {:<18} n={:<5} p50={:>6.2} p90={:>7.2} p99={:>7.2} max={:>8.2} \
                 cmd={:<7} maxcmd={:<7} ops={:<5} layers={:<5} vm={:<6.2} build={:<6.2} render={:<6.2} bb={} \
                 glyph=-{}/+{}(ev{},n{}) va={}",
                finished.name,
                finished.frames,
                finished.p50_ms,
                finished.p90_ms,
                finished.p99_ms,
                finished.max_ms,
                finished.commands,
                finished.max_commands,
                finished.max_ops,
                finished.max_layers,
                finished.mean_vm_ms,
                finished.mean_build_ms,
                finished.mean_render_ms,
                finished.budget_breaks,
                finished.glyph_misses,
                finished.glyph_insertions,
                finished.glyph_evictions,
                finished.glyph_entries,
                finished.varact_ops
            );
            result.steps.push(finished);
        }
    }
}

fn step_name(action: &Action) -> &'static str {
    match action {
        Action::Wait { name, .. }
        | Action::Click { name, .. }
        | Action::ClickPoints { name, .. }
        | Action::Hover { name, .. }
        | Action::Wheel { name, .. }
        | Action::Hold { name, .. }
        | Action::HoldClick { name, .. }
        | Action::Call { name, .. }
        | Action::Jump { name, .. }
        | Action::Shot { name, .. }
        | Action::Audit { name, .. } => name,
    }
}

fn take_audit(
    engine: &mut Engine,
    name: &'static str,
    anchor: Option<&'static str>,
    diags: &mut BTreeMap<String, DiagAgg>,
) -> Audit {
    let report = engine.last_report().clone();
    let (resident_bytes, evicted) = engine.texture_cache_bytes();
    let summary = engine.frame_op_summary(0);
    let (image_log, copy_log) = summary
        .as_ref()
        .map_or((0, 0), |s| (s.image_log_len, s.copy_log_len));
    for (diag, count) in engine.take_frame_diag_totals() {
        let key = format!("{}:{}", diag.command, diag.code);
        let entry = diags.entry(key).or_insert_with(|| DiagAgg {
            severity: diag.severity.to_string(),
            count: 0,
            sample: diag.detail.clone(),
        });
        entry.count = entry.count.saturating_add(count);
        if entry.sample.is_empty() {
            entry.sample = diag.detail.clone();
        }
    }
    for diag in engine.take_diags() {
        let key = format!("vm:{}", diag.code);
        let entry = diags.entry(key).or_insert_with(|| DiagAgg {
            severity: diag.severity.as_str().to_string(),
            count: 0,
            sample: diag.detail.clone(),
        });
        entry.count = entry.count.saturating_add(1);
    }
    Audit {
        name,
        anchor,
        frame: report.frame,
        layers: report.layers,
        ops: report.ops,
        active: report.active_layers,
        visible: report.visible,
        tasks: engine.live_tasks(),
        resident_bytes,
        evicted,
        textures: engine.textures_cached(),
        image_log,
        copy_log,
        position: engine
            .current_position()
            .map(|(script, pc, task)| format!("{script}@{pc} [{task}]")),
    }
}

// ------------------------------------------------------------ findings

fn evaluate_step(result: &mut ScenarioResult, step: &StepResult, strict_transitions: bool) {
    // 稳态步骤 = Warn;页面切换 = 默认 Info(它天然是单帧批量脚本,
    // 仍在报告与 JSON 里可见,`--strict` 可把它提升为 Warn)。
    let level = if step.warm {
        Level::Info
    } else if step.transition {
        if strict_transitions {
            Level::Warn
        } else {
            Level::Info
        }
    } else {
        Level::Warn
    };
    if step.frames == 0 {
        return;
    }
    if step.max_tick_ms > 25.0 {
        result.find(
            level,
            step.name,
            "tick-heavy",
            format!(
                "frame tick {:.1}ms (commands={}, vm≈{:.1}ms, build={:.1}ms, preload={:.1}ms)",
                step.max_tick_ms,
                step.max_commands,
                step.max_vm_ms,
                step.max_build_ms,
                step.max_preload_ms
            ),
        );
    }
    if step.max_ms > 60.0 && step.max_ms > step.p50_ms * 6.0 {
        let mut detail = format!(
            "frame {:.1}ms (p50 {:.1}ms), commands={}, ops={}, layers={}",
            step.max_ms, step.p50_ms, step.max_commands, step.max_ops, step.max_layers
        );
        if step.max_build_ms > 1.0 {
            let _ = write!(detail, ", build={:.1}ms", step.max_build_ms);
        }
        if step.max_preload_ms > 1.0 {
            let _ = write!(detail, ", preload={:.1}ms", step.max_preload_ms);
        }
        result.find(level, step.name, "spike", detail);
    }
    let avg_commands = if step.frames > 0 {
        step.commands as f64 / f64::from(step.frames)
    } else {
        0.0
    };
    if avg_commands > 15_000.0 {
        result.find(
            level,
            step.name,
            "command-heavy",
            format!(
                "average {:.0} VM commands per frame ({:.0} total / {} frames)",
                avg_commands, step.commands, step.frames
            ),
        );
    }
    if step.max_commands > 50_000 && f64::from(step.max_commands) > avg_commands.max(1.0) * 5.0 {
        result.find(
            level,
            step.name,
            "command-burst",
            format!(
                "{:.0} VM commands in one frame (mean {:.0}/frame, ×{:.1}); watch batched script paths",
                step.max_commands,
                avg_commands,
                f64::from(step.max_commands) / avg_commands.max(1.0)
            ),
        );
    }
    // 单帧绝对命令量门槛:与均值无关。真机每条命令成本 ≈ 桌面的 4-6 倍,
    // 3 万条/帧在 Switch 上就是一帧超支(立绘切换、日志翻页这类批量的
    // 直接信号;s139 段实测单帧 5.6 万)。
    if !step.warm && step.max_commands >= 30_000 {
        result.find(
            Level::Warn,
            step.name,
            "burst-frame",
            format!(
                "{} commands in one frame ≥ 30000 (over a console frame budget; mean {:.0}/frame)",
                step.max_commands, avg_commands
            ),
        );
    }
    // 字形缓存:未命中 = 本步新栅格化的字形(长对话首见字,正常);
    // 淘汰 = LRU 翻转,同样的字反复重栅格,才是卡顿源。
    if step.glyph_evictions >= 256 {
        result.find(
            Level::Warn,
            step.name,
            "glyph-churn",
            format!(
                "glyph cache evicted {} times (misses {} / inserts {}); the working set flips within the cache",
                step.glyph_evictions, step.glyph_misses, step.glyph_insertions
            ),
        );
    }
    let avg_glyph_misses = f64::from(step.glyph_misses as u32) / f64::from(step.frames.max(1));
    if avg_glyph_misses >= 150.0 {
        result.find(
            Level::Info,
            step.name,
            "glyph-raster-heavy",
            format!(
                "average {:.0} newly rasterized glyphs per frame (misses {} / {} frames)",
                avg_glyph_misses, step.glyph_misses, step.frames
            ),
        );
    }
    let avg_varact = step.varact_ops as f64 / f64::from(step.frames.max(1));
    if avg_varact >= 2_000.0 {
        result.find(
            Level::Info,
            step.name,
            "varact-heavy",
            format!(
                "average {:.0} VARACT string sub-ops per frame ({:.1}KB payload/frame)",
                avg_varact,
                step.varact_bytes as f64 / f64::from(step.frames.max(1)) / 1024.0
            ),
        );
    }
    if step.max_layers > 3_000 {
        result.find(
            level,
            step.name,
            "layer-flood",
            format!("{} layers in one frame", step.max_layers),
        );
    }
    if step.max_ops > 1_000 {
        result.find(
            level,
            step.name,
            "op-flood",
            format!("{} draw ops in one frame", step.max_ops),
        );
    }
    if step.max_build_ms > 8.0 {
        result.find(
            level,
            step.name,
            "build-heavy",
            format!("frame() build {:.1}ms", step.max_build_ms),
        );
    }
    if step.max_render_ms > 25.0 {
        // soft 后端是 CPU 光栅化,真机是 wgpu/GPU;这项只作参考,不参与门禁。
        result.find(
            Level::Info,
            step.name,
            "render-heavy",
            format!("soft render {:.1}ms (the console uses the GPU; not comparable)", step.max_render_ms),
        );
    }
    if step.max_preload_ms > 15.0 {
        result.find(
            level,
            step.name,
            "preload-heavy",
            format!("asset preload {:.1}ms", step.max_preload_ms),
        );
    }
    if step.underruns > 0 {
        result.find(
            level,
            step.name,
            "sound-underrun",
            format!("audio underruns: {}", step.underruns),
        );
    }
    if step.slow_seeks > 0 {
        result.find(
            level,
            step.name,
            "sound-seek",
            format!("slow seeks: {}", step.slow_seeks),
        );
    }
    if step.max_sound_decode_ms > 8.0 {
        result.find(
            level,
            step.name,
            "sound-decode",
            format!("in-tick decode {:.1}ms", step.max_sound_decode_ms),
        );
    }
    if step.drift > 1.6 {
        result.find(
            if step.warm { Level::Info } else { Level::Warn },
            step.name,
            "drift",
            format!(
                "second-half p50 is {:.2}× the first half ({}→{} frames)",
                step.drift, step.start_frame, step.end_frame
            ),
        );
    }
}

fn evaluate_audits(result: &mut ScenarioResult) {
    // 状态快照的绝对量级:稳态下几千层/几千 op 不是"重"而是病态
    // (2026-12 的设置页退出问题就是 10420 层 / 9932 op)。这项与
    // 是否页面切换无关,必须始终可见。
    let floods: Vec<(&'static str, u32, u32, u32, u32, usize, usize)> = result
        .audits
        .iter()
        .map(|audit| {
            (
                audit.name,
                audit.layers,
                audit.ops,
                audit.active,
                audit.visible,
                audit.image_log,
                audit.copy_log,
            )
        })
        .collect();
    for (name, layers, ops, active, _visible, image_log, copy_log) in floods {
        if layers > 3_000 {
            result.find(
                Level::Critical,
                name,
                "state-layer-flood",
                format!("steady state {layers} layers (active {active})"),
            );
        } else if layers > 1_500 {
            result.find(
                Level::Warn,
                name,
                "state-layer-heavy",
                format!("steady state {layers} layers (active {active})"),
            );
        }
        if ops > 3_000 {
            result.find(
                Level::Critical,
                name,
                "state-op-flood",
                format!("steady state {ops} draw ops"),
            );
        } else if ops > 1_000 {
            result.find(
                Level::Warn,
                name,
                "state-op-heavy",
                format!("steady state {ops} draw ops"),
            );
        }
        if image_log > 4_096 {
            result.find(
                Level::Warn,
                name,
                "state-image-log",
                format!("image_log resident entries: {image_log}"),
            );
        }
        if copy_log > 2_048 {
            result.find(
                Level::Warn,
                name,
                "state-copy-log",
                format!("copy_log resident entries: {copy_log}"),
            );
        }
    }
    // 只有同一 anchor 的审计点才有可比性(cycle0/1/2、idle start/end)。
    // 读档/换场景前后的状态变化是正常状态迁移,不能判成泄漏。
    let mut groups: BTreeMap<&'static str, Vec<usize>> = BTreeMap::new();
    for (index, audit) in result.audits.iter().enumerate() {
        if let Some(anchor) = audit.anchor {
            groups.entry(anchor).or_default().push(index);
        }
    }
    for indices in groups.values() {
        if indices.len() < 2 {
            continue;
        }
        let first_index = *indices.first().unwrap();
        let last_index = *indices.last().unwrap();
        compare_audits(result, first_index, last_index);
    }
    // Fatal 诊断与阶段无关,始终上报。
    let fatal: Vec<(String, u64, String)> = result
        .diags
        .iter()
        .filter(|(_, diag)| diag.severity == "Fatal")
        .map(|(key, diag)| {
            (
                key.clone(),
                diag.count,
                diag.sample.chars().take(160).collect::<String>(),
            )
        })
        .collect();
    for (key, count, sample) in fatal {
        result.find(
            Level::Critical,
            "diag",
            "fatal-diag",
            format!("{key} ×{count}: {sample}"),
        );
    }
}

fn compare_audits(result: &mut ScenarioResult, first_index: usize, last_index: usize) {
    struct Snap {
        name: &'static str,
        layers: u32,
        ops: u32,
        tasks: usize,
        copy_log: usize,
        image_log: usize,
        resident_bytes: usize,
        evicted: u64,
    }
    let snap = |audit: &Audit| Snap {
        name: audit.name,
        layers: audit.layers,
        ops: audit.ops,
        tasks: audit.tasks,
        copy_log: audit.copy_log,
        image_log: audit.image_log,
        resident_bytes: audit.resident_bytes,
        evicted: audit.evicted,
    };
    let first = snap(&result.audits[first_index]);
    let last = snap(&result.audits[last_index]);
    let growth = |a: u64, b: u64| -> f64 {
        if a == 0 {
            if b == 0 {
                1.0
            } else {
                f64::INFINITY
            }
        } else {
            b as f64 / a as f64
        }
    };
    let layers = growth(u64::from(first.layers), u64::from(last.layers));
    let ops = growth(u64::from(first.ops), u64::from(last.ops));
    let tasks = growth(first.tasks as u64, last.tasks as u64);
    if layers > 1.25 && last.layers.saturating_sub(first.layers) > 32 {
        let level = if layers > 2.0 {
            Level::Critical
        } else {
            Level::Warn
        };
        result.find(
            level,
            last.name,
            "state-growth-layers",
            format!(
                "layers {} → {} (×{layers:.2}, audit points {} → {})",
                first.layers, last.layers, first.name, last.name
            ),
        );
    }
    if ops > 1.5 && last.ops.saturating_sub(first.ops) > 64 {
        result.find(
            Level::Warn,
            last.name,
            "state-growth-ops",
            format!("ops {} → {} (×{ops:.2})", first.ops, last.ops),
        );
    }
    if tasks > 1.25 && last.tasks > first.tasks + 1 {
        result.find(
            Level::Warn,
            last.name,
            "state-growth-tasks",
            format!("tasks {} → {}", first.tasks, last.tasks),
        );
    }
    let copy_growth = growth(first.copy_log as u64, last.copy_log as u64);
    if copy_growth > 1.5 && last.copy_log.saturating_sub(first.copy_log) > 64 {
        result.find(
            Level::Warn,
            last.name,
            "log-growth-copy",
            format!("copy_log {} → {}", first.copy_log, last.copy_log),
        );
    }
    let image_growth = growth(first.image_log as u64, last.image_log as u64);
    if image_growth > 1.5 && last.image_log.saturating_sub(first.image_log) > 256 {
        result.find(
            Level::Warn,
            last.name,
            "log-growth-image",
            format!("image_log {} → {}", first.image_log, last.image_log),
        );
    }
    if last.resident_bytes > first.resident_bytes + 48 * 1024 * 1024 {
        result.find(
            Level::Warn,
            last.name,
            "resident-growth",
            format!(
                "resident textures {:.1}MB → {:.1}MB",
                first.resident_bytes as f64 / (1024.0 * 1024.0),
                last.resident_bytes as f64 / (1024.0 * 1024.0)
            ),
        );
    }
    if last.evicted > first.evicted + 64 {
        result.find(
            Level::Warn,
            last.name,
            "cache-churn",
            format!("texture recycling {} → {}", first.evicted, last.evicted),
        );
    }
}

fn run_scenario(root: &Path, def: &Scenario, opts: &Options) -> ScenarioResult {
    println!("\n== {} ==", def.name);
    let started = Instant::now();
    let save_dir = opts.out.join("save").join(def.name);
    let _ = std::fs::remove_dir_all(&save_dir);
    let mut engine = create_engine_with_gpu(root, &save_dir, None, opts.true_names)
        .expect("failed to create the engine");
    engine.set_pump_cap(opts.pump_cap);
    engine.set_frame_budget_ms(opts.frame_budget_ms);
    let mut result = ScenarioResult::new(def.name);
    for def in &def.steps {
        run_action(&mut engine, def, &mut result, opts);
    }
    result.wall_s = started.elapsed().as_secs_f64();
    for profile in &result.profiles {
        let top: Vec<String> = profile
            .rows
            .iter()
            .take(4)
            .map(|(name, hits, ns)| format!("{name} {:.0}ms/{}", *ns as f64 / 1e6, hits))
            .collect();
        println!(
            "  profile {:<14} vm={:.0}ms  {}",
            profile.step,
            profile.total_ns as f64 / 1e6,
            top.join(", ")
        );
        for (command, script, pc, hits) in profile.sites.iter().take(4) {
            println!("    site s{script}@{pc} {command} ×{hits}");
        }
    }
    evaluate_audits(&mut result);
    let missing = result.labels_missing.clone();
    for label in missing {
        result.find(
            Level::Info,
            "label",
            "label-missing",
            format!("entry label missed: {label}"),
        );
    }
    result
}

// ------------------------------------------------------------ 报告

fn percentile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        0.0
    } else {
        sorted[((sorted.len() - 1) as f64 * q) as usize]
    }
}

struct Overall {
    frames: usize,
    p50: f64,
    p95: f64,
    p99: f64,
    max: f64,
}

fn overall(result: &ScenarioResult) -> Overall {
    // 场景级分位数只看非预热帧(启动/序章装载的尖峰单独在 `warm-*` 步骤里)。
    let mut sorted: Vec<f64> = result
        .times
        .iter()
        .filter(|(warm, _)| !*warm)
        .map(|(_, ms)| *ms)
        .collect();
    if sorted.is_empty() {
        sorted = result.times.iter().map(|(_, ms)| *ms).collect();
    }
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Overall {
        frames: sorted.len(),
        p50: percentile(&sorted, 0.5),
        p95: percentile(&sorted, 0.95),
        p99: percentile(&sorted, 0.99),
        max: sorted.last().copied().unwrap_or(0.0),
    }
}

fn json_num(value: f64) -> Json {
    Json::Number(if value.is_finite() { value } else { 0.0 })
}

fn json_str(value: impl Into<String>) -> Json {
    Json::String(value.into())
}

fn json_obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Object(
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

fn step_json(step: &StepResult) -> Json {
    json_obj(vec![
        ("name", json_str(step.name)),
        ("warm", Json::Bool(step.warm)),
        ("transition", Json::Bool(step.transition)),
        ("frames", json_num(f64::from(step.frames))),
        ("p50_ms", json_num(step.p50_ms)),
        ("p90_ms", json_num(step.p90_ms)),
        ("p99_ms", json_num(step.p99_ms)),
        ("max_ms", json_num(step.max_ms)),
        ("mean_ms", json_num(step.mean_ms)),
        ("wall_p99_ms", json_num(step.wall_p99_ms)),
        ("wall_max_ms", json_num(step.wall_max_ms)),
        ("commands", json_num(step.commands as f64)),
        ("max_commands", json_num(f64::from(step.max_commands))),
        ("max_ops", json_num(f64::from(step.max_ops))),
        ("max_layers", json_num(f64::from(step.max_layers))),
        ("max_active", json_num(f64::from(step.max_active))),
        ("max_visible", json_num(f64::from(step.max_visible))),
        ("max_tick_ms", json_num(step.max_tick_ms)),
        ("max_vm_ms", json_num(step.max_vm_ms)),
        ("mean_vm_ms", json_num(step.mean_vm_ms)),
        ("max_build_ms", json_num(step.max_build_ms)),
        ("mean_build_ms", json_num(step.mean_build_ms)),
        ("max_render_ms", json_num(step.max_render_ms)),
        ("mean_render_ms", json_num(step.mean_render_ms)),
        ("max_preload_ms", json_num(step.max_preload_ms)),
        ("mean_preload_ms", json_num(step.mean_preload_ms)),
        ("max_sound_decode_ms", json_num(step.max_sound_decode_ms)),
        ("underruns", json_num(step.underruns as f64)),
        ("slow_seeks", json_num(step.slow_seeks as f64)),
        ("budget_breaks", json_num(step.budget_breaks as f64)),
        ("glyph_misses", json_num(step.glyph_misses as f64)),
        ("glyph_insertions", json_num(step.glyph_insertions as f64)),
        ("glyph_evictions", json_num(step.glyph_evictions as f64)),
        ("glyph_entries", json_num(step.glyph_entries as f64)),
        ("varact_ops", json_num(step.varact_ops as f64)),
        ("varact_bytes", json_num(step.varact_bytes as f64)),
        ("drift", json_num(step.drift)),
        ("movie_frames", json_num(f64::from(step.movie_frames))),
        ("start_frame", json_num(step.start_frame as f64)),
        ("end_frame", json_num(step.end_frame as f64)),
    ])
}

fn audit_json(audit: &Audit) -> Json {
    json_obj(vec![
        ("name", json_str(audit.name)),
        ("anchor", audit.anchor.map(json_str).unwrap_or(Json::Null)),
        ("frame", json_num(audit.frame as f64)),
        ("layers", json_num(f64::from(audit.layers))),
        ("ops", json_num(f64::from(audit.ops))),
        ("active", json_num(f64::from(audit.active))),
        ("visible", json_num(f64::from(audit.visible))),
        ("tasks", json_num(audit.tasks as f64)),
        ("resident_bytes", json_num(audit.resident_bytes as f64)),
        ("evicted", json_num(audit.evicted as f64)),
        ("textures", json_num(audit.textures as f64)),
        ("image_log", json_num(audit.image_log as f64)),
        ("copy_log", json_num(audit.copy_log as f64)),
        (
            "position",
            audit.position.clone().map(json_str).unwrap_or(Json::Null),
        ),
    ])
}

fn finding_json(finding: &Finding) -> Json {
    json_obj(vec![
        ("level", json_str(finding.level.as_str())),
        ("scenario", json_str(finding.scenario)),
        ("step", json_str(finding.step)),
        ("kind", json_str(finding.kind)),
        ("detail", json_str(finding.detail.clone())),
    ])
}

fn scenario_json(result: &ScenarioResult) -> Json {
    let slow: Vec<Json> = result
        .slow_frames
        .iter()
        .chain(result.warm_frames.iter())
        .map(|frame| {
            json_obj(vec![
                ("frame", json_num(frame.report.frame as f64)),
                ("step", json_str(frame.step)),
                ("warm", Json::Bool(frame.warm)),
                ("ms", json_num(frame.report.ms)),
                ("tick_ms", json_num(frame.report.tick_ms)),
                ("render_ms", json_num(frame.report.render_ms)),
                ("wall_ms", json_num(frame.wall_ms)),
                ("commands", json_num(f64::from(frame.report.commands))),
                ("ops", json_num(f64::from(frame.report.ops))),
                ("layers", json_num(f64::from(frame.report.layers))),
                (
                    "vm_ms",
                    json_num((frame.report.tick_ms - frame.build_ms - frame.preload_ms).max(0.0)),
                ),
                ("build_ms", json_num(frame.build_ms)),
                ("preload_ms", json_num(frame.preload_ms)),
                (
                    "position",
                    frame.position.clone().map(json_str).unwrap_or(Json::Null),
                ),
                (
                    "image_log",
                    frame
                        .op_summary
                        .as_ref()
                        .map(|s| json_num(s.image_log_len as f64))
                        .unwrap_or(Json::Null),
                ),
                (
                    "copy_log",
                    frame
                        .op_summary
                        .as_ref()
                        .map(|s| json_num(s.copy_log_len as f64))
                        .unwrap_or(Json::Null),
                ),
            ])
        })
        .collect();
    let profiles: Vec<Json> = result
        .profiles
        .iter()
        .map(|profile| {
            let rows: Vec<Json> = profile
                .rows
                .iter()
                .map(|(name, hits, ns)| {
                    json_obj(vec![
                        ("command", json_str(name.clone())),
                        ("hits", json_num(*hits as f64)),
                        ("ns", json_num(*ns as f64)),
                        ("ms", json_num(*ns as f64 / 1e6)),
                    ])
                })
                .collect();
            let sites: Vec<Json> = profile
                .sites
                .iter()
                .map(|(command, script, pc, hits)| {
                    json_obj(vec![
                        ("command", json_str(command.clone())),
                        ("script", json_num(f64::from(*script))),
                        ("pc", json_num(f64::from(*pc))),
                        ("hits", json_num(*hits as f64)),
                    ])
                })
                .collect();
            json_obj(vec![
                ("step", json_str(profile.step)),
                ("total_ms", json_num(profile.total_ns as f64 / 1e6)),
                ("rows", Json::Array(rows)),
                ("sites", Json::Array(sites)),
            ])
        })
        .collect();
    let diags: Vec<Json> = result
        .diags
        .iter()
        .map(|(key, diag)| {
            json_obj(vec![
                ("key", json_str(key.clone())),
                ("severity", json_str(diag.severity.clone())),
                ("count", json_num(diag.count as f64)),
                ("sample", json_str(diag.sample.clone())),
            ])
        })
        .collect();
    let overall = overall(result);
    json_obj(vec![
        ("name", json_str(result.name)),
        ("wall_s", json_num(result.wall_s)),
        (
            "overall",
            json_obj(vec![
                ("frames", json_num(overall.frames as f64)),
                ("p50_ms", json_num(overall.p50)),
                ("p95_ms", json_num(overall.p95)),
                ("p99_ms", json_num(overall.p99)),
                ("max_ms", json_num(overall.max)),
            ]),
        ),
        (
            "steps",
            Json::Array(result.steps.iter().map(step_json).collect()),
        ),
        (
            "audits",
            Json::Array(result.audits.iter().map(audit_json).collect()),
        ),
        ("slow_frames", Json::Array(slow)),
        ("vm_profiles", Json::Array(profiles)),
        ("diags", Json::Array(diags)),
        (
            "findings",
            Json::Array(result.findings.iter().map(finding_json).collect()),
        ),
    ])
}

fn build_report(results: &[ScenarioResult], opts: &Options) -> Json {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut counts = [0u64; 3];
    for result in results {
        for finding in &result.findings {
            counts[finding.level as usize] += 1;
        }
    }
    json_obj(vec![
        ("root", json_str(opts.root.display().to_string())),
        ("tool", json_str("euphoria-perf")),
        ("timestamp_unix", json_num(timestamp as f64)),
        (
            "summary",
            json_obj(vec![
                ("info", json_num(counts[0] as f64)),
                ("warn", json_num(counts[1] as f64)),
                ("critical", json_num(counts[2] as f64)),
            ]),
        ),
        (
            "scenarios",
            Json::Array(results.iter().map(scenario_json).collect()),
        ),
    ])
}

fn print_findings(results: &[ScenarioResult]) -> (u64, u64, u64) {
    let mut counts = [0u64; 3];
    for result in results {
        for finding in &result.findings {
            counts[finding.level as usize] += 1;
        }
    }
    if counts[1] + counts[2] > 0 {
        println!("\n== findings ==");
        for result in results {
            for finding in &result.findings {
                if finding.level >= Level::Warn {
                    println!(
                        "[{}] {} / {} / {}: {}",
                        finding.level.as_str(),
                        finding.scenario,
                        finding.step,
                        finding.kind,
                        finding.detail
                    );
                }
            }
        }
    }
    let info = results
        .iter()
        .flat_map(|result| result.findings.iter())
        .filter(|finding| finding.level == Level::Info)
        .take(12);
    let mut printed = false;
    for finding in info {
        if !printed {
            println!("\n== info ==");
            printed = true;
        }
        println!(
            "[info] {} / {} / {}: {}",
            finding.scenario, finding.step, finding.kind, finding.detail
        );
    }
    (counts[0], counts[1], counts[2])
}

fn print_hotspots(results: &[ScenarioResult]) {
    let mut steps: Vec<(&ScenarioResult, &StepResult)> = results
        .iter()
        .flat_map(|result| result.steps.iter().map(move |step| (result, step)))
        .filter(|(_, step)| step.frames > 0 && !step.warm)
        .collect();
    steps.sort_by(|a, b| b.1.p99_ms.partial_cmp(&a.1.p99_ms).unwrap());
    println!("\n== hot spots: steps by p99 (non-warm) ==");
    println!(
        "{:<24} {:>9} {:>9} {:>12} {:>9} {:>7}",
        "scenario/step", "p99", "max", "max_commands", "layers", "kind"
    );
    for (result, step) in steps.iter().take(10) {
        println!(
            "{:<24} {:>8.2}ms {:>8.2}ms {:>12} {:>9} {:>7}",
            format!("{}/{}", result.name, step.name),
            step.p99_ms,
            step.max_ms,
            step.max_commands,
            step.max_layers,
            if step.transition { "page" } else { "input" }
        );
    }

    let mut frames: Vec<(&ScenarioResult, &SlowFrame)> = results
        .iter()
        .flat_map(|result| result.slow_frames.iter().map(move |frame| (result, frame)))
        .collect();
    frames.sort_by(|a, b| b.1.report.ms.partial_cmp(&a.1.report.ms).unwrap());
    println!("\n== hot spots: slowest frames (non-warm) ==");
    for (result, frame) in frames.iter().take(12) {
        println!(
            "{}/{} frame {}: {:.1}ms(tick {:.1}/render {:.1}, cmd {}, ops {}, layers {}) {}",
            result.name,
            frame.step,
            frame.report.frame,
            frame.report.ms,
            frame.report.tick_ms,
            frame.report.render_ms,
            frame.report.commands,
            frame.report.ops,
            frame.report.layers,
            frame.position.clone().unwrap_or_default()
        );
    }
}

fn print_summary(results: &[ScenarioResult]) {
    println!("\n== summary ==");
    println!("\n场景级分位数只统计非预热帧;启动/装载尖峰见 warm-* 步骤。");
    println!(
        "{:<16} {:>7} {:>8} {:>8} {:>8} {:>9} {:>9} {:>22}",
        "scenario", "wall_s", "p50", "p95", "p99", "max", "slowest", "slowest_at"
    );
    for result in results {
        let overall = overall(result);
        let slow = result.slow_frames.first();
        println!(
            "{:<16} {:>7.1} {:>7.2}ms {:>7.2}ms {:>7.2}ms {:>8.2}ms {:>8.0}ms {}",
            result.name,
            result.wall_s,
            overall.p50,
            overall.p95,
            overall.p99,
            overall.max,
            slow.map_or(0.0, |f| f.report.ms),
            slow.and_then(|f| f.position.clone()).unwrap_or_default()
        );
    }
    println!(
        "\n{:<16} {:>8} {:>10} {:>10} {:>8}",
        "scenario", "frames", "worst_step", "worst_p99", "audit_layers"
    );
    for result in results {
        let worst = result
            .steps
            .iter()
            .filter(|step| step.frames > 0 && !step.warm)
            .max_by(|a, b| a.p99_ms.partial_cmp(&b.p99_ms).unwrap());
        let layers = result.audits.last().map_or(0, |audit| audit.layers);
        println!(
            "{:<16} {:>8} {:>10} {:>9.2}ms {:>8}",
            result.name,
            overall(result).frames,
            worst.map_or("-", |step| step.name),
            worst.map_or(0.0, |step| step.p99_ms),
            layers
        );
    }
}

// ------------------------------------------------------------ baseline

fn load_baseline(path: &Path) -> Json {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("failed to read baseline {}: {error}", path.display()));
    yu_format::json::parse(&text).unwrap_or_else(|error| panic!("failed to parse the baseline: {error}"))
}

fn baseline_step<'a>(baseline: &'a Json, scenario: &str, step: &str) -> Option<&'a Json> {
    let scenarios = baseline.get("scenarios")?.as_array()?;
    let scenario = scenarios
        .iter()
        .filter_map(|s| s.get("name").and_then(Json::as_str).map(|name| (name, s)))
        .find_map(|(name, s)| (name == scenario).then_some(s))?;
    let steps = scenario.get("steps")?.as_array()?;
    steps
        .iter()
        .filter_map(|s| s.get("name").and_then(Json::as_str).map(|name| (name, s)))
        .find_map(|(name, s)| (name == step).then_some(s))
}

fn compare_baseline(results: &mut [ScenarioResult], baseline: &Json) -> usize {
    let mut regressions = 0usize;
    for result in results.iter_mut() {
        for index in 0..result.steps.len() {
            let (scenario, name, warm, p50, p99, max) = {
                let step = &result.steps[index];
                (
                    result.name,
                    step.name,
                    step.warm,
                    step.p50_ms,
                    step.p99_ms,
                    step.max_ms,
                )
            };
            let Some(base) = baseline_step(baseline, scenario, name) else {
                continue;
            };
            let regression_level = if warm { Level::Info } else { Level::Warn };
            let mut checks: Vec<(&'static str, f64, Level)> = Vec::new();
            if let Some(old) = base.get("p50_ms").and_then(Json::as_f64) {
                if old > 0.01 {
                    checks.push(("p50_ms", p50 / old, regression_level));
                }
            }
            if let Some(old) = base.get("p99_ms").and_then(Json::as_f64) {
                if old > 0.01 {
                    checks.push(("p99_ms", p99 / old, regression_level));
                }
            }
            if let Some(old) = base.get("max_ms").and_then(Json::as_f64) {
                if old > 0.01 {
                    checks.push(("max_ms", max / old, Level::Info));
                }
            }
            for (field, ratio, level) in checks {
                let old = base.get(field).and_then(Json::as_f64).unwrap_or(0.0);
                let current = match field {
                    "p50_ms" => p50,
                    "p99_ms" => p99,
                    _ => max,
                };
                if ratio > 1.25 && current - old > 1.0 {
                    regressions += 1;
                    result.find(
                        level,
                        name,
                        match field {
                            "p99_ms" => "regression-p99",
                            "max_ms" => "regression-max",
                            _ => "regression-p50",
                        },
                        format!("{field} {old:.2}ms → {current:.2}ms(×{ratio:.2}) @ {scenario}"),
                    );
                } else if ratio < 0.75 {
                    result.find(
                        Level::Info,
                        name,
                        match field {
                            "p99_ms" => "improvement-p99",
                            "max_ms" => "improvement-max",
                            _ => "improvement-p50",
                        },
                        format!("{field} {old:.2}ms → {current:.2}ms(×{ratio:.2}) @ {scenario}"),
                    );
                }
            }
        }
    }
    regressions
}

// ------------------------------------------------------------ main

fn main() {
    if std::env::var_os("EUPHORIA_PERF_LOG").is_some() {
        // 宿主日志(ticksplit 等)默认是空实现;显式开启时才装载。
        install_logger();
    }
    let opts = parse_args();
    let mut defs = scenario_defs();
    if opts.long {
        defs.push(long_scenario());
    }
    if !opts.only.is_empty() {
        defs.retain(|def| opts.only.iter().any(|name| name == def.name));
        if defs.is_empty() {
            panic!("no matching scenario; --list shows the available names");
        }
    }
    std::fs::create_dir_all(&opts.out).expect("failed to create the output directory");

    let mut results = Vec::new();
    for def in &defs {
        let result = run_scenario(&opts.root, def, &opts);
        results.push(result);
    }

    let report = build_report(&results, &opts);
    let report_path = opts.out.join("report.json");
    std::fs::write(&report_path, yu_format::json::to_pretty(&report)).expect("failed to write report.json");
    println!("\nreport: {}", report_path.display());

    if let Some(path) = &opts.save_baseline {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, yu_format::json::to_pretty(&report)).expect("failed to write the baseline");
        println!("baseline written to {}", path.display());
    }
    if let Some(path) = &opts.baseline {
        let baseline = load_baseline(path);
        let regressions = compare_baseline(&mut results, &baseline);
        println!("baseline comparison: {regressions} regressions >25%");
        // 对比结果重新落盘,便于 CI 存档。
        let report = build_report(&results, &opts);
        std::fs::write(&report_path, yu_format::json::to_pretty(&report)).expect("failed to write report.json");
    }

    print_hotspots(&results);
    print_summary(&results);
    let (info, warn, critical) = print_findings(&results);
    println!("\nfindings: {info} info, {warn} warn, {critical} critical");

    let exit = match opts.fail_on {
        FailOn::Never => false,
        FailOn::Critical => critical > 0,
        FailOn::Warn => critical > 0 || warn > 0,
    };
    if exit {
        std::process::exit(1);
    }
}

struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        eprintln!("[{}] {}", record.level(), record.args());
    }

    fn flush(&self) {}
}

static LOGGER: StderrLogger = StderrLogger;

fn install_logger() {
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Warn);
}
