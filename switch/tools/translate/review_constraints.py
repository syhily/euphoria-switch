#!/usr/bin/env python3

from collections import defaultdict
import hashlib
import json
from pathlib import Path
import re

import merge_lib as translation_qa

DOC_NAMES = (
    "style-guide.md",
    "glossary.md",
    "decisions.md",
    "examples.md",
    "scenes.md",
    "rubric.md",
    "translation-style.md",
)
CHARACTERS = ("惠辅", "合欢", "叶", "都子", "凛音", "梨香", "菜月", "合成声", "使者")
REVIEW_MODES = (
    {"id": "compare", "label": "对照校", "description": "日文 → 中文，核准确性、术语、主客、数字和既有决策。"},
    {"id": "cold", "label": "冷读", "description": "隐藏日文，只读中文，标记卡顿、翻译腔和指代问题。"},
    {"id": "voice", "label": "声线／H", "description": "按角色与阶段核对声线、权力关系和场景转折。"},
    {"id": "read", "label": "朗读", "description": "按连续块检查换气、停顿、重复和段落节奏。"},
)
DIMENSIONS = ("accuracy", "naturalness", "voice", "rhythm", "scene")

RULE_DOCS = {
    "kana": ("假名残留", "GBK 与排版"),
    "jp_kanji": ("日文新字体残留", "GBK 与排版"),
    "jp_term": ("日文解剖词或机制词残留", "GBK 与排版"),
    "jp_quote": ("日文引号", "标点（简体中文国标）"),
    "tilde": ("禁用波浪号", "标点（简体中文国标）"),
    "interpunct": ("禁用中点", "GBK 与排版"),
    "note": ("音符不在 GBK 中", "GBK 与排版"),
    "ruby": ("ruby 残留", "输出契约"),
    "jp_dash": ("非规范破折号", "标点（简体中文国标）"),
    "odd_dash": ("破折号数量不成对", "标点（简体中文国标）"),
    "ascii_ellipsis": ("ASCII／日文省略号", "标点（简体中文国标）"),
    "odd_ellipsis": ("省略号数量不成对", "标点（简体中文国标）"),
    "bang_before_ques": ("问叹号顺序", "标点（简体中文国标）"),
    "ellipsis_period": ("省略号后多句号", "标点（简体中文国标）"),
    "fullwidth_alnum": ("全角英数字", "标点（简体中文国标）"),
    "edge_space": ("首尾普通空格", "GBK 与排版"),
    "gbk": ("GBK 不可编码", "GBK 与排版"),
    "newline_tab": ("换行或 Tab", "输出契约"),
    "block_count": ("遮蔽符数量不一致", "输出契约"),
}
CONTRACT_RULES = {
    "ruby", "jp_dash", "odd_dash", "ascii_ellipsis", "odd_ellipsis",
    "bang_before_ques", "ellipsis_period", "fullwidth_alnum", "block_count",
}
STATUS_LABELS = {
    "introduced": "润色版新增",
    "fixed": "润色版修复",
    "both": "两版均存在",
    "review": "待人工判断",
    "reference": "参考",
}


def load_jsonl(path):
    if not path.exists():
        return []
    rows = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.strip():
            rows.append(json.loads(line))
    return rows


def issue_id(scene_id, key, rule):
    return f"qa:{scene_id}:{key}:{rule}"


def status_for(before, after):
    if before and after:
        return "both"
    if before:
        return "fixed"
    if after:
        return "introduced"
    return "reference"


class ConstraintIndex:
    def __init__(self, repo_root):
        self.repo_root = Path(repo_root)
        self.docs = {}
        self.sections = []
        self.section_levels = {}
        self.key_refs = defaultdict(list)
        self.scene_refs = defaultdict(list)
        self.glossary_terms = []
        self.h_terms = []
        self.voice_summaries = {}
        self.examples = defaultdict(list)
        self.revisions = {}
        self._parse_docs()

    def _parse_docs(self):
        for name in DOC_NAMES:
            path = self.repo_root / "docs/translate" / name
            if not path.exists():
                continue
            raw = path.read_text(encoding="utf-8")
            self.revisions[f"docs/translate/{name}"] = hashlib.sha256(raw.encode("utf-8")).hexdigest()
            lines = raw.splitlines()
            headings = []
            for index, line in enumerate(lines):
                match = re.match(r"^(#{2,4})\s+(.+?)\s*$", line)
                if match:
                    headings.append((index, len(match.group(1)), match.group(2)))
            for position, (start, level, title) in enumerate(headings):
                end = len(lines)
                for next_start, next_level, _ in headings[position + 1:]:
                    if next_level <= level:
                        end = next_start
                        break
                section_id = f"{name}:{start + 1}"
                content = "\n".join(lines[start + 1:end]).strip()
                section = {
                    "id": section_id,
                    "title": title,
                    "path": f"docs/translate/{name}",
                    "line": start + 1,
                    "excerpt": self._excerpt(content),
                    "content": content,
                    "level": level,
                }
                self.sections.append(section)
                self.section_levels[section_id] = level
                self.docs[section_id] = {k: v for k, v in section.items() if k not in ("content", "level")}
                for key in set(re.findall(r"(?:word:)?s\d+:pc\d+", content)):
                    normalized = key if key.startswith("word:") else f"word:{key}"
                    self.key_refs[normalized].append(section_id)
                for sid in set(re.findall(r"(?<![\d:])s(\d+)(?::|\b)", content)):
                    self.scene_refs[f"s{sid}"].append(section_id)
            if name == "glossary.md":
                self._parse_glossary(lines)
            elif name == "style-guide.md":
                self._parse_voices()
            elif name == "examples.md":
                self._parse_examples()

    @staticmethod
    def _excerpt(content, limit=720):
        lines = [line.strip() for line in content.splitlines() if line.strip() and not re.match(r"^\|[-\s|:]+\|$", line)]
        text = "\n".join(lines[:9])
        return text[:limit] + ("…" if len(text) > limit else "")

    def section(self, title):
        return next((section for section in self.sections if section["title"] == title), None)

    def _parse_glossary(self, lines):
        current = None
        for line_number, line in enumerate(lines, 1):
            heading = re.match(r"^##\s+(.+)", line)
            if heading:
                current = heading.group(1).strip()
                continue
            if not line.startswith("|") or not current:
                continue
            cells = [cell.strip().strip("`") for cell in line.strip().strip("|").split("|")]
            if len(cells) < 2 or cells[0] in ("日文", "原文", "书面／学术词") or set(cells[0]) <= {"-", ":", " "}:
                continue
            section = next((s for s in self.sections if s["path"].endswith("glossary.md") and s["title"] == current), None)
            if not section:
                continue
            if current == "H 场景口语化用词":
                for term in cells[0].split("／"):
                    if len(term) >= 2 and "（" not in term:
                        self.h_terms.append({"term": term, "expected": cells[1], "doc": section["id"]})
                continue
            if current not in ("角色与学校", "称呼", "游戏机制与播报", "剧情、地点与道具"):
                continue
            sources = [cells[0]] if cells[0].startswith("≪") else cells[0].split("／")
            for source in sources:
                source = source.strip()
                if 1 < len(source) <= 40 and "＋" not in source and "（" not in source:
                    self.glossary_terms.append({
                        "source": source,
                        "expected": cells[1],
                        "doc": section["id"],
                        "section": current,
                    })

    def _parse_voices(self):
        section = self.section("主要角色")
        if not section:
            return
        for match in re.finditer(r"^- \*\*(.+?)\*\*：(.+)$", section["content"], re.MULTILINE):
            self.voice_summaries[match.group(1)] = {"summary": match.group(2), "doc": section["id"]}

    def _parse_examples(self):
        character = None
        for section in self.sections:
            if not section["path"].endswith("examples.md"):
                continue
            if section["level"] == 2 and section["title"] in CHARACTERS:
                character = section["title"]
            if character and section["level"] == 3 and section["title"] == "正例":
                blocks = re.split(r"\n(?=- `(?:word:)?s\d+:pc\d+`)", section["content"])
                for block in blocks:
                    key = re.search(r"(?:word:)?s\d+:pc\d+", block)
                    quote = re.search(r"^\s*>\s*(.+)$", block, re.MULTILINE)
                    reason = re.search(r"^\s*——\s*(.+)$", block, re.MULTILINE)
                    if key and quote:
                        self.examples[character].append({
                            "key": key.group(0) if key.group(0).startswith("word:") else f"word:{key.group(0)}",
                            "text": quote.group(1),
                            "reason": reason.group(1) if reason else "",
                            "doc": section["id"],
                        })
                character = None

    def public_metadata(self):
        return {
            "documents": self.docs,
            "revisions": self.revisions,
            "modes": REVIEW_MODES,
            "dimensions": DIMENSIONS,
            "statusLabels": STATUS_LABELS,
            "contractRules": sorted(CONTRACT_RULES),
        }


def _doc_for_rule(index, rule):
    title, section_title = RULE_DOCS.get(rule, (rule, "复核要求"))
    section = index.section(section_title) or index.section("复核要求")
    return title, section["id"] if section else None


def _qa_cards(scene_id, before_rows, after_rows, japanese, index):
    before_issues, before_dups = translation_qa.check_entries(before_rows, japanese)
    after_issues, after_dups = translation_qa.check_entries(after_rows, japanese)
    before_map = defaultdict(list)
    after_map = defaultdict(list)
    for severity, key, rule, detail in before_issues:
        before_map[(key, rule)].append((severity, detail))
    for severity, key, rule, detail in after_issues:
        after_map[(key, rule)].append((severity, detail))
    cards = defaultdict(list)
    for key, rule in set(before_map) | set(after_map):
        before = before_map.get((key, rule), [])
        after = after_map.get((key, rule), [])
        title, doc = _doc_for_rule(index, rule)
        cards[key].append({
            "id": issue_id(scene_id, key, rule),
            "kind": "qa",
            "rule": rule,
            "title": title,
            "severity": (after or before)[0][0],
            "status": status_for(bool(before), bool(after)),
            "before": before[0][1] if before else None,
            "after": after[0][1] if after else None,
            "doc": doc,
        })
    return cards, before_dups, after_dups


def _term_cards(entry, japanese, before, after, index):
    cards = []
    if japanese:
        matches = [term for term in index.glossary_terms if term["source"] in japanese]
        matches.sort(key=lambda term: len(term["source"]), reverse=True)
        for term in matches[:3]:
            expected = term["expected"]
            simple = bool(re.fullmatch(r"[\u4e00-\u9fffA-Za-z0-9“”‘’· -]{1,16}", expected))
            before_has = simple and expected in (before or "")
            after_has = simple and expected in (after or "")
            trend = status_for(not before_has, not after_has) if simple and before_has != after_has else None
            cards.append({
                "id": f"term:{entry['key']}:{term['source']}",
                "kind": "term",
                "title": f"术语：{term['source']}",
                "severity": "reference",
                "status": "review",
                "trend": trend,
                "source": term["source"],
                "expected": expected,
                "doc": term["doc"],
            })
    for term in index.h_terms:
        before_has = term["term"] in (before or "")
        after_has = term["term"] in (after or "")
        if before_has or after_has:
            cards.append({
                "id": f"term:{entry['key']}:{term['term']}",
                "kind": "term",
                "title": f"H 用词：{term['term']}",
                "severity": "high",
                "status": status_for(before_has, after_has),
                "expected": term["expected"],
                "doc": term["doc"],
            })
    return cards


def _constraint_status(cards):
    for status in ("introduced", "both", "fixed", "review", "reference"):
        if any(card["status"] == status for card in cards):
            return status
    return None


def _voice_guides(scene, index):
    speakers = scene.get("speakers", "")
    guides = []
    for character in CHARACTERS:
        if character not in speakers:
            continue
        voice = index.voice_summaries.get(character)
        guides.append({
            "character": character,
            "summary": voice["summary"] if voice else "请回到角色声线章节审校。",
            "doc": voice["doc"] if voice else None,
            "examples": index.examples.get(character, [])[:3],
        })
    return guides


def _blocks(entries):
    blocks = []
    for offset in range(0, len(entries), 25):
        chunk = entries[offset:offset + 25]
        blocks.append({
            "id": f"block-{offset // 25 + 1}",
            "number": offset // 25 + 1,
            "startIndex": offset,
            "endIndex": offset + len(chunk) - 1,
            "startKey": chunk[0]["key"],
            "endKey": chunk[-1]["key"],
            "changedCount": sum(1 for entry in chunk if entry["changed"]),
        })
    return blocks


def enrich_scene(scene, before_rows, after_rows, jp_rows, index):
    japanese = {row["key"]: row.get("japanese", "") for row in jp_rows}
    for entry in scene["entries"]:
        entry["japanese"] = japanese.get(entry["key"], "")
        entry["constraints"] = []
    qa_cards, _, _ = _qa_cards(scene["id"], before_rows, after_rows, japanese, index)
    before_by_key = {row["key"]: row for row in before_rows}
    after_by_key = {row["key"]: row for row in after_rows}
    summary = {status: 0 for status in ("introduced", "fixed", "both", "review", "reference")}
    for entry in scene["entries"]:
        key = entry["key"]
        cards = list(qa_cards.get(key, []))
        if entry["changed"]:
            before = before_by_key.get(key, {}).get("translation")
            after = after_by_key.get(key, {}).get("translation")
            cards.extend(_term_cards(entry, entry["japanese"], before, after, index))
            references = index.key_refs.get(key, [])
            by_document = defaultdict(list)
            for doc_id in references:
                by_document[index.docs[doc_id]["path"]].append(doc_id)
            references = []
            for document_refs in by_document.values():
                deepest = max(index.section_levels[doc_id] for doc_id in document_refs)
                references.extend(doc_id for doc_id in document_refs if index.section_levels[doc_id] == deepest)
            for doc_id in references[:4]:
                doc = index.docs.get(doc_id)
                if not doc:
                    continue
                cards.append({
                    "id": f"doc:{key}:{doc_id}",
                    "kind": "example" if doc["path"].endswith("examples.md") else "decision",
                    "title": doc["title"],
                    "severity": "reference",
                    "status": "reference",
                    "doc": doc_id,
                })
        entry["constraints"] = cards
        entry["constraintStatus"] = _constraint_status(cards)
        for card in cards:
            summary[card["status"]] += 1
    scene["constraintSummary"] = summary
    scene["voiceGuides"] = _voice_guides(scene, index)
    scene["decisionGuides"] = list(dict.fromkeys(index.scene_refs.get(scene["id"], [])))[:10]
    if scene.get("hLines"):
        for title in ("拟声与成人场景", "角色口吻与转折（含 H 场景）"):
            section = index.section(title)
            if section:
                scene["decisionGuides"].append(section["id"])
    scene["decisionGuides"] = list(dict.fromkeys(scene["decisionGuides"]))
    scene["blocks"] = _blocks(scene["entries"])
    return scene


def jp_path_for_scene(repo_root, scene):
    path = Path(scene["path"])
    name = path.name[:-6] if path.name.endswith(".jsonl") else path.name
    return Path(repo_root) / path.parent / f"{name}.jp.jsonl"


def commit_constraint_issues(manifest, dispositions):
    import merge_lib as qa

    issues = []
    for scene in manifest["scenes"]:
        rows = load_jsonl(Path(manifest["repoRoot"]) / scene["path"])
        jp_rows = load_jsonl(jp_path_for_scene(manifest["repoRoot"], scene))
        japanese = {row["key"]: row.get("japanese", "") for row in jp_rows}
        current, _ = qa.check_entries(rows, japanese)
        for severity, key, rule, detail in current:
            identifier = issue_id(scene["id"], key, rule)
            disposition = dispositions.get(identifier)
            if isinstance(disposition, dict):
                disposition = disposition.get("status")
            resolved = severity == "high" and rule not in CONTRACT_RULES and disposition in ("false-positive", "intentional")
            blocking = severity == "hard" or rule in CONTRACT_RULES or (severity == "high" and not resolved)
            if blocking:
                issues.append({"id": identifier, "severity": severity, "rule": rule, "key": key, "detail": detail})
    return issues
