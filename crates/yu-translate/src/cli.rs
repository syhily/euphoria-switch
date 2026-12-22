use std::path::PathBuf;

use anyhow::Result;
use anyhow::ensure;

pub const COMMANDS: &[(&str, &str)] = &[
    ("review", "启动本地浏览器审校服务（支持路线连读、PR 审校）"),
    ("pack", "将 v1/v2 译稿目录打包为游戏使用的 translate.json"),
    ("validate", "数据完整性、名签、标点注册与注音检查"),
    ("rules", "术语规则审计、跨条落点核对与关联译文查询"),
    ("sync-names", "按 characters.jsonl 同步 v2 名签与识别标记"),
    ("layout", "整段排版与字体显示宽度检查"),
    ("qa", "质量报告、同句多译与裁决一致性检查"),
    ("split", "把合并的 text*.jsonl 拆分为按场文件（默认只检查）"),
    ("merge", "三稿对照导出、比对、裁决应用与进度记录"),
    ("normalize", "全角/半角标点与中日英间距规范化（默认只检查）"),
    ("scan", "特殊表达扫描与多版本分歧对比"),
    ("routes", "列出人物线节点链、区间与节点说明检查"),
    ("quotes", "核对或同步契约文档中的 <!-- yu:q --> 引文标记"),
];

pub const TOOLS_COMMANDS: &[&str] = &[
    "layout",
    "validate",
    "rules",
    "sync-names",
    "qa",
    "split",
    "merge",
    "normalize",
    "scan",
    "routes",
    "quotes",
];

pub fn top_help() -> String {
    let mut out = String::from(
        "yu-translate — 译稿审校、校验、规范化与打包工具\n\n\
         用法：\n  \
         yu-translate <命令> [选项] [参数]\n  \
         yu-translate pack [选项]\n\n\
         命令：\n",
    );
    for (name, desc) in COMMANDS {
        out.push_str(&format!("  {name:<12} {desc}\n"));
    }
    out.push_str(
        "\n通用选项（适用于多数校验与报告命令）：\n  \
         --input DIR      译稿目录（默认 localization/translate）\n  \
         --reports DIR    报告输出根目录（默认 target/review）\n  \
         -h, --help       显示本说明或指定命令的帮助\n\n\
         常用脚本入口：\n  \
         ./tools/build/review.sh [--route NAME] [--full]   启动本地审校（自动按需构建 fast 二进制）\n  \
         ./tools/build/yu-translate-cli.sh <命令> [选项]   复用或自动构建 target/fast/yu-translate 后执行\n\n\
         示例：\n  \
         yu-translate review --route 梨香线\n  \
         yu-translate rules --check --strict\n  \
         yu-translate qa --strict\n  \
         yu-translate routes --name 梨香线\n\n\
         运行 `yu-translate <命令> --help` 查看该命令的完整参数说明。",
    );
    out
}

pub fn command_help(cmd: &str) -> Option<String> {
    let text = match cmd {
        "review" => REVIEW_HELP,
        "pack" => PACK_HELP,
        "validate" => TOOL_VALIDATE_HELP,
        "rules" => TOOL_RULES_HELP,
        "sync-names" => TOOL_SYNC_NAMES_HELP,
        "layout" => TOOL_LAYOUT_HELP,
        "qa" => TOOL_QA_HELP,
        "split" => TOOL_SPLIT_HELP,
        "merge" => TOOL_MERGE_HELP,
        "normalize" => TOOL_NORMALIZE_HELP,
        "scan" => TOOL_SCAN_HELP,
        "routes" => TOOL_ROUTES_HELP,
        "quotes" => TOOL_QUOTES_HELP,
        _ => return None,
    };
    Some(text.to_owned())
}

pub(crate) fn pack_translation_help() -> &'static str {
    "pack-translation — 打包 v1/v2 译稿为游戏 translate.json\n\n\
     用法：\n  pack-translation [--input <dir>] [--output <file>]\n  \
     yu-translate pack [--input <dir>] [--output <file>]\n\n\
     选项：\n  \
     --input DIR      输入译稿目录（默认 localization/translate）\n  \
     --output FILE    输出 JSON 路径（默认 target/translate/translate.json）\n  \
     -h, --help       显示本说明\n\n\
     输入布局：metadata.json + characters/characters.jsonl + choices/choices.jsonl + \
     literals/literals.jsonl + scenes/s<编号>.jsonl。\n\
     scenes/ 下的 *.jp.jsonl 与 *.human.jsonl 仅作审校参考，不写入打包结果。"
}

pub(crate) fn has_help_flag(args: &[String]) -> bool {
    args.iter().any(|s| s == "--help" || s == "-h")
}

pub(crate) fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    if let Some(i) = args.iter().position(|a| a == name) {
        args.remove(i);
        true
    } else {
        false
    }
}

pub(crate) fn take_option(args: &mut Vec<String>, name: &str) -> Result<Option<String>> {
    let Some(i) = args.iter().position(|a| a == name) else {
        return Ok(None);
    };
    ensure!(
        args.get(i + 1).is_some_and(|v| !v.starts_with("--")),
        "{name} requires a parameter"
    );
    args.remove(i);
    Ok(Some(args.remove(i)))
}

pub(crate) struct ProjectOptions {
    pub root: PathBuf,
    pub input: PathBuf,
    pub reports: PathBuf,
}

pub(crate) fn extract_project_options(args: &mut Vec<String>) -> Result<ProjectOptions> {
    let input = take_option(args, "--input")?;
    let reports = take_option(args, "--reports")?;
    let here = std::env::current_dir()?;
    let root = here
        .ancestors()
        .find(|p| p.join("localization/translate").is_dir())
        .unwrap_or(&here)
        .to_path_buf();
    Ok(ProjectOptions {
        input: input.map_or_else(|| root.join("localization/translate"), PathBuf::from),
        reports: reports.map_or_else(|| root.join("target/review"), PathBuf::from),
        root,
    })
}

pub fn is_tools_command(name: &str) -> bool {
    TOOLS_COMMANDS.contains(&name)
}

pub const REVIEW_HELP: &str = "\
yu-translate review — 本地浏览器审校服务

用法：
  yu-translate review [选项] [PATH ...]

选项：
  --full           审校全稿（包含无改动的场景）
  --route NAME     直接打开指定人物线连读，并预载全部人物线场景（用 `yu-translate routes` 查看名称）
  --base REV       对比基准 Git 引用，默认 HEAD
  --pr NUMBER      按 key 对比当前译稿与 GitHub PR（读取本地契约）
  --target MODE    PR 目标模式：sync（默认，同步本地主分支与 PR）| local（仅本地采用）| source（仅推送 PR 分支）| feedback（发表 PR 评论）
  --output PATH    输出 HTML 路径，默认 target/review/git-review/index.html
  --generate-only  仅生成可离线打开的 HTML，不启动服务
  --host HOST      本地监听地址，默认 127.0.0.1
  --port PORT      监听端口，默认自动分配空闲端口
  --no-browser     只打印本机访问地址，不自动打开浏览器
  -h, --help       显示本说明

PATH 参数相对于仓库根目录，默认 localization/translate/scenes。";

pub const PACK_HELP: &str = "\
yu-translate pack — 打包 v1/v2 译稿为 translate.json

用法：
  yu-translate pack [--input <dir>] [--output <file>]

选项：
  --input DIR      输入译稿目录，默认 localization/translate
  --output FILE    输出文件，默认 target/translate/translate.json
  -h, --help       显示本说明

输入需包含 metadata.json、characters/、choices/、literals/ 与 scenes/s<编号>.jsonl。
scenes/ 下的 *.jp.jsonl 与 *.human.jsonl 为审校参考，不参与打包。";

const TOOL_VALIDATE_HELP: &str = "\
yu-translate validate — 数据完整性、名签、标点与注音检查

用法：
  yu-translate validate [选项]

选项：
  --strict                  中等严重度问题也返回退出码 1
  --mark MARK               指定目标名签符号（可重复）
  --source-mark MARK        指定日文原稿名签符号（可重复）
  --ruby-open MARK          注音开始符号
  --ruby-mid MARK           注音分隔符号
  --ruby-close MARK         注音结束符号
  --two-part-separator SEP  双段名签分隔符（默认读 metadata）
  --input DIR / --reports DIR  通用路径选项
  -h, --help                显示本说明";

const TOOL_RULES_HELP: &str = "\
yu-translate rules — 术语规则审计与关联译文查询

用法：
  yu-translate rules [选项]
  yu-translate rules --explain KEY
  yu-translate rules --related 日文词形
  yu-translate rules --check [--strict] [--staged]

选项：
  --explain KEY     解释指定 key 的术语判定、跨条落点与适用裁决
  --related 词形    列出包含该词或同组关联词形的所有译文与依据
  --check           门禁检查：列出全部违规并返回退出码 1
  --strict          更严格的门禁判定（配合 --check）
  --staged          只检查 Git 暂存区相对 HEAD 的新增违规
  --diff REV        对比指定基准版本检查违规
  --input DIR / --reports DIR  通用路径选项
  -h, --help        显示本说明

说明：放宽或删除规则会要求确认码；设置环境变量 YU_TRANSLATE_CONFIRM=<确认码> 后重试。";

const TOOL_SYNC_NAMES_HELP: &str = "\
yu-translate sync-names — 同步 v2 名签与识别标记

用法：
  yu-translate sync-names [--check | --apply] [选项]

选项：
  --check            只检查，发现不一致时返回退出码 1（默认行为）
  --apply            写回修正后的文件
  --export FILE      从导出 JSON（含 characters 数组）读取名签对照
  --registrations FILE  从注册对照文件（TSV 或 JSON）读取名签对照
  --mark MARK / --source-mark MARK / --ruby-* MARK / --two-part-separator SEP
                     覆盖 metadata 中的文本管线配置
  --input DIR        译稿目录
  -h, --help         显示本说明

运行前需先通过 validate 名签检查。两个 --export 与 --registrations 只能二选一。";

const TOOL_LAYOUT_HELP: &str = "\
yu-translate layout — 整段排版与字体检查

用法：
  yu-translate layout [选项]

选项：
  --check          存在阻断性排版问题时返回退出码 1（默认只输出报告）
  --output DIR     报告目录，默认 target/review/layout
  --font NAME      字体名称，默认 MiSans
  --size PX        字号（默认 20）
  --width PX       文本框宽度（默认 704）
  --height PX      文本框高度（默认 100）
  --leading PX     行距（默认 24）
  --input DIR      译稿目录
  -h, --help       显示本说明

报告写入 <output>/layout.jsonl。读取到 game/pac/bn.ypf 时会检查动态称呼槽位。";

const TOOL_QA_HELP: &str = "\
yu-translate qa — 质量报告与同句多译检查

用法：
  yu-translate qa [--strict] [--output DIR]

选项：
  --strict       存在质量问题时返回退出码 1（默认仅输出报告）
  --output DIR   报告目录，默认 target/review/qa
  --input DIR    译稿目录
  -h, --help     显示本说明

生成 summary.md、issues.tsv、term_variants.tsv 等报告文件；其中零命中变体与术语提示为非阻断参考。";

const TOOL_SPLIT_HELP: &str = "\
yu-translate split — 合并稿与按场文件一致性检查及拆分

用法：
  yu-translate split [--apply]

选项：
  --check         只检查（默认行为，也是省略参数时的行为）
  --apply         按合并的 text.jsonl、text.jp.jsonl、text.human.jsonl 原子写出 scenes/ 文件
  --input DIR     译稿目录
  -h, --help      显示本说明";

const TOOL_MERGE_HELP: &str = "\
yu-translate merge — 三稿对照、裁决与进度

用法：
  yu-translate merge <子命令>

子命令：
  dump SID [END]                        在终端输出三稿对照（日/机翻/人翻）
  export SID [END] | export --todo      导出对照文本到报告目录
  scan SID [END]                        名签、数字与符号差异扫描
  proof negation|direction [SID [END]]  否定、使役、被动表达核对
  decide SID < decisions.tsv            用标准输入的 TSV 替换该场裁决
  apply [SID [END]] [--check]           应用裁决到主稿；--check 只预览变更
  progress SID mt|hu|mix [备注...]      记录某场审校进度

通用选项：
  --input DIR      译稿目录
  --reports DIR    报告根目录
  -h, --help       显示本说明

SID 与 END 均为纯数字场号，区间包含两端。";

const TOOL_NORMALIZE_HELP: &str = "\
yu-translate normalize — 标点与中日英间距规范化

用法：
  yu-translate normalize [选项]

选项：
  （默认）              只检查，存在需要规范化的行时返回退出码 1
  --check               显式只检查，不写文件
  --apply               将规范化结果原子写回主稿（可用 --check 先预览）
  --punctuation-only    只规范化标点，不调整中日英间距
  --spacing-only        只调整中日英间距，不规范化标点
  --input DIR           译稿目录
  -h, --help            显示本说明";

const TOOL_SCAN_HELP: &str = "\
yu-translate scan — 特殊表达与多版本分歧扫描

用法：
  yu-translate scan [SID ...]

选项与参数：
  SID ...           指定一个或多个场号只扫描这些场；省略时扫描全部场景
  --output DIR      报告输出目录，默认 target/review/special
  --input DIR       译稿目录
  --reports DIR     报告根目录
  -h, --help        显示本说明

扫描契约 decisions.md 中的扫描提示词规则以及机翻/人翻分歧信号。";

const TOOL_ROUTES_HELP: &str = "\
yu-translate routes — 人物线路线表与节点说明检查

用法：
  yu-translate routes [选项]

选项：
  （无）                  输出每条人物线的节点数、覆盖场数及非阻断说明提示（最多 60 条）
  --name NAME             只显示指定人物线，并逐节点打印序号、区间和说明
  --check-notes           额外把所有说明检查提示完整输出到标准错误（不影响退出码）
  --fix-note-quotes       刷新节点说明中已有的「本节点区间（首句…末句…）」引文后缀并原子写回 scenes.md
  --input DIR             译稿目录
  -h, --help              显示本说明";

const TOOL_QUOTES_HELP: &str = "\
yu-translate quotes — 契约文档引文标记同步

用法：
  yu-translate quotes [--check | --write]

选项：
  （无） / --check   核对 <!-- yu:q sX:pcY -->...<!-- /yu:q --> 标记中的引文是否与现稿一致；不一致返回 1
  --write            用现稿文本重写标记内的内容并原子写回文档
  -h, --help         显示本说明

支持在 Markdown 任意文档中标记精确引文；围栏代码块内的内容会被忽略。";
