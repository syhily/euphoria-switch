#!/usr/bin/env python3
"""Migration planner for hand-copied 0474/Unicorn tests reported by check_evidence_links.py.

For every hand-copied test the planner extracts the asserted literals and the test-name tokens,
indexes the JSON leaves of reverse/evidence/*.json (files up to 5 MB; files over 10 MB are
skipped and listed), and proposes the strongest candidate evidence binding with a verified
JSON key path. confidence=high requires an on-disk JSON, a walked key path whose value equals a
non-trivial asserted literal, thematic token overlap, and serde_json in the crate's
dev-dependencies (otherwise the item is downgraded to medium). Unified-diff previews for
high-confidence items are written under reverse/.work/rust_binding_preview/ only; crates/ is
never modified (there is no apply mode). Exit status is always 0.
"""

import argparse
import difflib
import json
import re
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT_DIR))

import check_evidence_links as cel

REPO_ROOT = cel.REVERSE_ROOT.parent
EVIDENCE_DIR = cel.EVIDENCE_ROOT
MAX_INDEX_BYTES = 5 * 1024 * 1024
MAX_FILE_BYTES = 10 * 1024 * 1024
MAX_PATHS_PER_VALUE = 200
MAX_LITERAL_SAMPLE = 8

GENERIC_TOKENS = {
    "test", "matches", "match", "unicorn", "vectors", "vector", "original",
    "engine", "behavior", "behaviour", "semantics", "the", "and", "for", "with",
    "from", "to", "is", "are", "on", "in", "of", "a", "an", "same", "real",
    "474", "0474", "per", "like", "every",
}

NUMBER_RE = re.compile(r"(?<![\w.])-?(?:0x[0-9a-fA-F]+|\d[\d_]*(?:\.\d+)?)")
STRING_RE = re.compile(r'"([^"\\\n]{3,})"')
COMMAND_RE = re.compile(r"\b([A-Z][A-Z0-9_]{2,})\b")
TRIVIAL_NUMBERS = {"0", "1", "2", "-1"}


def test_tokens(name):
    return sorted(
        token for token in name.lower().split("_") if token and token not in GENERIC_TOKENS
    )


def distinctive_literals(body):
    numbers = set()
    for raw in NUMBER_RE.findall(body):
        cleaned = raw.replace("_", "")
        if cleaned in TRIVIAL_NUMBERS:
            continue
        try:
            value = int(cleaned, 0) if not "." in cleaned else float(cleaned)
        except ValueError:
            continue
        if abs(value) <= 2:
            continue
        numbers.add(value)
    strings = {
        s for s in STRING_RE.findall(body) if "{" not in s and "}" not in s and len(s) >= 4
    }
    return numbers, strings


def command_tokens(body):
    return sorted(set(COMMAND_RE.findall(body)))


def index_json_leaves(node, prefix, index, caps):
    if isinstance(node, dict):
        for key in sorted(node):
            index_json_leaves(node[key], f"{prefix}.{key}" if prefix else key, index, caps)
    elif isinstance(node, list):
        for i, value in enumerate(node):
            index_json_leaves(value, f"{prefix}[{i}]", index, caps)
    elif isinstance(node, bool) or node is None:
        return
    else:
        bucket = index.setdefault(node, [])
        if len(bucket) < MAX_PATHS_PER_VALUE:
            bucket.append(prefix)
        caps[0] += 1


def walk_path(node, path):
    for token in re.findall(r"[^.[\]]+|\[\d+\]", path):
        if token.startswith("["):
            node = node[int(token[1:-1])]
        else:
            node = node[token]
    return node


def json_pointer(path):
    out = []
    for part in re.findall(r"[^.\[\]]+|\[\d+\]", path):
        if part.startswith("["):
            out.append(part[1:-1])
        else:
            out.append(part)
    return "/" + "/".join(out)


def load_evidence_jsons():
    skipped_large = []
    indexed = {}
    themes = {}
    for path in sorted(EVIDENCE_DIR.glob("*.json")):
        size = path.stat().st_size
        rel = f"reverse/evidence/{path.name}"
        if size > MAX_FILE_BYTES:
            skipped_large.append(rel)
            continue
        themes[rel] = sorted(t for t in path.stem.lower().split("_") if t)
        if size > MAX_INDEX_BYTES:
            continue
        data = json.loads(path.read_text(encoding="utf-8"))
        index = {}
        index_json_leaves(data, "", index, [0])
        indexed[rel] = (data, index)
    return indexed, themes, skipped_large


def crate_info(test_file):
    crate_dir = REPO_ROOT / test_file.split("/")[0] / test_file.split("/")[1]
    cargo = crate_dir / "Cargo.toml"
    name = crate_dir.name
    has_serde_json = False
    if cargo.is_file():
        text = cargo.read_text(encoding="utf-8")
        name_match = re.search(r'(?m)^name\s*=\s*"([^"]+)"', text)
        if name_match:
            name = name_match.group(1)
        dev = re.search(r"(?ms)^\[dev-dependencies\](.*?)^\[", text + "\n[")
        has_serde_json = bool(dev and re.search(r'(?m)^serde_json\b', dev.group(1)))
    rel = Path(test_file).relative_to(crate_dir.relative_to(REPO_ROOT).parent / crate_dir.name)
    parts = rel.parts
    if parts[0] == "tests":
        target = parts[1][:-3] if parts[1].endswith(".rs") else parts[1]
    else:
        target = "unit_tests_in_src"
    return name, target, has_serde_json


WEAK_STEM_TOKENS = {"command", "vectors", "vector", "game", "diff", "sdk", "table"}

ENGINE_API_RE = re.compile(
    r"\b[A-Z][A-Za-z0-9]+::new\(|\b(?:SoftRenderer|WgpuRenderer|GfxState|ExecState|"
    r"VarSpace|Texture|TextureStore|Mixer|VarRef)\b"
)


def body_calls(body):
    calls = sorted(set(re.findall(r"\b(yu_[a-z0-9_]+(?:::[a-z0-9_]+)+)", body)))
    runs_engine = bool(calls or ENGINE_API_RE.search(body))
    fixture = bool(
        re.search(r"include_bytes!|repo_bytes!|\.ypf|Codec|MemSource|read_to_string", body)
    )
    return calls, runs_engine, fixture


def find_function(test_file, test_fn):
    path = REPO_ROOT / test_file
    if not path.is_file():
        return "", "", None
    text = path.read_text(encoding="utf-8", errors="replace")
    kept, bare = cel.strip_rust(text)
    for info in cel.extract_functions(bare):
        if info.name == test_fn:
            return text, kept[info.body_start : info.body_end], info
    return text, "", None


def plan_item(entry, indexed, themes):
    test_file, test_fn, line = entry["file"], entry["test_fn"], entry["line"]
    crate, target, has_serde_json = crate_info(test_file)
    text, body, info = find_function(test_file, test_fn)
    if info is None:
        return {
            "crate": crate,
            "test_target": target,
            "test_file": test_file,
            "line": line,
            "test_fn": test_fn,
            "candidate_evidence_json": None,
            "candidate_json_path_or_key": None,
            "confidence": "unmatched",
            "reason": "test function body could not be located in the source file",
            "matched_literals_sample": [],
            "recommendation": "rename_test_drop_unicorn_0474_claim",
        }
    tokens = set(test_tokens(test_fn))
    tokens |= {t.lower() for t in command_tokens(body)}
    numbers, strings = distinctive_literals(body)
    literals = numbers | strings

    best = None
    best_score = None
    best_hits = []
    best_overlap = []
    for rel, stem_tokens in themes.items():
        overlap = sorted(tokens & set(stem_tokens))
        hits = []
        if rel in indexed:
            _, index = indexed[rel]
            for literal in sorted(literals, key=str):
                for leaf_path in index.get(literal, [])[:3]:
                    hits.append((literal, leaf_path))
        score = (
            len([t for t in overlap if t not in WEAK_STEM_TOKENS]),
            len(hits),
            len(overlap),
        )
        if score > (0, 0, 0) and (best_score is None or score > best_score):
            best, best_score, best_hits, best_overlap = rel, score, hits, overlap

    calls, runs_engine, fixture = body_calls(body)
    item = {
        "crate": crate,
        "test_target": target,
        "test_file": test_file,
        "line": line,
        "test_fn": test_fn,
        "candidate_evidence_json": None,
        "candidate_json_path_or_key": None,
        "confidence": "unmatched",
        "reason": "",
        "matched_literals_sample": [],
        "recommendation": "rename_test_drop_unicorn_0474_claim",
    }

    def fresh_vector_reason(prefix):
        if fixture:
            detail = "the body parses a binary fixture (include_bytes!/repo_bytes!/Codec)"
            recommendation = "record_new_vector"
        elif runs_engine:
            detail = f"the body runs the Rust engine (calls: {calls[:4] or ['engine API types']})"
            recommendation = "record_new_vector"
        else:
            detail = "the body neither runs engine code nor parses a fixture, so the 0474/unicorn claim in the name is unsupported"
            recommendation = "rename_test_drop_unicorn_0474_claim"
        return f"{prefix}; {detail}", recommendation

    if best is None:
        item["reason"], item["recommendation"] = fresh_vector_reason(
            "no evidence JSON shares name/command tokens or asserted literals"
        )
        return item

    item["candidate_evidence_json"] = best
    verified_path = None
    verified_value = None
    if best in indexed:
        data, _ = indexed[best]
        for literal, leaf_path in best_hits:
            try:
                if walk_path(data, leaf_path) == literal:
                    verified_path, verified_value = leaf_path, literal
                    break
            except (KeyError, IndexError, TypeError):
                continue
    sample = [f"{lit!r} at {path}" for lit, path in best_hits[:MAX_LITERAL_SAMPLE]]
    item["matched_literals_sample"] = sample

    strong_overlap = [t for t in best_overlap if t not in WEAK_STEM_TOKENS]
    if verified_path is not None and strong_overlap:
        item["candidate_json_path_or_key"] = verified_path
        item["confidence"] = "high"
        item["recommendation"] = "bind_existing_vector"
        item["reason"] = (
            f"token overlap {strong_overlap}; literal {verified_value!r} verified at "
            f"{verified_path} by walking the loaded JSON"
        )
        if not has_serde_json:
            item["confidence"] = "medium"
            item["reason"] += "; serde_json not in crate dev-dependencies"
    elif strong_overlap:
        item["confidence"] = "medium"
        item["recommendation"] = "bind_existing_vector"
        item["reason"] = (
            f"thematic filename match on tokens {strong_overlap}"
            + (
                f"; {len(best_hits)} literal hit(s) but none tied to the test subject tokens"
                if best_hits
                else "; no asserted literal found in the candidate JSON"
            )
        )
    elif best_overlap:
        item["confidence"] = "low"
        item["reason"] = (
            f"weak filename-only hint via generic tokens {best_overlap}; "
            f"{len(best_hits)} literal hit(s)"
        )
        if verified_path is not None:
            item["candidate_json_path_or_key"] = verified_path
            item["reason"] += f"; literal {verified_value!r} verified at {verified_path}"
        item["reason"], item["recommendation"] = fresh_vector_reason(item["reason"])
    else:
        item["confidence"] = "low"
        item["reason"] = (
            f"weak literal-only hint ({len(best_hits)} hit(s)) without filename/semantic overlap"
        )
        if verified_path is not None:
            item["candidate_json_path_or_key"] = verified_path
            item["reason"] += f"; literal {verified_value!r} verified at {verified_path}"
        item["reason"], item["recommendation"] = fresh_vector_reason(item["reason"])
    return item


def preview_patch(item, indexed):
    test_file = REPO_ROOT / item["test_file"]
    lines = test_file.read_text(encoding="utf-8").splitlines(keepends=True)
    text, body, info = find_function(item["test_file"], item["test_fn"])
    data, _ = indexed[item["candidate_evidence_json"]]
    value = walk_path(data, item["candidate_json_path_or_key"])
    literal = json.dumps(value) if isinstance(value, str) else str(value)
    body_start_line = text.count("\n", 0, info.body_start)
    rel_line = None
    body_text_lines = text.splitlines(keepends=True)
    needle = re.compile(r"(?<![\w.])" + re.escape(literal) + r"(?![\w.])")
    for lineno in range(body_start_line, len(body_text_lines)):
        if lineno >= len(body_text_lines):
            break
        if needle.search(body_text_lines[lineno]):
            rel_line = lineno
            break
    if rel_line is None:
        return None
    indent = re.match(r"\s*", body_text_lines[rel_line]).group(0)
    pointer = json_pointer(item["candidate_json_path_or_key"])
    binding = (
        f'{indent}let evidence: serde_json::Value = serde_json::from_str(include_str!(concat!('
        f'env!("CARGO_MANIFEST_DIR"), "/../../{item["candidate_evidence_json"]}")))'
        f".expect(\"evidence JSON parses\");\n"
        f'{indent}let expected = evidence.pointer("{pointer}").cloned()'
        f".expect(\"{item['candidate_json_path_or_key']}\");\n"
    )
    if isinstance(value, str):
        accessor = "expected.as_str().unwrap()"
    elif isinstance(value, float):
        accessor = "expected.as_f64().unwrap()"
    else:
        accessor = "expected.as_i64().unwrap()"
    new_lines = list(lines)
    new_lines[rel_line : rel_line + 1] = binding.splitlines(keepends=True) + [
        needle.sub(accessor, lines[rel_line], count=1)
    ]
    return "".join(
        difflib.unified_diff(
            lines,
            new_lines,
            fromfile=f"a/{item['test_file']}",
            tofile=f"b/{item['test_file']}",
            n=3,
        )
    )


def collect_plan(preview_dir):
    audit = cel.collect_audit()
    indexed, themes, skipped_large = load_evidence_jsons()
    items = [
        plan_item(entry, indexed, themes) for entry in audit["hand_copied"]
    ]
    items.sort(key=lambda item: (item["test_file"], item["line"]))

    crates_lacking = sorted(
        {
            item["crate"]
            for item in items
            if "serde_json not in crate dev-dependencies" in item["reason"]
        }
    )
    summary = {
        "hand_copied_total": len(items),
        "high": sum(1 for i in items if i["confidence"] == "high"),
        "medium": sum(1 for i in items if i["confidence"] == "medium"),
        "low": sum(1 for i in items if i["confidence"] == "low"),
        "unmatched": sum(1 for i in items if i["confidence"] == "unmatched"),
        "recommendations": {},
        "crates_lacking_serde_json": crates_lacking,
    }
    for item in items:
        summary["recommendations"][item["recommendation"]] = (
            summary["recommendations"].get(item["recommendation"], 0) + 1
        )

    preview_dir.mkdir(parents=True, exist_ok=True)
    high_items = [item for item in items if item["confidence"] == "high"]
    patches_by_crate = {}
    for item in high_items:
        patch = preview_patch(item, indexed)
        if patch:
            patches_by_crate.setdefault(item["crate"], []).append(patch)
    for crate, patches in sorted(patches_by_crate.items()):
        (preview_dir / f"{crate}.patch").write_text("".join(patches), encoding="utf-8")
    if patches_by_crate:
        (preview_dir / "all_high_confidence.patch").write_text(
            "".join(patch for patches in patches_by_crate.values() for patch in patches),
            encoding="utf-8",
        )

    plan = {
        "summary": summary,
        "skipped_large_files": skipped_large,
        "items": items,
    }
    return audit, plan


def write_json(payload, path):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(payload, sort_keys=True, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--write-claims",
        action="store_true",
        help="write claims/evidence_links_audit.json and claims/rust_test_binding_plan.json",
    )
    parser.add_argument(
        "--preview-dir",
        default=str(cel.REVERSE_ROOT / ".work" / "rust_binding_preview"),
        help="directory for unified-diff previews (default reverse/.work/rust_binding_preview)",
    )
    args = parser.parse_args(argv)

    if __import__("os").environ.get("ALLOW_CRATES_CHANGES") == "true":
        print("note: ALLOW_CRATES_CHANGES is set, but this script has no apply mode; previews only")
    audit, plan = collect_plan(Path(args.preview_dir))

    if args.write_claims:
        write_json(audit, cel.REVERSE_ROOT / "claims" / "evidence_links_audit.json")
        write_json(plan, cel.REVERSE_ROOT / "claims" / "rust_test_binding_plan.json")
        print("wrote reverse/claims/evidence_links_audit.json")
        print("wrote reverse/claims/rust_test_binding_plan.json")
    print(f"previews (high-confidence only, crates/ untouched): {args.preview_dir}")

    summary = plan["summary"]
    print(
        "hand-copied tests: {hand_copied_total}; high: {high}; medium: {medium}; "
        "low: {low}; unmatched: {unmatched}".format(**summary)
    )
    for item in plan["items"]:
        print(
            f"  {item['confidence']:9s} {item['test_file']}:{item['line']} {item['test_fn']}"
            f" -> {item['candidate_evidence_json']} ({item['recommendation']})"
        )
    if plan["skipped_large_files"]:
        print("skipped large evidence files: " + ", ".join(plan["skipped_large_files"]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
