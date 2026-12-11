#!/usr/bin/env python3
"""qa: 对 switch/assets/translate 的 JSONL 做机械契约检查, 输出到 target/review/qa/。

用法: python3 switch/tools/translate/qa.py
类别: format(假名/日文符号/GBK), contract(省略号/破折号/问叹号/全角英数/遮蔽符/ruby),
      duplicate(同一日文多译法), decisions(与决策键同日文的兄弟不一致)
"""

import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib
import validate_translate as pipeline

OUT_DIR = os.path.join(lib.MERGE_DIR, "..", "qa")


def write_tsv(name, rows):
    os.makedirs(OUT_DIR, exist_ok=True)
    p = os.path.join(OUT_DIR, name)
    with open(p, "w", encoding="utf-8") as f:
        for r in rows:
            f.write("\t".join(str(x) for x in r) + "\n")
    return p


def main():
    jp = lib.load_text_jp()
    mt = lib.load_text_entries()
    issues, dup_groups = lib.check_entries(mt, jp, "translation")

    os.makedirs(OUT_DIR, exist_ok=True)
    counts = {}
    by_rule = {}
    for sev, key, rule, detail in issues:
        counts[sev] = counts.get(sev, 0) + 1
        by_rule.setdefault(rule, []).append((sev, key, detail))

    pipeline_checked = 0
    try:
        pipeline_issues, pipeline_checked, _profile = pipeline.validate()
    except (OSError, ValueError) as error:
        pipeline_issues = [("hard", "text_pipeline", "profile", str(error))]
    for sev, key, rule, detail in pipeline_issues:
        counts[sev] = counts.get(sev, 0) + 1
        by_rule.setdefault(f"pipeline_{rule}", []).append((sev, key, detail))
    write_tsv("pipeline.tsv", pipeline_issues)

    for rule, rows in sorted(by_rule.items()):
        write_tsv(f"{rule}.tsv", [(s, k, d) for s, k, d in rows])
    write_tsv("all_issues.tsv", issues)

    dup_rows = []
    for j, variants in dup_groups:
        for t, keys in sorted(variants.items()):
            dup_rows.append((j[:60], t[:60], ",".join(keys[:6])))
    write_tsv("duplicate.tsv", dup_rows)

    # 决策一致性
    dec_keys = {}
    if os.path.isdir(lib.DECISIONS_DIR):
        for name in os.listdir(lib.DECISIONS_DIR):
            if name.endswith(".jsonl"):
                for key, o in lib.load_decisions(int(name[1:-6])).items():
                    dec_keys[key] = o.get("text", "")
    known = {o["key"]: o.get("translation", "") for o in mt}
    jp_to_keys = {}
    for key, j in jp.items():
        if j:
            jp_to_keys.setdefault(j, []).append(key)
    dec_warn = []
    for dkey, dtext in dec_keys.items():
        cur = known.get(dkey, "")
        if cur != dtext:
            continue  # 决策未应用, 跳过
        j = jp.get(dkey, "")
        for skey in jp_to_keys.get(j, []):
            if skey != dkey and known.get(skey, "") != cur:
                dec_warn.append((j[:40], dkey, cur[:40], skey, known[skey][:40]))
    write_tsv("decision_dup.tsv", dec_warn)

    # 其他小文件快速检查
    small_summary = []
    for prefix in lib.GROUPS:
        try:
            entries = lib.load_jsonl(lib.group_path(prefix))
        except FileNotFoundError:
            continue
        jpf = {
            o["key"]: o.get("japanese", "")
            for o in lib.load_jsonl(lib.group_path(prefix, ".jp"))
        }
        sissues, _ = lib.check_entries(entries, jpf, "translation")
        small_summary.append((prefix, len(sissues)))
        for sev, key, rule, detail in sissues:
            counts[sev] = counts.get(sev, 0) + 1
        for sev, key, rule, detail in sissues:
            print(f"  {prefix} {sev} {key} {rule} {detail}")

    chars = lib.load_jsonl(lib.group_path("characters"))
    for o in chars:
        for field in ("match_translation", "name_translation"):
            t = o.get(field, "")
            if t and lib.KANA_RE.search(t):
                counts["hard"] = counts.get("hard", 0) + 1
                print(f"  characters hard kana {o['key']} {field} {t}")

    # 与 metadata.json 计数核对(防漏行/多行)
    actual = {}
    for prefix in lib.GROUPS:
        try:
            actual[prefix] = len(lib.load_jsonl(lib.group_path(prefix)))
        except FileNotFoundError:
            actual[prefix] = None
    actual["text"] = len(mt)
    actual["scenes"] = len(lib.scene_sids())
    meta_mismatch = []
    try:
        with open(os.path.join(lib.TRANSLATE_DIR, "metadata.json"), encoding="utf-8") as f:
            meta_counts = json.load(f).get("meta", {}).get("counts", {})
    except (OSError, ValueError) as error:
        meta_counts = {}
        meta_mismatch.append(f"metadata.json 不可读: {error}")
    for name, value in actual.items():
        expect = meta_counts.get(name)
        if expect is None:
            continue  # metadata 未登记的项(如 scenes)不核对
        if value is None:
            meta_mismatch.append(f"{name}: {lib.group_path(name)} 缺失, metadata 计数 {expect}")
        elif value != expect:
            meta_mismatch.append(f"{name}: 实际 {value} != metadata {expect}")

    with open(os.path.join(OUT_DIR, "summary.md"), "w", encoding="utf-8") as f:
        f.write("# QA summary\n\n")
        f.write(f"- issues: {len(issues)} (hard={counts.get('hard',0)}, high={counts.get('high',0)}, medium={counts.get('medium',0)})\n")
        f.write(f"- text_pipeline: checked={pipeline_checked} issues={len(pipeline_issues)}\n")
        f.write(f"- dup_groups: {len(dup_groups)}\n")
        f.write(f"- decision_dup: {len(dec_warn)}\n")
        f.write(f"- scenes: {actual['scenes']} (text={actual['text']})\n")
        for rule, rows in sorted(by_rule.items()):
            f.write(f"  - {rule}: {len(rows)}\n")
        for prefix, n in small_summary:
            f.write(f"- {prefix}: {n} issues\n")
        for m in meta_mismatch:
            f.write(f"- **metadata 不一致**: {m}\n")

    print(f"text issues={len(issues)} (hard={counts.get('hard',0)} high={counts.get('high',0)} medium={counts.get('medium',0)})")
    print(f"text_pipeline checked={pipeline_checked} issues={len(pipeline_issues)}")
    print(f"dup_groups={len(dup_groups)} decision_dup={len(dec_warn)}")
    if meta_mismatch:
        print("metadata 不一致:")
        for m in meta_mismatch:
            print(f"  {m}")
    print(f"-> {OUT_DIR}/summary.md")
    return 0


if __name__ == "__main__":
    sys.exit(main())
