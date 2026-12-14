#!/usr/bin/env python3
"""Rotation kernel 0x434a64 against the closed-form reference for every integer angle.

The kernel keeps sin/cos from `fsincos` in x87 registers across the corner bounds
(`0x434b22..0x434cd6`), so every run needs the x87 control word of the real process
(`common.new_uc`): under Unicorn's reset control word (24-bit precision) `fsincos`
collapses sin(45) and cos(45) onto the same value and square sources draw nothing.
"""
from common import EVIDENCE_ROOT, X87_CW_RUNTIME
from unicorn.x86_const import UC_X86_REG_FPCW
from uc_kernels import Engine, rotation
from uc_rotation_ref import ref

SIZES = [(3, 3), (4, 4), (5, 5), (7, 7), (4, 6), (6, 4), (8, 8), (9, 5), (12, 12), (2, 3), (1, 1), (5, 2)]
ANGLES = list(range(0, 360)) + [-45, -1, 360, 450, 725]
FILL = 204


def source(width, height):
    # Components stay below 256 so the Rust side can rebuild the palette from `u8`.
    return [(i + 1, i + 11, i + 21, i + 31) for i in range(width * height)]


def encode(pixels, source):
    source_indices = {pixel: index + 1 for index, pixel in enumerate(source)}
    encoded = []
    for pixel in pixels:
        if pixel == (FILL, FILL, FILL, FILL):
            encoded.append(-1)
        elif pixel == (0, 0, 0, 0):
            encoded.append(0)
        else:
            encoded.append(source_indices[pixel])
    return encoded


def main():
    engine = Engine()
    assert engine.uc.reg_read(UC_X86_REG_FPCW) == X87_CW_RUNTIME
    lines = [
        "# source=p(i)=(i+1,i+11,i+21,i+31); untouched_fill=204",
        "# 0=zero, -1=untouched, positive=1-based source pixel index",
        "width\theight\tangle\tpixels",
    ]
    for width, height in SIZES:
        pixels = source(width, height)
        for angle in ANGLES:
            actual = rotation(engine, pixels, width, height, angle, fill=FILL)
            expected = ref(pixels, width, height, angle)
            if expected is None:
                assert all(pixel == (FILL, FILL, FILL, FILL) for pixel in actual), (width, height, angle)
            else:
                assert actual == expected, (width, height, angle)
            lines.append(f"{width}\t{height}\t{angle}\t{' '.join(map(str, encode(actual, pixels)))}")
    assert len(lines) == 3 + len(SIZES) * len(ANGLES)
    with (EVIDENCE_ROOT / "rotation_vectors.tsv").open("w") as file:
        file.write("\n".join(lines) + "\n")
    print(f"rotation vectors: {len(SIZES) * len(ANGLES)} cases passed against the real kernel")


if __name__ == "__main__":
    main()
