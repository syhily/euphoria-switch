#!/usr/bin/env python3
"""true_name_apply: 把翻译数据升级到官方两段式名签 + 识别记号约定。

前置:先导出注册表(组下标 = 运行时 pc,与 characters[] 坐标同口径):
    cargo run -q -p yu-engine --example charname_probe -- game > target/translate/charname_probe.txt

动作(--apply 落盘,默认 dry-run 打印统计):
1. characters.jsonl —— **只改 JP 匹配串带 `／` 的两段式注册**,其余条目不动:
   match_translation = `显示名／真名`(匹配串,台词前缀 = 匹配串 + 记号),
   name_translation    = 左段(显示串,画进名牌/回放;真名策略开启时由引擎取右段)。
   两段式的中译以 characters.human.jsonl(人工审定表)为准:
   human.match / human.name 就是审定后的 arg0 / arg1;缺项才回退
   MT 左段 + MANUAL 映射。全角英数转半角、横线串折叠为 ——(语料契约)。
2. literals.jsonl:s121 的 MARK.SET(pc0..2)记号串按 metadata 的
   `text_pipeline.mark_map` 改写(当前 `「/『 → ：`、`（ → （`),
   匹配译文 `名字：“…”` 前缀);清空 pc>=3 的旧名签段改写(与 characters[] 冲突)。
3. scenes/*.jsonl:日文原文带 `A／B「` 两段前缀的行,译文前缀整体改写为
   注册表的两段式匹配串(左段以审定表为准,修正译者用词偏差);
   单段话者的行一律不动。缺失注册/译文的行跳过并在报告里列出。

用法: python3 switch/tools/translate/true_name_apply.py [--registrations PATH] [--apply]
"""

import argparse
import json
import os
import re
import sys
import unicodedata

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib

TRANSLATE_DIR = lib.TRANSLATE_DIR
CHAR_DIR = os.path.join(TRANSLATE_DIR, "characters")
DEFAULT_REG = os.path.join(lib.REPO_ROOT, "target", "translate", "charname_probe.txt")

# 人工裁定覆盖(2026-12-11,用户逐条确认;优先级高于 characters.human.jsonl):
# pc → (审定的 arg0 匹配串, 审定的 arg1 显示串)。
def load_mark_profile():
    """从 metadata.json 读取识别记号映射,返回 (source->target, 目标记号列表)。"""
    path = os.path.join(TRANSLATE_DIR, "metadata.json")
    with open(path, encoding="utf-8") as f:
        profile = json.load(f).get("text_pipeline", {})
    marks = profile.get("marks") or ["："]
    mapping = profile.get("mark_map") or {
        mark: marks[0] for mark in profile.get("source_marks") or ["「", "『", "（"]
    }
    return mapping, marks


MANUAL_OVERRIDE = {
    31: ("沙袋／凛音", "沙袋"),
    70: ("黑西装／菜月", "黑西装"),
    137: ("对讲机里的声音／合欢", "对讲机里的声音"),
    142: ("隔壁班的少女／凛音", "隔壁班的少女"),
    17: ("第二个合欢", "第二个合欢"),
}

REG_RE = re.compile(
    r"^pc=\s*(\d+) GOSUB \[\"(es\.CHAR\.NAME(?:\.MARK\.SET)?)\", (.+)\]$"
)
ARG_RE = re.compile(r'"((?:[^"\\]|\\.)*)"')
DASH_RUN_RE = re.compile("[\u2010\u2012\u2013\u2014\u2015\u2500]+")


PANGU_L = re.compile(r"([\u4e00-\u9fff])([A-Za-z0-9])")
PANGU_R = re.compile(r"([A-Za-z0-9])([\u4e00-\u9fff])")


def normalize(text):
    """语料契约:全角英数/＆ → 半角,横线串折叠为 ——,CJK↔拉丁边界补
    盘古之白(研究员Ａ → 研究员 A)。"""
    text = lib.FW_ALNUM_RE.sub(
        lambda m: unicodedata.normalize("NFKC", m.group(0)), text
    )
    text = DASH_RUN_RE.sub("——", text)
    text = PANGU_L.sub(r"\1 \2", text)
    text = PANGU_R.sub(r"\1 \2", text)
    return text.strip()


def parse_registrations(path):
    marks, chars = [], {}
    for line in open(path, encoding="utf-8"):
        m = REG_RE.match(line.strip())
        if not m:
            continue
        pc, kind, args = int(m.group(1)), m.group(2), m.group(3)
        values = ARG_RE.findall(args)
        if kind == "es.CHAR.NAME.MARK.SET":
            marks.append((pc, values[0]))
        else:
            chars[pc] = values
    return marks, chars


def load_jsonl(path):
    with open(path, encoding="utf-8") as f:
        return [json.loads(line) for line in f if line.strip()]


def write_jsonl(path, rows):
    with open(path, "w", encoding="utf-8") as f:
        for row in rows:
            f.write(json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n")


def load_human():
    """pc → (审定的 arg0 匹配串, 审定的 arg1 显示串);无 human 覆盖时 None。"""
    path = os.path.join(CHAR_DIR, "characters.human.jsonl")
    if not os.path.exists(path):
        return {}
    out = {}
    for row in load_jsonl(path):
        match = row.get("match", "").strip()
        name = row.get("name", "").strip()
        if match and name:
            out[row["pc"]] = (normalize(match), normalize(name))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--registrations", default=DEFAULT_REG)
    ap.add_argument("--apply", action="store_true")
    opts = ap.parse_args()

    mapping, target_marks = load_mark_profile()
    marks, reg = parse_registrations(opts.registrations)
    if not reg:
        sys.exit(f"注册表为空:先导出 {DEFAULT_REG}")
    human = load_human()

    char_rows = load_jsonl(os.path.join(CHAR_DIR, "characters.jsonl"))
    by_pc = {row["pc"]: row for row in char_rows if "pc" in row}

    # 1) characters.jsonl:两段式注册以 human 审定值为准,其余不动。
    new_char_rows = []
    stats = {
        "two_segment": 0,
        "single": 0,
        "missing_human": [],
        "missing_true": [],
        "human_used": 0,
    }
    for pc in sorted(reg):
        jp_match, jp_display = reg[pc][0], reg[pc][1]
        existing = by_pc.get(pc, {})
        key = existing.get(
            "key",
            f"character:base:data\\script\\userdefine\\キャラ名定義.txt:{pc - 3}",
        )
        codec = existing.get("codec", "cp932")
        variant = existing.get("variant", "base")
        index = existing.get("index", pc - 3)
        if "／" in jp_match:
            left_jp, true_jp = jp_match.split("／", 1)
            approved = MANUAL_OVERRIDE.get(pc) or human.get(pc)
            if approved is None:
                stats["missing_human"].append((pc, jp_match))
                continue
            match, name = approved
            stats["human_used"] += 1
            if "／" not in match:
                stats["missing_true"].append((pc, jp_match))
                continue
            stats["two_segment"] += 1
        else:
            approved = MANUAL_OVERRIDE.get(pc)
            if approved:
                match, name = (normalize(v) for v in approved)
            else:
                cn = normalize(
                    existing.get("match_translation", "").strip() or jp_match
                )
                match = cn
                name = cn
            stats["single"] += 1
        new_char_rows.append(
            {
                "codec": codec,
                "match": jp_match,
                "match_translation": match,
                "key": key,
                "name": jp_display,
                "name_translation": name,
                "pc": pc,
                "script_id": 121,
                "variant": variant,
                "index": index,
            }
        )

    # 2) literals.jsonl:s121 段与 characters[] 同步填充(双写一致:
    #    literals 在命令缓存构建期改写,调用点替换在求值期再覆盖一次,
    #    两者值相同;记号调用点按 profile 的 mark_map 映射)。
    #    窗口映射:w1:s0 = arg0 匹配串,w2:s0 = arg1 显示串。
    lit_path = os.path.join(TRANSLATE_DIR, "literals", "literals.jsonl")
    lit_rows = load_jsonl(lit_path)
    new_lit_rows = []
    mark_target = {pc: mapping.get(source, target_marks[0]) for pc, source in marks}
    mark_set = set(mark_target)
    char_by_pc = {row["pc"]: row for row in new_char_rows}
    unfilled = []
    for row in lit_rows:
        if row.get("script_id") == 121:
            pc = row.get("pc")
            if pc in mark_set:
                row = dict(row, translation=mark_target[pc])
                new_lit_rows.append(row)
                continue
            entry = char_by_pc.get(pc)
            if entry is None:
                unfilled.append(row.get("key"))
                new_lit_rows.append(row)
                continue
            if row.get("window") == 1 and row.get("segment") == 0:
                row = dict(row, translation=entry["match_translation"])
            elif row.get("window") == 2 and row.get("segment") == 0:
                row = dict(row, translation=entry["name_translation"])
            new_lit_rows.append(row)
            continue
        new_lit_rows.append(row)
    for pc, _old in marks:
        known = {(r.get("pc"), r.get("window"), r.get("segment"))
                 for r in new_lit_rows if r.get("script_id") == 121}
        if (pc, 1, 0) not in known:
            new_lit_rows.append(
                {
                    "codec": "cp932",
                    "key": f"literal:s121:pc{pc}:w1:s0",
                    "pc": pc,
                    "script_id": 121,
                    "segment": 0,
                    "translation": mark_target[pc],
                    "window": 1,
                }
            )
    if unfilled:
        print(f"literals: {len(unfilled)} 条无注册对应,保持原样")

    # 3) scenes:两段式话者的行,前缀整体改写为注册匹配串;单段不动。
    jp_map = lib.load_text_jp()
    source_marks = sorted(mapping, key=len, reverse=True)
    source_alt = "|".join(re.escape(mark) for mark in source_marks)
    target_chars = "".join(re.escape(mark) for mark in target_marks)
    target_alt = "|".join(re.escape(mark) for mark in target_marks)
    JP_TAG_RE = re.compile(
        r"^(.{1,32})／(.{1,32})(" + source_alt + r")"
    )
    CN_PREFIX_RE = re.compile(
        r"^([^" + target_chars + r"]{1,40})(" + target_alt + r")"
    )
    SPEAKER_RE = re.compile(r"^([^" + target_chars + r"]{1,40})(?:" + source_alt + r")")
    dialogue_mark = mapping.get("「", target_marks[0])
    match_to_pc = {}
    for pc, values in reg.items():
        match_to_pc.setdefault(values[0], pc)
    # 人工裁定条目:其 JP 话者的行也按裁定显示串改写(覆盖单段注册,
    # 如 ふたりの合歓 → 第二个合欢)。
    override_by_jp = {}
    for ovr_pc in MANUAL_OVERRIDE:
        if ovr_pc in reg:
            override_by_jp[reg[ovr_pc][0]] = ovr_pc
    scene_stats = {"rewritten": 0, "already": 0, "skipped": []}
    scenes_dir = lib.SCENES_DIR
    for name in sorted(os.listdir(scenes_dir)):
        if not name.endswith(".jsonl") or name.endswith(
            (".jp.jsonl", ".human.jsonl")
        ):
            continue
        rows = load_jsonl(os.path.join(scenes_dir, name))
        changed = False
        for row in rows:
            if row.get("source") != "word":
                continue
            j = jp_map.get(row.get("key", ""), "")
            speaker = SPEAKER_RE.match(j)
            if not speaker:
                continue
            # 两段式:JP `A／B「` → 注册匹配串;人工裁定条目(含单段注册,
            # 如 ふたりの合歓 → 第二个合欢)以裁定显示串为准。
            pc = None
            scene_mark = dialogue_mark
            m = JP_TAG_RE.match(j)
            if m:
                pc = match_to_pc.get(m.group(0)[:-len(m.group(3))])
                scene_mark = mapping.get(m.group(3), dialogue_mark)
            ovr_pc = override_by_jp.get(speaker.group(1))
            if ovr_pc is not None:
                pc = ovr_pc
            if pc is None:
                continue  # 单段且无裁定:不动(既有约定)
            entry = next(r for r in new_char_rows if r["pc"] == pc)
            want = entry["match_translation"] + scene_mark
            t = row.get("translation", "")
            pm = CN_PREFIX_RE.match(t)
            if not pm:
                scene_stats["skipped"].append(
                    (row["key"], f"译文无 {dialogue_mark} 前缀")
                )
                continue
            if pm.group(1) + pm.group(2) == want:
                scene_stats["already"] += 1
                continue
            row["translation"] = want + t[pm.end():]
            scene_stats["rewritten"] += 1
            changed = True
        if changed and opts.apply:
            write_jsonl(os.path.join(scenes_dir, name), rows)

    print(
        f"characters: two_segment={stats['two_segment']}(human={stats['human_used']}) "
        f"single={stats['single']}(不动) missing_human={len(stats['missing_human'])}"
    )
    for pc, jp in stats["missing_human"][:10]:
        print(f"  missing_human pc={pc} {jp}")
    print(
        f"scenes: rewritten={scene_stats['rewritten']} already={scene_stats['already']} "
        f"skipped={len(scene_stats['skipped'])}"
    )
    for key, why in scene_stats["skipped"][:10]:
        print(f"  skipped {key}: {why}")
    print(
        f"marks: {[m for _, m in sorted(marks)]} -> "
        f"{[mark_target[pc] for pc, _ in sorted(marks)]}"
    )

    if opts.apply:
        write_jsonl(os.path.join(CHAR_DIR, "characters.jsonl"), new_char_rows)
        write_jsonl(lit_path, new_lit_rows)
        print("APPLIED")
    else:
        print("dry-run;--apply 落盘")


if __name__ == "__main__":
    main()
