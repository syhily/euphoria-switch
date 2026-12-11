#!/usr/bin/env python3
"""merge_dump: 输出一个场景的三语逐行对照表。

用法: python3 switch/tools/translate/merge_dump.py <sid> [sid2]
输出: line pc key / JP / MT / HU / 相似度(粗)
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib


def _norm(s, mt=True):
    if mt:
        s = s.split("：", 1)[1] if s and s[0] != "“" and "：" in s[:8] else s
    else:
        s = s.split("「", 1)[1] if "「" in s[:8] else s
    return s.replace("“", "").replace("”", "").replace("「", "").replace("」", "")


def bigrams(s):
    return {s[i:i + 2] for i in range(len(s) - 1)}


def dice(a, b):
    ga, gb = bigrams(a), bigrams(b)
    if not ga or not gb:
        return 0.0
    return 2.0 * len(ga & gb) / (len(ga) + len(gb))


def dump(sid):
    mt = lib.load_jsonl(lib.scene_path(sid))
    jp = {o["key"]: o.get("japanese", "") for o in lib.load_jsonl(lib.scene_path(sid, ".jp"))}
    hu = {o["key"]: o.get("human", "") for o in lib.load_jsonl(lib.scene_path(sid, ".human"))}
    print(f"===== s{sid} ({len(mt)} lines) =====")
    for o in mt:
        k = o["key"]
        j = jp.get(k, "")
        m = o.get("translation", "")
        h = hu.get(k, "")
        d = ""
        if j and h and m and h != j and len(m) > 6 and len(h) > 6:
            d = f"{dice(_norm(m), _norm(h, False)):.2f}"
        mark = " <<<" if d and float(d) < 0.15 else ""
        print(f"[{o.get('line')}|pc{o.get('pc')}|{d}] {k}")
        print(f"  JP: {j}")
        print(f"  MT: {m}")
        if h:
            print(f"  HU: {h}{mark}")


if __name__ == "__main__":
    a = [x for x in sys.argv[1:] if x.isdigit()]
    if len(a) == 1:
        dump(int(a[0]))
    elif len(a) == 2:
        for s in range(int(a[0]), int(a[1]) + 1):
            dump(s)
    else:
        print(__doc__)
