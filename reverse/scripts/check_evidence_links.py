#!/usr/bin/env python3
"""Link check between reverse/evidence and the Rust tests (the RE-EUPHORIA verification guard, used as the
phase Ⅰ worklist).

Debt classes:
  no-consumer   an evidence file listed in reverse/README.md (or present in evidence/) that no
                Rust source reads (include_str!/include_bytes! of that file name)
  hand-copied   a Rust test whose name says it matches 0474/Unicorn vectors but whose body reads
                no evidence file (its expectations were typed in by hand)
Exit status is non-zero when either list is non-empty, so the check can gate a commit.

Parsing notes: Rust sources are scanned with a comment/string-aware state machine (line and
nested block comments are blanked, raw strings r#"..."# and char literals are handled), evidence
consumption is resolved through concat!(...) literal joining, and function bodies are extracted
by brace matching so pub(super)/async/nested functions and extra attributes between #[test] and
fn are all found. Helper calls are followed within the same file and crate up to depth 3.
"""

import argparse
import json
import re
import sys
from pathlib import Path

from common import EVIDENCE_ROOT, REVERSE_ROOT

ENGINE = REVERSE_ROOT.parent / "crates"
SKIP_EVIDENCE = {
    "SHA256SUMS",
    "corpus_coverage_audit.json",
    "corpus",
    "sdk_game_map.json",
    "strict-review-summary.json",
    "target_commands.tsv",
    "target_sites.tsv",
    "w0_copy_sites.tsv",
    "w0_copy_sites.json",
    "sd_calls.tsv",
    "system_lets.tsv",
    "font_commands.tsv",
    "RESIZE-VECTORS.txt",
    "SIZE-VECTORS.txt",
    "cgact_pixels_game.tsv",
}

MAX_LINK_DEPTH = 3


def rust_sources():
    for path in sorted(ENGINE.rglob("*.rs")):
        if "target" in path.parts or "third_party" in path.parts:
            continue
        yield path


def strip_rust(text):
    """Blank comments in both outputs; additionally blank string/char literal contents in the
    second. Newlines are preserved so offsets and line numbers stay valid."""
    kept = list(text)
    bare = list(text)
    i = 0
    n = len(text)

    def blank(start, end, keep_string):
        for j in range(start, end):
            if bare[j] != "\n":
                bare[j] = " "
            if not keep_string and kept[j] != "\n":
                kept[j] = " "

    while i < n:
        ch = text[i]
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            end = text.find("\n", i)
            end = n if end == -1 else end
            blank(i, end, False)
            i = end
        elif ch == "/" and i + 1 < n and text[i + 1] == "*":
            depth = 1
            j = i + 2
            while j < n and depth:
                if text.startswith("/*", j):
                    depth += 1
                    j += 2
                elif text.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            blank(i, j, False)
            i = j
        elif ch == "r" and i + 1 < n and (text[i + 1] == '"' or text[i + 1] == "#"):
            j = i + 1
            hashes = 0
            while j < n and text[j] == "#":
                hashes += 1
                j += 1
            if j < n and text[j] == '"':
                closer = '"' + "#" * hashes
                end = text.find(closer, j + 1)
                end = n if end == -1 else end + len(closer)
                blank(i, end, True)
                i = end
            else:
                i += 1
        elif ch == '"':
            j = i + 1
            while j < n:
                if text[j] == "\\":
                    j += 2
                elif text[j] == '"':
                    j += 1
                    break
                else:
                    j += 1
            blank(i, j, True)
            i = j
        elif ch == "'":
            if i + 2 < n and text[i + 1] == "\\":
                j = i + 2
                while j < n and text[j] != "'":
                    j += 1
                blank(i, j + 1, True)
                i = j + 1
            elif i + 2 < n and text[i + 2] == "'":
                blank(i, i + 3, True)
                i += 3
            else:
                i += 1
        else:
            i += 1
    return "".join(kept), "".join(bare)


def match_parens(text, open_index):
    depth = 0
    for j in range(open_index, len(text)):
        if text[j] == "(":
            depth += 1
        elif text[j] == ")":
            depth -= 1
            if depth == 0:
                return j
    return len(text) - 1


def evidence_names(kept, bare):
    names = set()
    notes = set()
    for match in re.finditer(r"\b(?:evidence|evidence_json|repo_str|repo_bytes|repo_json)!\s*\(", bare):
        open_index = bare.index("(", match.start())
        close_index = match_parens(bare, open_index)
        block = kept[open_index + 1 : close_index]
        literals = re.findall(r'"([^"]*)"', block)
        if len(literals) == 1:
            names.add(literals[0])
        elif literals:
            names.add("".join(literals))
            notes.add("evidence macro with concat!-joined literal argument")
        else:
            notes.add("evidence macro call without a string literal argument (unresolved)")
    for match in re.finditer(r"\bconcat!\s*\(", bare):
        open_index = bare.index("(", match.start())
        close_index = match_parens(bare, open_index)
        joined = "".join(re.findall(r'"([^"]*)"', kept[open_index + 1 : close_index]))
        if "evidence/" in joined:
            name = joined.rsplit("evidence/", 1)[1]
            if name:
                names.add(name)
    for literal in re.findall(r'"([^"]*evidence/[^"]*)"', kept):
        name = literal.rsplit("evidence/", 1)[1]
        if name:
            names.add(name)
    discarded = {name for name in names if re.search(r"[\s{}]", name)}
    if discarded:
        notes.add("discarded %d dynamic evidence path(s) containing braces/whitespace" % len(discarded))
    names -= discarded
    return names, sorted(notes)


FN_RE = re.compile(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)")


class FnInfo:
    __slots__ = ("name", "kw_start", "body_start", "body_end", "is_test")

    def __init__(self, name, kw_start, body_start, body_end, is_test):
        self.name = name
        self.kw_start = kw_start
        self.body_start = body_start
        self.body_end = body_end
        self.is_test = is_test


def extract_functions(bare):
    functions = []
    for match in FN_RE.finditer(bare):
        i = match.end()
        while i < len(bare) and bare[i] in " \t\n":
            i += 1
        if i < len(bare) and bare[i] == "<":
            depth = 0
            while i < len(bare):
                if bare[i] == "<":
                    depth += 1
                elif bare[i] == ">":
                    depth -= 1
                    if depth == 0:
                        i += 1
                        break
                i += 1
            while i < len(bare) and bare[i] in " \t\n":
                i += 1
        if i >= len(bare) or bare[i] != "(":
            continue
        i = match_parens(bare, i) + 1
        while i < len(bare) and bare[i] != "{" and bare[i] != ";":
            i += 1
        if i >= len(bare) or bare[i] != "{":
            continue
        depth = 0
        end = i
        while end < len(bare):
            if bare[end] == "{":
                depth += 1
            elif bare[end] == "}":
                depth -= 1
                if depth == 0:
                    break
            end += 1
        line_start = bare.rfind("\n", 0, match.start()) + 1
        is_test = False
        for back in range(10):
            prev_end = line_start - 1
            if prev_end <= 0:
                break
            prev_start = bare.rfind("\n", 0, prev_end) + 1
            line = bare[prev_start:prev_end].strip()
            if not line:
                line_start = prev_start
                continue
            if line.startswith("#") and line.endswith("]"):
                if re.fullmatch(r"#\[\s*test\s*\]", line):
                    is_test = True
                line_start = prev_start
                continue
            break
        functions.append(FnInfo(match.group(1), match.start(), i, end, is_test))
    return functions


CALL_RE = re.compile(r"\b([a-z][a-z0-9_]*)\s*\(")
CALL_STOPWORDS = {
    "if", "for", "while", "match", "loop", "return", "break", "continue", "in",
    "assert", "assert_eq", "assert_ne", "panic", "vec", "format", "write", "writeln",
    "debug_assert", "debug_assert_eq", "unreachable", "todo", "unimplemented", "matches",
}


def collect_audit():
    assert ENGINE.is_dir(), f"missing engine sources: {ENGINE}"
    sources = {}
    for path in rust_sources():
        text = path.read_text(encoding="utf-8", errors="replace")
        kept, bare = strip_rust(text)
        sources[path] = (text, kept, bare)

    included = set()
    notes = set()
    for path, (_, kept, bare) in sources.items():
        names, found_notes = evidence_names(kept, bare)
        included.update(names)
        notes.update(found_notes)

    stems = {}
    for path in sorted(EVIDENCE_ROOT.iterdir()):
        if (
            not path.is_file()
            or path.name in SKIP_EVIDENCE
            or path.name.endswith(".flat.tsv")
        ):
            continue
        stem = path.name.rsplit(".", 1)[0]
        stems.setdefault(stem, []).append(path.name)
    consumed_stems = set()
    for name in included:
        stem = (
            name[: -len(".flat.tsv")]
            if name.endswith(".flat.tsv")
            else name.rsplit(".", 1)[0]
        )
        consumed_stems.add(stem)
    evidence = sorted(stems)
    no_consumer = [name for name in evidence if name not in consumed_stems]

    functions_by_file = {}
    name_index = {}
    for path, (_, _, bare) in sources.items():
        functions = extract_functions(bare)
        functions_by_file[path] = functions
        for info in functions:
            name_index.setdefault(info.name, []).append((path, info))

    def crate_of(path):
        parts = path.parts
        return parts[parts.index("crates") + 1] if "crates" in parts else ""

    def body_reads_evidence(path, info):
        body = sources[path][1][info.body_start : info.body_end]
        return any(tok in body for tok in ("evidence!", "evidence_json!", "repo_json!", "evidence/"))

    def linked(path, name, depth, visited):
        if (path, name) in visited or depth > MAX_LINK_DEPTH:
            return False
        visited.add((path, name))
        candidates = [
            (p, info) for p, info in name_index.get(name, []) if p == path
        ] or [
            (p, info)
            for p, info in name_index.get(name, [])
            if crate_of(p) == crate_of(path)
        ]
        for cand_path, info in candidates:
            if body_reads_evidence(cand_path, info):
                return True
        for cand_path, info in candidates:
            body = sources[cand_path][2][info.body_start : info.body_end]
            for callee in sorted(set(CALL_RE.findall(body)) - CALL_STOPWORDS):
                if callee in name_index and linked(cand_path, callee, depth + 1, visited):
                    return True
        return False

    hand_copied = []
    name_pattern = re.compile(r"0474|unicorn", re.I)
    for path, functions in functions_by_file.items():
        for info in functions:
            if not info.is_test or not name_pattern.search(info.name):
                continue
            if not linked(path, info.name, 0, set()):
                line = sources[path][0].count("\n", 0, info.kw_start) + 1
                hand_copied.append(
                    {
                        "file": path.relative_to(REVERSE_ROOT.parent).as_posix(),
                        "line": line,
                        "test_fn": info.name,
                    }
                )
    hand_copied.sort(key=lambda item: (item["file"], item["line"]))

    return {
        "engine_dir": "crates",
        "evidence_files_count": len(evidence),
        "read_by_rust_count": len(evidence) - len(no_consumer),
        "no_consumer_count": len(no_consumer),
        "no_consumer": no_consumer,
        "hand_copied_count": len(hand_copied),
        "hand_copied": hand_copied,
        "skip_evidence_count": len(SKIP_EVIDENCE),
        "parser_notes": sorted(notes),
    }


def write_json(report, path):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(report, sort_keys=True, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--json-out", metavar="PATH", help="write the machine JSON audit report to PATH")
    parser.add_argument(
        "--write-claims",
        action="store_true",
        help="write the audit to reverse/claims/evidence_links_audit.json",
    )
    parser.add_argument(
        "--exit-zero-audit",
        action="store_true",
        help="always exit 0 (audit mode); default keeps the debt-gating exit code",
    )
    args = parser.parse_args(argv)

    report = collect_audit()

    wrote = []
    if args.json_out:
        write_json(report, Path(args.json_out))
        wrote.append(f"json-out {args.json_out}")
    if args.write_claims:
        write_json(report, REVERSE_ROOT / "claims" / "evidence_links_audit.json")
        wrote.append("write-claims reverse/claims/evidence_links_audit.json")
    print("mode: " + ("; ".join(wrote) if wrote else "text audit only (no files written)"))

    print(
        f"evidence files: {report['evidence_files_count']}; read by Rust: {report['read_by_rust_count']}"
    )
    for name in report["no_consumer"]:
        print(f"  no-consumer  {name}")
    print(f"0474/unicorn-named tests without an evidence read: {report['hand_copied_count']}")
    for item in report["hand_copied"]:
        print(f"  hand-copied  {item['file']}:{item['line']} {item['test_fn']}")
    debt = report["no_consumer_count"] or report["hand_copied_count"]
    return 0 if args.exit_zero_audit else (1 if debt else 0)


if __name__ == "__main__":
    sys.exit(main())
