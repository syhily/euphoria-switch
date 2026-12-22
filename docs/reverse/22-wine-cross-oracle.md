# Wine in Docker Cross-Oracle Execution (Volume 22)

Docker Wine W1/W2 execution of unmodified engine machine code, copyright isolation, real `DialogBoxParamA` runs,
and `SER`/`DESER`/`GOSUB` Wine results.

← Previous: [21 — Reproduction & Evidence](21-reproduction-setup-and-evidence.md)  
[Index](../RE-EUPHORIA.md) · Next: [23 — SMT, Mutation & Bounds](23-smt-mutation-and-verification-bounds.md) →

## Contents

- [§17.8 Wine in Docker (W1, W2, real DialogBoxParamA, and image audit)](#178-wine-in-docker-w1-w2-real-dialogboxparama-and-image-audit-s-u)

## Wine cross-oracle execution (part of §17)

### 17.8 Wine in Docker (W1, W2, real DialogBoxParamA, and image audit) [S, U]

On macOS, the **only** sanctioned environment for executing the two 32-bit Windows executables is Wine
inside a Linux Docker container (`linux/amd64` by default), launched through
`reverse/wine/run-in-docker.sh`. Never install or run Wine, CrossOver, Parallels, or VMware on the
macOS host for verification, and never use a macOS-native `wine` result as acceptance.

```sh
bash reverse/wine/run-in-docker.sh \
  --sdk-exe /path/to/yu-ris.exe \
  --game-exe /path/to/euphoriaHD.exe \
  --game-data game \
  --task all --write-claims

bash reverse/wine/run-in-docker.sh --no-build \
  --sdk-exe /path/to/yu-ris.exe \
  --game-exe /path/to/euphoriaHD.exe \
  --task verify
```

`reverse/wine/run-in-docker.sh` options:

| Option | Default / behavior |
| --- | --- |
| `--sdk-exe PATH` | SDK exe (`$YURIS_SDK_EXE` or `reverse/local.json` `sdk_exe` fallback) |
| `--game-exe PATH` | Game exe (`$YURIS_GAME_EXE` or `game/euphoriaHD.exe`) |
| `--game-data PATH` | Game data directory containing `pac/bn.ypf` (default `game/`) |
| `--platform` | `linux/amd64` |
| `--task` | `all` / `w1-w2-suite` (Wine W1/W2 suite + startup observation), `verify` (bootstrap + `verify_doc_claims.py` default/`--with-binaries`/`--with-unicorn` + SMT + replays + 4 dual-build `--check` suites), `smt`, `fast` (`/usr/bin/python3` `--fast`) |
| `--image NAME` | `yuris-re-wine:latest` |
| `--apt-mirror URL` | `http://mirrors.ustc.edu.cn/ubuntu` (pass `http://archive.ubuntu.com/ubuntu` for Ubuntu's default archive) |
| `--no-build` | Reuse existing local image (skip `docker build`) |
| `--keep-stage` | Keep host staging directory for debugging |
| `--skip-boot-smoke` | Skip the whole-exe startup observation in the `all` task |
| `--write-claims` | Copy deterministic `wine_trace_summary.json` back into `reverse/claims/` on host |

**Copyright and container isolation rules:**

- The Docker build context is a fresh temporary staging directory containing only `reverse/wine/`
  sources (`Dockerfile`, `smoke.c`, `build-runner.sh`, `run-in-docker.sh`, `src/`) and
  `reverse/scripts/requirements-verify.txt`. `run-in-docker.sh` aborts before `docker build` if that
  context contains any `.exe`, `.dll`, `.ypf`, or `.ybn` file. Never run `docker build` with the
  repository root or `game/` as context.
- `reverse/wine/Dockerfile` uses `ubuntu:latest`, enables `i386` multiarch, and installs `wine` +
  `wine32:i386` + `wine64` + `libwine:i386` (Ubuntu multiarch Wine executing 32-bit PEs in a pure
  32-bit `WINEARCH=win32` prefix), `xvfb`, `xauth`, Mesa `llvmpipe` libraries, `gcc-mingw-w64-i686`,
  `gcc`, `make`, `binutils`, and Python (`python3-venv`, `python3-pip`). On `ubuntu:latest`
  (Ubuntu 26.04, Wine 10.0), the 32-bit loader and wineserver live under `/usr/lib/i386-linux-gnu/wine/`
  and are symlinked to `/usr/lib/wine/wine`, `/usr/lib/wine/wineserver32`, `/usr/local/bin/wine`, and
  `/usr/local/bin/wineserver`, so `WINELOADER`, `WINESERVER`, and the `wine`/`wineserver` commands
  bypass the WoW64-oriented `wine-stable` wrappers. Committed `claims/wine_trace_summary.json`
  baselines were recorded on the earlier `ubuntu:24.04` / Wine 9.0 image. Its `/opt/venv` installs
  `requirements-verify.txt` (`unicorn==2.1.4`, `capstone==5.0.9`, `pefile==2024.8.26`,
  `z3-solver==4.13.4.0`), and `PATH` puts `/opt/venv/bin` first.
- Build-time 32-bit PE smoke gate: `reverse/wine/smoke.c` (`fputs("SMOKE_OK", stdout)` and
  `return 42;`) is compiled with `i686-w64-mingw32-gcc` and run under `xvfb-run` + Wine on a fresh
  `WINEPREFIX`; `docker build` fails unless stdout is exactly `SMOKE_OK` and exit code is `42`.
  **`smoke.c` source is kept in Git and required** — only the compiled `.exe` binaries are forbidden;
  `Dockerfile` deletes `/opt/build/smoke32.exe` and `/opt/build/smoke.c` from the image layer after
  the gate passes.
- Code staging for `/work` is a clean copy without `.git` and without pre-existing `reverse/.work`,
  and `run-in-docker.sh` strips any `.exe`/`.dll`/`.ypf`/`.ybn` from that staging before mounting.
  Copyrighted inputs are injected **only** via read-only `docker run` bind mounts:
  `-v <sdk>:/inputs/sdk.exe:ro`, `-v <game>:/inputs/game_exe.exe:ro`,
  `-v <game_data>:/inputs/game_data:ro`. Container environment sets `YURIS_SDK_EXE=/inputs/sdk.exe`,
  `YURIS_GAME_EXE=/inputs/game_exe.exe`, `YURIS_GAME_DATA=/inputs/game_data`, `YURIS_RE_WORK` into
  `/work/work_repo/reverse/.work/wine-work`, `WINEPREFIX` into that work directory, `WINEARCH=win32`,
  `WINELOADER`, and `WINESERVER`.
- Helper binaries compiled by `reverse/wine/build-runner.sh` inside the container (`wine_launcher.exe`,
  `wine_worker.dll`, `smoke32.exe`) live only under `.work` inside the container or host `.work`
  (`reverse/.work/wine-bin/`, gitignored). They are never committed. Docker outputs copied back to
  `reverse/.work/wine-results/` exclude prefixes and extracted game data.
- Zero-copyright image audit: `python3 reverse/scripts/audit_wine_image.py` checks `docker history`
  text, a live container filesystem scan (names, `.ypf` suffixes, SHA-256 blacklist of SDK exe, game
  exe, and `bn.ypf`), and every tar layer blob from `docker save`. Any hit exits `1`; results go to
  `reverse/.work/results/wine_image_copyright_audit.json`, with deterministic summary in
  `claims/wine_image_audit.json`.

**CPU execution class labels (`execution_class`):** each Wine summary records `macos_arch` (host
`uname -m`), `container_uname_m`, `rosetta_detected` (`/run/rosetta` or `/proc/sys/abi/rosetta`),
`qemu_detected` (process maps), `docker_backend`, `wine_version`, and `wine_build_arch` (`win32`):

- `wine-x86-on-intel-vm`: Intel macOS (`x86_64` host) running an `x86_64` Linux VM (Docker Desktop /
  OrbStack / Colima) where Wine executes x86 instructions directly on the VM's x86 CPU. It is native
  x86 machine-code execution inside a Linux VM, **not** bare-metal Windows and **not** macOS.
- `wine-x86-via-rosetta`: Apple Silicon (`arm64` host) container with x86 code translated by Rosetta.
- `wine-x86-via-qemu`: Apple Silicon container with x86 code translated by QEMU. Neither Rosetta nor
  QEMU labels may be described as bare-metal native Intel execution.

**W1 (native caller with suspended game main thread) vs W2 (debugger + hardware execution breakpoints):**

- W1 (`launcher --mode w1`) calls `CreateProcessA(..., CREATE_SUSPENDED)` and **never resumes the
  game's main thread** (game `WinMain` initialization never runs, avoiding startup dialogs and CRT
  state races). Wine's loader maps the PE at its preferred base (`0x00400000`; both PEs have
  `BASERELOC` size 0 and must load at their linked image base) and resolves IAT imports against Wine's
  real DLL exports. The worker DLL is loaded on a separate thread via `CreateRemoteThread(LoadLibraryA)`,
  then calls target functions with exact disassembly calling conventions (`src/abi.S`: loads
  `eax`/`edx`/`ecx` and stack arguments, sets FPCW `0x027F` before each call, saves `eax`/`edx`/`ecx`,
  `stack_delta`, `st0`, and post-call FPCW; restores caller FPCW). VEH + `setjmp`/`longjmp` captures
  per-case `0xC0000005` faults (EIP, fault address, FPCW, registers) without losing the batch. Only
  two IAT slots are replaced (no `.text` byte is patched): `DialogBoxParamA` (`0x56d334` SDK /
  `0x57033c` game, stdcall `ret 0x14`) and `ShowCursor` (`0x56d314` / `0x57031c`, stdcall `ret 4`),
  both returning `1` and incrementing counters at `0x10f00000`. Unicorn (`wine_unicorn_oracle.py`)
  runs identical memory patches and IAT stub return/cleanup conventions with FPCW `0x027F` and a
  non-`fs:` NULL-page (`< 0x1000`) read guard so harness page-0 mappings cannot mask NULL dereferences.
  Unhandled case exceptions are reported by `compare_wine_unicorn.py`, which exits non-zero on any
  mismatched field, missing/empty Wine trace, or `completed_cases == 0`.
- W2 (`launcher --mode w2`) uses `CreateProcessA(DEBUG_ONLY_THIS_PROCESS)` and `DR0`–`DR3` hardware
  execution breakpoints (`Dr7 = 0x55`) armed on every debuggee thread, sets `EFLAGS.RF` (`0x10000`)
  after each hit to prevent infinite re-triggering, logs `ret` and stack arguments via
  `ReadProcessMemory`, and forwards non-breakpoint exceptions to the target's SEH/VEH
  (`DBG_EXCEPTION_NOT_HANDLED`). It writes **zero** `.text` code bytes into the target.
  `launcher --mode observe` (used for whole-exe startup observation) uses the same hardware
  breakpoints and periodic window-class/control snapshots without injecting any DLL or patching any
  target byte.

**Cross-oracle results for `SER`/`DESER` and `GOSUB` (`[U]` Wine runs vs Unicorn):**

- **`SER`/`DESER` return registers and fields in Wine.** `SER` has 2 `ret` instructions (SDK `0x44b19c` /
  `0x44b1b3`, game `0x44c4f0` / `0x44c507`); it returns total serialized bytes on the normal path and
  `-1` (`0xffffffff`, SDK `0x44b1a7` / game `0x44c4fb`) on NULL input. In Wine W1, `ser_normal` and 5
  `DESER` cases (`deser_L_clamp_0x250` with `L = 0x250 > 0x106`, `deser_null_ctx`, `deser_match1` writing
  `word [ctx+0x8028] = 1`, `deser_magic_bad`, `deser_unmatched_path`) produce byte-for-byte identical
  output buffers (`outb` SHA-256), `ctx` fields, and stop bytes to Unicorn on both builds. Independent
  cold-context blind review reproduced the 16 merged write intervals, non-zero-sentinel preservation
  outside them, `0x106` tail string-length clamp (`cmp esi, 0x106; jle`), and 4 `DESER` `ret` exits
  without seeing any section of this document beforehand (`claims/blind_review_reconciliation.json`).
- **`GOSUB` depth boundary and slots in Wine.** Wine W1 runs `GOSUB` (`0x43ddc8` SDK / `0x43eaa4` game,
  invoking real `GOSUB_DEC`) for `pre_D ∈ {0, 1, 62, 63, 64}` with distinct non-zero parameters: both
  engines agree on `pre_D = 63` rejection (`eax = -1`, parameter slots and context regions compared
  byte-for-byte by SHA-256) and acceptance at `pre_D = 62` (`D_new = 63`) and `pre_D = 64` (`D_new`
  arithmetic uses byte wrap / `int8` readback exactly as modeled), and identical `ctx`/`arg_int`/slot
  bytes. Z3 proves the four effective-address formulas (`PINT` `0xBA0 + 88*D_new + 8*pos`, `PFLT`
  `0x21A0 + 88*D_new + 8*pos`, `PSTR` `0x37A0 + 44*D_new + 4*pos`, flag `0x7A7C + 11*D_new + pos`) equal
  the instruction address expressions for all 32-bit `pre_d`/`pos` bit-vector inputs, and proves
  `pre_D = 63` is the unique byte in `0..255` with `int8(pre_D) + 1 == 64` (full Z3 proposition list in [`§17.9`](23-smt-mutation-and-verification-bounds.md#179-smt-proofs-mutation-audit-independent-oracle-coverage-and-binding-audits-s-u)).

---

← Previous: [21 — Reproduction & Evidence](21-reproduction-setup-and-evidence.md)  
[Index](../RE-EUPHORIA.md) · Next: [23 — SMT, Mutation & Bounds](23-smt-mutation-and-verification-bounds.md) →
