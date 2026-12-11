# libc for the Switch

`engine/third_party/libc` is **generated**, not stored in git: `engine/tools/libc-bootstrap.sh`
clones rust-libc at the pinned tag (currently `0.2.186`) and applies
`engine/third_party/libc-switch.patch`. No vendored upstream source lives in this repository.

Why a patch is unavoidable: upstream rust-libc has no aarch64-Horizon support. Its newlib type
module falls into `compile_error!("unsupported target")` for aarch64, and its Horizon module still
describes the 32-bit 3DS. We rebuild `std` with `-Zbuild-std`, so std's libc dependency must be a
crate that compiles for the target and matches devkitA64's newlib ABI.

The minimal patch touches four files:

- `Cargo.toml`: package version `0.2.186` -> `0.2.191`, matching std's lockfile requirement for the
  pinned nightly.
- `src/unix/newlib/mod.rs`: aarch64-Horizon `blkcnt_t`, `blksize_t`, `dev_t`, `ino_t`, `off_t`,
  `suseconds_t` (devkitA64 newlib uses 64-bit `off_t`; the 3DS sizes put `st_size` at the wrong
  offset), `struct stat`/`struct dirent` layouts, and `pthread_attr_t`/`pthread_mutex_t`/
  `pthread_rwlock_t`/`pthread_mutexattr_t` alignment (8/4 bytes on devkitA64). These back our
  `std::fs`, `std::time`, `std::sync` and `std::thread` usage.
- `src/new/mod.rs`, `src/new/horizon/mod.rs`: export the `horizon` module and `BUFSIZ`.

The socket-layout patch from wotlk-nx is intentionally **omitted**: this engine never uses
`std::net`, so upstream's 3DS socket structs are never touched at runtime.

To try a newer upstream release:

```sh
engine/tools/update-libc.sh 0.2.191     # verifies the patch applies
LIBC_TAG=0.2.191 engine/tools/libc-bootstrap.sh   # adopt (refresh stamp)
```

Editing the patch does not rebuild `std` automatically: delete std's unit fingerprints
(`target/aarch64-nintendo-switch-newlib/switch/.fingerprint/libc-*` and `std-*`, or all
`libc-*`/`std-*`) and rebuild; the log must show `Compiling std`.
