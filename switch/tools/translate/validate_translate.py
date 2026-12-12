#!/usr/bin/env python3

import argparse
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib

BRACKET_PAIRS = (
    ("【", "】"),
    ("「", "」"),
    ("『", "』"),
    ("（", "）"),
    ("(", ")"),
    ("“", "”"),
)


def load_json(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def bracket_pair(text):
    for left, right in BRACKET_PAIRS:
        if len(text) >= len(left) + len(right) and text.startswith(left) and text.endswith(right):
            return left, right
    return None


def extract_meta_marks(meta):
    raw_marks = meta.get("character_marks") if isinstance(meta, dict) else None
    if not isinstance(raw_marks, list):
        return []
    marks = []
    seen = set()
    for item in raw_marks:
        mark = item.get("mark") if isinstance(item, dict) else None
        if isinstance(mark, str) and mark and mark not in seen:
            seen.add(mark)
            marks.append(mark)
    return marks


def extract_two_part_separator(pipeline):
    sep = pipeline.get("two_part_separator")
    if isinstance(sep, str) and sep:
        return sep
    two_part = pipeline.get("two_part")
    if isinstance(two_part, str) and two_part:
        return two_part
    if isinstance(two_part, dict):
        nested = two_part.get("separator")
        if isinstance(nested, str) and nested:
            return nested
    return ""


def load_profile(overrides=None):
    metadata = load_json(os.path.join(lib.TRANSLATE_DIR, "metadata.json"))
    meta = metadata.get("meta") if isinstance(metadata.get("meta"), dict) else {}
    raw_pipeline = meta.get("text_pipeline")
    if not isinstance(raw_pipeline, dict):
        raw_pipeline = metadata.get("text_pipeline")
    pipeline = dict(raw_pipeline) if isinstance(raw_pipeline, dict) else {}

    meta_marks = extract_meta_marks(meta)
    overrides = overrides or {}

    cli_marks = [mark for mark in overrides.get("marks", []) if mark]
    if cli_marks:
        marks = cli_marks
    else:
        raw_marks = pipeline.get("marks")
        marks = [mark for mark in raw_marks if isinstance(mark, str) and mark] if isinstance(raw_marks, list) else []
        if not marks:
            marks = list(meta_marks)
    pipeline["marks"] = marks

    cli_source_marks = [mark for mark in overrides.get("source_marks", []) if mark]
    if cli_source_marks:
        source_marks = cli_source_marks
    else:
        raw_source_marks = pipeline.get("source_marks")
        source_marks = (
            [mark for mark in raw_source_marks if isinstance(mark, str) and mark]
            if isinstance(raw_source_marks, list)
            else []
        )
        if not source_marks:
            source_marks = list(meta_marks) if meta_marks else list(marks)
    pipeline["source_marks"] = source_marks

    raw_ruby = pipeline.get("ruby") if isinstance(pipeline.get("ruby"), dict) else {}
    ruby_open = overrides["ruby_open"] if overrides.get("ruby_open") is not None else (raw_ruby.get("open") or "")
    ruby_mid = overrides["ruby_mid"] if overrides.get("ruby_mid") is not None else (raw_ruby.get("mid") or "")
    ruby_close = overrides["ruby_close"] if overrides.get("ruby_close") is not None else (raw_ruby.get("close") or "")
    pipeline["ruby"] = {"open": ruby_open, "mid": ruby_mid, "close": ruby_close}

    two_part_override = overrides.get("two_part_separator")
    pipeline["two_part_separator"] = (
        two_part_override if two_part_override is not None else extract_two_part_separator(pipeline)
    )

    return metadata, pipeline


def source_string(row, *names):
    for name in names:
        value = row.get(name)
        if isinstance(value, str) and value:
            return value
    return ""


def build_match_entries(characters, jp_characters, source_marks):
    if not source_marks:
        return []
    jp_by_key = {row.get("key"): row for row in jp_characters}
    entries = []
    for row in characters:
        key = row.get("key")
        jp = jp_by_key.get(key, {})
        source = source_string(row, "match", "display") or source_string(jp, "match", "display")
        if not source:
            continue
        target = source_string(row, "match_translation", "display_translation") or source
        entries.append((source, target))
    entries.sort(key=lambda pair: len(pair[0]), reverse=True)
    marks = tuple(sorted(source_marks, key=len, reverse=True))
    return [(source, target, mark, source + mark)
            for source, target in entries for mark in marks]


def find_prefix(source, entries):
    for source_match, target_match, _mark, prefix in entries:
        if source.startswith(prefix):
            return source_match, target_match, prefix
    return None


def check_characters(characters, profile, issues):
    separator = profile.get("two_part_separator") or ""
    for row in characters:
        key = row.get("key", "<character>")
        source = source_string(row, "match", "display")
        target = source_string(row, "match_translation", "display_translation")
        name_source = source_string(row, "name")
        name_target = source_string(row, "name_translation")
        pair = bracket_pair(source) if source else None
        if pair and target and not (target.startswith(pair[0]) and target.endswith(pair[1])):
            issues.append(("hard", key, "bracket_pair",
                           f"{source!r} 的匹配串未保留括号 {pair[0]}{pair[1]}"))
        if separator and source and separator in source and target:
            if separator not in target:
                issues.append(("hard", key, "two_part_separator",
                               f"{source!r} 的匹配串丢失分隔符 {separator!r}"))
            else:
                src_left, src_right = source.rsplit(separator, 1)
                tgt_left, tgt_right = target.rsplit(separator, 1)
                if not tgt_left.strip() or not tgt_right.strip():
                    issues.append(("hard", key, "two_part_separator",
                                   f"{target!r} 的两段匹配串左右段不能为空"))
                elif src_left and src_right and name_source == src_left and name_target and name_target != tgt_left:
                    issues.append(("hard", key, "two_part_name_mismatch",
                                   f"名牌 {name_target!r} 与两段匹配串左段 {tgt_left!r} 不一致"))
        if name_source and not name_target:
            issues.append(("medium", key, "empty_name_translation",
                           "名牌显示串未翻译; 将保留原文"))


def check_text(entries, jp_text, profile, match_entries, issues):
    marks = tuple(profile.get("marks") or ())
    source_marks = tuple(sorted(profile.get("source_marks") or (), key=len, reverse=True))
    ruby = profile.get("ruby") or {}
    ruby_policy = profile.get("ruby_policy", "preserve")
    ruby_open = ruby.get("open") or ""
    ruby_close = ruby.get("close") or ""
    ruby_mid = ruby.get("mid") or ""
    check_ruby = bool(ruby_open and ruby_close)
    ruby_span = re.compile(re.escape(ruby_open) + r"(.*?)" + re.escape(ruby_close)) if check_ruby else None
    checked = 0

    for row in entries:
        if row.get("source") != "word":
            continue
        key = row.get("key", "<text>")
        source = jp_text.get(key, "")
        translation = row.get("translation", "")
        hit = find_prefix(source, match_entries) if marks and match_entries else None
        if hit:
            source_match, target_match, source_prefix = hit
            checked += 1
            expected = [target_match + mark for mark in marks]
            if any(translation.startswith(prefix) for prefix in expected):
                pass
            elif not translation.strip():
                severity = "hard" if target_match != source_match else "medium"
                issues.append((severity, key, "speaker_prefix",
                               f"匹配串 {source_prefix!r} 已译为 {target_match!r}, 但此行未翻译"))
            elif any(translation.startswith(source_match + mark) for mark in source_marks):
                issues.append(("hard", key, "speaker_prefix",
                               f"译文仍使用源匹配串 {source_match!r}; 应为 {target_match!r}"))
            elif any(translation.startswith(target_match + mark) for mark in source_marks):
                issues.append(("hard", key, "recognition_mark",
                               f"译文识别记号不在 profile marks {list(marks)!r} 中"))
            elif translation.startswith(target_match):
                issues.append(("hard", key, "speaker_prefix",
                               f"译文含匹配串 {target_match!r} 但没有识别记号; 名牌不会被识别"))
            else:
                issues.append(("hard", key, "speaker_prefix_omitted",
                               f"日文行有说话人前缀 {source_prefix!r}; 译文前缀与 {target_match!r} 不一致"))

        if check_ruby and (ruby_open in translation or ruby_close in translation):
            if ruby_policy == "drop":
                issues.append(("hard", key, "ruby_policy",
                               f"ruby_policy=drop, 但译文含 {ruby_open!r}/{ruby_close!r}"))
            elif ruby_policy == "preserve":
                source_spans = ruby_span.findall(source)
                target_spans = ruby_span.findall(translation)
                if len(source_spans) != len(target_spans):
                    issues.append(("hard", key, "ruby_count",
                                   f"ruby 数量 {len(source_spans)} -> {len(target_spans)}"))
                elif ruby_mid:
                    for index, (before, after) in enumerate(zip(source_spans, target_spans), 1):
                        if ruby_mid in before and ruby_mid not in after:
                            issues.append(("hard", key, "ruby_separator",
                                           f"ruby {index} 丢失分隔符 {ruby_mid!r}"))
    return checked


def check_marks(literals, profile, issues):
    mark_map = profile.get("mark_map") or {}
    mark_sites = profile.get("mark_sites") or {}
    by_key = {row.get("key"): row for row in literals}
    for key, source_mark in mark_sites.items():
        row = by_key.get(key)
        if row is None:
            issues.append(("hard", key, "mark_registration", "注册点缺少对应 literal 条目"))
            continue
        expected = mark_map.get(source_mark, source_mark)
        actual = row.get("translation", "")
        if actual and actual != expected:
            issues.append(("hard", key, "mark_registration",
                           f"识别记号 {source_mark!r} 应写为 {expected!r}, 实际 {actual!r}"))


def validate(overrides=None):
    metadata, profile = load_profile(overrides)
    schema = metadata.get("schema")
    if schema not in ("yuris-translate-1", "yuris-translate-2"):
        raise ValueError(f"schema must be yuris-translate-1/2, got {schema!r}")

    issues = []
    if not profile.get("marks") or not profile.get("source_marks"):
        issues.append((
            "medium",
            "text_pipeline",
            "marks",
            "no text_pipeline.marks / character_marks / --mark: speaker-prefix checks are skipped",
        ))
    characters = lib.load_jsonl(lib.group_path("characters"))
    jp_characters = lib.load_jsonl(lib.group_path("characters", ".jp"))
    literals = lib.load_jsonl(lib.group_path("literals"))
    entries = lib.load_text_entries()
    jp_text = lib.load_text_jp()

    check_characters(characters, profile, issues)
    check_marks(literals, profile, issues)
    match_entries = build_match_entries(characters, jp_characters, profile.get("source_marks") or ())
    checked = check_text(entries, jp_text, profile, match_entries, issues)
    return issues, checked, profile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--strict", action="store_true", help="treat warnings as failures")
    parser.add_argument(
        "--mark",
        action="append",
        default=[],
        help="recognition mark appended to a translated match string; repeatable",
    )
    parser.add_argument(
        "--source-mark",
        action="append",
        default=[],
        help="recognition mark appended to a source match string; repeatable",
    )
    parser.add_argument("--ruby-open", default=None, help="override profile ruby opening marker")
    parser.add_argument("--ruby-mid", default=None, help="override profile ruby middle separator")
    parser.add_argument("--ruby-close", default=None, help="override profile ruby closing marker")
    parser.add_argument("--two-part-separator", default=None, help="override profile two-part separator")
    args = parser.parse_args()
    overrides = {
        "marks": args.mark,
        "source_marks": args.source_mark,
        "ruby_open": args.ruby_open,
        "ruby_mid": args.ruby_mid,
        "ruby_close": args.ruby_close,
        "two_part_separator": args.two_part_separator,
    }
    try:
        issues, checked, profile = validate(overrides)
    except (OSError, ValueError) as error:
        print(f"ERROR {error}", file=sys.stderr)
        return 2

    counts = {"hard": 0, "medium": 0}
    for severity, _key, _rule, _detail in issues:
        counts[severity] = counts.get(severity, 0) + 1
    print(f"profile schema={profile.get('name_api')!r} marks={profile.get('marks')!r} "
          f"ruby_policy={profile.get('ruby_policy')!r}")
    print(f"speaker lines checked={checked} hard={counts['hard']} medium={counts['medium']}")
    for severity, key, rule, detail in issues[:30]:
        print(f"  {severity} {key} {rule}: {detail}")
    if len(issues) > 30:
        print(f"  ... {len(issues) - 30} more")

    failed = counts["hard"] > 0 or (args.strict and counts["medium"] > 0)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
