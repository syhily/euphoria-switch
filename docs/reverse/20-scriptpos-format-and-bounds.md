# SCRIPTPOS Byte Format, Malformed Inputs, and GOSUB Overlap (Volume 20)

Exact `SCRIPTPOS` byte layout, NUL/short/negative-`L` boundaries, minimal Unicorn recipe, `GOSUB` overlap geometry,
downstream `pre_D` behavior, and corpus usage.

← Previous: [19 — SCRIPTPOS Scope & Paths](19-scriptpos-serializer.md)  
[Index](../RE-EUPHORIA.md) · Next: [21 — Reproduction & Evidence](21-reproduction-setup-and-evidence.md) →

> Continued from
[`§15.6.2`](19-scriptpos-serializer.md#1562-scriptpos-ctx-serializer-pair-taskinfo-write-task-read-and-exact-gosub-depth-bounds-s-u-c)
in `19-scriptpos-serializer.md`.

## Contents

- [SCRIPTPOS byte format, malformed-input bounds, and GOSUB overlap geometry](#scriptpos-byte-format-malformed-input-bounds-and-gosub-overlap-geometry)

- [`DESER` short-input and malformed-input boundaries](#deser-short-input-and-malformed-input-boundaries-u-both-builds)
- [Minimal reproducible Unicorn recipe](#minimal-reproducible-unicorn-recipe-both-builds)
- [GOSUB frame-array geometry and `DESER` overlap order](#gosub-frame-array-geometry-and-deser-overlap-order-s-u-both-builds)
- [Downstream `GOSUB` behavior for `pre_D` (`pre_D` boundary table)](#downstream-gosub-behavior-for-pre_d-produced-by-deser--task-u-both-builds-identical-results)
- [Corpus usage](#corpus-usage-c-via-ystb-parse-real-decoder-and-handler-runs)

## SCRIPTPOS byte format, malformed-input bounds, and GOSUB overlap geometry

**Exact `SCRIPTPOS` byte format (`[S, U]` with nonzero mutually distinct probes on both builds):**

Verification probe used `if_depth = 3`, `D_byte = 4`, `loop_depth = 2` with all fields non-zero
and mutually distinct: IF loop snapshots `0x11, 0x12, 0x13`, `if_pc`
`0x11223344, 0x12233455, 0x13344566`, `endif_pc` `0x55667788, 0x56677899, 0x576689AA`; `+0x24c`
= `0x77`; GOSUB `if_snap` `0x31`…`0x34`, `loop_snap` `0x41`…`0x44`, `ret_pc`
`0xDEADBEEF, 0x01020304, 0x89ABCDEF, 0xFEDCBA98`, `ret_script` `0x1234, 0xBEEF, 0x00FF, 0xABCD`;
LOOP `if_snap` `0x61, 0x62`, `body_pc` `0x12345678, 0x9ABCDEF0`, `exit_pc`
`0xCAFEBABE, 0x0BADF00D`, `counter` `0x1122334455667788` and `-5`, `limit` `0x8000000000000000`
and `0x7FFFFFFF`; trailing `+0xb98 = 0x55`, `+0x7ffc = 0xA1B2C3D4`, `+0x8010` `pc` =
`0x01020305`; script name `data\script\eris\test.yst` of byte length `L = 25`. Produced string
byte length and `SER` return `eax` were both `269` on SDK and game (`8 + 2 + 54 + 2 + 2 + 80 + 2 + 68 + 26 + 25 =
269`),
and field-by-field decoding matched every input field below.

Encoding alphabet and exact decoding arithmetic (`[S]` from aligned instruction blocks; verified
on complete `DESER` machine code in Unicorn on 2,000 random `u32` character octets including
digits and arbitrary non-NUL bytes, 2,000 random `u16` character quads, and all 65,536
`(c0, c1)` byte pairs for `u8` (including `0x00`) with 0 mismatches on both builds):

- Header bytes `0`…`7` are the raw 8 bytes `01 02 03 04 05 06 07 08` (checked via two dwords
  compared against `0x04030201` and `0x08070605` at `0x448da3`–`0x448db7` SDK). After byte 7,
  fields are sequences of **2-character groups**. When serializing numeric byte `b`, `SER` emits
  `chr(0x61 + ((b >> 4) & 0xF))` then `chr(0x61 + (b & 0xF))` — i.e. `'a'` (`0x61`) through
  `'p'` (`0x70`).
- `DESER` **does not check character range** and takes no length parameter. For a 1-byte group
  with input bytes `(c0, c1)`, the decoded byte stored is
  `val8(c0, c1) = (((c0 - 0x61) << 4) + (c1 - 0x61)) & 0xFF` (implemented as `dec` or
  `add -0x61` on zero-extended byte reads, `shl` by `4`, sum, truncated to `dl`). Measured
  results for the `ctx+0x24c` group: `'aa'` → `0x00`, `'ap'` → `0x0F`, `'pp'` → `0xFF`, `'az'` →
  `0x19`, `'00'` (`0x30, 0x30`) → `0xBF`, `('0', 'a')` (`0x30, 0x61`) → `0xF0`. NUL bytes inside
  fixed-length character runs are read like any other byte (the cursor advances by computed
  offsets, never testing NUL).
- For a 32-bit (`u32`) field encoded as 4 groups MSB byte first (8 characters `s[0]`…`s[7]` at
  consecutive character positions), let `d[k] = s[k] - 0x61` for `k = 0`…`7`, and `sx8(x)` mean
  truncate `x` to 8 bits and sign-extend to 32 bits. `DESER`'s exact `u32` result is the sum
  modulo `2^32` of these 8 contributions:

  - `k = 0` and `k = 1`: `((d[k] & 0xFF) << (28 - 4*k)) & 0xFFFFFFFF` (shifts `28` and `24`;
    machine code does `dec edx` on zero-extended `s[0]` at `0x448e80` and `add edx, -0x61` on
    zero-extended `s[1]` at `0x448e73`, then `shl` by `28`/`24` — `shl 28` keeps only the low 4
    bits where `d[0]` and `s[0]-1` are congruent mod `16` because `0x60` is a multiple of `16`,
    and `shl 24` keeps only the low 8 bits of `d[1]`);
  - `k = 2`…`7`: `(sx8(d[k]) << (28 - 4*k)) & 0xFFFFFFFF` (shifts `20, 16, 12, 8, 4, 0`, each
    read via `movzx` → `add -0x61` → `movsx edx, dl` → `shl`).

  When all 8 characters are in `'a'`…`'p'`, `d[k]` is `0`…`15` and the formula reduces to
  ordinary big-endian `u32` decoding (`0xDEADBEEF` encodes as `'noknloop'`, groups
  `0xDE, 0xAD, 0xBE, 0xEF`, round-trips to `0xDEADBEEF`). With non-`'a'`…`'p'` bytes, the `sx8`
  terms for `k = 2`…`7` carry or borrow into higher bits (for example `'0'` gives `d = -49`), so
  this exact expression must be used instead of a naive per-byte mask.

Field order and character widths. Throughout, `int8(b)` means the signed 8-bit interpretation of
byte `b` (`b` if `b < 128` else `b − 256`), and offsets are character offsets from the start of
the whole string. Cursor `ecx` (relative to string pointer `ebp`) advances by exact machine-code
constants: `ecx = 0xa` (`10`) before the IF loop (`0x448de2`) or on negative `if_depth` (`0x44959e`),
`add ecx, 0x12` per IF frame (`0x448f1d`), `add ecx, 4` after the two groups `+0x24c` and
`D_byte` (`0x448f69`), `add ecx, 0x14` per GOSUB frame (`0x449096`), `add ecx, 2` past
`loop_depth` (`0x4490ca`), and `add ecx, 0x22` per LOOP frame (`0x44932a`). Writing `if_byte`
for the decoded `if_depth` byte `val8` and `loop_byte` for the decoded `loop_depth` byte `val8`,
with `pos_d = 12 + 18*max(0, int8(if_byte))` (verified at `if_byte` =
`0x00, 0x01, 0x03, 0x04, 0x40, 0x7F` giving `pos_d` = `12, 30, 66, 84, 1164, 2298` and at
negative `if_byte` = `0x80, 0xC0, 0xFF` giving `pos_d = 12` on both builds):

1. `if_depth` (`ctx+0xa`) — `2` chars (offsets `8`…`9`), decoded via `val8` then `movsx ebx, dl`
   (`0x448dcd` SDK), stored to `byte [ctx+0xa]` at `0x448dd7`. The following `IF` loop runs
   `max(0, int8(if_byte))` iterations.
2. `IF` frames — `18` chars (`9` groups) per frame, `max(0, int8(if_byte))` frames:
   - chars `0`…`1` of frame (`1` group): `IF` loop-depth snapshot `ctx[0xb + i]` (`1` byte);
   - chars `2`…`9` (`4` groups): `if_pc` `ctx[0x4c + 4*i]` (`u32`);
   - chars `10`…`17` (`4` groups): `endif_pc` `ctx[0x14c + 4*i]` (`u32`).

   Frame index `i` is `0`-based (`0`…`max(0, int8(if_byte)) − 1`). All 3 probe frames
   round-tripped exactly.
3. Unnamed byte `ctx+0x24c` — `2` chars at offsets `pos_d − 2` and `pos_d − 1` (i.e. group start
   `pos_d − 2 = 10 + 18*max(0, int8(if_byte))`, read via `ecx` at `0x448f30` and stored to
   `byte [ctx+0x24c]` at `0x448f48` SDK). Round-trips verbatim (`0x77` probe round-tripped to
   `0x77`).
4. GOSUB depth byte `D_byte` (`ctx+0x24d`) — `2` chars at offsets `pos_d` and `pos_d + 1` (read
   via `ecx + 2` and `ecx + 3` at `0x448f4e`/`0x448f53`). `DESER` writes `byte [ctx+0x24d]` with
   `val8` of this group unconditionally (`0x448f63` SDK) before testing it with
   `test edx, edx; jle` (`0x448f6c`/`0x448f6e`).
5. GOSUB frames — `20` chars (`10` groups) per frame starting at offset `pos_d + 2 + 20*i`,
   `max(0, int8(D_byte))` frames (`cmp edx, ebx; jl` with `ebx = movsx byte [ctx+0x24d]`
   reloaded each iteration at `0x44908f` SDK, loop test `cmp edx, ebx` / `jl 0x448f7d` at
   `0x4490a1`/`0x4490a3` SDK). Each frame's 20 characters at frame-relative
   character positions `0`…`19` contain:
   - `chars 0..1` (`1` group): `if_snap` byte `ctx[0x24e + i]` (write `0x448f9c` SDK);
   - `chars 2..3` (`1` group): `loop_snap` byte `ctx[0x28e + i]` (write `0x448fbe` SDK);
   - `chars 4..11` (`4` groups, `u32`): `ret_pc` `ctx[0x2d0 + 4*i]` (`u32` write `0x44903f`
     SDK);
   - `chars 12..19` (`4` groups): `ret_script` — on serialize, `SER` zero-extends the `u16` word
     `ctx[0x3d0 + 2*i]` (`movzx ebp, word [...]` at `0x44aafd` SDK) and encodes it as 4 groups
     (so real `SER` output always has `'aaaa'` in `chars 12..15` and the two groups of the `u16`
     in `chars 16..19`); on deserialize, `DESER` reads **only `chars 16..19`** (`[ecx + ebp + 0x10]`…`[+0x13]`
     at `0x449046`–`0x449077`) into `si` and stores `word [ctx + 0x3d0 + 2*i]` at `0x449087`.
     With `e[0]`…`e[3]` equal to the four character bytes at `chars 16`, `17`, `18`, `19`, the
     exact stored 16-bit value is
     `val16 = ((d[0] << 12) + ((d[1] & 0xFF) << 8) + (sx8(d[2]) << 4) + sx8(d[3])) & 0xFFFF`
     (where `d[i] = e[i] - 0x61`) (machine code uses `dec edx` on `e[0]` then `shl 12`,
     equivalent modulo `2^16` because `0x60 << 12` is a multiple of `2^16` — verified on full
     `DESER` with 2,000 random quads, 0 mismatches on both builds). `DESER`
     **never reads `chars 12..15` of `ret_script`** (verified by filling `chars 12..15` with
     `'pppp'`: restored `ret_script` values were still exactly `0x1234`, `0xBEEF`, `0x00FF`,
     `0xABCD`).

   Within each iteration `i`, the four writes execute in order: `if_snap` (`0x448f9c`) →
   `loop_snap` (`0x448fbe`) → `ret_pc` (`0x44903f`) → `ret_script` (`0x449087`) on SDK (game
   twins in order: `0x44a13c` → `0x44a15e` → `0x44a1df` → `0x44a227`). `DESER`
   **does not write `+0x450` directly on any path** (no store with displacement `+0x450` in the
   complete `DESER` CFG, and a `+0x450`…`+0x54F` region pre-filled with `0xDEADBEEF` remained
   byte-identical after a clean `D_byte = 4` round-trip on both builds); `+0x450` bytes change
   only indirectly when an overlapping `ret_pc` or `ret_script` write reaches them (see overlap
   rules below).
6. `loop_depth` (`ctx+0x550`) — `2` chars (`1` group) at offsets
   `pos_d + 2 + 20*max(0, int8(D_byte))` and `+1` (`loop_pos`), decoded via `val8` and
   `movsx edx, dl` (`0x4490ba` and store `byte [ebx+0x550]` at `0x4490c4` on SDK; game
   `0x44a25a`/`0x44a264`, tested with `test edx, edx` at `0x4490cd`).
7. `LOOP` frames — `34` chars (`17` groups) per frame starting at offset
   `loop_pos + 2 + 34*i`, `max(0, int8(loop_byte))` frames. Each frame's 17 groups map
   to:
   - group `0` (`chars 0..1`): `if_snap` `ctx[0x551 + i]` (`1` byte);
   - groups `1`…`4` (`chars 2..9`): `body_pc` `+0x594 + 4*i` (`u32`, `4` groups);
   - groups `5`…`8` (`chars 10..17`): `exit_pc` `+0x694 + 4*i` (`u32`, `4` groups);
   - groups `9`…`12` (`chars 18..25`): `counter` low 32 bits from `+0x798 + 8*i` (high 32 bits
     of the `i64` are **discarded** by `SER`, which reads only `dword [+0x798 + 8*i]` at
     `0x44ad99` SDK); `DESER` reconstructs `eax`, executes **`cdq` (`0x44927b` SDK)** and stores
     low dword `eax` (`+0x798 + 8*i`) and high dword `edx` (`+0x79c + 8*i`) at `0x44928a`/`0x449291`,
     so the resulting `i64` equals `sign_extend_i32(decoded_u32_low32)`;
   - groups `13`…`16` (`chars 26..33`): `limit` low 32 bits from `+0x998 + 8*i` (high 32 bits
     discarded on `SER`; `DESER` `cdq` at `0x44930b` SDK stores `+0x998`/`+0x99c` at `0x449315`/`0x44931c`).

   Nonzero probe results (identical on SDK and game): `counter = 0x1122334455667788` →
   serialized low 32 `0x55667788` → restored `i64` `0x0000000055667788`; `counter = -5` → low 32
   `0xFFFFFFFB` → restored `i64` `-5`; `limit = 0x8000000000000000` (low 32 = `0`) → restored
   `limit = 0`; `limit = 0x7FFFFFFF` → restored `0x7FFFFFFF`.
8. Trailing state — `26` encoded characters plus `L` raw unencoded bytes starting at
   `tail_base = loop_pos + 2 + 34*max(0, int8(loop_byte))` (for the `269`-byte probe
   `tail_base` is `218` and raw path starts at `218 + 26 = 244`). `ecx` equals `tail_base`
   throughout item 8; fields read `ecx`-relative offsets `0..1`, `2..9`, `0xa..0x11`,
   `0x12..0x19` (`0x449344`–`0x4494ca`):
   - `ctx+0xb98` (`1` group = `2` chars at `tail_base`…`tail_base+1`): byte `ctx+0xb98` (probe
     `0x55` round-tripped; store `0x44935c` SDK);
   - `ctx+0x7ffc` (`4` groups = `8` chars at `tail_base+2`…`tail_base+9`): `u32` at `ctx+0x7ffc`
     (probe `0xA1B2C3D4` round-tripped; store `0x4493dc` SDK);
   - `ctx->pc` (`4` groups = `8` chars at `tail_base+10`…`tail_base+17`): `u32` at `ctx+0x8010`
     (probe `0x01020305` round-tripped; store `0x44945c` SDK);
   - script-path byte length `L` (`4` groups = `8` chars at `tail_base+18`…`tail_base+25`):
     decoded via the `u32` formula above into `esi`, then clamped by
     **`cmp esi, 0x106; jle` (`0x4494da`/`0x4494e0` SDK; `0x44a67a`/`0x44a680` game — signed `jle`)**,
     replacing `esi` with `0x106` (`262`) only when `signed32(esi) > 262` (`0x4494e2`/`0x44a682`);
   - raw path bytes: `memcpy` via slot `[0x5B348C]`/`[0x5B448C]` with arguments
     `(dst = esp, src = ebp + tail_base + 0x1a, n = esi)` (`lea edx, [esp]`,
     `lea ecx, [ebp + ecx + 0x1a]`, `push esi`/`push ecx`/`push edx`, `call [0x5B348C]` at
     `0x4494e4`–`0x4494f1` SDK / `0x44a684`–`0x44a691` game; `ebp + tail_base + 0x1a` is exactly
     the first raw path byte), then NUL terminator store `mov byte ptr [esp + esi], 0` (`0x4494fc`
     SDK / `0x44a69c` game), then case-insensitive comparison via `call 0x45f2c0` at `0x44951c`
     (push operands at `0x449518`/`0x449519`; game comparator `0x4616a0`) (`_stricmp` semantics
     folding `'A'`…`'Z'`, returns `0` on equality) against manifest names `MAN_TAB[i]` (`[0x7e05d0]`/`[0x7e4580]`,
     count `[0x7e04f0]`/`[0x7e44a0]`).

### `DESER` short-input and malformed-input boundaries (`[U]` both builds)

- **No length parameter; NUL does not stop fixed-field reads:** `DESER` advances its cursor by
  fixed offsets computed from the decoded depths, never checking for a NUL terminator. In
  Unicorn with mapped pages `[0x5000000, 0x5002000)` and an unmapped guard page at `0x5002000`:
  - An 8-byte magic `01 02 03 04 05 06 07 08` placed at `[guard − 8, guard)` faulted with
    `UC_ERR_READ_UNMAPPED` reading address `guard + 1` (`0x5002001`) at `0x448dbd` (SDK) /
    `0x449f5d` (game) — `movzx edi, byte ptr [ebp + 9]`, the second character of the `if_depth`
    pair at offsets `8` and `9` (offset `8` itself is at `guard` in that layout and would also
    fault).
  - With the 8-byte magic followed by NUL at `guard − 1` (bytes `[guard − 9, guard)`), the same
    instruction `0x448dbd` / `0x449f5d` faulted reading `guard` (`0x5002000`), the byte
    immediately past the NUL.
  - With magic + `'aa'` (`if_depth = 0`) + NUL at `guard − 1` (11 bytes ending at `guard`),
    reading the second character of the `+0x24c` group faulted at `0x448f30` (SDK) / `0x44a0d0`
    (game) reading `guard` (`0x5002000`): for `if_depth = 0`, `ecx` is `10`, so `+0x24c` is read
    at `[ebp + 10]` and `[ebp + 11]`, where `ebp + 11 = guard`.

  Truncated strings crossing into unmapped pages therefore read out of bounds and fault rather
  than returning an error code, and an embedded NUL does not terminate those reads.
- **Negative `L` bypasses the signed clamp and reaches both `memcpy` and `[esp + esi] = 0`:**
  any decoded `L` in `0x80000000`…`0xFFFFFFFF` is negative as `int32` and passes `jle`
  unchanged. These values are encodable using only valid `'a'`…`'p'` characters (e.g.
  `0xFFFFFFFF` from eight `'p'`s). With `memcpy` hooked at its entry to record its three stack
  arguments (and copy only the first 16 bytes into `dst` so the emulator does not run off a page
  during the probe), Unicorn recorded `n = 0xFFFFFFFF` (`4294967295` as `u32` `size_t`) for
  `L = 0xFFFFFFFF` and `n = 0x80000000` for `L = 0x80000000` (in unbounded real execution
  `memcpy` with that `n` runs off mapped pages and faults). Execution then reaches
  `mov byte ptr [esp + esi], 0` (`0x4494fc` SDK / `0x44a69c` game): for `L = 0x80000000` (`esi = -2147483648`)
  Unicorn faulted with `UC_ERR_WRITE_UNMAPPED` writing to `esp − 0x80000000`, while for
  `L = 0xFFFFFFFF` (`esi = -1`) Unicorn wrote byte `0` to the exact address `memcpy_dst − 1` (`esp − 1`
  in the active stack frame, hook-verified address `0x90FFEDF` when `dst = 0x90FFEE0`),
  corrupting one stack byte below `dst` before the manifest search runs (results from there
  depend on the clobbered stack contents, not a clean stable return value). Positive `L = 263` (`0x107`)
  and boundary `L = 262` (`0x106`) both produced `memcpy` `n = 262` with no fault.

### Minimal reproducible Unicorn recipe (both builds)

- Map PE sections at their `ImageBase` virtual addresses and reserve scratch memory outside the
  image (we used `ctx` buffers at `0x1040000`, string buffers at `0x1080000`, and stack
  `[0x9000000, 0x9020000)` with `esp` set to `0x90F0000` and `[esp] = RET_MAGIC` where
  `emu_start(entry, RET_MAGIC)` stops after `ret`).
- Fill the four runtime CRT slots `0x5B3480`…`0x5B348C` (SDK) / `0x5B4480`…`0x5B448C` (game)
  with `zerofill`, `memset`, `fill32`, `memcpy` addresses from
  `reverse/scripts/check_game_addresses.py` (verified values: SDK `0x403184`, `0x401A88`,
  `0x4019A0`, `0x401780`; game `0x403228`, `0x401A88`, `0x4019A0`, `0x401780` — `SER`/`DESER`
  use the `memcpy` slot at `+0xC`, which is cdecl with caller `add esp, 0xc` cleanup after the
  call). These slots hold `0` in the on-disk `.data` image.
- For `DESER` success paths populate the script manifest array pointer at `[0x7e05d0]`/`[0x7e4580]`
  and count at `[0x7e04f0]`/`[0x7e44a0]`; for error formatter paths also set `[0x7e04e0]`/`[0x7e4490]`
  (script info struct with string pointers at `+0x74`/`+0x134`/`+0x138`) and readable
  `ctx+0x8024` line-table and in-range `ctx+0x8028` script id. Stub modal dialog `0x457ac4`/`0x459c74`
  with a plain `ret` (pops return address only; `eax` is input message pointer) to skip GUI
  calls while keeping real stop-byte writes.
- Call `SER` (`0x44a77c`/`0x44bad0`) with `eax = output_buf`, `edx = donor_ctx` (custom register
  convention, no stack args, `ret` pops return address only). Call `DESER` (`0x448d80`/`0x449f20`)
  with `eax = input_string_ptr`, `edx = dest_ctx` (same plain `ret` convention).
- Crafting a minimal string directly without `SER`: emit raw magic `01 02 03 04 05 06 07 08`,
  `enc2(if_b)` (`'aa'` for `if_depth = 0`), `enc2(b24c)` (`'aa'` for `+0x24c = 0`),
  `enc2(D_byte)`, then `k` GOSUB frame blocks where `k = D_byte` for `0 ≤ D_byte ≤ 127` and
  `k = 0` for `128 ≤ D_byte ≤ 255` (negative `int8(D_byte)` skips the frame loop, so emitting
  `0` frames keeps `loop_depth` aligned), then `'aa'` (`loop_depth = 0`), then `13` tail groups
  = `enc2(b98) + enc_u32_be(v7ffc) + enc_u32_be(pc) + enc_u32_be(L)` (`1 + 4 + 4 + 4 = 13`
  groups = `26` characters; combined with the `loop_depth` group that is `28` characters after
  the last GOSUB frame before the raw name bytes), and finally `L` raw script-name bytes (plus a
  NUL after them). Here `enc2(b) = chr(0x61 + ((b >> 4) & 0xF)) + chr(0x61 + (b & 0xF))`,
  `enc_u32_be(v)` is `enc2` of bytes
  `(v >> 24) & 0xFF, (v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF`, and each 20-char GOSUB frame
  block is
  `enc2(if_snap[i]) + enc2(loop_snap[i]) + enc_u32_be(ret_pc[i]) + enc_u32_be(ret_script_u16[i])`
  (the `u16` is zero-extended to `u32` so its first two groups are `'aaaa'`, matching `SER`
  output and putting the `u16` groups at `chars 16..19` where `DESER` reads them). Verified with
  this exact construction on `D_byte` = `0, 1, 63, 64, 65, 100, 127, 128, 255` on both builds
  with `N = 'data\script\eris\test.yst'` (`L = 25`) as well as `N = 'test.yst'` (`L = 8`, `L`
  field `'aaaaaaai'`).

### GOSUB frame-array geometry and `DESER` overlap order (`[S, U]` both builds)

The four GOSUB arrays written by `DESER` and by `GOSUB` step (5) have these exact 64-slot spans
and boundaries (`line` at `+0x450` is written by `GOSUB` step (5) but never directly by `DESER`):

| Array | Element type & width | Start offset | Last byte of slot `i` (`0`…`63`) | End of 64 valid slots | First index `i` touching padding (if any) | First index `i` reaching next array |
| --- | --- | --- | --- | --- | --- | --- |
| `if_snap` | `u8` | `+0x24e` | `+0x24e + i` (`+0x28d` at `i=63`) | `+0x24e`…`+0x28d` | none (adjacent to `loop_snap`, no gap) | `i = 64` writes `+0x28e` = `loop_snap[0]` |
| `loop_snap` | `u8` | `+0x28e` | `+0x28e + i` (`+0x2cd` at `i=63`) | `+0x28e`…`+0x2cd` | **`i = 64` writes `+0x2ce`**, `i = 65` writes `+0x2cf` (the 2 alignment-padding bytes between `u8[64]` and 4-aligned `u32` array `ret_pc`) | **`i = 66` writes `+0x2d0`** = byte 0 of `ret_pc[0]` |
| `ret_pc` | `u32` (4 bytes) | `+0x2d0` | `+0x2d0 + 4*i + 3` (`+0x3cf` at `i=63`) | `+0x2d0`…`+0x3cf` | none (`+0x3d0` is 4-byte aligned, no gap) | **`i = 64` writes `+0x3d0`…`+0x3d3`** = both `u16` words `ret_script[0]` and `ret_script[1]` (requires `D_byte ≥ 65` in `DESER` so the loop reaches `i = 64`); `i = 96` (`0x2d0 + 4*96 = 0x450`) writes `line[0]` (`+0x450`…`+0x453`) |
| `ret_script` | `u16` (2 bytes) | `+0x3d0` | `+0x3d0 + 2*i + 1` (`+0x44f` at `i=63`) | `+0x3d0`…`+0x44f` | none (`+0x450` is 4-byte aligned, no gap) | **`i = 64` writes `+0x450`…`+0x451`** = low 16 bits of `line[0]` (requires `D_byte ≥ 65`); `i = 96` writes `+0x510`…`+0x511` inside `line` |

Because every iteration `i` writes `if_snap[i]` → `loop_snap[i]` → `ret_pc[i]` → `ret_script[i]`
in that fixed order and `i` increases `0, 1, 2, …`, an address touched by multiple stores ends
up with the value written by the **last** store that reaches it. Two verified consequences:

- **`D_byte = 100` write-hook trace of `ctx+0x2d0` (`[U]` both builds):** recording every memory
  write to `[ctx + 0x2d0 … ctx + 0x2d3]` with distinct `loop_snap[i] = 0xA0 + (i mod 32)` and
  `ret_pc[i] = 0xDEAD0000 + i` recorded **5 writes** in this exact order:

  1. `i = 0`, EIP `0x44903f` (SDK) / `0x44a1df` (game) `ret_pc` store
     `mov dword ptr [edx + ebx*4 + 0x2d0], edi`: writes `ret_pc[0]` (`0xDEAD0000` in probe) to
     `ctx+0x2d0` (4-byte write);
  2. `i = 66`, EIP `0x448fbe` (SDK) / `0x44a15e` (game) `loop_snap` store
     `mov byte ptr [edx + ebx + 0x28e], al`: writes `loop_snap[66]` to byte at `ctx+0x2d0` (`1`
     byte);
  3. `i = 67`, same EIP: writes `loop_snap[67]` to `ctx+0x2d1`;
  4. `i = 68`, same EIP: writes `loop_snap[68]` to `ctx+0x2d2`;
  5. `i = 69`, same EIP: writes `loop_snap[69]` to `ctx+0x2d3`.

  `ret_pc[0]` is never rewritten later by a `ret_pc` store (only `i = 0` targets `+0x2d0`), and
  at `D = 100` the `ret_script` stores (`+0x3d0` at `i = 0` up to `+0x496`…`+0x497` at `i = 99`)
  never touch `+0x2d0`…`+0x2d3`. The final dword at `ctx+0x2d0` is therefore `loop_snap[66..69]`
  in little-endian byte order (`A2, A3, A4, A5` → `0xA5A4A3A2`, matching the final memory read
  on both builds). When `loop_snap[66..69]` are `0` (as in an all-zero donor template), those
  four byte stores overwrite `ret_pc[0]` with `0` — explaining why an all-zero template produced
  `ret_pc[0] == 0`.

- **`D_byte = 64` vs `D_byte = 65` overlap boundary (`[U]` both builds):** with
  `ret_pc[i] = 0xDEAD0000 + i`, `ret_script[i]` varying per frame, and `line[0]` preset to
  `0xDEADBEEF`:
  - At `D_byte = 64` the loop runs `i = 0`…`63` only: with `ret_script[i] = 0x1234 + i` the
    dword at `+0x3d0` was `0x12351234` (`ret_script[0]` and `ret_script[1]` written by `i = 0`
    and `i = 1`, **not** overwritten by any `ret_pc`), and `line[0]` stayed `0xDEADBEEF` (`ret_script[63]`
    writes `+0x44e`…`+0x44f`, stopping before `+0x450`).
  - At `D_byte = 65` the loop also runs `i = 64`: `ret_pc[64]` writes `0xDEAD0040` over `+0x3d0`…`+0x3d3`,
    overwriting `ret_script[0]` and `ret_script[1]` (nothing later in the loop writes back to
    `+0x3d0`). And `ret_script[64]` writes its `u16` value (e.g. `0x1234`) into `+0x450`…`+0x451`,
    turning `line[0]` from `0xDEADBEEF` into `0xDEAD1234`. Inside iteration `i = 64` the store
    order is `if_snap` → `loop_snap` → `ret_pc[64]` → `ret_script[64]`, and `ret_pc[64]` (`+0x3d0`)
    and `ret_script[64]` (`+0x450`) target disjoint addresses.

### Downstream `GOSUB` behavior for `pre_D` produced by `DESER` / `TASK` (`[U]` both builds, identical results)

| `pre_D` in `ctx+0x24d` (byte value) | `DESER`/`TASK` writes on producing it | Subsequent `GOSUB` result (step 2 depth check, parameter fill, frame push) |
| --- | --- | --- |
| `0`…`62` | `int8` ≥ 0 so `DESER` runs `D_byte` frame iterations (`0`…`62`); `ctx+0x24d = D_byte` | Passes depth `je`; parameter fill uses signed `D_new = pre_D + 1` (`1`…`63`); step (5) writes frame index `ebp = pre_D` (`0`…`62` within 64-slot arrays) and increments `ctx+0x24d` to `pre_D + 1` (`1`…`63`); returns `0` on label match (`gosub_no_params` and `gosub_typed_params` vectors `[U]`) |
| `63` | `63` frame iterations; `ctx+0x24d = 63` | Stopped at step (2) by `pre_D + 1 == 64` (`je 0x43e206` SDK at `0x43ddf6` / `je 0x43eee2` game at `0x43ead2`, from `movsx` signed `pre_D` at `0x43dde9`); reports `101600` (`0x18ce0`), returns `-1`, **zero `ctx` writes** (`ctx+0x24d` stays `63`, `ctx->pc` unchanged) |
| `64` | `64` iterations (indices `0`…`63` fill each 64-slot array exactly without intra-GOSUB overlap); `ctx+0x24d = 64` | Passes depth `je` (`65 != 64`); parameter slots written with signed `D_new = 65`; step (5) pushes at `ebp = 64` in order: `ret_pc` u32 (`[0x7e04d8]+1`) to `+0x3d0` (`0x43e0e8` writes `0x101` over `ret_script[0..1]`), `ret_script` u16 (`word [ctx+0x8028]`) to `+0x450` (`0x43e0fc`), `line` u32 (`[ctx+0x8024][[0x7e04d8]]`) to `+0x550` (`0x43e119` — overwrites `loop_depth` byte `ctx+0x550` with `line & 0xFF`, verified `4` → `123` when line was `123`), `if_snap` (`byte [ctx+0xa]`) to `+0x28e` (`0x43e129`, `loop_snap[0]` becomes `3` in probe), `loop_snap` to `+0x2ce` (`0x43e13d` — its source byte is loaded from `[ctx+0x550]` at `0x43e136` **after** the `line` store, so it reads the just-written `line & 0xFF` = `123`, not the old `loop_depth` `4`, verified by read hook), then `inc byte [ctx+0x24d]` → `65` (`0x43e14a`); `ctx[0x550]` low byte ends at `123` and returns `0` on label match (`[U]` exact store/read trace identical on both builds) |
| `65`…`127` | `D_byte` frame iterations (`int8` = `65`…`127`), so `ctx` already holds an overlapping GOSUB stack | Passes depth `je`; parameter fill uses signed `D_new = pre_D + 1` (`66`…`128`); step (5) writes frame index `ebp = pre_D` (`65`…`127`) — `ret_pc` at `+0x2d0 + 4*pre_D` (`+0x3d4` for `65` up to `+0x4cc` for `127`, crossing into `line` at `pre_D = 96` `0x450`), `line` at `+0x450 + 4*pre_D` (reaching `+0x64c` at `pre_D = 127`), `if_snap` at `+0x24e + pre_D` (reaching `+0x2cd` at `pre_D = 127` inside `loop_snap`), `loop_snap` at `+0x28e + pre_D` (reaching `+0x30d` at `pre_D = 127` inside `ret_pc`), then `inc byte [ctx+0x24d]` → `pre_D + 1` (`66`…`128`); returns `0` on label match |
| `128`…`255` | **`0`** frame iterations (`int8` negative → `test edx, edx; jle`); `ctx+0x24d` still receives raw byte `128`…`255` | Passes depth `je` (`pre_D` read with `movsx` so `pre_D` signed is `-128`…`-1`, `pre_D + 1` is `-127`…`0` ≠ `64`); parameter fill writes parameter/flag slots using signed `pre_D` (negative offsets — formulas in §2.1 give e.g. `PINT` `pos=1` offset `+0xba0 + 88*(pre_D+1) + 8` = `ctx − 0x2000` at byte value `128` and `ctx + 0xba8` at byte value `255`); step (5) frame index `ebp` is **signed `pre_D`** (`-128`…`-1`, re-read with `movsx` at `0x43e0db` SDK / `0x43edb7` game), so frame stores go to negative-offset addresses: `ret_pc` at `+0x2d0 + 4*ebp` (`+0xd0` for byte `128`, `+0x2cc` for byte `255`), `if_snap` at `+0x24e + ebp` (for byte `255`, `ebp = -1` → `+0x24d` **overwrites `ctx+0x24d` itself with `byte [ctx+0xa]` `if_depth`**, `0x43e129`), `loop_snap` at `+0x28e + ebp` (`+0x28d` for byte `255`). The subsequent `inc byte [ctx+0x24d]` (`0x43e14a`) then increments that overwritten byte (measured with `if_depth = 3` and byte `pre_D = 255`: final `ctx+0x24d` = `4`, not `0` — `[U]` verified with write-hook listing every write to `+0x24d`); returns `0` on label match |

`GOSUB` parameter-slot destination-offset formulas and store order at non-`63` `pre_D` were
verified by tracing every parameter store EIP and write address on real handler machine code
over all 255 non-`63` `pre_D` values × `pos` `1`…`10` (2,550 `(pre_D, pos)` pairs per scenario
per build) in supplied-group scenarios (`PINT`-only, `PFLT`-only, `PSTR`-only) plus tail-only
clearing via `argc == 1 && kw_table[0] != 0` (12,750 TAIL stores per build) and randomized
`kw_table` index values: **all four destination-offset formulas in §2.1** (`+0xba0 + 88*D_new + 8*pos`,
`+0x21a0 + 88*D_new + 8*pos`, `+0x37a0 + 44*D_new + 4*pos`, and present flag
`+0x7a7c + 11*D_new + pos`, with signed `D_new = int8(pre_D) + 1`)
**had 0 mismatches on both builds**, and destination offsets depend only on `pos` (loop variable
`ebp`), not on the `kw_table` value (which supplies the argument-array index). At `pre_D = 63`
those slots are never touched because the handler returns at step (2) before step (3). At
negative or overlapping `D_new` values, final memory at a given `ctx` address is determined by
write order across all executed stores (main-pass stores in `pos` order `1`…`k` followed by
tail-clearing stores for `pos = k+1`…`10`, or tail-only clearing of `1`…`10` on the
`argc == 1 && kw_table[0] != 0` branch), not by the offset formula of one slot in isolation.

`GO` (`0x43dc28` SDK / `0x43e904` game) also reads the GOSUB depth for its label-depth
adjustment (`movsx edi, byte [ebp+0x24d]` at `0x43dcaf` SDK / `0x43e98b` game and `movzx` array
loads from `+0x24d + g` and `+0x28d + g` at `0x43dcba`/`0x43dcca` SDK and `0x43e996`/`0x43e9a6`
game per §6.1); when `ctx+0x24d` is outside `0`…`63` these reads themselves address beyond the
64-entry snapshot arrays before the `>= 64` depth check.

### Corpus usage (`[C]` via YSTB parse, real decoder, and handler runs)

`SCRIPTPOS` (`kw = 35` of `TASK`, `kw = 19` of `TASKINFO`) occurs at exactly **4** compiled
sites in the 588 Euphoria script bodies. In all 4 sites `ID` (`kw` index `0`, string `flag = 1`)
references variable slot **`1059`** (`tag 72` payload bytes `24 23 04` → `scope = 0x24`,
`slot u16 LE` `0x0423` = `1059`, mapped scope `[0x793172]` = `0` since `0x24` is neither `0x60`
nor `0x23` per §15.3) as its task selector, and the 4 sites carry different `SCRIPTPOS`
sources/targets, verified by feeding each instruction's exact compiled 12-byte window records
into the real engine decoder under Unicorn (`ret al = 0`, `errors = []` on both SDK and game,
producing identical `kw_table` and `lvalue_a` values below; `lvalue_b` was `0` at these
positions in all four runs):

| Site (`script_no` and `.yst` path verified in `yst_list.ybn` per §3.3) | `pc` / line (`L`) | Command and exact windows `(kw_index, vtype, raw packet hex)` | Real decoder output (`kw_table` `(kw → pos)` and `lvalue_a` `(pos → slot)`) | Data role in this instruction |
| --- | --- | --- | --- | --- |
| `yst00017` (`data\script\eris\es_saveload.yst`) | `pc=440` / `L763` | `TASK`: `(0, 3, 480300242304)` (`ID`), `(35, 3, 480300247108)` (`SCRIPTPOS`) | `kw_table`: `(0 → 1, 35 → 2)`; `lvalue_a`: `(1 → 1059, 2 → 2161)` | Reads `ID` string from slot **`1059`** (`arg_str[1]`) and `SCRIPTPOS` snapshot string from variable slot **`2161`** (`0x0871`, `arg_str[2]` via payload `24 71 08`) — `SCRIPTPOS` does **not** read slot `1059` |
| `yst00018` (`data\script\eris\es_scenario.yst`) | `pc=377` / `L1133` | `TASKINFO`: `(0, 3, 480300242304)` (`ID`), `(19, 1, 42010001)` (`SCRIPTPOS` = `i8(1)`), `(1, 3, 480300242404)` (`LET`) | `kw_table`: `(0 → 1, 1 → 3, 19 → 2)`; `lvalue_a`: `(1 → 1059, 2 → 1059, 3 → 1060)` (`pos 3` is `LET` position `let_pos = kw_table[1] = 3`) | Writes serialized snapshot of task `ID` (slot `1059` string) into string variable slot **`lvalue_a[3] = 1060`** |
| `yst00019` (`data\script\eris\es_scenarioflow.yst`) | `pc=7` / `L31` | `TASKINFO`: `(0, 3, 480300242304)` (`ID`), `(19, 1, 42010001)` (`SCRIPTPOS` = `i8(1)`), `(1, 3, 480300242804)` (`LET`) | `kw_table`: `(0 → 1, 1 → 3, 19 → 2)`; `lvalue_a`: `(1 → 1059, 2 → 1059, 3 → 1064)` | Writes serialized snapshot of task `ID` (slot `1059`) into string variable slot **`lvalue_a[3] = 1064`** (`0x0428`, payload `24 28 04`) |
| `yst00018` (`es_scenario.yst`) | `pc=456` / `L1315` | `TASK`: `(0, 3, 480300242304)` (`ID`), `(35, 3, 480300242804)` (`SCRIPTPOS`) | `kw_table`: `(0 → 1, 35 → 2)`; `lvalue_a`: `(1 → 1059, 2 → 1064)` | Reads `ID` string from slot **`1059`** and `SCRIPTPOS` snapshot string from variable slot **`1064`** (`0x0428`) — the **same slot `1064`** written by `TASKINFO` at `es_scenarioflow.yst` `pc=7` |

Verified per-site producer/consumer facts (no unproven 1-to-1 pairing assumed between different
slots):

- **Direct snapshot link on `1064`:** `es_scenarioflow.yst` `pc=7` (`TASKINFO ... LET=slot1064`)
  writes the serialized snapshot to slot **`1064`** via `LET`, and `es_scenario.yst` `pc=456` (`TASK`
  with `SCRIPTPOS` = slot `1064`) reads `SCRIPTPOS` from slot **`1064`**. Both read (never
  write) `ID` from slot `1059`.
- **Slot `2161` and slot `1060` at `es_saveload.yst` (`yst00017`) are distinct variables with separate sources:**
  across all script bodies in the unpacked corpus scripts, the exact 6-byte `tag 72` reference
  `480300247108` to slot `2161` appears at exactly four instructions, all in `yst00017.ybn`:
  - `pc=374` (`L608`, `STR`): windows `(kw=0 SET, 480300247108)` and `(kw=0 SET, 4d02002222)`
    initialize slot `2161` to the empty string `""`;
  - `pc=409` (`L710`, `LOAD`): windows `FILE=480300247408` (slot `1140`), `DNO=4201000b` (`11`),
    `LET=480300247108` (slot `2161`) pass slot `2161` as `LOAD`'s `LET` target;
  - `pc=440` (`L763`, `TASK`): reads `2161` as the `SCRIPTPOS` string input (`arg_str[2]`);
  - `pc=441` (`L764`, `LET`, handler `0x43ed98` SDK): windows `(kw=0, 480300242404)` (slot
    `1060`) and `(kw=0, 480300247108)` (slot `2161`) decode to `kw_table[0] = 2` and `lvalue_a`
    `(1 → 1060, 2 → 2161)`. Executing the real `LET` handler on these two windows with slot
    `1060` initialized to `"AAA"` and slot `2161` to `"BBB"` left `2161 = "BBB"` and set
    **`1060 = "BBB"`** (and reversing window order set `2161` to `1060`'s prior value): `LET`
    assigns from its **second** window into its **first** window. Thus `pc=441` copies `2161`
    into `1060` immediately **after** `pc=440` consumed `2161`; `2161` is **not** filled from
    `1060` by that `LET`, and no claim is made here that `TASKINFO` at `es_scenario.yst`
    `pc=377` (which writes `1060`) is the producer of the string read from `2161` at `pc=440`.
- `SER` applies no clamp to `ctx+0x24d`, so a snapshot of a task whose `ctx+0x24d` already held
  `64`…`255` would serialize that byte verbatim. This section does not assert what `D_byte`
  values occur in ordinary unmodified corpus gameplay snapshots.

Cross-oracle Wine runs of this serializer pair and `GOSUB` depth boundaries are in
[`§17.8`](22-wine-cross-oracle.md#178-wine-in-docker-w1-w2-real-dialogboxparama-and-image-audit-s-u); Z3 proofs of
the `val8`/`u32`/`u16`/EA formulas and the mutation-audit results for
`SER`, `DESER`, `GOSUB`, and `decoder_range` are in
[`§17.9`](23-smt-mutation-and-verification-bounds.md#179-smt-proofs-mutation-audit-independent-oracle-coverage-and-binding-audits-s-u).

---

← Previous: [19 — SCRIPTPOS Scope & Paths](19-scriptpos-serializer.md)  
[Index](../RE-EUPHORIA.md) · Next: [21 — Reproduction & Evidence](21-reproduction-setup-and-evidence.md) →
