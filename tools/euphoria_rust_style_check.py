#!/usr/bin/env python3
"""Check Euphoria Rust style contracts: use-block spacing, imports, crate:: paths, header order, re-export imports."""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from bisect import bisect_right
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

REEXPORT_ROOTS = {"yu_vm": "crates/yu-vm/src", "yu_engine": "crates/yu-engine/src"}

TOKEN_RE = re.compile(
    r"[A-Za-z_\u0080-\uffff][A-Za-z0-9_\u0080-\uffff]*"
    r"|::|->|=>|\.\.=|\.\.|<<=?|>>=?|==|!=|<=|>=|&&|\|\||[+\-*/%&|^<>]="
    r"|\x00"
    r"|[^\sA-Za-z_\u0080-\uffff\x00]"
)
RAW_PREFIX = re.compile(r'(?:br|cr|r)(#{0,255})"')
MASK_TRIGGER = re.compile(r'''[rbc"'/]''')
IDENT_START = re.compile(r"[A-Za-z_\u0080-\uffff]")
USE_LINE_START = re.compile(r"^(?:pub\s*(?:\([^)]*\)\s*)?)?use(?:\s|;|$)")

KEYWORDS = frozenset(
    (
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else",
        "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop",
        "match", "mod", "move", "mut", "pub", "ref", "return", "static", "struct",
        "super", "trait", "true", "type", "union", "unsafe", "use", "where", "while",
    )
)


class Token:
    __slots__ = ("kind", "text", "start", "end")

    def __init__(self, kind: str, text: str, start: int, end: int) -> None:
        self.kind = kind
        self.text = text
        self.start = start
        self.end = end


class ParsedSource:
    __slots__ = ("src", "lines", "line_starts", "tokens", "pairs")

    def __init__(self, src: str) -> None:
        self.src = src
        self.lines = src.splitlines()
        self.line_starts = [0]
        for idx, ch in enumerate(src):
            if ch == "\n":
                self.line_starts.append(idx + 1)
        self.tokens = lex(src)
        self.pairs = compute_pairs(self.tokens)

    def line_of(self, offset: int) -> int:
        return bisect_right(self.line_starts, offset) - 1


class Item:
    __slots__ = ("kind", "start", "end", "is_inline_mod", "has_cfg_test", "has_macro_use", "pinned")

    def __init__(self) -> None:
        self.kind = ""
        self.start = 0
        self.end = 0
        self.is_inline_mod = False
        self.has_cfg_test = False
        self.has_macro_use = False
        self.pinned = False


def lex(src: str) -> list[Token]:
    n = len(src)
    code = list(src)
    spans: dict[int, tuple[str, int]] = {}
    inner_docs: dict[int, int] = {}

    def blank(a: int, b: int) -> None:
        for k in range(a, b):
            if code[k] != "\n":
                code[k] = " "

    i = 0
    while True:
        m = MASK_TRIGGER.search(src, i)
        if m is None:
            break
        i = m.start()
        ch = src[i]
        if ch == "/":
            if src.startswith("//", i):
                end = src.find("\n", i)
                end = n if end == -1 else end
                if src.startswith("//!", i):
                    inner_docs[i] = end
                blank(i, end)
                i = end
                continue
            if src.startswith("/*", i):
                depth = 1
                j = i + 2
                while j < n and depth > 0:
                    if src.startswith("/*", j):
                        depth += 1
                        j += 2
                    elif src.startswith("*/", j):
                        depth -= 1
                        j += 2
                    else:
                        j += 1
                if depth != 0:
                    raise ValueError("unterminated block comment")
                blank(i, j)
                code[i] = "\x00"
                spans[i] = ("block_comment", j)
                i = j
                continue
            i += 1
            continue

        if ch in "rbc":
            if i > 0 and (src[i - 1].isalnum() or src[i - 1] == "_"):
                i += 1
                continue
            rm = RAW_PREFIX.match(src, i)
            if rm is not None:
                close = '"' + rm.group(1)
                end_idx = src.find(close, rm.end())
                if end_idx == -1:
                    raise ValueError("unterminated raw string")
                j = end_idx + len(close)
                blank(i, j)
                code[i] = "\x00"
                spans[i] = ("lit", j)
                i = j
                continue
            if src[i : i + 2] in ('b"', 'c"'):
                i += 1
            else:
                i += 1
                continue

        if src[i] == "'":
            char_end = None
            if i + 2 < n and src[i + 1] == "\\":
                if src[i + 2] == "u":
                    k = src.find("'", i + 3)
                    if k != -1 and k - i < 13 and "\n" not in src[i:k]:
                        char_end = k + 1
                elif src.startswith("\\x", i + 1) and i + 5 < n and src[i + 5] == "'":
                    char_end = i + 6
                elif i + 3 < n and src[i + 3] == "'":
                    char_end = i + 4
            elif i + 2 < n and src[i + 2] == "'" and src[i + 1] != "\n":
                char_end = i + 3
            if char_end is not None:
                blank(i, char_end)
                code[i] = "\x00"
                spans[i] = ("lit", char_end)
                i = char_end
            else:
                i += 1
            continue

        j = i + 1
        closed = False
        while j < n:
            c = src[j]
            if c == "\\":
                j += 2
                continue
            if c == '"':
                j += 1
                closed = True
                break
            j += 1
        if not closed:
            raise ValueError("unterminated string literal")
        blank(i, j)
        code[i] = "\x00"
        spans[i] = ("lit", j)
        i = j

    code_str = "".join(code)
    out: list[Token] = []
    skip_until = -1
    for m in TOKEN_RE.finditer(code_str):
        s = m.start()
        if s < skip_until:
            continue
        if s in spans:
            kind, e = spans[s]
            out.append(Token(kind, src[s:e], s, e))
            skip_until = e
            continue
        if s in inner_docs:
            e = inner_docs[s]
            out.append(Token("inner_doc", src[s:e], s, e))
            skip_until = e
            continue
        e = m.end()
        t = src[s:e]
        if IDENT_START.match(t[0]):
            if t == "r" and code_str[e : e + 1] == "#":
                m2 = TOKEN_RE.match(code_str, e + 1)
                if m2 is not None:
                    t2 = src[e + 1 : m2.end()]
                    if t2 and IDENT_START.match(t2[0]):
                        out.append(Token("ident", "r#" + t2, s, m2.end()))
                        skip_until = m2.end()
                        continue
            kind = "kw" if t in KEYWORDS else "ident"
        else:
            kind = "punct"
        out.append(Token(kind, t, s, e))
    return out


def compute_pairs(tokens: list[Token]) -> dict[int, int]:
    pairs: dict[int, int] = {}
    stack: list[tuple[str, int]] = []
    close_for = {"(": ")", "[": "]", "{": "}"}
    for idx, t in enumerate(tokens):
        if t.kind != "punct":
            continue
        txt = t.text
        if txt in close_for:
            stack.append((txt, idx))
        elif txt in (")", "]", "}"):
            if not stack:
                raise ValueError("unmatched closing delimiter")
            open_t, open_idx = stack.pop()
            if close_for[open_t] != txt:
                raise ValueError("mismatched delimiter")
            pairs[open_idx] = idx
            pairs[idx] = open_idx
    if stack:
        raise ValueError("unclosed delimiter")
    return pairs


def find_use_end(tokens: list[Token], pairs: dict[int, int], use_idx: int) -> int | None:
    j = use_idx + 1
    n = len(tokens)
    while j < n:
        tj = tokens[j]
        if tj.kind == "punct":
            if tj.text in ("(", "[", "{"):
                j = pairs[j] + 1
                continue
            if tj.text == ";":
                return j
            if tj.text in (")", "]", "}"):
                return None
        j += 1
    return None


def find_use_statements(parsed: ParsedSource) -> list[tuple[int, int]]:
    found: list[tuple[int, int]] = []
    tokens = parsed.tokens
    pairs = parsed.pairs
    for idx, tok in enumerate(tokens):
        if tok.kind == "kw" and tok.text == "use":
            end_idx = find_use_end(tokens, pairs, idx)
            if end_idx is not None:
                found.append((idx, end_idx))
    return found


def check_glob_only(parsed: ParsedSource) -> list[str]:
    problems: list[str] = []
    tokens = parsed.tokens
    for use_idx, end_idx in find_use_statements(parsed):
        for k in range(use_idx + 1, end_idx):
            t = tokens[k]
            if t.kind == "punct" and t.text == "*":
                star_line = parsed.line_of(t.start) + 1
                problems.append(
                    f"{star_line}: glob import (`*`) is not allowed; list explicit item names"
                )
                break
    return problems


def check_use_style(parsed: ParsedSource) -> list[str]:
    problems = check_glob_only(parsed)
    lines = parsed.lines
    n_lines = len(lines)
    for use_idx, end_idx in find_use_statements(parsed):
        semi_line0 = parsed.line_of(parsed.tokens[end_idx].start)
        for line_idx in range(semi_line0 + 1, n_lines):
            stripped = lines[line_idx].strip()
            if not stripped:
                break
            if stripped.startswith("#[") or USE_LINE_START.match(stripped):
                continue
            if not stripped.startswith("}"):
                problems.append(f"{line_idx + 1}: expected a blank line after the use block")
            break
    return problems


def check_super_paths(parsed: ParsedSource) -> list[str]:
    tokens = parsed.tokens
    n = len(tokens)
    problems: list[str] = []

    def skip_left(idx: int) -> int:
        while idx >= 0 and tokens[idx].kind in ("inner_doc", "block_comment"):
            idx -= 1
        return idx

    def skip_right(idx: int) -> int:
        while idx < n and tokens[idx].kind in ("inner_doc", "block_comment"):
            idx += 1
        return idx

    for i, tok in enumerate(tokens):
        if tok.kind != "kw" or tok.text != "super":
            continue
        prev_i = skip_left(i - 1)
        next_i = skip_right(i + 1)
        if next_i >= n:
            continue
        nxt = tokens[next_i]
        prev = tokens[prev_i] if prev_i >= 0 else None

        if prev is not None and prev.text == "(":
            pub_i = skip_left(prev_i - 1)
            if pub_i >= 0 and tokens[pub_i].kind == "kw" and tokens[pub_i].text == "pub":
                continue

        if prev is not None and prev.kind == "kw" and prev.text == "in":
            open_i = skip_left(prev_i - 1)
            if open_i >= 0 and tokens[open_i].text == "(":
                pub_i = skip_left(open_i - 1)
                if pub_i >= 0 and tokens[pub_i].kind == "kw" and tokens[pub_i].text == "pub":
                    continue

        if nxt.text == "(":
            continue
        if nxt.text != "::":
            continue

        if prev is not None and prev.text in ("::", "."):
            continue

        line_no = parsed.line_of(tok.start) + 1
        problems.append(f"{line_no}: `super::` path is disallowed; use `crate::...`")
    return problems


def flatten_use_tree(
    tokens: list[Token], i: int, end: int, pairs: dict[int, int], prefix: tuple[str, ...]
) -> list[tuple[tuple[str, ...], str]]:
    results: list[tuple[tuple[str, ...], str]] = []
    segs = list(prefix)
    while i < end and tokens[i].kind in ("ident", "kw") and tokens[i].text != "as":
        segs.append(tokens[i].text)
        i += 1
        if i < end and tokens[i].text == "::":
            i += 1
            continue
        break
    if i < end and tokens[i].text == "{":
        close = pairs[i]
        j = i + 1
        part_start = j
        parts: list[tuple[int, int]] = []
        while j < close:
            if tokens[j].text in ("{", "(", "["):
                j = pairs[j] + 1
                continue
            if tokens[j].text == ",":
                parts.append((part_start, j))
                part_start = j + 1
            j += 1
        if part_start < close:
            parts.append((part_start, close))
        for a, b in parts:
            results.extend(flatten_use_tree(tokens, a, b, pairs, tuple(segs)))
        return results
    if i < end and tokens[i].text == "as":
        results.append((tuple(segs), tokens[i + 1].text))
        return results
    if segs:
        leaf = segs[-2] if segs[-1] == "self" and len(segs) >= 2 else segs[-1]
        results.append((tuple(segs), leaf))
    return results


def use_tree_leaves(
    tokens: list[Token], use_idx: int, end_idx: int, pairs: dict[int, int]
) -> list[tuple[tuple[str, ...], str]]:
    return flatten_use_tree(tokens, use_idx + 1, end_idx, pairs, ())


def is_pub_use(tokens: list[Token], use_idx: int, pairs: dict[int, int]) -> bool:
    if use_idx == 0:
        return False
    prev = tokens[use_idx - 1]
    if prev.text == "pub":
        return True
    return prev.text == ")" and pairs.get(use_idx - 1, 0) > 0 and tokens[pairs[use_idx - 1] - 1].text == "pub"


def collect_reexports(root: Path) -> dict[str, dict[str, str]]:
    reexports: dict[str, dict[str, str]] = {}
    for crate, rel_dir in REEXPORT_ROOTS.items():
        names: dict[str, str] = {}
        for path in sorted((root / rel_dir).rglob("*.rs")):
            try:
                parsed = ParsedSource(path.read_text(encoding="utf-8"))
            except (OSError, UnicodeDecodeError, ValueError):
                continue
            for use_idx, end_idx in find_use_statements(parsed):
                if not is_pub_use(parsed.tokens, use_idx, parsed.pairs):
                    continue
                for segs, leaf in use_tree_leaves(parsed.tokens, use_idx, end_idx, parsed.pairs):
                    if len(segs) >= 2 and segs[0].startswith("yu_") and segs[0] != crate:
                        names[leaf] = "::".join(segs)
        reexports[crate] = names
    return reexports


def check_reexport_imports(parsed: ParsedSource, rel: str, reexports: dict[str, dict[str, str]]) -> list[str]:
    problems: list[str] = []
    tokens = parsed.tokens
    in_use = [False] * len(tokens)
    for use_idx, end_idx in find_use_statements(parsed):
        for i in range(use_idx, end_idx + 1):
            in_use[i] = True
        for segs, _ in use_tree_leaves(tokens, use_idx, end_idx, parsed.pairs):
            if len(segs) < 2:
                continue
            crate = segs[0]
            if crate not in reexports or rel.startswith(f"crates/{crate.replace('_', '-')}/"):
                continue
            origin = reexports[crate].get(segs[1])
            if origin is None:
                continue
            line_no = parsed.line_of(tokens[use_idx].start) + 1
            problems.append(
                f"{line_no}: `{crate}::{segs[1]}` is a re-export of `{origin}`; import `{origin}` instead"
            )
    for i, tok in enumerate(tokens):
        if tok.kind != "ident" or tok.text not in reexports or in_use[i]:
            continue
        if i + 2 >= len(tokens) or tokens[i + 1].text != "::" or tokens[i + 2].kind != "ident":
            continue
        crate = tok.text
        if rel.startswith(f"crates/{crate.replace('_', '-')}/"):
            continue
        origin = reexports[crate].get(tokens[i + 2].text)
        if origin is None:
            continue
        line_no = parsed.line_of(tok.start) + 1
        problems.append(
            f"{line_no}: `{crate}::{tokens[i + 2].text}` is a re-export of `{origin}`; use `{origin}` instead"
        )
    return problems


def parse_scope(tokens: list[Token], pairs: dict[int, int]) -> list[Item]:
    items: list[Item] = []
    n = len(tokens)
    i = 0
    while i < n:
        start = i
        attrs: list[str] = []
        while (
            i + 1 < n
            and tokens[i].kind == "punct"
            and tokens[i].text == "#"
            and tokens[i + 1].text == "["
        ):
            end_a = pairs[i + 1]
            attrs.append("".join(t.text for t in tokens[i : end_a + 1]).replace(" ", "").replace("\n", ""))
            i = end_a + 1
        while i < n and tokens[i].kind in ("inner_doc", "block_comment"):
            i += 1
        if i >= n:
            raise ValueError("dangling attribute")
        if tokens[i].text == "pub" and tokens[i].kind == "kw":
            i += 1
            if i < n and tokens[i].text == "(":
                i = pairs[i] + 1
        if i >= n:
            raise ValueError("dangling visibility")
        tok = tokens[i]
        it = Item()
        it.has_cfg_test = any("test" in a[5:-1] for a in attrs if a.startswith("#[cfg("))
        it.has_macro_use = any(a.startswith("#[macro_use") for a in attrs)

        if tok.kind == "kw" and tok.text == "use":
            it.kind = "use"
            end = find_use_end(tokens, pairs, i)
            if end is None:
                raise ValueError("unterminated use")
        elif tok.kind == "kw" and tok.text == "mod":
            it.kind = "mod"
            j = i + 2
            while j < n and tokens[j].text not in (";", "{"):
                j += 1
            if j >= n:
                raise ValueError("unterminated mod")
            if tokens[j].text == "{":
                end = pairs[j]
                it.is_inline_mod = True
            else:
                end = j
        elif tok.text == "macro_rules" and i + 1 < n and tokens[i + 1].text == "!":
            it.kind = "macro_rules"
            j = i + 2
            while j < n and tokens[j].text not in ("{", "(", "["):
                j += 1
            end = pairs[j]
            if tokens[j].text != "{" and end + 1 < n and tokens[end + 1].text == ";":
                end += 1
        elif tok.kind in ("ident", "kw") and i + 1 < n and tokens[i + 1].text == "!":
            it.kind = "macro_call"
            j = i + 2
            while j < n and tokens[j].text not in ("{", "(", "["):
                j += 1
            end = pairs[j]
            if end + 1 < n and tokens[end + 1].text == ";":
                end += 1
        elif tok.kind == "kw" and tok.text == "extern" and i + 1 < n and tokens[i + 1].text == "crate":
            it.kind = "extern_crate"
            j = i + 2
            while j < n and tokens[j].text != ";":
                j += 1
            end = j
        else:
            it.kind = tok.text
            j = i
            end = None
            while j < n:
                tj = tokens[j]
                if tj.kind == "punct":
                    tt = tj.text
                    if tt in ("(", "["):
                        j = pairs[j]
                    elif tt == "{":
                        j = pairs[j]
                        if it.kind == "const" and j + 1 < n and tokens[j + 1].text == ";":
                            j += 1
                        end = j
                        break
                    elif tt == ";":
                        end = j
                        break
                j += 1
            if end is None:
                raise ValueError("unterminated item")

        it.start = tokens[start].start
        it.end = tokens[end].end
        if (
            it.is_inline_mod
            or it.has_cfg_test
            or it.has_macro_use
            or it.kind in ("macro_rules", "macro_call")
        ):
            it.pinned = True
        items.append(it)
        i = end + 1
    return items


def item_bucket(it: Item) -> int:
    if it.kind == "mod" and not it.is_inline_mod and not it.pinned:
        return 0
    if it.kind in ("use", "extern_crate"):
        return 1
    return 2


def reorder_top_level(src: str) -> tuple[str, bool]:
    all_tokens = lex(src)
    all_pairs = compute_pairs(all_tokens)
    pos = 0
    n_txt = len(src)

    while True:
        ws_end = pos
        while ws_end < n_txt and src[ws_end] in " \t\r\n":
            ws_end += 1
        if (src.startswith("#!", ws_end) and not src.startswith("#![", ws_end)) or src.startswith("//!", ws_end):
            nl = src.find("\n", ws_end)
            pos = n_txt if nl == -1 else nl + 1
            continue
        idx0 = 0
        while idx0 < len(all_tokens) and all_tokens[idx0].end <= ws_end:
            idx0 += 1
        k = idx0
        while k < len(all_tokens) and all_tokens[k].kind in ("inner_doc", "block_comment"):
            k += 1
        if (
            k + 2 < len(all_tokens)
            and all_tokens[k].text == "#"
            and all_tokens[k + 1].text == "!"
            and all_tokens[k + 2].text == "["
        ):
            close_b = all_pairs[k + 2]
            attr_end = all_tokens[close_b].end
            nl = src.find("\n", attr_end)
            pos = n_txt if nl == -1 else nl + 1
            continue
        break

    body_text = src[pos:]
    idx_base = 0
    while idx_base < len(all_tokens) and all_tokens[idx_base].start < pos:
        idx_base += 1
    b_tokens = all_tokens[idx_base:]
    b_pairs = {
        k_t - idx_base: p_t - idx_base
        for k_t, p_t in all_pairs.items()
        if k_t >= idx_base and p_t >= idx_base
    }
    items = parse_scope(b_tokens, b_pairs)
    if len(items) < 2:
        return src, False

    for it in items:
        it.start -= pos
        it.end -= pos

    line_starts = [0]
    for idx, ch in enumerate(body_text):
        if ch == "\n":
            line_starts.append(idx + 1)

    def offset_to_line_start(off: int) -> int:
        return line_starts[bisect_right(line_starts, off) - 1]

    def next_line_end(from_pos: int) -> int:
        nl = body_text.find("\n", from_pos)
        return len(body_text) if nl == -1 else nl + 1

    n_it = len(items)
    slice_start = [0] * n_it
    slice_end = [0] * n_it

    for k, it in enumerate(items):
        ls = offset_to_line_start(it.start)
        if body_text[ls : it.start].strip():
            return src, False
        cur = ls
        cur_indent = body_text[ls : it.start]
        while cur > 0 and k > 0:
            prev_ls = offset_to_line_start(cur - 1)
            prev_line = body_text[prev_ls:cur]
            pt = prev_line.strip()
            if not pt or pt.startswith("//!"):
                break
            if (pt.startswith("//") and not pt.startswith("//!")) or (
                pt.startswith("/*") and pt.endswith("*/")
            ):
                if prev_line[: len(prev_line) - len(prev_line.lstrip())] != cur_indent:
                    break
                cur = prev_ls
                continue
            break
        slice_start[k] = cur
        le = next_line_end(ls)
        while le < it.end:
            le = next_line_end(le)
        tail = body_text[it.end : le]
        if tail.strip() and not tail.lstrip().startswith("//"):
            return src, False
        slice_end[k] = le

    for k in range(n_it - 1):
        if slice_end[k] > slice_start[k + 1]:
            return src, False

    seps = [body_text[: slice_start[0]]]
    for k in range(n_it - 1):
        seps.append(body_text[slice_end[k] : slice_start[k + 1]])
    tail_end = body_text[slice_end[-1] :]
    slices = [body_text[slice_start[k] : slice_end[k]] for k in range(n_it)]

    segments: list[list[int]] = []
    cur_seg: list[int] = []
    for k in range(n_it):
        if items[k].pinned:
            if cur_seg:
                segments.append(cur_seg)
                cur_seg = []
            segments.append([k])
            continue
        if cur_seg and seps[k].strip():
            segments.append(cur_seg)
            cur_seg = []
        cur_seg.append(k)
    if cur_seg:
        segments.append(cur_seg)

    new_order: list[int] = []
    changed = False
    for seg in segments:
        if len(seg) <= 1:
            new_order.extend(seg)
            continue
        imports = [k for k in seg if item_bucket(items[k]) in (0, 1)]
        others = [k for k in seg if item_bucket(items[k]) not in (0, 1)]
        ordered_seg = sorted(imports, key=lambda k: item_bucket(items[k])) + others
        if ordered_seg != seg:
            changed = True
        new_order.extend(ordered_seg)

    if not changed:
        return src, False

    out = [src[:pos], seps[0]]
    m = len(new_order)
    for i, k in enumerate(new_order):
        out.append(slices[k])
        if i + 1 < m:
            nk = new_order[i + 1]
            if item_bucket(items[k]) != item_bucket(items[nk]):
                out.append("\n")
            elif nk == k + 1 and b"\n\n" in seps[k + 1].encode("utf-8"):
                out.append("\n\n")
            else:
                out.append("")
    out.append(tail_end)
    result = "".join(out)
    return result, result != src


def first_misplaced_import_line(src: str) -> int:
    global_line_starts = [0]
    for idx, ch in enumerate(src):
        if ch == "\n":
            global_line_starts.append(idx + 1)

    def line1_at(off: int) -> int:
        return bisect_right(global_line_starts, off) - 1 + 1

    toks = lex(src)
    pairs = compute_pairs(toks)
    pos = 0
    n_txt = len(src)
    while True:
        ws_end = pos
        while ws_end < n_txt and src[ws_end] in " \t\r\n":
            ws_end += 1
        if (src.startswith("#!", ws_end) and not src.startswith("#![", ws_end)) or src.startswith("//!", ws_end):
            nl = src.find("\n", ws_end)
            pos = n_txt if nl == -1 else nl + 1
            continue
        idx0 = 0
        while idx0 < len(toks) and toks[idx0].end <= ws_end:
            idx0 += 1
        k = idx0
        while k < len(toks) and toks[k].kind in ("inner_doc", "block_comment"):
            k += 1
        if k + 2 < len(toks) and toks[k].text == "#" and toks[k + 1].text == "!" and toks[k + 2].text == "[":
            close_b = pairs[k + 2]
            attr_end = toks[close_b].end
            nl = src.find("\n", attr_end)
            pos = n_txt if nl == -1 else nl + 1
            continue
        break

    b_tokens = [t for t in toks if t.start >= pos]
    idx_base = len(toks) - len(b_tokens)
    b_pairs = {
        a - idx_base: b - idx_base
        for a, b in pairs.items()
        if a >= idx_base and b >= idx_base
    }
    items = parse_scope(b_tokens, b_pairs)

    last_bucket = 0
    for it in items:
        ls = line1_at(it.start)
        line_start_byte = global_line_starts[ls - 1]
        if src[line_start_byte : it.start].strip():
            return ls
        if it.pinned:
            last_bucket = 0
            continue
        b = item_bucket(it)
        if b == 2:
            last_bucket = 2
        else:
            if last_bucket == 2 or b < last_bucket:
                return ls
            last_bucket = b
    return 1


RAW_PIXEL_RC = re.compile(
    r"\b(?:Rc|Weak)<(?:yu_gfx::surface::|crate::surface::|crate::core::texture::)?Texture>(?![\w])"
    r"|\bRc::new\((?:yu_gfx::surface::|crate::surface::)?Texture\s*\{"
)
PIXELS_HOME = "crates/yu-gfx/src/surface/pixels.rs"
RAW_GPU_HANDLE = re.compile(r"\b(?:Rc|Weak)<(?:TexRef|GpuTexture)>(?![\w])")
GPU_PIXELS_HOME = "crates/yu-render/src/wgpu/surfaces/pixels.rs"
HANDLE_HOMES = (PIXELS_HOME, GPU_PIXELS_HOME)
CLONE_ON_HANDLE = re.compile(
    r"#\[derive\([^\]]*\bClone\b[^\]]*\)\]\s*\n(?:pub\(crate\) )?pub struct (?:Pixels|GpuPixels)\b"
    r"|\bimpl(?:<[^>]*>)? Clone for (?:Pixels|GpuPixels)\b"
)


def raw_handle_rule(src: str, rel: str, home: str, pattern: re.Pattern, handle: str) -> list[str]:
    if rel == home:
        return []
    return [
        f"{src.count(chr(10), 0, m.start()) + 1}: `{m.group(0)}` keeps a GPU texture outside {home}; "
        f"hold it through {handle} so the registry can attribute the holder"
        for m in pattern.finditer(src)
    ]


def check_raw_pixel_rc(src: str, rel: str) -> list[str]:
    if rel == PIXELS_HOME:
        return []
    return [
        f"{src.count(chr(10), 0, m.start()) + 1}: `{m.group(0)}` keeps a decoded Texture outside {PIXELS_HOME}; "
        "hold it through yu_gfx::Pixels so the pixel registry can attribute the holder"
        for m in RAW_PIXEL_RC.finditer(src)
    ]


def check_raw_gpu_handle(src: str, rel: str) -> list[str]:
    return raw_handle_rule(src, rel, GPU_PIXELS_HOME, RAW_GPU_HANDLE, "GpuPixels")


def check_handle_clone(src: str, rel: str) -> list[str]:
    if rel not in HANDLE_HOMES:
        return []
    return [
        f"{src.count(chr(10), 0, m.start()) + 1}: `{m.group(0).splitlines()[0]}` gives a pixel handle a `Clone`; "
        "`share()` is the only copy because the call site is the ledger"
        for m in CLONE_ON_HANDLE.finditer(src)
    ]


def in_style_scope(rel: str) -> bool:
    parts = rel.split("/")
    if len(parts) < 3 or not rel.endswith(".rs"):
        return False
    if parts[0] == "crates":
        return parts[2] in ("src", "tests")
    if parts[0] == "macos":
        return parts[1] in ("src", "tools")
    if parts[0] == "windows":
        return parts[1] in ("src", "tests", "tools")
    if parts[0] == "switch":
        return parts[1] in ("src", "tests")
    return False


def main() -> int:
    parser = argparse.ArgumentParser(
        description=(
            "Check Euphoria Rust style rules (use-block blank lines, no glob imports, module header order, "
            "no imports through yu_vm/yu_engine re-exports, decoded Textures only through yu_gfx::Pixels)."
        ),
    )
    parser.add_argument("--check", action="store_true", help="Read-only check (default behaviour).")
    parser.add_argument(
        "--fix-header-order",
        action="store_true",
        help="Rewrite scattered file-level mod/use items into module header position in place (manual use on a clean branch).",
    )
    parser.add_argument("--root", default=str(ROOT))
    parser.add_argument("files", nargs="*", help="Optional specific .rs files to check.")
    args = parser.parse_args()

    root = Path(args.root).resolve()
    reexports = {} if args.fix_header_order else collect_reexports(root)
    if args.files:
        rel_files = []
        for item in args.files:
            p = Path(item)
            resolved = p.resolve() if p.is_absolute() else (root / p).resolve()
            try:
                rel = resolved.relative_to(root).as_posix()
            except ValueError:
                continue
            if rel.endswith(".rs") and (root / rel).is_file():
                rel_files.append(rel)
    else:
        listed = subprocess.run(
            ["git", "ls-files", "--cached", "--others", "--exclude-standard", "--", "*.rs"],
            cwd=str(root),
            check=True,
            capture_output=True,
            text=True,
        ).stdout.splitlines()
        rel_files = sorted({rel for rel in listed if (root / rel).is_file()})

    bad = False
    for rel in rel_files:
        path = root / rel
        try:
            src = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as exc:
            print(f"{rel}: cannot read ({exc})")
            if not args.fix_header_order:
                bad = True
            continue

        try:
            if args.fix_header_order:
                if in_style_scope(rel):
                    out, changed = reorder_top_level(src)
                    if changed:
                        path.write_text(out, encoding="utf-8")
                        print(f"reordered header items: {rel}")
                continue

            parsed = ParsedSource(src)
            use_problems = check_use_style(parsed) if in_style_scope(rel) else check_glob_only(parsed)
            problems = (
                use_problems
                + check_super_paths(parsed)
                + check_reexport_imports(parsed, rel, reexports)
                + check_raw_pixel_rc(src, rel)
                + check_raw_gpu_handle(src, rel)
                + check_handle_clone(src, rel)
            )
            if in_style_scope(rel):
                _, changed = reorder_top_level(src)
                if changed:
                    mis_line = first_misplaced_import_line(src)
                    problems.append(
                        f"{mis_line}: file-level mod/use items are not grouped in header order; "
                        "keep mod declarations above use items at module top "
                        "(run `python3 tools/euphoria_rust_style_check.py --fix-header-order` on a clean branch)"
                    )
            if problems:
                bad = True
                for line_problem in problems:
                    print(f"{rel}:{line_problem}")
        except Exception as exc:
            print(f"{rel}: unable to parse source ({exc})")
            if not args.fix_header_order:
                bad = True

    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
