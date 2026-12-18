# libc for the Switch

`libc` comes from the [`syhily/rust-libc`](https://github.com/syhily/rust-libc) fork of rust-lang/libc,
branch
`switch`: the release the pinned nightly's `std` expects (currently `0.2.191`) plus one commit with
the Switch patch. `Cargo.toml` applies it as
`[patch.crates-io] libc = { git = "https://github.com/syhily/rust-libc", branch = "switch" }`, `Cargo.lock`
pins the commit, and cargo fetches it like any other dependency. No libc source is stored in this
repository.

Why a patch is unavoidable: upstream rust-libc has no aarch64-Horizon support. Its newlib type
module falls into `compile_error!("unsupported target")` for aarch64, and its Horizon module still
describes the 32-bit 3DS. We rebuild `std` with `-Zbuild-std`, so std's libc dependency must be a
crate that compiles for the target and matches devkitA64's newlib ABI.

The commit touches three files and does not alter the crate version:

- `src/unix/newlib/mod.rs`: aarch64-Horizon `blkcnt_t`, `blksize_t`, `dev_t`, `ino_t`, `off_t`,
  `suseconds_t` (devkitA64 newlib uses 64-bit `off_t`; the 3DS sizes put `st_size` at the wrong
  offset), `struct stat`/`struct dirent` layouts, and `pthread_attr_t`/`pthread_mutex_t`/
  `pthread_rwlock_t`/`pthread_mutexattr_t` alignment (8/4 bytes on devkitA64). These back our
  `std::fs`, `std::time`, `std::sync` and `std::thread` usage.
- `src/new/mod.rs`, `src/new/horizon/mod.rs`: export the `horizon` module and `BUFSIZ`.

Everything is gated on `target_os = "horizon"` and `target_arch = "aarch64"`, so host builds use the
same crate unchanged. The socket-layout patch from wotlk-nx is intentionally **omitted**: this engine
never uses `std::net`, so upstream's 3DS socket structs are never touched at runtime.

`tools/build/env.sh` rebuilds `std` from a copy of the pinned nightly's source in
`target/switch-rust-src`. It appends the same git patch to the copy's `Cargo.toml` and replaces the
`libc` entry of its `Cargo.lock` with the one from this repository's `Cargo.lock`, refusing a version
older than the one `std` expects. `.euphoria-switch-libc` in the copy records that entry, so a new
commit on the branch prepares a fresh copy and cargo recompiles `libc` and `std`.

To adopt a newer upstream release, rebase the patch in the fork:

```sh
git clone https://github.com/syhily/rust-libc && cd rust-libc
git fetch https://github.com/rust-lang/libc refs/tags/<new-tag>:refs/tags/<new-tag>
git checkout switch
git rebase --onto <new-tag> 0.2.191
git push --force-with-lease origin switch
```

then, here, run `cargo update -p libc` and rebuild. The build fails if the new version is older than
the `libc` in the pinned nightly's `std` lockfile. `LIBC_GIT=<url>` points `env.sh` at another
repository with the same layout; change `Cargo.toml` and `Cargo.lock` to match.
