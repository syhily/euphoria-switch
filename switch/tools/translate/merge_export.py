#!/usr/bin/env python3
"""merge_export: 导出场景三版本对照文本供审校。

用法:
  python3 switch/tools/translate/merge_export.py 138            # 单场景
  python3 switch/tools/translate/merge_export.py 138 170        # 区间(含端点)
  python3 switch/tools/translate/merge_export.py --todo         # 只导未完成的
输出: target/review/merge/review/s{sid}.txt
数据源: scenes/s<sid>{,.jp,.human}.jsonl
"""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib


def export_scene(sid, out_dir):
    path = lib.scene_path(sid)
    if not os.path.exists(path):
        return False
    mt_list = lib.load_jsonl(path)
    jp_map = {o["key"]: o.get("japanese", "") for o in lib.load_jsonl(lib.scene_path(sid, ".jp"))}
    hu_map = {o["key"]: o.get("human", "") for o in lib.load_jsonl(lib.scene_path(sid, ".human"))}

    lines = []
    lines.append(f"######## scene s{sid} ({len(mt_list)} keys) ########")
    for o in mt_list:
        k = o["key"]
        j = jp_map.get(k, "")
        m = o.get("translation", "")
        h = hu_map.get(k, "")
        lines.append(f"--- {k} line={o['line']} ---")
        lines.append(f"JP: {j}")
        if h == m:
            lines.append(f"MT=HU: {m}")
        elif h == j:
            lines.append(f"MT: {m}")
            lines.append(f"HU: (未译,同日文)")
        else:
            lines.append(f"MT: {m}")
            lines.append(f"HU: {h}")
    out = os.path.join(out_dir, f"s{sid}.txt")
    with open(out, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    return True


def main():
    args = sys.argv[1:]
    out_dir = os.path.join(lib.MERGE_DIR, "review")
    os.makedirs(out_dir, exist_ok=True)

    all_sids = sorted(lib.scene_sids())
    done = lib.done_sids()

    sids = []
    if args and args[0] == "--todo":
        sids = [s for s in all_sids if s not in done]
    else:
        if len(args) == 1:
            lo = hi = int(args[0])
        elif len(args) == 2:
            lo, hi = int(args[0]), int(args[1])
        else:
            print(__doc__)
            return 1
        sids = [s for s in all_sids if lo <= s <= hi]

    exported = sum(export_scene(sid, out_dir) for sid in sids)
    print(f"exported {exported}/{len(sids)} scenes -> {out_dir}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
