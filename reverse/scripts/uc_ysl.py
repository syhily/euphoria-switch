"""YSLB label-table reader for the VM task-loop harness.

`ysl.ybn` maps every global label name to its hash, target pc, script id and
base IF/loop depths. The task loop loads those records into the engine's label
table so real `GO`/`GOSUB` label names resolve to engine records.
"""

import struct
from pathlib import Path


def read_ysl(path):
    buf = Path(path).read_bytes()
    if buf[:4] != b"YSLB":
        raise ValueError(f"{path}: not an YSLB file")
    version = struct.unpack_from("<I", buf, 4)[0]
    count = struct.unpack_from("<I", buf, 8)[0]
    at = 0x0C + 0x400
    entries = []
    for _ in range(count):
        if at >= len(buf):
            raise ValueError("truncated YSLB record")
        name_len = buf[at]
        at += 1
        if at + name_len + 12 > len(buf):
            raise ValueError("truncated YSLB record tail")
        name = bytes(buf[at : at + name_len])
        at += name_len
        field_a, field_b, script_no = struct.unpack_from("<IIH", buf, at)
        base_a, base_b = buf[at + 10], buf[at + 11]
        at += 12
        entries.append(
            {
                "name": name,
                "hash": field_a,
                "pc": field_b,
                "script_id": script_no,
                "if_depth": base_a,
                "loop_depth": base_b,
            }
        )
    return {"version": version, "entries": entries}
