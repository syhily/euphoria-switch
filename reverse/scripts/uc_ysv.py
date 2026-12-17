"""YSVR variable-image reader for the VM task-loop harness.

`ysv.ybn` declares the global and script-local variables the engine creates at boot.
This module parses the v474 layout (with-flag or no-flag records) so task-loop scenarios
can declare real variables with their true types, dimensions and initial values instead of
using synthetic single-slot declarations.
"""

import struct
from pathlib import Path


def _parse_records(buf, count, layout):
    header_len = 8 if layout == "with-flag" else 7
    fid_off, slot_off, ty_off = (
        (2, 4, 6) if layout == "with-flag" else (1, 3, 5)
    )
    at = 0x0A
    decls = []
    for _ in range(count):
        head_end = at + header_len
        if head_end > len(buf):
            raise ValueError("truncated YSVR record header")
        kind = buf[at]
        flag = buf[at + 1] if layout == "with-flag" else 0
        file_id = struct.unpack_from("<H", buf, at + fid_off)[0]
        slot = struct.unpack_from("<H", buf, at + slot_off)[0]
        ty = buf[at + ty_off]
        ndims = buf[at + ty_off + 1]
        if kind not in (1, 2, 3) or ty not in (0, 1, 2, 3):
            raise ValueError("invalid YSVR kind/type byte")
        at = head_end
        dims = []
        for _ in range(ndims):
            if at + 4 > len(buf):
                raise ValueError("truncated YSVR dimensions")
            dims.append(struct.unpack_from("<I", buf, at)[0])
            at += 4
        if ty == 0:
            init = None
        elif ty in (1, 2):
            if at + 8 > len(buf):
                raise ValueError("truncated YSVR numeric initializer")
            raw = buf[at : at + 8]
            at += 8
            init = (
                struct.unpack("<q", raw)[0]
                if ty == 1
                else struct.unpack("<d", raw)[0]
            )
        else:
            if at + 2 > len(buf):
                raise ValueError("truncated YSVR string length")
            ln = struct.unpack_from("<H", buf, at)[0]
            at += 2
            if at + ln > len(buf):
                raise ValueError("truncated YSVR string initializer")
            init = bytes(buf[at : at + ln])
            at += ln
        decls.append(
            {
                "kind": kind,
                "flag": flag,
                "file_id": file_id,
                "slot": slot,
                "ty": ty,
                "dims": dims,
                "init": init,
            }
        )
    return decls, at


def read_ysv(path):
    buf = Path(path).read_bytes()
    if buf[:4] != b"YSVR":
        raise ValueError(f"{path}: not an YSVR file")
    version = struct.unpack_from("<I", buf, 4)[0]
    count = struct.unpack_from("<H", buf, 8)[0]
    first_error = None
    for layout in ("with-flag", "no-flag"):
        try:
            decls, consumed = _parse_records(buf, count, layout)
        except (ValueError, IndexError) as exc:
            first_error = first_error or exc
            continue
        if all(b == 0 for b in buf[consumed:]):
            return {
                "version": version,
                "layout": layout,
                "decls": decls,
            }
        if first_error is None:
            first_error = ValueError(
                f"{layout} layout leaves non-zero trailing bytes"
            )
    raise first_error or ValueError(f"{path}: no consistent YSVR layout")
