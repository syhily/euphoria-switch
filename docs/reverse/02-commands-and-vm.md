# 02 — Command Schema, Argument Decoder, Main Loop, and Flow/Task VM

YU-RIS 0.474 (`yu-ris.exe` 2012 SDK build and `game/euphoriaHD.exe` 2014 game build) reverse-engineering reference —
sections §3–§6 of the complete reference.

- **Index and full section directory:** [`docs/RE-EUPHORIA.md`](../RE-EUPHORIA.md)
- **Grades and binary artifacts:** §0.1–§0.2 in [`01-binaries-and-layout.md`](01-binaries-and-layout.md). Section
  numbers (`§`) are global to the whole reference and are unchanged across volumes.

---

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
   `+4*kw_pos`. See the index-space vocabulary table in §1.1 ([`§1.1`](01-binaries-and-layout.md#11-vm-decoder-and-task-globals-s)).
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

### 3.3 Script, variable, and label containers `[S, C]`

- **YSTB (`ysbin/ystNNNNN.ybn`)** (`[S]` parsed loader `0x4495bd` SDK / `0x44a75d` game and verified on
  all 588 extracted files):
  - `0x20`-byte header (`8` `u32` words total): `+0` magic `"YSTB"`, `+4` `version u32` (`474`), `+8`
    `count u32` (instruction count), `+0xc` `s1` (region A byte size = `count*4`), `+0x10` `s2` (region B
    byte size = `12 * sum(argc)`), `+0x14` `s3` (region C byte size), `+0x18` `s4` (region D byte size =
    `count*4`), `+0x1c` reserved (`0` on `yst00000.ybn`). File byte length equals `0x20 + s1 + s2 + s3 + s4`.
  - Region A at `0x20` (`s1` bytes): `count` records of 4 bytes `{opcode u8, argc u8, param u16}`.
    Region B at `0x20 + s1` (`s2` bytes): `sum(argc)` argument windows of 12 bytes
    `{kw u8, pad u8, type u8, op u8, len u32, off u32}` (12-byte window order matches decoder; `kw` is a
    single `u8` read by decoder at `0x41ff9c`, `pad` byte `+1` is zero in corpus, `type` byte at `+2`).
    Region C at `0x20 + s1 + s2` (`s3` bytes): expression byte pool. Region D at `0x20 + s1 + s2 + s3`
    (`s4` bytes): `count × u32` source line numbers.
  - **Decryption**: engine loader XORs each region's bytes **independently starting at key byte 0**
    (`key[byte_index & 3]` loop index restarts at `0` for each of the four regions — SDK XOR loops at
    `0x44969d`–`0x4496c0` (region A), `0x4496c9`–`0x4496e9` (region B), `0x4496f5`–`0x449711` (region C),
    `0x449720`–`0x449742` (region D); key bytes read from `[edi + 0x7e0204]` / `[ebx + 0x7e0204]`).
    Runtime key 4-byte array lives at `0x7e0204..0x7e0207` (SDK) / `0x7e41a4..0x7e41a7` (game) and is
    written at startup by `0x4596d4` (SDK `0x45983a`–`0x459856`; game `0x45b85a`–`0x45b876`) from the
    top-down bytes (`eax>>24`, `eax>>16`, `eax>>8`, `eax`) of the 32-bit hash (`0x454c84`) of the `YS_BIN`
    string pointer at `0x59673c` (default `"Yu-ris"` hashes to `0xd36fac96` → key `d3 6f ac 96` before
    game manifest setup replaces `YS_BIN`; shipped Euphoria scripts use key `78 1B 73 30`). Default
    key `D3 6F AC 96` and game key `78 1B 73 30` both appear as fallback candidates in harness reader
    `uc_ystb.py`. `DECRYPT.md` §8 describes the Chinese-localization executable `乐园.exe` (a different
    binary layout where key storage `0x7E58C8` and code offset `0x44A963` belong to that build — neither
    `0x44A963` nor `0x7E58C8` is the key code/address in `euphoriaHD.exe`).
  - `opcode` byte is the game command slot (`ysc.ybn` index; prebinding maps it to handler
    static handler table indexed by `opcode`). `port decode.rs` (`crates/yu-format/src/script/ystb/decode.rs`)
    resolves `opcode` via `table.name_of(opcode)` (`[P]`).
    - Layout selection by version number: `is_v2(version)` in `crates/yu-format/src/script/ystb.rs`
    returns `200 < version && version < 300` (`V2_MIN = 200`, `V2_MAX = 300`), selecting the two-region
    V2 layout (`[P]`). Version `474` (the value in header `u32` at `+4` of these YSTB files) is outside
    that range, so 0.474 scripts use the four-region layout above (called `V5` in `reverse/scripts/uc_ystb.py`).
- **Script load prebinding and label/literal patching** (`[S]` `0x4497a1`–`0x4498af` prebind body / `0x4498b0` `arg=1`
  tag init entry):**
  - Loader decrypts regions A–D in place (`0x4496ad`–`0x449742`), builds `desc+0xc` (`args[pc]` window pointers),
    allocates the 8-byte dual table and fills `arr0[pc]` with `0x451508` (SDK) / `0x452d40` (game) (`0x449855`),
    `arr1[pc]` with the static handler table entry at `0x788ba0`/`0x78a940` indexed by `opcode`
    (store at `0x449874`), and `argc` byte array
    (`desc+8`) with `region A byte 1` (`argc`, `0x449884`), then handles two special command slots
    (`0x449887`–`0x449893`):
    - **`opcode == 0x1d` (`29` = `GOSUB`)** (`0x4498c4`–`0x449954`): for every argument window `w` of the instruction
      (`12`-byte stride), if `w.kw == 0` (`#` label keyword) it first sets `word [w+2] = 0`, string-evaluates the
      window's expression bytes (`expr_pool + off`, length `len`) into buffer `0x5c0940` via `[0x7e0678]`, and if string
      evaluation succeeded (`byte [0x7e06c4] == 0`) looks up the label via `0x4499c4` returning index `i` into
      `[0x7e073c]`; when `i >= 0` it writes **`word [w+2] = i`** (`0x44993b` `mov word ptr [edi + 2], ax`).
      Unresolved/computed labels keep `word [w+2] == 0` and are evaluated at runtime by `GOSUB` (which calls `0x43e2e5`
      decoder-wrapper at `0x43ddd4` and label lookup `0x4499c4` at `0x43e0b8`).
    - **`opcode == 0x1c` (`28` = `GO`)** (`0x449959`–`0x4499b7`): string-evaluates **window 0**'s expression (`off`,
      `len` from first window pointer `args[pc]`) into buffer `0x5c0d40` via `[0x7e0678]`; if evaluation succeeds and
      `0x4499c4` returns label index `i >= 0`, writes **`dword [w0+4] = 0x10000000 + i`** (`0x4499af`–`0x4499b4`) into
      window 0's `len` field (`0x10000000` tag bit plus direct label index). Literal labels are therefore prebound at
      script-load time, while computed labels fall through to runtime string evaluation.
  - Harness note (`[P]`): `uc_task_loop.load_ystb` mirrors this prebinding in Python (`argptrs` per `pc`, `kw` remap on
    non-`--game`, `GOSUB` `word [w+2]` patching, `GO` `len = 0x10000000 | label_index`) using `HANDLERS` from its suite
    table and `uc_ysl.py` label records.
- **YSTL (`ysbin/yst_list.ybn`) layout difference between SDK and game `[S]`:**
  - Common header: `"YSTL"`, `version u32` (`474`), `count u32` (`+8` = `594`). Records start at `0x0c`.
  - SDK YSTL loader (`0x454e08`, loop `0x454e8a`–`0x454eee`) uses a **16-byte record tail** (`Old16`):
    record = `{u32 script_no, u32 name_len, name bytes, 16-byte tail}` and advances
    `ebx_new = (name_len + (ebx_old + 4)) + 0xc + 8 = ebx_old + 8 + name_len + 16`. It fills only
    `script_paths[script_no]` at `[0x7e05d0]` (`0x7e05d0` table sized `count*4`).
  - Game YSTL loader (`0x456ac0`, loop `0x456c4c`–`0x456cba`)
    uses a **20-byte record tail** (`New20`): advances `ebx` via `lea edi, [esi + ebx + 0x14]`, reads
    one extra `u32` at that position into a second pointer array at `0x7e4584` (`0x456ca7`), and sets
    `ebx_next = edi + 4` → total record size `4 + 4 + name_len + 20` bytes (`tail[0..4]` is read into
    the secondary table). The shipped `yst_list.ybn` matches **`New20`** on all 594 records (parse ends
    exactly at file length 58,438, `index` fields `0..593` in order; `New16` parsing fails at record 1).
    Tail layout per `crates/yu-format/src/script/ystl.rs` (`[P]`): `file_time` (two `u32` words),
    `var_count u32`, `label_count u32`, and `text_count u32` only in `New20` (e.g. `.yst` ERIS scripts
    have `text_count = 0` and `.txt` user scripts have nonzero `text_count`). The script manifest path pointer table is
    `0x7e05d0` (SDK) / `0x7e4580` (game), indexed by `script_no`
    (`0..593` — equal to the record ordinal and `index` field, sequential in this file). `script_no` maps
    to filename `yst{script_no:05d}.ybn` for entries that have a compiled script body (see exact criterion below):
    verified `es_font.yst` → `script_no 10` (`yst00010.ybn`), `es_saveload.yst` → `17` (`yst00017.ybn`),
    `es_scenario.yst` → `18` (`yst00018.ybn`), `es_sprite.yst` → `26` (`yst00026.ybn`), `es_config.yst`
    → `33` (`yst00033.ybn`), with matching instruction counts and `pc`/`line` locations.
  - **`YSTL` 594 entries vs 588 `ystNNNNN.ybn` script-body files (`[S, C]` exact bijection):** the tail fields
    in order are `file_time` (2 `u32`), `var_count` (`u32`), `label_count` (`u32`), and `text_count` (`u32`,
    present only in `New20`). Rust `Entry::has_script()` (`crates/yu-format/src/script/ystl.rs`) tests
    `var_count != u32::MAX && label_count != u32::MAX`. In this file exactly **6** entries have
    `var_count == label_count == 0xFFFFFFFF` — indices **`30` (`data\script\eris\global.yst`), `31`
    (`data\script\eris\macro.yst`), `66` (`data\script\eris\stdlib\macro.yst`), `69`
    (`data\script\puserdefine\productlib\global.txt`), `70` (`data\script\puserdefine\productlib\macro.yst`),
    `113` (`data\script\userdefine\macro.txt`)** — and those 6 are precisely the indices `NNNNN` with
    **no** `ysbin/yst{NNNNN:05d}.ybn` file on disk (`594 − 6 = 588`). The set of `index` values satisfying
    `has_script()` is **set-identical** to the set of `NNNNN` of all 588 `ystNNNNN.ybn` files present in
    `ysbin/` (`[C]` verified both directions). `label_count` matches `ysl.ybn`'s per-`script_id` label
    tally on sampled scripts (`script_no` 0: 152, 1: 3, 4: 11, 26: 304), and `text_count` is `0` on all
    71 `.yst` entries while nonzero on 453 of 523 `.txt` entries (`[C]`).
    - Command dump text files in `reverse/commands/` (`[S]` file inspection — auxiliary text exports; **authoritative
      slots come from parsing the binary schemas directly as above, not from these text files**):
    - `YST-LIST-GAME.txt`: 594 newline-delimited script path strings with no numeric prefix. `audit_corpus_coverage.py`
      `load_yst_names()` uses regex `r"\s*(\d+)\s+(.*)"`, matches **0** lines, and returns `{}`, so `src_name` in that
      script falls back to `ystNNNNN.ybn` basenames (which appear in `corpus_coverage_audit.json` `sample` strings as
      `ystNNNNN.ybn pc.../L...`).
    - `YSC-GAME-0474.txt`: 106 lines; `load_ysc()` (regex `r"\s*(\d+)\s+(\S+)\s+\(\s*(\d+)\)"`) matches 104 lines
      labeled `1..104` with names `CG` (label 1), `SYSTEMINFO` (label 77), `PRODUCT` (label 99), `PROJECTFOLDER` (label
      103) — labels `1..103` equal game `ysc.ybn` command indices (`CDDA` at index `0` is absent), while label `104` is
      a spurious record whose name is mojibake read past the command records into the trailing `errno` string area (it
      does not collide with labels `1..103`).
    - `YSCD-0474.txt`: 104 lines with numeric labels `0..102` — **its label numbers are shifted by −1 relative to `YSCD`
      indices**: label `0` is named `CG` (true `YSCD` index 1), label `97` is `);` (true index 98), label `98` is
      `SYSTEMMODE` (true index 99), and label `102` contains raw non-command bytes from the tail (`0x020e` header). Its
      header line reports `consumed 10011` (off by 4 from the true `10,007` command-records end). Do not use
      `YSCD-0474.txt` label numbers as `YSCD`/SDK command slots.
    - `TABLE-B-SDK.txt`: 95 tab-separated rows `slot` `0..94` → SDK explicit handler address. `TABLE-B-GAME.txt`: 110
      rows labeled `0..109` (`0..94` explicit game handler addresses and `95..109` zeros outside the handler table).
      `TABLE-B-NAMED.txt`: header row plus 95 rows with columns `cmd_id`, `ysc_idx` (`cmd_id − 1` for SDK rows),
      `command`, `kw_count`, `handler`, `status` (SDK slots `0..94`).
- **YSVR / YSLB**: layouts in §2.3.

---

## 4. Argument decoding [S, U, C]

Wrapper `0x41ff2c` (SDK, `movzx eax, byte [esp+4]`) falls through into the decoder body at `0x41ff31`;
game wrapper `0x420410` falls through to `0x420415`. `eax` = command slot `cmd`; handlers also set `eax`
to their own command slot and call `0x41ff31` / `0x420415` directly (`CG` at `0x42041c` / `0x420900` calls
with `eax=1`, `CGACT` at `0x426fd4` / `0x426a20` with `eax=2`).

Each argument window is **12 bytes**: `kw u8 @+0`, `pad u8 @+1`, `type u8 @+2`, `op u8 @+3`, `len u32 @+4`,
`off u32 @+8` (`ctx->args` at `ctx+0x801c` holds `u32*` per instruction, `ctx->argc` at `ctx+0x8018` is
`u8*` per instruction, `ctx->expr_pool` at `ctx+0x8020`; decoder reads them at `0x41ff47`–`0x41ff65` SDK
/ `0x42042b`–`0x420449` game).

Per-slot arrays written for `i = 1 .. argc` (1-based slot `i`, `p` advanced by `12` per window at
`0x41ffdb` / `0x4204bf`):

| Array | SDK | Game | Written at (SDK / game) |
| --- | --- | --- | --- |
| `kw_table[kw] = i` (`u8[100]`, zeroed at entry) | `0x660ca0` | `0x662a40` | `memset` `0x41ff39` / `0x42041d`; store `0x41ffde` / `0x4204c2` |
| keyword index array (`u32[i] = kw`) | `0x65fa60` | `0x661800` | `0x41ffa0` / `0x420484` |
| `type` array (`u32[i] = byte[p+2]`) | `0x65fc00` | `0x6619a0` | `0x41ffb5` / `0x420499` |
| `op` array (`u32[i] = byte[p+3]`) | `0x6600e0` | `0x661e80` | `0x41ffc0` / `0x4204a4` |
| `len` array (`u32[i] = dword[p+4]`) | `0x65fda0` | `0x661b40` | `0x41ffca` / `0x4204ab` |
| `off` array (`u32[i] = dword[p+8]`) | `0x65ff40` | `0x661ce0` | `0x41ffd4` / `0x4204b5` |
| `arg_int` (`i64[i]` at `+8*i`, lo/hi dwords) | `0x660280` | `0x662020` | `0x4203b4` (flag 0) / `0x420898` (game) |
| `arg_str` (`char*[i]` at `+4*i`, 4 KiB buffer per slot) | `0x660b00` | `0x6628a0` | lazy `malloc(0x1000)` `0x420361` / `0x420845` |
| string-eval `expr_ptr` array (`u32[i]`) | `0x660960` | `0x662700` | `0x42001a` (flag 2 uses `0x660960`) |
| lvalue snapshot arrays (3 slots per `i`) | `0x6605a0`, `0x660740`, `0x6608e0` (byte) | `0x662340`, `0x6624e0`, `0x662680` (byte) | copied from `[0x793160]`/`[0x793168]`/`byte [0x793171]` (game `0x794f00`/`0x794f08`/`0x794f11`) |
| `argc_global` byte | `0x7e04dc` | `0x7e448c` | `0x41ff65` / `0x420449` |

Two distinct schema fields govern each keyword — never conflate them:

- **`flag`** (table `[0x7e04e8]` / `[0x7e4498]`, selected per `cmd` and indexed by `kw` at `0x41ffe4`–`0x41fffb`
  / `0x4204c8`–`0x4204db`) selects **value evaluation and storage**:
  - `flag == 0` (`0x420393` SDK / `0x420877` game): numeric evaluator `eval_int[type]` called at
    `call [0x7e0630 + 4*type]` SDK (`[0x7e45e4 + 4*type]` game) with `(expr_pool + off, len)`; 64-bit result
    `edx:eax` stored into `arg_int[i]`, and the three lvalue globals copied into the lvalue arrays.
  - `flag == 1` (`0x420041` SDK / `0x420525` game): string evaluator `call [0x7e066c + 4*type]` SDK
    (`[0x7e4620 + 4*type]` game) called with `(dst_buf, expr_pool + off, len)` where `dst_buf` is
    `arg_str[i]` (`malloc(0x1000)` on first use); the three lvalue globals are copied into the lvalue arrays.
  - `flag == 2` (`0x42000d` SDK / `0x4204f1` game): stores `expr_pool + off` into `expr_ptr[i]`
    (`0x660960` / `0x662700`) and leaves `arg_int[i]` at its existing value (loaded into `esi:edi` for
    range checking).
  - Any other `flag` (`3, 4, 5, 6, 8` appear in compiler metadata; `ysc.ybn` uses `0, 1, 2` — verified
    in `ysc.ybn`): falls through `0x420031` / `0x420515` with `arg_int[i]` unchanged and evaluates nothing.
- **`kind`** (range-checker table `[0x7e04ec]` / `[0x7e449c]`, indexed by `kw` at `0x4200ac`–`0x4200c2` /
  `0x420590`–`0x4205a6`) selects **range validation on `esi:edi`** (for `flag=0` the freshly evaluated
  `arg_int[i]`; for `flag=2` the pre-existing `arg_int[i]`; for `flag=1` also the current `arg_int[i]`):
  `kind == 0` or `kind > 28` skips the range check (`0x4200bf` `cmp edx, 0x1b; ja 0x420188`); `kind 1..28`
  dispatches through `0x56d7bc` / `0x5707bc` (§4.1).

Return value and error propagation (`[S, U]` — verified in disassembly **and** by pure Unicorn execution
of real decoder `0x41ff31`/`0x420415` together with the real error reporters on both builds, with only
Win32 `ShowCursor`/`DialogBoxParamA` IAT entries replaced by machine-code counting stubs):

The decoder has **two distinct error paths that must not be conflated**:

1. **Decoder's own `kind` range-check failure (B-type):**
   - On `kind` check failure, control jumps to a failure stub (e.g. `0x4201c3` or `0x420197` region on
     SDK, `0x4206a7` on game) which calls error reporter **`0x45cb10`** (SDK) / **`0x45eef0`** (game)
     with second stack argument `flag = 1`, `add esp, ...` (caller cleans stack), then executes
     `mov eax, 1` (`0x4201c3` / game `0x4206a7`) and jumps to the epilogue (`0x42018a` `test eax, eax; jne` → `0x420406`
     `mov eax, 0xffffffff` SDK; game `0x42066e` `test eax, eax; jne` → `0x4208ea`
     `0xffffffff`). The decoder returns **`-1` (`0xffffffff`) immediately** and **does not decode or
     write any remaining argument windows**.
   - What the real error reporter does (`[S, U]` on both builds): reporter `0x45cb10` (SDK) / `0x45eef0`
     (game) formats the message into static buffer `0x787be0` (game `0x789980`), then calls the modal
     error dialog function `0x457ac4` (SDK) / `0x459c74` (game) (`mov eax, buf; call ...; ret` at SDK
     `0x45cb38` / game `0x45ef18`, both verified exact call instructions). Inside the formatter
     (`0x45cbc8` → `0x45cc60` on SDK for `0x45cb10`/`0x45cb70`; `0x45cc84` → `0x45ccba` for
     `0x45cb40`/`0x45cb9c`; game equivalents write at `0x45f040`/`0x45f09a` for game reporter paths),
     the second argument `flag` byte is written to **global stop/abort flag byte `[0x7e05e8]`** on SDK
     (**`[0x7e459c]`** on game — game twin confirmed by game scheduler reads and game `END` command
     write). Modal dialog function `0x457ac4` (`0x459c74` game) has a re-entry guard byte
     `byte [0x5c5024]` (`[0x5c6c24]` game): if nonzero it returns immediately without popping a second
     dialog (`test edx, edx` at SDK `0x457ace`/`0x457ad0` is the entry guard when `edx != 0`; the static
     byte guard is at `0x459c77`–`0x459c85` on game and SDK equivalent). When not already showing a
     dialog, it calls `0x439298` (`0x439310` game, internal dialog prep helper), then `ShowCursor(1)`
     (`call [0x56d314]` SDK / `call [0x57031c]` game — IAT names verified), then **`DialogBoxParamA`**
     (`call [0x56d334]` SDK / `call [0x57033c]` game, template resource `0x7e5fd0` SDK / `0x7e9fd0` game)
     and **returns normally without calling `ExitProcess`** (`[S, U]` — measured `ShowCursor` count `1`,
     `DialogBoxParamA` count `1`, reporter returned cleanly, abort byte became `1`).
   - Command handlers conventionally start with `call decoder` then `movsx eax, al; test eax, eax; jne fail` (e.g. `CG`
     `0x42041c` at `0x420391`–`0x42039d`, `LOOP` `0x440391`–`0x44039d`), so a `-1`
     decoder return causes the handler to **return `-1` before executing its command logic** (arguments
     already decoded into `arg_int` slots *before* the failing window remain written there — measured:
     `X=7` before failing `Z=0` left `arg_int[1] = 7` while handler returned `-1`). Example: `CG[A=999]`
     fails decoder `kind` (`0..256`, error `0x18a88` = `101000`) and skips the `CG` body.
2. **Expression-evaluation error *inside* the tag machine (A-type: undeclared variable `108010`, array
   index out of bounds `107010`, string/number mixing `160010`, unregistered tag `900030`):**
   - Inside the tag machine, the tag handler calls tag reporter **`0x45cb70`** (SDK) / game tag reporter
     (`0x45ef50` etc.) with `flag = 1` and returns `al = -1` (`0xff`); tag machine aborts with `eax = -1`
     at `0x41d851` (§15.3). The reporter sets **`byte [0x7e05e8]` (SDK) / `[0x7e459c]` (game) to `1`** and
     shows the modal error dialog (measured `ShowCursor` = `1`, `DialogBoxParamA` = `1`).
   - **Crucial difference `[S, U]`:** the typed evaluators (`0x41d890` `INT_EVAL`, `0x41d8c0` `INT2_EVAL`,
     `0x41d940` `FLOAT_EVAL`, `0x41d744`/`0x41d85c` string evaluators — see §15.3 table) **do not inspect
     the tag machine's `eax` return value**: they read value stack slot 0 (`qword [0x7931c0]` or
     `double [0x7951c0]` or string length `[0x7931bc]`) and return that residual value. The decoder's
     `flag == 0` call site `call [0x7e0630 + 4*type]` (`0x4203a6` SDK / `0x42088a` game) **does not check
     an error flag after the call either** — it stores `edx:eax` into `arg_int[i]` (`0x4203b4` SDK /
     `0x420898` game), copies lvalue globals, proceeds to `kind` range check on that residual value, and
     if `kind` passes returns **`0`** and **continues decoding all remaining windows**!
   - Measured Unicorn results identical on both builds: `CG` windows `[undeclared var 1999 on kw 3 X, i8(9) on kw 4 Y]`
     produced `decoder return = 0`, `arg_int[1] = 0` (residual slot-0 value), `arg_int[2] = 9`
     (**second window still evaluated and written**), `ShowCursor`/`DialogBoxParamA` called **once**
     (re-entry guard suppressed a second modal), and `byte [0x7e05e8]`/`[0x7e459c]` = **`1`**. Contrast
     with B-type range failure where `decoder return = -1` and remaining windows are not decoded.
   - **Consequence for command execution and scheduler `[S, U]`:** on an A-type expression error, the
     decoder returns `0` so the command handler runs with the residual (partially written) `arg_int`
     slots rather than aborting early. However, because `byte [0x7e05e8]`/`[0x7e459c]` is now `1`, the
     scheduler stops running subsequent instructions of that task as soon as the current handler returns:
     inner task loop in SDK scheduler at `0x404331`–`0x404382` increments `ctx->pc` (`[ctx+0x8010]` at
     `0x40433d`–`0x404340`), saves current `pc` to `[0x7e04d8]` (`0x404346`), dispatches handler
     `call [ecx + edi*4]` via `[ctx+0x8014]` table at `0x40436f`, stores handler's `al` into byte
     `[0x7e0274]` (`0x404372`), and **checks `byte [0x7e05e8]` at `0x404377` (`test ecx, ecx` at
     `0x40437e`) jumping to slice exit `0x404506` when nonzero** (`0x404382` `jmp 0x404506`); if abort
     byte is `0` and handler return byte `[0x7e0274]` is `0`, it loops to the next instruction
     (`0x404380` `je 0x404326`). Game scheduler twin reads `[0x7e459c]` at game `0x404427`/`0x404437` and
     `0x404609`. The outer frame loop (`0x403ff6`–`0x404011` SDK; game `0x4040ad`/`0x4040b9` region)
     reads the abort byte, ORs it with scheduler return value, writes it back (`0x404009`), and when
     nonzero branches to error/shutdown handling (`jne 0x4041ec`). The `END` command (`0x439505` SDK /
     `0x43957d` game) writes the **same byte** to `1` (`0x7e05e8` / `0x7e459c`) — this byte is the shared
     **script execution stop / break-to-error-ui flag**, not an `END`-only boolean.

**Wine cross-oracle precision on §4 (`[U]` Wine runs, both builds, `0x40a` native dialog close and
hardware execution breakpoints in W2):**

- **B-type failure window itself is already written in `arg_int`.** Because `arg_int[i]` is stored at
  `0x4203b4` (SDK) / `0x420898` (game) *before* the `kind` range check on that window, a failing window
  also updates its own `arg_int` slot: running `CG[A=999, X=7]` on the real decoder (`arg_int` prefilled
  with `0x7777888800000000 + i` non-zero sentinels) returns `eax = 0xffffffff`, writes `arg_int[1] = 999`
  (`0x3e7`), leaves `arg_int[2]`'s sentinel (`0x7777888800000002` — or pre-existing `0x1234...` sentinel
  in the scheduler slice) unchanged for the undecoded `X=7` window, sets `kw_table[2] = 2` and leaves
  `kw_table[3] = 0`, calls reporter `0x45cb10`/`0x45eef0` (`flag = 1`, stop byte `1`), and makes the
  `CG` handler return `al = 0xff` (`-1`) before its body. In a real W2 debugger-driven scheduler slice
  (`0x404204` / `0x4042b4` wrapper, unmodified reporter code, `DialogBoxParamA` IAT counting stub), Wine
  and Unicorn agree on every compared field, `ctx->pc = 1`, `[0x7e04d8]` (`pc` global) `= 0`, stop byte
  `= 1`, and return byte `[0x7e0274]` `= 0xff`.
- **A-type expression error continues decoding, but handler-body completion depends on body memory
  reads.** Direct decoder runs on `CG` with windows `X = <undeclared slot 1999>` (`kind = 0` on `X`, so
  the residual stack slot 0 value passes) followed by `Y = 9` confirm on Wine and Unicorn: reporter
  `0x45cb70`/`0x45ef50` is called (`flag = 1`), stop byte becomes `1`, decoder returns `0`, and
  `arg_int` for `Y` (`i = 2`) is written with `9` while `kw_table[3] = 1`, `kw_table[4] = 2` are set. On
  `ERROR[COM_CG = <undeclared slot 1999>]` (handler `0x45aa4c` SDK / `0x45ca6c` game, `int_stack0`
  pre-set to `1` so `kind = 3` range `0..1` passes), the handler body executes and writes its side-effect
  byte (`0x665a41` SDK / `0x6677e1` game, prefilled `0x5A`, observed `0x01` in both Wine and Unicorn);
  the scheduler then sees stop byte `1` and never dispatches the next instruction (`IFBLEND` at
  `pc = 1`, `0x43e880` SDK / `0x43f55c` game: **0 hardware-breakpoint hits** in W2, while the dispatch
  instruction `0x40436f`/`0x40441f` hits exactly once per dispatched `w2_sched_` case), leaving
  `ctx->pc = 1` and `[0x7e04d8]` `= 0`.
- **Counterexample to unconditional "A-type handler body runs to completion":** running the full real
  `CG` handler (`0x42041c` / `0x420900`) on `CG[X = <undeclared slot 1999>, Y = 9]` faults on both Wine
  and Unicorn with `0xC0000005` reading address `0` at `0x40cc64` (SDK) / `0x40cfb4` (game), the
  instruction `mov ebx, dword ptr [eax]` in helper `0x40cc50` / `0x40cfa0` entered with `eax = 0`
  (a NULL pointer passed to that helper from the `CG` body), with `completed = 0` and FPCW `0x027f`
  in both engines (the counting `DialogBoxParamA` stub records `dlg_calls = 1` from the tag
  reporter before the body faults, in both Wine and Unicorn). What is universal in both Wine
  and Unicorn is **decoder-level** continuation (later windows still decoded into `arg_int`)
  and **scheduler** stop after the slice exits; body-level completion is handler-specific.
- **Harness artifact avoided in this comparison:** `uc_task_loop.py` (`step_frame`) zeroes `0x7e05e8`
  at frame start and replaces reporter entries with record-only callbacks that return immediately
  without executing the reporter store. Its full-loop B-type observation (`stop = 0`, `ret_byte = 0xff`
  causing exit via `0x40439e` when `mode` byte `0x7e033c != 0`) is a property of that harness's stubs,
  not a contradiction of the real reporter writing `stop = 1`. The W1/W2 Wine comparisons here run the
  real reporter and formatter instructions (only `DialogBoxParamA` and `ShowCursor` IAT slots are
  counting stubs), and Unicorn is run with the identical IAT stub semantics plus a `< 0x1000` non-`fs:`
  NULL-read guard. See [`§17.8`](08-reproducing-and-verification.md#178-wine-in-docker-w1-w2-real-dialogboxparama-and-image-audit-s-u)
  and `compare_wine_unicorn.py`, `wine_cases.py`, `wine_unicorn_oracle.py`.

### 4.1 Keyword range kinds and float-to-int conversion [S, U, C]

Range jump table `0x56d7bc` (SDK) / `0x5707bc` (game) is indexed by `kind` (`0` entry unused):
`1` and `2` → `0x420168` (SDK) / `0x42064c` (game) (`min[k]` lower bound, 64-bit signed), `3–23` → `0x42013a` /
`0x42061e` (`min[k]..max[k]` unsigned 32-bit span),
`24` → `0x420128`, `25` → `0x42011a`, `26` → `0x420107`, `27` → `0x4200f1`, `28` → `0x4200d1`.
`min`/`max` arrays at `0x5965a0`/`0x596600` on SDK (game `0x5975a0`/`0x597600`) are read as `u32` only in `kind 3..23`
(`mov edi, [eax*4 + max]; mov eax, [eax*4 + min]` at `0x42013e`/`0x420149`); `kind 1`–`2` read `min[k]` only (`mov eax,
[eax*4 + 0x5965a0]` at `0x42016c`), and `kind 24`–`28` use immediates/globals instead of `min`/`max` table entries
(their unused `k = 24..28` slots hold non-range `.rdata` adjacent data such as `0x4080c`, `0x40c08`). For `k = 0..23`
both `min[k]` and `max[k]` are byte-identical between SDK and game (verified by comparing all `24 * 4 = 96` bytes of
each table in both PEs `[S]`).

| Kind | Check on `esi:edi` (width and signedness from machine code) | Error code (hex / decimal) | `min[k]..max[k]` and keywords using this kind (`ysc.ybn` members; §3.2 schema differences noted) |
| --- | --- | --- | --- |
| 1 | 64-bit signed `value < min[1]` fails | `0x18a92` / 101010 | `min=0` (`>= 0`): `WAIT FRAME/TIME`, `VARACT PUSH/POP`, `SOUND FADE/LOOP`, `IFBREAK`/`IFCONTINUE`/`LOOPBREAK`/`LOOPCONTINUE LV`, `FONTINFO NO`, `MOUSE TIME`, `WINDOW FLASH/FLASHTIME`, `PREP TEXTVAL` |
| 2 | 64-bit signed `value < min[2]` fails | `0x18a92` | `min=1` (`>= 1`): `CG Z`, `CGACT Z2/SX/SY/FX/FY/FSX/FSY`, `MENU Z/CODE`, `MOVIE SX/SY`, `TASK Z`, `VARACT POS/LENGTH/DIMSIZE`, `FONT NO`, `ERRORINFO NO` |
| 3–23 | 32-bit unsigned span: `u32(value − min[k]) > u32(max[k] − min[k])` fails (`sub edx, eax; sub edi, eax; cmp edx, edi; ja fail` at `0x420154`–`0x42015c` — **low 32 bits only**) | `0x18a88` / 101000 | `3`: `0..1` (`CG E`, `CGACT SAIDO`/`MEIDO`/`TRIM`/`RESIZE`/`RECTPAINT*`/`MERGE*`/`TRANSITION*`/`COPY` switches, `CG REMALLOC`/`TEX`); `4`: `0..2` (`MOUSE MODE`, plus `WINDOW MINIMIZE` on game only); `5`: `0..3` (`WINDOW Z/CLOSEMODE`, `ROTATION` switch, `SIZE`/`SIZE2`/`SIZE3`/`SIZE5`, `FQU`); `6`: `1..3` (`DIALOG DEFBUTTON`); `7`: `0..4` (`SIZE4`, `ICON`, `ONMOUSE*`, `CGINFO TRIM`, `FILEACT CGCASH`); `8`: `0..8` (`GRADATION`); `9`: `1..8` (`PREP SERIAL_*`); `10`: `0..15` (`MIPMAP`); `11`: `0..18` (`MODE`); `12`: `0..256` (`A`, `T`, `TA`, `INPUTLIMIT`, `VOLUME`, `CURSOR`, `F`, `FSD`); `13`: `1..256` (`FONT SX/SY`, `FPS SET`); `14`: `0..512` (`PAN`/`PITCH`/`SPEED`); `15`: `0..1024` (`CLICKBUTTON*`/`SKIPBUTTON*`); `16`: `1..1024` (`LOAD`/`SAVE DNO`); `17`: `128..1024` and `19`: `1..2048` (table entries exist; **0 keywords use kinds 17 or 19** in both schemas); `18`: `0..2048` (`TEXT WAIT`); `20`: `0..8192` (`CG SX/SY`); `21`: `1..8192` (`CG TSX/TSY`); `22`: `16..8192` (`SYSTEM SY`, `WINDOW SY/WSY`); `23`: `128..8192` (`SYSTEM SX`, `WINDOW SX/WSX`) |
| 24 | 32-bit unsigned `(u32)(value + 1) <= 0x1000000` fails otherwise (`add eax, 1; cmp eax, 0x1000000; ja` at `0x420128`–`0x420132`); `min[24]=0` unused | `0x18a9c` / 101020 | `FONT COLOR2` (`0..0xFFFFFF` pass; `0x1000000` fails; `-1` wraps `+1` to `0` so **`-1` passes** this check, `-2` fails) |
| 25 | 32-bit unsigned `u32(value) > 0xFFFFFF` fails (`cmp esi, 0xffffff; ja` at `0x42011a`); `min[25]=0` unused | `0x18aa6` / 101030 | `FONT COLOR` and `CG FMD` (`0..0xFFFFFF`; `-1` fails) |
| 26 | 32-bit unsigned `u32(value) > client_w − 1` fails | `0x18a88` | `MOUSE X` (`client_w = [win_ptr + 0xc]` via `[0x7e06ec]` / game `0x7e46a0`) |
| 27 | 32-bit unsigned `u32(value) > client_h − 1` fails | `0x18a88` | `MOUSE Y` (`client_h` at `win + 0x10`) |
| 28 | 64-bit signed `< 0` vs `>= 4` (`sub eax, 0; jl` then `sub eax, 4; sbb` on high dword, `0x4200d1`–`0x4200e6`) | negative `0x18b64` (101220); `>=4` (incl. `2^32`) `0x18b5a` (101210) | `WINDOW NO`, `WINDOWEND NO`, `WINDOWINFO NO` (`0..3` pass decoder; handler validates window mapping) |

Note on `kind 3..23` bit width `[S]`: the comparison loads `esi` (low 32 bits of the 64-bit value) and
subtracts `min` in 32-bit registers, so `value = 2^32 + 1` passes `kind 3` (`u32` span `1` is inside
`0..1`), whereas `kind 1`, `2`, and `28` use `edx`/`edi` high-dword `sbb` chains and are true 64-bit checks.

**`WINDOW MINIMIZE` build difference:** in `YSCD` (and SDK static command slot layout) `MINIMIZE` has
`kind = 3` (`0..1`); in game `ysc.ybn` `MINIMIZE` has `kind = 4` (`0..2`) (`MOUSE MODE` is `kind = 4` in
both). `MAXIMIZE` is `kind = 3` (`0..1`) on both. `p0_window_vectors_game.json` handler vectors are
5/5 leaf-identical on game because the harness feeds already-decoded integers to the handler, bypassing
decoder range checks.

**Float-typed integer keywords:** a float expression on an integer keyword (record type byte `2`,
evaluator `0x41d8c0` SDK / `0x41dda4` game `eval_int2`) is converted via x87 **truncation toward zero**
(`INT64_MIN` when NaN/Inf/out-of-range, §15.3.1) *before* range checks and handler use (`CG` uses
`X`/`Y`/`Z`/`A`/`T` whose `flag = 0`). In the 588 compiled script bodies (`[C]` scanned directly from
YSTB windows with `ysc.ybn` keyword indices), windows with `type` byte `+2 == 2` (float expression
record) on `CG` appear on **38** distinct instructions (`A, T, X, Y, Z`) and on `CGACT` on **7** distinct
instructions (including `SET` with `flag = 2` which is *not* evaluated by the decoder; for `flag = 0`
range-checked integer keywords, 23 `CG` instructions on `A/T/Z` and 3 `CGACT` instructions on
`FSX/FSY/SX/SY` have `type = 2`).

**Verified vectors:**

- `p3_decoder_table_vectors.json` (`run_p3_decoder_table.py`): real SDK decoder (`0x41ff31`) over all
  104 `ysc.ybn` commands with no args and with all keywords → returns `0`, no errors; `range` records
  cover **195** keywords on corpus-used commands (70 used commands in `corpus_coverage_audit.json`)
  with **360** low/high boundary probes rejecting one step outside range with the expected decimal
  error code (`0x18a88` → `101000`, `0x18a92` → `101010`, `0x18a9c` → `101020`, `0x18aa6` → `101030`).
  `p3_decoder_table_vectors_game_diff.json` reports 5/6 groups identical and **1 differing leaf** (the
  `jump_table` base address array, `0x56d7bc` vs `0x5707bc`); note the harness supplies its own
  `kind`/`flag` tables from `ysc.ybn` into the SDK run, and passes `cmd_id` unshifted on SDK even for
  slots `>= 77` (it tests decoder mechanics, not SDK's original `ysbin/ysc.ybn` keyword membership).
- `p0_arg_range_vectors.json` and game counterpart files (`run_p0_arg_ranges.py`): `WAIT FRAME=-1` → `0x18a92`;
  `DEFBUTTON` 0/4, `ICON` 5, `INPUTLIMIT` 257, `FONT SX` 0/257, `SY` 300 → `0x18a88`; `FONT COLOR`
  16777216 → `0x18aa6`, `COLOR2` 16777216 → `0x18a9c`; `MOUSE X` 1024 and `-1` in 1024×768 → `0x18a88`;
  `WINDOW NO` 4 → `0x18b5a`, −1 → `0x18b64`, `NO=3` passes decoder then handler reports `0x18bc8`.

**Port policy:** the port converts floats with x87 truncation (`trunc_f64_to_i64` in
`crates/yu-model/src/value/coerce.rs` re-exported as `yu_model::value::trunc_f64_to_i64` and also defined in
`crates/yu-gfx/src/state/query.rs`; `yu_gfx::state::query::int_arg` and the private `keyword_int` helper in
`apply_layer_params` (`crates/yu-gfx/src/state/params.rs`); test
`float_typed_integer_keywords_truncate_toward_zero` in `crates/yu-gfx/tests/state/float_keyword.rs`) and stores
each keyword's `kind` byte as `ParamDecl.checker` (and `a.flag` as `ParamDecl.kind` via `ParamKind::from_code`)
in `crates/yu-model/src/tables/yscm.rs`. A pure range-table
helper `keyword_range_check(kind, value, client_w, client_h)` is implemented in `yscm.rs` (kinds `1..=28`:
kind 1/2 lower bound `0x18a92` = `101010`, kind 3..23 unsigned range check `0x18a88` = `101000`, kind 24
`0x18a9c` = `101020`, kind 25 `0x18aa6` = `101030`, kind 26/27 client width/height − 1 `0x18a88`, kind 28
`0x18b64` = `101220` negative / `0x18b5a` = `101210` when `>= 4`, and `0` error pass for kind `0` and `29..=255`),
verified against `p0_arg_range_vectors.json` in `crates/yu-model/tests/tables/range_checks.rs`
(`keyword_range_checks_match_all_195_recorded_range_probes`). However, **the production command decoder
and dispatcher do not yet call `keyword_range_check` on every keyword** (it has no production
caller in `yu-vm`/`yu-gfx` outside `yu_model::tables` re-export; `CGACT` separately enforces its
handler-level `SET` range rules and `ID2`
requirements via `reject_cgact_frontend_args` in `crates/yu-gfx/src/state/cgact/image/status.rs`, §7.3).

Unified cross-build error, handler-return, and scheduler-stop semantics (and the four-reporter stop-byte matrix)
are summarized in
[`§16.2`](07-cross-build-and-error-reference.md#162-error-reporting-handler-return-values-and-scheduler-stop-semantics-s-u-c).

---

## 5. Main loop, WAIT, and the text engine [S, U, C, P]

- **Task visit and `WAIT`** `[S, U]` (handler `0x44e460` / game `0x44f784`, both instruction starts verified):
  scheduler decrements `ctx+0x8008` (WAIT frame counter) at `0x4042ba` and skips dispatch while
  `ctx+0x8008 + ctx+0x800c != 0` (`0x4042fb`), so a task dispatches only when both its frame counter and
  deadline field `ctx+0x800c` are `0` (`[S]`). `WAIT[FRAME=n]` sets `ctx+0x8008`; `WAIT[TIME=t]` sets
  `ctx+0x800c = now + t` (`timeGetTime`). Returns `-1` (yield) only for nonzero `FRAME` or `TIME`, with
  **`FRAME` taking precedence over `TIME`** (vectors `wait_frame`/`wait_zero`/`wait_time` in
  `flow_command_vectors.json`). `FRAME=0`, `TIME=0`, or bare `WAIT` return `0` and continue in the same tick
  (verified in `p0_arg_range_vectors.json` `commands` group entries `WAIT FRAME=0` (`ret: 0`) and `WAIT FRAME=3` (`ret:
  0xffffffff`); port `op_wait` uses `wait_outcome` `[P]`).
  Corpus `WAIT` usage from `corpus_coverage_audit.json` `keywords_used`: `FRAME` **132** sites, `TIME` **18**
  sites (sum `132 + 18 = 150` equals total `WAIT` command count `150`, so there are **0** bare `WAIT` sites).
- **Cursor corner poll** `[S]` (`0x4043ec`–`0x40452f` inside scheduler):
  64-bit counter `[0x5b3610]`/`[0x5b3614]` increments each scheduler pass and runs `GetCursorPos` (IAT
  `[0x56d3a0]` SDK / `[0x5703a8]` game — `call dword ptr [0x5703a8]` at game `0x4044f2` verified) only when
  the counter modulo `1024 == 0` (`shld`/`shr` by 10 at `0x40441b`–`0x40442f`). Screen size globals
  `HORZRES`/`VERTRES` are `0x7e042c`/`0x7e0430` (SDK). It ORs bits into byte **`0x5b3618`** (game **`0x5b4618`**)
  for four 8–9 px corners (`[S]` `or` instructions at `0x404461`, `0x40448a`, `0x4044b2`, `0x4044d7`):
  - **bit `1`** when `mouse_x <= 8 && mouse_y <= 8` (top-left);
  - **bit `2`** when `mouse_x <= 8 && mouse_y >= VERTRES − 9` (bottom-left);
  - **bit `4`** when `mouse_x >= HORZRES − 9 && mouse_y <= 8` (top-right);
  - **bit `8`** when `mouse_x >= HORZRES − 9 && mouse_y >= VERTRES − 9` (bottom-right).
  After each poll it checks `cmp ecx, 0xf; je 0x40452f` (`0x4044f2`/`0x4044f5`) which writes `0` to `0x5b3618`
  when all four corner bits are set simultaneously (`0x0F`); otherwise the OR'd byte persists. It does not
  pump window messages or compose frames. (All four corner bits `1/2/4/8` are set independently by this poll.)
- **`WORD`** `[S, U]` (SDK command slot 90 handler `0x450780`; game command slot **91** handler `0x451af8`,
  game `ysc.ybn` `WORD` index 91 — all addresses instruction starts and slots verified in §3.1):
  calls decoder, then reads `len` of slot 1 from `[0x65fda4]` and string pointer from
  `expr_pool + [0x65ff44]` (`0x45079a`–`0x4507c5`).
  - Overflow check `lea ecx, [eax + esi − 1]; cmp ecx, 0x1ffe; jge 0x4508ff` (`0x4507a9`–`0x4507b3`, signed
    `jge`): `cur_len + arg_len − 1 >= 0x1ffe` reports error **`0x18e70`** (`102000`, `yse.ybn` message
    `文字数が多すぎます`) and returns `-1` (`0x4508ff`–`0x45090e`).
  - Copies `arg_len` bytes to `[text_ctx+0x38]` at offset `cur_len` via memcpy kernel `[0x5b348c]` (`0x4507d3`),
    adds `arg_len` to `text_ctx+0x60` and writes NUL terminator `0` at `[buf + new_len]` (`0x4507e6`–`0x4507ec`).
  - Per character `b` (`0x450810`–`0x4508d8`): `lead = byte [b + 0x5960a0]` (game lead table `0x5970a0`);
    stores style arrays from `text_ctx+0x28`, `+0x2c`, `+0x30`, `+0x31`, `+0x32`, and width word from
    `text_ctx+0x20` into `[text_ctx+0x40]` word array; writes code byte **`'1' + lead`** (`lea eax, [esi + 0x31]`
    at `0x450899` → ASCII `'1'` (`0x31`) for half-width `lead=0`, ASCII `'2'` (`0x32`) for full-width `lead=1`);
    stores horizontal advance word at `[text_ctx+0x48][code_index]` computed as **`requested_width / (2 − lead)`**
    (`ecx = 2 − lead` at `0x4508ab`–`0x4508af`, `mov eax, [edi+4]` width from `text_ctx+4`, `cdq; idiv ecx` at
    `0x4508b5`–`0x4508b6`) — so **1-byte half-width char advances `width / 2`, and 2-byte full-width char
    advances `width`**; increments
    `code_index` (`text_ctx+0x64`). At end writes NUL `0` to code-byte array `[text_ctx+0x3c][code_index]`
    (`0x4508e9`) and returns **`0`** (no yield). Corpus count: **37,774** sites (`[C]`, §11).
- **`RETURNCODE`** `[S, U, C]` (SDK `0x444cd0` / game `0x445bf4`, slot 64 on both builds; body
  `0x444cd0`–`0x444da4`): calls **no argument decoder**. Reads `w0 = args[pc]` directly and:
  1. Stores first dword `w0[0..4]` to **`ctx+0x7ffc`** (`0x444ce8`) and second dword `w0.len` (`[w0+4]`) to
     **`ctx+0x8000`** (`0x444cf4`). These two dwords are later read as integers by `TASKINFO` keywords
     `TEXTLINE` (kw 12 → `ctx+0x7ffc`) and `NEXTVOICE` (kw 13 → `ctx+0x8000`) and returned to `LET`. `[C]` across
     all **34,034** `RETURNCODE` corpus instructions: `argc == 1` on 100%, the `+0x8000` dword is `0`
     (**24,205**) or `1` (**9,829**), and window `type` is `0`.
  2. Appends stream code bytes to code array `[text_ctx+0x3c]` at code index `[text_ctx+0x64]`:
     - If `byte [text_ctx+0x1c]` (`OUTPUTMODE`) is **nonzero**: appends `'C'` (`0x43` at `0x444d19`) if
       `[text_ctx+0x10]` nonzero; appends `'R'` (`0x52` at `0x444d5a`) if `[text_ctx+0x08]` nonzero (also storing
       current `text_ctx+0x20`/`+0x24` words into pitch/style word arrays `+0x40`/`+0x44`); appends `'P'`
       (`0x50` at `0x444d75`) if `[text_ctx+0x0c]` nonzero.
     - If `[text_ctx+0x1c]` is **zero**: appends none of `'C'/'R'/'P'` and sets `byte [text_ctx+0x36] = 1`
       (`0x444d80`).
  3. Always appends `'E'` (`0x45` at `0x444d90`), increments `text_ctx+0x64`, sets `byte [ctx+9] = 1`
     (`0x444d9a`), and returns **`-1`** (`0x444d9e` — task yields while text click-wait flag `ctx+9` is set).
- **`TEXT`** `[S, U]` (handler `0x44b1b4` SDK / `0x44c508` game; **SDK command slot 80, game `ysc.ybn` slot 81**
  per §3.1; `call 0x41ff31` on SDK preceded by `mov eax, 0x50` at `0x44bd` = 80):
  - When `ID` (kw 0, string) is supplied: clears previous text layer's `img+1` byte to `0` (`0x44b21d` via
    `[[text_ctx]+0x34]`), searches text-layer node list by hash (`0x482864` with `0x7fffffff` mask) and
    `strcmp`, sets current text node pointer `[text_ctx]` (`mov [eax], ebp` at `0x44b2f9`) to the matched
    node, and sets new `img+1 = 1` (`0x44b306`). **Never clears pixels** (no pixel `memset` in `TEXT`).
  - Keyword writes verified in handler: kw 1 `OUTPUTMODE` writes `byte [text_ctx+0x1c]` (`0x44b322`); kw 2/3/4
    `CLICKBUTTON`/`CLICKBUTTON2`/`CLICKBUTTON3` write globals `0x596798`/`0x59679c`/`0x5967a0` mapping value `0`
    to `0x3ff` (`0x44b33b`/`0x44b362`/`0x44b389`); remaining `ysc.ybn` `TEXT` keywords (indices verified from
    file): `5/6/7/8/9` `CLICKBUTTON4`/`SKIPBUTTON`/`2`/`3`/`4`, `10 WAIT`, `11 RETURN`, `12 PAGE`,
    `13 CLICKRETURN`, `14 CLICKPAGE`, `15 CLICK`, `16 CLEAR`, `17 AUTORETURN`, `18 AUTOPAGE`, `19 AUTOCLICK`
    (`CLEAR` and page/return keywords drive text stream state — §5 stream codes below).

- **Text step and per-character dispatch** `[S, U]`:
  - Per-character loop **`0x4047b0`** (game **`0x404860`**) inside text step `0x404598` (game `0x404648`).
  - Reads code byte `ch = [code_array + code_index]` where `code_array = [text_ctx+0x3c]` and `code_index =
    [text_ctx+0x6c]`; bounds check `lea esi, [eax − 0x31]; cmp esi, 0x41; ja default_error` (`0x404801`–`0x404807`,
    so only `ch` in `0x31..0x72` passes), then **`mov esi, [eax*4 + 0x56d37c]; jmp esi`** (`0x404809`/`0x404810`
    — index is the **unmodified byte `ch` in `eax`**, not `ch − 0x31`; game table **`0x57037c`** via
    `0x4048b9`). Table entries read directly from PE bytes (`tbl + 4*ch`):
    - `'1'` (`0x31`) → SDK `0x404982` / game `0x404a32` (half-width draw path; calls glyph advance check
      `0x404aa8` and page-full pre-pass `0x404afc` SDK / `0x404b58` game — both instruction starts verified).
    - `'2'` (`0x32`) → SDK `0x40488b` / game `0x40493b` (full-width draw path).
    - `'C'` (`0x43`) → SDK `0x40485e` / game `0x40490e`: sets `byte [text_ctx+0x35] = 1` and dword `[0x7e0a40] = 0`,
      then **returns immediately** (`0x404862`–`0x404873`) **without incrementing `code_index`** (`code_index`
      stays unchanged — matches `click_wait` vector `index: 0, wait_flag: 1`).
    - `'E'` (`0x45`) → SDK `0x404a62` / game `0x404b12`: jumps straight to `inc ecx; mov [text_ctx+0x6c], ecx`
      at `0x404a62` — increments `code_index` by 1 without drawing pixels.
    - `'P'` (`0x50`) and `'p'` (`0x70`) → SDK `0x404828` / game `0x4048d8`: calls zero-fill memset kernel
      `[0x5b3480]` (`0x403184`, call at `0x40483a`) with `(dst = [img+0x90], byte_count = 4*w*h)`, sets
      `x = [text_ctx+0x14] = 0` and `y = [text_ctx+0x18] = 0`, sets `edi = 1` (dirty marker), and jumps to
      `0x404a62` (`code_index += 1`). Default `'3'`, `'c'`, and other bytes in range all point to default error
      stub `0x404874` (`push 1; push 0xdbbaa; call 0x45cb9c` — error code `0xdbbaa` = **900010**), as do
      out-of-range bytes via `ja 0x404874`.
    - `'R'` (`0x52`) and `'r'` (`0x72`) → SDK `0x404812` / game `0x4048c2`: sets `x` (`text_ctx+0x14`) to `0` and
      adds `movsx` word `[text_ctx+0x44] + 2*code_index` (pitch word array) to `y` (`text_ctx+0x18`), then jumps
      to `0x404a62` (`code_index += 1`). Note `0x404a62`/`0x404a6e` path also calls dirty helper `0x408320`
      when `edi != 0`.
- **Page-full pre-pass `0x404afc`** (game **`0x404b58`**, call target verified from game `'2'` path and instruction
  start) `[S, U]`: reads `y = [text_ctx+0x18]`, `pitch_arr = [text_ctx+0x44]`, `code_index = [text_ctx+0x6c]`,
  computes `eax = y + movsx word [pitch_arr + 2*code_index + 2] + 2` (`0x404b19`–`0x404b25` — pitch at next
  index `code_index + 1` plus 2 px margin) and `cmp eax, [img+0x74]` (`img->h`), **`jge 0x404d71`** at `0x404b2c`
  → returns `-1` when **`y + next_pitch + 2 >= h`** (signed `>=`). Also performs horizontal advance check at
  `0x404b4f`–`0x404b62` (`x + char_width + 2` vs `img->w`). On `page_full` return pixels are left unchanged.

**`text_state_vectors.json` (`run_text_vectors.py`, 6/6 groups identical on game in `text_state_vectors_game_diff.json`
`identical_cases: 6, differing_leaves: 0`)** `[U]`:

| Scenario key | Observed result |
| --- | --- |
| `metrics` | `fixed_half` `[8, 20, 8, 20, 1]`, `fixed_full` `[16, 20, 16, 20, 2]`, `proportional_ink` `[6, 8, 6, 8, 3]`, `proportional_blank` `[4, 4, 4, 4, 4]`; `textout_after_same_address_rewrite` = `6` |
| `gdi_object_cache` | first creates GDI objects (`GetDC, CreateDIBSection, ...` 7 calls); `hit` makes **0** calls (`[0, []]`); `bold_change` deletes and recreates |
| `page_clear` (`P,E` on 4×4 buffer `(9,8,7,6)`) | all 16 pixels `[0,0,0,0]`, `index: 2`, `x: 0, y: 0`, `dirty_calls: 2` |
| `click_wait` (`C,E`) | `index: 0`, `wait_flag: 1` (`text+0x35`), pixels unchanged |
| `newline` (`R,E`, line pitch 6) | `x: 0, y: 6`, `index: 2` |
| `page_full_prepass` | `return: "0xffffffff"` (`-1`), `character_pointer: "0x12040100"` (reset to line start), `pixels_unchanged: true` — no auto-clear until page break |

**`SYSTEMINFO`** (game-only command at `ysc.ybn` slot **77**, game handler `0x449594`; absent from SDK static
handler table — SDK slot 77 is `TASK`) `[S, U, C]`:

- Keyword indices in game `ysc.ybn` verified directly from file bytes (5 keywords): `0 SCRIPTFILE`,
  `1 SCRIPTNUM`, `2 TEXTNUM`, `3 NO`, `4 LET`. Handler reads `kw_table` and `arg_int`/`arg_str` slots.
- Static machine-code semantics `[S]` (`0x449594` disassembly):
  - `SCRIPTNUM` (kw 1): returns dword **`[0x7e44a0]`** — the **YSTL script manifest count** (total script count,
    not the current script number). Stored to `LET`.
  - `TEXTNUM` (kw 2): checks `1 <= NO <= [0x7e44a0]` using `NO` (kw 3); if in range returns dword at
    `[[0x7e4584] + 4*NO − 4]` (the per-script `text_count` array written by game `YSTL` `New20` loader
    `0x456ac0` from each 20-byte tail's 5th `u32`, indexed `NO − 1`); out of range returns `0`. Stored to `LET`.
  - `SCRIPTFILE` (kw 0): looks up script path string in manifest path table `[0x7e4580]` at `NO − 1` (empty
    string `0x7e989c` when `NO` out of range) and copies it to the `LET` string target. Returns `0` on success.
- **`[U]` harness boundary — no successful `[U]` return vector exists in `p2_remaining_commands_game.json`:**
  all 3 recorded `SYSTEMINFO` cases (`NO+LET+SCRIPTNUM`, `NO+LET+TEXTNUM`, `LET+SCRIPTFILE` — exact JSON keys)
  have **`ret: null`**, `external.fault: "read"`, and `vars.LET = -999` (`LET` unchanged). The harness hits an
  unmapped external memory read before `LET` completes, so the behaviour above is stated on `[S]` static
  disassembly and not mislabelled as an executed Unicorn return value.
- **Corpus sites `[C]`:** exactly **5** sites, all in `es_text.yst` (`yst00028`, YSTL index 28): verified via
  YSTB parse at `(pc, line)` = `(2046, 3606)` (`kw 1 + LET`), `(2235, 3852)` (`kw 1 + LET`), `(2254, 3890)`
  (`kw 0 + NO + LET`), `(2255, 3891)` (`kw 2 + NO + LET`), `(2288, 3940)` (`kw 2 + NO + LET`) — source lines
  **L3606–L3940**. Used for script `KIDOKU` read-tracking queries.

---

## 6. Control flow and task scheduler [S, U, P]

### 6.1 Flow commands [S, U, P]

IF/LOOP stacks live in `ctx` (§2.1). Overflow of `0x18ce0` (`101600`, `yse.ybn` nesting-limit message)
returns `-1` from the handler, **with different exact thresholds per stack** (verified `[S]` in
disassembly and `[U]` in Unicorn on SDK):

- **IF and LOOP stacks: maximum 64 active levels** — handler increments depth byte first and tests
  signed **`>= 64`** (`cmp edx, 0x40; jge` at `0x43e816`/`0x43e819` SDK for `IF` after `inc`/`mov` at
  `0x43e80b`–`0x43e810`; `LOOP` post-increment check at `0x44045e` region). At `pre_depth = 63` the
  handler writes slot 63, sets depth to `64`, and returns `-1` (`0x18ce0`); tested values `pre_depth = 63` gave
  `depth_after = 64` and `ret = -1` for both `IF` (`cmd 30`) and `LOOP` (`cmd 41`).
- **GOSUB stack: maximum 63 successfully pushed frames via `GOSUB` itself** — `GOSUB` reads depth with
  `movsx ecx, byte [ctx+0x24d]` (`signed8`, signed old depth `pre_D`) at `0x43dde9` (SDK) / `0x43eac5`
  (game) before any `ctx` write in the handler, computes `lea edi, [ecx+1]` (`0x43ddf0` / `0x43eacc`), and
  tests `cmp edi, 0x40` (`64`), `je` at `0x43ddf6` (SDK) / `0x43ead2` (game) —
  **equality `je` on `pre_D + 1 == 64` (`pre_D == 63`)**, not `jge`. On that branch (`0x43e206` SDK /
  `0x43eee2` game) `GOSUB` calls reporter `0x45cb10` / `0x45eef0` with code `0x18ce0` (`101600`), returns
  `-1`, and performs **zero writes to `ctx`** (no GOSUB frame-array stores, no parameter-slot or
  presence-flag writes, `ctx[0x24d]` stays `63`, `ctx->pc` unchanged — verified `[U]` both builds with real
  reporter code and only the modal popup stubbed: `ctx_writes = []`, `stop_byte = 1`). For `pre_D` = `0`…`62`
  it writes frame index `pre_D` and increments `ctx[0x24d]` to `pre_D + 1` (`1`…`63`). For `pre_D == 64`
  (reachable via `TASK[SCRIPTPOS=...]`, §15.6.2) `pre_D + 1 = 65 != 64` passes the `je` and `GOSUB` pushes
  slot index `64` (`ctx[0x24d]` → `65`, returns `0` on label match); full behavior for `pre_D` `64`…`255` is
  tabulated in §15.6.2.
How `LV` (`n`) is read by `IFBREAK`/`IFCONTINUE`/`LOOPBREAK`/`LOOPCONTINUE` `[S]` (shown at `IFBREAK`
`0x43e8d2`–`0x43e8ea`): decoder (`0x41ff31`) zeroes 100 bytes at `0x660ca0` (`0x41ff37`–`0x41ff44`) and
stores keyword position `bl` (`1..argc`) at byte `[0x660ca0 + kw_index]` (`0x41ffde`). Handler reads
`pos = byte [0x660ca0]` (`kw_table[kw_index=0]`, holding `kw_pos` of `LV`); if `pos == 0` (`LV` absent)
`n = 1`; if `pos != 0` it loads `kw_val` from `qword [pos*8 + 0x660280]` and uses `kw_val` only when signed
`kw_val > 0` (`test edx, edx; jg` at `0x43e8e4`–`0x43e8e6`), falling back to `n = 1` when `kw_val <= 0`.
Decoder `kind = 1` on `LV` rejects `LV < 0` before handler entry (§4.1), so script code only ever produces
`n = 1` (`LV` omitted or `LV = 0`) or `n = LV >= 1`.

All handler addresses below are paired SDK / game command-handler entries (§3.1); internal instruction
addresses cite SDK machine code unless paired. Behavior is `[S, U]` (static disassembly plus Unicorn
execution in `flow_command_vectors.json` and `flow_sequence_vectors.json` on both builds, 21/21 and
12/12 cases `identical` in their `*_game_diff.json` files).

| Command (SDK / game handler) | Behavior `[S, U]` |
| --- | --- |
| `IF` (`0x43e7c0` / `0x43f49c`) | Writes slot `D = if_depth` (`byte [ctx+0xa]`) before incrementing: `if_pc = current_pc` (`[0x7e04d8]` SDK) to `ctx + 4*D + 0x4c` (`0x43e7d9`), loop-depth snapshot `ctx[0x550]` to `ctx + D + 0x0b` (`0x43e7ee`), `endif_pc = window[2].len` (`[ebx+0x1c]`) to `ctx + 4*D + 0x14c` (`0x43e7ff`). Increments `if_depth` (`0x43e810`); `>= 64` → `0x18ce0` and `-1`. Evaluates window 0 (`type` byte `[w+2]` via `call [edx*4 + 0x7e0630]` at `0x43e82c` with `len` `[w+4]` and `expr_pool + off`); if `eax \| edx == 0` sets `ctx->pc` (`+0x8010`) to `window[1].len` (`[ebx+0x10]`) when nonzero else `endif_pc` (`0x43e83a`–`0x43e852`); true leaves scheduler-advanced `ctx->pc`. Returns `0`. |
| `IFEND` (`0x43e9cc` / `0x43f6a8`) | `if_depth == 0` → reports `0x18bb4` (`101300`) and returns `-1` (`0x43e9d8` guard; game `0x43f6b4`). Else `if_depth--`, zeroes popped `endif_pc` slot `ctx + 4*(L−1) + 0x14c`, leaves `ctx->pc` at scheduler-advanced next instruction, returns `0`. |
| `ELSE` (`0x439418` / `0x439490`) | `if_depth == 0` → reports `0x18bb4` and returns `-1` (`0x439424` `test eax, eax` / `0x439426` `je`). At `depth > 0`: `argc == 0` (`byte [type_arr + [0x7e04d8]] == 0`) returns `0` with no action (`0x43943c`–`0x439444`). Else evaluates window 0 (`0x43947c`); on false jumps `ctx->pc` to window 1 `len` (`[edi+0x10]` copied to `[0x65fda4]` at `0x439469`) if nonzero else current level's `endif_pc` at `[ctx + 4*depth + 0x148]` (`0x439499`–`0x4394a4`, equal to `+0x14c + 4*(depth−1)`); on true falls through. Returns `0`; never pops `if_depth`. |
| `IFBLEND` (`0x43e880` / `0x43f55c`) | Jumps `ctx->pc` to current level's `endif_pc` without popping; `if_depth == 0` reports `0x18bb4` and returns `-1` (`ifblend_depth0` vector). |
| `IFBREAK` (`0x43e8c0` / `0x43f59c`) | `n` per rule above; `d = if_depth − n + 1` (`sub ecx, edx; inc ecx` at `0x43e8f8`–`0x43e8fa`); `d == 0` → `0x18bb4` and `-1` (`0x43e8fb` `je`). For `d != 0`: sets `if_depth = d` (byte, `movsx ecx, cl` sign-extends `d` for indexing), `ctx->pc = dword [ctx + 4*d + 0x148]` (target `endif_pc`, equal to `+0x14c + 4*(d−1)`), and `loop_depth = byte [ctx + d + 0xa]` (`= ctx[0xb + (d−1)]` IF-entry loop snapshot), returns `0`. Vector `ifbreak_n2` (`if_depth = 3`, `loop_depth = 7`, `LV = 2` → `d = 2`, `endif_pc` at `ctx+0x150` = `0x2222`, loop snapshot at `ctx+0xc` = `5`) yields `pc: 8738`, `if_depth: 2`, `loop_depth: 5`. |
| `IFCONTINUE` (`0x43e948` / `0x43f624`) | Same `n` rule and `d = if_depth − n + 1` (`d == 0` → `0x18bb4`, `-1` at `0x43e9a9`). Sets `if_depth = d`, `ctx->pc = dword [ctx + 4*d + 0x48]` (target `if_pc` `+0x4c + 4*(d−1)` at `0x43e98c`), restores `loop_depth = byte [ctx + d + 0xa]` (`0x43e996`–`0x43e99b`), then decrements `if_depth` to `d − 1` (`dec eax` / store at `0x43e9a1`–`0x43e9a2`) so re-executing `IF` pushes that level again. Vector `ifcontinue_n2` (`if_pc` at `ctx+0x50` = `0x1111`) yields `pc: 4369`, `if_depth: 1`, `loop_depth: 5`. |
| `LOOP` (`0x440384` / `0x441060`) | Decodes command slot `0x29` (41) at `0x440387`. Evaluates `limit` (i64) from window 0 (`type` `[0x65fc04]`, `len` `[0x65fda4]`, `off` `[0x65ff44]` via `call [type*4 + 0x7e0630]` at `0x4403f7`); reads `exit_pc` (`LOOPEND` index) from window 1 `len` (`[0x65fda8]` at `0x4403d3`). Stores at 0-based slot `D_old` (`L_new = D_old + 1`): `exit_pc` to `+0x694 + 4*D_old`, `body_pc = pc + 1` to `+0x594 + 4*D_old`, `if_depth` snapshot byte `ctx[0xa]` to `ctx + 0x551 + D_old` (`0x4403cc`), `counter = 1` at `+0x798 + 8*D_old`, `limit` at `+0x998 + 8*D_old`; increments `loop_depth` (`0x440455`). New `loop_depth >= 64` → `0x18ce0`, `-1`. If `limit == 0` (low/high dword OR == 0): zeroes `counter` and `limit` and sets `ctx->pc = exit_pc` (`0x44049f`–`0x4404a6`), so `LOOPEND` runs immediately and pops (body runs **0** times). Otherwise leaves `ctx->pc` untouched (scheduler had already advanced it past `LOOP`). Returns `0`. |
| `LOOPEND` (`0x440620` / `0x4412fc`) | `loop_depth` `L == 0` → reports `0x1a658` (`108120`, `yse.ybn` message `LOOPEND に対応する LOOP がありません。`) and returns `-1` (`0x4406fb`–`0x440713`). Reads `limit` at `[ctx + 8*L + 0x990]` (`= +0x998 + 8*(L−1)`) and `counter` at `[ctx + 8*L + 0x790]` (`= +0x798 + 8*(L−1)`). Continues when `limit == -1` as i64 (`lea ecx,[ebp+1]; lea edx,[ebx+1]; or ecx,edx; je` at `0x440647`–`0x44064f`) or signed 64-bit `counter − limit < 0` (`sbb` + `jl` at `0x440665`–`0x44066b`): increments `counter` (`add`/`adc` at `0x4406b1`), sets `ctx->pc = body_pc` (`[ctx + 4*L + 0x690]` at `0x4406cc`), restores `if_depth = byte [ctx + L + 0x550]` (`0x4406d9`–`0x4406e1`, i.e. snapshot byte `ctx[0x551 + (L−1)]`). Otherwise (`counter >= limit` signed): pops (`loop_depth = L − 1`), zeroes popped `counter`, `limit`, and `body_pc` slots, leaves `ctx->pc` and `if_depth` unchanged, returns `0` (`0x44066d`–`0x4406b0`). |
| `LOOPBREAK` (`0x4404d8` / `0x4411b4`) | Same `n` rule and `d = loop_depth − n + 1`; `d == 0` → `0x18bb4` and `-1` (`0x44051b` `je`); `d != 0`: sets `loop_depth = d`, `ctx->pc = exit_pc` of slot `d` (`[ecx + edx*4 + 0x690]` = `+0x694 + 4*(d−1)` at `0x440526`), restores `if_depth` from loop snapshot `byte [ctx + edx + 0x550]` (`0x440533`–`0x44053b`), zeroes that slot's `counter` and `limit` (`+0x790/+0x798` and `+0x990/+0x998` via `edx` index), leaves `body_pc` intact; returns `0`. Vector `loopbreak` (`loop_depth = 2`, `LV = 1` → `d = 2`, slot `exit_pc` at `ctx+0x698` = `0x3000`) jumps to `0x3000` (`12288`) with `counter`/`limit` cleared and `loop_depth` still `2` (the `LOOPEND` at `0x3000` then pops it; `loopbreak_from_entry` shows post-`LOOPEND` `depth: 0`). |
| `LOOPCONTINUE` (`0x440590` / `0x44126c`) | Same `n` rule and `d = loop_depth − n + 1` (`d == 0` → `0x18bb4`, `-1`). Sets `loop_depth = d`, `ctx->pc = exit_pc` of slot `d` (`0x4405d9`), restores `if_depth` from loop snapshot (`0x4405e6`–`0x4405ee`), and keeps `counter`/`limit` unchanged so the `LOOPEND` at `exit_pc` runs its normal counter test (`loopcontinue` keeps `counter: 4`, `limit: 9`, `pc` `12288`). Returns `0`. |
| `GO` (`0x43dc28` / `0x43e904`) | Pre-bound label index in window 0 `len` high nibble `0x10000000` (`(len & 0xf0000000) != 0` → index `len & 0x0fffffff`); else string-evaluates label and resolves via `0x4499c4` (miss → `0x1a694` = `108180`, returns `-1`). Sets `if_depth` and `loop_depth` to label record base depths (`rec+0xe`/`rec+0xf`) plus active GOSUB-frame base snapshots when GOSUB depth `g > 0`; rejects `>= 64` with `0x18ce0`. Sets `ctx->pc` to label `pc` and reloads script tables on cross-script jump (`[0x7e04d4]` SDK). Returns `0` on success (`go_same_script_in_gosub`, `go_cross_script` vectors). |
| `GOSUB` (`0x43ddc8` / `0x43eaa4`) | Push GOSUB frame (at most **63** successfully pushed frames via `GOSUB` itself; `pre_D == 63` rejected with **zero `ctx` writes** before parameter fill), fill or clear parameter slots and presence flags (`+0x7a7c + 11*D_new + pos`) for all positions `pos = 1`…`10` (`kw_table` base `0x660ca0`, float base `0x660caa`, string base `0x660cb4`), resolve label and jump; exact 5-step order, slot formulas, and `pre_D` boundary rules below and in §15.6.2. |
| `RETURN` (`0x444948` / `0x445868`) | **No GOSUB frame (`ctx+0x24d == 0`):** if `ctx[8] == 0` unlinks current task node (`0x449f14` / game `0x44b268`) and returns `-1`; if `ctx[8] != 0` reports `0x18bb4` and returns `-1` without unlinking (`p0_flow_let_ops_vectors.json` group `return_without_frame` sub-keys `no_frame_task_unlinked` / `no_frame_ctx8_set` — group identical on game). **With frame:** decrements GOSUB depth, writes supplied `RINT`/`RFLT`/`RSTR` values and present flags into caller receive slots (§2.1), restores caller `pc` and (if cross-script) script tables, and **does not restore IF/LOOP depths** (`with_frame_depths_kept` keeps IF `7`, LOOP `8`; `gosub_go_cross_script_return` restores script `2` and `pc` `257`). Returns `0` on normal return. |

**GOSUB exact step order and stack frame (`[S, U]`, verified in both PEs and on both builds in Unicorn):**

Exact execution order of `GOSUB` (`0x43ddc8` SDK / `0x43eaa4` game; stack frame `sub esp, 0x14`
after four `push`es = `0x24` bytes on stack below return address; target `ctx` is read from
global `[0x7e04c4]` SDK / `[0x7e4474]` game — in `TASK` step-2 resolve target `ebx` differs from
`GOSUB`'s fixed global `[0x7e04c4]`):

1. **Decode arguments:** `mov eax, 0x1d; call 0x43e2e5` at `0x43ddcf`/`0x43ddd4` SDK (game
   `mov eax, 0x1d` at `0x43eaab`, `call 0x43efc1` at `0x43eab0`), `eax` = 29 = command slot of
   `GOSUB`. Decoder return `al` is sign-extended (`movsx eax, al` at `0x43ddd9` / `0x43eab5`);
   non-zero (`test eax, eax; jne` at `0x43dddc` / `0x43eab8`) jumps to `0x43e1d0` / `0x43eeac` (`mov eax, 0xffffffff`)
   returning `-1` with no `ctx` stack or parameter-slot writes.

2. **Depth check before any `ctx` write** (`0x43dde4`–`0x43ddf6` SDK / `0x43eac0`–`0x43ead2`
   game): reads `ecx = movsx byte [ctx+0x24d]` (signed `pre_D`); if `pre_D + 1 == 64` (`cmp edi, 0x40`,
   `je` at `0x43ddf6` / `0x43ead2`) jumps to `0x43e206` / `0x43eee2`, which pushes `0x40`,
   string pointer from `[SCRIPT_INFO + 0x74]` (`0x43e20b`–`0x43e211` SDK), `1` (`flag = 1`, sets
   stop byte `1` inside `0x45cb10`/`0x45eef0`), and code `0x18ce0` (`101600`), calls the
   reporter, and returns `-1` at `0x43e1d0` / `0x43eeac` with **zero `ctx` writes** (`[U]`
   memory-write hook on `ctx`: `ctx_writes = []`, `ctx[0x24d] = 63`, `ctx->pc` unchanged; global
   stop byte becomes `1`).

3. **Fill or clear parameter slots and presence flags** (reached only when `pre_D != 63`; writes
   every position `pos = 1`…`10` in one of the branch shapes below; full slot/flag formulas and
   all EIPs in §2.1 `GOSUB argument slots`):

   - Branch 3a (`argc_byte == 1 && kw_table[0] != 0`): `argc_byte` is `byte [0x7e04dc]` (SDK) /
     `[0x7e448c]` (game) written by the decoder (`0x43ddfc`/`0x43de03`–`0x43de06` SDK,
     `0x43ead8`/`0x43eadf`–`0x43eae2` game). Jumps to `0x43e1ed` (SDK) / `0x43eec9` (game),
     tests `byte [kw_table]` (`0x660ca0` / `0x662a40`): if nonzero, `ebp = 1` (`0x43e1fc` /
     `0x43eed8`) and jumps to the tail-clear check (`0x43dfee` / `0x43ecca` via `jmp 0x43dfee`
     at `0x43e201` / `jmp 0x43ecca` at `0x43eedd`), entering the **tail-clearing loop** directly
     for `pos = 1`…`10` (`TAIL` stores at `0x43e03c`/`0x43e043`/`0x43e04a`/`0x43e051`/`0x43e073`
     SDK, `0x43ed18`/`0x43ed1f`/`0x43ed26`/`0x43ed2d`/`0x43ed4f` game). Zero main-pass stores
     execute on this branch (`[U]` verified both builds). If `kw_table[0] == 0` (`je 0x43de0c`
     at `0x43e1f6` / `je 0x43eae8` at `0x43eed2`), it falls through to Branch 3b's pre-scan.
   - Branch 3b (all other `pre_D != 63` entries): reverse pre-scan `0x43de0c`–`0x43de33` (SDK) /
     `0x43eae8`– `0x43eb0f` (game) scans `eax` from `10` down to `1` until
     `kw_table[pos] + kw_table[10+pos] + kw_table[20+pos] != 0`; on find, `inc eax` (`0x43e1e7`
     SDK / `0x43eec3` game) yields `EAX = k + 1` where `k` is the largest such `pos`; if none
     found (`eax` reaches `0`), `mov eax, 0xb` at `0x43de35` sets `EAX = 11` (`cmp eax, 1; jle 0x43e1dd`
     at `0x43de3a` is not taken since `11 > 1`). Main pass starts at `mov ebp, 1` (`0x43de43`)
     and loops while `ebp < EAX` (`cmp ebp, eax; jl` at `0x43dfe2`/`0x43dfe4` SDK / `0x43ecbe`/`0x43ecc0`
     game). Thus when `k` keywords positions exist (`k` = highest supplied `pos` in `1`…`10`),
     main pass visits `pos = 1`…`k`;
     **when no group is supplied at any `pos` (`EAX = 11`), main pass also visits all `pos = 1`…`10`**
     (`[U]` verified). At each main-pass `pos` it tests in priority order:
     - `kw_table[pos]` (`PINT`, `0x43de67`): loads `i64` from `arg_int[kw_table[pos]]` (`[kw*8 + 0x660280]`
       and `+0x660284` at `0x43de92`/`0x43de99`, game base `0x662020`) into
       `+0xba0 + 88*D_new + 8*pos` (`0x43dea0`/`0x43dea7` SDK, `0x43eb7c`/`0x43eb83` game) and
       sets present flag `1` (`0x43deb2` / `0x43eb8e`), with signed `D_new = pre_D + 1`;
     - `kw_table[10 + pos]` (`PFLT`, `0x43debf`): evaluates expression index
       `kw_table[10 + pos]` via evaluator `call [0x7e064c]` (`0x43df9e` SDK: args
       `[0x65fda0 + 4*idx]` `len_arr` and `[0x660960 + 4*idx]` `expr_ptr`) / `call [0x7e4600]` (`0x43ec7a`
       game: args `[0x661b40 + 4*idx]` and `[0x662700 + 4*idx]`) and stores `double` via `fstp`
       to `+0x21a0 + 88*D_new + 8*pos` (`0x43dfc7` / `0x43eca3`) plus flag `1` (`0x43dfd2` /
       `0x43ecae`);
     - `kw_table[20 + pos]` (`PSTR`, `0x43dece`): copies `arg_str[kw_table[20 + pos]]` (`[kw*4 + 0x660b00]`
       at `0x43defc` / `0x43ebd8` with base `0x6628a0` on game) via helper `0x43e234` /
       `0x43ef10` (`0x43df03` / `0x43ebdf`) into the slot at `+0x37a0 + 44*D_new + 4*pos` (`lea`
       `0x43def5` / `0x43ebd1`) and sets flag `1` (`0x43df11` / `0x43ebed`);
     - Omitted (all three zero): zeroes both dwords of `PINT` (`0x43df3f`/`0x43df46` SDK /
       `0x43ec1b`/`0x43ec22` game) and `PFLT` (`0x43df4d`/`0x43df54` / `0x43ec29`/`0x43ec30`)
       slots and flag byte (`0x43df86` / `0x43ec62`), and if the existing `PSTR` pointer slot (`0x43df6f`
       / `0x43ec4b`) is non-NULL writes `byte [ptr] = 0` (`0x43df7a` / `0x43ec56`),
       **leaving the pointer slot value itself unchanged**.

     After main pass `ebp = k + 1` (or `11`), tail-clearing loop (`0x43dff7`–`0x43e07f` SDK /
     `0x43ecd3`– `0x43ed5b` game) runs iff `ebp <= 10` (`cmp ebp, 0xa; jg` at `0x43dfee`/`0x43dff1`
     SDK, `0x43ecca`/`0x43eccd` game — `jg` skips straight to step 4 at `0x43e081`/`0x43ed5d`
     when `ebp == 11`, including the no-keywords case) and clears `pos = k+1`…`10` (`TAIL` EIPs
     listed in Branch 3a). Final memory at overlapping addresses for out-of-range `D_new`
     follows exact execution order: main pass `pos = 1`…`k` interleaved per position, then tail
     pass `pos = k+1`…`10` (or tail `pos = 1`…`10` alone on Branch 3a).

4. **Resolve target label** (`0x43e081`–`0x43e0bf` SDK / `0x43ed5d`–`0x43ed9b` game): loads
   `kw0 = byte [kw_table]` (`edx`); computes `(op_arr[kw0] << 8) + type_arr[kw0]` (`mov eax, [edx*4 + 0x6600e0]`,
   `shl eax, 8`, `add eax, [edx*4 + 0x65fc00]`, `jne 0x43e0c5` at `0x43e088`–`0x43e099` SDK;
   game `op_arr` `0x661e80`, `type_arr` `0x6619a0` at `0x43ed64`–`0x43ed75` → `jne 0x43eda1`).
   If nonzero, `eax` (computed as `(op << 8) + type`) is used directly as the label-table index
   without a lookup call (`jne 0x43e0c5` jumps straight to `mov ebx, [0x7e073c]`). Otherwise
   string-scans `arg_str[kw0]` (`edi = [kw0*4 + 0x660b00]`) for NUL to get its length `edx` and
   calls `0x4499c4` (`call` at `0x43e0b8` with `eax = edi` string pointer, `edx` length) SDK /
   `0x44ad18` (`0x43ed94`) game. Miss (`test eax, eax; jl` at `0x43e0bd`/`0x43e0bf` SDK,
   `0x43ed99`/`0x43ed9b` game) jumps `0x43e1c0` / `0x43ee9c`, reporting `0x1a694` (`108180`) and
   returning `-1` via `0x43e1d0` / `0x43eeac`. Parameter slots from step 3 have
   **already been written** on this label-miss path (`[U]`: `pre_D = 62` with missing label
   reports `108180` after step 3 writes, whereas `pre_D = 63` stops at step 2 and reports
   `101600`).

5. **Push GOSUB frame and jump** (`0x43e0c5`–`0x43e150` label load + stores, `0x43e0db`–`0x43e150`
   stores; game `0x43eda1`–`0x43ee2c`): reads label record `eax = [label_table + 4*eax]` (`[0x7e073c]`
   SDK / `[0x7e46f0]` game), target `pc` `edi = [eax + 8]` (`0x43e0ce`), target script id
   `bx = word [eax + 0xc]` (`0x43e0d1`). Loads `ctx` from `[0x7e04c4]`/`[0x7e4474]` and re-reads
   `ebp = movsx byte [ctx+0x24d]` (**signed** `pre_D` at `0x43e0db` / `0x43edb7`). Stores in
   this exact order:
   - `ret_pc = [0x7e04d8] + 1` (`mov eax, [0x7e04d8]` at `0x43e0e2` / `0x43edbe`, `inc eax` at
     `0x43e0e7` / `0x43edc3`, `u32` store to `+0x2d0 + 4*ebp` at `0x43e0e8` / `0x43edc4`);
   - `ret_script` (`word [ctx+0x8028]` to `+0x3d0 + 2*ebp`, `0x43e0fc` / `0x43edd8`);
   - `line = [ctx+0x8024][pc_global]` (`pc_global` = unincremented `[0x7e04d8]`/`[0x7e4488]`
     reloaded at `0x43e10a` / `0x43ede6`, line table dword load `0x43e116`/`0x43edf2`, store to
     `+0x450 + 4*ebp` at `0x43e119` / `0x43edf5`);
   - `if_snap = byte [ctx+0xa]` (to `+0x24e + ebp`, `0x43e129` / `0x43ee05`);
   - `loop_snap = byte [ctx+0x550]` (loaded from `[ctx+0x550]` via `movzx eax, byte [edx+0x550]`
     at `0x43e136` / `0x43ee12`, stored to `+0x28e + ebp` at `0x43e13d` / `0x43ee19`);
   - `inc byte [ctx+0x24d]` (`0x43e14a` / `0x43ee26`) and `ctx->pc = label_pc` (`mov [edx+0x8010], edi`
     at `0x43e150` / `0x43ee2c`).

   Reloads script tables when target script differs from `word [ctx+0x8028]` (`cmp eax, ebx; je`
   at `0x43e15d`– `0x43e15f` SDK; `0x43e161`–`0x43e1b3` SDK / `0x43ee3d`–`0x43ee8f` game reload
   block). IF and LOOP depths are **not** reset on entry for normal in-range `pre_D` (`gosub_return_sequence`
   keeps `if_depth: 3, loop_depth: 4`). Returns `0` on success. For out-of-range `pre_D`,
   overlapping frame stores alias neighboring fields — e.g. at `pre_D = 64`, `line` writes to
   `+0x550` **before** `loop_snap` is loaded from `[ctx+0x550]`, so `loop_snap` reads
   `line & 0xFF` (measured `123`, not initial `loop_depth` `4`), and at `pre_D = 255` (`ebp = -1`)
   `if_snap` overwrites `ctx+0x24d` with `byte [ctx+0xa]` before `inc byte [ctx+0x24d]`
   (measured `3` → `4`, not `0`; full table and read/write traces in §15.6.2).

`RETURNBREAK` is `0x4905c0` (SDK) / `0x445bf0` (game) (`xor eax, eax; ret`). `TASK` / `TASKEND` spawn/end tasks
(`TASK` `0x4484f0` SDK / `0x449690` game, `TASKEND` `0x449c90` SDK / `0x44afe4` game — `TASK` is SDK slot 77 / game slot
78, `TASKEND` is SDK slot 78 / game slot 79 per §3.1).

Boundary behavior `[S, U]`:

- `LV = 0` (or omitted) selects `n = 1`: on `IFBREAK`/`IFCONTINUE` `d = depth` (unchanged `if_depth`),
  jumping to current top `endif_pc`/`if_pc` and restoring loop snapshot; on `LOOPBREAK`/`LOOPCONTINUE`
  `d = loop_depth`, targeting the innermost loop. In `flow_command_vectors.json` the `*_n0` harness
  vectors set only `ctx[0xa]` (or `ctx[0x550]`) and leave target `endif_pc`/`exit_pc` slots at the
  harness's initialized `0x100` (`ifbreak_n0`/`ifcontinue_n0` record `pc: 256, if_depth: 3, loop_depth: 0`;
  `loopbreak_n0`/`loopcontinue_n0` record `pc: 256, if_depth: 0, loop_depth: 2`), so
  their `pc` reflects pre-seeded slot memory rather than a special `n = 0` no-op path.
- `n = depth + 1` gives `d = 0` → clean error `0x18bb4` (`101300`) and return `-1` (guard `d == 0` is the
  only bounds check besides `n <= 0` fallback). For `n > depth + 1` (`d < 0`) the handlers test only
  `d == 0` (`je`), so negative `d` writes byte-truncated depth and indexes stack arrays at negative
  offsets — **out-of-bounds stack corruption `[S]`**, not a clean unwind. Script `LV` cannot pass
  negative values through decoder `kind = 1` (§4.1).

**Port policies `[P]`** (`crates/yu-vm/src/vm/handlers/control/gosub.rs` `op_return` and flow helpers):
`op_return` truncates `if_stack`/`loops` to `frame.if_depth`/`frame.loop_depth` on `RETURN` (unlike
engine non-restoration above) and returns `Finish` when task frame count ≤ 1; port `LOOP` uses shared
`canonical_loop_limit` / `loop_continues` (`−1` infinite, `0` skip, `≤−2` run once — matching engine)
and `apply_if_break`. Port diagnoses invalid break/continue levels safely rather than emulating
out-of-bounds writes.

Unicorn evidence summary `[U]` (`reverse/evidence/`):

- `flow_command_vectors.json`: **21 cases**, **21/21 identical** on game
  (`flow_command_vectors_game_diff.json` `identical_cases: 21, differing_leaves: 0`). `loop_3` records `pc: 256, body:
  257, exit: 12288, counter: 1, limit: 3, if_snapshot: 4, return_code: 0`; `loop_0` records `pc: 12288, counter: 0,
  limit: 0, loop_depth: 1` (popped by the
  `LOOPEND` that follows).
- `flow_sequence_vectors.json`: **12 cases**, **12/12 identical** on game
  (`flow_sequence_vectors_game_diff.json` `identical_cases: 12, differing_leaves: 0`):
  `loop_3_full_cycle` steps through counters `1, 2, 3` then pops (`depth` returns to `0`);
  `loop_0_entry_exit` runs body **0** times and ends `depth: 0`; `loop_minus2_one_iteration` runs body
  **1** time then pops (`depth` `0`); `loop_minus1_infinite` keeps stepping without pop.
- `p0_flow_let_ops_vectors.json`: **3/4 groups identical** on game (`loopend`,
  `if_break_else_ifblend`, `return_without_frame`); the single differing group `let_ops` has one
  differing leaf, the `#DE` fault instruction address `0x4606c9` SDK vs `0x462b29` game (§15.3.1).

### 6.2 Task scheduler transitions [S, U]

Scheduler loop `0x404208` (SDK) / `0x4042b8` (game) with task-manager pointer in `eax`. Task nodes are
doubly-linked (`+0x8` prev, `+0xc` next, `+0x10` manager, `+0x34` context; manager count `+0x20`).
`0x404578(root, index)` is 1-based walking `+0xc` — scheduling runs **tail to head**.

- Task whose context timestamp (`ctx+0/+4`) equals frame timestamp (`[0x7e0158]`/`[0x7e015c]` SDK) is
  skipped as already run. Current task context/node globals `[0x7e04c4]`/`[0x7e04c8]` (SDK).
- Handler return byte `al` is written to byte `[0x7e0274]` after every handler call (`0x404372` SDK);
  the loop continues to the next instruction only when **both** `byte [0x7e05e8]` (SDK) / `[0x7e459c]`
  (game) is `0` (checked at `0x404377`–`0x404380`) **and** `[0x7e0274]` is `0` (`0x404326`–`0x40432b` on
  the next pass, or `[0x7e05e8]`/`[0x7e0274]` checks at `0x404387`–`0x4043a0`). Either a nonzero
  handler return byte or a nonzero abort flag byte (`0x7e05e8`/`0x7e459c` — set by `END` or by any
  `flag=1` error reporter call, including A-type expression errors that left decoder return `0`)
  branches to slice exit `0x404506` and ends that task's instruction slice (§4).
- Decrements `ctx+0x8008` at `0x4042ba` and skips dispatch while `ctx+0x8008 + ctx+0x800c != 0` (`0x4042fb`):
  `WAIT FRAME=2` makes task skip one pass and run when counter reaches 0. Text click-wait (`ctx+9`) skips
  until cleared by text engine. `TASKEND` unlink helper `0x449f14` handles head/middle/tail and manager
  count.
- **Task creation and Z insertion** (`0x457c44` SDK / `0x459df4` game): node inserted by signed 64-bit Z
  key at `node+0x28/+0x2c` (strict `<` — insert before first node with strictly greater key; no separate
  priority field). Startup task node created at `0x45909e` has `Z=100`; `TASK` without `Z` uses `Z=1`.
  Equal-Z nodes keep creation order head-to-tail, so **tail-to-head pass runs newer equal-Z tasks first**
  (vector `task_z_insertion`: `T`,`U` default `Z=1`, `V=50`, `W=200`, `X=−5` plus startup node produce
  head-to-tail `X,T,U,V,W` and scheduled order `W,V,U,T,X`). Port orders by descending Z, then
  descending `seq` (`insert_sorted`/`sort_nodes`).

`scheduler_vectors.json` (`run_scheduler_vectors.py`): six real-scheduler vectors stubbing only time
source `0x56d3dc`, cursor poll `0x56d3a0` (returns `(0,0)`), and text step `0x404598` (returns `0`):
base order `C→B→A`; timestamp equality skips `B` (`0x404288`–`0x404296`); `WAIT 2/1/0` skip/run; click
wait removes `B` from ready set; unlink helper removes middle node; hand-inserted head node runs
`C→B→A→D` (tests traversal, not `TASK` insertion).
