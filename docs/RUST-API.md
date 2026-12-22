# Rust public API contracts

This document is the single home for public API contracts of the workspace crates. Source files do not
carry `///` or `//!` doc comments; all commentary rules in `AGENTS.md` ("No comments") apply uniformly to
Rust, JavaScript, Python, and shell code. Update this file whenever a documented signature, error type,
precondition, or behavior contract changes.

## Error model

- Domain and format failures are reported as `yu_diag::Diag` (`Result<T, Diag>`). `Diag` implements
  `Display` and `std::error::Error`, carries a registered error code from the owning crate's `code`
  module (`code::ALL_CODES`, `code::is_registered`), a `Boundary` (`Data`, `Format`, `Table`, `Script`,
  `Domain`, `Platform`), a `Severity`, and structured location/cause information.
- `Diag` values passed across crate boundaries must use codes registered in that domain's `code` module
  so diagnostic consumers can classify them without parsing the human-readable `detail` string.
- Typed error enums or structs implement `Display` and `std::error::Error`; wrapper errors that wrap a
  `Diag` or another error implement `source()` to expose the underlying error:
  - `yu_diag::Diag` (`impl std::error::Error for Diag`, message via `Display`).
  - `yu_format::json::JsonError` (`message: String`; `Display` writes `message`, which retains the
    `json: ...` prefix). `json::parse` returns `Result<Value, JsonError>`.
  - `yu_engine::Failure` (`exit: i32`, `message: String`, `diag: Option<Box<Diag>>`; `source()` returns
    the boxed `Diag` when present). `CliResult<T> = Result<T, Failure>`.
  - `yu_vm::vm::VmError` (`Fatal(Diag)` / `Diag(Diag)` variants; `source()` returns the inner `Diag`).
  - `yu_vm::dialog::DialogError` and `yu_format` `script::literal::RewriteError` /
    `script::scenario::RewriteError` implement `Display` and `std::error::Error`.
- `anyhow::Result` is restricted to CLI/devtool binaries and `yu-translate` offline tooling. Library
  crates in `yu-vfs`, `yu-format`, `yu-model`, `yu-render`, `yu-gfx`, `yu-vm`, `yu-save`, `yu-sound`,
  and `yu-engine` do not return bare `String` from data, container, codec, or configuration-format
  parsers. Startup CLI option validators (`parse(&str)`) may return `Result<_, String>` because their
  text is printed verbatim to the launching user.

## Unwrap and panic policy

- `clippy::unwrap_used = "deny"` is set in `[workspace.lints.clippy]` for every Cargo workspace (root
  workspace plus `macos/`, `windows/`, and `switch/`).
- Production library code under `src/` does not call `.unwrap()`. When a value is guaranteed by a
  surrounding condition or invariant that cannot be expressed in types, use `.expect("specific
  invariant")` or `.unwrap_or(...)` with an explicit fallback, or restructure with `let ... else` /
  `if let ... && let Some(...) = ...` chains:
  - Static `Regex::new(...)` patterns use `.expect("static regex pattern is valid")`.
  - Integer slices with fixed length already bounded by an enclosing length check use fixed-size byte
    arrays (`[b[0], b[1], b[2], b[3]]`) or `copy_from_slice` rather than `try_into().unwrap()`.
  - `match` arms that already bind the matched value (`Some(cmd @ ("COPY" | ...))`) bind the value in
    the pattern instead of calling `selected.unwrap()`.
- `.expect(...)` is only used for provable invariants, never to handle untrusted input, I/O, or file
  decoding that can fail on malformed data.
- The following contexts explicitly allow `.unwrap()` via `#[allow(clippy::unwrap_used)]` because
  failure there is a test assertion or build/CLI abort: integration test crate roots (`tests/<name>.rs`
  and `tests/<name>/main.rs`, which apply to their child modules), `#[cfg(test)]` modules in `src/`,
  `src/bin/` entry points, `build.rs` scripts, and `yu-test-support`.

## Core crate contracts

### `yu-diag`

- `Diag::new` / `Diag::fatal` / `Diag::recoverable` / `Diag::unimplemented` construct a `Diag` with the
  given code, `Severity`, and `Boundary`. `Diag` is cheaply cloneable (heap-allocated `DiagFields` via
  `Box`, `Clone` deep-clones). `with_detail`, `at_data`, `at_script`, and `with_cause` builder methods
  return a modified `Diag` by value. `Display` is human-readable and never panics.

### `yu-vfs`

- `LookupKey::new(raw: &[u8], codec: Codec) -> Result<LookupKey, Diag>`: validates and normalizes a
  path into canonical backslash-separated components without `.` or `..`. Returns `Err(Diag)` with
  `code::vfs::PATH` on invalid bytes or illegal path segments. `LookupKey::root()` is the root key
  (`is_root() == true`); `parent()` returns `None` for the root key.
- `DataSource` (`Send + Sync`) trait methods (`open`, `open_prefix`, `open_range`, `exists`, `list`,
  `file_len`) are infallible-panic-free on missing paths: missing entries return `Err(Diag)` with
  `code::vfs::MISSING` from `open`/`list` and `false` from `exists`. `open_prefix` and `open_range`
  clamp offsets/lengths past EOF to the available bytes instead of failing or panicking.
- `YpfSource` (YPF container mount): malformed headers, unsupported versions/dialects, bad entry
  compression codes, checksum/hash mismatches (per `ChecksumPolicy`), and truncated payloads return
  `Err(Diag)` with `vfs.ypf.*` codes and never panic on untrusted bytes.

### `yu-format`

- `Codec` (`Cp932`, `Gbk`, `Big5`, `Cp949`, `Cp1252`, `Utf8`): `Codec::from_name` returns `Err(Diag)`
  (`code::CODEC_NAME`) on unknown names. `decode` and `encode` are strict: invalid byte sequences,
  unmapped characters, or unsupported conversion return `Err(Diag)` (`code::CODEC_INVALID`) with the
  input offset. `decode_lossy` and `encode_lossy` never fail and substitute replacement characters.
  Neither `decode` nor `encode` panics on arbitrary byte slices or strings.
- `json::parse(text: &str) -> Result<Value, JsonError>`: parses a complete JSON document. Rejects
  trailing non-whitespace bytes, unterminated strings/escapes, malformed `\u` escapes, control bytes
  inside strings, and malformed numbers. Never panics on arbitrary input. Lone UTF-16 surrogates in
  `\u` escapes are replaced with `U+FFFD` per lossy UTF-8 semantics.
- `text::CharMap::from_pairs(source, target) -> Result<CharMap, Diag>`: returns `Err(Diag)` with
  `code::LIMIT` if the character counts of `source` and `target` differ. Never panics on Unicode input.

### `yu-engine`

- `Engine::new(project, options)` and `Engine::restart()`: initialization or project loading errors
  return `CliResult` (`Failure`). `restart` tears down the current VM and recreates engine state while
  preserving project and engine options. `tick()` advances the VM and returns `CliResult<RenderedFrame>`;
  script fatal errors and I/O failures return `Err(Failure)` rather than panicking.
- `Engine` text and render state getters that borrow active VM or graphics state return `Option` and
  are `None` before boot or after shutdown.

## API contract checklist when editing code

- Changing a return type, error variant, `Diag` code, or panic/fallback behavior requires updating the
  matching section of this file in the same change.
- Do not reintroduce `///` or `//!` comments to document contracts; put contracts in this document and
  encode invariants in types, `Result` types, and tests. Never widen a private item to `pub` solely to
  test it; write a `#[cfg(test)] mod` unit test with `use super::name;` or extend an integration test
  against the public API.
- Do not add `.unwrap()` to production `src/` code; if a case genuinely cannot return `Result`, use
  `.expect("specific invariant")` and ensure tests cover the reachable failure paths.
