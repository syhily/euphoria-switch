# Rust Code Structure 2.0 Refactoring Reference

This document summarizes the complete results of the code structure refactoring and final review
governance carried out within `crates/` in the `euphoria-switch` workspace: the pre-refactoring
pathologies and baseline, principles for organizing modules and tests, how crate boundaries
converged, the Rust-native lint gates ultimately adopted, key techniques from the final-review
refactoring, a retrospective on typical defects hidden behind conditional compilation paths, and a
directly reusable verification matrix.

The document is organized by topic rather than as a chronological execution log. Specific rules,
paths, and commands refer to the final landed state.

---

## 1. Goals and non-negotiable principles

1. **Modules are necessary and self-contained**: crates and modules must correspond to clear,
   cohesive responsibilities, with boundaries of high cohesion and low coupling and a clear level of
   abstraction. Reject thin-shell crates, "platform/common junk drawers," and fragment files split
   "for the sake of splitting."
2. **Tests live separately (non-negotiable)**: all tests live in a dedicated `crates/<crate>/tests/`
   directory; `#[test]`, `#[cfg(test)]`, and `mod tests` never appear in `src/`. Test code must also
   pursue readability and independence.
3. **Strict behavioral equivalence**: this project is a Nintendo Switch port and reimplementation of a
   commercial engine (YU-RIS). Rendering values, random number consumption sequences, script branches,
   and instruction semantics must remain bit-level / step-level identical. No structural adjustment may
   come at the cost of changing original engine behavior.
4. **Leave rules to the compiler and type system**: rather than having external Python scripts enforce
   constraints by text line counts and directory names, prefer enforcing contracts at the AST and type
   level with the Rust compiler (`rustc` lints, visibility, `#![forbid(unsafe_code)]`) and Clippy, so
   that CI and local pre-commit block violations automatically.

---

## 2. Pre-refactoring pathologies and quantitative baseline

Measured against baseline commit `be4ff453` (which had already gone through several rounds of
mechanical splitting and contained multi-thousand-line giant files):

| Metric | Baseline `be4ff453` |
| --- | --- |
| Workspace crate count | 19 |
| Largest handwritten source file (excluding bindgen) | 1056 lines (`yu-render/src/wgpu/plan/pixels.rs`), plus several other large files of 776, 641, 638 lines, etc. |
| Largest test file | 912 lines (`yu-engine/tests/capture/matrix/model.rs`) |
| Test code files inside `src/` | 2 |
| `use super::*` / `use crate::*` wildcard imports | 638 occurrences |
| Cross-test-file `use ..._tests::...` imports | 65 `use` statements (32 test files, including mutual imports) |
| `too_many_arguments` exemption occurrences | 48 |
| Line-count exemptions | ~30 text-path exemptions |
| Directories and naming | `text_composer.rs` + `text_composer/` same-name shells, mixing `mod.rs` and `foo.rs`, 5-level single-chain directories (e.g. `text/apply/layer/gpu.rs`), full-sentence English test file names, mixed singular and plural (`action.rs`/`actions.rs`) |

The essence of the pathology was not "having many lines per file" itself, but **structural residue left
by mechanical splitting**:

- **Superficial splits**: cutting a large file apart by line ranges and continuing to share all parent
  imports and private types via `use super::*`. Physically separated, logically just as coupled.
- **Semantic fragmentation**: slicing a single `match` or `impl Type` by line count into dozens of
  60–100-line fragments; in one case even dropping the `if` guard of a `match` arm (see §7.1).
- **Zombie code**: newly split-out files whose parent `mod` declaration was forgotten. The compiler
  neither compiled them nor reported an error, leaving 5 orphan `.rs` files on disk as a long-term
  pollution source.
- **Web-like test dependencies**: test helpers kept in `*_tests.rs` files and imported by other test
  files, forming bidirectional dependencies.
- **Text metrics holding design hostage**: external scripts recognized only line counts and directory
  depth tables, forcing the code into empty forwarding shells and pure `mod` declaration files.

---

## 3. Tools and diagnostic methods

| Tool | Purpose and key points |
| --- | --- |
| `cargo check --workspace --all-targets --locked` | Checks all targets (including every integration test target) with 0 errors / 0 warnings. |
| `cargo fmt --all` / `--check` | Standardizes formatting per `rustfmt.toml` (`style_edition = "2024"`, `imports_granularity = "Item"`, `group_imports = "StdExternalCrate"`). |
| `cargo clippy` (host + feature matrix + AOT + Docker Switch) | The core lint gate (see §6). The final review made heavy use of `--message-format=json` to parse diagnostics and `cargo clippy --fix` to apply `MachineApplicable` suggestions. |
| `cargo metadata --format-version 1 --no-deps` | Uses the real Cargo dependency graph to verify each crate's normal / dev / target dependency directions, replacing a hand-maintained layer-table script. |
| `cargo test --workspace --tests --locked --no-fail-fast` | `--tests` skips doctests; `--no-fail-fast` runs all test targets without stopping early (including the ~3.5-minute, 10,000-seed rendering matrix stress test `stateful_sequences`). |
| Docker `euphoria-switch-devkit` | Mounts the repo at `/work`, sources `tools/build/env.sh`, and cross-compiles the Switch Horizon target with `-Zbuild-std=std,panic_abort -Zjson-target-spec`. The image does not ship the `clippy` component by default; run `rustup component add clippy --toolchain nightly-2026-11-25` at the start of the container command. |
| AOT-specific generation | `cargo run --locked -p yu-vm --bin yu-aot -- game target/yu-native.rs` generates `yu-native.rs` and an IR archive; only when `YU_AOT_RS` is set do the `build.rs` scripts of `yu-vm`/`yu-model` emit `cargo:rustc-cfg=yu_aot`. |
| Git worktree and historical comparison | `git worktree add /tmp/... <rev>` reproduces baseline behavior in isolation to distinguish "pre-existing issues" from "introduced by this refactor"; `git show <rev>:<file>` extracts original call arguments or `match` guards as ground truth for comparison. |
| Temporary Python helper scripts (never committed) | Used only for one-off inventories of orphan files in the module tree, `match` guard diff comparisons, and metric counts. Regex-based bulk function-signature rewrites repeatedly introduced misalignments, ultimately proving that **small, precise manual edits + immediate compiler verification** far outperform one-off regex batch jobs. |

---

## 4. Organization rules for modules, files, and tests (final conventions)

### 4.1 File and directory naming

- Uniformly adopt the modern Rust layout of `foo.rs` paired with a `foo/` subdirectory, without
  `mod.rs` (directories like `yu-devtools/tests/common/mod.rs` are kept only because they exploit
  Cargo's behavior of "not automatically treating non-`main.rs` child files as standalone test
  targets"). The leftover `shaders/mod.rs` was renamed to `wgpu/shaders.rs`.
- The parent module acts as the facade and type owner: core type definitions or `pub use` re-exports
  live in the parent module; sibling submodules interact through explicit types and functions marked
  `pub(super)` / `pub(crate)`.
- Eliminate pure-forwarding 3-line `mod xxx;` shells and deep single-chain paths: for example,
  `wgpu/plan/text/apply/layer/gpu.rs` was flattened into sibling files `text/layer.rs` and
  `text/layer_gpu.rs`.
- Name by domain semantics rather than listing file contents: avoid `misc.rs`, full-sentence English
  test names, coexisting singular/plural names, and prefixes that merely repeat the parent module.

### 4.2 Explicit imports and visibility

- `use super::*` and `use crate::*` in source code are at **0** (638 at baseline). Every file explicitly
  declares the symbols it uses, and `use` statements inside `#[cfg(target_os = "horizon")]`,
  `#[cfg(yu_aot)]`, or `#[cfg(feature = ...)]` branches likewise carry the matching `#[cfg]` so other
  configurations have no unused imports.
- Enforced by `unreachable_pub = "deny"` in the root `Cargo.toml`: public items used only within their
  crate must be narrowed to `pub(crate)`, `pub(super)`, or private. Test-only helpers marked `pub` live
  only in `tests/` targets or in `yu-test-support`.
- The few remaining `use module::*` imports are restricted to clearly idiomatic cases: enum variant
  matching (e.g. `use ExprOp::*`), multi-pattern matching on `Step::*`, bindgen `ffi::*`, and sets of
  domain types re-exported from a test crate root. Constraint wording in documentation must match this
  actual boundary and must not make absolute "zero globs across the entire repo" claims.

### 4.3 Three prohibitions for tests

1. **Do not enter `src/`**: the number of test files in `src/` is 0. Test directory layout is uniform:
   - `tests/<topic>/main.rs`: integration test crate root (declaring `mod xxx_tests;` and shared support
     modules), corresponding to test target name `<topic>`;
   - `tests/<topic>/<topic>_tests.rs`: files containing the concrete test cases;
   - `tests/<topic>/support.rs` or `fixtures.rs`: fixtures and constructors shared across files (no
     `_tests` suffix, and no `#[test]` of their own);
   - A small number of standalone tests go directly in `tests/<name>.rs`.
2. **Do not import other `*_tests` modules**: all helpers shared across test files (such as `state()`,
   `snapshot_image_op()`, `temp_root()`) and the stress-test statistics type `Stats` moved into support
   modules without a `_tests` name (such as `matrix/stats.rs` and `state/support.rs`), reducing mutual
   imports between `*_tests.rs` files to 0. Source code also never uses `use super::*` / `use crate::*`.
3. **Do not let a single test function bloat into a sequential script of steps**: overly long test
   generators are split into named subfunctions by semantic phase. Splitting must follow **lossless
   semantic splitting**:
   - `Model::execute` (912 lines): split by domain (atlas/cell, layer, group/screen, blend/transform,
     compose) into submodules under `matrix/model/`. The entry `execute` dispatches with `|` or-patterns
     (120 lines), and the `if` guard on `CellDraw` lost during mechanical splitting was restored.
   - `mix_source` (355 lines): split along contiguous statement ranges into `screen_text_mix`,
     `atlas_mix`, `alpha_cell_mix`, and `nested_mix`, with locals crossing segment boundaries passed
     explicitly, **strictly preserving statement order and `rng` consumption order**.
   - `step_event` (423-line `match`): split by disjoint sets of `match` arms into
     `step_event/{bitmap,scene,layer,transform}.rs`, returning `Option<VmEvent>` (`None` falls through
     to the next group), with common tail handling unified in one place.

### 4.4 Merge back by cohesion and undo over-fragmentation

Once hard line-count limits were removed, units that had been sliced apart purely to compress line
counts were merged back. The criterion is abstract responsibility, not hitting a line count:

- `wgpu/text_gpu.rs` absorbed `text_gpu/build.rs` and `text_gpu/encode.rs` (`TextGpuRenderer`
  construction and encoding belong together).
- `wgpu/render.rs` absorbed `render/frame.rs`; `wgpu/render/encode.rs` merged `encode_passes` + `pass` +
  `commands` + `encode_scale` and dropped the extra directory level, while removing the duplicate
  `resolve_view_in`.
- `vm/plan/compile/variable.rs` absorbed the three fragment files `declare`/`let_assign`/`varinfo`.
- `yu-format`'s `codec/{decode,encode}.rs` merged back into `codec.rs`; `yu-vm`'s
  `scriptpos/{decode,encode,reader}.rs` merged into a self-contained `scriptpos.rs`.
- Removed meaningless shell forwarders (such as the intermediate layer in `resize_1d` that merely
  called `store.resize_1d` once more and wrapped the result in `Ok(())`).
- Cleaned up all orphan `.rs` files not referenced by any parent module's `mod` declaration.

---

## 5. Crate boundary convergence (19 → 18)

We verified the real normal dependency graph with `cargo metadata` and confirmed that the final 18
crates are acyclic with clear directions. The 5 pure-logic core crates (`yu-vm`, `yu-model`, `yu-gfx`,
`yu-save`, `yu-engine`) keep `#![forbid(unsafe_code)]` unbroken.

Listed bottom-up by dependency layer (for architectural reading only; no script maintains a numeric
layer table anymore):

| Layer | Crates | Responsibility boundary |
| --- | --- | --- |
| Base primitives | `yu-diag`, `yu-test-support` | Diagnostic types `Diag`/`Boundary` and integer-precision JSON; cross-crate test evidence macros and decoding utilities (dev-dependency only) |
| Codecs and algorithms | `yu-format`, `yu-font`, `yu-shader` | Container/image/text formats and character encodings; font decoding; WGSL→GLSL and deko3d shader conversion (including offline CLI) |
| Domain model and IO | `yu-model`, `yu-vfs` | Script numeric/variable types and expressions; virtual file system, archives, and disk free-space FFI (`disk::free_bytes`) |
| System and hardware interfaces | `yu-horizon`, `yu-sound`, `yu-backend-deko3d` | Switch Horizon / libnx OS bindings (save mounting, RomFS, TLS/getrandom); audio decoding and mixing; deko3d HAL backend |
| Execution and graphics state | `yu-vm`, `yu-gfx` | Script VM, bytecode/plan/AOT execution; layer tree, blending, and image operation state machine |
| Persistence and rendering | `yu-save`, `yu-render` | Save serialization and read/write; dual backends of software rendering (`backend-soft`) and wgpu rendering (`backend-wgpu`) |
| Engine assembly | `yu-engine` | Game loop, scene scheduling, and assembly of script instructions with external host capabilities |
| Platform host and tooling | `yu-host`, `yu-translate`, `yu-devtools` | Window/SDL/input/cursor host entry points; translation rules and review tooling; performance stress-testing and asset inspection toolchains |

### 5.1 Removed / dismantled crates and rationale

- **Deleted the thin-shell crate `yu-aot`**: the original crate held only a 46-line `main.rs` and
  `hot.tsv`, while the core logic already lived in `yu-vm`. Moved into `yu-vm/src/bin/aot.rs` (binary
  name remains `yu-aot`), with `hot.tsv` moved to `yu-vm/src/bin/aot/hot.tsv`.
  - *Why not put it in `yu-devtools`*: `yu-devtools` unconditionally depends on desktop `wgpu` and
    `yu-host`, whereas AOT generation needs only `yu-vm`/`yu-vfs`/`yu-format`. Placing it in `yu-vm`
    gives the lightest compilation and highest cohesion, and the Switch build script
    (`tools/build/build.sh`, already changed to `cargo run -p yu-vm --bin yu-aot`) does not pull in
    desktop dependencies.
- **Dismantled the junk drawer `yu-platform` (937 lines)**: under the "platform" label it mixed four
  unrelated kinds of code, which were split into four real homes by actual ownership:
  - `horizon/` OS bindings → new crate **`yu-horizon`**: `libc` and `getrandom` (0.2 custom and 0.3)
    dependencies are declared only under `cfg(target_os = "horizon")`; on non-Horizon platforms it is a
    zero-dependency empty crate. Only `yu-save` and `yu-host` depend on it for the Horizon target.
  - `input.rs` (cursor shapes and mouse button mapping) → **`yu-host/src/input/pointer.rs`** (its only
    caller was `yu-host`; tests moved to `yu-host/tests/pointer_input.rs`).
  - `PlmMovieHost` (plmpeg video adapter) → **`yu-engine/src/movie/plm.rs`**, with the
    `southstar-codecs` dependency declared directly by `yu-engine` (Cargo dependency declarations now
    match real `use` statements).
  - `disk.rs` (`free_bytes`) → **`yu-vfs/src/disk.rs`**: both `yu-save` and `yu-engine` have
    `#![forbid(unsafe_code)]`, while querying disk space involves `statvfs` / Win32 FFI. Putting it in
    `yu-vfs` — which does not forbid unsafe and is already the filesystem abstraction — preserved the
    safety boundary of the upper crates and let `yu-engine` stop depending on an OS platform crate.

### 5.2 Why seemingly "small" crates were kept

- `yu-test-support`: shared as a dev-dependency by 17 crates. Cargo does not allow ordinary library
  crates to share `#[cfg(test)]` code across crates, so a dev-only support crate is the standard official
  pattern.
- `yu-shader`: depends on no `yu-*` crates, only `naga`, and is reused by both the deko3d HAL and the
  offline shader toolchain. Splitting it would sever shader consistency between tooling and runtime.
- `yu-diag` carries its own integer JSON: deliberately avoids depending on `yu-format` (`yu-format`
  depends on `yu-diag`, so a reverse reference would create a cycle; moreover `yu-format`'s JSON uses
  `f64`, which loses 64-bit integer precision). A self-contained 70-plus-line encoder is a reasonable
  trade-off.
- `yu-horizon`: holds only Horizon bindings that need process-level symbols at link time
  (`register_custom_getrandom!`, pthread/sysconf wrap), unlike the old `yu-platform` which also stuffed
  pure Rust logic inside. The `commit_save_device` stub, formerly exported even on non-Horizon, was
  deleted along with it; its caller `yu-save` only ever called it inside a Horizon cfg anyway.

---

## 6. Automated contracts: from Python text scripts to Rust-native lints

### 6.1 Why `check_rust_layout.py` and `check_crate_layers.py` were deleted

Both Python scripts and their corresponding pre-commit hooks were deleted in full (only
`gen-dependency-licenses.py`, which is unrelated to code structure, remains at the root of `tools/`).
Reasons:

1. **Text line counts create perverse incentives**: the 450/500-line limits and the `LINE_EXEMPT`
   whitelist directly gave birth to mechanical hard cuts, 3-line `mod` shells, and 5-level single-chain
   directories. Whether a module boundary is good depends on responsibility and dependencies, not line
   count.
2. **Regex parsing of module trees is unreliable**: the Python scripts parsed `mod` declarations with
   regexes. They both missed and mispredicted cases involving `#[path]`, macro-generated modules,
   `include!`, and complex `cfg` combinations (for example, `#[path]` and `include!` required
   special-case whitelist handling).
3. **The Rust toolchain natively understands ASTs and types**: the compiler itself precisely judges
   `unreachable_pub`, unused items, dead code, `unsafe` boundaries, argument counts, unreachable
   patterns, complex type signatures, and so on, and integrates seamlessly with live IDE hints,
   `rustfmt`, and pre-commit. Whether crate dependencies form cycles or point in sensible directions is
   guaranteed by Cargo itself and `cargo metadata`.

### 6.2 Workspace lint configuration (root `Cargo.toml`)

The `Cargo.toml` of all 18 crates uniformly contains `[lints]\nworkspace = true`:

```toml
[workspace.lints.rust]
unreachable_pub = "deny"
unsafe_op_in_unsafe_fn = "deny"
unexpected_cfgs = { level = "deny", check-cfg = ["cfg(yu_aot)", "cfg(webgl)"] }

[workspace.lints.clippy]
all = { level = "deny", priority = -1 }
# Intentional exemptions: bit-exact constants of the reimplemented engine and IEEE-754 boundary test vectors
approx_constant = "allow"
excessive_precision = "allow"
chunks_exact_to_as_chunks = "allow"
# Forbid leftover debug macros and placeholder panics
dbg_macro = "deny"
todo = "deny"
unimplemented = "deny"
# High-signal readability and correctness additions
manual_is_variant_and = "deny"
no_effect_underscore_binding = "deny"
checked_conversions = "deny"
unnecessary_semicolon = "deny"
```

Paired with `clippy.toml` at the repository root:

```toml
too-many-arguments-threshold = 12
```

Rule design notes:

- **`unreachable_pub`**: compiler-level encapsulation check that prevents internal types/functions from
  leaking `pub` and bloating the public API surface chaotically. During the final review, batches of
  `pub fn`/`pub struct` items used only within their crate were narrowed to `pub(crate)` or `pub(super)`.
- **`unsafe_op_in_unsafe_fn = "deny"` and crate-level `#![forbid(unsafe_code)]`**: double protection.
  Even when a function signature says `unsafe fn`, every dereference or FFI call inside its body must
  still be explicitly wrapped in an `unsafe {}` block; pure-logic crates ban unsafe altogether.
- **`unexpected_cfgs` + `check-cfg`**: restricts custom cfgs to the two known values `yu_aot` and
  `webgl`, turning a misspelled `#[cfg(...)]` name into an immediate error (such typos otherwise often
  silently switch off an entire block of code during normal builds).
- **`dbg_macro` / `todo` / `unimplemented`**: already at 0 in both source and tests; set to deny to stop
  future debug code or placeholder panics from entering the main branch (note: placeholder habits in
  day-to-day work must not use `todo!()`; implement the logic or return an explicit `Diag` error).
- **`checked_conversions`**: requires narrowing integer conversions to explicitly use
  `try_into()`/`try_from()` or deliberate `as` semantic review; caught a batch of parameter truncation
  hazards.
- **The 3 intentionally exempted rules**:
  - `approx_constant` / `excessive_precision`: the rendering and math modules contain many float
    constants replicated bit-for-bit from the original engine (such as specific-precision `3.14159...`
    approximations and IEEE-754 boundary test vectors). Changing them to `std::f64::consts::PI` per
    Clippy's suggestion would change bit-level results and break differential tests against the original
    engine.
  - `chunks_exact_to_as_chunks`: `chunks_exact` is clear and idiomatic for slice iteration; forcing
    `as_chunks` (which involves `unsafe` or specific type constraints) brings no benefit.
- **`unwrap` / `expect` allowed in test code**: tests should panic immediately on failure with a line
  number; forcing verbose `match` blocks only reduces test readability.

### 6.3 Toolchain integration and pre-commit

- `rust-toolchain.toml`: `components = ["rust-src", "clippy"]`. Whenever `cargo` runs in any fresh
  environment, rustup automatically installs `clippy` and the source component, so hooks never fail with
  "clippy not found" on a different machine.
- `.pre-commit-config.yaml` hooks (no Python structure scripts):
  1. `translation-contracts`: translation rule contract self-check (triggered only when matching
     `docs/translate/contracts/*.md`);
  2. `markdownlint`: `markdownlint-cli2` formatting check (configured by `.markdownlint-cli2.jsonc`,
     applies to all Markdown files);
  3. `rustfmt`: `cargo fmt --all --check`;
  4. `clippy`: `cargo clippy --workspace --all-targets --locked --quiet -- -D warnings`, with
     `pass_filenames: false` and a trigger regex covering `\.rs$`, `^Cargo\.toml$`, `^clippy\.toml$`, and
     `^rust-toolchain\.toml$`.
- **Pre-commit usage note**: if local code modifications in the same repo are **unstaged**, pre-commit
  temporarily stashes them and runs hooks on a snapshot containing only staged content. Therefore, if
  you just ran `cargo fmt` and it modified files, you must `git add` the formatted results into the
  staging area before committing. Otherwise the staged snapshot still has the old formatting and the
  `rustfmt` hook reports "files were modified."

### 6.4 The few `#[allow]`s actively kept today

Across the whole repo, only a handful of handwritten `#[allow]`s remain (excluding the auto-generated
bindgen `ffi.rs`), each with a clear reason:

- Two `#[allow(clippy::vec_box)]` in `exec_state.rs`: `GosubFrame` is about 700B (containing a large
  parameter slot array). Using `Vec<Box<GosubFrame>>` together with a `free_frames` idle-frame object
  pool makes push/pop on the call stack move only pointers and reuse heap allocations, avoiding repeated
  memcpy of large structs.
- One `#[allow(clippy::unused_self)]` in `yu-gfx` `blend/mode.rs`: keeps its signature consistent with
  the other blend mode methods.
- One `#[allow(unused_assignments)]` in a `yu-engine` script export and one
  `#[allow(unreachable_patterns)]` in `yu-vm` wire code: specific protocol branches keep structural
  symmetry.
- `#[allow(unused_variables)]` inside the AOT code generator's string templates: generated native block
  function signatures uniformly carry `vm`/`st`/`entry_pc`, and some block bodies do not use every
  parameter, so this avoids unused warnings in generated code.
- One `#[allow(dead_code)]` on `yu-render` `FramePlan::transition_buffers`: the field exists to hold
  uniform `wgpu::Buffer`s alive for the frame's lifetime (Buffer handle lifetime semantics) and is never
  read directly.

---

## 7. Key structural problems and refactoring patterns from the final review

### 7.1 Taming parameter explosion: from exemption-driven to parameter objects (`too_many_arguments` exemptions down to zero)

The original code had many functions with 13–36 parameters (such as in the render plan layer), and many
call sites passed long runs of positional arguments like `ctx, frame, layers, textures, gpu...` a dozen
at a time, making argument order mistakes easy. Although the baseline had 48 `too_many_arguments`
exemption occurrences in text, after several intermediate rounds the exemption attributes had climbed to
**57** before this final review began; removing the exemptions alone and setting the threshold to **12**
exposed 16 over-parameterized functions (13–36 parameters each).

Remediation approach: **shared context structs by responsibility + pass by value or mutable reference +
destructure into the original variable names on the first line**, leaving function body logic unchanged:

- **Source resolution context `SourceContext<'a>`** (`wgpu/plan/image/resolve.rs`): aggregates the 9
  pieces of shared state that nearly every plan function had to pass along — `ctx`, `frame`, `layers`,
  `textures`, `gpu`, `targets`, `surfaces`, `contents`, and `bases`. Parameter lists of `resolve_source`
  and `resolve_target_base` became `(env: &mut SourceContext<'_>, ...business_params)`.
- **Pixel operation environment `PixelOpEnv<'a, 'w>`** (`wgpu/plan/pixel_op.rs`): `transition`,
  `composite`, `rect_paint`, `filters`, and `apply_image_pixels` each used to repeat 14–18 identical
  graphics state references; they uniformly became `(env: &mut PixelOpEnv<'_, '_>, ...business_params)`.
- **By-value Input structs destructured on the first line** (suited to functions called once or from
  clear call sites):
  - `PlanInput` (`build.rs::plan`, formerly 17 params), `PassOpsInput` (shared by `offscreen_ops` and
    `screen_ops`, formerly 16 each), `TexturePassEnv` (`texture_ops`, formerly 36 params),
    `ImageApplyInput` (`pixels::apply_image`, formerly 22 params), `CopyInput` (`copy::apply_copy`,
    formerly 21 params; `screen_snapshot_content` also reuses it directly instead of building its own
    shell), `CopyPassInput`, `TextPassInput` (`apply_text`, formerly 16 params), `TextSourceInput`
    (`source_with_texts`, formerly 17 params).
  - Refactoring `TexturePassEnv` also revealed that `plan_texture_pass_ops` originally took 8 separate
    container references just to hand-assemble a temporary `SurfaceWrites` struct on every loop
    iteration. Once `build.rs` was changed to construct `SurfaceWrites` once and pass it in as
    `writes: &mut SurfaceWrites`, parameter count dropped and repeated assembly inside the loop was
    eliminated.
- **Non-context parameter objects**: the 28-parameter `record_cgact_image_log` of `cgact_image` split
  into `op: &ImageOp` + `ImageOpLogMeta`; `cgact_image` itself changed to `ImageOpInput<'a>`;
  `Composite::push` → `CompositeLayerInput`; `kernels::blend` → `BlendParams`; audio `mix_layer` →
  `MixLayerInput`; `math3d_project` → `Math3dProjection`; `compute_varinfo_query` now takes
  `VarInfoQueryContext`; translation `populate_review_metadata` → `ReviewMetadataInput`.

Final result: `too_many_arguments` occurrences across the whole repo are **0** (with the default
threshold of 7 deliberately raised to 12, there are still 0 exemptions and 0 over-parameterized
functions). Parameter object fields are destructured on the first line in their original positions and
the function interior keeps all original local variable names, guaranteeing zero behavioral drift.

> **Lesson (practical advice for future implementers)**: this round once tried using a custom Python regex
> script to batch-rewrite dozens of function signatures and call sites in one pass. Because it failed to
> handle `&mut self`, commas inside generic `BTreeMap<K, V>`, and parameter order differences between
> `resolve_target_base` and `resolve_source` correctly, it repeatedly produced compile errors and cost
> extra rework rounds instead. The right approach is:
>
> 1. Use `Edit` to precisely modify 2–5 function definitions at a time, adding first-line destructuring;
> 2. At temporary struct literals, write `&mut *var` for `&mut T` locals and `&*var` for `&T` (explicit
>    reborrow), so continuing to use the original variable names later in the function body does not
>    trigger borrow-after-move;
> 3. Immediately run `cargo clippy -p <crate> --features <feat> --all-targets -- -D warnings` and fix
>    issues following the compiler's exact diagnostics before moving to the next batch;
> 4. For mechanical cleanup like `unused_imports` / `explicit_auto_deref` / `needless_borrow`, run the
>    official `cargo clippy --fix --allow-dirty -p <crate> --all-targets -- <flags>` directly. It applies
>    only `MachineApplicable` suggestions and handles multiple spans atomically, which is far more
>    reliable than hand-written JSON span replacement (doing it by hand easily goes wrong by missing
>    non-primary spans or mixing in `MaybeIncorrect` suggestions).

### 7.2 Ownership and smart pointer alignment

- **`Arc` → `Rc`**: `yu-gfx`'s layer state `Layer` (which already had an `Rc<str>` field `extra` and was
  therefore not `Send`) and the `ScreenSnapshot` family originally used `Arc` just to "look
  concurrency-safe", which both triggered `clippy::arc_with_non_send_sync` and paid unnecessary atomic
  reference counting overhead. All were changed to `Rc`, and `yu-gfx/tests/` plus relevant callers were
  updated in sync to match the single-threaded graphics state model.
- **Slimming down the fat enum in audio decoders (`yu-sound/src/stream.rs`)**: the `Ogg` / `Opus`
  variants of enum `Kind` carried inline reader and decoder structs, making the whole enum roughly 10KB
  in size and expensive to move. After boxing `reader` and `decoder` (`Box`), `seek.rs` uses
  `**reader = fresh` to overwrite the heap contents in place and reuse the Box allocation (satisfying
  `clippy::replace_box`), eliminating giant enum copies.
- **Cleaning up no-effect orphan statements and dead branches**:
  - Deleted leftover orphan statements that change no state, such as `layer.mask.is_some();`, `();`, and
    `surfaces.stats_mut().surface_passes += 0;` (semantic residue that `no_effect`-class lints cannot
    catch).
  - Merged an `if_same_then_else` in `safe_name` whose two branches returned the same value.
  - Eliminated stray attributes (dangling `#[allow]`s left over when a function/impl was deleted,
    landing on the next innocent function) and useless `#[allow(unused_imports)]` leftovers
    (`yu-render/src/soft.rs` once had 12 of them).
  - Deleted dead function `coerce_param` (`yu-vm`) and dead method `param_names` hidden under
    `#[allow(dead_code)]`.
  - Deleted the never-constructed dead variant `DrawKind::TransitionPsd` in `yu-render` and its 3 match
    arms in `render/encode.rs` (the `psd_pipeline` resource and warmup build are still used by the
    pipeline module itself and were kept).
  - Changed `compact_if_needed` to return `()` and simplified callers; collapsed multiple complex
    signatures into `type` aliases (such as `PathSnapshots` / `FileSnapshots`).
- **Compiler-driven crumb cleanup in `yu-gfx` / render plan**: 500+ clippy items — let-chain collapsing
  (native to edition 2024), redundant `.clone()` / redundant borrows, duplicate `must_use`,
  `redundant_closure`, `type_complexity`, etc. — were all driven to zero under `-D warnings` with no
  global exemptions left behind.

---

## 8. Retrospective on hidden conditional compilation and tooling traps (must-read for high-risk areas)

This is the costliest and most instructive lesson from this refactoring: **passing the default
`cargo test --workspace` absolutely does not mean every code path is intact.**

### 8.1 Cargo feature unification masks single-crate path errors, and `cfg(test)` does not apply to integration tests

- `yu-render`'s `default` features are empty. Core text layout types are defined in `crate::core::text`,
  while `src/soft/text.rs` is only a compatibility shell doing `pub use crate::core::text::*`. Early
  mechanical replacement of `use super::*` changed references inside `core/text/` submodules to
  `use crate::soft::...`; later, `wgpu/plan/pixels.rs` also ended up with
  `use crate::soft::TextComposer;`.
- When compiling with `--workspace`, other members (`yu-host` / `yu-engine`) enable the `backend-soft`
  feature, and Cargo's **feature unification** "turns `soft` on for it," completely masking the defect.
  Running `cargo clippy -p yu-render --no-default-features` alone, or enabling only `backend-wgpu`,
  immediately produces dozens of `unresolved import crate::soft` errors and cascading type errors.
- **Fix and iron rules**:
  1. Symbols shared across core/wgpu must always reference their real definition in `crate::core::...`
     (this pass already changed `pixels.rs` back to `use crate::core::TextComposer`).
  2. Verifying crate independence requires running
     `cargo clippy -p yu-render --all-targets --no-default-features --features "<feat>" -- -D warnings`
     per group (all four groups `""`, `backend-soft`, `backend-wgpu`, and `backend-soft,backend-wgpu` must
     be run).
  3. The `test` in `#[cfg(any(feature = "...", test))]` is true only for `src/` unit tests; when `tests/`
     integration tests compile the library crate, `cfg(test)` is always false. Methods called by
     integration tests must never use `test` as a cfg condition.

### 8.2 Horizon (`cfg(target_os = "horizon")`) branches can only be covered by cross-compilation

Host macOS never compiles `#[cfg(target_os = "horizon")]`. Once when `migrate_legacy_saves` was moved
from `lib.rs` to `run.rs`, the imports of `SystemSave` and `SWITCH_SAVE_ROOT` were left at the top level
of `lib.rs`. Everything was fine on macOS, and only the Docker Switch cross-compile reported unresolved
imports. In this final review, Docker Switch `cargo clippy` covered the entire workspace (including
Horizon target dependency branches outside `--all-targets`) plus the on-device `--no-default-features` +
AOT binary command, both passing with 0 warnings.

### 8.3 `include!` scope and attribute misplacement under AOT (`cfg(yu_aot)`)

The `build.rs` scripts of `yu-vm`/`yu-model` emit `cargo:rustc-cfg=yu_aot` only when they detect the
environment variable `YU_AOT_RS`. Enabling AOT once unleashed 5,017 compile errors at once (4,912 of
them pointing into the generated `target/yu-native.rs`):

- **Root cause**: `vm/plan/aot.rs` expands generated code via `include!(env!("YU_AOT_PATH"))`. A file
  pulled in by `include!` **inherits the lexical scope of the module at the call site**, and the
  generated file itself has no `use` header; it directly references identifiers like `RUNTIME`,
  `Runtime`, `HandlerKind`, `ExprRef`, and `int_binary`. After `use super::*` was mechanically deleted
  from `aot.rs` without adding explicit imports, none of the symbols in the generated code could be
  resolved.
- **Stacked attributes on test files**: the 5 lines of `#[cfg(yu_aot)] use ...` at the top of
  `tests/vm/main.rs` were mechanically stripped into 5 bare `#[cfg(yu_aot)]` attributes stacked on top of
  the immediately following `fn scalar` function (6 consecutive duplicate `cfg` attributes). As a
  result, `scalar` either failed to compile because its imports were gone, or got cut out by `cfg`
  entirely so its callers could not find it.
- **Dead branches in the AOT generator**: the AOT code generators `emit.rs` / `fragmented.rs` emitted
  `if r{val}!=0 {here+1}else{...}` unconditionally for `Sink::Else(next)` and then chained a dead
  `else if 0!=0` branch, triggering `clippy::eq_op`. Comparing against the runtime `branch` semantics
  `st.pc = if cond != 0 { pc + 1 } else if alt != 0 { alt } else { end }`, we fixed the generation
  template: when `next == 0` it emits only `st.pc=if r{val}!=0 {here+1}else{end};`, otherwise
  `st.pc=if r{val}!=0 {here+1}else{next};`. Output size is unchanged (1174 native blocks, IR
  11,085,352 bytes), and all AOT tests verified semantic equivalence.
- `compile_script` in `script/lower.rs` previously mixed `#[cfg(yu_aot)]` with an unconditional
  expression, causing a warning about unwrapping the literal `None`. It was changed to two mutually
  exclusive `#[cfg(yu_aot)]` / `#[cfg(not(yu_aot))]` direct binding statements — clean and free of dead
  branches.

### 8.4 `cargo fix` can silently turn unimported constant patterns into binding variables (extremely dangerous)

Running `cargo fix` while `match` arms reference unimported enum variants `H` / `V` / `Invert` and the
code does not yet compile lets the compiler's `unused_variables` autofix treat unresolved pattern
identifiers as "unused function parameters / variable bindings" and suggest renaming them to `_H` /
`_V` / `_Invert`. Once applied, the original constant patterns in `match` become catch-all variable
bindings — **no error is reported, but the logic changes completely**.

Iron rules:

1. Never run `cargo fix` or `clippy --fix` while `cargo check` / `cargo clippy` still reports errors.
2. After changing special cfgs like AOT, additionally `grep` for any newly introduced suspicious pattern
   bindings shaped like `_[A-Z][A-Za-z]*`.
3. Baseline comparison: use `git show HEAD:<file>` to extract every `if <cond> =>` `match` guard from the
   original file and compare normalized counts. This exact trick caught the real culprit behind pixel
   differences — `CellDraw` losing its `if self.alpha[src] < 256 || self.alpha[dst] < 256` guard — which
   the compiler flagged only as an `unreachable pattern` on a later arm, easy to overlook.

### 8.5 Orphan modules are invisible to the compiler

The Rust compiler compiles only files reachable via `mod` declarations starting from a crate root
(`lib.rs` / `main.rs` / `src/bin/*.rs` / `tests/*.rs` / `tests/*/main.rs`). A `.rs` file sitting on disk
without a `mod` declaration triggers no compiler warning at all. After splitting modules, run a module
declaration reachability traversal from each crate root (taking care to handle `#[cfg]`-specific files
via whitelist verification, rather than blindly deleting files with regexes).

---

## 9. Final verification matrix and quantitative results

### 9.1 Verification commands actually run and passed (code state at commit `c48d70c0`)

Every command below was genuinely executed and passed on the final code (0 failures, 0 warnings):

```bash
# 1. Format check
cargo fmt --all --check

# 2. Full-workspace Clippy gate (all test targets included, using workspace.lints from root Cargo.toml)
cargo clippy --workspace --all-targets --locked -- -D warnings

# 3. Standalone checks of all four yu-render feature combinations (avoids Cargo feature unification masking)
cargo clippy -p yu-render --all-targets --locked --no-default-features -- -D warnings
cargo clippy -p yu-render --all-targets --locked --no-default-features --features backend-soft -- -D warnings
cargo clippy -p yu-render --all-targets --locked --no-default-features --features backend-wgpu -- -D warnings
cargo clippy -p yu-render --all-targets --locked --no-default-features --features backend-soft,backend-wgpu -- -D warnings

# 4. AOT generation plus Clippy and tests with cfg(yu_aot) enabled
cargo run --locked -p yu-vm --bin yu-aot -- game target/yu-native.rs
YU_AOT_RS="$PWD/target/yu-native.rs" cargo clippy -p yu-vm -p yu-model -p yu-engine --all-targets --locked -- -D warnings
YU_AOT_RS="$PWD/target/yu-native.rs" cargo test --locked -p yu-vm --tests

# 5. Full-workspace tests (including the 10,000-seed stateful_sequences stress test)
cargo test --workspace --tests --locked --no-fail-fast

# 6. Switch (Horizon) cross Clippy (inside Docker euphoria-switch-devkit container; install clippy component first)
docker run --rm -v "$PWD":/work -w /work euphoria-switch-devkit:latest bash -c '
  set -e
  rustup component add clippy --toolchain nightly-2026-11-25
  export ROOT=/work
  . tools/build/env.sh
  cargo clippy --locked --workspace --target "$TARGET_SPEC" $BUILD_STD -- -D warnings
  YU_AOT_RS=/work/target/yu-native.rs cargo clippy --locked -p yu-host --bin euphoria-switch --no-default-features $BUILD_STD -- -D warnings
'
```

Summary of measured results:

- Default workspace clippy (`--all-targets -D warnings`): **passed with 0 warnings** (also verified
  passing via the pre-commit `clippy` hook).
- `yu-render` 4 standalone feature clippy runs: **4/4 all passed**.
- AOT clippy (`yu-vm`, `yu-model`, `yu-engine`): **passed with 0 warnings**.
- AOT tests (`YU_AOT_RS=... cargo test -p yu-vm --tests`): **14 test targets, 168 test cases, all passed,
  0 failures**.
- Full-workspace tests: **all 142 test targets `ok`, 1,172 test cases passed, 0 failures (59 GPU-related
  cases ignored as expected), exit code = 0**.
- Docker Switch cross clippy (full workspace and on-device `--no-default-features` + AOT groups): **2/2
  passed, 0 warnings**.

### 9.2 Before-and-after metrics

| Metric | Baseline `be4ff453` | After final review (`c48d70c0`) |
| --- | --- | --- |
| Workspace crate count | 19 (thin-shell `yu-aot`, junk-drawer `yu-platform`) | **18** (pure OS-binding `yu-horizon` in its proper place) |
| Largest handwritten source file (excluding bindgen `ffi.rs` at 3590 lines) | 1056 lines (plus 10 files over 500 lines: 776 / 641 / 638 lines, etc.) | **719 lines** (`command/encoder.rs`, a single complete impl block of the external `CommandEncoder` trait; next is `yu-model` static ABI table `decls.rs` at 528 lines) |
| Largest test file line count | 912 lines (several at 360–495 lines) | **300 lines** |
| Test code files in `src/` | 2 | **0** |
| `use super::*` / `use crate::*` in source | 638 | **0** |
| Mutual `use` across `*_tests.rs` | 65 (32 files, including mutual references) | **0** |
| Orphan `.rs` module files | 5 left over from splitting | **0** (no text-script gate; cleaned via module review) |
| Line-count exemptions / hard line limits | ~30 exemptions + 300/450/500 text limits | **0 exemptions, no line-limit scripts** |
| `too_many_arguments` exemptions | 48 text occurrences at baseline, 57 `#[allow]`s by final review | **0 `#[allow]`, 0 over-parameterized functions under threshold 12** |
| Regression prevention gates | Python text line-count/layer-table scripts + a few hooks | **Rust/Clippy workspace lints (inherited by all 18 crates) + pre-commit `cargo clippy -D warnings`** |

### 9.3 Leftovers separated from this code change, to be handled in a dedicated docs pass

Under the boundary agreement that "`docs/` is adjusted separately and never mixed into code commits,"
this code commit did not touch any other `docs/` files. The following stale references need to be synced
during a later documentation pass:

- `docs/DEVELOPMENT.md`: still says to run `python3 tools/check_rust_layout.py` and
  `python3 tools/check_crate_layers.py`, and references `-p yu-aot`, `yu-platform`, and the old 9-layer
  table.
- `docs/BUILD.md`: the AOT section still mentions `crates/yu-aot/src/hot.tsv`; the current path is
  `crates/yu-vm/src/bin/aot/hot.tsv` (the binary invocation name `yu-aot` is unchanged).
- `docs/NO-STD-ASSESSMENT.md`: still references `crates/yu-platform/src/horizon.rs` in multiple places;
  these should now point to `crates/yu-horizon/src/`.
- The `cargo run --locked -p yu-aot` command in `docs/RENDER-2.0.md` fails with package-not-found after
  the package merge and should become `cargo run --locked -p yu-vm --bin yu-aot`.

---

## 10. Core lessons distilled

1. **Split by responsibility and dependency direction, never by line count**. Files cut apart with
   `use super::*` are superficial splits; explicit imports, clean `pub(crate)`/`pub(super)` interfaces,
   and the `unreachable_pub` compiler gate are real decoupling.
2. **Design context parameter objects as cohesive groups, not isolated shells per function**. Find the
   8–12 state references that repeatedly travel together and extract a domain-named context
   (`SourceContext`, `PixelOpEnv`); reuse existing aggregate structs (`SurfaceWrites`). First-line
   destructuring of parameter structs is the safe pattern that keeps function bodies unchanged.
3. **Unconditionally satisfy the configuration matrix**. Feature unification, `cfg(test)` scope,
   `target_os = "horizon"`, and `include!` lexical scope under `cfg(yu_aot)` — missing any one of them
   turns "all tests green" into an illusion. Treat the four-group feature clippy, AOT clippy/test, and
   Docker Switch clippy as standard procedure after changing cross-module boundaries in `crates/`.
4. **Prefer going slower over dangerous automation**. Never run `cargo fix` while compilation fails;
   never rely on an unvalidated, large-scale regex replacement script for bulk structural refactoring.
   Making small incremental changes and getting immediate feedback from the compiler and tests beats
   chasing down 50 misplaced braces afterwards.
5. **A crate exists for exactly one reason: a single, self-consistent domain responsibility**. Put
   thin-shell CLIs in `src/bin/` of their owning core library; consolidate pure OS FFI into a single
   target-specific crate so upper-level business crates keep `#![forbid(unsafe_code)]`; put cross-crate
   test utilities in a dev-only support crate or in non-`_tests` support modules under `tests/`.
