#!/usr/bin/env python3
"""Run a scenario-level Unicorn task-loop under a deterministic frame input/timer timeline.

Input injection drives the binary's own producer callbacks (`0x451814` key/button
press, `0x4517f4` release, `0x4517dc` +1, `0x4517c4` -1 on SDK; game twins through
`game_map.instruction`) and the real `KEYLAST`/`MOUSELAST` latch globals on every
rising edge, matching `InputState::advance` counter and latch transitions on the
port side. Cursors write the real window object `+0x2ac`/`+0x2b0` fields read by
`_MOUSE_X`/`_MOUSE_Y`.
"""

import argparse
import hashlib
import json
import struct
import sys
import time
from pathlib import Path

import game_map
from common import WORK_ROOT
from paths import extracted_ysbin
from uc_task_loop import (
    CommandBudgetExceeded,
    GAME,
    SCREEN_COLOR_ADDR,
    TaskLoop,
    _G,
)

if GAME:
    from uc_let_game import let_global, union

    BIND_ADDR = let_global(0x6658C3)
    KEYLAST_ADDR = let_global(0x7E0684)
    MOUSELAST_ADDR = let_global(0x7E0688)
else:
    BIND_ADDR = 0x6658C3
    KEYLAST_ADDR = 0x7E0684
    MOUSELAST_ADDR = 0x7E0688

DOWN_FN = game_map.instruction(0x451814) if GAME else 0x451814
UP_FN = game_map.instruction(0x4517F4) if GAME else 0x4517F4
INC_FN = game_map.instruction(0x4517DC) if GAME else 0x4517DC
DEC_FN = game_map.instruction(0x4517C4) if GAME else 0x4517C4

MOUSE_BUTTON_CODES = (1, 2, 4, 5, 6)


BUTTON_CODE_MAP = {
    "MOUSE_L": 1,
    "MOUSE_R": 2,
    "MOUSE_M": 4,
    "MOUSE_U": 5,
    "MOUSE_D": 6,
    "KEY_ENTER": 13,
    "ENTER": 13,
    "KEY_RETURN": 13,
    "RETURN": 13,
    "KEY_ESC": 27,
    "ESC": 27,
    "KEY_ESCAPE": 27,
    "ESCAPE": 27,
    "KEY_SPACE": 32,
    "SPACE": 32,
    "KEY_CTRL": 17,
    "CTRL": 17,
    "KEY_SHIFT": 16,
    "SHIFT": 16,
    "KEY_ALT": 18,
    "ALT": 18,
    "KEY_TAB": 9,
    "TAB": 9,
    "KEY_BS": 8,
    "BS": 8,
    "KEY_BACKSPACE": 8,
    "BACKSPACE": 8,
    "KEY_UP": 38,
    "UP": 38,
    "KEY_DOWN": 40,
    "DOWN": 40,
    "KEY_LEFT": 37,
    "LEFT": 37,
    "KEY_RIGHT": 39,
    "RIGHT": 39,
}


def button_name_to_code(name):
    if name in BUTTON_CODE_MAP:
        return BUTTON_CODE_MAP[name]
    key = name[4:] if name.startswith("KEY_") else name
    if key in BUTTON_CODE_MAP:
        return BUTTON_CODE_MAP[key]
    if len(key) == 1 and key.isalpha():
        return ord(key.upper())
    if len(key) == 1 and key.isdigit():
        return ord(key)
    if key.startswith("F") and key[1:].isdigit() and 1 <= int(key[1:]) <= 24:
        return 111 + int(key[1:])
    raise ValueError(f"unsupported button name {name}")


class InputDriver:
    def __init__(self, task_loop):
        self.tl = task_loop
        self.down = {}
        self.cursor = [0, 0]
        self.wheel_up_frames = 0
        self.wheel_down_frames = 0

    def advance(self, events):
        pulses = set()
        for op, a, b in events:
            if op == "cursor":
                self.cursor = [int(a), int(b)]
            elif op == "down":
                self.down[button_name_to_code(a)] = True
            elif op == "up":
                self.down[button_name_to_code(a)] = False
            elif op == "pulse":
                pulses.add(button_name_to_code(a))
            else:
                raise ValueError(f"unknown timeline op {op}")

        if not hasattr(self, "prev_down"):
            self.prev_down = {}

        tracked = set(range(1, 8))
        for code, is_down in self.down.items():
            if is_down or self.prev_down.get(code, False):
                tracked.add(code)
        tracked.update(getattr(self, "active_track_codes", set()))

        for code in sorted(tracked):
            prev = self.prev_down.get(code, False)
            cur = self.down.get(code, False) or (code in pulses)
            self.step_counter(code, prev, cur)
            self.prev_down[code] = cur
            self.active_track_codes = getattr(self, "active_track_codes", set()) | {
                code
            }

        self.tl.e.p32(self.tl.win0 + 0x2AC, self.cursor[0])
        self.tl.e.p32(self.tl.win0 + 0x2B0, self.cursor[1])

    def step_counter(self, code, prev, cur):
        if not prev and cur:
            self.tl.e.cdecl(DOWN_FN, [code])
            if code in (1, 2, 4):
                self.tl.e.p32(MOUSELAST_ADDR, code)
            elif code >= 8:
                self.tl.e.p32(KEYLAST_ADDR, code)
        elif prev and not cur:
            self.tl.e.cdecl(UP_FN, [code])
        elif prev and cur:
            self.tl.e.cdecl(INC_FN, [code])
        else:
            self.tl.e.cdecl(DEC_FN, [code])


def store_fp_excluding(store_text, excluded):
    fp = bytearray(32)
    for row in store_text.splitlines():
        if not row:
            continue
        sid = int(row.split("\t", 1)[0])
        if sid in excluded:
            continue
        d = hashlib.sha256(row.encode("ascii")).digest()
        for k in range(32):
            fp[k] ^= d[k]
    return fp.hex()


def read_timeline(path):
    timeline = {}
    if not path:
        return timeline
    for raw in Path(path).read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        cols = line.split("\t")
        frame = int(cols[0])
        op = cols[1]
        a = cols[2] if len(cols) > 2 else ""
        b = cols[3] if len(cols) > 3 else ""
        timeline.setdefault(frame, []).append((op, a, b))
    return timeline


def make_compact_writer(tl, handle):
    chain = bytearray(32)
    count = [0]

    def write_row(ctx):
        tl._collect_written_slots(ctx)
        command = tl.current_command.pop(ctx, None)
        if command is None:
            return
        name, script_id, pc, node = command
        tl.command_count += 1
        tl.trace_count += 1
        tl.last_command = {
            "task": tl.ctx_names.get(ctx, hex(ctx)),
            "script": script_id,
            "pc": pc,
            "name": name,
        }
        tl._update_store_fingerprint()
        order = "|".join(tl._task_order())
        dl = tl.r32(ctx + 0x800C)
        en = tl.u.mem_read(ctx + 0x8004, 1)[0]
        ac = tl.u.mem_read(ctx + 0x8005, 1)[0]
        row = (
            f"{script_id}\t{pc}\t{name}\t{tl.ctx_names.get(ctx, hex(ctx))}"
            f"\t{tl.r32(ctx + 0x8008)}\t{dl}\t{tl.i64(node + 0x28) if node else 0}"
            f"\t{en}\t{ac}\t0\t{tl.u.mem_read(ctx + 0xA, 1)[0]}"
            f"\t{tl.u.mem_read(ctx + 0x550, 1)[0]}\t{tl.u.mem_read(ctx + 0x24D, 1)[0]}"
            f"\t{tl.clock}\t{tl._store_slots()}\t{tl._store_fingerprint()}\t{order}\n"
        )
        raw = row.encode("utf-8")
        chain[:] = hashlib.sha256(bytes(chain) + raw).digest()
        count[0] += 1
        handle.write(row)
        if count[0] % 8192 == 0:
            handle.flush()
        if tl.trace_max is not None and count[0] >= tl.trace_max:
            handle.flush()
            raise CommandBudgetExceeded(count[0])

    return write_row, chain, count


def run(
    out_dir,
    frames,
    timeline_path,
    game=False,
    max_commands=None,
    fixed_paths=True,
    exclude_slots=(),
):
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    if fixed_paths:
        import os

        os.environ["EUPHORIA_FIXED_HOST_PATHS_STR"] = "/tmp/euphoria-vm-oracle"
    started = time.time()
    tl = TaskLoop()
    tl.load_ysl()
    tl.declare_all_ysv()
    tl.restore_startup_system_vars()
    tl.e.p32(SCREEN_COLOR_ADDR, 32)
    tl.declare_global_ysv()
    tl.declare_blank_slots()
    tl.enable_task_manager()
    script = tl.load_ystb(112)
    script["script_id"] = 112
    tl.register_script(112, script)
    tl.create_task("SYSTEM", script, z=100)
    tl.attach_task_to_root(tl.tasks[0])

    trace_path = out_dir / "trace.tsv"
    handle = trace_path.open("w", encoding="utf-8")
    write_row, chain, count = make_compact_writer(tl, handle)
    tl.excluded_store_slots = set(exclude_slots)
    tl._reset_store_fingerprint()
    tl.compact_trace_file = handle
    tl.trace_max = max_commands

    orig_write = tl._write_compact_row
    tl._write_compact_row = write_row

    timeline = read_timeline(timeline_path)
    driver = InputDriver(tl)

    frames_meta = []
    stopped = None
    error = None
    try:
        for frame in range(frames):
            events = timeline.get(frame, [])
            driver.advance(events)
            tl.clock = frame * 16
            snap = tl.step_frame(clock=frame * 16)
            handle.flush()
            store_text = tl._store_text()
            (out_dir / f"store_{frame:05}.tsv").write_text(store_text, encoding="ascii")
            tasks_detail = []
            for name, st in sorted(snap["tasks"].items()):
                ctx_addr = next(t["ctx"] for t in tl.tasks if t["name"] == name)
                tasks_detail.append(
                    {
                        "name": name,
                        "script": st["script"],
                        "pc": st["pc"],
                        "wait_frames": st["wait_frames"],
                        "wait_deadline": st["wait_deadline"],
                        "priority": st["priority"],
                        "enabled": st["enabled"],
                        "active": st["active"],
                        "if_depth": tl.u.mem_read(ctx_addr + 0xA, 1)[0],
                        "loop_depth": tl.u.mem_read(ctx_addr + 0x550, 1)[0],
                        "gosub_depth": tl.u.mem_read(ctx_addr + 0x24D, 1)[0],
                    }
                )
            frames_meta.append(
                {
                    "frame": frame,
                    "now_ms": frame * 16,
                    "commands_cumulative": count[0],
                    "chain_sha256": chain.hex(),
                    "tasks": tasks_detail,
                    "task_order": tl._task_order(),
                    "store_slots": tl._store_slots(),
                    "store_fingerprint": store_fp_excluding(
                        store_text, tl.excluded_store_slots
                    ),
                    "store_sha256": hashlib.sha256(
                        store_text.encode("ascii")
                    ).hexdigest(),
                    "errors": len(snap["errors"]),
                }
            )
            print(
                f"game={GAME} frame={frame} now_ms={frame*16} total_cmds={count[0]} "
                f"tasks={[(t['name'], t['script'], t['pc']) for t in tasks_detail]} "
                f"elapsed={time.time()-started:.1f}s",
                flush=True,
            )
    except CommandBudgetExceeded as budget:
        stopped = {"command_budget": budget.args[0]}
        handle.flush()
        store_text = tl._store_text()
        last_frame = frames_meta[-1]["frame"] + 1 if frames_meta else 0
        (out_dir / f"store_{last_frame:05}_partial.tsv").write_text(
            store_text, encoding="ascii"
        )
        (out_dir / "store_final.tsv").write_text(store_text, encoding="ascii")
        tl.sync_tasks_from_root()
        tasks_detail = []
        for name, st in sorted(
            ((t["name"], tl._task_state(t)) for t in tl.tasks), key=lambda kv: kv[0]
        ):
            ctx_addr = next(t["ctx"] for t in tl.tasks if t["name"] == name)
            tasks_detail.append(
                {
                    "name": name,
                    "script": st["script"],
                    "pc": st["pc"],
                    "wait_frames": st["wait_frames"],
                    "wait_deadline": st["wait_deadline"],
                    "priority": st["priority"],
                    "enabled": st["enabled"],
                    "active": st["active"],
                    "if_depth": tl.u.mem_read(ctx_addr + 0xA, 1)[0],
                    "loop_depth": tl.u.mem_read(ctx_addr + 0x550, 1)[0],
                    "gosub_depth": tl.u.mem_read(ctx_addr + 0x24D, 1)[0],
                }
            )
        frames_meta.append(
            {
                "frame": last_frame,
                "partial": True,
                "commands_cumulative": count[0],
                "chain_sha256": chain.hex(),
                "tasks": tasks_detail,
                "task_order": tl._task_order(),
                "store_slots": tl._store_slots(),
                "store_fingerprint": store_fp_excluding(
                    store_text, tl.excluded_store_slots
                ),
                "store_sha256": hashlib.sha256(store_text.encode("ascii")).hexdigest(),
                "errors": len(tl.errors),
            }
        )
    except Exception as exc:
        import traceback

        error = {
            "type": type(exc).__name__,
            "message": str(exc),
            "traceback": traceback.format_exc()[-1500:],
        }
    finally:
        handle.close()

    if not (out_dir / "store_final.tsv").exists() and frames_meta:
        last_store = out_dir / f"store_{frames_meta[-1]['frame']:05}.tsv"
        if last_store.exists():
            (out_dir / "store_final.tsv").write_bytes(last_store.read_bytes())

    summary = {
        "game": GAME,
        "excluded_store_slots": sorted(tl.excluded_store_slots),
        "frames_run": len(frames_meta),
        "commands": count[0],
        "chain_sha256": chain.hex(),
        "stopped": stopped,
        "error": error,
        "script_load_errors": tl.script_load_errors,
        "init_eval_errors": getattr(tl, "init_eval_errors", []),
        "engine_errors": len(tl.errors),
        "engine_error_samples": tl.errors[:10],
        "elapsed_s": round(time.time() - started, 2),
        "frames": frames_meta,
    }
    (out_dir / "summary.json").write_text(
        json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(
        json.dumps(
            {
                "game": GAME,
                "commands": count[0],
                "frames_run": len(frames_meta),
                "stopped": stopped,
                "error": error,
                "elapsed_s": summary["elapsed_s"],
            }
        ),
        flush=True,
    )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--frames", type=int, default=1)
    parser.add_argument("--timeline", type=Path)
    parser.add_argument("--max-commands", type=int)
    parser.add_argument("--game", action="store_true")
    parser.add_argument("--exclude-store-slots", default="1146")
    args = parser.parse_args()
    exclude = [int(x) for x in args.exclude_store_slots.split(",") if x.strip()]
    run(
        args.out,
        args.frames,
        args.timeline,
        args.game,
        args.max_commands,
        exclude_slots=exclude,
    )


if __name__ == "__main__":
    main()
