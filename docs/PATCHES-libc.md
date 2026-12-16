# libc for the Switch

`engine/third_party/libc` is **generated**, not stored in git: `engine/tools/libc-bootstrap.sh`
fetches rust-libc at the pinned tag (currently `0.2.191`, matching the `libc` version in the pinned
nightly's `std` lockfile) and applies `engine/third_party/libc-switch.patch`. No vendored upstream
source lives in this repository.

Why a patch is unavoidable: upstream rust-libc has no aarch64-Horizon support. Its newlib type
module falls into `compile_error!("unsupported target")` for aarch64, and its Horizon module still
describes the 32-bit 3DS. We rebuild `std` with `-Zbuild-std`, so std's libc dependency must be a
crate that compiles for the target and matches devkitA64's newlib ABI.

The minimal patch touches three files and does not alter the crate version:

- `src/unix/newlib/mod.rs`: aarch64-Horizon `blkcnt_t`, `blksize_t`, `dev_t`, `ino_t`, `off_t`,
  `suseconds_t` (devkitA64 newlib uses 64-bit `off_t`; the 3DS sizes put `st_size` at the wrong
  offset), `struct stat`/`struct dirent` layouts, and `pthread_attr_t`/`pthread_mutex_t`/
  `pthread_rwlock_t`/`pthread_mutexattr_t` alignment (8/4 bytes on devkitA64). These back our
  `std::fs`, `std::time`, `std::sync` and `std::thread` usage.
- `src/new/mod.rs`, `src/new/horizon/mod.rs`: export the `horizon` module and `BUFSIZ`.

The socket-layout patch from wotlk-nx is intentionally **omitted**: this engine never uses
`std::net`, so upstream's 3DS socket structs are never touched at runtime.

`engine/env.sh` checks that the generated crate matches `std`'s lockfile before stripping the
registry source and checksum for the path patch, so the crate version and the source tarball cannot
drift apart.

To try a newer upstream release:

```sh
engine/tools/update-libc.sh <new-tag>      # verifies the patch applies
# rebase the patch if needed, then adopt the tag:
LIBC_TAG=<new-tag> engine/tools/libc-bootstrap.sh   # or update the default in the script
```

Editing the patch does not rebuild `std` automatically: delete std's unit fingerprints
(`target/aarch64-nintendo-switch-newlib/switch/.fingerprint/libc-*` and `std-*`, or all
`libc-*`/`std-*`) and rebuild; the log must show `Compiling std`.
