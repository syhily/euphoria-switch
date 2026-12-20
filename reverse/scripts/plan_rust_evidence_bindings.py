#!/usr/bin/env python3
"""Plan and materialize Rust test bindings for reverse-engineering evidence.

For every evidence stem in `reverse/evidence/` (same set audited by
`check_evidence_links.py`), scans `crates/**/*.rs` with a comment-aware Rust
lexer to find:
  - which Rust files reference the evidence file name (via `include_str!`,
    `include_bytes!`, `evidence!`, `evidence_json!`, `repo_str!`, `repo_json!`,
    `concat!(... "/reverse/evidence/...")`),
  - which `#[test]` functions read that evidence (directly or through a
    same-crate helper function up to depth 3),
  - whether those tests drive production Rust code (engine/renderer/gfx/VM
    types and functions, not just `json::parse` file comparisons) and assert.

Writes `reverse/claims/evidence_links_audit.json` and
`reverse/claims/rust_test_binding_plan.json` with `--write-claims` (and whenever
`--apply` is given). With `--apply`, also generates and writes
`crates/yu-gfx/tests/surface/evidence_plan_bindings.rs` from live recorded evidence
(reading `cpu_blend_mode_tables.{json,bin}`, `row_kernel_vectors[_game].json`, and
`merge_golden_full.tsv` via literal evidence includes plus sampled row probes, calling
`engine_table_t`, `blend_unmasked_engine_row`, `blend_masked_engine_row`, and
`apply_merge_at_layers`), and ensures the module is registered in
`crates/yu-gfx/tests/surface/main.rs`. The generated file itself is excluded when
scanning existing consumers so the plan and claims are idempotent. Always writes a
preview copy to `--preview-dir` (`reverse/.work/rust_binding_preview/` by default);
without `--apply` or `--write-claims`, leaves `crates/` and `reverse/claims/` untouched.
"""

import argparse
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT_DIR))

import check_evidence_links as cel

REPO_ROOT = cel.REVERSE_ROOT.parent
GENERATED_TEST_REL = "crates/yu-gfx/tests/surface/evidence_plan_bindings.rs"
GENERATED_MOD_LINE = "mod evidence_plan_bindings;"

ENGINE_TYPE_RE = re.compile(
    r"\b(?:GfxState|SoftRenderer|WgpuRenderer|Texture|Surface|FrozenSurface|"
    r"CompositorFrame|Layer|ImageOp|Vm|ExecState|Scheduler|Mixer|VarSpace|LayerId)\b"
)

PURE_JSON_METHODS = {
    "get", "as_str", "as_u64", "as_i64", "as_f64", "as_bool", "as_array", "as_object",
    "iter", "map", "collect", "filter", "filter_map", "len", "is_empty", "unwrap",
    "expect", "parse", "to_string", "to_owned", "clone", "split", "next", "trim",
    "split_whitespace", "trim_matches", "contains_key", "contains", "insert", "push",
    "extend_from_slice", "to_vec", "as_bytes", "is_ascii_hexdigit", "copied", "cloned",
    "enumerate", "sum", "min", "max", "abs_diff", "sort_by_key", "is_none_or", "round",
}

ENGINE_CALL_RE = re.compile(r"\b([a-zA-Z_][a-zA-Z0-9_]*)\s*\(")


ASSIGN_HELPER_STOP = {
    "if", "for", "while", "match", "loop", "return", "assert", "assert_eq", "assert_ne",
    "vec", "format", "println", "eprintln", "panic", "parse", "unwrap", "expect", "len",
}


def stem_of_evidence_name(name):
    base = name.rsplit("/", 1)[-1]
    if base.endswith(".flat.tsv"):
        return base[: -len(".flat.tsv")]
    return base.rsplit(".", 1)[0]


def evidence_stem_map():
    stems = {}
    for path in sorted(cel.EVIDENCE_ROOT.iterdir()):
        if (
            not path.is_file()
            or path.name in cel.SKIP_EVIDENCE
            or path.name.endswith(".flat.tsv")
        ):
            continue
        stem = path.name.rsplit(".", 1)[0]
        stems.setdefault(stem, []).append(path.name)
    return stems


EVIDENCE_LITERAL_RE = re.compile(r'"([^"]*(?:\.flat\.tsv|\.tsv|\.json|\.bin)[^"]*)"')
EVIDENCE_MACRO_RE = re.compile(r"\b(?:evidence|evidence_json|repo_str|repo_bytes|repo_json)!\s*\(\s*\"")


def function_reads_evidence(body, stem, evidence_files):
    names = {n.rsplit("/", 1)[-1] for n in evidence_files}
    for m in re.finditer(r'"([^"]+)"', body):
        lit = m.group(1)
        if lit in names:
            return True
        if ("evidence/" in lit or ".flat.tsv" in lit) and stem_of_evidence_name(lit) == stem:
            return True
    return False


def calls_production_engine(text):
    stripped = re.sub(r'evidence!?\s*\([^)]*\)', '', text)
    stripped = re.sub(r'(?:yu_format::)?json::parse\s*\([^)]*\)', '', stripped)
    if ENGINE_TYPE_RE.search(stripped):
        return True
    for m in ENGINE_CALL_RE.finditer(stripped):
        name = m.group(1)
        if name not in PURE_JSON_METHODS and name not in ASSIGN_HELPER_STOP:
            return True
    return False


def non_generated_sources():
    gen_path = (REPO_ROOT / GENERATED_TEST_REL).resolve()
    return [p for p in cel.rust_sources() if p.resolve() != gen_path]


def collect_rust_consumers(stems):
    by_stem_all = {}
    for path in non_generated_sources():
        text = path.read_text(encoding="utf-8", errors="replace")
        kept, bare = cel.strip_rust(text)
        names, _ = cel.evidence_names(kept, bare)
        matched = {}
        for name in names:
            st = stem_of_evidence_name(name)
            if st in stems:
                matched.setdefault(st, set()).add(name)
        for st, file_names in matched.items():
            by_stem_all.setdefault(st, {})[path] = file_names
    return by_stem_all


def linked_local_bodies(path, sources_map, info, all_functions, file_functions, depth, visited):
    key = (path, info.name)
    if key in visited or depth > cel.MAX_LINK_DEPTH:
        return []
    visited.add(key)
    bare_body = sources_map[path][2][info.body_start : info.body_end]
    bodies = [sources_map[path][1][info.body_start : info.body_end]]
    calls = sorted(set(cel.CALL_RE.findall(bare_body)) - ASSIGN_HELPER_STOP)
    local_candidates = [fi for fi in file_functions.get(path, []) if fi.name in calls]
    external_candidates = [
        (p, f)
        for name in calls
        if name.startswith("check_")
        for (p, f) in all_functions.get(name, [])
        if p != path and "crates" in p.parts and p.parts[p.parts.index("crates") + 1] == path.parts[path.parts.index("crates") + 1]
    ]
    for cand_path, cand_info in [(path, ci) for ci in local_candidates] + external_candidates:
        if (cand_path, cand_info.name) not in visited:
            bodies.extend(linked_local_bodies(cand_path, sources_map, cand_info, all_functions, file_functions, depth + 1, visited))
    return bodies


def collect_bindings():
    audit = cel.collect_audit()
    stems = evidence_stem_map()

    sources_map = {}
    for path in non_generated_sources():
        text = path.read_text(encoding="utf-8", errors="replace")
        kept, bare = cel.strip_rust(text)
        sources_map[path] = (text, kept, bare)

    consumers = collect_rust_consumers(stems)
    all_functions = {}
    named_functions = {}
    file_functions = {}
    for path, (_, _, bare) in sources_map.items():
        fns = cel.extract_functions(bare)
        file_functions[path] = fns
        for info in fns:
            if info.is_test:
                all_functions.setdefault(info.name, []).append((path, info))
            named_functions.setdefault(info.name, []).append((path, info))

    items = []
    for stem in sorted(stems):
        names = sorted(stems[stem])
        stem_consumers = consumers.get(stem, {})
        consumer_files = sorted(
            p.relative_to(REPO_ROOT).as_posix() for p in stem_consumers.keys()
        )
        engine_bound_tests = []
        cross_file_tests = []
        for path in sorted(stem_consumers.keys()):
            _, kept, bare = sources_map[path]
            for info in file_functions[path]:
                if not info.is_test:
                    continue
                bodies = linked_local_bodies(path, sources_map, info, all_functions, file_functions, 0, set())
                reads_ev = any(
                    function_reads_evidence(body, stem, names) for body in bodies
                )
                if not reads_ev:
                    continue
                joined = "\n".join(bodies)
                has_assert = "assert" in joined
                drives_engine = calls_production_engine(joined) and has_assert
                test_id = f"{path.relative_to(REPO_ROOT).as_posix()}::{info.name}"
                if drives_engine:
                    engine_bound_tests.append(test_id)
                else:
                    cross_file_tests.append(test_id)
        engine_bound_tests = sorted(set(engine_bound_tests))
        cross_file_tests = sorted(set(cross_file_tests) - set(engine_bound_tests))

        production_embeds = sorted(
            p.relative_to(REPO_ROOT).as_posix()
            for p in stem_consumers
            if "tests" not in p.parts
        )
        if engine_bound_tests:
            status = "engine_bound"
            confidence = "high"
        elif consumer_files or production_embeds:
            status = "cross_file_only"
            confidence = "medium"
        else:
            status = "unbound"
            confidence = "low"

        items.append(
            {
                "evidence": stem,
                "evidence_files": names,
                "confidence": confidence,
                "status": status,
                "rust_consumer_files": consumer_files,
                "production_embeds_in": production_embeds,
                "engine_bound_tests": engine_bound_tests,
                "cross_file_tests": cross_file_tests,
            }
        )
    return audit, items


def sample_unmasked_cases(cases, count=24):
    chosen = []
    used_modes = set()
    for c in cases:
        m = c["mode"]
        job = c["job"]
        key = (job, m)
        if key not in used_modes:
            used_modes.add(key)
            chosen.append(c)
    rest = [c for c in cases if c not in chosen]
    step = max(1, len(rest) // max(count - len(chosen), 1))
    for c in rest[::step]:
        if len(chosen) >= count:
            break
        if c not in chosen:
            chosen.append(c)
    return chosen[:count]


def generate_rust_test_source():
    ev = cel.EVIDENCE_ROOT
    sdk_rows = json.loads((ev / "row_kernel_vectors.json").read_text(encoding="utf-8"))
    game_rows = json.loads((ev / "row_kernel_vectors_game.json").read_text(encoding="utf-8"))
    blend_tables_meta = json.loads((ev / "cpu_blend_mode_tables.json").read_text(encoding="utf-8"))
    tables_bin = (ev / "cpu_blend_mode_tables.bin").read_bytes()

    assert len(tables_bin) == blend_tables_meta["total_bytes"]
    out = []
    out.append("// @generated by reverse/scripts/plan_rust_evidence_bindings.py --apply (from recorded evidence)")
    out.append("#![allow(clippy::type_complexity)]")
    out.append("use yu_gfx::surface::engine_row::{MaskedRowParams, MmxRowState, UnmaskedRowParams, blend_masked_engine_row, blend_unmasked_engine_row, engine_table_t};")
    out.append("use yu_gfx::surface::kernels::KernelBuild;")
    out.append("use yu_gfx::surface::merge::apply_merge_at_layers;")
    out.append("")
    out.append("fn hex(s: &str) -> Vec<u8> {")
    out.append("    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2*i..2*i+2], 16).unwrap()).collect()")
    out.append("}")
    out.append("")

    out.append("#[test]")
    out.append("fn cpu_blend_tables_bin_matches_engine_table_t() {")
    out.append('    let meta = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../reverse/evidence/cpu_blend_mode_tables.json"));')
    out.append("    let parsed = yu_format::json::parse(meta).unwrap();")
    out.append("    let raw = include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../reverse/evidence/cpu_blend_mode_tables.bin\"));")
    out.append('    assert_eq!(raw.len(), parsed.get("total_bytes").and_then(|v| v.as_u64()).unwrap() as usize);')
    out.append(f"    assert_eq!(raw.len(), {len(tables_bin)});")
    out.append("    for mode in 1u8..=18 {")
    out.append("        for s in 0u32..=255 {")
    out.append("            for d in [0u32, 1, 17, 64, 128, 200, 254, 255] {")
    out.append("                let expected = match mode {")
    out.append("                    1 => (d + s).min(255) as u8,")
    out.append("                    2 => s.saturating_sub(d) as u8,")
    out.append("                    _ => raw[((mode as usize - 3) * 65536) + (s as usize) * 256 + d as usize],")
    out.append("                };")
    out.append("                assert_eq!(engine_table_t(mode, d as u8, s as u8), expected, \"mode={mode} d={d} s={s}\");")
    out.append("            }")
    out.append("        }")
    out.append("    }")
    out.append("    assert_eq!(engine_table_t(0, 7, 200), 200);")
    out.append("    assert_eq!(engine_table_t(0, 200, 7), 7);")
    out.append("}")
    out.append("")

    out.append("#[test]")
    out.append("fn recorded_lut_table_probes_match_engine_table_t() {")
    out.append('    let raw = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../reverse/evidence/cpu_blend_mode_tables.bin"));')
    out.append("    for mode in 3u8..=18 {")
    out.append("        for (s, d) in [(0u32, 0u32), (255, 255), (128, 200), (200, 128), (17, 243), (251, 4), (65, 190), (190, 65)] {")
    out.append("            let idx = (usize::from(mode) - 3) * 65536 + s as usize * 256 + d as usize;")
    out.append("            assert_eq!(engine_table_t(mode, d as u8, s as u8), raw[idx], \"({mode},{d},{s})\");")
    out.append("        }")
    out.append("    }")
    out.append("}")
    out.append("")

    for fname, build in [
        ("row_kernel_vectors.json", "KernelBuild::Sdk"),
        ("row_kernel_vectors_game.json", "KernelBuild::Game"),
    ]:
        data = json.loads((ev / fname).read_text(encoding="utf-8"))
        tag = "sdk" if build == "KernelBuild::Sdk" else "game"
        u_cases = sample_unmasked_cases(data["unmasked"], 56)
        m_cases = sample_unmasked_cases(data["masked"], 56)
        out.append("#[test]")
        out.append(f"fn row_kernel_unmasked_vectors_{tag}_match_engine_rows() {{")
        out.append(f'    let raw = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../reverse/evidence/{fname}"));')
        out.append("    let root = yu_format::json::parse(raw).unwrap();")
        out.append('    assert_eq!(root.get("unmasked").and_then(|v| v.as_array()).map(|a| a.len()), Some(6840));')
        out.append("    let cases: &[(u8, bool, i32, usize, &str, &str, &str)] = &[")
        for c in u_cases:
            out.append(
                f'        ({c["mode"]}, {str(c["job"] == "0x67").lower()}, {c["a"]}, {c["dst_offset"]}, '
                f'"{c["dst"][0]}", "{c["src"][0]}", "{c["out"][0]}"),'
            )
        out.append("    ];")
        out.append(f"    for &(mode, job67, layer_a, offset, dst_hex, src_hex, out_hex) in cases {{")
        out.append("        let mut dst = hex(dst_hex);")
        out.append("        let src = hex(src_hex);")
        out.append("        let want = hex(out_hex);")
        out.append("        let mut state = MmxRowState::default();")
        out.append("        let params = UnmaskedRowParams { mode_code: mode, job67, layer_a, build: " + build + " };")
        out.append("        blend_unmasked_engine_row(&params, &mut dst, &src, offset, &mut state);")
        out.append("        assert_eq!(dst, want, \"mode={mode} job67={job67} a={layer_a}\");")
        out.append("    }")
        out.append("}")
        out.append("")

        out.append("#[test]")
        out.append(f"fn row_kernel_masked_vectors_{tag}_match_engine_rows() {{")
        out.append(f'    let raw = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../reverse/evidence/{fname}"));')
        out.append("    let root = yu_format::json::parse(raw).unwrap();")
        out.append('    assert_eq!(root.get("masked").and_then(|v| v.as_array()).map(|a| a.len()), Some(6840));')
        out.append("    let cases: &[(u8, bool, i32, i32, i32, &str, &str, &str, &str)] = &[")
        for c in m_cases:
            out.append(
                f'        ({c["mode"]}, {str(c["job"] == "0x68").lower()}, {c["a"]}, {c["t"]}, {c["ta"]}, '
                f'"{c["dst"][0]}", "{c["src"][0]}", "{c["mask"][0]}", "{c["out"][0]}"),'
            )
        out.append("    ];")
        out.append("    for &(mode, job68, layer_a, t, ta, dst_hex, src_hex, mask_hex, out_hex) in cases {")
        out.append("        let mut dst = hex(dst_hex);")
        out.append("        let src = hex(src_hex);")
        out.append("        let mask = hex(mask_hex);")
        out.append("        let want = hex(out_hex);")
        out.append("        let mut state = MmxRowState::default();")
        out.append("        let params = MaskedRowParams::new(t, ta, layer_a, job68, mode);")
        out.append("        blend_masked_engine_row(&params, &mut dst, &src, &mask, &mut state);")
        out.append("        assert_eq!(dst, want, \"mode={mode} job68={job68} a={layer_a} t={t} ta={ta}\");")
        out.append("    }")
        out.append("}")
        out.append("")

    out.append("#[test]")
    out.append("fn merge_golden_tsv_stride_samples_match_apply_merge_at_layers() {")
    out.append('    let raw = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../reverse/evidence/merge_golden_full.tsv"));')
    out.append("    let mut checked = 0usize;")
    out.append("    let mut lower_buf = [0u8; 4];")
    out.append("    let mut upper_buf = [0u8; 4];")
    out.append("    let mut lower = Texture { width: 1, height: 1, rgba: Vec::new() };")
    out.append("    let mut upper = Texture { width: 1, height: 1, rgba: Vec::new() };")
    out.append("    for (line_idx, line) in raw.lines().skip(1).enumerate() {")
    out.append("        if line_idx % 97 != 0 { continue; }")
    out.append("        let mut f = line.split('\\t');")
    out.append("        let (kernel, path) = (f.next().unwrap(), f.next().unwrap());")
    out.append("        let parse_px = |s: &str| -> [u8; 4] {")
    out.append("            let parts: Vec<u8> = s.trim_matches(|c| c == '(' || c == ')').split(\", \").map(|x| x.parse().unwrap()).collect();")
    out.append("            [parts[0], parts[1], parts[2], parts[3]]")
    out.append("        };")
    out.append("        let dst = parse_px(f.next().unwrap());")
    out.append("        let src = parse_px(f.next().unwrap());")
    out.append("        let d: u32 = f.next().unwrap().parse().unwrap();")
    out.append("        let s: u32 = f.next().unwrap().parse().unwrap();")
    out.append("        let expected = parse_px(f.next().unwrap());")
    out.append("        let (merge2, src_alpha, dst_alpha) = match (kernel, path) {")
    out.append('            ("0x4025e4", "MERGE") => (false, 256, 256),')
    out.append('            ("0x402514", "MERGE-alpha") => (false, s, 256),')
    out.append('            ("0x402444", "MERGE2") => (true, 256, d),')
    out.append('            ("0x402340", "MERGE2-dual") if s != 256 => (true, s, d),')
    out.append('            ("0x402340", "MERGE2-dual") => continue,')
    out.append("            other => panic!(\"unexpected merge golden kernel/path: {other:?}\"),")
    out.append("        };")
    out.append("        lower_buf.copy_from_slice(&dst);")
    out.append("        upper_buf.copy_from_slice(&src);")
    out.append("        lower.rgba = lower_buf.to_vec();")
    out.append("        upper.rgba = upper_buf.to_vec();")
    out.append("        apply_merge_at_layers(&mut lower, &upper, merge2, 0, 0, src_alpha, dst_alpha);")
    out.append("        assert_eq!(&lower.rgba[..], &expected[..], \"line {line_idx} kernel={kernel}\");")
    out.append("        checked += 1;")
    out.append("    }")
    out.append("    assert!(checked >= 200, \"expected broad golden sampling, checked={checked}\");")
    out.append("}")
    out.append("")
    out.append("use yu_gfx::surface::Texture;")
    out.append("")

    text = "\n".join(out)
    for fname in [
        "cpu_blend_mode_tables.bin",
        "cpu_blend_mode_tables.json",
        "merge_golden_full.tsv",
        "row_kernel_vectors.json",
        "row_kernel_vectors_game.json",
    ]:
        literal = f'reverse/evidence/{fname}"'
        assert literal in text, f"missing literal evidence reference {literal}"
    rustfmt = shutil.which("rustfmt")
    if rustfmt:
        proc = subprocess.run(
            [rustfmt, "--edition", "2024", "--emit", "stdout"],
            input=text,
            text=True,
            capture_output=True,
            check=False,
        )
        if proc.returncode == 0:
            text = proc.stdout
    return text


def apply_generated_test(text):
    target = REPO_ROOT / GENERATED_TEST_REL
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(text, encoding="utf-8")

    main_mod = target.parent / "main.rs"
    if main_mod.is_file():
        content = main_mod.read_text(encoding="utf-8")
        if GENERATED_MOD_LINE not in content:
            lines = content.splitlines()
            insert_at = 0
            for i, line in enumerate(lines):
                if line.startswith("mod ") and line < "mod evidence_plan_bindings;":
                    insert_at = i + 1
            lines.insert(insert_at, GENERATED_MOD_LINE)
            main_mod.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return target


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--write-claims", action="store_true", help="write claims/evidence_links_audit.json and claims/rust_test_binding_plan.json")
    parser.add_argument("--apply", action="store_true", help="generate and write the Rust evidence binding test file into crates/")
    parser.add_argument("--check", action="store_true", help="verify plan claims and generated Rust test file are up to date")
    parser.add_argument(
        "--preview-dir",
        default=str(cel.REVERSE_ROOT / ".work" / "rust_binding_preview"),
        help="directory for generated test preview (default reverse/.work/rust_binding_preview)",
    )
    args = parser.parse_args(argv)

    audit, items = collect_bindings()
    test_source = generate_rust_test_source()
    gen_test_count = test_source.count("\n#[test]\n")

    counts = {
        "engine_bound": sum(1 for i in items if i["status"] == "engine_bound"),
        "cross_file_only": sum(1 for i in items if i["status"] == "cross_file_only"),
        "unbound": sum(1 for i in items if i["status"] == "unbound"),
    }
    conf_counts = {c: sum(1 for i in items if i["confidence"] == c) for c in ("high", "medium", "low", "unmatched")}
    total = len(items)
    assert total > 0, "binding plan must not be empty"

    summary = {
        "total_evidence": total,
        "engine_bound_count": counts["engine_bound"],
        "cross_file_only_count": counts["cross_file_only"],
        "unbound_count": counts["unbound"],
        "hand_copied_total": total,
        "high": conf_counts["high"],
        "medium": conf_counts["medium"],
        "low": conf_counts["low"],
        "unmatched": conf_counts["unmatched"],
        "generated_rust_test_file": GENERATED_TEST_REL,
        "generated_test_functions": gen_test_count,
        "no_consumer_count": audit["no_consumer_count"],
        "hand_copied_debt_count": audit["hand_copied_count"],
        "recommendations": {
            "keep_engine_bound_tests_in_ci": counts["engine_bound"],
            "upgrade_cross_file_only_tests_to_engine_assertions": counts["cross_file_only"],
            "bind_unbound_evidence": counts["unbound"],
        },
    }
    plan = {
        "summary": summary,
        "method": "Scans non-generated crates/**/*.rs for literal evidence references (include_str!/include_bytes!/evidence!/evidence_json!/repo_str!/repo_json!/concat!), follows local helper calls up to depth 3, and checks each #[test] for production engine calls and assertions (excluding generated evidence_plan_bindings.rs itself for idempotency). `--apply` generates and writes evidence_plan_bindings.rs from live recorded evidence.",
        "items": items,
    }

    preview_dir = Path(args.preview_dir)
    preview_dir.mkdir(parents=True, exist_ok=True)
    (preview_dir / "evidence_plan_bindings.rs").write_text(test_source, encoding="utf-8")

    if args.check:
        claims_plan = cel.REVERSE_ROOT / "claims" / "rust_test_binding_plan.json"
        claims_audit = cel.REVERSE_ROOT / "claims" / "evidence_links_audit.json"
        ok = claims_plan.is_file() and json.loads(claims_plan.read_text(encoding="utf-8")) == plan
        ok = ok and claims_audit.is_file() and json.loads(claims_audit.read_text(encoding="utf-8")) == audit
        gen_path = REPO_ROOT / GENERATED_TEST_REL
        ok = ok and gen_path.is_file() and gen_path.read_text(encoding="utf-8") == test_source
        if not ok:
            print("[FAIL] rust evidence binding plan / claims / generated test are stale; run plan_rust_evidence_bindings.py --apply")
            return 1
        print(f"[OK] --check binding plan current ({total} evidence stems, generated tests={gen_test_count})")
        return 0

    if args.write_claims or args.apply:
        cel.write_json(audit, cel.REVERSE_ROOT / "claims" / "evidence_links_audit.json")
        cel.write_json(plan, cel.REVERSE_ROOT / "claims" / "rust_test_binding_plan.json")
        print("wrote reverse/claims/evidence_links_audit.json and rust_test_binding_plan.json")

    if args.apply:
        target = apply_generated_test(test_source)
        print(f"wrote {target.relative_to(REPO_ROOT)} ({gen_test_count} #[test] functions)")
    else:
        print(f"preview written under {preview_dir} (pass --apply to write into crates/)")

    print(
        f"evidence stems: {total}; engine_bound: {summary['engine_bound_count']}; "
        f"cross_file_only: {summary['cross_file_only_count']}; unbound: {summary['unbound_count']}; "
        f"no-consumer: {audit['no_consumer_count']}; hand-copied debt: {audit['hand_copied_count']}"
    )
    for item in items:
        if item["status"] != "engine_bound":
            print(f"  {item['status']:15s} {item['evidence']} ({len(item['rust_consumer_files'])} consumer files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
