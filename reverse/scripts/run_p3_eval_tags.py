#!/usr/bin/env python3
"""Phase-III expression-evaluator tag vectors (RE-EUPHORIA.md §15.3 / §15.3a): executes the
real tag machine (`0x41d780` / game `0x41dc64`) through the typed evaluator entries on both
builds for all 31 tag handlers in `eval_tags.json` / `eval_tags_game.json`. Records results and
engine errors for every tag, nested arithmetic and nested/multi-dimensional array indexing,
array index out-of-bounds (`0x1a202`), undeclared variable (`0x1a5ea`), the record type byte,
int64 conversion/wrapping boundaries, float-to-int x87 truncation/indefinite boundaries, and the
4 KiB string temporary slot concatenation boundary (4095 bytes fit, 4096 bytes write the NUL
past the 4096-byte slot). Output `reverse/evidence/p3_eval_tags_vectors{_game}.json` and the game
diff report."""

import hashlib
import json
import struct
import sys
from pathlib import Path

from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EDX, UC_X86_REG_ESP

from common import EVIDENCE_ROOT, EVAL_TAGS
from uc_cmd import CmdHarness, GAME, write_diff

if GAME:
    import game_map
    from uc_cgact_game import G

    _TABLE = game_map.startup_eval_table()
    INT_EVAL = _TABLE[0x7E0634][2]
    FLT_TO_INT_EVAL = _TABLE[0x7E0638][2]
    FLOAT_EVAL = _TABLE[0x7E064C][2]
    STR3_EVAL = _TABLE[0x7E0670][2]
    STR4_EVAL = _TABLE[0x7E067C][2]
    TAG_FILE = Path(__file__).with_name("eval_tags_game.json")
    TAG_JSON = {int(k): int(v, 16) for k, v in json.loads(TAG_FILE.read_text()).items()}
    TEMP_TABLE = 0x798F60
    FLOAT_STACK = 0x796F60
    MALLOC_ADDR = G["malloc"]
    FP_INIT = game_map.game_function(0x45F3DF) - 0x38
else:
    INT_EVAL = 0x41D890
    FLT_TO_INT_EVAL = 0x41D8C0
    FLOAT_EVAL = 0x41D940
    STR3_EVAL = 0x41D744
    STR4_EVAL = 0x41D85C
    TAG_JSON = {int(k): int(v) for k, v in json.loads(EVAL_TAGS.read_text()).items()}
    TEMP_TABLE = 0x7971C0
    FLOAT_STACK = 0x7951C0
    MALLOC_ADDR = 0x45F17C
    FP_INIT = 0x45F3A7
SUFFIX = "_game" if GAME else ""


def rec(tag, payload=b""):
    return bytes([tag]) + struct.pack("<H", len(payload)) + payload


def i8(v):
    return rec(0x42, struct.pack("<b", v))


def i16(v):
    return rec(0x57, struct.pack("<h", v))


def i32(v):
    return rec(0x49, struct.pack("<i", v))


def i64(v):
    return rec(0x4C, struct.pack("<q", v))


def f64(v):
    return rec(0x46, struct.pack("<d", v))


def string_literal(b):
    if isinstance(b, str):
        b = b.encode()
    return rec(0x4D, b'"' + b + b'"')


def var_value(slot, scope=0x40):
    return rec(0x48, bytes([scope]) + struct.pack("<H", slot))


def var_ref(slot, scope=0x40, tag=0x56):
    return rec(tag, bytes([scope]) + struct.pack("<H", slot))


def op(tag):
    return rec(tag, b"\0")


def index_marker():
    return rec(0x29, b"\0")


class TagHarness(CmdHarness):
    def __init__(self):
        self.addr_tag = {}
        self.hits = set()
        self.engine_allocs = []
        self.track_allocs = False
        super().__init__()
        self.addr_tag = {addr: tag for tag, addr in TAG_JSON.items()}
        self._hook_addresses(tuple(self.addr_tag) + (MALLOC_ADDR,))
        self.e.cdecl(FP_INIT, [])
        self.u.mem_write(TEMP_TABLE, b"\0" * 0x600)

    def _hook_code(self, u, a, size, ud):
        if self.addr_tag:
            tag = self.addr_tag.get(a)
            if tag is not None:
                self.hits.add(tag)
        if self.track_allocs and a == MALLOC_ADDR:
            esp = u.reg_read(UC_X86_REG_ESP)
            self.engine_allocs.append(self.r32(esp + 4))
        super()._hook_code(u, a, size, ud)

    def ev_int(self, expr, which=None):
        which = which or INT_EVAL
        p = self.alloc(len(expr))
        self.u.mem_write(p, expr)
        self.errors = []
        self.e.cdecl(which, [p, len(expr)])
        v = self.u.reg_read(UC_X86_REG_EAX) | (self.u.reg_read(UC_X86_REG_EDX) << 32)
        if v >> 63:
            v -= 1 << 64
        return v, [e[1] for e in self.errors]

    def ev_flt(self, expr):
        p = self.alloc(len(expr))
        self.u.mem_write(p, expr)
        self.errors = []
        self.e.cdecl(FLOAT_EVAL, [p, len(expr)])
        value = struct.unpack("<d", bytes(self.u.mem_read(FLOAT_STACK, 8)))[0]
        return value, [e[1] for e in self.errors]

    def ev_str(self, expr, which=None):
        which = which or STR4_EVAL
        p = self.alloc(len(expr))
        self.u.mem_write(p, expr)
        d = self.alloc(0x3000)
        self.u.mem_write(d, b"\xaa" * 0x3000)
        self.errors = []
        self.e.cdecl(which, [d, p, len(expr)])
        n = self.u.reg_read(UC_X86_REG_EAX)
        raw = bytes(self.u.mem_read(d, max(0, min(n, 0x3000))))
        return n, raw, [e[1] for e in self.errors]


def make_harness():
    h = TagHarness()
    h.decl_var(1100, 1, (), [42])
    h.decl_var(1101, 1, (3,), [10, 20, 30])
    h.decl_var(1102, 2, (), [2.5])
    h.decl_var(1103, 3, (), [b"hi"])
    h.decl_var(1104, 1, (2, 3), [1, 2, 3, 4, 5, 6])
    h.decl_var(1105, 3, (), [b"456"])
    h.decl_var(1106, 1, (3,), [1, 2, 0])
    return h


def int_vector(h, name, expr, which=None, fresh=False):
    if fresh:
        h = make_harness()
    value, errors = h.ev_int(expr, which)
    return {
        "kind": "int",
        "expression_hex": expr.hex(),
        "result": value,
        "errors": errors,
    }, h


def float_vector(h, name, expr):
    value, errors = h.ev_flt(expr)
    return {
        "kind": "float",
        "expression_hex": expr.hex(),
        "result": value,
        "errors": errors,
    }, h


def string_vector(h, name, expr, which, raw_string=True):
    n, raw, errors = h.ev_str(expr, which)
    return {
        "kind": "string",
        "expression_hex": expr.hex(),
        "result_hex": raw.hex(),
        "result_length": n,
        "errors": errors,
    }, h


def boundary_vector(total):
    h = make_harness()
    a = "A" * 3000
    b = "B" * (total - 3000)
    expr = string_literal(a) + string_literal(b) + op(0x2B)
    h.track_allocs = True
    h.engine_allocs = []
    n, raw, errors = h.ev_str(expr, STR4_EVAL)
    h.track_allocs = False
    p0 = h.r32(TEMP_TABLE + 4)
    p1 = h.r32(TEMP_TABLE + 8)
    next_byte = h.u.mem_read(p1, 1)[0] if p1 else None
    return {
        "kind": "string_boundary",
        "result_length": n,
        "result_sha256": hashlib.sha256(raw).hexdigest(),
        "temp_slot_malloc_bytes": list(h.engine_allocs),
        "adjacent_temp_slot_bytes": p1 - p0 if p0 and p1 else None,
        "next_slot_first_byte": next_byte,
        "overflowed_slot": bool(next_byte == 0),
        "errors": errors,
    }, h


def main():
    vectors = {}
    hits = set()

    def add_int(h, name, expr, which=None, fresh=False):
        vec, used = int_vector(h, name, expr, which, fresh)
        vectors[name] = vec
        hits.update(used.hits)

    def add_float(h, name, expr):
        vec, used = float_vector(h, name, expr)
        vectors[name] = vec
        hits.update(used.hits)

    def add_str(h, name, expr, which):
        vec, used = string_vector(h, name, expr, which)
        vectors[name] = vec
        hits.update(used.hits)

    h = make_harness()
    add_int(h, "tag_0_unknown", rec(0), fresh=True)
    add_int(h, "tag_33_ne", i8(3) + i8(4) + op(0x21))
    add_int(h, "tag_37_mod", i8(-7) + i8(2) + op(0x25))
    add_int(h, "tag_37_mod_zero", i8(1) + i8(0) + op(0x25))
    add_int(h, "tag_38_logical_and", i8(1) + i8(0) + op(0x26))
    add_int(h, "tag_41_array_read", var_ref(1101) + i8(1) + index_marker())
    add_int(
        h,
        "tag_41_array_nested_index",
        var_ref(1101) + var_ref(1106) + i8(0) + index_marker() + index_marker(),
    )
    add_int(
        h,
        "tag_41_array_two_dimensions",
        var_ref(1104) + i8(1) + i8(2) + index_marker(),
    )
    add_int(
        h,
        "tag_41_array_oob_negative",
        var_ref(1101) + i8(-1) + index_marker(),
        fresh=True,
    )
    add_int(
        h,
        "tag_41_array_oob_high",
        var_ref(1101) + i8(3) + index_marker(),
        fresh=True,
    )
    add_int(h, "tag_42_mul", i8(3) + i8(4) + op(0x2A))
    add_int(h, "tag_43_add_int", i8(3) + i8(4) + op(0x2B))
    add_int(
        h,
        "nested_parentheses",
        i8(3) + i8(4) + op(0x2B) + i8(2) + op(0x2A),
    )
    add_float(h, "tag_43_add_float", f64(1.5) + f64(2.25) + op(0x2B))
    add_int(h, "tag_44_noop", i8(7) + op(0x2C))
    add_int(h, "tag_45_sub", i8(3) + i8(4) + op(0x2D))
    add_int(h, "tag_47_div_negative", i8(-7) + i8(2) + op(0x2F))
    add_int(h, "tag_47_div_zero", i8(1) + i8(0) + op(0x2F))
    add_int(h, "tag_60_lt", i8(2) + i8(3) + op(0x3C))
    add_int(h, "tag_61_eq", i8(3) + i8(3) + op(0x3D))
    add_int(h, "tag_62_gt", i8(2) + i8(3) + op(0x3E))
    add_int(h, "tag_65_bitand", i8(6) + i8(3) + op(0x41))
    add_int(h, "tag_66_i8", i8(-2))
    add_float(h, "tag_70_f64", f64(2.5))
    add_int(h, "tag_72_var_read", var_value(1100))
    add_int(h, "tag_73_i32", i32(-123456))
    add_int(h, "tag_76_i64", i64(-1234567890123))
    add_str(h, "tag_77_string_literal", string_literal("AB"), STR4_EVAL)
    add_str(
        h, "tag_77_string_escapes", string_literal(b"A\\nB\\tC\\\\D\\\\E"), STR4_EVAL
    )
    add_int(h, "tag_79_bitor", i8(4) + i8(1) + op(0x4F))
    add_int(h, "tag_82_neg_int", i8(5) + op(0x52))
    add_float(h, "tag_82_neg_float", f64(2.5) + op(0x52))
    add_int(h, "tag_83_le", i8(3) + i8(3) + op(0x53))
    add_int(h, "tag_86_var_ref_index", var_ref(1101) + i8(1) + index_marker())
    add_int(h, "tag_87_i16", i16(-1234))
    add_int(h, "tag_90_ge", i8(3) + i8(4) + op(0x5A))
    add_int(h, "tag_94_xor", i8(5) + i8(1) + op(0x5E))
    add_int(h, "tag_105_cast_to_int", string_literal("456") + op(0x69))
    add_int(h, "tag_105_cast_to_int_negative", string_literal("-12") + op(0x69))
    add_str(h, "tag_115_cast_to_string_int", i8(123) + op(0x73), STR3_EVAL)
    add_str(h, "tag_115_cast_to_string_negative", i8(-12) + op(0x73), STR3_EVAL)
    add_str(h, "tag_115_cast_to_string_float", f64(1.5) + op(0x73), STR4_EVAL)
    add_str(h, "tag_115_cast_to_string_float_pi", f64(3.14159) + op(0x73), STR4_EVAL)
    add_int(h, "tag_118_lvalue_ref", var_ref(1100, tag=0x76))
    add_int(h, "tag_124_logical_or", i8(0) + i8(3) + op(0x7C))
    add_str(
        h,
        "tag_43_add_string",
        string_literal("AB") + string_literal("CD") + op(0x2B),
        STR4_EVAL,
    )
    add_int(h, "var_missing", var_value(1999), fresh=True)

    i64_min = -(1 << 63)
    i64_max = (1 << 63) - 1
    add_int(h, "int64_max_add_1", i64(i64_max) + i64(1) + op(0x2B))
    add_int(h, "int64_min_sub_1", i64(i64_min) + i64(1) + op(0x2D))
    add_int(h, "int64_max_mul_2", i64(i64_max) + i64(2) + op(0x2A))
    add_int(h, "int64_min_mul_minus_1", i64(i64_min) + i64(-1) + op(0x2A))
    add_int(h, "unary_neg_int64_min", i64(i64_min) + op(0x52))
    add_int(h, "int64_min_div_minus_1", i64(i64_min) + i64(-1) + op(0x2F))
    add_int(h, "int64_min_mod_minus_1", i64(i64_min) + i64(-1) + op(0x25))
    for name, val in (
        ("float_to_int_1_9", 1.9),
        ("float_to_int_neg_1_9", -1.9),
        ("float_to_int_2_pow_63", float(1 << 63)),
        ("float_to_int_below_min", float(i64_min) - 4096.0),
        ("float_to_int_pos_inf", float("inf")),
        ("float_to_int_neg_inf", float("-inf")),
        ("float_to_int_nan", float("nan")),
    ):
        add_int(h, name, f64(val), FLT_TO_INT_EVAL, fresh=True)

    vectors["string_concat_4095"], used = boundary_vector(4095)
    hits.update(used.hits)
    vectors["string_concat_4096"], used = boundary_vector(4096)
    hits.update(used.hits)

    expected_tags = sorted(TAG_JSON)
    assert sorted(hits) == expected_tags, (
        sorted(set(expected_tags) - hits),
        sorted(hits - set(expected_tags)),
    )
    out = {
        "handler_count": len(TAG_JSON),
        "handler_tags": expected_tags,
        "tags_exercised": sorted(hits),
        "vectors": vectors,
    }
    dst = EVIDENCE_ROOT / f"p3_eval_tags_vectors{SUFFIX}.json"
    with dst.open("w") as f:
        json.dump(out, f, indent=2)
        f.write("\n")
    print(
        f"p3 eval-tag vectors: {len(TAG_JSON)} handlers, {len(vectors)} cases -> {dst}"
    )
    if GAME:
        write_diff(
            "p3_eval_tags_vectors",
            out,
            {"int_eval": INT_EVAL, "float_eval": FLOAT_EVAL},
        )


if __name__ == "__main__":
    main()
