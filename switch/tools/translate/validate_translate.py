#!/usr/bin/env python3
"""Validate translated text against a per-game text pipeline profile.

The profile lives in switch/assets/translate/metadata.json. It describes the
game's name API, recognition marks, ruby markers and two-part separator. The
runtime stays generic; this tool owns the game-specific checks.

Usage: python3 switch/tools/translate/validate_translate.py
"""

import argparse
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib

DEFAULT_PROFILE = {
    "mark_api": "es.CHAR.NAME.MARK.SET",
    "marks": ["："],
    "name_api": "es.CHAR.NAME",
    "ruby": {"open": "≪", "mid": "／", "close": "≫"},
    "ruby_policy": "drop",
    "source_marks": ["「", "『", "（"],
    "two_part_separator": "／",
}


def load_json(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def load_profile():
    metadata = load_json(os.path.join(lib.TRANSLATE_DIR, "metadata.json"))
    profile = dict(DEFAULT_PROFILE)
    profile.update(metadata.get("text_pipeline") or {})
    ruby = dict(DEFAULT_PROFILE["ruby"])
    ruby.update(profile.get("ruby") or {})
    profile["ruby"] = ruby
    return metadata, profile


def source_string(row, *names):
    for name in names:
        value = row.get(name)
        if isinstance(value, str) and value:
            return value
    return ""


def build_match_entries(characters, jp_characters, source_marks):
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
    separator = profile.get("two_part_separator", "／")
    for row in characters:
        key = row.get("key", "<character>")
        source = source_string(row, "match", "display")
        target = source_string(row, "match_translation", "display_translation")
        if source and separator in source and target and separator not in target:
            issues.append(("hard", key, "two_part_separator",
                           f"{source!r} 的匹配串丢失分隔符 {separator!r}"))
        name_source = source_string(row, "name")
        name_target = source_string(row, "name_translation")
        if name_source and not name_target:
            issues.append(("medium", key, "empty_name_translation",
                           "名牌显示串未翻译; 将保留原文"))


def check_text(entries, jp_text, profile, match_entries, issues):
    marks = tuple(profile.get("marks") or DEFAULT_PROFILE["marks"])
    source_marks = tuple(sorted(profile.get("source_marks") or DEFAULT_PROFILE["source_marks"],
                                key=len, reverse=True))
    separator = profile.get("two_part_separator", "／")
    ruby = profile["ruby"]
    ruby_policy = profile.get("ruby_policy", "preserve")
    ruby_open = ruby.get("open", "≪")
    ruby_close = ruby.get("close", "≫")
    ruby_mid = ruby.get("mid", "／")
    ruby_span = re.compile(re.escape(ruby_open) + r"(.*?)" + re.escape(ruby_close))
    checked = 0

    for row in entries:
        if row.get("source") != "word":
            continue
        key = row.get("key", "<text>")
        source = jp_text.get(key, "")
        translation = row.get("translation", "")
        hit = find_prefix(source, match_entries)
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
                issues.append(("medium", key, "speaker_prefix",
                               f"译文含匹配串 {target_match!r} 但没有识别记号; 名牌不会被识别"))
            else:
                issues.append(("medium", key, "speaker_prefix_omitted",
                               f"日文行有说话人前缀 {source_prefix!r}; 译文未保留"))

        if ruby_open in translation or ruby_close in translation:
            if ruby_policy == "drop":
                issues.append(("hard", key, "ruby_policy",
                               f"ruby_policy=drop, 但译文含 {ruby_open!r}/{ruby_close!r}"))
            elif ruby_policy == "preserve":
                source_spans = ruby_span.findall(source)
                target_spans = ruby_span.findall(translation)
                if len(source_spans) != len(target_spans):
                    issues.append(("hard", key, "ruby_count",
                                   f"ruby 数量 {len(source_spans)} -> {len(target_spans)}"))
                else:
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


def validate():
    metadata, profile = load_profile()
    schema = metadata.get("schema")
    if schema not in ("yuris-translate-1", "yuris-translate-2"):
        raise ValueError(f"schema must be yuris-translate-1/2, got {schema!r}")

    issues = []
    characters = lib.load_jsonl(lib.group_path("characters"))
    jp_characters = lib.load_jsonl(lib.group_path("characters", ".jp"))
    literals = lib.load_jsonl(lib.group_path("literals"))
    entries = lib.load_text_entries()
    jp_text = lib.load_text_jp()

    check_characters(characters, profile, issues)
    check_marks(literals, profile, issues)
    match_entries = build_match_entries(characters, jp_characters,
                                        profile.get("source_marks") or DEFAULT_PROFILE["source_marks"])
    checked = check_text(entries, jp_text, profile, match_entries, issues)
    return issues, checked, profile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--strict", action="store_true", help="treat warnings as failures")
    args = parser.parse_args()
    try:
        issues, checked, profile = validate()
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
