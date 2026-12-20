# Command Slots, Handler Tables, and Keyword Schema (Volume 03)

The five index spaces, startup handler-table initialization, the complete 104-row dual command/handler table,
`YSCD` vs `ysc.ybn` layout, and keyword flags/kinds.

← Previous: [02 — Data Structures & Containers](02-data-structures-and-containers.md)  
[Index](../RE-EUPHORIA.md) · Next: [04 — Argument Decoder](04-argument-decoding.md) →

## Contents

- [§3 Command slots, handler tables, and containers](#3-command-slots-handler-tables-and-containers-s-u-c)
- [§3.1 Complete dual command and handler table (slots 0–103)](#31-complete-dual-command-and-handler-table-slots-0103-s)
- [§3.2 Keyword indices, flag vs kind, and schema differences](#32-keyword-indices-flag-vs-kind-and-schema-differences-s-u-c)

## 3. Command slots, handler tables, and containers [S, U, C]

Three index spaces must be distinguished:

1. **Command slot `cmd`**: 0-based index in the runtime schema (`ysbin/ysc.ybn` — the file actually
   loaded by `yu-ris.exe` at `0x4544bc` and by `euphoriaHD.exe` via its schema loader `0x455d88`). Both
   schemas list `CDDA` at `0`, `CG` at `1`, `CGACT` at `2`, `SYSTEM` at `76`. The SDK runtime schema follows the **103**
   command records of `YSCD` in order (`count u32` in `YSCD`
   is `103` at `+8`; `YSCom.exe` `YSCM` exporter writes `103` unconditionally at `0x402549` and loops
   `0..102` at `0x402560`–`0x402638`; SDK loader `0x4544ac` reads `count` records sequentially from
   file offset `0x10` with `pos` advancing past NUL and `3` bytes per keyword, with no slot-skipping
   branch — `0x45451d`–`0x4545d4`; SDK handler table `0x788ba0` is pre-filled with default handler for
   exactly `0x19c/4 = 103` slots `0..102` at `0x454614`–`0x454626`). Thus SDK command slots `0..102` are:
   `CDDA` `0`, `CG` `1`, `SYSTEM` `76`, `TASK` `77`, `WINDOW` `87`, `WINDOWEND` `88`, `WINDOWINFO` `89`,
   `WORD` `90`, `_` `94`, `_IFDEF` `95`, `_IFNDEF` `96`, `_IFEND` `97`, **`);` `98`** (compiler
   placeholder record), `SYSTEMMODE` `99`, `COMPILEMODE` `100`, `RELEASEMODE` `101`, `PROJECTFOLDER`
   `102`. Game `ysc.ybn` has **104** records: starting from the 103-entry SDK list, deleting the entry
   `");"` (index 98), inserting `SYSTEMINFO` at index **77**, and inserting `PRODUCT` at index **99**
   reproduces the entire game `ysc.ybn` command-name list **verbatim (104/104 match, verified)**. For
   every shared command name, its game slot is `s` for SDK slot `s ≤ 76` and `s + 1` for SDK slot
   `s ≥ 77` (`0..76` → `0..76`; `77..97` (`TASK`..`_IFEND`) → `78..98`; SDK `99..102` (`SYSTEMMODE`..`PROJECTFOLDER`)
   → game `100..103`). `game_map.game_command(c)` in `reverse/scripts/game_map.py` implements
   `c + 1` for `c >= 77` (`INSERTED_COMMANDS = (77,)`), which is exact for all shared SDK runtime slots
   (`0..97` and `99..102`); it maps numeric SDK slot `98` to numeric game slot `99` (where `");"` has no
   counterpart and game `PRODUCT` sits). SDK's install directory ships `YSCom.ycd` for the converter;
   `yu-ris.exe` opens `ysbin\ysc.ybn` at runtime (`0x4544bc`). `YSTB` bytecode `opcode` byte is this command slot (`[S]`
   verified by loader
   prebinding `arr1[pc] = table[A[pc].opcode]` in Unicorn on both builds with 0 mismatches across 3,586
   instructions, and by handler `mov eax, cmd` prologues). Port `decode.rs` resolves `opcode` via
   `YscmTable` built from game `ysc.ybn` (`table.name_of(opcode)`).
2. **Static command-handler table slot (`0x788ba0` SDK / `0x78a940` game)**: indexed by **command slot
   `cmd`**, not by `pc`. Used at script-load time (`0x44986d` SDK / `0x44ab25` game:
   `mov ebp, [edx*4 + 0x788ba0]`) to populate `arr1[pc]` of each loaded script. Runtime dispatch never
   indexes `0x788ba0` directly — it calls `arr[pc]` (§2.1 `+0x8014`).
3. **Keyword index `kw_index` and assigned position `kw_pos`**: `kw_index` is the 0-based position in a
   command's keyword list, stored as the `kw` byte of each window. Decoder writes
   `kw_table[kw_index] = kw_pos` (`kw_pos` = 1-based position `1..argc` of that window among supplied
   argument windows) and per-position arrays `kw_arr[kw_pos]`, `type_arr[kw_pos]`, etc. Handlers read
   `kw_table[kw_index]` (value = `kw_pos`) and index `arg_int` at `+8*kw_pos` or `arg_str` at
   `+4*kw_pos`. See the index-space vocabulary table in §1.1 ([`§1.1`](01-evidence-and-address-map.md#11-vm-decoder-and-task-globals-s)).
   `CGINFO` differs because `LINT2` is inserted at kw index `20` on game (`LET`/`SET`/`SET2` are
   `20/21/22` in `YSCD` vs `21/22/23` in game `ysc.ybn`, §3.2 and §8.5).

**Startup static handler table initialization `[S]` (`yu-ris.exe` `0x454612`–`0x4549ab`; `euphoriaHD.exe`
`0x455ff0`–`0x45638a` last store / `0x45639d` `ret`):**

- First a loop pre-fills **every** command slot with the default handler `0x4514f0` (SDK, 103 slots
  `0..102`: `mov [eax + 0x788ba0], 0x4514f0` with `eax` stepping by 4 while `eax < 0x19c`) or `0x452d28`
  (game, 104 slots `0..103`: `0x455ff2` with `eax < 0x1a0`).
- Then explicit `mov dword ptr [table + 4*slot], handler` stores overwrite **89 slots on SDK** and **91
  slots on game**. Seven slots on each build are explicitly stored with the no-op stub `0x4905c0` (SDK) /
  `0x445bf0` (game) (`xor eax, eax; ret`, returns `0` and touches no state) — seven slots in total: slots `9` (`DEBUGLIST`),
  `37` (`LABEL`), `60` (`PREP`), `63` (`RETURNBREAK`), and `65`/`66`/`67` (`S_FLT`/`S_INT`/`S_STR`).
- The remaining slots without an explicit `mov` store keep the **default error handler** from the
  pre-fill loop — they are **never `NULL`** in the running engine (`[S]` verified by scanning all
  writes to the table range; `uc_task_loop.py` `_noop_handler` also maps unassigned script handlers to
  `0x445bf0` (game) / `0x4514f0` (SDK) as a harness choice). Default handler behavior verified under
  Unicorn on both builds (`[U]` pure-memory execution): `0x4514f0` (SDK) / `0x452d28` (game) executes
  `push 1; push 0xdbbd2; call 0x45cb9c /
  0x45ef7c; mov eax, -1; ret` → calls error reporter with code `0xdbbd2` (**900050**,
  `yse.ybn` message `"[内部エラー] スクリプト実行エラーが発生しました。"`) and returns `-1`.
  Unstored SDK slots (`14` slots, `103 − 89 = 14`) are `24, 25, 26, 27` (`G_FLT`/`G_INT`/`G_STR`/`G_VAR`),
  `45` (`MACRO`), `68` (`S_VAR`), `95, 96, 97` (`_IFDEF`/`_IFNDEF`/`_IFEND`), **`98` (`);` in the SDK
  schema layout)**, and `99, 100, 101, 102` (`SYSTEMMODE`/`COMPILEMODE`/`RELEASEMODE`/`PROJECTFOLDER`).
  The game has `104 − 91 = 13` unstored slots:
  `24..27`, `45`, `68`, `96, 97, 98` (`_IFDEF`/`_IFNDEF`/`_IFEND`), and `100..103`
  (`SYSTEMMODE`/`COMPILEMODE`/`RELEASEMODE`/`PROJECTFOLDER`). Game slot `99` **is** explicitly stored with `0x452b38`
  (`PRODUCT`), whereas SDK slot `99` is `SYSTEMMODE` (not stored in the SDK loader, so default `0x4514f0`); SDK slot
  `98` is `);` (also default `0x4514f0`). Slot `0` (`CDDA`) holds `0x41ff10` (SDK) / `0x4203f4` (game)
  (decoder wrapper calling the decoder with `eax=0`).

### 3.1 Complete dual command and handler table (slots 0–103) `[S]`

Game slot = game `ysc.ybn` 0-based index = game handler-table slot. SDK slot = SDK runtime schema slot (`0..102`, §3
item 1). Values labeled `default` are **not** `NULL`: they are the startup
pre-filled default error handler `0x4514f0` (SDK) / `0x452d28` (game) (addresses shown once in column
legend for compactness). Addresses from startup `mov` stores cross-checked with
`game_map.handler_slots()` (89 mapped pairs + game-only `77` and `99`) and `game_map.handler()`
(89/89 SDK explicit handlers map to the exact game handler in this table).

Column legend for `default` cells: in the SDK handler column, `default` means **`0x4514f0`**; in the
Game handler column, `default` means **`0x452d28`**. Slot numbers are the exact runtime schema slots
(SDK `0..102`, game `0..103`, verified against loader writes and command-name sequences in §3). For
every shared command name, `game_slot = sdk_slot` when `sdk_slot ≤ 76` and `game_slot = sdk_slot + 1`
when `sdk_slot ≥ 77`. Game-only command names are `SYSTEMINFO` (game slot `77`, no SDK counterpart) and
`PRODUCT` (game slot `99`, no SDK command of that name); in the `PRODUCT` row the SDK slot column shows
SDK slot `98` (`);`, default handler `0x4514f0`), which occupies the corresponding position immediately
before `SYSTEMMODE` (`SYSTEMMODE` is SDK `99` / game `100`).

| Game slot | Command (`ysc.ybn` name) | SDK slot | SDK handler | Game handler | Note |
| ---: | --- | ---: | --- | --- | --- |
| 0 | CDDA | 0 | `0x41ff10` | `0x4203f4` | Decoder wrapper |
| 1 | CG | 1 | `0x42041c` | `0x420900` | |
| 2 | CGACT | 2 | `0x426fd4` | `0x426a20` | |
| 3 | CGEND | 3 | `0x437400` | `0x436f14` | |
| 4 | CGINFO | 4 | `0x437600` | `0x437114` | |
| 5 | CLIPACT | 5 | `0x438100` | `0x437c0c` | |
| 6 | CLIPINFO | 6 | `0x438240` | `0x437d4c` | |
| 7 | CSV | 7 | `0x4383b4` | `0x437ec0` | |
| 8 | CSVINFO | 8 | `0x438934` | `0x438658` | |
| 9 | DEBUGLIST | 9 | `0x4905c0` | `0x445bf0` | `xor eax,eax; ret` stub |
| 10 | DIALOG | 10 | `0x438b9c` | `0x438ad0` | |
| 11 | ELSE | 11 | `0x439418` | `0x439490` | |
| 12 | END | 12 | `0x4394dc` | `0x439554` | |
| 13 | ERROR | 13 | `0x45aa4c` | `0x45ca6c` | Per-command strict flags |
| 14 | ERRORINFO | 14 | `0x45aa2c` | `0x45ca4c` | |
| 15 | FILEACT | 15 | `0x43957c` | `0x4395f4` | |
| 16 | FILEINFO | 16 | `0x43ab60` | `0x43ac20` | |
| 17 | FLASH | 17 | `0x43bc10` | `0x43c8ec` | |
| 18 | FLASHEND | 18 | `0x43c264` | `0x43cf40` | |
| 19 | FLASHINFO | 19 | `0x43c2b4` | `0x43cf90` | |
| 20 | FLT | 20 | `0x43c6ec` | `0x43d3c8` | |
| 21 | FONT | 21 | `0x43c830` | `0x43d50c` | |
| 22 | FONTINFO | 22 | `0x43d104` | `0x43dde0` | |
| 23 | FPS | 23 | `0x43dba0` | `0x43e87c` | |
| 24 | G_FLT | 24 | default | default | Compile-time declaration; runtime default error handler |
| 25 | G_INT | 25 | default | default | Compile-time; runtime default |
| 26 | G_STR | 26 | default | default | Compile-time; runtime default |
| 27 | G_VAR | 27 | default | default | Compile-time; runtime default |
| 28 | GO | 28 | `0x43dc28` | `0x43e904` | |
| 29 | GOSUB | 29 | `0x43ddc8` | `0x43eaa4` | |
| 30 | IF | 30 | `0x43e7c0` | `0x43f49c` | |
| 31 | IFBLEND | 31 | `0x43e880` | `0x43f55c` | |
| 32 | IFBREAK | 32 | `0x43e8c0` | `0x43f59c` | |
| 33 | IFCONTINUE | 33 | `0x43e948` | `0x43f624` | |
| 34 | IFEND | 34 | `0x43e9cc` | `0x43f6a8` | |
| 35 | INPUT | 35 | `0x43ea14` | `0x43f6f0` | |
| 36 | INT | 36 | `0x43eacc` | `0x43f7a8` | |
| 37 | LABEL | 37 | `0x4905c0` | `0x445bf0` | Explicit no-op stub |
| 38 | LABELINFO | 38 | `0x43ec04` | `0x43f8e0` | |
| 39 | LET | 39 | `0x43ed98` | `0x43fa74` | |
| 40 | LOAD | 40 | `0x43f52c` | `0x440208` | |
| 41 | LOOP | 41 | `0x440384` | `0x441060` | |
| 42 | LOOPBREAK | 42 | `0x4404d8` | `0x4411b4` | |
| 43 | LOOPCONTINUE | 43 | `0x440590` | `0x44126c` | |
| 44 | LOOPEND | 44 | `0x440620` | `0x4412fc` | |
| 45 | MACRO | 45 | default | default | Compile-time; runtime default |
| 46 | MATH | 46 | `0x440714` | `0x4413f0` | |
| 47 | MATH3D | 47 | `0x440d50` | `0x441a2c` | `MATH3D` scale differs (§15.6) |
| 48 | MENU | 48 | `0x4426c8` | `0x4433f4` | |
| 49 | MENUACT | 49 | `0x442bec` | `0x443918` | |
| 50 | MENUEND | 50 | `0x442ea8` | `0x443bd8` | |
| 51 | MENUINFO | 51 | `0x442fcc` | `0x443cfc` | |
| 52 | MIDI | 52 | `0x443314` | `0x444044` | |
| 53 | MIDIEND | 53 | `0x443334` | `0x444064` | |
| 54 | MIDIINFO | 54 | `0x443354` | `0x444084` | |
| 55 | MOUSE | 55 | `0x443374` | `0x4440a4` | |
| 56 | MOVIE | 56 | `0x443b7c` | `0x4448ac` | |
| 57 | MOVIEEND | 57 | `0x444448` | `0x4452e4` | |
| 58 | MOVIEINFO | 58 | `0x44449c` | `0x445338` | |
| 59 | PLUG | 59 | `0x4445d4` | `0x445478` | |
| 60 | PREP | 60 | `0x4905c0` | `0x445bf0` | Explicit no-op stub |
| 61 | REGINFO | 61 | `0x4445f4` | `0x445498` | |
| 62 | RETURN | 62 | `0x444948` | `0x445868` | |
| 63 | RETURNBREAK | 63 | `0x4905c0` | `0x445bf0` | Explicit no-op stub |
| 64 | RETURNCODE | 64 | `0x444cd0` | `0x445bf4` | |
| 65 | S_FLT | 65 | `0x4905c0` | `0x445bf0` | Explicit no-op stub (declarations handled via `ysv` loader) |
| 66 | S_INT | 66 | `0x4905c0` | `0x445bf0` | Explicit no-op stub; 1,175 corpus sites `[C]` |
| 67 | S_STR | 67 | `0x4905c0` | `0x445bf0` | Explicit no-op stub |
| 68 | S_VAR | 68 | default | default | Compile-time; runtime default |
| 69 | SAVE | 69 | `0x444da8` | `0x445ccc` | |
| 70 | SAVEEND | 70 | `0x44642c` | `0x447364` | |
| 71 | SAVEINFO | 71 | `0x446454` | `0x44738c` | |
| 72 | SOUND | 72 | `0x446474` | `0x4473ac` | |
| 73 | SOUNDEND | 73 | `0x447354` | `0x448334` | |
| 74 | SOUNDINFO | 74 | `0x4474f8` | `0x4484d8` | |
| 75 | STR | 75 | `0x447fdc` | `0x448fbc` | |
| 76 | SYSTEM | 76 | `0x448148` | `0x449128` | |
| **77** | **SYSTEMINFO** | — (SDK slot 77 is `TASK`) | — (SDK `TASK` handler `0x4484f0`) | `0x449594` | **Game only** |
| 78 | TASK | 77 | `0x4484f0` | `0x449690` | Shift +1 starts |
| 79 | TASKEND | 78 | `0x449c90` | `0x44afe4` | |
| 80 | TASKINFO | 79 | `0x449f8c` | `0x44b2e0` | |
| 81 | TEXT | 80 | `0x44b1b4` | `0x44c508` | |
| 82 | TEXTINFO | 81 | `0x44b760` | `0x44cab4` | |
| 83 | TRAY | 82 | `0x44b8e0` | `0x44cc34` | |
| 84 | VAR | 83 | `0x44c074` | `0x44d398` | |
| 85 | VARACT | 84 | `0x44c094` | `0x44d3b8` | |
| 86 | VARINFO | 85 | `0x44d9e0` | `0x44ed04` | |
| 87 | WAIT | 86 | `0x44e460` | `0x44f784` | |
| 88 | WINDOW | 87 | `0x44e4f0` | `0x44f814` | |
| 89 | WINDOWEND | 88 | `0x4500b0` | `0x451428` | |
| 90 | WINDOWINFO | 89 | `0x450130` | `0x4514a8` | |
| 91 | WORD | 90 | `0x450780` | `0x451af8` | |
| 92 | YMV | 91 | `0x45091c` | `0x451c94` | |
| 93 | YMVEND | 92 | `0x4513f0` | `0x45292c` | |
| 94 | YMVINFO | 93 | `0x451414` | `0x452950` | |
| 95 | _ | 94 | `0x44e138` | `0x44f45c` | |
| 96 | _IFDEF | 95 | default | default | Compile-time; runtime default |
| 97 | _IFNDEF | 96 | default | default | Compile-time; runtime default |
| 98 | _IFEND | 97 | default | default | Compile-time; runtime default |
| **99** | **PRODUCT** | 98 | `default` | `0x452b38` | Game name is `PRODUCT` (game-only); SDK slot **98** holds `);` (all default `0x4514f0`); `SYSTEMMODE` is SDK 99 / game 100 |
| 100 | SYSTEMMODE | 99 | default | default | Compile-time; runtime default |
| 101 | COMPILEMODE | 100 | default | default | Compile-time; runtime default |
| 102 | RELEASEMODE | 101 | default | default | Compile-time; runtime default |
| 103 | PROJECTFOLDER | 102 | default | default | Compile-time; runtime default |

`game_map.handler_slots()` returns `(89 triples, 2 game-only rows)`: the 89 SDK explicit handlers paired
with their game twins, plus game-only `(77, 0x449594)` and `(99, 0x452b38)`; `handler_table_runs()` spans
`0x788ba0` 95 entries (SDK highest explicit slot 94) and `0x78a940` 100 entries (game highest explicit
slot 99). `game_map.handler(sdk_handler)` maps an explicit SDK handler to its game twin and raises for
handlers not in the 89-entry table. Note `run_p3_decoder_table.py` loops `cmd_id` over the `ysc.ybn`
0-based file index (`0`=CDDA, `1`=CG, …, `77`=SYSTEMINFO, `78`=TASK); on SDK its non-`--game` path passes
`cmd_id` directly to the SDK decoder (so slots `>= 77` in that specific loop index SDK's unshifted
command arrays), while cross-build command-handler tests use `game_map.handler` or
`game_map.game_command`.

### 3.2 Keyword indices, `flag` vs `kind`, and schema differences `[S, U, C]`

`YscmTable` equals all 104 `ysc.ybn` keyword lists `[name, flag, kind]` in order (925 keywords, `[P]`
`decoder_table_matches_the_real_decoder_on_every_command`).

**Runtime schema format vs `YSCom.ycd` `[S]`:**

- Both engines load `ysbin\ysc.ybn` (`YSCM` magic): command record is `{name NUL, u8 argc}` followed by
  `argc` entries `{kw_name NUL, u8 flag, u8 kind}` (2 metadata bytes). The schema loader (`0x4544ac` SDK
  reading from `0x4544dc` after open, `0x455d88` game) stores into three pointer arrays per command:
  `kw_names[cmd][j]` (`0x7e04e4` / `0x7e4494`), `flag[j]` (`0x7e04e8` / `0x7e4498`, read from byte at
  `aend+1` = `meta[0]` at `0x4545af` / `0x455f8d`), and `kind[j]` (`0x7e04ec` / `0x7e449c`, read from
  byte at `aend+2` = `meta[1]` at `0x4545be` / `0x455f9c`). Command-name pointer array is `0x7e04e0` /
  `0x7e4490`.
- SDK's `システム/system/YSCom/YSCom.ycd` has `YSCD` magic (v474, header `count u32` at `+8` = **103**
  command records, **914** keyword slots total including **11** empty-name keywords on `PLUG` (6),
  `VAR` (1), `WORD` (1), `_` (1), `COMPILEMODE` (1), `RELEASEMODE` (1)), parsed by `YSCom.exe` loop
  `0x416a78`–`0x416b38`. Each keyword record is `name NUL` followed by **4 metadata bytes**, stride
  `name_len + 1 + 4` bytes; with `kw_NUL` = NUL terminator address, `YSCom.exe` stores `byte [kw_NUL+1]`
  to compiler table `0x47e020` (`0x416af9`), `byte [kw_NUL+2]` to `0x4858e0` (`0x416b04`), **`byte [kw_NUL+3]` (`flag`)
  to `0x480860` (`0x416b0f`)**, and **`byte [kw_NUL+4]` (`kind`) to `0x4830a0`
  (`0x416b1a`)**, then advances `edi` by 5 past the NUL (`0x416b21` `add edi, 5`). `YSCD` command records
  occupy bytes `0x10..10,007` (`10,007` bytes offset after last keyword = `0x2717`). Full `YSCD` tail
  verified against loader `0x416b3e`–`0x416d3a` (every section walked to exact EOF **26,752**):
  - At `10,007`: `u32 count = 526` + `u32 0` (8 bytes header), then **526** records of `{name NUL, u8 f1, u8 count2, u32
    payload[count2]}` (`0x416b66`–`0x416bb6` stores name pointer, reads bytes at NUL+1 and NUL+2 and skips `3 +
    4*u8[NUL+2]` bytes from NUL: step `3 + 4*count` from NUL — walked to exact offset `16,875`) ending at byte
    **`16,875`**;
  - At `16,875`: `u32 count = 121` + `u32 0` (8 bytes header), then **121** records of `{u32 code, cp932 text NUL}`
    (`0x416c02`–`0x416c25`) — these are the **121 YU-RIS script error messages** (first code `0x186aa` = `100010`,
    `メモリ不足です。`, matching `yse.ybn` error table content), ending at byte **`23,378`**;
  - **37 NUL-terminated C runtime `errno` strings** (`0x416c31`–`0x416c53`, indices `0..36` since `edx += 4` up to
    `0x90` inclusive = 37 strings; e.g. index 2 `ファイルまたはディレクトリがありません。`, index 7 `引数リストが長すぎます。`, other entries `' '` —
    **not** engine script error messages) ending at byte **`24,167`**;
  - `u32 dim = 23` + `u32 0` header (`0x416c55`–`0x416c5a`), then `23 × 23 = 529` bytes (`0x416c6d`–`0x416c81` double
    loop `eax × eax` bytes) ending at byte **`24,704`**;
  - **8 contiguous `0x100`-byte tables** (`0x416c88`–`0x416d2f`, eight `256`-byte copy loops to `0x6b1c00`..`0x6b2200`
    and `0x6b2b80`) occupying `8 × 256 = 2,048` bytes → **`24,704 + 2,048 = 26,752` = exact file size**.

  `YSCom.exe` converts `YSCD` to runtime `ysc.ybn` (`YSCM` magic, 2 metadata bytes `{flag, kind}` per
  keyword) by writing header count **`0x67` = 103** at `0x402549` and unconditionally looping `esi = 0..102`
  (`0x402560`–`0x402638` `cmp esi, 0x67; jl`) over all 103 command names (`0x473d80`) and keyword
  lists, emitting `flag` byte from `0x480860` (`0x4025fc`) and `kind` byte from `0x4830a0` (`0x40260c`),
  then the **same 37 `errno` strings** (written NUL-terminated in loop `0x402640`–`0x402676`) and
  **only the `0x6b2b80` `0x100` table** (`0x402678`–`0x402683`) — a `ysc.ybn` total size of `8,431`
  (after 104/103 commands) + `1,045` (37 strings + 256-byte table) = **`9,476`** bytes for game `ysc.ybn`.
  In `YSCD`, slot `98` is literally `");"` (`nkw = 32`, all 32 keyword names `");"`, `flag = 0, kind = 0`),
  with `_` (94), `_IFDEF` (95), `_IFNDEF` (96), `_IFEND` (97), `);` (98), `SYSTEMMODE` (99),
  `COMPILEMODE` (100), `RELEASEMODE` (101), `PROJECTFOLDER` (102). Both `yu-ris.exe` and `euphoriaHD.exe`
  load `ysbin\ysc.ybn` at runtime (`[S]` path string `0x7e58a4` SDK / `0x7e98a4` game, loaders `0x4544ac`
  and `0x455d88`), never `YSCom.ycd`.

**Schema differences between `YSCom.ycd` and game `ysc.ybn` (`[S]`, parsed directly from both files):**

- `CG`: 39 keywords in `YSCD` vs **40** in `ysc.ybn` (`LINT2` added at index 39, flag 0, kind 0).
- `CGINFO`: 23 keywords vs **24** (`LINT2` added at index 20, flag 0, kind 3; `LET`/`SET`/`SET2` sit at **`20/21/22`**
  in `YSCD` vs **`21/22/23`** in `ysc.ybn`, both lists verified directly from file bytes and handler `kw_table` reads).
- `ERROR`: 97 vs **98** keywords (`COM_SYSTEMINFO` added).
- `SYSTEMMODE`: 28 vs **31** keywords (`FILEPRIORITYDEVELOP`, `FILEPRIORITYDEBUG`, `FILEPRIORITYRELEASE`
  added at indices `18/19/20`, shifting subsequent keyword indices — so `WINDOW MINIMIZE` note below
  compares by keyword name, and aligned-index `kind` comparisons after index 18 in `SYSTEMMODE` would
  misalign).
- Total keywords: **914** (`YSCD`) vs **925** (`ysc.ybn`).
- `kind` (`checker`, range-checker code) by keyword **name**: identical across all shared keywords of
  `YSCD` and `ysc.ybn` except **`WINDOW MINIMIZE`** (`kind = 3` in `YSCD`, `kind = 4` in `ysc.ybn`).
  (`WINDOW MAXIMIZE` is `kind = 3` in both.)
- `flag` (evaluation-mode byte, `ParamKind` in `crates/yu-model/src/tables/yscm.rs` `from_code`):
  **0 differences across all shared keyword names** between `YSCD` and `ysc.ybn` (`[S]` compared by
  keyword name: 882 shared keyword entries all match). In `YSCD` each keyword's 4 metadata bytes are
  `[b0, b1, flag, kind]` (official converter `YSCom.exe` reads `byte [kw_end+3]` into the `flag` output
  array at `0x416b0f` and `byte [kw_end+4]` into `kind` at `0x416b1a`, writing only those two bytes into
  `ysc.ybn` at `0x4025fc`/`0x40260c`; `kw_end+1` and `kw_end+2` go to separate compiler-only tables
  `0x47e020` and `0x4858e0`). Reading `kw_end+1` as `flag` misreads the compiler-only field and produces
  spurious differences. `run_p3_decoder_table.py` runs over `ysc.ybn`.

**Keyword index lists (`CG` 0–38 and `CGACT` 0–62 identical in both `YSCD` and `ysc.ybn`; game `CG`
adds `39 LINT2`):** `[S]`

- **`CG`:** `0 ID, 1 E, 2 A, 3 X, 4 Y, 5 Z, 6 SX, 7 SY, 8 TSX, 9 TSY, 10 MIPMAP, 11 TEX, 12 DXBUF, 13 DXDRAW, 14 FX, 15
  FY, 16 FBX, 17 FBY, 18 FRX, 19 FRY, 20 FRZ, 21 FCX, 22 FCY, 23 FSD, 24 FMD, 25 FQU, 26 FID, 27 F, 28 REMALLOC, 29
  FILE, 30 RID, 31 MID, 32 MFILE, 33 T, 34 TID, 35 TA, 36 MODE, 37 CASH, 38 LINT` (game `39 LINT2`).
- **`CGACT`:** `0 ID, 1 ID2, 2 ID3, 3 ID4, 4 Z2, 5 SET, 6 SET2, 7 SETSTR, 8 X, 9 Y, 10 X2, 11 Y2, 12 SX, 13 SY, 14 FX,
  15 FY, 16 FX2, 17 FY2, 18 FSX, 19 FSY, 20 SIZE, 21 SIZE2, 22 SIZE3, 23 SIZE4, 24 SIZE5, 25 ROTATION, 26 ROTATION2, 27
  SAIDO, 28 MEIDO, 29 SEPIA, 30 MERGE, 31 MERGE2, 32 TRANSITION, 33 TRANSITION2, 34 XOR, 35 AND, 36 TRIM, 37 RESIZE, 38
  AKARUSA, 39 MONO, 40 VERTICAL, 41 HORIZONTAL, 42 MOSAIC, 43 BLUR, 44 BLUR2, 45 BLUR3, 46 BLUR4, 47 DIFFUSION, 48
  RASTER, 49 RASTER2, 50 RASTER3, 51 REVERSE, 52 RECTPAINT, 53 RECTPAINT2, 54 RECTPAINT3, 55 WHIRLPOOL, 56 BNO, 57 TEXT,
  58 COPY, 59 COPY2, 60 SWAP, 61 SWAP2, 62 TEXCOPY`.
- **`CGINFO`:** on game (`ysc.ybn`, 24 keywords): `0 ID, 1 EXIST, 2 E, 3 A, 4 X, 5 Y, 6 Z, 7 MFILE, 8 T, 9 TID, 10 TA,
  11 MODE, 12 SX, 13 SY, 14 ONMOUSE, 15 ONMOUSE2, 16 ONMOUSE3, 17 COLOR, 18 TRIM, 19 LINT, 20 LINT2, 21 LET, 22 SET, 23
  SET2`. On `YSCD` (23 keywords): same list with `LINT2` absent, so `LINT`
  is `19` in both and `LET`/`SET`/`SET2` are `20/21/22` on `YSCD` vs `21/22/23` on game (verified by
  `game CGINFO` handler `0x437114` reading `0x662a55` = kw 21 `LET`, `0x662a56` = kw 22 `SET`,
  `0x662a57` = kw 23 `SET2` at `0x43718a`/`0x4372c5`/`0x4372e2`).

---

← Previous: [02 — Data Structures & Containers](02-data-structures-and-containers.md)  
[Index](../RE-EUPHORIA.md) · Next: [04 — Argument Decoder](04-argument-decoding.md) →
