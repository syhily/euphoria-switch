#!/usr/bin/env python3
import json
import sys
from pathlib import Path

from paths import REVERSE_ROOT, results_dir

EVIDENCE_ROOT = REVERSE_ROOT / "evidence"


def wants_check(argv=None):
    args = list(sys.argv[1:] if argv is None else argv)
    return "--check" in args or "--update" in args or "--write-evidence" in args


def write_evidence_enabled(argv=None):
    args = list(sys.argv[1:] if argv is None else argv)
    return "--write-evidence" in args or "--update" in args


def check_mode_enabled(argv=None):
    args = list(sys.argv[1:] if argv is None else argv)
    return "--check" in args and not write_evidence_enabled(args)


def evidence_output_path(name, write_evidence=False, work=None):
    if write_evidence or write_evidence_enabled():
        EVIDENCE_ROOT.mkdir(parents=True, exist_ok=True)
        return EVIDENCE_ROOT / name
    out_dir = results_dir(work)
    out_dir.mkdir(parents=True, exist_ok=True)
    return out_dir / name


def _diff_values(expected, actual, path=""):
    diffs = []
    if isinstance(expected, dict) and isinstance(actual, dict):
        for key in sorted(set(expected) | set(actual), key=str):
            sub = f"{path}.{key}" if path else str(key)
            if key not in expected:
                diffs.append(f"{sub}: unexpected key in output = {actual[key]!r}")
            elif key not in actual:
                diffs.append(f"{sub}: missing in output (evidence = {expected[key]!r})")
            else:
                diffs.extend(_diff_values(expected[key], actual[key], sub))
                if len(diffs) >= 25:
                    return diffs[:25]
    elif isinstance(expected, list) and isinstance(actual, list):
        if len(expected) != len(actual):
            diffs.append(f"{path}: length differs evidence={len(expected)} output={len(actual)}")
        else:
            for i, (a, b) in enumerate(zip(expected, actual)):
                diffs.extend(_diff_values(a, b, f"{path}[{i}]"))
                if len(diffs) >= 25:
                    return diffs[:25]
    elif isinstance(expected, float) or isinstance(actual, float):
        if isinstance(expected, (int, float)) and isinstance(actual, (int, float)):
            if expected != actual and not (expected != expected and actual != actual):
                if abs(float(expected) - float(actual)) > 1e-12:
                    diffs.append(f"{path}: evidence={expected!r} output={actual!r}")
        else:
            diffs.append(f"{path}: evidence={expected!r} output={actual!r}")
    else:
        if expected != actual:
            diffs.append(f"{path}: evidence={expected!r} output={actual!r}")
    return diffs


def emit_json(filename, data, write_evidence=False, check=None, argv=None):
    do_check = check_mode_enabled(argv) if check is None else check
    ref_path = EVIDENCE_ROOT / filename
    if do_check:
        if not ref_path.is_file():
            print(f"[FAIL] --check: reference evidence missing: {ref_path}")
            sys.exit(1)
        expected = json.loads(ref_path.read_text(encoding="utf-8"))
        canonical = json.loads(json.dumps(data, ensure_ascii=False))
        diffs = _diff_values(expected, canonical)
        if diffs:
            print(f"[FAIL] --check mismatch against {ref_path} ({len(diffs)} differences shown):")
            for line in diffs:
                print(f"  {line}")
            sys.exit(1)
        print(f"[OK] --check {filename} matches {ref_path} ({len(data) if isinstance(data, (dict, list)) else 1} top-level entries)")
        return ref_path

    dst = evidence_output_path(filename, write_evidence=write_evidence)
    text = json.dumps(data, indent=2, ensure_ascii=False) + "\n"
    dst.write_text(text, encoding="utf-8")
    if not write_evidence_enabled() and not write_evidence:
        print(f"wrote {dst} (use --write-evidence to update reverse/evidence/, or --check to compare)")
    return dst


def emit_text(filename, text, write_evidence=False, check=None, argv=None):
    do_check = check_mode_enabled(argv) if check is None else check
    ref_path = EVIDENCE_ROOT / filename
    if do_check:
        if not ref_path.is_file():
            print(f"[FAIL] --check: reference evidence missing: {ref_path}")
            sys.exit(1)
        expected = ref_path.read_text(encoding="utf-8")
        if expected != text:
            print(f"[FAIL] --check mismatch against {ref_path}")
            sys.exit(1)
        print(f"[OK] --check {filename} matches {ref_path}")
        return ref_path

    dst = evidence_output_path(filename, write_evidence=write_evidence)
    dst.write_text(text, encoding="utf-8")
    return dst


def load_reference_or_result(filename):
    ref = EVIDENCE_ROOT / filename
    if ref.is_file():
        return ref.read_text(encoding="utf-8")
    res = results_dir() / filename
    if res.is_file():
        return res.read_text(encoding="utf-8")
    raise FileNotFoundError(f"neither {ref} nor {res} exists (run SDK suite first or bootstrap)")
