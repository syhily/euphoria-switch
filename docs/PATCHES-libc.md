# libc for the Switch

`libc` comes from the [`syhily/rust-libc`](https://github.com/syhily/rust-libc) fork, branch `switch`:
release `0.2.191` (matching the pinned nightly's `std`) plus one Switch patch commit. `Cargo.toml`
applies it through
`[patch.crates-io] libc = { git = "https://github.com/syhily/rust-libc", branch = "switch" }`,
`Cargo.lock` pins the exact commit, and no libc source is stored in this repository.

Upstream rust-libc cannot compile for `aarch64` Horizon newlib: its newlib module fails with
`compile_error!("unsupported target")` on aarch64, and its Horizon module describes 32-bit 3DS layouts.
Because the build uses `-Zbuild-std=std,panic_abort`, `std`'s own `libc` dependency must use this fork.

The patch changes (all gated on `target_os = "horizon"` and `target_arch = "aarch64"`, so host builds are
unaffected, and without changing the crate version):

- `src/unix/newlib/mod.rs`: aarch64-Horizon `blkcnt_t`, `blksize_t`, `dev_t`, `ino_t`, `off_t`,
  `suseconds_t`, `struct stat` / `struct dirent` layouts, and pthread mutex, rwlock, attribute, and condition-variable
  opaque type alignment (8-byte pthread mutex/attr, 4-byte others on devkitA64). devkitA64 newlib uses
  64-bit `off_t`, whereas the 3DS sizes put `st_size` at the wrong offset and break `std::fs`,
  `std::time`, and synchronization types.
- `src/new/mod.rs` and `src/new/horizon/mod.rs`: export the `horizon` module and `BUFSIZ`.

The wotlk-nx socket-layout patch is omitted on purpose: the engine never uses `std::net`.

## How `env.sh` wires it into `std`

`tools/build/env.sh` rebuilds `std` from a copy of the pinned nightly's `library/` directory in
`target/switch-rust-src`:

1. It reads the `libc` version and git source from the repository's `Cargo.lock` and requires the source
   to be `git+$LIBC_GIT?branch=switch#...` (`LIBC_GIT` defaults to `https://github.com/syhily/rust-libc`).
2. On a fresh copy (or when the stamped source changes, recorded in
   `target/switch-rust-src/library/.euphoria-switch-libc`), it appends the fork's `libc` dependency to
   `library/Cargo.toml` and rewrites the `libc` entry of `library/Cargo.lock` to match the repository's
   lock entry.
3. It checks that the fork version has the same `major.minor` as the `libc` expected by `std` and is not
   older than it, failing the build otherwise.
4. It exports `BUILD_STD`, `__CARGO_TESTS_ONLY_SRC_ROOT`, and target `RUSTFLAGS`
   (`--cfg getrandom_backend="custom" -C force-frame-pointers=yes`).

## Rebasing to a newer release

Rebase the patch in the fork onto the new upstream tag:

```sh
git clone https://github.com/syhily/rust-libc && cd rust-libc
git fetch https://github.com/rust-lang/libc refs/tags/<new-tag>:refs/tags/<new-tag>
git checkout switch
git rebase --onto <new-tag> 0.2.191
git push --force-with-lease origin switch
```

Back in this repository, update the base version reference above if it changed, run
`cargo update -p libc`, and rebuild. `env.sh` rejects a libc version older than the pinned nightly's
`std` lockfile or from a different `0.2.x` minor series. `LIBC_GIT=<url>` points `env.sh` at a different
fork with the same branch layout; keep `Cargo.toml` and `Cargo.lock` consistent with it.
