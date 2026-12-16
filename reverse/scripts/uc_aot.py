#!/usr/bin/env python3
import struct, math
from uc_kernels import Engine

e = Engine()
u = e.uc
for tag, addr in {
    0x4C: 0x41E6E4,
    0x46: 0x41E750,
    0x2B: 0x41ECF8,
    0x2D: 0x41F370,
    0x2A: 0x41F3D4,
    0x2F: 0x41F44C,
    0x25: 0x41F500,
    0x52: 0x41E7D8,
}.items():
    e.p32(0x798E60 + tag * 4, addr)


def i64(v):
    return b"\x4c\x08\x00" + struct.pack("<q", v)


def f64(v):
    return b"\x46\x08\x00" + struct.pack("<d", v)


def op(tag):
    return bytes([tag, 0, 0])


def evaluate(expr, float_input=False):
    u.mem_write(e.SRC, expr)
    e.cdecl(0x41D8C0 if float_input else 0x41D890, [e.SRC, len(expr)])
    if float_input:
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EDX

        raw = u.reg_read(UC_X86_REG_EAX) | (u.reg_read(UC_X86_REG_EDX) << 32)
        return raw - (1 << 64) if raw & (1 << 63) else raw
    return struct.unpack("<q", u.mem_read(0x7931C0, 8))[0]


def signed(v):
    return v - (1 << 64) if v & (1 << 63) else v


MIN = -(1 << 63)
MAX = (1 << 63) - 1
cases = [
    ("MAX+1", i64(MAX) + i64(1) + op(0x2B)),
    ("MIN-1", i64(MIN) + i64(1) + op(0x2D)),
    ("MAX*2", i64(MAX) + i64(2) + op(0x2A)),
    ("MIN*-1", i64(MIN) + i64(-1) + op(0x2A)),
    ("unary -MIN", i64(MIN) + op(0x52)),
    ("MIN/-1", i64(MIN) + i64(-1) + op(0x2F)),
    ("MIN%-1", i64(MIN) + i64(-1) + op(0x25)),
    ("1/0", i64(1) + i64(0) + op(0x2F)),
    ("1%0", i64(1) + i64(0) + op(0x25)),
    ("-7/2", i64(-7) + i64(2) + op(0x2F)),
    ("-7%2", i64(-7) + i64(2) + op(0x25)),
]
for name, expr in cases:
    print(name, evaluate(expr))
for name, v in [
    ("1.9", 1.9),
    ("-1.9", -1.9),
    ("2^63", float(1 << 63)),
    ("-2^63-4096", float(MIN) - 4096.0),
    ("+Inf", float("inf")),
    ("-Inf", float("-inf")),
    ("NaN", float("nan")),
]:
    print("float->int", name, evaluate(f64(v), True))
