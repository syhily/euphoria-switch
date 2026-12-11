#!/usr/bin/env python3
"""pangu: 给机翻 JSONL 的译文加盘古之白（中文与半角英数字之间插空格）。

用法:
  python3 switch/tools/translate/pangu.py            # 原地修改机翻文件
  python3 switch/tools/translate/pangu.py --check    # 只检查, 有遗漏返回 1

只处理 switch/assets/translate 下打包用的机翻文件: characters/choices/literals
与 scenes/s<sid>.jsonl。只改 translation/display_translation/name_translation
字段, 不碰 key/坐标/日文(.jp)与真人(.human)参考文件。
纯数字/公式/摩尔斯码行保留原有空格。
"""

import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib

FIELDS = ("translation", "display_translation", "name_translation")
CJK = r"[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]"
LATIN = r"[A-Za-z0-9]"
CJK_TO_LATIN_RE = re.compile(f"({CJK})({LATIN})")
LATIN_TO_CJK_RE = re.compile(f"({LATIN})({CJK})")
SYMBOL_ONLY_RE = re.compile(r"[·・－—–\-.　 0-9a-zA-Z]+")


def add_pangu(text: str) -> str:
    """中文与半角英数字之间补一个普通空格; 已是空格/全角空格时不重复加。"""
    if SYMBOL_ONLY_RE.fullmatch(text):
        return text
    text = CJK_TO_LATIN_RE.sub(r"\1 \2", text)
    return LATIN_TO_CJK_RE.sub(r"\1 \2", text)


def machine_files():
    for group in lib.GROUPS:
        yield lib.group_path(group)
    for sid in lib.scene_sids():
        yield lib.scene_path(sid)


def main(argv):
    check = "--check" in argv
    if argv not in ([], ["--check"]):
        print(__doc__)
        return 2

    changed_entries = 0
    changed_files = 0
    for path in machine_files():
        rows = lib.load_jsonl(path)
        dirty = False
        for entry in rows:
            for field in FIELDS:
                old = entry.get(field)
                if not isinstance(old, str):
                    continue
                new = add_pangu(old)
                if new != old:
                    entry[field] = new
                    changed_entries += 1
                    dirty = True
        if dirty:
            changed_files += 1
            if not check:
                with open(path, "w", encoding="utf-8", newline="\n") as f:
                    for entry in rows:
                        f.write(json.dumps(entry, ensure_ascii=False) + "\n")

    verb = "待修改" if check else "已修改"
    print(f"{verb}: {changed_entries} 条译文, {changed_files} 个文件")
    return 1 if check and changed_entries else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
