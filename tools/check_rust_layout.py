#!/usr/bin/env python3
"""Fail when the Rust layout regresses: oversized modules or test files, tests under src/, direct evidence paths.

The exemption lists hold the files that still exceed the limit; remove entries as they are split.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAX_LINES = 300
LINE_EXEMPT = [
    "crates/yu-format/src/codec/table_",
    "crates/yu-backend-deko3d/src/ffi.rs",
]
LINE_EXEMPT += [
    "crates/yu-backend-deko3d/src/command.rs",
    "crates/yu-backend-deko3d/src/lib.rs",
    "crates/yu-backend-deko3d/src/pipeline.rs",
    "crates/yu-engine/src/capture/gfx_capture.rs",
    "crates/yu-engine/src/engine/boot/boot_group.rs",
    "crates/yu-engine/src/engine/engine_group.rs",
    "crates/yu-engine/src/engine/movie.rs",
    "crates/yu-engine/src/engine/options.rs",
    "crates/yu-engine/src/engine/report.rs",
    "crates/yu-engine/src/engine/tick.rs",
    "crates/yu-engine/src/export/characters/export.rs",
    "crates/yu-engine/src/export/scenarios.rs",
    "crates/yu-engine/src/export/translate/write.rs",
    "crates/yu-engine/src/host_ui.rs",
    "crates/yu-engine/src/project/project_group.rs",
    "crates/yu-engine/src/subtitles.rs",
    "crates/yu-engine/src/uif.rs",
    "crates/yu-engine/src/uif/parse.rs",
    "crates/yu-font/src/render.rs",
    "crates/yu-format/src/codec/codec.rs",
    "crates/yu-gfx/src/frame.rs",
    "crates/yu-gfx/src/layer/blend/blend_mode.rs",
    "crates/yu-gfx/src/state/cg/cg_group.rs",
    "crates/yu-gfx/src/state/cg/gfx_state.rs",
    "crates/yu-gfx/src/state/cgact/cgact_group/copy.rs",
    "crates/yu-gfx/src/state/cgact/cgact_group/image.rs",
    "crates/yu-gfx/src/state/cgact/gfx_state.rs",
    "crates/yu-gfx/src/state/dispatch/gfx_state.rs",
    "crates/yu-gfx/src/state/frame/frame_group.rs",
    "crates/yu-gfx/src/state/frame/gfx_state.rs",
    "crates/yu-gfx/src/state/gfx_state.rs",
    "crates/yu-gfx/src/state/movie.rs",
    "crates/yu-gfx/src/state/node/gfx_state.rs",
    "crates/yu-gfx/src/state/params.rs",
    "crates/yu-gfx/src/state/query/gfx_state.rs",
    "crates/yu-gfx/src/state/text/gfx_state.rs",
    "crates/yu-gfx/src/state/trace.rs",
    "crates/yu-gfx/src/state/window.rs",
    "crates/yu-gfx/src/surface.rs",
    "crates/yu-gfx/src/surface/composite/composite_group.rs",
    "crates/yu-gfx/src/surface/frozen_surface.rs",
    "crates/yu-host-switch/src/bin/perf.rs",
    "crates/yu-host-switch/src/gpu/gpu_presenter.rs",
    "crates/yu-log/src/console.rs",
    "crates/yu-platform/src/movie.rs",
    "crates/yu-render/src/core/text.rs",
    "crates/yu-render/src/core/text/text_composer.rs",
    "crates/yu-render/src/core/text/text_composer/fonts.rs",
    "crates/yu-render/src/core/text/text_composer/paint.rs",
    "crates/yu-render/src/core/texture.rs",
    "crates/yu-render/src/core/texture/load.rs",
    "crates/yu-render/src/core/texture/movie.rs",
    "crates/yu-render/src/core/texture/prefetch.rs",
    "crates/yu-render/src/soft/imagefilters.rs",
    "crates/yu-render/src/soft/imageop.rs",
    "crates/yu-render/src/soft/render/draw/draw_group.rs",
    "crates/yu-render/src/soft/render/image_op/image.rs",
    "crates/yu-render/src/wgpu/passes.rs",
    "crates/yu-render/src/wgpu/passes/planner/plan_ops.rs",
    "crates/yu-render/src/wgpu/pipelines.rs",
    "crates/yu-render/src/wgpu/pipelines/core.rs",
    "crates/yu-render/src/wgpu/plan/pixels.rs",
    "crates/yu-render/src/wgpu/plan/plan/plan_group.rs",
    "crates/yu-render/src/wgpu/plan/text/text_group.rs",
    "crates/yu-render/src/wgpu/readback.rs",
    "crates/yu-render/src/wgpu/render/encode.rs",
    "crates/yu-render/src/wgpu/render/render_group.rs",
    "crates/yu-render/src/wgpu/surfaces/layer_surfaces.rs",
    "crates/yu-render/src/wgpu/text_gpu.rs",
    "crates/yu-render/src/wgpu/textures/target_set.rs",
    "crates/yu-render/src/wgpu/textures/texture_cache.rs",
    "crates/yu-rt/src/case_tables/wide.rs",
    "crates/yu-rt/src/event.rs",
    "crates/yu-rt/src/expr.rs",
    "crates/yu-rt/src/expr/evaluator.rs",
    "crates/yu-rt/src/input.rs",
    "crates/yu-rt/src/input/input_state.rs",
    "crates/yu-rt/src/other/handlers/product.rs",
    "crates/yu-rt/src/other/sysvar/read.rs",
    "crates/yu-rt/src/scriptpos.rs",
    "crates/yu-rt/src/sysvar.rs",
    "crates/yu-rt/src/sysvar_abi/decls.rs",
    "crates/yu-rt/src/tables.rs",
    "crates/yu-rt/src/text/text_state.rs",
    "crates/yu-rt/src/value.rs",
    "crates/yu-rt/src/value/read.rs",
    "crates/yu-rt/src/value/write.rs",
    "crates/yu-rt/src/vm/access.rs",
    "crates/yu-rt/src/vm/boot.rs",
    "crates/yu-rt/src/vm/decode/vm.rs",
    "crates/yu-rt/src/vm/handlers/control/vm/vm_group.rs",
    "crates/yu-rt/src/vm/handlers/file_io/save.rs",
    "crates/yu-rt/src/vm/handlers/file_io/vm.rs",
    "crates/yu-rt/src/vm/handlers/system.rs",
    "crates/yu-rt/src/vm/handlers/text.rs",
    "crates/yu-rt/src/vm/handlers/variables/assign.rs",
    "crates/yu-rt/src/vm/handlers/variables/varinfo/varinfo_group.rs",
    "crates/yu-rt/src/vm/handlers/vm.rs",
    "crates/yu-rt/src/vm/plan/aot/block_values.rs",
    "crates/yu-rt/src/vm/plan/aot/chain.rs",
    "crates/yu-rt/src/vm/plan/apply/vm.rs",
    "crates/yu-rt/src/vm/plan/archive.rs",
    "crates/yu-rt/src/vm/plan/compile/vm.rs",
    "crates/yu-rt/src/vm/plan/expr/compile_group.rs",
    "crates/yu-rt/src/vm/plan/expr/eval.rs",
    "crates/yu-rt/src/vm/plan/run/vm.rs",
    "crates/yu-rt/src/vm/plan/script/vm.rs",
    "crates/yu-rt/src/vm/tasks.rs",
    "crates/yu-rt/src/vm/vm_group.rs",
    "crates/yu-save/src/state/fileact.rs",
    "crates/yu-save/src/state/load.rs",
    "crates/yu-save/src/state/slots.rs",
    "crates/yu-sound/src/acm.rs",
    "crates/yu-sound/src/state.rs",
    "crates/yu-sound/src/state/loading.rs",
    "crates/yu-sound/src/stream/stream_group.rs",
    "crates/yu-translate/src/review/documents/audit/index_group.rs",
    "crates/yu-translate/src/review/documents/index.rs",
    "crates/yu-translate/src/review/git.rs",
    "crates/yu-translate/src/review/layout.rs",
    "crates/yu-translate/src/review/storage/store.rs",
    "crates/yu-translate/src/review/workflow/review/build.rs",
    "crates/yu-translate/src/review/workflow/review/commit.rs",
    "crates/yu-translate/src/review/workflow/review/preview.rs",
    "crates/yu-vfs/src/ypf.rs",
    "crates/yu-vfs/src/ypf/ypf_source.rs",
]

TEST_EXEMPT = [
    "crates/yu-host-switch/src/bin/perf.rs",
]


def rust_files(*parts):
    for path in sorted(ROOT.joinpath(*parts).rglob("*.rs")):
        yield path


TEST_LINE_EXEMPT = [
    "crates/yu-engine/tests/capture/main.rs",
    "crates/yu-engine/tests/capture/matrix.rs",
    "crates/yu-engine/tests/capture/matrix/blend.rs",
    "crates/yu-engine/tests/capture/matrix/campaign.rs",
    "crates/yu-engine/tests/capture/matrix/exhaustive.rs",
    "crates/yu-engine/tests/capture/matrix/merge.rs",
    "crates/yu-engine/tests/capture/matrix/vm_text.rs",
    "crates/yu-engine/tests/host_ui.rs",
    "crates/yu-engine/tests/project.rs",
    "crates/yu-format/tests/yssd.rs",
    "crates/yu-gfx/tests/state/alpha_zero_leaf_tests.rs",
    "crates/yu-gfx/tests/state/p3_static_dynamic_tests.rs",
    "crates/yu-gfx/tests/state/snapshot_index_tests.rs",
    "crates/yu-gfx/tests/surface/kernels.rs",
    "crates/yu-gfx/tests/surface/scale.rs",
    "crates/yu-host-switch/tests/normal_runtime_parity.rs",
    "crates/yu-host-switch/tests/resource_lifecycle.rs",
    "crates/yu-render/tests/core/text/tests.rs",
    "crates/yu-render/tests/core/texture/tests.rs",
    "crates/yu-render/tests/soft/imagefilters.rs",
    "crates/yu-render/tests/soft/imageop/blend_tests.rs",
    "crates/yu-render/tests/soft/imageop/tests.rs",
    "crates/yu-render/tests/soft/render.rs",
    "crates/yu-render/tests/wgpu/main.rs",
    "crates/yu-rt/tests/expr/tests.rs",
    "crates/yu-rt/tests/input.rs",
    "crates/yu-rt/tests/scriptpos.rs",
    "crates/yu-rt/tests/tables.rs",
    "crates/yu-rt/tests/task.rs",
    "crates/yu-rt/tests/text.rs",
    "crates/yu-rt/tests/value.rs",
    "crates/yu-rt/tests/vm/plan.rs",
    "crates/yu-rt/tests/vm/plan/aot.rs",
    "crates/yu-save/tests/state.rs",
    "crates/yu-translate/tests/review/main.rs",
    "crates/yu-translate/tests/tools.rs",
    "crates/yu-vfs/tests/ypf.rs",
]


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
        if "/src/" not in f"/{rel}/" or rel in TEST_EXEMPT or path.name == "test_evidence.rs":
            if path.name == "test_evidence.rs":
                out.append(rel)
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
