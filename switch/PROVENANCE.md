# Switch toolchain provenance

The newlib target and libc adaptation are imported from `nx-mod/wotlk-nx`, branch `switch`, commit `d26e8a59d121cc1c065c043ee409fef94ee627ae`.

- `aarch64-nintendo-switch-newlib.json`: copied from `switch/hello/`.
- `third_party/libc/`: upstream Rust `libc` 0.2.186 with nx-mod's 64-bit Horizon/newlib layouts, with its package version raised to 0.2.191 for the current standard library. MIT OR Apache-2.0; license files are retained.
- `crates/yu-platform/horizon/src/lib.rs`: custom `getrandom` backends adapted from `crates/benilla-horizon`. The custom thread-caching allocator is intentionally not enabled.
- `crates/yu-platform/host-switch/src/horizon.c` and `tls.c`: `sysconf`, `getrandom` and pthread/TLS/exit wrappers adapted from the same project so they are retained by the native linker.
- `switch/env.sh`: build-std setup adapted from the same project, with local paths and package names changed.

Source: https://github.com/nx-mod/wotlk-nx

## NSP packaging

- `switch/Dockerfile` builds hacBrewPack from `rlaphoenix/hacBrewPack`, commit `745b16ecfc9ce055743067d200572204cb2aac6c`. It is a build-only GPLv2 tool and is not vendored into this repository.
- `switch/application.json` is adapted from `switchbrew/nx-hbloader`'s `hbl.json`, commit `82b95122c5ae8dc059bf23893ba7623c72c86773`, with the title ID and debug settings changed. nx-hbloader is ISC licensed; see `switch/NX-HBLOADER-LICENSE`.
- The application icon is supplied by devkitPro's `libnx/default_icon.jpg` at build time. Its ISC license is retained in `switch/LIBNX-LICENSE`.

Sources:
- https://github.com/rlaphoenix/hacBrewPack
- https://github.com/switchbrew/nx-hbloader
