# libc for the Switch

`libc` comes from the [`syhily/rust-libc`](https://github.com/syhily/rust-libc) fork, branch `switch`:
release `0.2.191` (matching the pinned nightly's `std`) plus one Switch patch commit, applied via
`[patch.crates-io]` in root `Cargo.toml` and `switch/Cargo.toml` and pinned by commit in both `Cargo.lock`
and `switch/Cargo.lock` (no libc source vendored in this repo).

Upstream rust-libc does not compile on aarch64 Horizon newlib: its newlib module hits
`compile_error!("unsupported target")` and its Horizon module has 32-bit 3DS layouts. Because the build uses
`-Zbuild-std=std,panic_abort`, `std`'s own `libc` dependency must resolve to this fork.

Patch contents (gated on `target_os = "horizon"` and `target_arch = "aarch64"` except where noted; crate
version unchanged):

- `src/unix/newlib/mod.rs` under `all(target_os = "horizon", target_arch = "aarch64")`:
  - `blkcnt_t = c_long`, `blksize_t = c_long`, `suseconds_t = c_long`; `dev_t = c_short` (`i16`),
    `ino_t = c_ushort` (`u16`), `off_t = i64`.
  - `sa_family_t = u8` on all `target_os = "horizon"` (`u16` on non-aarch64 Horizon).
  - `struct stat` (104 bytes, `st_size` at offset 16, `st_blocks: crate::blkcnt_t`) and `struct dirent`
    (`d_name` at offset 3).
  - Pthread opaque-type alignments on aarch64 Horizon: `repr(align(4))` via `cfg_attr` on `pthread_mutex_t`,
    `pthread_rwlock_t`, `pthread_mutexattr_t`; `repr(align(8))` via `cfg_attr` on `pthread_attr_t` and
    `pthread_condattr_t` plus unconditional `#[repr(align(8))]` on `pthread_cond_t`; `pthread_rwlockattr_t`
    has natural alignment (no `repr(align)`). Read `cfg_attr` lines directly in `newlib/mod.rs` when rebasing.
- `src/new/mod.rs` (`cfg(target_os = "horizon")` exports `mod horizon; pub use horizon::*;`) and
  `src/new/horizon/mod.rs` (`pub const BUFSIZ: c_uint = 1024;`) provide `libc::BUFSIZ` and the new module layout.

The wotlk-nx socket-layout patch is intentionally omitted (engine never uses `std::net`).

## How `env-switch.sh` wires it into `std`

`tools/build/env-switch.sh` rebuilds `std` from a copy of the pinned nightly's `library/` in
`target/switch-rust-src`:

1. Reads the `libc` version and git source from `switch/Cargo.lock`; requires source matching
   `git+$LIBC_GIT?branch=switch#...` (`LIBC_GIT` defaults to `https://github.com/syhily/rust-libc`).
2. On a fresh copy (or when the stamped source in `target/switch-rust-src/library/.euphoria-switch-libc`
   changes), appends the fork's `libc` dependency to `library/Cargo.toml` and rewrites the `libc` entry of
   `library/Cargo.lock` to match the repository lock entry.
3. Requires the fork version to share `std`'s `libc` `major.minor` and be `>=` its version; fails otherwise.
4. Exports `BUILD_STD`, `__CARGO_TESTS_ONLY_SRC_ROOT`, and target `RUSTFLAGS`
   (`--cfg getrandom_backend="custom" -C force-frame-pointers=yes`).

## Rebasing to a newer release

```sh
git clone https://github.com/syhily/rust-libc && cd rust-libc
git fetch https://github.com/rust-lang/libc refs/tags/<new-tag>:refs/tags/<new-tag>
git checkout switch
git rebase --onto <new-tag> 0.2.191
git push --force-with-lease origin switch
```

Back in this repository, update the base version above if changed, run `cargo update -p libc` and
`cargo update --manifest-path switch/Cargo.toml -p libc`, and rebuild. `env-switch.sh` rejects a `libc`
version older than `std`'s lockfile or from a different `0.2.x` minor series, and rejects any lock source
not `git+$LIBC_GIT?branch=switch#...`. Setting `LIBC_GIT=<url>` points both `env-switch.sh` and the
`library/Cargo.toml` patch at another fork with the same branch layout; keep `[patch.crates-io]` in both
`Cargo.toml` files and both `Cargo.lock` files consistent with it.
