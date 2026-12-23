# Port Contracts and Emergency Screen (Volume 15)

Final answers to six pixel/allocation questions, Switch port implications, and the verified emergency (camouflage)
screen script flow and port mapping.

← Previous: [14 — Corpus & SDK Manual](14-corpus-and-sdk-manual.md)  
[Index](../RE-EUPHORIA.md) · Next: [16 — Cross-Build & Errors](16-cross-build-and-error-semantics.md) →

## Contents

- [§10 Six semantic questions — final answers](#10-six-semantic-questions--final-answers-s-u-c)
- [§13 Implications for the Switch port, including the emergency screen](#13-implications-for-the-switch-port-including-the-emergency-screen-s-u-c-p)
- [§13.1 Emergency (camouflage) screen: verified script flow and port mapping](#131-emergency-camouflage-screen-verified-script-flow-and-port-mapping-c-p)

## 10. Six semantic questions — final answers [S, U, C]

| Question | Answer (0.474 engine, verified on both builds unless noted) | Grade |
| --- | --- | --- |
| `SIZE2` aliasing | Never creates an alias to another layer's image object: on dimension change allocates and replaces target buffer; on equal dimensions rewrites target's own buffer in place; `REMALLOC` (`img+0x99 == 1`) on two-axis shrink reuses target allocation but still runs the kernel and updates `w/h` (§7.9.2). Only `RID` in `CG` aliases image objects (`layer->img` shared, `refcount = 2`, §7.1). | [S, U] |
| `COPY2` ordering and lifetime | Command-time allocation + copy into independent pixels; never shares source buffer; survives source `CGEND` and same-name `FILE` rebind (`copy2_freeze` in `merge_copy_vectors.json`, 3/3 identical on game; §7.1.1, §7.4). | [S, U] |
| `MERGE` read order | In place on target `ID2`, `ID` = source (`merge_copy_vectors.json` direction). Source and target rows are read before blending into target; per-channel formulas and low-byte `& 0xFF` wrap in §7.5 (`22,540` golden TSV rows 0 mismatches against the 4 scalar formulas; engine test checks `20,580` dispatch-reachable + `1,960` direct-probe rows). | [S, U] |
| Text base retention | `TEXT` command selects layer without clearing existing pixels (§5); control byte `'P'`/`'p'` (page clear) runs `memset(0, pixels, w*4*h)` clearing the full layer buffer and resets x/y to 0; image ops and text share the same layer pixel surface (`§5`, §7.4, §7.10). | [S, U] |
| Thumbnail timing | `memcpy` of target layer CPU buffer plus `0x600` bytes of image struct at `SAVE` command instant, zlib compressed (`§9`, `render_residual_vectors.json`: pixel bytes round-trip identically on both builds; slot header `[1,1,0,0]`, 12-byte slot header; 112×84 compressed length differs by 1 byte between builds due to embedded header layout). | [S, U] |
| `CGACT` allocation | New buffer for new-buffer dispatcher ops (§7.4 `4*w*h + 4*w + 4` allocation formula) and different-size `SIZE` (§7.9.2); in place for `MONO`/`RECTPAINT` family and `MERGE`/`MERGE2` and same-size `SIZE`/`SIZE2` into own buffer; `img+0x99` (`REMALLOC`) reuses allocation on shrink but runs kernel and updates `w/h`. | [S, U] |

Corpus micro-test locations (verified directly from compiled YSTB `pc`/line tables `[C]`; static sites):

| # | Behavior demonstrated | Verified compiled site(s) in YSTB |
| --- | --- | --- |
| 1 | `SIZE2` into separate `ID2` targets that then persist while source `BUF` is reused | `es_font.yst` (`yst00010`) pc297/L494 (`ID="TX.GAIJI.BUF" ID2="TX.GAIJI1" SIZE2=1 SX SY`), pc301/L500 (`ID2="TX.GAIJI2"`), pc312/L515 (`ID2="TX.GAIJI3"`) |
| 2 | `SIZE2` scaled output with color modifier between copies | `es_font.yst` pc297–pc302 (`SIZE2` into `TX.GAIJI1` then `MEIDO=1` at pc298/L495 on target while source `BUF` unchanged; same for `TX.GAIJI2` at pc301–302) |
| 3 | `CG` canvas + `COPY2` → same-batch `SAVE` of thumbnail layer (only 1 `SAVE` with `ID` in entire corpus) | `es_saveload.yst` (`yst00017`) pc332/L430 `CG` on `ID=SLTEMP2` (`raw` window kw bytes present), pc333/L431 `CGACT[COPY2=1 ID=SLTEMP ID2=SLTEMP2]`, then pc339/L449 `SAVE[DNO=3 ID=SLTEMP2]` (`DNO=3` literal) — `SAVE` total is **234** commands corpus-wide (`SAVE` keyword counts: `DNO` 229, `SET` 228, `FILE` 5, `ID` **1**). §9 also cites thumbnail pre-shrink at L430–L449. |
| 4 | `MERGE2` outline passes from source `ID` into target `ID2` (no `ID == ID2` self-merge in corpus) | `es_font.yst` pc303–pc308 / L503–L508: 6 `MERGE2` commands (`ID="TX.GAIJI2"`, `ID2` variable target layer, explicit `X`/`Y` offsets). Direct YSTB scan found **0** `CGACT[MERGE or MERGE2]` sites whose `kw 0` and `kw 1` windows carry identical raw expression bytes. |
| 5 | `TEXT` repeated on same layer with changing parameters (no clear between draws) | `es_font.yst` **4** `CGACT[TEXT=1]` sites (not 18): pc348/L564 (`SET=11`), pc351/L571 (`SET=0`), pc356/L583 (`SET=1`), pc359/L589 (`SET=0`), separated by `GOSUB "es._txcolor"` color setup calls (`pc346/L561`, `pc355/L581`, `pc358/L587`) |
| 6 | `CGEND` after `COPY2` into scratch layers | `es_scenario.yst` (`yst00018`) pc400–pc403 / L1196–L1199: pc400 `CGACT[COPY2=1 ID=":/W0/" ...]`, pc401 `RECTPAINT2`, pc402 `COPY2 ID=SLTEMP_ ID2=SLTEMP`, pc403 `CGEND[ID=SLTEMP_]` (all four sites verified; note ID string in pc400 window raw is `":/W0/"`). |

---

## 13. Implications for the Switch port, including the emergency screen [S, U, C, P]

- **Command-time single surface `[P]`:** matches the engine (§7, §9); frozen versions and copy-on-write are
  valid port optimizations only while preserving `CGINFO`/`SAVE`/image results.
- **Bare `CG` on missing layer `[S, U]`:** missing image layer without `FILE`/`RID` creates nothing (returns `0`,
  §7.1; verified in `Oracle` Unicorn runs on both builds), eliminating the settings-close missing-layer spike
  described in §11.1. `RID` is unused by the corpus (`0` sites `[C]`) and reported as `gfx.image.rid.unsupported`
  by the port `[P]`.
- **AOT state compatibility `[P]` (aligned with engine `[S]` semantics):** native blocks maintain
  `(script, pc, task, if_depth, loop_depth, gosub_depth, counters/limits)` at command boundaries (§2.1, §6).
  Port `LOOP` limit helpers (`canonical_loop_limit`/`loop_continues`) keep `−1` infinite, `0` skipping the
  body (loop body runs 0 times, `LOOPEND` pops immediately), and `≤ −2` running the body once consistent
  across interpreter/plan/native (matches engine `LOOP`/`LOOPEND` machine-code behaviour verified in Unicorn:
  `limit = -2` and `-3` run the body exactly once, `-1` loops indefinitely, `3` runs it 3 times, §6.1);
  `apply_if_break` restores loop depth snapshot; float→int uses `trunc_f64_to_i64` (§4.1, §15.3.1).

### 13.1 Emergency (camouflage) screen: verified script flow and port mapping [C, P]

- **Script flow `[C]`** (decoded directly from YSTB `(tag u8, u16 len, payload)` packets and instructions;
  `pc` and source lines verified. Array indices are **0-based** as proven by executing `tag 41` (`0x29`)
  index packets on declared 1D/2D arrays via `TagHarness` in Unicorn: `[10,20,30][0] = 10`, `[1] = 20`,
  and 2D `dims(2,3)` `[1..6]` at `(a=1,b=1)` = `5`, `(a=1,b=2)` = `6`; out-of-bounds index reports `107010`
  = `0x1a202`. Multi-dimension packets separate index expressions with `tag 44` (`0x2c`, no-op tag) and
  terminate with `tag 41` (`0x29`, payload `00`)):
  - **`es_scenario.yst` (`yst00018`) main scenario loop** (`LOOP -1` at pc195/L433):
    - **`pc215` / L534** condition: `((@1067 == 1 && _KEY_ESC == 1) || _WINDOW_EXEC_MIN == 1)`. Exact packets:
      exact window 0 bytes at `pc215` (`len = 45`, `off = 3253`) are 11 tags:
      `48 03 00 40 2b 04` (`tag 72` slot `0x042b` = **1067**), `42 01 00 01` (`i8 1`), `3d 00 00` (`tag 61` `==`),
      `48 03 00 40 ec 00` (`tag 72` slot `0x00ec` = **236**), `42 01 00 01` (`i8 1`), `3d 00 00` (`tag 61` `==`),
      `26 00 00` (`tag 38` `&&`), `48 03 00 40 60 00` (`tag 72` slot `0x0060` = **96**), `42 01 00 01` (`i8 1`),
      `3d 00 00` (`tag 61` `==`), `7c 00 00` (`tag 124` `||`).
      Packet sequence in order: `[var(1067), i8(1), tag61(==), var(236), i8(1), tag61(==), tag38(&&), var(96), i8(1),
      tag61(==), tag124(||)]`
      RPN evaluation (each binary operator pops top two stack values) yields
      **`(((v1067 == 1) && (_KEY_ESC == 1)) || (_WINDOW_EXEC_MIN == 1))`**.
      Here slot 236 is `_KEY_ESC` (`DECLS[236]`) and slot 96 is `_WINDOW_EXEC_MIN` (`DECLS[96]`)
      (index == slot mapping in `SysVarTable::id`). Slot 1067 is a
      `kind = 1` integer global in `ysv.ybn` (script-level ESC-permission flag). So the branch is entered
      on either **ESC press while script flag 1067 == 1** or **window minimize button event (`_WINDOW_EXEC_MIN == 1`)**.
      (String `"es.ESCALLOW"` occurs 0 times in compiled YSTB expression pools.)
    - Inside branch: `pc216`–`pc217` zero slot 96 (`_WINDOW_EXEC_MIN` reset to `0`). Then **`pc219` / L538**
      tests equality with `0` of `array_1140[115, 17]` — exact 6 packets: `tag 86` (`0x56`) var-ref payload
      `40 74 04` (slot `0x0474` = **1140**), `i8(115)` (`42 01 00 73` — payload byte `0x73` = 115), `tag 44`,
      `i8(17)` (`42 01 00 11` — payload byte `0x11` = 17), `tag 41` index (`29 01 00 00`), `i8(0)`, `tag 61` `==`.
      In `ysv.ybn` global **slot 1140** has `kind = 1, type = 1`, **`dims = (256, 128)`**, and **initial value
      `0` for all elements** (parsed from `YSVR` directly) — this is the script's GSD settings array in
      which index `(115, 17)` is the ESC/camouflage mode, default **`0`** (independently asserted by
      `emergency.rs` reading `VarRef(VarSpace::At, 0x0474)` at indices `[115, 17]` and expecting `0`).
    - **`mode == 0` path** (`pc219` then-branch through `pc226` / L544): calls `GOSUB "es.WindowMinimumTasktray"`
      (after optional `ES.AUTO.LOOP` handling on slots 1121/1120). Label `es.WindowMinimumTasktray` in `ysl.ybn`
      is **script 20 (`es_screenchange.yst`), `pc = 23` / L64**: builds task-tray menu (`MENU` `ID="MIN/"`,
      `MIN/BACK` code `1001` name `"元のサイズに戻す(&R)"`, `MIN/QUIT` code `1003` name `"閉じる(&C)"`), sets
      `TRAY E=1` with `ID="ICONCG"`, mutes `":/S0/"` volume to `0` (`pc34`), `SYSTEM BACKGROUNDEXEC=1`,
      exits fullscreen if active (`WINDOW FULLSCREEN=0`), and executes `WINDOW NO=0 MINIMIZE=1` (`pc41` / L100).
    - **Non-zero `mode` path** (`IFBLEND` / `ELSE` branch `pc227`–`pc235` / L551–L557): after the same optional
      `ES.AUTO.LOOP` calls, executes `GOSUB "es.WindowCamouflage"` at **`pc235` / L557** with **`PINT = array_1140[115,
      17]`** (`PINT` value packets are exactly the same `var(1140), i8(115), tag44, i8(17), tag41`
      sequence — passes the mode integer itself).
  - **`es.WindowCamouflage` body** (`ysl.ybn` label `es.WindowCamouflage` = **script 20 (`es_screenchange.yst`),
    `pc = 56` / L150**, ends at `RETURN` `pc112` / L280):
    - Reads its first `PINT` argument from `_PINT` array at **index `1`** (`tag 86` var-ref payload `40 32 00`
      = slot `0x0032` = **50** = `_PINT` in `DECLS[50]`, `i8(1)`, `tag 41` index): `INT` stores result into
      local slot **`0x08d9` = 2265** (`pc67` / L169). Verified `_PINT[idx]` reads `ctx + 0xba0 + 88*g + 8*idx`
      (`0x442414`–`0x442436` with `ebp = edx` index set at `0x442041`), which matches GOSUB `PINT` store layout
      `+0xba0 + 88*D_new + 8*pos` for `pos = 1..10`. So `_PINT[1]` is the 1st `PINT` argument (the mode value).
      If local 2265 `> 3` (`IF @2265 > 3` at `pc68` / L170), it calls `GOSUB "es._rnd"` with `PINT = 1, PINT2 = 3`
      and copies result slot 54 (`_RINT` = `DECLS[54]`) into 2265. Modes `1, 2, 3` therefore select dummy
      `1, 2, 3` and `mode > 3` picks a random integer in `1..3`.
    - Sets a script flag slot 1186 to `1`, pauses BGM `SOUND ID=":/S0/" PAUSE=1` (`pc58` / L156); queries window
      `NO=0` `FULLSCREEN` into slot 2260 and exits fullscreen if set (`pc59`–`pc62`); saves current window
      `CAPTION` into string slot (`pc64`).
    - Selects caption string from 2D string array referenced by `tag 86` var-ref payload `24 72 04` (scope byte
      `0x24`, slot `0x0472` = **1138**) at indices `[91][1]` by default (`pc72` / L172: `i8` byte `0x5b` = 91,
      tag 44, `i8` byte `1`, `tag 41`), `[91][2]` when mode `==2` (`pc74` / L173), `[91][3]` when mode `==3`
      (`pc77` / L174); applies with `WINDOW NO=0 CAPTION=<str>` (`pc86` / L180).
    - Creates and fills the two layers (all 5 / 4 `CG` args verified):
      - **`pc87` / L184:** `CG` `ID = "CAMOUFLAGE"` (`kw 0`), `X = 0` (`kw 3`), `Z = <var 1147> - 1` (`kw 5`,
        packet `40 7b 04` slot `0x047b` = 1147), `FILE = <var 2264>` (`kw 29`, `tag 72` payload `24 d8 08` →
        slot `0x08d8` = 2264). Slot 2264 is assigned the CP932 strings `"緊急回避用ダミー画像/dummy1"`
        (default, `pc79` / L176), `"緊急回避用ダミー画像/dummy2"` (mode `2`, `pc81` / L177), or
        `"緊急回避用ダミー画像/dummy3"` (mode `3`, `pc84` / L178).
      - **`pc88` / L187:** `CG` **5 args** `ID = "CAMOUFLAGE_BASE"`, `Z = <var 1147> - 2`, `SX = 1280`
        (`i16` `5702000005` → 1280), `SY = 768` (`5702000003` → 768), **`FILE = ""`** (`4d02002222` →
        empty string literal `""`).
      - **`pc89` / L188:** `CGACT` `ID = "CAMOUFLAGE_BASE"`, `RECTPAINT3 = 1`, `SET = 4278190080` (`0xFF000000`,
        fills BGRA `(0,0,0,255)` opaque black).
      Because `CAMOUFLAGE_BASE` passes `FILE=""` and `Z` and `SX`/`SY`, engine `CG` creates its canvas
      (§7.1) and `RECTPAINT3` paints it opaque black.
    - Loop (`LOOP -1` at pc90/L191): `WAIT[FRAME=1]`; at `pc92` / L194 checks `(_KEY_ESC == 1)` (`tag 72`
      `40 ec 00` slot 236) → **`LOOPBREAK`** at `pc93`. (Also checks `_WINDOW_EXEC_CLOSE` slot 97 / `@97` to
      open a `DIALOG` YESNO exit-confirmation dialog `"アプリケーションを終了します。宜しいですか？"` that calls
      `es.ERIS.END` if confirmed.) After loop break:
      `CGEND ID="CAMOUFLAGE"` (`pc103`), `CGEND ID="CAMOUFLAGE_BASE"` (`pc104`), restores fullscreen if it
      had been active (`WINDOW NO=0 FULLSCREEN=1` if slot 2260 set), unpauses `":/S0/"` `SOUND PAUSE=0`,
      restores the saved window `CAPTION`, clears flag slot 1186 back to `0`, and returns (`pc112`).

- **Port mapping `[P]` (all code locations and test names read directly from repository files):**
  - `crates/yu-host/src/emergency.rs`: `ESC_MODE_VAR = VarRef::new(VarSpace::At, 0x0474)` (slot `0x0474` =
    **1140**), `ESC_MODE_INDICES = [115, 17]`. `tray_mode_replacement(current)` returns `Some(1)` **only**
    for `Some(0)` and `None` otherwise. `EmergencyEscape` (`new`/`sync`/`finish`) keeps settings `1`–`3`
    untouched so `es.WindowCamouflage` reads the selected `PINT` directly; on setting `0` it writes `1` only
    when `engine.input_counter_after_next_tick("KEY_ESC") == Some(1)` (the exact rising-edge frame the VM
    will read as `_KEY_ESC == 1`), keeps it `1` while `:/W0/CAMOUFLAGE` exists, and writes `0` back once
    `CAMOUFLAGE` disappears (or after `TRIGGER_GRACE_TICKS = 30` without camouflage appearing, with a
    2-tick cooldown to avoid retriggering).
  - Input/startup wiring: controller Minus (`HidNpadButton_Minus`, bit `11`) is slot `4` in
    `switch/src/horizon/pad.rs` (`PHYSICAL_BUTTONS`), and `pad_button_code(4)` returns `6`, which
    `button_names` (`switch/src/input.rs`) maps to `&["KEY_ESC"]`. `button_names` also keeps
    `14 => &["MOUSE_R", "KEY_ESC"]` for compatibility, although no Horizon button slot maps to `14`.
    `switch/src/app.rs` holds one `EmergencyEscape` instance, calls `sync` after `poll_events` and after
    `tick_realtime`, and calls `finish` on loop exit. Setting UI (`s96 pc745..771`) is a four-way radio group
    `ESCMODE`: `btn_tasktray_bt3` = `0`, `btn_esc1_bt3` = `1`, `btn_esc2_bt3` = `2`, `btn_esc3_bt3` = `3`.
  - Effect: the screen follows the game ESC-mode setting — `1`/`2`/`3` select `dummy1`/`dummy2`/`dummy3`
    and script captions `UHYOO!ニュース`/`UHYOO!動画`/`クロックアップOnline…`, while setting `0` avoids the
    nonexistent Switch taskbar tray by showing `dummy1` temporarily and then restoring `0`. The shipped
    `pac/*.ypf` archives contain none of the three `"緊急回避用ダミー画像/dummy{1,2,3}"` images (direct lookup
    fails with `asset.missing`, leaving only the black `CAMOUFLAGE_BASE`), so port `take_file`
    (`crates/yu-gfx/src/state.rs`, `CAMOUFLAGE_ASSETS`) maps those three `CG FILE` paths to ASCII asset keys
    `emergency/dummy{1,2,3}`. Artwork is stored as opaque 1024×768 PNGs in
    `localization/assets/emergency/dummy{1,2,3}.png` and drawn at `(0, 0)` with `affine_scale == (1, 1)`;
    Switch embeds them in `HOST_ASSETS` and inserts them into `project.overlay()` via `install_host_assets`
    (`switch/src/lib.rs`, called in `create_switch_engine`), while RomFS `game/resources/`, Windows, and
    macOS also load `localization/assets/`.
  - Tests (files and function names verified present): unit assertions in `crates/yu-host/tests/emergency.rs`,
    `crates/yu-gfx/tests/camouflage.rs`
    (`script_camouflage_files_resolve_to_embedded_ascii_emergency_assets`), and
    Switch tests in `switch/tests/emergency_screen.rs` (ignored local-game-data test
    `minus_follows_settings_esc_mode_and_restores_on_second_press`), which checks modes `1`/`2`/`3` draw
    `emergency/dummy{1,2,3}` pixels matching the source 1024×768 PNG at 1:1 scale while preserving each
    setting, and setting `0` shows `dummy1` then restores setting `0` after the second Minus press.

---

← Previous: [14 — Corpus & SDK Manual](14-corpus-and-sdk-manual.md)  
[Index](../RE-EUPHORIA.md) · Next: [16 — Cross-Build & Errors](16-cross-build-and-error-semantics.md) →
