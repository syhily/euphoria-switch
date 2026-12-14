#!/usr/bin/env python3
from common import EVIDENCE_ROOT
from uc_kernels import Engine, rotation
from uc_rotation_ref import ref

SIZES = [(3, 3), (4, 4), (5, 5), (7, 7), (4, 6), (6, 4)]
ANGLES = [1, 30, 45, 89, 90, 91, 179, 180, 181, 269, 270, 271, 359, 360, 450, -45]
FILL = 204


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
    lines = [
        "# source=p(i)=(i+1,i+11,i+21,i+31); untouched_fill=204",
        "# 0=zero, -1=untouched, positive=1-based source pixel index",
        "width\theight\tangle\tpixels",
    ]
    for width, height in SIZES:
        source = [(i + 1, i + 11, i + 21, i + 31) for i in range(width * height)]
        for angle in ANGLES:
            actual = rotation(Engine(), source, width, height, angle, fill=FILL)
            expected = ref(source, width, height, angle)
            if expected is None:
                assert all(pixel == (FILL, FILL, FILL, FILL) for pixel in actual), (width, height, angle)
            else:
                assert actual == expected, (width, height, angle, actual, expected)
            lines.append(f"{width}\t{height}\t{angle}\t{' '.join(map(str, encode(actual, source)))}")
    assert len(lines) == 99
    with (EVIDENCE_ROOT / "rotation_vectors.tsv").open("w") as file:
        file.write("\n".join(lines) + "\n")
    print("rotation vectors: 96 cases passed against the real kernel")


if __name__ == "__main__":
    main()
