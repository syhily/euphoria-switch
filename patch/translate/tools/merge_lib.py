#!/usr/bin/env python3
"""merge_lib: 机翻/真人译文对比合并的共用库。

数据布局:
  patch/translate/characters|choices|literals/
      <group>.jsonl            机翻(游戏使用, 应用目标)
      <group>.jp.jsonl         日文原文
      <group>.human.jsonl      真人翻译(参考)
  patch/translate/scenes/
      s<sid>.jsonl             场景机翻(游戏使用, 应用目标)
      s<sid>.jp.jsonl          日文原文
      s<sid>.human.jsonl       真人翻译(参考)
      由 tools/split_scenes.py 从合并 text*.jsonl 拆分生成
  patch/translate/metadata.json     打包 schema 与计数
  target/review/merge/decisions/s*.jsonl   每场景决策: {"key":..., "text":...}
  target/review/merge/progress.tsv         场景进度
"""

import json
import os
import re
import unicodedata

ROOT = os.path.dirname(os.path.abspath(__file__)) + "/.."
TRANSLATE_DIR = ROOT
SCENES_DIR = os.path.join(TRANSLATE_DIR, "scenes")
GROUPS = ("characters", "choices", "literals")
MERGE_DIR = os.path.join(ROOT, "..", "..", "target", "review", "merge")
DECISIONS_DIR = os.path.join(MERGE_DIR, "decisions")
PROGRESS_TSV = os.path.join(MERGE_DIR, "progress.tsv")

SCENE_RE = re.compile(r"s(\d+)\.jsonl")

KANA_RE = re.compile("[ぁ-ゖァ-ヺー\u31F0-\u31FF\u30FC]")
# 可折叠为 —— 的横线(规整用)
DASH_FOLD_RE = re.compile("[\u2010\u2012\u2013\u2014\u2015\u2500]+")
# 违规横线: 非 U+2014 的各类 dash(检查用)
DASH_BAD_RE = re.compile("[\u2010\u2012\u2013\u2015\u2500]")
FW_ALNUM_RE = re.compile("[Ａ-Ｚａ-ｚ０-９％＆＠＃＊＋－＝＼＼＄]")
ELLIPSIS_RUN_RE = re.compile("(…+|\\.{2,}|···+)")


def load_jsonl(path):
    data = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            data.append(json.loads(line))
    return data


# ---------------------------------------------------------------- 场景/分组 I/O


def group_path(group, suffix=""):
    """分组成员文件: characters/characters.jsonl 之类。"""
    return os.path.join(TRANSLATE_DIR, group, f"{group}{suffix}.jsonl")


def scene_path(sid, suffix=""):
    return os.path.join(SCENES_DIR, f"s{sid}{suffix}.jsonl")


def scene_sids():
    """scenes/ 下存在的场景号集合(以无后缀机翻文件为准)。"""
    out = set()
    for name in os.listdir(SCENES_DIR):
        m = SCENE_RE.fullmatch(name)
        if m:
            out.add(int(m.group(1)))
    return out


def load_group_triple(group):
    """载入一个分组目录的 (机翻, 日文, 真人) 三元组条目列表。"""
    return tuple(
        load_jsonl(group_path(group, suffix)) for suffix in ("", ".jp", ".human")
    )


def load_text_entries():
    """按场景号数值序载入全部场景机翻条目(拆分前 text.jsonl 的等价物)。"""
    entries = []
    for sid in sorted(scene_sids()):
        entries.extend(load_jsonl(scene_path(sid)))
    return entries


def load_text_jp():
    """全部场景日文原文, key -> japanese。"""
    out = {}
    for sid in sorted(scene_sids()):
        for o in load_jsonl(scene_path(sid, ".jp")):
            out[o["key"]] = o.get("japanese", "")
    return out


def load_triple(prefix="text"):
    """兼容旧调用: text 前缀读场景目录, 其余按分组目录读。

    返回 (机翻条目, 日文条目, 真人条目)。
    """
    if prefix == "text":
        return (
            load_text_entries(),
            [o for sid in sorted(scene_sids())
             for o in load_jsonl(scene_path(sid, ".jp"))],
            [o for sid in sorted(scene_sids())
             for o in load_jsonl(scene_path(sid, ".human"))],
        )
    return load_group_triple(prefix)


def gbk_ok(s):
    try:
        s.encode("gbk")
        return True
    except UnicodeEncodeError:
        return False


def normalize(text):
    """把真人/草稿文本规整到契约。返回 (text, problems, notes)。

    problems: 无法自动修复、必须人工决策的问题(含假名); 有 problems 不应落盘。
    notes: 自动修复动作记录。
    """
    problems = []
    notes = []
    t = text

    if "\n" in t or "\r" in t or "\t" in t:
        problems.append("换行/Tab")
    if KANA_RE.search(t):
        problems.append("假名")

    new = DASH_FOLD_RE.sub("——", t)
    if new != t:
        notes.append("破折号→——")
        t = new

    def ell_sub(m):
        s = m.group(0)
        if set(s) == {"."}:
            notes.append("...→……")
            return "…" * (len(s) // 2)
        if set(s) == {"·"}:
            notes.append("···→……")
            return "…" * (len(s) // 2)
        n = len(s)
        if n % 2 == 1:
            notes.append("省略号补偶")
            n += 1
        return "…" * n

    new = ELLIPSIS_RUN_RE.sub(ell_sub, t)
    if new != t:
        t = new

    new = t.replace("……。", "……")
    if new != t:
        notes.append("删省略号后句号")
        t = new

    if "「" in t or "」" in t or "『" in t or "』" in t:
        t = (
            t.replace("『", "‘")
            .replace("』", "’")
            .replace("「", "“")
            .replace("」", "”")
        )
        notes.append("「」→“”")

    def q_sub(m):
        notes.append("！？→？！")
        return m.group(2) + m.group(1)

    new = re.sub("(！+)(？+)", q_sub, t)
    if new != t:
        t = new

    def fw_sub(m):
        notes.append("全角英数→半角")
        return unicodedata.normalize("NFKC", m.group(0))

    new = FW_ALNUM_RE.sub(fw_sub, t)
    if new != t:
        t = new

    if "～" in t or "~" in t:
        problems.append("含~, 需人工定夺")
    for ch, name in (("・", "中点・"), ("･", "中点･"), ("〟", "〟"), ("♪", "♪"), ("〝", "〝")):
        if ch in t:
            problems.append(f"含禁用字符 {name}")
    if "≪" in t or "≫" in t:
        problems.append("ruby 残留 ≪≫")

    if t != t.strip():
        problems.append("首尾空白")
        t = t.strip()

    if not gbk_ok(t):
        problems.append("GBK 不可编码")

    # 引号配平(单条内): 前后跨 key 的引号允许只出现一侧
    if "“" in t and "”" in t and t.count("“") != t.count("”"):
        problems.append("“”不配平")
    if "‘" in t and "’" in t and t.count("‘") != t.count("’"):
        problems.append("‘’不配平")

    return t, problems, notes


# ---------------------------------------------------------------- 决策 I/O


def decisions_path(sid):
    return os.path.join(DECISIONS_DIR, f"s{sid}.jsonl")


def load_decisions(sid):
    p = decisions_path(sid)
    if not os.path.exists(p):
        return {}
    out = {}
    with open(p, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            o = json.loads(line)
            out[o["key"]] = o
    return out


def write_decisions(sid, entries):
    os.makedirs(DECISIONS_DIR, exist_ok=True)
    p = decisions_path(sid)
    tmp = p + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        for e in entries:
            f.write(json.dumps(e, ensure_ascii=False, sort_keys=True) + "\n")
    os.replace(tmp, p)


def record_progress(sid, verdict, n_decisions, note=""):
    os.makedirs(MERGE_DIR, exist_ok=True)
    rows = {}
    if os.path.exists(PROGRESS_TSV):
        with open(PROGRESS_TSV, encoding="utf-8") as f:
            for line in f:
                parts = line.rstrip("\n").split("\t")
                if len(parts) >= 2 and parts[0].isdigit():
                    rows[int(parts[0])] = line
    rows[sid] = "\t".join([str(sid), verdict, str(n_decisions), note])
    with open(PROGRESS_TSV, "w", encoding="utf-8") as f:
        for sid2 in sorted(rows):
            f.write(rows[sid2] + "\n")


def done_sids():
    if not os.path.exists(PROGRESS_TSV):
        return set()
    out = set()
    with open(PROGRESS_TSV, encoding="utf-8") as f:
        for line in f:
            parts = line.split("\t")
            if parts and parts[0].isdigit():
                out.add(int(parts[0]))
    return out


# ---------------------------------------------------------------- QA 检查

SEV_ORDER = {"hard": 0, "high": 1, "medium": 2, "low": 3}


def check_entries(entries, jp_by_key, field="translation"):
    """机械契约检查。entries: 机翻条目列表。返回 (issues, dup_groups)。

    issues: (sev, key, rule, detail)
    dup_groups: [(japanese, {译文: [key...]}), ...] 同一日文对应多个译文
    """
    issues = []
    seen_jp = {}
    for o in entries:
        k = o["key"]
        t = o.get(field, "") or ""
        j = jp_by_key.get(k, "")
        found = []

        if KANA_RE.search(t):
            found.append(("hard", "kana"))
        for ch, rule in (
            ("「", "jp_quote"), ("」", "jp_quote"), ("『", "jp_quote"), ("』", "jp_quote"),
            ("～", "tilde"), ("・", "interpunct"), ("･", "interpunct"), ("♪", "note"),
            ("≪", "ruby"), ("≫", "ruby"), ("〟", "jp_quote"), ("〝", "jp_quote"),
        ):
            if ch in t:
                found.append(("hard", rule))
        if DASH_BAD_RE.search(t):
            found.append(("hard", "jp_dash"))
        for mrun in re.findall("—+", t):
            if len(mrun) % 2 == 1:
                found.append(("high", "odd_dash"))
                break
        if "..." in t or "···" in t:
            # 摩斯码/符号行(契约要求保留原符号)不算省略号问题
            if not re.fullmatch(r"[·・－—–\-.　 0-9a-zA-Z]+", t):
                found.append(("high", "ascii_ellipsis"))
        for mrun in re.findall(r"…+", t):
            if len(mrun) % 2 == 1:
                found.append(("high", "odd_ellipsis"))
                break
        if "！？" in t:
            found.append(("high", "bang_before_ques"))
        if "……。" in t:
            found.append(("medium", "ellipsis_period"))
        if FW_ALNUM_RE.search(t) and not re.fullmatch(r"[·・－—–\-.　 0-9a-zA-Z]+", t):
            found.append(("high", "fullwidth_alnum"))
        if not gbk_ok(t):
            found.append(("hard", "gbk"))
        if "\n" in t or "\r" in t or "\t" in t:
            found.append(("hard", "newline_tab"))
        stripped = t.lstrip("\u3000")
        if stripped != stripped.strip():
            found.append(("medium", "edge_space"))
        if j:
            if j.count("■") != t.count("■"):
                found.append(("high", "block_count"))
        for sev, rule in found:
            issues.append((sev, k, rule, t[:50]))

        if j:
            seen_jp.setdefault(j, {}).setdefault(t, []).append(k)

    dup_groups = []
    for j, variants in seen_jp.items():
        if len(variants) > 1:
            dup_groups.append((j, variants))

    issues.sort(key=lambda x: (SEV_ORDER[x[0]], x[1]))
    return issues, dup_groups
