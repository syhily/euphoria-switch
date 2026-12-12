#!/usr/bin/env python3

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


def load_mark_profile():
    path = os.path.join(TRANSLATE_DIR, "metadata.json")
    with open(path, encoding="utf-8") as f:
        metadata = json.load(f)
    meta = metadata.get("meta") if isinstance(metadata.get("meta"), dict) else {}
    profile = meta.get("text_pipeline")
    if not isinstance(profile, dict):
        profile = metadata.get("text_pipeline")
    if not isinstance(profile, dict):
        raise ValueError("metadata.json lacks meta.text_pipeline")
    marks = [mark for mark in (profile.get("marks") or []) if isinstance(mark, str) and mark]
    if not marks:
        raise ValueError("text_pipeline.marks is empty")
    raw_map = profile.get("mark_map")
    if isinstance(raw_map, dict) and raw_map:
        mapping = {k: v for k, v in raw_map.items() if isinstance(k, str) and k and isinstance(v, str) and v}
    else:
        source_marks = [mark for mark in (profile.get("source_marks") or []) if isinstance(mark, str) and mark]
        if not source_marks:
            raw_meta_marks = meta.get("character_marks") if isinstance(meta, dict) else []
            source_marks = [
                item.get("mark")
                for item in (raw_meta_marks or [])
                if isinstance(item, dict) and isinstance(item.get("mark"), str) and item.get("mark")
            ]
        if not source_marks:
            raise ValueError("text_pipeline lacks mark_map and source_marks")
        mapping = {mark: marks[0] for mark in source_marks}
    separator = profile.get("two_part_separator") or ""
    if not separator:
        two_part = profile.get("two_part")
        if isinstance(two_part, str):
            separator = two_part
        elif isinstance(two_part, dict):
            separator = two_part.get("separator") or ""
    return mapping, marks, separator, profile


MANUAL_OVERRIDE = {
    16: ("小小的合欢／小合欢", "小小的合欢"),
    17: ("两个合欢", "两个合欢"),
    31: ("沙袋／凛音", "沙袋"),
    70: ("黑西装／菜月", "黑西装"),
    137: ("对讲机里的声音／合欢", "对讲机里的声音"),
    142: ("隔壁班的少女／凛音", "隔壁班的少女"),
}

REG_RE = re.compile(
    r"^pc=\s*(\d+) GOSUB \[\"(es\.CHAR\.NAME(?:\.MARK\.SET)?)\", (.+)\]$"
)
ARG_RE = re.compile(r'"((?:[^"\\]|\\.)*)"')
DASH_RUN_RE = re.compile("[\u2010\u2012\u2013\u2014\u2015\u2500]+")

PANGU_L = re.compile(r"([\u4e00-\u9fff])([A-Za-z0-9])")
PANGU_R = re.compile(r"([A-Za-z0-9])([\u4e00-\u9fff])")


def normalize(text):
    text = lib.FW_ALNUM_RE.sub(
        lambda m: unicodedata.normalize("NFKC", m.group(0)), text
    )
    text = DASH_RUN_RE.sub("——", text)
    text = PANGU_L.sub(r"\1 \2", text)
    text = PANGU_R.sub(r"\1 \2", text)
    return text.strip()


def parse_export_json(path, profile):
    with open(path, encoding="utf-8") as f:
        doc = json.load(f)
    mark_sites = profile.get("mark_sites") or {}
    marks = []
    for key, source_mark in mark_sites.items():
        match = re.match(r"^literal:s\d+:pc(\d+):", key)
        if match:
            marks.append((int(match.group(1)), source_mark))
    if not marks:
        meta = doc.get("meta") if isinstance(doc.get("meta"), dict) else {}
        for index, item in enumerate(meta.get("character_marks") or []):
            if isinstance(item, dict) and isinstance(item.get("mark"), str) and item.get("mark"):
                marks.append((index, item["mark"]))
    chars = {}
    for row in doc.get("characters") or []:
        pc = row.get("pc")
        if pc is None:
            continue
        chars[int(pc)] = [row.get("match", ""), row.get("name", "")]
    return sorted(marks), chars


def parse_registrations(path, profile):
    if path.endswith(".json"):
        return parse_export_json(path, profile)
    marks, chars = [], {}
    with open(path, encoding="utf-8") as f:
        for line in f:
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
    ap.add_argument("--export", default=None, help="translate.json exported by yu-export --text-profile")
    ap.add_argument("--registrations", default=DEFAULT_REG)
    ap.add_argument("--apply", action="store_true")
    opts = ap.parse_args()

    mapping, target_marks, separator, profile = load_mark_profile()
    source_path = opts.export or opts.registrations
    marks, reg = parse_registrations(source_path, profile)
    if not reg:
        sys.exit(f"注册表为空: {source_path}")
    human = load_human()

    char_rows = load_jsonl(os.path.join(CHAR_DIR, "characters.jsonl"))
    by_pc = {row["pc"]: row for row in char_rows if "pc" in row}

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
        if separator and separator in jp_match:
            approved = MANUAL_OVERRIDE.get(pc) or human.get(pc)
            if approved is None:
                stats["missing_human"].append((pc, jp_match))
                continue
            match, name = approved
            stats["human_used"] += 1
            if separator not in match:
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
        known = {
            (r.get("pc"), r.get("window"), r.get("segment"))
            for r in new_lit_rows
            if r.get("script_id") == 121
        }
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

    jp_map = lib.load_text_jp()
    source_marks = sorted(mapping, key=len, reverse=True)
    source_alt = "|".join(re.escape(mark) for mark in source_marks)
    target_chars = "".join(re.escape(mark) for mark in target_marks)
    target_alt = "|".join(re.escape(mark) for mark in target_marks)
    sep_escaped = re.escape(separator) if separator else ""
    JP_TAG_RE = (
        re.compile(r"^(.{1,32})" + sep_escaped + r"(.{1,32})(" + source_alt + r")")
        if separator
        else None
    )
    CN_PREFIX_RE = re.compile(
        r"^([^" + target_chars + r"]{1,40})(" + target_alt + r")"
    )
    SPEAKER_RE = re.compile(r"^([^" + target_chars + r"]{1,40})(?:" + source_alt + r")")
    dialogue_mark = mapping.get("「", target_marks[0])
    match_to_pc = {}
    for pc, values in reg.items():
        match_to_pc.setdefault(values[0], pc)
    override_by_jp = {}
    for ovr_pc in MANUAL_OVERRIDE:
        if ovr_pc in reg:
            override_by_jp[reg[ovr_pc][0]] = ovr_pc
    scene_stats = {"rewritten": 0, "already": 0, "skipped": []}
    scenes_dir = lib.SCENES_DIR
    for name in sorted(os.listdir(scenes_dir)):
        if not name.endswith(".jsonl") or name.endswith((".jp.jsonl", ".human.jsonl")):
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
            pc = None
            scene_mark = dialogue_mark
            m = JP_TAG_RE.match(j) if JP_TAG_RE else None
            if m:
                pc = match_to_pc.get(m.group(0)[:-len(m.group(3))])
                scene_mark = mapping.get(m.group(3), dialogue_mark)
            ovr_pc = override_by_jp.get(speaker.group(1))
            if ovr_pc is not None:
                pc = ovr_pc
            if pc is None:
                continue
            entry = next(r for r in new_char_rows if r["pc"] == pc)
            want = entry["match_translation"] + scene_mark
            t = row.get("translation", "")
            pm = CN_PREFIX_RE.match(t)
            if not pm:
                scene_stats["skipped"].append((row["key"], f"译文无 {dialogue_mark} 前缀"))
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
