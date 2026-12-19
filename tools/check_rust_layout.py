#!/usr/bin/env python3
"""Fail when the Rust layout regresses: oversized modules or test files, tests under src/, direct evidence paths.

The exemption lists hold the files that still exceed the limit; remove entries as they are split.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAX_LINES = 300

# bindgen output for deko3d; regenerate instead of editing.
LINE_EXEMPT = [
    "crates/yu-backend-deko3d/src/ffi.rs",
    # one hal trait impl per file; the impl cannot span files and the methods are already small
    "crates/yu-backend-deko3d/src/command/encoder.rs",
    "crates/yu-backend-deko3d/src/device.rs",
    # data tables
    "crates/yu-model/src/sysvar_abi/decls.rs",
    "crates/yu-devtools/src/bin/perf/scenario_defs.rs",
    # single long functions (command handlers, constructors, per-frame planner); split by phase when touched next
    "crates/yu-devtools/src/bin/perf/json.rs",
    "crates/yu-devtools/src/bin/perf/step.rs",
    "crates/yu-engine/src/engine/boot/run.rs",
    "crates/yu-engine/src/engine/startup.rs",
    "crates/yu-engine/src/engine/tick.rs",
    "crates/yu-gfx/src/state/cgact/copy.rs",
    "crates/yu-gfx/src/state/cgact/image.rs",
    "crates/yu-render/src/core/text/text_composer.rs",
    "crates/yu-render/src/core/text/text_composer/fonts.rs",
    "crates/yu-render/src/core/text/text_composer/paint.rs",
    "crates/yu-render/src/core/texture/prefetch.rs",
    "crates/yu-render/src/soft/render/image_op/apply.rs",
    "crates/yu-render/src/wgpu/passes.rs",
    "crates/yu-render/src/wgpu/pipelines/build.rs",
    "crates/yu-render/src/wgpu/plan/build.rs",
    "crates/yu-render/src/wgpu/plan/pixels.rs",
    "crates/yu-render/src/wgpu/plan/text/apply.rs",
    "crates/yu-render/src/wgpu/readback.rs",
    "crates/yu-render/src/wgpu/render/encode_passes.rs",
    "crates/yu-render/src/wgpu/text_gpu.rs",
    "crates/yu-translate/src/review/workflow/build.rs",
    "crates/yu-translate/src/review/workflow/commit.rs",
    "crates/yu-vm/src/extensions/handlers/product.rs",
    "crates/yu-vm/src/extensions/sysvar/read.rs",
    "crates/yu-vm/src/vm/handlers/variables/varinfo/query.rs",
    "crates/yu-vm/src/vm/plan/compile/variable.rs",
    "crates/yu-vm/src/vm/plan/run/complex.rs",
]

# A binary target cannot be imported by an integration test, so euphoria-perf keeps its unit tests in-file.
TEST_EXEMPT = [
    "crates/yu-devtools/src/bin/perf/",
]

TEST_LINE_EXEMPT = [
    "crates/yu-engine/tests/capture/matrix/blend.rs",
    "crates/yu-engine/tests/capture/matrix/explore_tests.rs",
    "crates/yu-engine/tests/capture/matrix/mix_source.rs",
    "crates/yu-engine/tests/capture/matrix/model.rs",
    "crates/yu-engine/tests/capture/matrix/step_event.rs",
    "crates/yu-gfx/tests/state/snapshot_index_tests.rs",
]


def rust_files(*parts):
    for path in sorted(ROOT.joinpath(*parts).rglob("*.rs")):
        yield path


def oversized():
    out = []
    for path in rust_files("crates"):
        rel = path.relative_to(ROOT).as_posix()
        exempt = TEST_LINE_EXEMPT if "/tests/" in f"/{rel}/" else LINE_EXEMPT
        if any(rel.startswith(prefix) or rel == entry for entry in exempt for prefix in [entry]):
            continue
        lines = len(path.read_text(encoding="utf-8").splitlines())
        if lines > MAX_LINES:
            out.append((rel, lines))
    return out


def tests_in_src():
    out = []
    pattern = re.compile(r"#\[(test|cfg\(test\))\]|mod\s+tests\s*\{")
    for path in rust_files("crates"):
        rel = path.relative_to(ROOT).as_posix()
        if "/src/" not in f"/{rel}/" or path.name == "test_evidence.rs":
            if path.name == "test_evidence.rs":
                out.append(rel)
            continue
        if any(rel.startswith(prefix) for prefix in TEST_EXEMPT):
            continue
        if pattern.search(path.read_text(encoding="utf-8")):
            out.append(rel)
    return out


def direct_evidence_paths():
    out = []
    for path in rust_files("crates"):
        rel = path.relative_to(ROOT).as_posix()
        if "/src/" in f"/{rel}/" and not rel.startswith("crates/yu-test-support/") and "reverse/evidence" in path.read_text(encoding="utf-8"):
            out.append(rel)
    return out


def main():
    problems = []
    for rel, lines in oversized():
        problems.append(f"{rel}: {lines} lines (limit {MAX_LINES})")
    for rel in tests_in_src():
        problems.append(f"{rel}: test code under src/")
    for rel in direct_evidence_paths():
        problems.append(f"{rel}: direct reverse/evidence path under src/")
    if problems:
        print("rust layout violations:")
        for problem in problems:
            print("  ", problem)
        return 1
    print("rust layout ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
