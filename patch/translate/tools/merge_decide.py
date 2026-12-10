#!/usr/bin/env python3
"""merge_decide: 把一个场景的逐行采纳决策写入 decisions/s<sid>.jsonl。

用法:
  python3 tools/merge_decide.py <sid> <<'EOF'
  <key>\t<采用文本>
  ...
  EOF

每行一条决策(key 与文本之间用制表符分隔), 空行跳过。
写入前用 merge_lib.normalize 规整文本; 出现无法自动修复的问题时整批拒绝并报错,
避免污染决策文件。key 必须存在于 text.jp.jsonl, 文本为空则视为拒绝该决策。
"""

import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib


def load_jp_keys():
    keys = set()
    with open(os.path.join(lib.TRANSLATE_DIR, "text.jp.jsonl"), encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            keys.add(json.loads(line)["key"])
    return keys


def main():
    if len(sys.argv) != 2:
        print(__doc__)
        return 1
    sid = int(sys.argv[1])
    jp_keys = load_jp_keys()

    entries = []
    errors = []
    seen = set()
    for lineno, raw in enumerate(sys.stdin, 1):
        raw = raw.rstrip("\n")
        if not raw.strip():
            continue
        if "\t" not in raw:
            errors.append(f"L{lineno}: 缺少制表符分隔")
            continue
        key, _, text = raw.partition("\t")
        key = key.strip()
        text = text.strip()
        if not text:
            errors.append(f"L{lineno}: {key} 文本为空")
            continue
        if key in seen:
            errors.append(f"L{lineno}: {key} 重复")
            continue
        seen.add(key)
        if key not in jp_keys:
            errors.append(f"L{lineno}: {key} 不存在于 text.jp.jsonl")
            continue
        fixed, problems, notes = lib.normalize(text)
        if problems:
            errors.append(f"L{lineno}: {key} 规整问题 {'; '.join(problems)} (原文: {text})")
            continue
        if notes:
            print(f"  {key}: {', '.join(notes)}")
        entries.append({"key": key, "text": fixed})

    if errors:
        print("拒绝写入, 存在问题:")
        for e in errors:
            print(f"  {e}")
        return 1

    lib.write_decisions(sid, entries)
    print(f"s{sid}: 写入 {len(entries)} 条决策")
    return 0


if __name__ == "__main__":
    sys.exit(main())
