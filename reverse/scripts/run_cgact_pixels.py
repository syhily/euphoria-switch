#!/usr/bin/env python3
"""Command-level pixel vectors for every CGACT pixel operation Euphoria uses (RE-EUPHORIA.md §7.3/§7.4).

Each case runs the real CGACT entry (0x426fd4, real argument decoder) on synthetic layers and
records the resulting layer buffer. The engine's worker thread is what SIZE / SIZE2 / SIZE4 and the
compositor dispatch to: the setups store a job id at 0x791464 (0x0b nearest, 0x15 bilinear, 0x29 box
filter, 0x65-0x68 compositor) and signal SetEvent; the thread loop (0x41cb08) runs the matching
worker. The engine init sets the worker count 0x5966f4 = max(configured, CPU count), so the real game
never skips them. Here the gate is 1 and SetEvent / WaitForSingleObject are stubbed so the worker runs
synchronously inside the handler, exactly as uc_compositor does for the compositor.

Output: reverse/evidence/cgact_pixels.tsv, replayed by yu-engine through the real CG/CGACT command
pipeline (capture::tests::cgact_pixels_match_0474_unicorn_vectors).
"""

import struct

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP

from common import EVIDENCE_ROOT
from uc_cgact import CGAct
from uc_cgact_game import GamePixels

NAMES = (
    "ID",
    "ID2",
    "ID3",
    "ID4",
    "Z2",
    "SET",
    "SET2",
    "SETSTR",
    "X",
    "Y",
    "X2",
    "Y2",
    "SX",
    "SY",
    "FX",
    "FY",
    "FX2",
    "FY2",
    "FSX",
    "FSY",
    "SIZE",
    "SIZE2",
    "SIZE3",
    "SIZE4",
    "SIZE5",
    "ROTATION",
    "ROTATION2",
    "SAIDO",
    "MEIDO",
    "SEPIA",
    "MERGE",
    "MERGE2",
    "TRANSITION",
    "TRANSITION2",
    "XOR",
    "AND",
    "TRIM",
    "RESIZE",
    "AKARUSA",
    "MONO",
    "VERTICAL",
    "HORIZONTAL",
    "MOSAIC",
    "BLUR",
    "BLUR2",
    "BLUR3",
    "BLUR4",
    "DIFFUSION",
    "RASTER",
    "RASTER2",
    "RASTER3",
    "REVERSE",
    "RECTPAINT",
    "RECTPAINT2",
    "RECTPAINT3",
    "WHIRLPOOL",
    "BNO",
    "TEXT",
    "COPY",
    "COPY2",
    "SWAP",
    "SWAP2",
    "TEXCOPY",
)
WORKERS = {
    0x0B: 0x41D5EC,
    0x15: 0x41D2F8,
    0x29: 0x41CFFC,
    0x65: 0x41CF04,
    0x66: 0x41CDC4,
    0x67: 0x41CCCC,
    0x68: 0x41CB9C,
}
SET_EVENT_STUB = 0x0F000200
WAIT_OBJ_STUB = 0x0F000220
WORKER_SLOT = 0x0F000280
RET_STUB = 0x0F0002A0


def gradient(w, h, base=(0, 10, 20, 200)):
    return [
        tuple((base[c] + i * (1 if c < 3 else 1)) & 0xFF for c in range(4))
        for i in range(w * h)
    ]


def solid(w, h, px):
    return [px] * (w * h)


class Pixels(CGAct):
    """CGAct harness with the engine's worker thread running synchronously (gate 0x5966f4 = 1)."""

    def __init__(self):
        super().__init__()
        self.e.p32(0x59604C, 1)
        self.e.p32(0x596050, 1)
        self.e.cdecl(0x403254, [])
        assert self.u.mem_read(0x5B34EC, 1)[0] == 1 and self.r32(0x5B34CC) == 0x4016D8
        self.e.p32(0x5966F4, 1)
        self.e.p32(0x792E60, 0x1111)
        self.e.p32(0x792F60, 0x2222)
        self.e.p32(0x793060, 0x3333)
        self.u.mem_write(RET_STUB, b"\xc3")
        trampoline = (
            b"\x90"
            + b"\x31\xc0"
            + b"\x50"
            + b"\xff\x15"
            + struct.pack("<I", WORKER_SLOT)
            + b"\x83\xc4\x04"
            + b"\xb8\x01\x00\x00\x00"
            + b"\xc2\x04\x00"
        )
        self.u.mem_write(SET_EVENT_STUB, trampoline)
        self.u.mem_write(WAIT_OBJ_STUB, b"\x31\xc0\xc2\x08\x00")
        self.e.p32(0x56D23C, SET_EVENT_STUB)
        self.e.p32(0x56D238, WAIT_OBJ_STUB)
        self.jobs = []
        self.errors = []
        self.in_worker = False
        cmd_names = self.DATA + 0x2A000
        kw_names = self.DATA + 0x2A400
        dummy = self.DATA + 0x2A800
        self.u.mem_write(cmd_names, b"\0" * 0x400)
        self.u.mem_write(kw_names, b"\0" * 0x400)
        self.u.mem_write(dummy, b"CMD\0")
        for i in range(128):
            self.e.p32(cmd_names + i * 4, dummy)
            self.e.p32(kw_names + i * 4, cmd_names)
        self.e.p32(0x7E04E0, cmd_names)
        self.e.p32(0x7E04E4, kw_names)
        self.u.hook_add(UC_HOOK_CODE, self._worker_hook)
        self.u.hook_add(UC_HOOK_CODE, self._error_hook)

    def _error_hook(self, u, a, size, ud):
        if a in (0x45CB10, 0x45CB40, 0x45CB70, 0x45CB9C):
            esp = u.reg_read(UC_X86_REG_ESP)
            self.errors.append(self.r32(esp + 4))
            self.ret(0)

    def _worker_hook(self, u, a, size, ud):
        if a != SET_EVENT_STUB:
            return
        if self.in_worker:
            self.e.p32(WORKER_SLOT, RET_STUB)
            return
        job = self.r32(0x791464)
        if job not in WORKERS:
            raise RuntimeError(f"unexpected worker job {hex(job)}")
        self.jobs.append(job)
        self.e.p32(WORKER_SLOT, WORKERS[job])
        self.in_worker = True

    def run(self, command):
        done = SET_EVENT_STUB + 1 + 2 + 1 + 6

        def clear(u, address, size, ud):
            if address == done:
                self.in_worker = False

        handle = self.u.hook_add(UC_HOOK_CODE, clear)
        try:
            return self.command(command)
        finally:
            self.u.hook_del(handle)


def encode_pixels(pixels):
    return ";".join(",".join(str(v) for v in px) for px in pixels)


def encode_layers(layers):
    return "|".join(f"{name}:{w}x{h}:{encode_pixels(px)}" for name, w, h, px in layers)


def encode_command(command):
    return " ".join(
        f"{NAMES[kw]}={value.decode() if isinstance(value, bytes) else value}"
        for kw, value in command
    )


ERRORS = []


def case(name, layers, command, check, harness_class=None):
    """layers: [(name, w, h, pixels)]; command: [(kw index, value)]; check: layer name to record."""
    harness = (harness_class or Pixels)()
    for layer_name, w, h, px in layers:
        harness.setup_layer(layer_name, w, h, px)
    ret = harness.run(command)
    if ret != 0:
        ERRORS.append((name, [hex(e) for e in harness.errors]))
        return None
    state = harness.state(check)
    return f"{name}\t{encode_layers(layers)}\t{encode_command(command)}\t{check}\t{state['w']}\t{state['h']}\t{encode_pixels(state['pixels'])}"


def build(harness_class, rows, errors):
    global ERRORS
    ERRORS = errors
    A2 = gradient(2, 2)
    B2 = solid(2, 2, (50, 60, 70, 255))
    A4 = gradient(4, 4)
    B4 = solid(4, 4, (50, 60, 70, 255))
    ink = solid(4, 4, (10, 20, 30, 40))

    def add(name, layers, command, check):
        row = case(name, layers, command, check, harness_class)
        if row is not None:
            rows.append(row)

    add(
        "copy2_full",
        [("A", 2, 2, A2), ("B", 2, 2, B2)],
        [(0, b"A"), (1, b"B"), (59, 1)],
        "B",
    )
    add(
        "copy2_crop",
        [("A", 4, 4, A4), ("B", 4, 4, B4)],
        [(0, b"A"), (1, b"B"), (8, 1), (9, 1), (10, 2), (11, 2), (59, 1)],
        "B",
    )
    add(
        "copy2_crop_self",
        [("A", 4, 4, A4)],
        [(0, b"A"), (8, 1), (9, 1), (10, 2), (11, 2), (59, 1)],
        "A",
    )
    add(
        "copy2_crop_negative",
        [("A", 4, 4, A4), ("B", 2, 2, B2)],
        [(0, b"A"), (1, b"B"), (8, -1), (9, -1), (10, 1), (11, 1), (59, 1)],
        "B",
    )
    add(
        "copy2_with_sx_sy_runs_size",
        [("A", 2, 2, A2), ("B", 2, 2, B2)],
        [(0, b"A"), (1, b"B"), (12, 3), (13, 3), (59, 1)],
        "B",
    )
    add(
        "rectpaint_region",
        [("A", 4, 4, B4)],
        [(0, b"A"), (5, 0x00020304), (8, 1), (9, 1), (10, 2), (11, 2), (52, 1)],
        "A",
    )
    add(
        "rectpaint_full_no_region",
        [("A", 4, 4, B4)],
        [(0, b"A"), (5, 0xFF020304), (52, 1)],
        "A",
    )
    add(
        "rectpaint_reversed_region",
        [("A", 4, 4, B4)],
        [(0, b"A"), (5, 0x00020304), (8, 2), (9, 2), (10, 1), (11, 1), (52, 1)],
        "A",
    )
    add(
        "rectpaint_clipped",
        [("A", 4, 4, B4)],
        [(0, b"A"), (5, 0x00020304), (8, 3), (9, 3), (10, 6), (11, 6), (52, 1)],
        "A",
    )
    add(
        "rectpaint_negative_origin",
        [("A", 4, 4, B4)],
        [(0, b"A"), (5, 0x00020304), (8, -2), (9, -2), (10, 1), (11, 1), (52, 1)],
        "A",
    )
    add(
        "rectpaint2_alpha_only",
        [("A", 4, 4, ink)],
        [(0, b"A"), (5, 0x00000080), (8, 1), (9, 1), (10, 2), (11, 2), (53, 1)],
        "A",
    )
    add(
        "rectpaint2_alpha0",
        [("A", 4, 4, ink)],
        [(0, b"A"), (5, 0), (8, 1), (9, 1), (10, 2), (11, 2), (53, 1)],
        "A",
    )
    add(
        "rectpaint3_rgb_alpha0",
        [("A", 4, 4, ink)],
        [(0, b"A"), (5, 0x00020304), (8, 1), (9, 1), (10, 2), (11, 2), (54, 1)],
        "A",
    )
    add(
        "rectpaint3_alpha255",
        [("A", 4, 4, ink)],
        [(0, b"A"), (5, 0xFF020304), (8, 1), (9, 1), (10, 2), (11, 2), (54, 1)],
        "A",
    )
    add(
        "rectpaint3_y_only",
        [("A", 4, 4, B4)],
        [(0, b"A"), (5, 0x80020304), (9, 1), (11, 2), (54, 1)],
        "A",
    )
    for name, kws in (
        ("x_only", [(8, 1)]),
        ("x2_only", [(10, 2)]),
        ("y_only", [(9, 1)]),
        ("y2_only", [(11, 2)]),
        ("x_x2", [(8, 1), (10, 2)]),
        ("y_y2", [(9, 1), (11, 2)]),
        ("x_y", [(8, 1), (9, 1)]),
        ("x2_y2", [(10, 2), (11, 2)]),
        ("y_x2", [(9, 1), (10, 2)]),
        ("x_y2", [(8, 1), (11, 2)]),
        ("x2_negative", [(10, -1)]),
        ("y_beyond", [(9, 2), (11, 9)]),
    ):
        add(
            f"rectpaint2_{name}",
            [("A", 4, 4, B4)],
            [(0, b"A"), (5, 0x40)] + kws + [(53, 1)],
            "A",
        )
    for name, x, y, x2, y2 in (
        ("expand", 1, 1, 1, 1),
        ("left_crop", -1, 0, 1, 0),
        ("top_crop", 0, -1, 0, 1),
        ("right_crop", 0, 0, -1, 1),
        ("diagonal", -1, -1, 1, 1),
        ("shrink", 1, 1, -1, -1),
    ):
        add(
            f"resize_{name}",
            [("A", 4, 4, A4)],
            [(0, b"A"), (8, x), (9, y), (10, x2), (11, y2), (37, 1)],
            "A",
        )
    for name, sx, sy in (
        ("up3", 3, 3),
        ("up5x2", 5, 2),
        ("down1", 1, 1),
        ("same", 2, 2),
        ("wide", 7, 1),
    ):
        add(
            f"size_self_{name}",
            [("A", 2, 2, A2)],
            [(0, b"A"), (12, sx), (13, sy), (20, 1)],
            "A",
        )
    add(
        "size_id_to_id2",
        [("A", 2, 2, A2), ("B", 2, 2, B2)],
        [(0, b"A"), (1, b"B"), (12, 4), (13, 4), (20, 1)],
        "B",
    )
    add(
        "size_id2_other_size",
        [("A", 2, 2, A2), ("B", 3, 3, B2 * 2 + [B2[0]])],
        [(0, b"A"), (1, b"B"), (12, 4), (13, 4), (20, 1)],
        "B",
    )
    add(
        "size_region",
        [("A", 4, 4, A4)],
        [(0, b"A"), (8, 1), (9, 1), (10, 2), (11, 2), (12, 4), (13, 4), (20, 1)],
        "A",
    )
    add(
        "size_region_to_id2",
        [("A", 4, 4, A4), ("B", 2, 2, B2)],
        [
            (0, b"A"),
            (1, b"B"),
            (8, 1),
            (9, 1),
            (10, 2),
            (11, 2),
            (12, 4),
            (13, 4),
            (20, 1),
        ],
        "B",
    )
    add(
        "size_noninteger",
        [("A", 3, 3, gradient(3, 3))],
        [(0, b"A"), (12, 5), (13, 4), (20, 1)],
        "A",
    )
    add(
        "size_5x4_to_3x3",
        [("A", 5, 4, gradient(5, 4))],
        [(0, b"A"), (12, 3), (13, 3), (20, 1)],
        "A",
    )
    add("size2_self_up", [("A", 2, 2, A2)], [(0, b"A"), (12, 4), (13, 4), (21, 1)], "A")
    add(
        "size2_id_to_id2",
        [("A", 2, 2, A2), ("B", 2, 2, B2)],
        [(0, b"A"), (1, b"B"), (12, 4), (13, 4), (21, 1)],
        "B",
    )
    add(
        "size2_region",
        [("A", 4, 4, A4)],
        [(0, b"A"), (8, 1), (9, 1), (10, 2), (11, 2), (12, 4), (13, 4), (21, 1)],
        "A",
    )
    add("size2_down", [("A", 4, 4, A4)], [(0, b"A"), (12, 2), (13, 2), (21, 1)], "A")
    add(
        "size2_fxy",
        [("A", 4, 4, A4)],
        [
            (0, b"A"),
            (14, 50),
            (15, 50),
            (16, 250),
            (17, 250),
            (18, 100),
            (19, 100),
            (21, 1),
        ],
        "A",
    )
    add(
        "size2_fxy_2x",
        [("A", 4, 4, A4)],
        [
            (0, b"A"),
            (14, 100),
            (15, 100),
            (16, 300),
            (17, 300),
            (18, 300),
            (19, 200),
            (21, 1),
        ],
        "A",
    )
    ramp = [(i * 30, 100, 200, 255) for i in range(8)]
    for fx in (0, 10, 20, 30, 40, 50, 60, 70):
        add(
            f"size2_fx_{fx}_rx100_1x1",
            [("A", 8, 1, ramp)],
            [
                (0, b"A"),
                (14, fx),
                (15, 0),
                (16, fx + 100),
                (17, 100),
                (18, 100),
                (19, 100),
                (21, 1),
            ],
            "A",
        )
    for fx in (0, 33, 50):
        add(
            f"size2_fx_{fx}_rx100_3x1",
            [("A", 8, 1, ramp)],
            [
                (0, b"A"),
                (14, fx),
                (15, 0),
                (16, fx + 100),
                (17, 100),
                (18, 300),
                (19, 100),
                (21, 1),
            ],
            "A",
        )
    for fx in (0, 25, 50, 75):
        add(
            f"size2_fx_{fx}_rx200_1x1",
            [("A", 8, 1, ramp)],
            [
                (0, b"A"),
                (14, fx),
                (15, 0),
                (16, fx + 200),
                (17, 100),
                (18, 100),
                (19, 100),
                (21, 1),
            ],
            "A",
        )
    add(
        "size2_fxy_xy",
        [("A", 4, 4, A4)],
        [
            (0, b"A"),
            (14, 25),
            (15, 75),
            (16, 225),
            (17, 275),
            (18, 200),
            (19, 200),
            (21, 1),
        ],
        "A",
    )
    add(
        "size4_self_4",
        [("A", 4, 4, gradient(4, 4, (0, 30, 60, 255)))],
        [(0, b"A"), (12, 2), (13, 2), (23, 4)],
        "A",
    )
    add(
        "size4_id_to_id2",
        [("A", 4, 4, gradient(4, 4, (0, 30, 60, 255))), ("B", 2, 2, B2)],
        [(0, b"A"), (1, b"B"), (12, 2), (13, 2), (23, 4)],
        "B",
    )
    add(
        "merge2_opaque",
        [("A", 4, 4, solid(4, 4, (200, 100, 50, 255))), ("B", 4, 4, B4)],
        [(0, b"A"), (1, b"B"), (8, 1), (9, 1), (31, 1)],
        "B",
    )
    add(
        "merge2_source_alpha128",
        [
            ("A", 4, 4, solid(4, 4, (200, 100, 50, 128))),
            ("B", 4, 4, solid(4, 4, (50, 60, 70, 128))),
        ],
        [(0, b"A"), (1, b"B"), (8, 0), (9, 0), (31, 1)],
        "B",
    )
    add(
        "merge2_transparent_source",
        [("A", 2, 2, solid(2, 2, (0, 0, 0, 0))), ("B", 2, 2, B2)],
        [(0, b"A"), (1, b"B"), (8, 0), (9, 0), (10, 1), (11, 1), (31, 1)],
        "B",
    )
    add(
        "merge2_partial_alpha",
        [
            (
                "A",
                2,
                2,
                [
                    (200, 100, 50, 0),
                    (200, 100, 50, 64),
                    (200, 100, 50, 128),
                    (200, 100, 50, 255),
                ],
            ),
            (
                "B",
                2,
                2,
                [
                    (50, 60, 70, 0),
                    (50, 60, 70, 64),
                    (50, 60, 70, 128),
                    (50, 60, 70, 255),
                ],
            ),
        ],
        [(0, b"A"), (1, b"B"), (31, 1)],
        "B",
    )
    add(
        "merge_opaque",
        [("A", 4, 4, solid(4, 4, (200, 100, 50, 255))), ("B", 4, 4, B4)],
        [(0, b"A"), (1, b"B"), (8, 1), (9, 1), (30, 1)],
        "B",
    )
    add(
        "merge_source_alpha128",
        [
            ("A", 2, 2, solid(2, 2, (200, 100, 50, 128))),
            ("B", 2, 2, solid(2, 2, (50, 60, 70, 128))),
        ],
        [(0, b"A"), (1, b"B"), (30, 1)],
        "B",
    )
    add(
        "merge2_layer_alpha",
        [("A", 2, 2, A2), ("B", 2, 2, B2)],
        [(0, b"A"), (1, b"B"), (31, 1)],
        "B",
    )
    base = solid(2, 2, (10, 100, 250, 7))
    for set_ in (0, 32, 128, 200, 255):
        add(f"meido_{set_}", [("A", 2, 2, base)], [(0, b"A"), (5, set_), (28, 1)], "A")
        add(
            f"akarusa_{set_}", [("A", 2, 2, base)], [(0, b"A"), (5, set_), (38, 1)], "A"
        )
        add(f"saido_{set_}", [("A", 2, 2, base)], [(0, b"A"), (5, set_), (27, 1)], "A")
    add("reverse", [("A", 2, 2, base)], [(0, b"A"), (51, 1)], "A")
    for set_ in (0, 63, 127, 128, 200, 255):
        add(
            f"transition_{set_}",
            [
                ("A", 2, 2, solid(2, 2, (0, 0, 255, 255))),
                ("B", 2, 2, solid(2, 2, (255, 0, 0, 255))),
                ("C", 2, 2, solid(2, 2, (0, 0, 0, 0))),
            ],
            [(0, b"A"), (1, b"B"), (2, b"C"), (5, set_), (32, 1)],
            "C",
        )
    add(
        "size_then_rectpaint",
        [("A", 2, 2, A2)],
        [(0, b"A"), (12, 4), (13, 4), (20, 1)],
        "A",
    )


def main():
    rows, errors = [], []
    build(Pixels, rows, errors)
    header = [
        "# real CGACT entry 0x426fd4 on synthetic layers; worker thread synchronous (0x5966f4 = 1)",
        "# layers: name:wxh:r,g,b,a;r,g,b,a... (| separates layers); command: CGACT KEY=value ...",
        "case\tlayers\tcommand\tcheck\tw\th\tpixels",
    ]
    dst = EVIDENCE_ROOT / "cgact_pixels.tsv"
    with dst.open("w") as f:
        f.write("\n".join(header + rows) + "\n")
    print(
        f"CGACT pixel vectors: {len(rows)} cases -> {dst}; rejected by the engine: {errors}"
    )

    rows_game, errors_game = [], []
    build(GamePixels, rows_game, errors_game)
    assert rows_game == rows, (
        next((a, b) for a, b in zip(rows, rows_game) if a != b)
        if len(rows_game) == len(rows)
        else (len(rows), len(rows_game))
    )
    assert errors_game == errors, (errors_game, errors)
    header[0] = (
        "# game build euphoriaHD.exe, CGACT entry 0x426a20; identical to cgact_pixels.tsv row for row"
    )
    dst_game = EVIDENCE_ROOT / "cgact_pixels_game.tsv"
    with dst_game.open("w") as f:
        f.write("\n".join(header + rows_game) + "\n")
    print(
        f"CGACT pixel vectors on euphoriaHD.exe: {len(rows_game)} cases identical -> {dst_game}"
    )


if __name__ == "__main__":
    main()
