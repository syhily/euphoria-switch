#!/usr/bin/env python3
"""split_scenes: 把合并的 text*.jsonl 按场景拆进 scenes/ 目录。

用法:
  python3 switch/tools/translate/split_scenes.py            # 从 text.jsonl / text.jp.jsonl / text.human.jsonl 拆分
  python3 switch/tools/translate/split_scenes.py --check    # 校验: 有合并文件时与 scenes/ 对比, 否则只查 scenes/ 内部一致

输出布局(每个 script_id 一组三个文件, 行序与合并文件一致):
  scenes/s<sid>.jsonl        机翻(游戏使用, 打包目标, 保留全部字段)
  scenes/s<sid>.jp.jsonl     日文原文(key + japanese)
  scenes/s<sid>.human.jsonl  真人翻译(key + human)

key 必须三个版本一一对应; 不一致时报错拒绝拆分。
"""

import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib

VARIANTS = (
    ("text.jsonl", "translation", ""),
    ("text.jp.jsonl", "japanese", ".jp"),
    ("text.human.jsonl", "human", ".human"),
)


def scene_name(sid, suffix):
    return f"s{sid}{suffix}.jsonl"


def split(merge_dir, scenes_dir):
    """有合并文件时: 拆分并覆盖 scenes/, 返回 {文件名: 条数}。"""
    order = {}  # key -> sid
    groups = {}  # (suffix, sid) -> [entry]
    for name, field, suffix in VARIANTS:
        for o in lib.load_jsonl(os.path.join(merge_dir, name)):
            key = o["key"]
            sid = o["script_id"]
            if name == VARIANTS[0][0]:
                if key in order:
                    return None, [f"{name}: key 重复 {key}"]
                order[key] = sid
                # 机翻条目保留全部字段(line/pc/script_id 等), 打包与运行时需要
                entry = o
            elif order.get(key) != sid:
                return None, [f"{name}: key 的 script_id 与 text.jsonl 不一致 {key}"]
            else:
                entry = {"key": key, field: o.get(field, "")}
            groups.setdefault((suffix, sid), []).append(entry)

    sids = sorted(set(order.values()))
    expected = {scene_name(sid, suffix) for sid in sids for _, _, suffix in VARIANTS}
    problems = []
    for (suffix, sid), entries in groups.items():
        if len(entries) != len({e["key"] for e in entries}):
            problems.append(f"s{sid}{suffix}: 文件内 key 重复")
    if problems:
        return None, problems

    os.makedirs(scenes_dir, exist_ok=True)
    existing = {n for n in os.listdir(scenes_dir) if n.endswith(".jsonl")}
    for stale in sorted(existing - expected):
        print(f"  删除过期文件 {stale}")
        os.remove(os.path.join(scenes_dir, stale))

    counts = {}
    for sid in sids:
        for _, field, suffix in VARIANTS:
            entries = groups.get((suffix, sid), [])
            counts[scene_name(sid, suffix)] = len(entries)
            path = os.path.join(scenes_dir, scene_name(sid, suffix))
            tmp = path + ".tmp"
            with open(tmp, "w", encoding="utf-8") as f:
                for e in entries:
                    f.write(json.dumps(e, ensure_ascii=False, sort_keys=True) + "\n")
            os.replace(tmp, path)
    return counts, []


def check_scenes(scenes_dir):
    """无合并文件时: 校验 scenes/ 内部三个版本 key 一一对应。"""
    problems = []
    n_files = 0
    n_entries = 0
    for sid in sorted(lib.scene_sids()):
        key_sets = []
        for suffix in ("", ".jp", ".human"):
            path = os.path.join(scenes_dir, scene_name(sid, suffix))
            if not os.path.exists(path):
                problems.append(f"缺少 {scene_name(sid, suffix)}")
                continue
            entries = lib.load_jsonl(path)
            key_sets.append({e["key"] for e in entries})
            n_files += 1
            n_entries += len(entries)
        if len(key_sets) == 3 and key_sets[0] != key_sets[1]:
            problems.append(f"s{sid}: jp 版本 key 与机翻不一致")
        if len(key_sets) == 3 and key_sets[0] != key_sets[2]:
            problems.append(f"s{sid}: human 版本 key 与机翻不一致")
    return n_files, n_entries, problems


def main():
    check_only = "--check" in sys.argv[1:]
    merged = [n for n, _, _ in VARIANTS if os.path.exists(os.path.join(lib.TRANSLATE_DIR, n))]
    if merged and not check_only:
        counts, problems = split(lib.TRANSLATE_DIR, lib.SCENES_DIR)
        if problems:
            print("拒绝拆分, 存在问题:")
            for p in problems:
                print(f"  {p}")
            return 1
        print(f"拆分完成: {len(counts)} 个文件, {sum(counts.values())} 条条目 -> {lib.SCENES_DIR}")
        return 0

    if merged and check_only:
        counts, problems = split(lib.TRANSLATE_DIR, lib.SCENES_DIR)
        if problems:
            print("拒绝拆分, 存在问题:")
            for p in problems:
                print(f"  {p}")
            return 1
        print(f"校验通过: 与合并文件一致, {len(counts)} 个文件, {sum(counts.values())} 条条目")
        return 0

    if not os.path.isdir(lib.SCENES_DIR):
        print("scenes/ 不存在, 且合并 text*.jsonl 也不存在, 无事可做")
        return 1
    n_files, n_entries, problems = check_scenes(lib.SCENES_DIR)
    if problems:
        print("scenes/ 存在问题:")
        for p in problems:
            print(f"  {p}")
        return 1
    print(f"校验通过: {n_files} 个文件, {n_entries} 条条目, 三版本 key 一一对应")
    return 0


if __name__ == "__main__":
    sys.exit(main())
