#!/usr/bin/env python3
"""merge_export: 导出场景三版本对照文本供审校。

用法:
  python3 tools/merge_export.py 138            # 单场景
  python3 tools/merge_export.py 138 170        # 区间(含端点)
  python3 tools/merge_export.py --todo         # 只导未完成的
输出: target/review/merge/review/s{sid}.txt
"""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib


def export_scene(sid, mt_by_sid, jp_by_sid, hu_by_sid, out_dir):
    mt_list = mt_by_sid.get(sid, [])
    if not mt_list:
        return False
    lines = []
    lines.append(f"######## scene s{sid} ({len(mt_list)} keys) ########")
    for o in mt_list:
        k = o["key"]
        j = jp_by_sid.get(sid, {}).get(k, "")
        m = o.get("translation", "")
        h = hu_by_sid.get(sid, {}).get(k, "")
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
    path = os.path.join(out_dir, f"s{sid}.txt")
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    return True


def main():
    args = sys.argv[1:]
    out_dir = os.path.join(lib.MERGE_DIR, "review")
    os.makedirs(out_dir, exist_ok=True)

    mt, jp, hu = lib.load_triple("text")

    def by_sid(entries, field):
        d = {}
        for o in entries:
            d.setdefault(o["script_id"], {})[o["key"]] = o.get(field, "")
        return d

    mt_by_sid = {}
    for o in mt:
        mt_by_sid.setdefault(o["script_id"], []).append(o)
    jp_by_sid = by_sid(jp, "japanese")
    hu_by_sid = by_sid(hu, "human")

    all_sids = sorted(mt_by_sid)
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

    for sid in sids:
        export_scene(sid, mt_by_sid, jp_by_sid, hu_by_sid, out_dir)
    print(f"exported {len(sids)} scenes -> {out_dir}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
