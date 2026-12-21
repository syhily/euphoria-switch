# libc for the Switch

`libc` comes from the [`syhily/rust-libc`](https://github.com/syhily/rust-libc) fork, branch `switch`:
release `0.2.191` (matching the pinned nightly's `std`) plus one Switch patch commit. `Cargo.toml`
applies it through
`[patch.crates-io] libc = { git = "https://github.com/syhily/rust-libc", branch = "switch" }`,
`Cargo.lock` and `switch/Cargo.lock` pin the exact commit, and no libc source is stored in this repository.

Upstream rust-libc cannot compile for `aarch64` Horizon newlib: its newlib module fails with
`compile_error!("unsupported target")` on aarch64, and its Horizon module describes 32-bit 3DS layouts.
Because the build uses `-Zbuild-std=std,panic_abort`, `std`'s own `libc` dependency must use this fork.

The patch changes (all gated on `target_os = "horizon"` and `target_arch = "aarch64"`, so host builds are
unaffected, and without changing the crate version):

- `src/unix/newlib/mod.rs`: under `all(target_os = "horizon", target_arch = "aarch64")` cfg branches:
  - `blkcnt_t = c_long`, `blksize_t = c_long`, `suseconds_t = c_long`;
  - `dev_t = c_short` (`i16`), `ino_t = c_ushort` (`u16`), `off_t = i64`;
  - `sa_family_t = u8` (also on `target_os = "horizon"` in general; `u16` on non-aarch64 Horizon);
  - `struct stat` (104 bytes with `st_size` at offset 16, `st_blocks: crate::blkcnt_t`) and
    `struct dirent` (`d_name` at offset 3).
  Pthread opaque-type alignments on aarch64 Horizon: `repr(align(4))` via `cfg_attr` on
  `pthread_mutex_t`, `pthread_rwlock_t`, and `pthread_mutexattr_t`; `repr(align(8))` via `cfg_attr` on
  `pthread_attr_t` and `pthread_condattr_t` plus an unconditional `#[repr(align(8))]` on `pthread_cond_t`;
  and `pthread_rwlockattr_t` has no `repr(align)` attribute (natural alignment of its byte array). Read
  the `cfg_attr` lines directly in `newlib/mod.rs` when rebasing.
- `src/new/mod.rs` (`cfg(target_os = "horizon")` → `mod horizon; pub use horizon::*;`) and
  `src/new/horizon/mod.rs` (`pub const BUFSIZ: c_uint = 1024;`): export the `horizon` module and `BUFSIZ`
  so `libc::BUFSIZ` and the new module layout resolve on Switch.

The wotlk-nx socket-layout patch is omitted on purpose: the engine never uses `std::net`.

## How `env-switch.sh` wires it into `std`

`tools/build/env-switch.sh` rebuilds `std` from a copy of the pinned nightly's `library/` directory in
`target/switch-rust-src`:

1. It reads the `libc` version and git source from `switch/Cargo.lock` and requires the source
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
`cargo update -p libc` and `cargo update --manifest-path switch/Cargo.toml -p libc`, and rebuild. `env-switch.sh`
rejects a libc version older than the pinned nightly's `std` lockfile or from a different `0.2.x` minor
series, and rejects a lock entry whose git source is not `git+$LIBC_GIT?branch=switch#...`. `LIBC_GIT=<url>`
points `env-switch.sh` (and the `std` patch it writes into `target/switch-rust-src/library/Cargo.toml`)
at a different fork with the same branch layout; keep `[patch.crates-io]` in `Cargo.toml` and
`switch/Cargo.toml` and both `Cargo.lock` files consistent with it.
