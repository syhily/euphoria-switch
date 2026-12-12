"""文档索引、译文约束和提交检查。"""

from collections import defaultdict
import hashlib
import json
from pathlib import Path
import re

from .decisions import selected_rows

if __package__ == "git_review":
    import merge_lib as translation_qa
else:
    from .. import merge_lib as translation_qa

DOC_NAMES = (
    "style-guide.md",
    "glossary.md",
    "decisions.md",
    "examples.md",
    "scenes.md",
    "h-scene-review.md",
    "rubric.md",
    "translation-style.md",
)
CHARACTERS = ("惠辅", "合欢", "叶", "都子", "凛音", "梨香", "菜月", "合成声", "石川", "使者")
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


def _numbers(text):
    for start, end in re.findall(r"(\d+)(?:[–~-](\d+))?", text):
        first, last = int(start), int(end or start)
        if 0 <= last - first <= 1000:
            yield from range(first, last + 1)


class ConstraintIndex:
    def __init__(self, repo_root):
        self.repo_root = Path(repo_root)
        self.docs = {}
        self.sections = []
        self.term_pattern = None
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
                self.docs[section_id] = {k: v for k, v in section.items() if k not in ("content", "level")}
                stop = headings[position + 1][0] if position + 1 < len(headings) else len(lines)
                self._index_references(name, title, lines, start, stop)
            if name == "glossary.md":
                self._parse_glossary(lines)
            elif name == "style-guide.md":
                self._parse_voices()
            elif name == "examples.md":
                self._parse_examples()

    def _citation(self, name, title, number, excerpt):
        identifier = f"{name}:L{number}"
        self.docs[identifier] = {
            "title": title, "path": f"docs/translate/{name}", "line": number,
            "excerpt": excerpt.strip(), "id": identifier,
        }
        return identifier

    def _index_references(self, name, title, lines, start, stop):
        for pos in range(start, stop):
            line = lines[pos].strip()
            if not line:
                continue
            keys, scenes = set(), set()
            if name == "scenes.md" and line.startswith("|"):
                cells = line.strip("|").split("|")
                column = 1 if "剧情阶段" in title else 0
                if len(cells) > column:
                    scenes.update(_numbers(cells[column]))
            for match in re.finditer(r"(?<![a-zA-Z0-9])s(\d+)(?:[–~-]s?(\d+))?(?::pc(\d+(?:[–~-]\d+)?(?:、(?:pc)?\d+(?:[–~-]\d+)?)*))?", line):
                sid, end, pcs = match.groups()
                if pcs and not end:
                    keys.update(f"word:s{sid}:pc{pc}" for pc in _numbers(pcs))
                elif name != "glossary.md":
                    scenes.update(_numbers(f"{sid}–{end}" if end else sid))
            if not keys and not scenes:
                continue
            if name == "examples.md" and line.startswith("- `"):
                end = pos + 1
                while end < stop and lines[end].startswith("  "):
                    end += 1
                line = "\n".join(lines[pos:end])
            doc = self._citation(name, title, pos + 1, line)
            for key in keys:
                self.key_refs[key].append(doc)
            for sid in scenes:
                self.scene_refs[f"s{sid}"].append(doc)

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
            is_h = current == "H 场景口语化用词"
            if not is_h and current not in ("角色与学校", "称呼", "游戏机制与播报", "剧情、地点与道具"):
                continue
            doc = self._citation("glossary.md", current, line_number, line)
            sources = [cells[0]] if cells[0].startswith("≪") else cells[0].split("／")
            targets = re.split(r"[。，；]", cells[1], maxsplit=1)[0].split("／")
            for i, raw in enumerate(sources):
                source = raw.strip().strip("`")
                if not 1 < len(source) <= 40 or "＋" in source or "（" in source or "的" in source:
                    continue
                expected = targets[i] if len(targets) == len(sources) else "／".join(targets)
                if is_h:
                    self.h_terms.append({"term": source, "expected": expected, "doc": doc})
                else:
                    self.glossary_terms.append({"source": source, "expected": expected, "doc": doc})
        self.terms_by_source = {t["source"]: t for t in self.glossary_terms}
        if self.terms_by_source:
            sources = sorted(self.terms_by_source, key=len, reverse=True)
            self.term_pattern = re.compile("|".join(map(re.escape, sources)))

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
    for key, rule in sorted(set(before_map) | set(after_map)):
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


def _term_cards(entry, japanese, before, after, index, is_h=False):
    cards = []
    if japanese and index.term_pattern:
        for source in dict.fromkeys(index.term_pattern.findall(japanese)):
            term = index.terms_by_source[source]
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
    if not is_h:
        return cards
    for term in index.h_terms:
        before_has = term["term"] in (before or "")
        after_has = term["term"] in (after or "")
        if before_has or after_has:
            cards.append({
                "id": f"term:{entry['key']}:{term['term']}",
                "kind": "term",
                "title": f"H 用词：{term['term']}",
                "severity": "reference",
                "source": term["term"],
                "status": "review",
                "before": term["term"] if before_has else None,
                "after": term["term"] if after_has else None,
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
        if character not in re.split(r"[、／,， ]", speakers):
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
            cards.extend(_term_cards(entry, entry["japanese"], before, after, index, scene.get("hLines")))
            linked = {card["doc"] for card in cards}
            for doc_id in index.key_refs.get(key, []):
                if doc_id in linked:
                    continue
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
    scene["decisionGuides"] = list(dict.fromkeys(index.scene_refs.get(scene["id"], [])))
    scene["blocks"] = _blocks(scene["entries"])
    return scene


def jp_path_for_scene(repo_root, scene):
    path = Path(scene["path"])
    name = path.name[:-6] if path.name.endswith(".jsonl") else path.name
    return Path(repo_root) / path.parent / f"{name}.jp.jsonl"


def check_draft(manifest, payload, index):
    sid, key, text = payload["scene"], payload["key"], payload["text"]
    scene = next((s for s in manifest["scenes"] if s["id"] == sid), None)
    if not scene or key not in scene["order"] or not isinstance(text, str):
        raise ValueError("审校条目无效")
    change = next(item for item in scene["changes"] if item["key"] == key)
    before = change["before"]
    cards, _, _ = _qa_cards(sid, [before] if before else [], [{"key": key, "translation": text}], scene["jp"], index)
    result = cards.get(key, []) + _term_cards(change, scene["jp"].get(key), (before or {}).get("translation"), text, index, scene.get("hLines"))
    if not text.strip():
        result.append({"kind": "qa", "status": "introduced", "title": "译文不能为空", "id": issue_id(sid, key, "empty"),
                       "rule": "empty", "severity": "hard", "after": "空译文"})
    return {"cards": result}


def commit_constraint_issues(manifest, dispositions, choices=None):
    issues = []
    for scene in manifest["scenes"]:
        if choices is not None:
            selected = choices.get(scene["id"], {})
            if not selected:
                continue
            rows = [row for _, row in selected_rows(scene, selected) if row is not None]
        else:
            rows = load_jsonl(Path(manifest["repoRoot"]) / scene["path"])
        jp_rows = load_jsonl(jp_path_for_scene(manifest["repoRoot"], scene))
        japanese = {row["key"]: row.get("japanese", "") for row in jp_rows}
        current, _ = translation_qa.check_entries(rows, japanese)
        current.extend(("hard", row["key"], "empty", "空译文") for row in rows if not row.get("translation", "").strip())
        for severity, key, rule, detail in dict.fromkeys(current):
            identifier = issue_id(scene["id"], key, rule)
            disposition = dispositions.get(identifier)
            if isinstance(disposition, dict):
                disposition = disposition.get("status")
            resolved = severity == "high" and rule not in CONTRACT_RULES and disposition in ("false-positive", "intentional")
            blocking = severity == "hard" or rule in CONTRACT_RULES or (severity == "high" and not resolved)
            if blocking:
                issues.append({"id": identifier, "severity": severity, "rule": rule, "key": key, "detail": detail})
    return issues
