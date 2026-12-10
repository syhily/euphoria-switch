#!/usr/bin/env python3
"""merge_apply: 把 target/review/merge/decisions/s*.jsonl 应用到 text.jsonl。

用法:
  python3 tools/merge_apply.py            # 应用全部决策
  python3 tools/merge_apply.py 138 170    # 只应用区间场景
决策行格式: {"key": "word:s138:pc41", "text": "……最终译文"}
"""

import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib


def main():
    args = sys.argv[1:]
    lo = hi = None
    if len(args) == 2:
        lo, hi = int(args[0]), int(args[1])
    elif len(args) != 0:
        print(__doc__)
        return 1

    path = os.path.join(lib.TRANSLATE_DIR, "text.jsonl")
    with open(path, encoding="utf-8") as f:
        entries = [json.loads(l) for l in f if l.strip()]

    jp = {
        o["key"]: o.get("japanese", "")
        for o in lib.load_jsonl(os.path.join(lib.TRANSLATE_DIR, "text.jp.jsonl"))
    }

    dec_sids = []
    if os.path.isdir(lib.DECISIONS_DIR):
        for name in os.listdir(lib.DECISIONS_DIR):
            if name.startswith("s") and name.endswith(".jsonl"):
                sid = int(name[1:-6])
                if lo is None or lo <= sid <= hi: # type: ignore
                    dec_sids.append(sid)
    dec_sids.sort()

    dec_map = {}
    for sid in dec_sids:
        for key, o in lib.load_decisions(sid).items():
            if key in dec_map:
                print(f"ERROR: key 决策重复 {key}")
                return 2
            dec_map[key] = (sid, o)

    known = {o["key"]: o for o in entries}
    applied = 0
    noop = 0
    errors = []
    for key, (sid, o) in sorted(dec_map.items(), key=lambda x: x[1][0]):
        if key not in known:
            errors.append(f"{key}: 不在 text.jsonl 中")
            continue
        text = o.get("text", "")
        if not text.strip():
            errors.append(f"{key}: 决策译文为空")
            continue
        fixed, problems, notes = lib.normalize(text)
        if problems:
            errors.append(f"{key}: {', '.join(problems)}")
            continue
        cur = known[key].get("translation", "")
        if fixed == cur:
            noop += 1
            continue
        known[key]["translation"] = fixed
        applied += 1

    if errors:
        print("ERRORS (未应用任何修改):")
        for e in errors:
            print("  " + e)
        return 3

    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        for o in entries:
            f.write(json.dumps(o, ensure_ascii=False) + "\n")
    os.replace(tmp, path)

    # 重复句一致性: 与决策键同日文的兄弟 key, 译文是否保持一致
    jp_to_keys = {}
    for key, j in jp.items():
        if j:
            jp_to_keys.setdefault(j, []).append(key)
    warn = []
    for dkey in dec_map:
        j = jp.get(dkey, "")
        if not j:
            continue
        a = known[dkey]["translation"]
        for skey in jp_to_keys.get(j, []):
            if skey == dkey:
                continue
            b = known[skey]["translation"]
            if a != b:
                warn.append((j[:40], dkey, a[:40], skey, b[:40]))

    print(
        f"scenes={len(dec_sids)} decisions={len(dec_map)} applied={applied} "
        f"noop={noop} dup_warn={len(warn)}"
    )
    for w in warn[:40]:
        print("  DUP: %s | %s -> %s | %s -> %s" % w)
    return 0


if __name__ == "__main__":
    sys.exit(main())
