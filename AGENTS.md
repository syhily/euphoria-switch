# No comments

No comments that describe our own code. Code we own should explain itself
through names, types, and structure. Keep a comment only when it documents
something outside our control that a reader could not learn from our code.

## Keep

A comment stays only if it is about an external system and is still accurate:

- Browser behavior: Chrome/Safari/Firefox quirks, WebCodecs, Canvas, CSS,
  layout, event ordering, autoplay policy, linked bug trackers.
- Media and tooling: FFmpeg, codecs, containers, Mediabunny, Chromium flags,
  Lambda/Cloud Run limits, Node.js, Bun, TypeScript compiler, bundler behavior.
- Third-party libraries and APIs: why we call them in an unusual way, links to
  upstream issues.
- OS, hardware, and spec constraints: file system, GPU, Linux/macOS/Windows
  differences, RFCs, W3C specs.

Also keep:

- Machine-read directives: `eslint-disable*`, `@ts-expect-error`,
  `@ts-ignore`, `/// <reference>`, `'use client'`, `istanbul ignore`,
  `prettier-ignore`, `biome-ignore`, `@vitest-environment`, shebangs, license
  headers. Still check that each suppression is needed; remove dead ones.
- JSDoc on public exported APIs (it surfaces in editor tooltips).
- `@deprecated` tags (see the `deprecate-api` skill).
- Comments in docs, MDX, and code snippets that are shown to users.

## Delete

- Narration of what the next lines do (`// Get the frame`, `// Loop over tracks`).
- Restating names, types, or parameters.
- Explanations of our own architecture, data flow, or design choices.
- Defenses of workarounds for our own bugs. Fix the root cause in scope or
  leave the code uncommented.
- `IMPORTANT`, `do not remove`, `keep in sync with X`, `talk to Y first` notes
  about our own code. If the constraint is real, offer to encode it (type,
  shared constant, test, lint) instead; delete the comment either way.
- Commented-out code, `TODO`/`FIXME` without a linked issue, changelog-style
  notes (`// Added in v4.0.x`), and section dividers.

Mixed comments: keep only the external-system sentence and delete the rest.

If a comment hides a genuine surprise in our code, prefer a clearer name,
extracted variable, or type over keeping the comment. Only reshape code when it
is a trivial, local change; otherwise delete the comment and mention the
surprise in the report.

## File writes and parallel tool calls

Mutate files sequentially. Never issue two calls in the same response that
write to the same file, and never pair an Edit/Write to a file with a Bash
command (build, test, script) that reads or compiles that file — parallel
tool calls run concurrently and read partially-applied or stale state. Avoid
running multiple `cargo` invocations in parallel at all (they contend on the
build lock and slow each other down).

Rules:

- Edits to one file go in separate turns (or a single script that applies
  all of that file's changes at once and finishes before compiling/testing).
- Prefer `Edit` with a unique `old_string` after reading the current text;
  when a Python script rewrites a file, write it once and do not run another
  write to the same path in parallel.
- Keep edits to code you are actively changing separate from concurrent
  benchmark/experiment scripts. Never overwrite a source file with content
  fetched from elsewhere (toolchain library sources, generated output)
  without verifying the destination path.
- After any `Edit`, `Write`, or scripted rewrite, finish all writes to
  affected files before invoking `cargo build`/`cargo test`/`cargo fmt`
  or formatters/linters on them.
