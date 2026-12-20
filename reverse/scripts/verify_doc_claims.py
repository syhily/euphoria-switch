#!/usr/bin/env python3
"""Bidirectional documentation <-> engine verification hub.

Modes:
  (default / --fast)  Pure Python standard library. Never imports pefile, capstone, unicorn,
                      common, or any uc_* module. Runs in pre-commit under /usr/bin/python3.
  --with-binaries     Requires pefile + capstone (and resolved two exes). Checks PE timestamps,
                      range tables, evaluator entry instruction starts, tag/handler startup
                      tables, yse error-code/decimal pairs, §16.1 constants.
  --with-unicorn      Runs read-only Unicorn replay scripts (reporter matrix, SCRIPTPOS ctx,
                      initial mm1) plus --check subsets of core suites.
  --recompute-corpus  Runs independent_recompute.py (stdlib-only parser/formula re-implementation)
                      and checks three-way consistency with evidence JSONs and committed claims.
  --with-smt          Runs verify_smt_equivalence.py (requires z3-solver) and cross-checks claims.
  --with-wine         Runs the Wine Docker W1/W2 cross-oracle suite (requires Docker + two exes)
                      and compares its result with claims/wine_trace_summary.json.

Use `--doc-root DIR` to verify a copied docs tree (negative testing without touching real docs).
"""

import argparse
import hashlib
import json
import os
import re
import struct
import subprocess
import sys
import tempfile
import unicodedata
import zlib
from collections import Counter, defaultdict
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
REVERSE_ROOT = SCRIPT_DIR.parent
REPO_ROOT = REVERSE_ROOT.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import paths as _paths
from bootstrap import parse_yscm, parse_yse, parse_ystl

EXPECTED_ORIGINAL_SECTIONS = None


def github_slug(title, seen=None):
    t = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", title.strip())
    t = t.replace("`", "").replace("*", "").lower()
    out = []
    for ch in t:
        cat = unicodedata.category(ch)
        if ch in (" ", "-", "_"):
            out.append(ch)
        elif cat.startswith("L") or cat.startswith("N"):
            out.append(ch)
    base = "".join(out).replace(" ", "-")
    if seen is None:
        return base
    n = seen.get(base, 0)
    seen[base] = n + 1
    return base if n == 0 else f"{base}-{n}"


def collect_headings(text):
    slugs = set()
    sections = {}
    seen = {}
    for m in re.finditer(r"^(#{1,6})\s+(.*?)\s*#*$", text, re.M):
        lvl = len(m.group(1))
        raw_title = m.group(2)
        slugs.add(github_slug(raw_title, seen))
        sm = re.match(r"(\d+(?:\.\d+)*)\b", raw_title)
        if sm:
            num = sm.group(1)
            sections[num] = (lvl, raw_title, m.start())
    return slugs, sections


def strip_code_spans_for_backticks(s):
    return s


class Checker:
    def __init__(self, doc_root, repo_root, work_root=None):
        self.doc_root = Path(doc_root)
        self.repo_root = Path(repo_root)
        self.reverse_root = self.repo_root / "reverse"
        self.work_root = Path(work_root) if work_root else _paths.work_root()
        self.failures = []
        self.passed = 0
        self.by_cat = Counter()
        self.cat_ok = Counter()

    def check(self, ok, cat, file_label, line, cid, detail=""):
        if ok:
            self.passed += 1
            self.cat_ok[cat] += 1
            self.by_cat[cat] += 1
            return True
        self.by_cat[cat] += 1
        self.failures.append(f"[FAIL] {file_label}:{line} {cid}: {detail}")
        return False

    def line_of(self, text, pos):
        return text.count("\n", 0, pos) + 1

    def _section_raw_title(self, rel_name, num):
        for sub in ("docs/reverse", "docs"):
            fp = self.doc_root / sub / rel_name
            if fp.is_file():
                for l in fp.read_text(encoding="utf-8").splitlines():
                    m = re.match(r"^#{2,4}\s+(.*?)\s*#*$", l)
                    if m and re.match(r"^(\d+(?:\.\d+)*)\b", m.group(1)):
                        sm = re.match(r"^(\d+(?:\.\d+)*)\b", m.group(1))
                        if sm.group(1) == num:
                            return m.group(1)
        return None

    def read_doc(self, rel):
        return (self.doc_root / rel).read_text(encoding="utf-8")

    def _reverse_volume_paths(self):
        rev_dir = self.doc_root / "docs" / "reverse"
        return sorted(rev_dir.glob("*.md")) if rev_dir.is_dir() else []

    def _find_section(self, num):
        pat = re.compile(r"^(#{2,6})\s+" + re.escape(num) + r"(?=[.\s])[^\n]*$", re.M)
        for p in self._reverse_volume_paths():
            t = p.read_text(encoding="utf-8")
            in_code = False
            for m in re.finditer(r"(?m)^.*$", t):
                line = m.group(0)
                if line.lstrip().startswith("```"):
                    in_code = not in_code
                    continue
                if in_code:
                    continue
                hm = pat.match(line)
                if hm:
                    start = m.start()
                    level = len(hm.group(1))
                    end = len(t)
                    rest_in_code = in_code
                    for n in re.finditer(r"(?m)^.*$", t[m.end():]):
                        nl = n.group(0)
                        if nl.lstrip().startswith("```"):
                            rest_in_code = not rest_in_code
                            continue
                        if rest_in_code:
                            continue
                        hm2 = re.match(r"^(#{1,6})\s+", nl)
                        if hm2 and len(hm2.group(1)) <= level:
                            end = m.end() + n.start()
                            break
                    rel = str(p.relative_to(self.doc_root))
                    return t, rel, start, end
        return None

    def _require_section(self, num):
        found = self._find_section(num)
        if found is None:
            self.check(False, "sections", "docs/reverse", 1, f"section-slice-{num}", f"section §{num} not found")
            raise RuntimeError(f"section {num} not found")
        return found

    def run_fast(self):
        self.check_files_and_hashes()
        self.check_table_b_and_section_31()
        self.check_evidence_json_counts()
        self.check_corpus_audit_fast()
        self.check_readme_script_registry()
        self.check_sha256sums()
        self.check_section_numbers_and_grades()
        self.check_all_links()
        self.check_volume_navigation()
        self.check_reproducing_commands()
        self.check_reporter_matrix_doc()
        self.check_yse_and_hex_decimal_pairs()
        self.check_wine_and_verification_assets()
        self.check_probe_hygiene_static()
        self.check_committed_claims_sync()
        self.run_independent_recompute(optional_if_missing=True)
        return None

    def section_anchor(self, doc_rel, section_num):
        text = self.read_doc(doc_rel)
        _, secs = collect_headings(text)
        if section_num not in secs:
            return None
        slugs = collect_slugs_for_file(text)
        return slugs.get(section_num)

    def run_with_binaries(self):
        try:
            import pefile
            import capstone
        except ImportError as e:
            self.check(False, "binaries", "verify_doc_claims.py", 1, "deps", f"missing dependency: {e}")
            return None
        _paths.EXPECTED_BINARY_SHA256 = dict(_paths.EXPECTED_BINARY_SHA256)
        try:
            sdk_path = _paths.sdk_exe_path(verify=True, cli_opts={"sdk_exe": self.cli_sdk} if hasattr(self, "cli_sdk") else None)
            game_path = _paths.game_exe_path(verify=True, cli_opts={"game_exe": self.cli_game} if hasattr(self, "cli_game") else None)
        except Exception as e:
            self.check(False, "binaries", "verify_doc_claims.py", 1, "exe-resolve", str(e))
            return None
        self.cli_sdk = sdk_path
        self.cli_game = game_path
        self.check_pe_timestamps_and_hashes(pefile, sdk_path, game_path)
        self.check_range_tables(pefile)
        self.check_static_handler_table(pefile, capstone)
        self.check_tag_table(pefile, capstone)
        self.check_evaluator_entries(pefile, capstone)
        self.check_section_16_1_constants(pefile, capstone)
        return None

    def run_with_unicorn(self):
        self.check_reporter_matrix_doc()
        scripts_to_run = [
            ["run_scriptpos_ctx_replay.py", "--no-output"],
            ["run_mm3_initial_replay.py", "--no-output"],
            ["run_flow_vectors.py", "--check"],
            ["run_p3_eval_tags.py", "--check"],
        ]
        for name in ("run_flow_vectors.py", "run_p3_eval_tags.py", "run_flow_sequences.py", "run_p3_decoder_table.py"):
            scripts_to_run.append([name, "--game", "--check"])
        for name in ("run_flow_sequences.py", "run_p3_decoder_table.py"):
            scripts_to_run.append([name, "--check"])
        for script_args in scripts_to_run:
            extra = []
            sdk_arg = getattr(self, "cli_sdk", None)
            game_arg = getattr(self, "cli_game", None)
            if script_args[0] in ("run_scriptpos_ctx_replay.py", "run_mm3_initial_replay.py"):
                if sdk_arg:
                    extra += ["--sdk-exe", str(sdk_arg)]
                if game_arg:
                    extra += ["--game-exe", str(game_arg)]
            cmd = [sys.executable, str(SCRIPT_DIR / script_args[0])] + script_args[1:] + extra
            env = dict(os.environ)
            sdk_env = getattr(self, "cli_sdk", None) or env.get("YURIS_SDK_EXE")
            game_env = getattr(self, "cli_game", None) or env.get("YURIS_GAME_EXE")
            env["YURIS_SDK_EXE"] = str(sdk_env or _paths.sdk_exe_path(verify=False))
            env["YURIS_GAME_EXE"] = str(game_env or _paths.game_exe_path(verify=False))
            r = subprocess.run(cmd, capture_output=True, text=True, env=env)
            self.check(
                r.returncode == 0,
                "unicorn",
                "scripts/" + script_args[0],
                1,
                "replay:" + "_".join(script_args),
                f"rc={r.returncode}; stderr/stdout tail: {(r.stdout + r.stderr).strip()[-300:]}",
            )

    def report(self):
        for f in self.failures:
            print(f)
        print(
            f"verify_doc_claims summary: {self.passed} passed, {len(self.failures)} failed "
            f"({len(self.by_cat)} categories)"
        )
        for cat in sorted(self.by_cat):
            print(f"  {cat}: {self.cat_ok[cat]}/{self.by_cat[cat]} passed")
        return 1 if self.failures else 0

    # ---------------- fast checks ----------------

    def check_files_and_hashes(self):
        t1, rel01, sec02_start, sec02_end = self._require_section("0.2")
        sec02 = t1[sec02_start:sec02_end]
        hashes_declared = re.findall(r"\|\s*`[^`]+\.ybn[^`]*`\s*\|\s*`([0-9a-f]{64})`", sec02)
        exe_hashes = re.findall(r"\|\s*`(?:[0-9a-f]{64})`\s*\|", sec02)
        expected_sha = dict(_paths.EXPECTED_BINARY_SHA256)
        found_exe_hashes = re.findall(r"\b([0-9a-f]{64})\b", sec02)
        for kind in ("sdk", "game"):
            self.check(
                expected_sha[kind] in found_exe_hashes,
                "hashes",
                rel01,
                self.line_of(t1, (sec02_start + sec02.find(found_exe_hashes[0])) if found_exe_hashes else sec02_start),
                f"binary-sha256-in-§0.2:{kind}",
                f"expected SHA-256 {expected_sha[kind]} for {kind} binary present in §0.2 table; found {found_exe_hashes[:2]}",
            )

        ts_m = re.search(r"`yu-ris\.exe`\s*=\s*`(\d+)`", sec02)
        tg_m = re.search(r"`euphoriaHD\.exe`\s*=\s*`(\d+)`", sec02)
        self.check(
            bool(ts_m) and int(ts_m.group(1)) == _paths.EXPECTED_BINARY_TIMESTAMP["sdk"],
            "hashes", rel01, 45, "sdk-timestamp-doc",
            f"sdk TimeDateStamp expected {_paths.EXPECTED_BINARY_TIMESTAMP['sdk']} got {ts_m.group(1) if ts_m else None}",
        )
        self.check(
            bool(tg_m) and int(tg_m.group(1)) == _paths.EXPECTED_BINARY_TIMESTAMP["game"],
            "hashes", rel01, 45, "game-timestamp-doc",
            f"game TimeDateStamp expected {_paths.EXPECTED_BINARY_TIMESTAMP['game']} got {tg_m.group(1) if tg_m else None}",
        )

        for rel in (
            "reverse/commands/YST-LIST-GAME.txt",
            "reverse/commands/YSC-GAME-0474.txt",
            "reverse/commands/TABLE-B-SDK.txt",
            "reverse/commands/TABLE-B-GAME.txt",
        ):
            p = self.repo_root / rel
            self.check(p.is_file(), "files", rel, 1, "command-table-present", f"missing {p}")

        ysbin = _paths.extracted_ysbin(self.work_root)
        yl_path = ysbin / "yst_list.ybn"
        if yl_path.is_file():
            b = yl_path.read_bytes()
            self.check(
                hashlib.sha256(b).hexdigest() == _paths_binary_artifact_sha(yl_sha_expected(t1)),
                "hashes", "yst_list.ybn", 1, "extracted-yst-list-sha",
                f"extracted yst_list.ybn SHA-256 {hashlib.sha256(b).hexdigest()} mismatch",
            )

        for p in list((self.repo_root / "reverse/commands").glob("*.txt")):
            self.check(p.stat().st_size > 0, "files", str(p.relative_to(self.repo_root)), 1, "nonempty", "empty file")

    def check_table_b_and_section_31(self):
        found = self._find_section("3.1")
        if found is None:
            self.check(False, "section31", "docs/reverse", 1, "sec-3.1-present", "missing §3.1 section")
            return
        t2, rel_label, s, e = found
        sec = t2[s:e]
        rows = []
        for l in sec.splitlines():
            if l.startswith("| ") and not l.startswith("| ---") and "Game slot" not in l:
                cells = [c.strip().replace("*", "").replace("`", "") for c in l.strip("|").split("|")]
                if cells and cells[0].isdigit():
                    rows.append((l, cells))
        self.check(len(rows) == 104, "section31", rel_label, self.line_of(t2, s), "section31-row-count",
                   f"expected 104 rows in §3.1, got {len(rows)}")

        tb_s = {}
        tb_g = {}
        for line in (self.repo_root / "reverse/commands/TABLE-B-SDK.txt").read_text().splitlines():
            if line.strip():
                a, b = line.split("\t")
                tb_s[int(a)] = int(b, 16)
        for line in (self.repo_root / "reverse/commands/TABLE-B-GAME.txt").read_text().splitlines():
            if line.strip():
                a, b = line.split("\t")
                tb_g[int(a)] = int(b, 16)
        ysc_txt = {}
        for line in (self.repo_root / "reverse/commands/YSC-GAME-0474.txt").read_text().splitlines():
            m = re.match(r"\s*(\d+)\s+(\S+)\s+\(\s*(\d+)\)", line)
            if m:
                ysc_txt[int(m.group(1))] = m.group(2)

        for l, cells in rows:
            ln = self.line_of(t2, s + t2[s:e].find(l))
            gs = int(cells[0])
            nm, ssk, hs, hg = cells[1], cells[2], cells[3], cells[4]
            self.check(hs.startswith("0x") or hs == "default" or hs.startswith("—"), "section31", rel_label, ln,
                       f"s31-sdk-handler-addr:{gs}", f"SDK handler cell `{hs}` malformed")
            self.check(hg.startswith("0x") or hg == "default", "section31", rel_label, ln,
                       f"s31-game-handler-addr:{gs}", f"Game handler cell `{hg}` malformed")
            if gs in tb_g:
                want_g = tb_g[gs] if tb_g[gs] != 0 else 0x452D28
                got_g = int(hg, 16) if hg.startswith("0x") else 0x452D28
                self.check(want_g == got_g, "section31", rel_label, ln, f"s31-table-b-game:{gs}",
                           f"slot {gs} game handler expected {want_g:#x} from TABLE-B-GAME.txt, got {got_g:#x}")
            if ssk.isdigit() and int(ssk) in tb_s:
                want_s = tb_s[int(ssk)] if tb_s[int(ssk)] != 0 else 0x4514F0
                got_s = int(hs, 16) if hs.startswith("0x") else 0x4514F0
                self.check(want_s == got_s, "section31", rel_label, ln, f"s31-table-b-sdk:{gs}",
                           f"SDK slot {ssk} handler expected {want_s:#x} from TABLE-B-SDK.txt, got {got_s:#x}")
            if 1 <= gs <= 103 and gs in ysc_txt:
                self.check(ysc_txt[gs] == nm, "section31", rel_label, ln, f"s31-ysc-name:{gs}",
                           f"game slot {gs} command name expected {ysc_txt[gs]} from YSC-GAME-0474.txt, got {nm}")

        evidence = self.repo_root / "reverse/evidence"
        map_p = evidence / "sdk_game_map.json"
        if map_p.is_file():
            bm = json.loads(map_p.read_text())
            map_hits = 0
            map_checked = 0
            for l, cells in rows:
                ln = self.line_of(t2, s + t2[s:e].find(l))
                ssk, hs, hg = cells[2], cells[3], cells[4]
                if ssk.isdigit() and hs.startswith("0x") and hg.startswith("0x"):
                    rec = bm.get(hex(int(hs, 16)))
                    if rec and rec.get("game"):
                        map_checked += 1
                        if int(rec["game"], 16) == int(hg, 16):
                            map_hits += 1
            self.check(map_checked > 0 and map_hits == map_checked, "section31", rel_label, 1,
                       "sdk-game-map-handler-pairs",
                       f"{map_hits}/{map_checked} mapped handlers in sdk_game_map.json match §3.1")

    def check_evidence_json_counts(self):
        evidence = self.repo_root / "reverse/evidence"
        pattern = re.compile(r"identical_cases:\s*(\d+)(?:,\s*compared_cases:\s*(\d+))?(?:,\s*differing_leaves:\s*(\d+))?")
        for doc_p in sorted((self.doc_root / "docs/reverse").glob("*.md")):
            t = doc_p.read_text(encoding="utf-8")
            rel = str(doc_p.relative_to(self.doc_root))
            matches = list(pattern.finditer(t))
            for m in matches:
                ln = self.line_of(t, m.start())
                win_s = max(0, m.start() - 300)
                win_e = min(len(t), m.end() + 300)
                window = t[win_s:win_e]
                cands = sorted(set(re.findall(r"`([A-Za-z0-9_]+_game_diff\.json)`", window)))
                if not cands:
                    continue
                claimed = (int(m.group(1)), int(m.group(2)) if m.group(2) else None, int(m.group(3)) if m.group(3) else None)
                matched_any = False
                details = []
                for cn in cands:
                    fp = evidence / cn
                    if not fp.is_file():
                        continue
                    d = json.loads(fp.read_text(encoding="utf-8"))
                    got = (
                        d.get("identical_cases"),
                        d.get("compared_cases") if claimed[1] is not None else None,
                        d.get("differing_leaves") if claimed[2] is not None else None,
                    )
                    details.append(f"{cn}={got}")
                    if got == claimed:
                        matched_any = True
                if cands:
                    self.check(matched_any, "evidence-counts", rel, ln, "identical-cases-json",
                               f"claimed {claimed} does not match any nearby diff JSON: {details}")

    def check_corpus_audit_fast(self):
        p = self.repo_root / "reverse/evidence/corpus_coverage_audit.json"
        if not p.is_file():
            return
        audit = json.loads(p.read_text(encoding="utf-8"))
        for doc_p in sorted((self.doc_root / "docs/reverse").glob("*.md")):
            t = doc_p.read_text(encoding="utf-8")
            rel = str(doc_p.relative_to(self.doc_root))
            for m in re.finditer(r"`scripts_scanned`\s*=\s*(\d+)|`corpus_pairs`\s*=\s*(\d+)[^\n]*`executed_pairs`\s*=\s*(\d+)", t):
                ln = self.line_of(t, m.start())
                if m.group(1):
                    self.check(int(m.group(1)) == audit.get("scripts_scanned"), "corpus", rel, ln,
                               "scripts-scanned", f"expected {audit.get('scripts_scanned')} got {m.group(1)}")

        t5, rel5, s11, e11 = self._require_section("11")
        sec11 = t5[s11:e11]
        lines11 = t5[:s11].count("\n") + 1
        self.check(audit.get("scripts_scanned") == 588 and "**588**" in sec11, "corpus",
                   rel5, lines11, "sec11-scripts-588", "scripts_scanned != 588 or doc mismatch")
        self.check(audit.get("total_commands") == 182233 and "182,233" in sec11, "corpus",
                   rel5, lines11, "sec11-total-commands", "total_commands mismatch")

        m_cgact = re.search(r"\*\*`CGACT` keywords\*\*[^\n]*(\d+)\s+`CGACT` commands[^\n]*?(\d+)\s+distinct keyword sets", sec11)
        cgact = audit["commands"]["CGACT"]
        self.check(cgact["count"] == 357 and "`CGACT` 357" in sec11, "corpus",
                   rel5, lines11, "cgact-count", f"audit CGACT={cgact['count']}")
        self.check(len(cgact["keywords_used"]) == 34 and cgact["distinct_kw_sets"] == 28, "corpus",
                   rel5, lines11, "cgact-34-28",
                   f"audit CGACT used={len(cgact['keywords_used'])} sets={cgact['distinct_kw_sets']}")

        if self.work_root and (Path(self.work_root) / "extracted" / "ysbin" / "ysc.ybn").is_file():
            rec = recompute_corpus(Path(self.work_root) / "extracted" / "ysbin")
            self.check(rec["script_bodies"] == 588 and rec["total_commands"] == 182233 and rec["total_windows"] == 454106,
                       "corpus", rel5, lines11, "corpus-full-recalc-totals",
                       f"recalc {rec['script_bodies']}/{rec['total_commands']}/{rec['total_windows']}")
            self.check(rec["cgact_total"] == 357 and rec["cgact_distinct_sets"] == 28
                       and len(rec["cgact_used_counts"]) == 34 and len(rec["cgact_unused_flat"]) == 29,
                       "corpus", rel5, lines11, "corpus-full-recalc-cgact",
                       f"recalc CGACT {rec['cgact_total']} sets={rec['cgact_distinct_sets']} used={len(rec['cgact_used_counts'])} unused={len(rec['cgact_unused_flat'])}")
            for name, cnt in rec["cgact_used_counts"].items():
                self.check(cgact["keywords_used"].get(name) == cnt, "corpus",
                           rel5, lines11, f"cgact-kw-{name}",
                           f"CGACT keyword {name} window count {cnt} != corpus_coverage_audit {cgact['keywords_used'].get(name)}")
            self.check(rec["cg_total"] == 765 and rec["cg_kw_counts"].get("LINT2") == 4 and rec["cg_kw_counts"].get("RID", 0) == 0
                       and rec["cg_kw_counts"].get("MID", 0) == 0 and rec["cg_kw_counts"].get("DXDRAW", 0) == 0,
                       "corpus", rel5, lines11, "corpus-full-recalc-cg",
                       f"recalc CG counts mismatch")

    def check_readme_script_registry(self):
        rp = self.doc_root / "reverse/README.md"
        if not rp.is_file():
            rp = self.repo_root / "reverse/README.md"
        t = rp.read_text(encoding="utf-8")
        listed = set()
        for m in re.finditer(r"`([a-z0-9_]+\.py)`", t):
            listed.add(m.group(1))
        scripts_dir = self.repo_root / "reverse/scripts"
        missing = sorted(s for s in listed if not (scripts_dir / s).is_file())
        for s in missing:
            self.check(False, "script-registry", "reverse/README.md", 1, f"readme-script-missing:{s}",
                       f"README mentions scripts/{s} which does not exist")
        self.check(not missing, "script-registry", "reverse/README.md", 1, "readme-listed-scripts-exist",
                   "all README-listed .py scripts exist") if not missing else None

        run_scripts = sorted(p.name for p in scripts_dir.glob("run_*.py"))
        unregistered = [s for s in run_scripts if s not in listed]
        for s in unregistered:
            self.check(False, "script-registry", "reverse/README.md", 1, f"run-script-unregistered:{s}",
                       f"{s} is not registered in reverse/README.md")
        self.check(not unregistered, "script-registry", "reverse/README.md", 1, "all-run-scripts-registered",
                   f"{len(run_scripts)} run_*.py scripts all registered") if not unregistered else None

    def check_sha256sums(self):
        sums_p = self.repo_root / "reverse/SHA256SUMS"
        if not sums_p.is_file():
            self.check(False, "sha256sums", "reverse/SHA256SUMS", 1, "exists", "missing SHA256SUMS")
            return
        lines = sums_p.read_text(encoding="utf-8").splitlines()
        recorded = {}
        for i, l in enumerate(lines, 1):
            if not l.strip():
                continue
            parts = l.split("  ", 1)
            if len(parts) != 2:
                self.check(False, "sha256sums", "reverse/SHA256SUMS", i, "format", f"bad line format: {l[:60]}")
                continue
            h, rel = parts
            recorded[rel] = h
        bad = []
        for rel, h in recorded.items():
            fp = self.repo_root / "reverse" / rel
            if not fp.is_file():
                bad.append(f"missing {rel}")
            else:
                actual = hashlib.sha256(fp.read_bytes()).hexdigest()
                if actual != h:
                    bad.append(f"hash mismatch {rel}: expected {h} got {actual}")
        for b in bad[:20]:
            self.check(False, "sha256sums", "reverse/SHA256SUMS", 1, "sha-mismatch", b)
        if not bad:
            self.check(True, "sha256sums", "reverse/SHA256SUMS", 1, "all-recorded-hashes-match",
                       f"{len(recorded)} entries match")
        required_scripts = sorted(
            p.name for p in (self.repo_root / "reverse/scripts").glob("*.py")
        )
        missing_scripts = [f"scripts/{s}" for s in required_scripts if f"scripts/{s}" not in recorded]
        for rel in missing_scripts:
            self.check(False, "sha256sums", "reverse/SHA256SUMS", 1, "script-not-in-sums",
                       f"{rel} is not listed in reverse/SHA256SUMS")
        claims_dir = self.repo_root / "reverse/claims"
        if claims_dir.is_dir():
            for cp in sorted(claims_dir.glob("*.json")):
                rel = f"claims/{cp.name}"
                self.check(rel in recorded, "sha256sums", "reverse/SHA256SUMS", 1, f"claims-in-sums:{rel}",
                           f"{rel} not listed in SHA256SUMS")

    def check_section_numbers_and_grades(self):
        files = [self.doc_root / "docs/RE-EUPHORIA.md"] + sorted((self.doc_root / "docs/reverse").glob("*.md"))
        sec_locs = {}
        for p in files:
            if not p.is_file():
                continue
            rel = p.name
            text = p.read_text(encoding="utf-8")
            _, secs = collect_headings(text)
            for num, (grade, title, pos) in secs.items():
                ln = text.count("\n", 0, pos) + 1
                sec_locs.setdefault(num, []).append((rel, ln, grade))
        for num, locs in sorted(sec_locs.items(), key=lambda kv: [int(x) for x in kv[0].split(".")]):
            rel, ln, _ = locs[0]
            self.check(len(locs) == 1, "sections", rel, ln, f"unique-section-{num}",
                       f"section §{num} appears {len(locs)} times: {locs}")

        expected_original = []
        for top in range(16):
            expected_original.append(str(top))
        # Use the 80 original section numbers captured by checking §0..§15 sub-numbers against baseline set
        baseline_set = _load_original_80_sections()
        present_nums = set(sec_locs.keys())
        missing = sorted(baseline_set - present_nums, key=lambda s: [int(x) for x in s.split(".")])
        for m in missing:
            self.check(False, "sections", "docs/reverse", 1, f"original-section-missing:{m}",
                       f"original section §{m} missing or renumbered")
        self.check(not missing, "sections", "docs/reverse", 1, "original-80-sections-present",
                   f"all {len(baseline_set)} original §0–§15 numbers present and unique") if not missing else None

        frozen = _load_original_section_entries()
        frozen_mism = 0
        for num, info in frozen.items():
            if num not in sec_locs:
                continue
            rel, ln, grade = sec_locs[num][0]
            actual_title = self._section_raw_title(rel, num)
            self.check(
                actual_title == info["title"] and grade == info["grade"],
                "sections", rel, ln, f"frozen-title-{num}",
                f"section §{num} title/grade changed from baseline: expected ({info['grade']}, {info['title']!r}), got ({grade}, {actual_title!r})",
            )
            frozen_mism += 1 if actual_title != info["title"] or grade != info["grade"] else 0

        for num, locs in sorted(sec_locs.items(), key=lambda kv: [int(x) for x in kv[0].split(".")]):
            rel, ln, grade = locs[0]
            parts = num.split(".")
            if len(parts) > 1 and num != "0.1":
                parent = ".".join(parts[:-1])
                if parent in sec_locs:
                    p_grade = sec_locs[parent][0][2]
                    self.check(grade > p_grade, "sections", rel, ln, f"grade-hierarchy-{num}",
                               f"§{num} heading grade {grade} not deeper than parent §{parent} grade {p_grade}")

        all_nums = set(sec_locs.keys())
        canon_nums = {tuple(int(x) for x in n.split(".")): n for n in all_nums}
        for p in files:
            if not p.is_file():
                continue
            t = p.read_text(encoding="utf-8")
            in_code_block = False
            for ln_no, line in enumerate(t.splitlines(), 1):
                if line.lstrip().startswith("```"):
                    in_code_block = not in_code_block
                    continue
                if in_code_block:
                    continue
                for m in re.finditer(r"`§([^`\n]+)`", line):
                    val = m.group(1)
                    refs = re.findall(r"\d+(?:\.\d+)*", val)
                    if not refs:
                        continue
                    for ref in refs:
                        canon = tuple(int(x) for x in ref.split("."))
                        self.check(canon in canon_nums, "sections", p.name, ln_no,
                                   f"ref-section-{ref}-l{ln_no}",
                                   f"backticked `§{val}` references non-existent section §{ref}")

    def check_volume_navigation(self):
        vols = self._reverse_volume_paths()
        self.check(len(vols) > 0, "navigation", "docs/reverse", 1, "volumes-present",
                   "no markdown volumes under docs/reverse")
        ordered_names = [p.name for p in vols]
        index_p = self.doc_root / "docs/RE-EUPHORIA.md"
        if index_p.is_file():
            it = index_p.read_text(encoding="utf-8")
            table_links = re.findall(r"(?m)^\| \[`(\d{2}-[^`\s]+\.md)`\]\(reverse/\1#", it)
            self.check(table_links == ordered_names, "navigation", "docs/RE-EUPHORIA.md", 1,
                       "index-table-order-matches-volumes",
                       f"index volume rows {table_links} != sorted volume files {ordered_names}")
        for i, p in enumerate(vols):
            t = p.read_text(encoding="utf-8")
            rel = str(p.relative_to(self.doc_root))
            h1_count = 0
            in_c = False
            for l in t.splitlines():
                if l.lstrip().startswith("```"):
                    in_c = not in_c
                    continue
                if not in_c and l.startswith("# "):
                    h1_count += 1
            self.check(h1_count == 1, "navigation", rel, 1, "single-h1", f"expected 1 H1, got {h1_count}")
            self.check("](../RE-EUPHORIA.md)" in t or "](../RE-EUPHORIA.md#" in t,
                       "navigation", rel, 1, "index-link-present", "volume missing Index link to ../RE-EUPHORIA.md")
            toc_pos = t.find("\n## Contents\n")
            self.check(toc_pos > 0, "navigation", rel, 1, "contents-block-present", "missing ## Contents block")
            top_block = t[:toc_pos if toc_pos > 0 else 400]
            bot_block = t[-1200:]
            for label, block in (("top", top_block), ("bottom", bot_block)):
                prev_line = next((l for l in block.splitlines() if l.startswith("← Previous:")), "")
                next_line = next((l for l in block.splitlines() if "Next:" in l and "[Index]" in l), "")
                prev_hits = re.findall(r"\]\((\d{2}-[^)\s]+\.md)\)", prev_line)
                next_hits = re.findall(r"\]\((\d{2}-[^)\s]+\.md)\)", next_line)
                if i == 0:
                    self.check(not prev_hits, "navigation", rel, 1, f"{label}-prev-start",
                               "first volume must not link a Previous volume")
                else:
                    self.check(prev_hits == [ordered_names[i - 1]], "navigation", rel, 1, f"{label}-prev-link",
                               f"expected Previous link to {ordered_names[i - 1]}, got {prev_hits}")
                if i == len(vols) - 1:
                    self.check(not next_hits, "navigation", rel, 1, f"{label}-next-end",
                               "last volume must not link a Next volume")
                else:
                    self.check(next_hits == [ordered_names[i + 1]], "navigation", rel, 1, f"{label}-next-link",
                               f"expected Next link to {ordered_names[i + 1]}, got {next_hits}")
            slugs = collect_slugs_for_file(t, return_set=True)
            _, secs_map = collect_headings(t)
            contents_block = t[toc_pos:] if toc_pos > 0 else ""
            first_body_h2 = re.search(r"(?m)^## (?!Contents\b).+$", contents_block)
            if first_body_h2:
                contents_block = contents_block[:first_body_h2.start()]
            missing_toc = []
            for num in secs_map:
                anchor = self.section_anchor(rel, num)
                if anchor and f"(#{anchor})" not in contents_block:
                    missing_toc.append(num)
            self.check(not missing_toc, "navigation", rel, 1, "contents-covers-all-sections",
                       f"Contents block missing sections: {missing_toc}")

    def check_all_links(self):
        files = [self.doc_root / "docs/RE-EUPHORIA.md"]
        files += sorted((self.doc_root / "docs/reverse").glob("*.md"))
        slug_cache = {}

        heading_by_slug_cache = {}

        def slugs_of(target):
            if target not in slug_cache:
                slug_cache[target] = collect_slugs_for_file(target.read_text(encoding="utf-8"), return_set=True)
            return slug_cache[target]

        def headings_by_slug(target):
            if target not in heading_by_slug_cache:
                t_target = target.read_text(encoding="utf-8")
                _, secs_map = collect_headings(t_target)
                hmap = {}
                for num in secs_map:
                    try:
                        rel_t = str(target.relative_to(self.doc_root.resolve()))
                    except ValueError:
                        rel_t = None
                    sl = self.section_anchor(rel_t, num) if rel_t is not None else None
                    if sl:
                        hmap[sl] = num
                heading_by_slug_cache[target] = hmap
            return heading_by_slug_cache[target]

        for p in files:
            if not p.is_file():
                self.check(False, "links", p.name, 1, "required-doc-exists", f"missing {p}")
                continue
            t = p.read_text(encoding="utf-8")
            rel = str(p.relative_to(self.doc_root))
            in_toc_of_index = (p.name == "RE-EUPHORIA.md" and p.parent == self.doc_root)
            for m in re.finditer(r"\]\(([^)]+)\)", t):
                link = m.group(1).strip()
                ln = self.line_of(t, m.start())
                if link.startswith(("http://", "https://", "mailto:")):
                    continue
                if in_toc_of_index and (link.startswith("reverse/") or link.startswith("#")):
                    self.check("#" in link, "links", rel, ln, f"toc-hash-required:{link}",
                               f"TOC/directory link `{link}` in docs/RE-EUPHORIA.md must contain '#'")
                if link.startswith("#"):
                    target = p
                    anchor = link[1:]
                else:
                    fpart, sep, anchor = link.partition("#")
                    target = (p.parent / fpart).resolve()
                self.check(target.is_file(), "links", rel, ln, f"link-file:{link}",
                           f"link target file {target} does not exist")
                if target.is_file() and anchor:
                    ok_a = anchor in slugs_of(target)
                    self.check(ok_a, "links", rel, ln, f"link-anchor:{link}",
                               f"anchor `#{anchor}` not found in headings of {target.name}")


        for p in files:
            if not p.is_file():
                continue
            t = p.read_text(encoding="utf-8")
            rel = str(p.relative_to(self.doc_root))
            in_c = False
            for ln_no, line in enumerate(t.splitlines(), 1):
                if line.lstrip().startswith("```"):
                    in_c = not in_c
                    continue
                if in_c:
                    continue
                for m in re.finditer(r"\[`?§(\d+(?:\.\d+)*)`?\]\(([^)]+)\)", line):
                    lbl_num, link = m.group(1), m.group(2).strip()
                    if link.startswith(("http://", "https://")):
                        continue
                    fpart, sep, anchor = link.partition("#")
                    target = (p.parent / fpart).resolve() if fpart else p.resolve()
                    if target.is_file() and anchor:
                        tmap = headings_by_slug(target)
                        if anchor in tmap:
                            self.check(tmap[anchor] == lbl_num, "links", rel, ln_no,
                                       f"link-label-section-{lbl_num}:{link}",
                                       f"link label §{lbl_num} points to anchor for §{tmap[anchor]}")

    def check_reproducing_commands(self):
        scripts_root = self.repo_root / "reverse/scripts"
        docs_to_scan = [self.doc_root / "docs/RE-EUPHORIA.md"] + self._reverse_volume_paths()
        for p in docs_to_scan:
            if not p.is_file():
                continue
            rel_doc = str(p.relative_to(self.doc_root))
            t = p.read_text(encoding="utf-8")
            for m in re.finditer(r"\b(?:python3|python)[ \t]+(?:reverse/)?scripts/([A-Za-z0-9_]+\.py)((?:[ \t]+[^\n`]+)?)", t):
                script_name = m.group(1)
                ln = self.line_of(t, m.start())
                sp = scripts_root / script_name
                self.check(sp.is_file(), "repro", rel_doc, ln, f"script-exists:{script_name}",
                           f"command references missing script {sp}")
                if sp.is_file():
                    flags_in_doc = set(re.findall(r"--[a-z][a-z0-9-]+", m.group(2) or ""))
                    src = sp.read_text(encoding="utf-8")
                    extra_src = ""
                    for dep in ("evidence_io.py", "uc_cmd.py"):
                        dp = sp.parent / dep
                        if dp.is_file() and (f"import {dep[:-3]}" in src or f"from {dep[:-3]} import" in src):
                            extra_src += dp.read_text(encoding="utf-8")
                    combined_src = src + extra_src
                    unsupported = sorted(f for f in flags_in_doc if f not in combined_src)
                    self.check(not unsupported, "repro", rel_doc, ln, f"script-flags:{script_name}",
                               f"flags {unsupported} not found in {script_name} argument definitions")
        self.check(True, "repro", "docs/reverse", 1, "commands-parsed", "checked script command references across volumes")

    def check_reporter_matrix_doc(self):
        files = list((self.doc_root / "docs/reverse").glob("*.md"))
        found_table = False
        for p in files:
            t = p.read_text(encoding="utf-8")
            if "stop_byte_from_flag_matrix" in t or "unconditionally overwrite" in t or "flag byte is copied verbatim" in t:
                found_table = True
        found16 = self._find_section("16.2")
        rel16 = found16[1] if found16 else "docs/reverse"
        t07 = found16[0] if found16 else ""
        ok_matrix = all(s in t07 for s in ("`0`, `1`, `2`, `127`", "0x45cc60", "0x45ccba", "0x45f040", "0x45f09a")) and "unconditionally overwrite" in t07
        self.check(ok_matrix, "reporter", rel16, 1, "reporter-stop-matrix-table",
                   "§16.2 stop-byte matrix table or unconditional flag-copy statement missing")

    def check_wine_and_verification_assets(self):
        required_assets = (
            "reverse/wine/Dockerfile",
            "reverse/wine/run-in-docker.sh",
            "reverse/wine/build-runner.sh",
            "reverse/wine/smoke.c",
            "reverse/wine/src/launcher.c",
            "reverse/wine/src/runner_lib.c",
            "reverse/wine/src/worker.c",
            "reverse/wine/src/worker.h",
            "reverse/wine/src/abi.S",
            "reverse/scripts/requirements-verify.txt",
        )
        for rel in required_assets:
            self.check((self.repo_root / rel).is_file(), "wine-assets", rel, 1, "asset-exists", f"missing {rel}")
        doc_files = sorted((self.doc_root / "docs/reverse").glob("*.md")) + [
            self.doc_root / "docs/RE-EUPHORIA.md",
            self.repo_root / "reverse/README.md",
        ]
        for dp in doc_files:
            if not dp.is_file():
                continue
            t = dp.read_text(encoding="utf-8")
            for bad in ("/tmp/yure", "/tmp/re_audit"):
                for m in re.finditer(re.escape(bad), t):
                    self.check(False, "no-hardcoded-tmp", dp.name, self.line_of(t, m.start()),
                               "forbidden-tmp-default", f"document mentions deprecated temp path {bad}")

    PROBE_HYGIENE_SCRIPTS = ("wine_cases.py", "mutation_probes.py", "run_scriptpos_ctx_replay.py")
    PROBE_HYGIENE_ZERO_PREFILL_ALLOWLIST = {
        ("wine_cases.py", "merge_ordered_from_ops", "buf.extend"): "inter-block gap fill between merged patch ranges",
        ("wine_cases.py", "decoder direct ctxd header", 'buf = bytearray(b"\\x00" * 0x9000)'): "decoder ctxd table-header struct (arg_int arrays prefilled separately with non-zero sentinels)",
        ("mutation_probes.py", "call stack setup", "STACK_BASE"): "call stack initialization, not a serialization target",
        ("mutation_probes.py", "formatted message buffer pre-read reset", 'C["msg_buf"]'): "formatted message buffer zero-initialized before reading formatted string bytes",
        ("mutation_probes.py", "gosub PSTR region reset before pointer fill", "CTX + 0x37A0"): "PSTR pointer-slot array reset; PSTR slots are checked via target string bytes",
        ("run_scriptpos_ctx_replay.py", "SER donor source context prefill", "base_ctx, bytes(0x9000)"): "SER donor source context prefill, immediately overwritten with non-zero distinct donor fields",
    }

    def check_probe_hygiene_static(self):
        zero_prefill = re.compile(r"\bbytes\(\s*(?:0x[0-9a-fA-F]+|\d{3,})\s*\)|b['\"]\\x00['\"]\s*\*")
        for name in self.PROBE_HYGIENE_SCRIPTS:
            sp = self.repo_root / "reverse/scripts" / name
            if not sp.is_file():
                continue
            src = sp.read_text(encoding="utf-8")
            offenders = []
            for i, line in enumerate(src.splitlines(), 1):
                if zero_prefill.search(line):
                    allowed = False
                    for (aname, akey, afrag), _reason in self.PROBE_HYGIENE_ZERO_PREFILL_ALLOWLIST.items():
                        if aname == name and afrag in line:
                            allowed = True
                            break
                    if allowed:
                        continue
                    offenders.append((i, line.strip()[:90]))
            for ln, txt in offenders[:10]:
                self.check(False, "probe-hygiene", f"reverse/scripts/{name}", ln,
                           "all-zero-target-prefill", f"all-zero prefill in probe script (not in PROBE_HYGIENE_ZERO_PREFILL_ALLOWLIST): {txt}")
            if not offenders:
                self.check(True, "probe-hygiene", f"reverse/scripts/{name}", 1,
                           "no-unallowlisted-all-zero-prefill", "all-zero prefills are limited to allowlisted non-target-init patterns")
        wc = self.repo_root / "reverse/scripts/wine_cases.py"
        if wc.is_file():
            wsrc = wc.read_text(encoding="utf-8")
            self.check('b"\\x5A" * 0x9000' in wsrc, "probe-hygiene", "reverse/scripts/wine_cases.py", 1,
                       "deser-nonzero-sentinel", "DESER target ctx uses non-zero 0x5A sentinel prefill")

    def _read_claim(self, name):
        p = self.repo_root / "reverse" / "claims" / name
        if not p.is_file():
            return None, None
        try:
            return json.loads(p.read_text(encoding="utf-8")), str(p.relative_to(self.repo_root))
        except Exception as e:
            return {"__parse_error__": str(e)}, str(p.relative_to(self.repo_root))

    def _check_doc_marker_int(self, key, expected, label):
        pat = re.compile(r"`" + re.escape(key) + r"`\s*=\s*\*{0,2}(\d+)")
        found_any = False
        for doc_p in sorted((self.doc_root / "docs/reverse").glob("*.md")):
            if not doc_p.is_file():
                continue
            t = doc_p.read_text(encoding="utf-8")
            for m in pat.finditer(t):
                found_any = True
                ln = self.line_of(t, m.start())
                got = int(m.group(1))
                self.check(got == expected, "claims-doc-sync", str(doc_p.relative_to(self.doc_root)), ln,
                           f"doc-marker:{key}", f"doc states `{key}` = {got}, but {label} records {expected}")
        self.check(found_any, "claims-doc-sync", "docs/reverse", 1,
                   f"doc-marker-present:{key}", f"no `{key}` = N marker found in reference docs")

    def check_committed_claims_sync(self):
        smt, smt_rel = self._read_claim("smt_summary.json")
        if smt is not None:
            props = smt.get("propositions", [])
            ssum = smt.get("summary", {})
            ok = (
                "__parse_error__" not in smt
                and ssum.get("all_passed") is True
                and len(props) == ssum.get("total_propositions")
                and ssum.get("unsat_count") == len(props)
                and ssum.get("negative_control_sat_count") == len(props)
                and all(p.get("status") == "unsat" and p.get("negative_control_status") == "sat" for p in props)
            )
            self.check(ok, "claims-smt", smt_rel or "smt_summary.json", 1, "smt-self-consistent",
                       f"smt summary inconsistent: unsat={ssum.get('unsat_count')}/{len(props)} neg_sat={ssum.get('negative_control_sat_count')}")
            self._check_doc_marker_int("smt_propositions", len(props), "claims/smt_summary.json")

        wt, wt_rel = self._read_claim("wine_trace_summary.json")
        if wt is not None:
            sc = wt.get("scenarios", [])
            mm_sum = sum(int(s.get("mismatched_fields", -1)) for s in sc)
            exec_class = wt.get("execution_class")
            valid_classes = ("wine-x86-on-intel-vm", "wine-x86-via-rosetta", "wine-x86-via-qemu")
            ok = (
                "__parse_error__" not in wt
                and wt.get("total_scenarios") == len(sc)
                and wt.get("mismatched_fields") == mm_sum == 0
                and wt.get("all_nonzero_completed") is True
                and exec_class in valid_classes
                and bool(wt.get("wine_version"))
                and bool(wt.get("macos_arch")) and bool(wt.get("container_uname_m"))
                and all(s.get("mismatched_fields") == 0 and (s.get("completed_cases_wine") or 0) > 0 for s in sc)
            )
            self.check(ok, "claims-wine", wt_rel or "wine_trace_summary.json", 1, "wine-self-consistent",
                       f"wine summary inconsistent: mm={mm_sum} class={exec_class} exec_class_ok={exec_class in valid_classes}")
            self._check_doc_marker_int("wine_scenarios", len(sc), "claims/wine_trace_summary.json")
            self._check_doc_marker_int("wine_w1_cases_per_build",
                                      next((s["wine_cases"] for s in sc if s["scenario"] == "w1_shared_cases_sdk"), -1),
                                      "claims/wine_trace_summary.json scenario w1_shared_cases_sdk")

        mut, mut_rel = self._read_claim("mutation_summary.json")
        if mut is not None:
            survivors = mut.get("survivors", mut.get("survived_non_equivalent_remaining", []))
            non_eq_survivors = []
            if isinstance(survivors, list):
                for sv in survivors:
                    if isinstance(sv, dict) and sv.get("status") not in ("survived", "equivalence_broken", None):
                        continue
                    non_eq_survivors.append(sv)
            totals = mut.get("totals", {})
            b_ok = mut.get("baseline_ok", mut.get("unmutated_baseline_passed", False))
            ok = (
                "__parse_error__" not in mut
                and b_ok is True
                and len(non_eq_survivors) == 0
                and isinstance(totals.get("mutants"), int)
                and totals.get("assertion_kill_bps", 0) >= 9500
            )
            for bname, bval in (mut.get("builds") or {}).items():
                if isinstance(bval, dict) and "totals" in bval:
                    if bval["totals"].get("survived_non_equivalent", 0) != 0:
                        ok = False
            arith_ok = True
            for grp in ([totals] + ([mut["baseline_totals"]] if mut.get("baseline_totals") else [])
                        + [t for bval in (mut.get("builds") or {}).values() if isinstance(bval, dict) for t in list((bval.get("targets") or {}).values())]):
                if grp is None:
                    continue
                sub = grp.get("pre_augmentation")
                for g in ([grp, sub] if sub else [grp]):
                    non_eq = g["mutants"] - g.get("equivalent", 0)
                    part_sum = (g.get("killed_assertion", 0) + g.get("killed_loop_bound", 0) + g.get("killed_crash", 0)
                                + g.get("killed_env", 0) + g.get("timeout", 0) + g.get("survived", 0) + g.get("equivalent", 0))
                    if part_sum != g["mutants"] or non_eq < 0:
                        arith_ok = False
                    if non_eq and "pure_assertion_kill_bps" in g:
                        if g["pure_assertion_kill_bps"] != round(10000 * g.get("killed_assertion", 0) / non_eq):
                            arith_ok = False
                    if g.get("survived_non_equivalent", 0) != (g.get("survived", 0) if not sub else g.get("survived_non_equivalent", 0)):
                        arith_ok = False
            for sv in survivors:
                if isinstance(sv, dict) and sv.get("status") in ("survived", "survived_non_equivalent"):
                    arith_ok = False
            ok = ok and arith_ok
            self.check(ok, "claims-mutation", mut_rel or "mutation_summary.json", 1, "mutation-self-consistent",
                       f"mutation summary inconsistent: baseline_ok={b_ok} non_eq_survivors={len(non_eq_survivors)} arith_ok={arith_ok} totals={totals}")
            self._check_doc_marker_int("mutation_mutants_total", totals.get("mutants", -1), "claims/mutation_summary.json totals.mutants")
            self._check_doc_marker_int("mutation_assertion_kill_bps", totals.get("assertion_kill_bps", -1), "claims/mutation_summary.json totals.assertion_kill_bps")
            bt = mut.get("baseline_totals") or {}
            if bt.get("pure_assertion_kill_bps") is not None:
                self._check_doc_marker_int("mutation_baseline_pure_assertion_kill_bps", bt["pure_assertion_kill_bps"], "mutation baseline totals pure_assertion_kill_bps")
            if bt.get("detection_bps") is not None:
                self._check_doc_marker_int("mutation_baseline_total_detection_bps", bt["detection_bps"], "mutation baseline totals detection_bps")

        br, br_rel = self._read_claim("blind_review_reconciliation.json")
        if br is not None:
            mods = br.get("modules", [])
            items = [f for m in mods for f in m.get("findings", [])]
            ok = (
                "__parse_error__" not in br
                and len(mods) == 3
                and br.get("summary", {}).get("open_disagreements") == 0
                and br.get("summary", {}).get("total_items") == len(items)
                and all(f.get("status") and f.get("result") for f in items)
            )
            self.check(ok, "claims-blind", br_rel or "blind_review_reconciliation.json", 1, "blind-self-consistent",
                       f"blind review reconciliation inconsistent (modules={len(mods)}, items={len(items)})")

        el, el_rel = self._read_claim("evidence_links_audit.json")
        if el is not None:
            ok = (
                "__parse_error__" not in el
                and el.get("no_consumer_count") == len(el.get("no_consumer", []))
                and el.get("hand_copied_count") == len(el.get("hand_copied", []))
                and el.get("read_by_rust_count") + el.get("no_consumer_count") == el.get("evidence_files_count")
            )
            self.check(ok, "claims-links", el_rel or "evidence_links_audit.json", 1, "links-audit-self-consistent",
                       f"evidence links audit arithmetic inconsistent: {el.get('read_by_rust_count')}+{el.get('no_consumer_count')} != {el.get('evidence_files_count')}")

        rp, rp_rel = self._read_claim("rust_test_binding_plan.json")
        if rp is not None:
            rsum = rp.get("summary", {})
            ok = (
                "__parse_error__" not in rp
                and rsum.get("high", 0) + rsum.get("medium", 0) + rsum.get("low", 0) + rsum.get("unmatched", 0) == rsum.get("hand_copied_total", -1)
                and len(rp.get("items", [])) == rsum.get("hand_copied_total", -1)
                and rsum.get("total_evidence", 0) == len(rp.get("items", []))
                and rsum.get("engine_bound_count", 0) + rsum.get("cross_file_only_count", 0) + rsum.get("unbound_count", 0) == rsum.get("total_evidence", -1)
                and rsum.get("engine_bound_count", 0) == sum(1 for i in rp.get("items", []) if i.get("status") == "engine_bound")
                and rsum.get("cross_file_only_count", 0) == sum(1 for i in rp.get("items", []) if i.get("status") == "cross_file_only")
                and rsum.get("unbound_count", 0) == sum(1 for i in rp.get("items", []) if i.get("status") == "unbound")
            )
            self.check(ok, "claims-rustplan", rp_rel or "rust_test_binding_plan.json", 1, "rust-plan-self-consistent",
                       "rust binding plan summary counts do not add up")

        rc, rc_rel = self._read_claim("recompute_summary.json")
        if rc is not None:
            ok = (
                "__parse_error__" not in rc
                and rc.get("all_ok") is True
                and rc.get("mismatches") == 0
                and rc.get("three_way_checks", {}).get("ok") == rc.get("three_way_checks", {}).get("total")
                and rc.get("kernel_models", {}).get("total_mismatches") == 0
            )
            self.check(ok, "claims-recompute", rc_rel or "recompute_summary.json", 1, "recompute-self-consistent",
                       f"recompute summary reports mismatches: {rc.get('mismatches')}")
            audit_p = self.repo_root / "reverse/evidence/corpus_coverage_audit.json"
            if audit_p.is_file() and "__parse_error__" not in rc:
                audit = json.loads(audit_p.read_text(encoding="utf-8"))
                c = rc.get("corpus", {})
                self.check(c.get("script_bodies") == audit.get("scripts_scanned") and c.get("total_commands") == audit.get("total_commands"),
                           "claims-recompute", rc_rel or "recompute_summary.json", 1, "recompute-matches-corpus-audit",
                           "independent recompute corpus totals differ from corpus_coverage_audit.json")

        wi, wi_rel = self._read_claim("wine_image_audit.json")
        if wi is not None:
            ok_wi = (
                "__parse_error__" not in wi
                and wi.get("ok") is True
                and wi.get("history_ok") is True
                and wi.get("container_fs", {}).get("ok") is True
                and wi.get("image_tar_layers", {}).get("ok") is True
                and wi.get("smoke", {}).get("exit_code") == 42
                and wi.get("smoke", {}).get("stdout") == "SMOKE_OK"
            )
            self.check(ok_wi, "claims-wine-image", wi_rel or "wine_image_audit.json", 1, "wine-image-copyright-audit",
                       "wine_image_audit.json failed or smoke gate mismatch")

        cov, cov_rel = self._read_claim("coverage_and_vm_trace.json")
        if cov is not None and "__parse_error__" not in cov:
            ce = cov.get("corpus_coverage_expansion")
            if ce:
                ok_ce = (
                    ce.get("baseline_executed_pairs", 0) + ce.get("new_pairs_covered", 0) == ce.get("new_executed_pairs_total", -1)
                    and ce.get("baseline_corpus_pairs", 0) - ce.get("new_executed_pairs_total", 0) == ce.get("remaining_uncovered", -1)
                    and ce.get("kw_set_format_verified") is True
                )
                self.check(ok_ce, "claims-coverage", cov_rel or "coverage_and_vm_trace.json", 1, "coverage-arithmetic",
                           f"coverage expansion arithmetic inconsistent: {ce.get('baseline_executed_pairs')}+{ce.get('new_pairs_covered')} != {ce.get('new_executed_pairs_total')}")
                self._check_doc_marker_int("expanded_executed_pairs", ce.get("new_executed_pairs_total", -1), "coverage_and_vm_trace.json new_executed_pairs_total")
                self._check_doc_marker_int("expanded_new_pairs", ce.get("new_pairs_covered", -1), "coverage_and_vm_trace.json new_pairs_covered")
            vt = cov.get("vm_fingerprint_trace")
            if vt:
                ok_vt = (
                    vt.get("all_scenarios_ok") is True
                    and vt.get("all_builds_trace_identical") is True
                    and vt.get("scenario_count") == len(vt.get("scenarios", {}))
                    and vt.get("scenario_count", 0) >= 3
                )
                self.check(ok_vt, "claims-vm-trace", cov_rel or "coverage_and_vm_trace.json", 1, "vm-trace-consistent",
                           "VM fingerprint trace scenarios failed or differ across builds")

    def run_independent_recompute(self, optional_if_missing=False, explicit=False):
        ysbin = _paths.extracted_ysbin(self.work_root)
        script = SCRIPT_DIR / "independent_recompute.py"
        label = "scripts/independent_recompute.py"
        if not ysbin.joinpath("ysc.ybn").is_file() or not ysbin.joinpath("yst_list.ybn").is_file():
            if not optional_if_missing or explicit:
                self.check(False, "recompute-corpus", label, 1, "extracted-ysbin-present",
                           f"extracted ysbin missing at {ysbin}; run bootstrap.py first")
            else:
                print("corpus recompute: skipped (run bootstrap.py to enable)")
            return
        r = subprocess.run(
            [sys.executable, str(script), "--ysbin", str(ysbin), "--evidence", str(self.repo_root / "reverse/evidence")],
            capture_output=True, text=True,
        )
        self.check(r.returncode == 0, "recompute-corpus", label, 1, "independent-recompute-exit",
                   f"independent_recompute.py exited {r.returncode}: {(r.stdout + r.stderr).strip()[-300:]}")
        with tempfile.NamedTemporaryFile(suffix=".json", delete=False) as tmp:
            tmp_path = Path(tmp.name)
        try:
            r2 = subprocess.run(
                [sys.executable, str(script), "--ysbin", str(ysbin), "--evidence", str(self.repo_root / "reverse/evidence"), "--out", str(tmp_path)],
                capture_output=True, text=True,
            )
            if r2.returncode == 0 and tmp_path.is_file():
                full = json.loads(tmp_path.read_text(encoding="utf-8"))
                committed, _ = self._read_claim("recompute_summary.json")
                if committed is not None and "__parse_error__" not in committed:
                    tw = full.get("three_way_checks") or []
                    tw_live = {
                        "ok": sum(1 for x in tw if x.get("ok")),
                        "total": len(tw),
                        "failed": [x.get("name") for x in tw if not x.get("ok")],
                    }
                    sys.path.insert(0, str(SCRIPT_DIR))
                    try:
                        from independent_recompute import build_claims_summary
                        live_summary = build_claims_summary(full)
                    finally:
                        if str(SCRIPT_DIR) in sys.path:
                            sys.path.remove(str(SCRIPT_DIR))
                    self.check(
                        committed == live_summary,
                        "recompute-corpus", "claims/recompute_summary.json", 1, "committed-recompute-matches-live",
                        "committed claims/recompute_summary.json differs from live build_claims_summary(independent_recompute)",
                    )
        finally:
            if tmp_path.exists():
                tmp_path.unlink()

    def run_with_smt(self):
        script = SCRIPT_DIR / "verify_smt_equivalence.py"
        r = subprocess.run([sys.executable, str(script)], capture_output=True, text=True)
        self.check(r.returncode == 0, "with-smt", "scripts/verify_smt_equivalence.py", 1, "smt-script-exit-zero",
                   f"verify_smt_equivalence.py exited {r.returncode}: {(r.stdout + r.stderr).strip()[-400:]}")
        smt, _ = self._read_claim("smt_summary.json")
        if smt is not None:
            self.check(all(p.get("status") == "unsat" and p.get("negative_control_status") == "sat" for p in smt.get("propositions", [])),
                       "with-smt", "claims/smt_summary.json", 1, "smt-claims-unsat-and-neg-sat",
                       "claims/smt_summary.json contains proposition without unsat or negative control without sat")

    def run_with_wine(self):
        if Path("/inputs/sdk.exe").is_file() and Path("/inputs/game_exe.exe").is_file():
            cmd = [sys.executable, str(SCRIPT_DIR / "run_wine_suite.py"), "--write-claims"]
            r = subprocess.run(cmd, capture_output=True, text=True, env=dict(os.environ))
        else:
            sh = self.repo_root / "reverse/wine/run-in-docker.sh"
            cmd = ["bash", str(sh), "--task", "all", "--write-claims"]
            if getattr(self, "cli_sdk", None):
                cmd += ["--sdk-exe", str(self.cli_sdk)]
            if getattr(self, "cli_game", None):
                cmd += ["--game-exe", str(self.cli_game)]
            r = subprocess.run(cmd, capture_output=True, text=True)
        self.check(r.returncode == 0, "with-wine", "reverse/wine/run-in-docker.sh", 1, "wine-suite-exit-zero",
                   f"Wine suite exited {r.returncode}: {(r.stdout + r.stderr).strip()[-400:]}")
        wt, _ = self._read_claim("wine_trace_summary.json")
        if wt is not None:
            self.check(wt.get("mismatched_fields") == 0 and wt.get("all_nonzero_completed") is True,
                       "with-wine", "claims/wine_trace_summary.json", 1, "wine-claims-zero-mismatch",
                       f"wine_trace_summary mismatched_fields={wt.get('mismatched_fields')}")

    # ---------------- with-binaries checks ----------------

    def check_pe_timestamps_and_hashes(self, pefile, sdk_path, game_path):
        for label, p, kind in (("SDK", sdk_path, "sdk"), ("game", game_path, "game")):
            sha = _paths.sha256_file(p)
            self.check(sha == _paths.EXPECTED_BINARY_SHA256[kind], "pe-identity", f"{label} exe", 1,
                       f"{kind}-sha256", f"expected {_paths.EXPECTED_BINARY_SHA256[kind]} got {sha}")
            pe = pefile.PE(str(p), fast_load=True)
            ts = pe.FILE_HEADER.TimeDateStamp
            self.check(ts == _paths.EXPECTED_BINARY_TIMESTAMP[kind], "pe-identity", f"{label} exe", 1,
                       f"{kind}-timedatestamp", f"expected {_paths.EXPECTED_BINARY_TIMESTAMP[kind]} got {ts}")

    def _read_va(self, pefile, path, va, n):
        pe = pefile.PE(str(path), fast_load=True)
        base = pe.OPTIONAL_HEADER.ImageBase
        rva = va - base
        for s in pe.sections:
            if s.VirtualAddress <= rva and rva + n <= s.VirtualAddress + s.SizeOfRawData:
                pe.__unpack_data__  # no-op
                with open(path, "rb") as fh:
                    fh.seek(s.PointerToRawData + (rva - s.VirtualAddress))
                    return fh.read(n)
        raise ValueError(f"VA {va:#x}..{va+n:#x} not inside raw sections of {path}")

    def _text_section(self, path):
        import pefile
        pe = pefile.PE(str(path), fast_load=True)
        for s in pe.sections:
            if s.Name.startswith(b".text"):
                return pe.OPTIONAL_HEADER.ImageBase + s.VirtualAddress, s.get_data()
        raise ValueError("no .text section")

    def check_range_tables(self, pefile):
        self.sdk_min = self._read_va(pefile, self.cli_sdk, 0x5965A0, 96)
        self.sdk_max = self._read_va(pefile, self.cli_sdk, 0x596600, 96)
        game_min = self._read_va(pefile, self.cli_game, 0x5975A0, 96)
        game_max = self._read_va(pefile, self.cli_game, 0x597600, 96)
        self.check(self.sdk_min == game_min and self.sdk_max == game_max, "range-table",
                   "§4.1 range min/max", 1, "minmax-96b-equal",
                   "range min/max tables (96 bytes) differ between SDK and game")
        mins = struct.unpack("<24i", self.sdk_min)
        maxs = struct.unpack("<24i", self.sdk_max)
        self.check(len(mins) == 24 and mins[3] == 0 and maxs[3] == 1 and maxs[12] == 256, "range-table",
                   "§4.1 range min/max", 1, "minmax-values", f"unexpected min/max values {mins} {maxs}")

    def check_static_handler_table(self, pefile, capstone):
        t2, rel_t2, s, e = self._require_section("3.1")
        rows = []
        for l in t2[s:e].splitlines():
            if l.startswith("| ") and not l.startswith("| ---") and "Game slot" not in l:
                cells = [c.strip().replace("*", "").replace("`", "") for c in l.strip("|").split("|")]
                if cells and cells[0].isdigit():
                    rows.append(cells)
        hs = self._simulate_table_init(capstone, self.cli_sdk, 0x454628, 0x4549A2, 0x788BA0, 103, 0x4514F0)
        hg = self._simulate_table_init(capstone, self.cli_game, 0x456006, 0x456394, 0x78A940, 104, 0x452D28)
        self.check(len(hs) == 103 and len(hg) == 104, "handler-table-pe", rel_t2,
                   self.line_of(t2, s), "handler-table-sizes", "table slot counts mismatch")
        for r in rows:
            gs = int(r[0])
            ssk, hs_c, hg_c = r[2], r[3], r[4]
            ln = self.line_of(t2, s + t2[s:e].find("| " + str(gs) + " |"))
            exp_g = 0x452D28 if hg_c == "default" else int(hg_c, 16)
            self.check(hg[gs] == exp_g, "handler-table-pe", rel_t2, ln,
                       f"game-handler-slot:{gs}", f"rebuilt game table slot {gs} = {hg[gs]:#x}, §3.1 says {exp_g:#x}")
            if ssk.isdigit():
                exp_s = 0x4514F0 if hs_c == "default" or hs_c.startswith("—") else int(hs_c, 16)
                self.check(hs[int(ssk)] == exp_s, "handler-table-pe", rel_t2, ln,
                           f"sdk-handler-slot:{ssk}", f"rebuilt SDK table slot {ssk} = {hs[int(ssk)]:#x}, §3.1 says {exp_s:#x}")

    def _simulate_table_init(self, capstone, path, start_va, end_va, table_va, slot_count, default_handler):
        tv, td = self._text_section(path)
        md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
        tbl = [default_handler] * slot_count
        for ins in md.disasm(td[start_va - tv:end_va - tv], start_va):
            if ins.mnemonic == "ret":
                break
            if ins.mnemonic == "mov":
                dst, src = [x.strip() for x in ins.op_str.split(",", 1)]
                m = re.fullmatch(r"dword ptr \[0x([0-9a-f]+)\]", dst)
                if m and src.startswith("0x"):
                    addr, val = int(m.group(1), 16), int(src, 16)
                    if table_va <= addr < table_va + 4 * slot_count:
                        tbl[(addr - table_va) // 4] = val
        return tbl

    def check_tag_table(self, pefile, capstone):
        ts = self._simulate_tag_init(capstone, self.cli_sdk, 0x45AF90, 0x798E60)
        tg = self._simulate_tag_init(capstone, self.cli_game, 0x45CFB0, 0x79AC00)
        t6_full, rel, s6, e6 = self._require_section("15.3")
        t6 = t6_full[s6:e6]
        matched = 0
        for l in t6.splitlines():
            m = re.match(r"^\| `(\d+)` \(`0x[0-9a-f]+`\) \| `0x([0-9a-f]+)`(?: \(SDK\))? / `0x([0-9a-f]+)`(?: \(game\))? \|", l)
            if m:
                tag, sa, ga = int(m.group(1)), int(m.group(2), 16), int(m.group(3), 16)
                ln = self.line_of(t6, t6.find(l))
                matched += 1
                self.check(ts[tag] == sa and tg[tag] == ga, "tag-table-pe", rel, ln, f"tag-handler:{tag}",
                           f"tag {tag} rebuilt table = {ts[tag]:#x}/{tg[tag]:#x}, doc says {sa:#x}/{ga:#x}")
        self.check(matched == 31, "tag-table-pe", rel, 1, "tag-table-31-rows", f"expected 31 tag rows, matched {matched}")

    def _simulate_tag_init(self, capstone, path, start_va, table_va):
        tv, td = self._text_section(path)
        md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
        mem = {}
        regs = {"eax": 0, "edx": 1}
        flags_zf = False
        flags_slt = False
        pc = start_va
        steps = 0
        while steps < 5000:
            steps += 1
            ins = next(md.disasm(td[pc - tv:pc - tv + 15], pc, count=1), None)
            if ins is None or ins.mnemonic == "ret":
                break
            mn, op = ins.mnemonic, ins.op_str
            nxt = ins.address + ins.size
            if mn == "mov":
                dst, src = [x.strip() for x in op.split(",", 1)]
                val = int(src, 16) if src.startswith("0x") else regs.get(src, 0)
                if dst == "eax":
                    regs["eax"] = val & 0xFFFFFFFF
                elif dst == "edx":
                    regs["edx"] = val & 0xFFFFFFFF
                m_abs = re.fullmatch(r"dword ptr \[0x([0-9a-f]+)\]", dst)
                m_idx = re.fullmatch(r"dword ptr \[eax \+ 0x([0-9a-f]+)\]", dst)
                if m_abs:
                    mem[int(m_abs.group(1), 16)] = val & 0xFFFFFFFF
                elif m_idx:
                    mem[regs["eax"] + int(m_idx.group(1), 16)] = val & 0xFFFFFFFF
            elif mn == "xor" and op == "eax, eax":
                regs["eax"] = 0
                flags_zf = True
            elif mn == "add":
                dst, imm = [x.strip() for x in op.split(",")]
                if dst == "eax":
                    regs["eax"] = (regs["eax"] + int(imm, 16)) & 0xFFFFFFFF
                    flags_zf = regs["eax"] == 0
            elif mn == "cmp":
                dst, imm = [x.strip() for x in op.split(",")]
                lhs, rhs = regs.get(dst, 0), int(imm, 16)
                flags_zf = lhs == rhs
                flags_slt = ((lhs if lhs < (1 << 31) else lhs - (1 << 32)) < (rhs if rhs < (1 << 31) else rhs - (1 << 32)))
            elif mn == "test":
                a1, a2 = [x.strip() for x in op.split(",")]
                flags_zf = (regs.get(a1, 0) & regs.get(a2, 0)) == 0
            elif mn == "jl":
                if flags_slt:
                    nxt = int(op, 16)
            elif mn == "jne":
                if not flags_zf:
                    nxt = int(op, 16)
            elif mn == "je":
                if flags_zf:
                    nxt = int(op, 16)
            elif mn == "jmp":
                nxt = int(op, 16)
            pc = nxt
        return [mem.get(table_va + 4 * i, 0) for i in range(256)]

    def check_evaluator_entries(self, pefile, capstone):
        t6_full, rel6, s, e = self._require_section("15.3")
        t6 = t6_full[s:e]
        rows = []
        for l in t6.splitlines():
            m = re.match(r"^\| [^|]+ \| `0x([0-9a-f]+)` \| `0x([0-9a-f]+)` \|$", l.strip())
            if m:
                rows.append((int(m.group(1), 16), int(m.group(2), 16)))
        tv_s, td_s = self._text_section(self.cli_sdk)
        tv_g, td_g = self._text_section(self.cli_game)
        md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
        for i, (sa, ga) in enumerate(rows):
            ins_s = next(md.disasm(td_s[sa - tv_s:sa - tv_s + 15], sa, count=1), None)
            ins_g = next(md.disasm(td_g[ga - tv_g:ga - tv_g + 15], ga, count=1), None)
            ok_s = ins_s is not None and ins_s.address == sa and ins_s.size > 0
            ok_g = ins_g is not None and ins_g.address == ga and ins_g.size > 0
            self.check(ok_s and ok_g, "evaluator-entries", rel6,
                       self.line_of(t6_full, s + t6.find(f"0x{sa:x}")), f"eval-entry-{i}",
                       f"evaluator pair {sa:#x}/{ga:#x} not valid instruction starts ({ok_s}, {ok_g})")
        self.check(len(rows) >= 7, "evaluator-entries", rel6, 1,
                   "eval-entry-count", f"parsed {len(rows)} evaluator rows (<7)")

    def check_yse_and_hex_decimal_pairs(self):
        ysbin = _paths.extracted_ysbin(self.work_root)
        yse_file = ysbin / "yse.ybn"
        codes = {}
        if yse_file.is_file():
            yse = parse_yse(yse_file.read_bytes())
            codes = {c: msg for c, msg in yse["errors"]}
            self.check(len(codes) == 121, "error-codes", str(yse_file), 1, "yse-121-codes",
                       f"yse error count {len(codes)} != 121")
        else:
            self.check(True, "error-codes", str(yse_file), 1, "yse-skip-no-extract",
                       "yse.ybn not extracted yet; skipping error-table membership (decimal arithmetic still checked)")

        files = [self.doc_root / "docs/RE-EUPHORIA.md"] + sorted((self.doc_root / "docs/reverse").glob("*.md"))
        pair_count = 0
        for p in files:
            if not p.is_file():
                continue
            t = p.read_text(encoding="utf-8")
            rel = str(p.relative_to(self.doc_root))
            for m_pair in re.finditer(r"`0x([0-9a-fA-F]{5,6})`\s*(?:=|\()\s*\*{0,2}`?(\d{5,6})`?", t):
                h, d = m_pair.group(1), m_pair.group(2)
                iv = int(h, 16)
                dv = int(d)
                is_error_pair = (iv == dv) or (100000 <= dv <= 999999 and 0x18000 <= iv <= 0xE0000)
                if not is_error_pair:
                    continue
                pair_count += 1
                ln = self.line_of(t, m_pair.start())
                self.check(iv == dv, "error-codes", rel, ln, f"hex-dec-match-0x{h}",
                           f"0x{h} = {iv} decimal, but doc writes {d}")
                if codes:
                    self.check(dv in codes, "error-codes", rel, ln, f"yse-code-exists-{dv}",
                               f"decimal error code {dv} not present in yse.ybn ({len(codes)} codes)")
        self.check(pair_count > 0, "error-codes", "docs/reverse", 1, "error-pairs-found",
                   f"checked {pair_count} hex=decimal error code pairs")

    def check_section_16_1_constants(self, pefile, capstone):
        b128 = self._read_va(pefile, self.cli_game, 0x572570, 8)
        dval = struct.unpack("<d", b128)[0]
        self.check(dval == 1.28, "section16-pe", "§16.1 MATH3D scale", 1,
                   "game-1.28-double", f"game [0x572570] double = {dval} != 1.28")
        tv_g, td_g = self._text_section(self.cli_game)
        md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
        hits = [ins for ins in md.disasm(td_g[0x441A2C - tv_g:0x442800 - tv_g], 0x441A2C) if "0x572570" in ins.op_str and ins.mnemonic == "fmul"]
        self.check(len(hits) == 6, "section16-pe", "§16.1 MATH3D scale", 1,
                   "game-1.28-six-refs", f"found {len(hits)} fmul [0x572570] references in MATH3D != 6")

        found161 = self._find_section("16.1")
        if found161:
            t7_full, rel7 = found161[0], found161[1]
            t161 = t7_full[found161[2]:found161[3]]
            self.check("1.28" in t161 and "0x572570" in t161, "section16-pe",
                       rel7, 1, "doc-1.28-present",
                       "§16.1 must cite 1.28 and 0x572570 matching PE bytes")
        else:
            self.check(False, "section16-pe", "docs/reverse", 1, "section-16.1-present", "missing §16.1")

        # Keyword positions in §3.2 vs ysc.ybn when extracted
        ysbin = _paths.extracted_ysbin(self.work_root)
        if (ysbin / "ysc.ybn").is_file():
            ysc = parse_yscm((ysbin / "ysc.ybn").read_bytes())
            cmds = {c["name"]: [a[0] for a in c["args"]] for c in ysc["commands"]}
            self.check(cmds["CG"][39] == "LINT2" and len(cmds["CG"]) == 40, "section16-pe",
                       "ysc.ybn", 1, "cg-lint2-kw39", f"CG LINT2 position mismatch: {cmds['CG'][38:]}")
            self.check(cmds["CGINFO"][20] == "LINT2" and cmds["CGINFO"][21:24] == ["LET", "SET", "SET2"], "section16-pe",
                       "ysc.ybn", 1, "cginfo-lint2-kw20", f"CGINFO positions mismatch: {cmds['CGINFO'][19:24]}")
            names = [c["name"] for c in ysc["commands"]]
            self.check(names[77] == "SYSTEMINFO" and names[78] == "TASK" and names[99] == "PRODUCT" and len(names) == 104,
                       "section16-pe", "ysc.ybn", 1, "game-only-command-positions",
                       f"ysc positions 77/78/99 mismatch: {names[76:80]}")

            # YSTB TASK opcode from corpus (if present):
            yst17 = ysbin / "yst00017.ybn"
            if yst17.is_file():
                raw = yst17.read_bytes()
                s1 = struct.unpack_from("<I", raw, 0x0C)[0]
                key = bytes.fromhex("781b7330")
                inst_a = bytes(b ^ key[i & 3] for i, b in enumerate(raw[0x20:0x20 + s1]))
                self.check(inst_a[440 * 4] == 78, "index-spaces", "yst00017.ybn", 1, "task-ytb-opcode-78",
                           f"yst00017 pc=440 TASK opcode byte = {inst_a[440*4]} != 78")


def _paths_binary_artifact_sha(s):
    return s


def yl_sha_expected(t1):
    m = re.search(r"`ysbin/yst_list\.ybn`[^\n]*`([0-9a-f]{64})`", t1)
    return m.group(1) if m else _paths_binary_artifact_sha_expected()


def _paths_binary_artifact_sha_expected():
    return "4812cbdeaa586dc28714a5a59c9c1f31add61c16bbde68b10f6ea4a0490583d8"


def collect_slugs_for_file(text, return_set=False, for_sections=False):
    seen = {}
    out = {}
    slugs = set()
    for m in re.finditer(r"^(#{1,6})\s+(.*?)\s*#*$", text, re.M):
        raw = m.group(2)
        sl = github_slug(raw, seen)
        slugs.add(sl)
        sm = re.match(r"(\d+(?:\.\d+)*)\b", raw)
        if sm and sm.group(1) not in out:
            out[sm.group(1)] = sl
    if return_set:
        return slugs
    return out


def _load_original_section_entries():
    p = REPO_ROOT / "reverse" / "claims" / "original_sections.json"
    if not p.is_file():
        return {}
    return json.loads(p.read_text(encoding="utf-8"))["baseline_sections"]


def _load_original_80_sections():
    return set(_load_original_section_entries().keys())


def recompute_corpus(ysbin_dir):
    key = bytes.fromhex("781b7330")
    ysc = parse_yscm((ysbin_dir / "ysc.ybn").read_bytes())
    name_by_opcode = {i: c["name"] for i, c in enumerate(ysc["commands"])}
    kw_by_name = {c["name"]: {k: a[0] for k, a in enumerate(c["args"])} for c in ysc["commands"]}

    def parse_ystb_bytes(d):
        if d[:4] != b"YSTB":
            return None
        ver, count, s1, s2, s3, s4 = struct.unpack_from("<6I", d, 4)
        a1, a2, a3 = 0x20 + s1, 0x20 + s1 + s2, 0x20 + s1 + s2 + s3
        if a3 + s4 > len(d):
            return None
        inst = bytes(b ^ key[i & 3] for i, b in enumerate(d[0x20:a1]))
        aidx = bytes(b ^ key[i & 3] for i, b in enumerate(d[a1:a2]))
        return count, inst, aidx

    script_bodies = 0
    total_commands = 0
    total_windows = 0
    cgact_total = 0
    cgact_kw_counts = Counter()
    cgact_sets = Counter()
    cg_total = 0
    cg_kw_counts = Counter()

    for p in sorted(ysbin_dir.glob("yst[0-9]*.ybn")):
        if not re.fullmatch(r"yst\d{5}\.ybn", p.name):
            continue
        parsed = parse_ystb_bytes(p.read_bytes())
        if not parsed:
            continue
        script_bodies += 1
        count, inst, aidx = parsed
        arg_at = 0
        for pc in range(count):
            opcode = inst[pc * 4]
            argc = inst[pc * 4 + 1]
            cname = name_by_opcode.get(opcode, f"UNK_{opcode}")
            total_commands += 1
            kws = []
            for a in range(argc):
                off_w = arg_at * 12
                kw_b = aidx[off_w]
                kws.append(kw_b)
                arg_at += 1
                total_windows += 1
                if cname == "CGACT":
                    cgact_kw_counts[kw_by_name["CGACT"].get(kw_b, f"kw{kw_b}")] += 1
                elif cname == "CG":
                    cg_kw_counts[kw_by_name["CG"].get(kw_b, f"kw{kw_b}")] += 1
            if cname == "CGACT":
                cgact_total += 1
                names = sorted({kw_by_name["CGACT"].get(k, f"kw{k}") for k in kws})
                cgact_sets["+".join(names) if names else "(none)"] += 1
            elif cname == "CG":
                cg_total += 1

    cgact_unused_flat = [
        f"{kw_by_name['CGACT'][i]} (kw {i})"
        for i in sorted(kw_by_name["CGACT"])
        if cgact_kw_counts[kw_by_name["CGACT"][i]] == 0
    ]
    return {
        "script_bodies": script_bodies,
        "total_commands": total_commands,
        "total_windows": total_windows,
        "cgact_total": cgact_total,
        "cgact_distinct_sets": len(cgact_sets),
        "cgact_used_counts": dict(cgact_kw_counts),
        "cgact_unused_flat": cgact_unused_flat,
        "cg_total": cg_total,
        "cg_kw_counts": dict(cg_kw_counts),
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description="Verify documentation claims against evidence and binaries")
    parser.add_argument("--fast", action="store_true", help="pure stdlib checks only (default)")
    parser.add_argument("--with-binaries", action="store_true")
    parser.add_argument("--with-unicorn", action="store_true")
    parser.add_argument("--recompute-corpus", action="store_true")
    parser.add_argument("--with-smt", action="store_true")
    parser.add_argument("--with-wine", action="store_true")
    parser.add_argument("--doc-root", type=Path, default=REPO_ROOT, help="root directory containing docs/ to verify (negative testing)")
    parser.add_argument("--sdk-exe", type=Path)
    parser.add_argument("--game-exe", type=Path)
    parser.add_argument("--work", type=Path, help="override reverse/.work root for extracted data lookup")
    args = parser.parse_args(argv)

    chk = Checker(args.doc_root, REPO_ROOT, work_root=args.work)
    chk.cli_sdk = args.sdk_exe
    chk.cli_game = args.game_exe
    chk.run_fast()
    if args.recompute_corpus:
        chk.run_independent_recompute(explicit=True)
    if args.with_binaries:
        chk.run_with_binaries()
    if not chk.failures and args.with_unicorn:
        if args.sdk_exe is not None or args.game_exe is not None:
            for attr, val in (("sdk_exe", args.sdk_exe), ("game_exe", args.game_exe)):
                if val is not None:
                    os.environ[f"YURIS_{attr.upper()}"] = str(val.resolve())
        chk.run_with_unicorn()
    if not chk.failures and args.with_smt:
        chk.run_with_smt()
    if not chk.failures and args.with_wine:
        chk.run_with_wine()
    mode_label = (
        "fast"
        + ("+binaries" if args.with_binaries else "")
        + ("+unicorn" if args.with_unicorn else "")
        + ("+recompute-corpus" if args.recompute_corpus else "")
        + ("+smt" if args.with_smt else "")
        + ("+wine" if args.with_wine else "")
    )
    print(f"verify_doc_claims mode: {mode_label}")
    return chk.report()


if __name__ == "__main__":
    sys.exit(main())
