#!/usr/bin/env python3
"""Generate review reports for patch/translate/text.jsonl.

The script never edits translations. It joins the current Chinese text with
the Japanese source segments and writes categorized candidate lists under
target/review/qa/ for human review.
"""

from __future__ import annotations

import argparse
import collections
import json
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TEXT_PATH = ROOT / "patch/translate/text.jsonl"
SEG_DIR = ROOT / "target/review/segments"
ORDER_PATH = ROOT / "target/review/order.tsv"
GLOSSARY_PATH = ROOT / "tools/glossary.json"
DEFAULT_OUT = ROOT / "target/review/qa"

KANA = re.compile(r"[\u3040-\u30ff]")
BANNED_SYMBOLS = re.compile(r"[「」『』～♪・･〟]")
SINGLE_ELLIPSIS = re.compile(r"(?<!…)…(?!…)")
ASCII_ELLIPSIS = re.compile(r"\.\.\.")
ASCII_PUNCT = re.compile(r"(?<=[\u4e00-\u9fff])[,.!?]|[,.!?](?=[\u4e00-\u9fff])")
DOUBLE_PUNCT = re.compile(r"，{2,}|。{2,}")
CJK_SPACE = re.compile(r"(?<=[\u4e00-\u9fff]) +(?=[\u4e00-\u9fff])")
LONG_ELLIPSIS = re.compile(r"…{3,}")
SINGLE_DASH = re.compile(r"(?<!—)—(?!—)")
JP_DOUBLE_DASH = re.compile(r"――")
BAD_QE = re.compile(r"！？")
ELLIPSIS_PERIOD = re.compile(r"……。")
FULLWIDTH_ALNUM = re.compile(r"[Ａ-Ｚａ-ｚ０-９]")
NEWLINE = re.compile(r"[\r\n\t]")

NEG_JP = re.compile(
    r"(ない(?:[。、！？…」』]|$|けど|が|し|から|ので|なら|のに|のは|んだ|です|でしょう|だろう)|"
    r"なかった|ありません|ません|なくて|ないで|なければ|なく[。、！？…」』]|"
    r"まい|無い|できない|わけがない|はずがない|とは限らない|"
    r"ずに|ず[。、！？…」』]|せず|できず|らず(?!っ))"
)
NEG_CN = re.compile(r"[不没未无別别莫勿否非零免禁拒]|没有|不能|无法|不会|不要|不必|不用|并非")
NEG_EQUIV = re.compile(
    r"只有|只能|只好|不得不|必须|一定|当然|反而|除了|除此之外|免不了|难免|差点|几乎|"
    r"也许|或许|可能|大概|恐怕|说不定|未必|难说|怎么可能|怎么会|难道|不是|不过|只是|"
    r"仅仅|唯独|不顾|任凭|不管|难以|难掩|忍不住|不禁|依然|仍然|仍旧|照旧|还是|一样|"
    r"难得|少见|罕见|头一回|第一次|初次|哪有|何必|干什么|得|明明|很差|不好|缺|不足|"
    r"最少|本末倒置|好久|不停|毫无|没有"
)
NEG_RHETORICAL = re.compile(
    r"かもしれない|わけがない|じゃない|ではない|しかない|しか.*ない|も構わず|思えない|隠せない|"
    r"に過ぎない|ほかない|よりない|ないわけではない|ないはずがない"
)
NEG_ADJ = re.compile(
    r"少ない|危ない|汚い|幼い|忙しい|寂しい|淋しい|悲しい|苦しい|悔しい|羨ましい|"
    r"情けない|くだらない|下らない|みっともない|だらしない"
)
NEG_FALSE = re.compile(
    r"相変わらず|あいかわらず|変わらず|思わず|知らず|ならず|しまい|おしまい|すみません|"
    r"無理もない|構わない|勿体ない|とんでもない|まず|とりあえず|まいった|参った|"
    r"拘わらず|かかわらず|澱みない|みっともなかっ|危なかっ|うまい|どうするもこうするもない"
)
CAUS_JP = re.compile(
    r"(させる|させて|させた|させられる|"
    r"てもらう|てくれる|てあげる|ていただく|てくださる|てやる)"
)
CAUS_CN = re.compile(r"[让使叫请帮给为由被受遭得到替]|命令|要求|拜托|允许|迫使|促使")

NUM_JP = re.compile(r"[0-9０-９]+")
NUMERAL_CN = re.compile(r"[零一二三四五六七八九十百千万两]|[0-9０-９]")
NUMBER_FALSE = re.compile(r"[一１]番|[１1]滴残らず|[２2]度と")
METALINGUISTIC = re.compile(r"[、，][.．]是")

SIMILE = re.compile(r"似乎|仿佛|宛如|如同|似的")
SCREAM = re.compile(r"[啊哦呜咿咕噗啾嗯哈呀呃哇噢喔呕嘎呸噜啵咻滋叽嗷吼]{5,}")
PASSIVE_FALSE = (
    "随心所欲",
    "为所欲为",
    "理所当然",
    "所以",
    "所有",
    "所谓",
    "研究所",
    "厕所",
    "场所",
    "住所",
    "事务所",
    "所见",
    "所感",
    "我所看",
)

TRANSLATIONESE = [
    ("high", "一事", re.compile(r"一事")),
    ("high", "被…所", re.compile(r"被[^，。！？]{0,12}所(?!有)")),
    ("high", "使得", re.compile(r"使得")),
    ("medium", "进行", re.compile(r"进行")),
    ("medium", "有着", re.compile(r"有着")),
    ("low", "能够", re.compile(r"能够")),
    ("medium", "的时候", re.compile(r"的时候")),
    ("medium", "对于", re.compile(r"对于")),
    ("medium", "关于", re.compile(r"关于")),
    ("medium", "作为", re.compile(r"作为")),
    ("medium", "让人感到", re.compile(r"让人感到")),
    ("medium", "感觉到", re.compile(r"感觉到")),
    ("medium", "一种…感", re.compile(r"一种[^，。！？]{0,10}感")),
    ("medium", "所谓", re.compile(r"所谓")),
    ("medium", "之类的", re.compile(r"之类的")),
    ("medium", "什么的", re.compile(r"什么的")),
]

VOICE_RULES = [
    ("凛音", re.compile(r"[啦嘛呗哟]"), "凛音少用口语语气词"),
    ("梨香", re.compile(r"(?:^|[，。！？…])我(?!们)"), "梨香通常自称‘梨香’"),
    ("惠辅", re.compile(r"人家|本小姐|咱"), "惠辅不用女性化或方言自称"),
]

GLOSSARY = {
    "解錠者": "解锁者",
    "鍵穴": "钥匙孔",
    "メインルーム": "主房间",
    "大広間": "大房间",
    "眠り姫": "睡美人",
    "楽園": "乐园",
    "屋上": "天台",
    "特別棟": "特别栋",
    "一般棟": "一般栋",
    "戦闘服": "战斗服",
    "核シェルター": "核掩体",
    "部室": "社团活动室",
    "見張り": "看守",
}

LEGACY_TERMS = {
    "哨兵": "看守",
    "社办": "社团活动室",
    "屋顶": "天台",
    "褶肉": "（待定）",
    "第2次": "第二次",
    "第1次": "第一次",
    "核避难所": "核掩体",
    "特别楼": "特别栋",
    "战衣": "战斗服",
    "高难度": "高强度",
    "社团教室": "社团活动室",
    "养护设施": "福利院",
    "性感带": "敏感带",
}

H_TERM_LIST = [
    "肉棒",
    "阴茎",
    "小鸡鸡",
    "小穴",
    "阴道",
    "屁穴",
    "后穴",
    "肛门",
    "龟头",
    "冠状沟",
    "精液",
    "子宫",
    "子宫口",
    "高潮",
    "绝顶",
    "射精",
    "中出",
    "内射",
    "破瓜",
    "处女",
    "爱液",
    "乳房",
    "奶子",
    "乳头",
    "阴蒂",
    "阴唇",
    "阴垢",
    "包皮垢",
    "调教",
    "凌辱",
    "强奸",
    "侵犯",
    "抽送",
    "顶弄",
]
BANNED_H = {
    "龟冠": "冠状沟",
    "蜜穴": "小穴",
    "牝穴": "小穴",
    "小弟弟": "小鸡鸡（儿童化语境）或肉棒",
}
if GLOSSARY_PATH.exists():
    glossary_data = json.loads(GLOSSARY_PATH.read_text(encoding="utf-8"))
    GLOSSARY.update(glossary_data.get("terms", {}))
    LEGACY_TERMS.update(glossary_data.get("legacy", {}))
    H_TERM_LIST = glossary_data.get("h_terms", H_TERM_LIST)
    BANNED_H.update(glossary_data.get("banned_h", {}))

H_TERMS = re.compile("|".join(re.escape(term) for term in H_TERM_LIST))
H_CLINICAL = re.compile(
    r"进行[^，。！？]{0,6}(行为|刺激|抽送)|"
    r"给予[^，。！？]{0,6}(刺激|快感)|"
    r"产生[^，。！？]{0,6}(快感|错觉)"
)

SPEAKER = re.compile(r"^([^：\s]{1,8})：“")
RULE_UI = re.compile(r"^(合成声|“声音”)|射精次数：|备注：|救出条件|救出法|游戏开始|游戏结束")


@dataclass
class Item:
    key: str
    line: int
    script_id: int | None
    japanese: str
    translation: str

    @property
    def speaker(self) -> str:
        match = SPEAKER.match(self.translation)
        return match.group(1) if match else ""


@dataclass
class Finding:
    category: str
    severity: str
    rule: str
    item: Item
    note: str = ""
    extra: dict = field(default_factory=dict)


def load_text() -> dict[str, dict]:
    records: dict[str, dict] = {}
    with TEXT_PATH.open(encoding="utf-8") as handle:
        for raw in handle:
            if not raw.strip():
                continue
            record = json.loads(raw)
            records[record["key"]] = record
    return records


def load_japanese() -> dict[str, str]:
    japanese: dict[str, str] = {}
    if not SEG_DIR.exists():
        return japanese
    for path in sorted(SEG_DIR.glob("seg*.tsv")):
        with path.open(encoding="utf-8") as handle:
            for raw in handle:
                parts = raw.rstrip("\n").split("\t", 3)
                if len(parts) < 4:
                    continue
                japanese[parts[1]] = parts[2]
    return japanese


def load_lines() -> dict[str, int]:
    lines: dict[str, int] = {}
    if not ORDER_PATH.exists():
        return lines
    with ORDER_PATH.open(encoding="utf-8") as handle:
        for raw in handle:
            parts = raw.rstrip("\n").split("\t", 5)
            if len(parts) < 2:
                continue
            try:
                lines[parts[1]] = int(parts[0])
            except ValueError:
                continue
    return lines


def build_items() -> list[Item]:
    records = load_text()
    japanese = load_japanese()
    lines = load_lines()
    items: list[Item] = []
    for index, (key, record) in enumerate(records.items(), start=1):
        items.append(
            Item(
                key=key,
                line=lines.get(key, index),
                script_id=record.get("script_id"),
                japanese=japanese.get(key, ""),
                translation=record.get("translation") or "",
            )
        )
    items.sort(key=lambda item: item.line)
    return items


def check_format(item: Item) -> list[Finding]:
    found: list[Finding] = []
    text = item.translation
    if not text.strip():
        return []
    if KANA.search(text):
        found.append(Finding("format", "hard", "残留假名", item, KANA.search(text).group(0)))
    if BANNED_SYMBOLS.search(text):
        found.append(
            Finding("format", "hard", "日文符号", item, BANNED_SYMBOLS.search(text).group(0))
        )
    if SINGLE_ELLIPSIS.search(text):
        found.append(Finding("format", "medium", "单省略号", item))
    if ASCII_ELLIPSIS.search(text):
        found.append(Finding("format", "medium", "英文省略号", item))
    if ASCII_PUNCT.search(text) and not METALINGUISTIC.search(text):
        found.append(Finding("format", "low", "中英标点混用", item, ASCII_PUNCT.search(text).group(0)))
    if DOUBLE_PUNCT.search(text):
        found.append(Finding("format", "low", "连续标点", item, DOUBLE_PUNCT.search(text).group(0)))
    if CJK_SPACE.search(text):
        found.append(Finding("format", "low", "汉字间空格", item))
    opens, closes = text.count("“"), text.count("”")
    if opens and closes and opens != closes:
        found.append(Finding("format", "low", "引号不配对", item, f"{opens}/{closes}"))
    if text != text.strip():
        found.append(Finding("format", "low", "首尾空白", item))
    try:
        text.encode("gbk")
    except UnicodeEncodeError as exc:
        found.append(Finding("format", "hard", "GBK不可编码", item, str(exc)))
    return found


def check_contract(item: Item) -> list[Finding]:
    text = item.translation
    found: list[Finding] = []
    if LONG_ELLIPSIS.search(text):
        found.append(Finding("contract", "high", "省略号超过两组", item))
    if SINGLE_DASH.search(text):
        found.append(Finding("contract", "high", "单破折号", item))
    if JP_DOUBLE_DASH.search(text):
        found.append(Finding("contract", "high", "日式双破折号", item))
    if BAD_QE.search(text):
        found.append(Finding("contract", "high", "问叹号顺序", item, "应为？！"))
    if ELLIPSIS_PERIOD.search(text):
        found.append(Finding("contract", "medium", "省略号后句号", item))
    if FULLWIDTH_ALNUM.search(text):
        found.append(Finding("contract", "medium", "全角英数", item))
    if NEWLINE.search(text):
        found.append(Finding("contract", "high", "换行或TAB", item))
    if "≪" in text or "≫" in text:
        found.append(Finding("contract", "high", "残留ruby符号", item))
    if item.japanese and item.japanese.count("■") != text.count("■"):
        found.append(
            Finding(
                "contract",
                "high",
                "遮蔽符数量不一致",
                item,
                f"源文{item.japanese.count('■')} / 译文{text.count('■')}",
            )
        )
    return found


def check_negation(item: Item) -> list[Finding]:
    if not item.japanese or not NEG_JP.search(item.japanese):
        return []
    if SCREAM.search(item.translation) or SCREAM.search(item.japanese):
        return []
    if (
        NEG_RHETORICAL.search(item.japanese)
        or NEG_ADJ.search(item.japanese)
        or NEG_FALSE.search(item.japanese)
    ):
        return []
    text = item.translation
    if NEG_CN.search(text) or NEG_EQUIV.search(text):
        return []
    if "しかない" in item.japanese and re.search(r"只有|只能|只好", text):
        return []
    if re.search(r"ないと|なくては|なければ|ないといけない", item.japanese) and re.search(
        r"必须|得|要|不能不|只能", text
    ):
        return []
    return [Finding("negation", "medium", "源文有否定，译文无否定（待核）", item)]


def check_causative(item: Item) -> list[Finding]:
    if not item.japanese or not CAUS_JP.search(item.japanese):
        return []
    if CAUS_CN.search(item.translation):
        return []
    if re.search(r"させ|させられる", item.japanese):
        return [Finding("direction", "medium", "使役方向待核", item)]
    return [Finding("direction", "low", "授受方向待核", item)]


def check_numbers(item: Item) -> list[Finding]:
    if not item.japanese or RULE_UI.search(item.translation):
        return []
    if NUMBER_FALSE.search(item.japanese):
        return []
    source_numbers = NUM_JP.findall(item.japanese)
    if not source_numbers:
        return []
    if NUMERAL_CN.search(item.translation):
        return []
    return [
        Finding(
            "number",
            "medium",
            "源文有数量，译文无数字",
            item,
            " / ".join(source_numbers[:4]),
        )
    ]


def check_terms(item: Item) -> list[Finding]:
    found: list[Finding] = []
    text = item.translation
    for term, replacement in LEGACY_TERMS.items():
        if term in text:
            found.append(Finding("term", "high", f"旧术语：{term}", item, f"建议：{replacement}"))
    for source, expected in GLOSSARY.items():
        if item.japanese and source in item.japanese and expected not in text:
            found.append(Finding("term", "low", f"术语未落地：{source}", item, f"期望：{expected}"))
    if "莉佳" in text and item.script_id not in (341, 449, 450):
        found.append(Finding("term", "high", "莉佳串名", item, f"script_id={item.script_id}"))
    if "梨香" in text and "您" in text and item.key != "word:s501:pc220":
        found.append(Finding("term", "high", "梨香误用您", item))
    return found


def check_translationese(item: Item) -> list[Finding]:
    found: list[Finding] = []
    text = item.translation
    for severity, name, pattern in TRANSLATIONESE:
        if name == "一事" and "多一事不如少一事" in text:
            continue
        if name == "被…所" and any(phrase in text for phrase in PASSIVE_FALSE):
            continue
        if name == "所谓":
            hits = [match.start() for match in re.finditer("所谓", text)]
            if hits and all(text[max(0, index - 1) : index] == "无" for index in hits):
                continue
        if name in {"的时候", "什么的", "之类的", "所谓"} and item.speaker:
            severity = "low"
        if name == "作为" and RULE_UI.search(text):
            continue
        if pattern.search(text):
            found.append(Finding("translationese", severity, name, item))
    simile_count = len(SIMILE.findall(text))
    if simile_count >= 2:
        found.append(Finding("translationese", "low", "比喻词密集", item, f"{simile_count}处"))
    return found


def check_length(item: Item) -> list[Finding]:
    text = item.translation
    if SCREAM.search(text):
        return []
    dialogue = bool(item.speaker)
    found: list[Finding] = []
    if len(text) >= 80:
        found.append(Finding("length", "low" if dialogue else "medium", "超长句", item, f"{len(text)}字"))
    elif len(text) >= 60:
        found.append(Finding("length", "low", "长句", item, f"{len(text)}字"))
    commas = text.count("，")
    if commas >= 5:
        found.append(Finding("length", "low" if dialogue else "medium", "逗号过多", item, f"{commas}个"))
    elif commas >= 4:
        found.append(Finding("length", "low", "逗号偏多", item, f"{commas}个"))
    if text.count("的") >= 5:
        found.append(Finding("length", "low", "的字密集", item, f"{text.count('的')}个"))
    return found


def check_voice(item: Item) -> list[Finding]:
    if SCREAM.search(item.translation):
        return []
    if len(re.findall(r"[哦嘿咿呜啊嗯咕噗啾呀呃哇噢喔呕嘎呸噜啵咻滋叽嗷吼]", item.translation)) >= 8:
        return []
    found: list[Finding] = []
    speaker = item.speaker
    for name, pattern, note in VOICE_RULES:
        if speaker == name and pattern.search(item.translation):
            found.append(Finding("voice", "low", f"{name}声线：{note}", item, pattern.search(item.translation).group(0)))
    return found


def check_hscene(item: Item) -> list[Finding]:
    text = item.translation
    found: list[Finding] = []
    for term, replacement in BANNED_H.items():
        if term in text:
            found.append(Finding("hscene", "high", f"H 场景禁用词：{term}", item, f"建议：{replacement}"))
    if H_TERMS.search(text) and H_CLINICAL.search(text):
        found.append(Finding("hscene", "medium", "H 场景说明文腔", item, H_CLINICAL.search(text).group(0)))
    if "淫水" in text and "爱液" in text:
        found.append(Finding("hscene", "low", "爱液/淫水混用", item))
    return found


def check_duplicates(items: list[Item]) -> list[Finding]:
    grouped: dict[str, list[Item]] = collections.defaultdict(list)
    for item in items:
        if item.japanese:
            grouped[item.japanese].append(item)
    found: list[Finding] = []
    for japanese, group in grouped.items():
        if len(group) < 2:
            continue
        variants = collections.defaultdict(list)
        for item in group:
            variants[item.translation].append(item)
        if len(variants) < 2:
            continue
        for translation, members in variants.items():
            for item in members:
                found.append(
                    Finding(
                        "duplicate",
                        "medium",
                        "同句多译",
                        item,
                        f"{len(group)}次出现 / {len(variants)}种译法",
                    )
                )
    return found


def all_findings(items: list[Item]) -> list[Finding]:
    findings: list[Finding] = []
    for item in items:
        findings.extend(check_format(item))
        findings.extend(check_contract(item))
        findings.extend(check_negation(item))
        findings.extend(check_causative(item))
        findings.extend(check_numbers(item))
        findings.extend(check_terms(item))
        findings.extend(check_translationese(item))
        findings.extend(check_length(item))
        findings.extend(check_voice(item))
        findings.extend(check_hscene(item))
    findings.extend(check_duplicates(items))
    findings.sort(key=lambda finding: (finding.item.line, finding.category, finding.rule))
    return findings


def write_reports(findings: list[Finding], out_dir: Path, item_count: int) -> None:
    out_dir.mkdir(parents=True, exist_ok=True)
    grouped: dict[str, list[Finding]] = collections.defaultdict(list)
    for finding in findings:
        grouped[finding.category].append(finding)

    for category, entries in grouped.items():
        path = out_dir / f"{category}.tsv"
        with path.open("w", encoding="utf-8") as handle:
            handle.write("line\tkey\tscript_id\tseverity\trule\tjapanese\ttranslation\tnote\n")
            for finding in entries:
                item = finding.item
                handle.write(
                    "\t".join(
                        [
                            str(item.line),
                            item.key,
                            str(item.script_id or ""),
                            finding.severity,
                            finding.rule,
                            item.japanese.replace("\t", " "),
                            item.translation.replace("\t", " "),
                            finding.note.replace("\t", " "),
                        ]
                    )
                    + "\n"
                )

    severity_order = {"hard": 0, "high": 1, "medium": 2, "low": 3}
    summary: list[str] = []
    summary.append("# QA baseline\n")
    summary.append(f"- items: {item_count}\n")
    summary.append("\n## Counts\n\n")
    summary.append("| category | hard | high | medium | low | total |\n")
    summary.append("| --- | ---: | ---: | ---: | ---: | ---: |\n")
    for category in sorted(grouped):
        counts = collections.Counter(finding.severity for finding in grouped[category])
        summary.append(
            f"| {category} | {counts['hard']} | {counts['high']} | {counts['medium']} | {counts['low']} | {len(grouped[category])} |\n"
        )

    summary.append("\n## Top duplicate groups\n\n")
    duplicate_groups: dict[str, list[Finding]] = collections.defaultdict(list)
    for finding in grouped.get("duplicate", []):
        duplicate_groups[finding.item.japanese].append(finding)
    ranked = sorted(
        duplicate_groups.items(),
        key=lambda pair: (-len(pair[1]), pair[0]),
    )
    for japanese, entries in ranked[:12]:
        variants = collections.Counter(entry.item.translation for entry in entries)
        summary.append(f"- `{japanese}` — {len(entries)} 行，{len(variants)} 种译法\n")
        for translation, count in variants.most_common(3):
            summary.append(f"  - {count}× {translation}\n")

    summary.append("\n## High-severity samples\n\n")
    high = [finding for finding in findings if finding.severity in ("hard", "high")]
    high.sort(key=lambda finding: severity_order[finding.severity])
    for finding in high[:30]:
        item = finding.item
        summary.append(
            f"- L{item.line} `{item.key}` [{finding.category}/{finding.rule}] "
            f"{finding.note} :: {item.translation[:80]}\n"
        )

    (out_dir / "summary.md").write_text("".join(summary), encoding="utf-8")


def write_h_scenes(items: list[Item], out_dir: Path) -> None:
    by_script: dict[int | None, list[Item]] = collections.defaultdict(list)
    total_by_script = collections.Counter(item.script_id for item in items)
    for item in items:
        if H_TERMS.search(item.translation):
            by_script[item.script_id].append(item)

    rows: list[tuple] = []
    for script_id, group in by_script.items():
        if len(group) < 5:
            continue
        speakers = collections.Counter(item.speaker for item in group if item.speaker)
        rows.append(
            (
                len(group),
                script_id,
                total_by_script[script_id],
                group[0].line,
                group[-1].line,
                "、".join(f"{name}×{count}" for name, count in speakers.most_common(4)),
                group[0].translation[:60].replace("\t", " "),
            )
        )
    rows.sort(reverse=True)

    path = out_dir / "h_scenes.tsv"
    with path.open("w", encoding="utf-8") as handle:
        handle.write("h_lines\tscript_id\ttotal_lines\tfirst_line\tlast_line\tspeakers\tsample\n")
        for row in rows:
            handle.write("\t".join(str(value) for value in row) + "\n")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default=str(DEFAULT_OUT), help="report directory")
    parser.add_argument("--category", action="append", help="only write these categories")
    parser.add_argument("--top", type=int, default=5, help="examples printed per category")
    parser.add_argument("--strict", action="store_true", help="exit 1 if hard findings exist")
    args = parser.parse_args()

    if not TEXT_PATH.exists():
        print(f"missing {TEXT_PATH}", file=sys.stderr)
        return 2
    if not SEG_DIR.exists():
        print(f"warning: missing {SEG_DIR}; source checks will be skipped", file=sys.stderr)

    items = build_items()
    findings = all_findings(items)
    if args.category:
        selected = set(args.category)
        findings = [finding for finding in findings if finding.category in selected]

    out_dir = Path(args.out)
    write_reports(findings, out_dir, len(items))
    write_h_scenes(items, out_dir)

    grouped: dict[str, list[Finding]] = collections.defaultdict(list)
    for finding in findings:
        grouped[finding.category].append(finding)

    print(f"items: {len(items)}")
    for category in sorted(grouped):
        counts = collections.Counter(finding.severity for finding in grouped[category])
        print(
            f"{category:14s} total={len(grouped[category]):5d} "
            f"hard={counts['hard']:3d} high={counts['high']:4d} "
            f"medium={counts['medium']:5d} low={counts['low']:5d}"
        )
        for finding in grouped[category][: args.top]:
            item = finding.item
            print(
                f"  L{item.line} {finding.rule} {finding.note} :: {item.translation[:70]}"
            )
    print(f"wrote {out_dir / 'summary.md'}")

    if args.strict and any(finding.severity == "hard" for finding in findings):
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
