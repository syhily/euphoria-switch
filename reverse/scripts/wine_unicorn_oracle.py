"""Unicorn reference executor for Wine W1 shared case inputs (never writes reverse/evidence/)."""

import hashlib
import struct
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from wine_cases import ARENA_BASE, ARENA_SIZE, COUNTS_ADDR, build_consts

def run_unicorn_cases(is_game, exe_path, common_ops, cases):
    import pefile
    from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE, UC_HOOK_MEM_INVALID, UC_HOOK_MEM_READ
    from unicorn.x86_const import (
        UC_X86_REG_EAX,
        UC_X86_REG_ECX,
        UC_X86_REG_EDX,
        UC_X86_REG_EIP,
        UC_X86_REG_ESP,
        UC_X86_REG_FPCW,
        UC_X86_REG_ST0,
    )

    C = build_consts(is_game)
    pe = pefile.PE(str(exe_path))
    base = pe.OPTIONAL_HEADER.ImageBase
    uc = Uc(UC_ARCH_X86, UC_MODE_32)
    uc.reg_write(UC_X86_REG_FPCW, 0x027F)
    uc.mem_map(base, (pe.OPTIONAL_HEADER.SizeOfImage + 0xFFF) & ~0xFFF)
    uc.mem_write(base, pe.get_memory_mapped_image())
    uc.mem_map(ARENA_BASE, ARENA_SIZE)
    uc.mem_map(0x2C000000, 0x20000)
    uc.mem_map(0x2D000000, 0x10000)
    uc.mem_map(0, 0x10000)
    uc.mem_write(0, struct.pack("<I", 0xFFFFFFFF))

    STUB_REGION = 0x2D000000
    HEAP_STATE = STUB_REGION + 0x8000
    uc.mem_write(HEAP_STATE, struct.pack("<I", 0x1B000000))
    uc.mem_map(0x1B000000, 0x2000000)

    def machine_bump_heap_alloc():
        return b"".join([
            b"\x8b\x4c\x24\x08",
            b"\x8b\xc1",
            b"\x83\xc0\x1f",
            b"\x83\xe0\xf0",
            b"\x50",
            b"\x8b\x15" + struct.pack("<I", HEAP_STATE),
            b"\x01\xc2",
            b"\x89\x15" + struct.pack("<I", HEAP_STATE),
            b"\x58",
            b"\x8b\x15" + struct.pack("<I", HEAP_STATE),
            b"\x29\xc2",
            b"\x89\x0a",
            b"\x8d\x42\x10",
            b"\xc2\x0c\x00",
        ])

    heap_alloc_va = STUB_REGION + 0x100
    uc.mem_write(heap_alloc_va, machine_bump_heap_alloc())

    ha = heap_alloc_va
    hr = STUB_REGION + 0x200
    parts = []
    parts.append(b"\x51\x53\x56\x57")
    parts.append(b"\x8b\x74\x24\x1c")
    parts.append(b"\x8b\x44\x24\x20")
    parts.append(b"\x85\xf6")
    off = len(b"".join(parts)) + 2
    parts.append(b"\x75")
    parts.append(b"JNZ")
    buf = bytearray(b"".join([b"\x51\x53\x56\x57", b"\x8b\x74\x24\x1c", b"\x8b\x44\x24\x20", b"\x85\xf6"]))
    jnz_at = len(buf)
    buf += b"\x75\x00"
    buf += b"\x50"
    call1_off = len(buf)
    buf += b"\xe8\x00\x00\x00\x00"
    jmp_end = len(buf)
    buf += b"\xeb\x00"
    has_old_label = len(buf)
    buf += b"\x50"
    call2_off = len(buf)
    buf += b"\xe8\x00\x00\x00\x00"
    buf += b"\x89\xc7"
    buf += b"\x8b\x4e\xf0"
    buf += b"\x3b\x4c\x24\x20"
    buf += b"\x76\x03"
    buf += b"\x8b\x4c\x24\x20"
    buf += b"\x57"
    buf += b"\xf3\xa4"
    buf += b"\x5f"
    buf += b"\x89\xf8"
    end_label = len(buf)
    buf += b"\x5f\x5e\x5b\x59"
    buf += b"\xc2\x10\x00"
    buf[jnz_at + 1] = has_old_label - (jnz_at + 2)
    buf[jmp_end + 1] = end_label - (jmp_end + 2)
    for coff in (call1_off, call2_off):
        rel = ha - (hr + coff + 5)
        buf[coff + 1:coff + 5] = struct.pack("<i", rel)
    uc.mem_write(hr, bytes(buf))

    free_va = STUB_REGION + 0x300
    uc.mem_write(free_va, b"\xb8\x01\x00\x00\x00\xc2\x08\x00")
    gph_va = STUB_REGION + 0x400
    uc.mem_write(gph_va, b"\xb8\x00\x00\x34\x12\xc3")

    pe.parse_data_directories(directories=[pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_IMPORT"]])
    for entry in pe.DIRECTORY_ENTRY_IMPORT:
        for imp in entry.imports:
            nm = imp.name.decode() if imp.name else ""
            target = None
            if nm == "HeapAlloc":
                target = heap_alloc_va
            elif nm == "HeapReAlloc":
                target = hr
            elif nm == "HeapFree":
                target = free_va
            elif nm == "GetProcessHeap":
                target = gph_va
            if target is not None:
                uc.mem_write(imp.address, struct.pack("<I", target))

    DLG_STUB = STUB_REGION + 0x500
    SC_STUB = STUB_REGION + 0x600
    uc.mem_write(DLG_STUB, b"\xff\x05" + struct.pack("<I", COUNTS_ADDR) + b"\x8b\x44\x24\x04\xa3" + struct.pack("<I", COUNTS_ADDR + 8) + b"\xb8\x01\x00\x00\x00\xc2\x14\x00")
    uc.mem_write(SC_STUB, b"\xff\x05" + struct.pack("<I", COUNTS_ADDR + 4) + b"\xb8\x01\x00\x00\x00\xc2\x04\x00")

    END_SENTINEL = 0x2C018000
    uc.mem_write(END_SENTINEL, b"\xcc")

    stop_box = {"stop": False}
    def on_code(u, a, size, ud):
        if a == END_SENTINEL:
            u.emu_stop()
    h_code = uc.hook_add(UC_HOOK_CODE, on_code)

    def write_u32(addr, v):
        uc.mem_write(addr, struct.pack("<I", v & 0xFFFFFFFF))

    def apply_ops(ops):
        for addr, data in ops:
            uc.mem_write(addr, bytes(data))

    def run_once(fn, eax, edx, ecx, stack, count=20_000_000):
        uc.mem_write(0x2C000000, b"\x00" * 0x18000)
        uc.mem_write(END_SENTINEL, b"\xcc")
        esp = 0x2C008000
        items = [END_SENTINEL] + [s & 0xFFFFFFFF for s in stack]
        uc.mem_write(esp, struct.pack("<" + "I" * len(items), *items))
        uc.reg_write(UC_X86_REG_ESP, esp)
        uc.reg_write(UC_X86_REG_EAX, eax & 0xFFFFFFFF)
        uc.reg_write(UC_X86_REG_EDX, edx & 0xFFFFFFFF)
        uc.reg_write(UC_X86_REG_ECX, ecx & 0xFFFFFFFF)
        uc.reg_write(UC_X86_REG_FPCW, 0x027F)
        exc = None
        fault = []
        def hinv(u, acc, a, sz, val, ud):
            fault.append((acc, a, sz, u.reg_read(UC_X86_REG_EIP)))
            return False
        null_deref = []
        def hread_null(u, acc, a, sz, val, ud):
            if a < 0x1000:
                eip = u.reg_read(UC_X86_REG_EIP)
                code = bytes(u.mem_read(eip, 4))
                if 0x64 not in code[:2]:
                    null_deref.append((hex(eip), hex(a)))
                    u.emu_stop()
                    return False
            return True
        hrn = uc.hook_add(UC_HOOK_MEM_READ, hread_null)
        hf = uc.hook_add(UC_HOOK_MEM_INVALID, hinv)
        try:
            uc.emu_start(fn, END_SENTINEL, count=count)
        except Exception as e:
            exc = str(e)
        uc.hook_del(hf)
        uc.hook_del(hrn)
        if null_deref:
            fault.append((19, int(null_deref[0][1], 16), 1, int(null_deref[0][0], 16)))
        eax_out = uc.reg_read(UC_X86_REG_EAX)
        edx_out = uc.reg_read(UC_X86_REG_EDX)
        ecx_out = uc.reg_read(UC_X86_REG_ECX)
        fpcw = uc.reg_read(UC_X86_REG_FPCW)
        try:
            st0b = struct.pack("<d", float(uc.reg_read(UC_X86_REG_ST0))) + b"\x00\x00"
        except Exception:
            st0b = b"\x00" * 10
        completed = (exc is None and not fault and uc.reg_read(UC_X86_REG_EIP) == END_SENTINEL)
        fcode_str = f"fault: {fault[:1]} exc={exc} eip={uc.reg_read(UC_X86_REG_EIP):#x}" if not completed else ""
        return completed, eax_out, edx_out, ecx_out, (0x027F if not completed else fpcw), st0b, fcode_str

    arena_zero = bytearray(b"\x00" * ARENA_SIZE)
    uc.mem_write(ARENA_BASE, bytes(arena_zero))
    apply_ops(common_ops)
    write_u32(C["heap_g"], 0x12340000)
    run_once(C["tag_init"], 0, 0, 0, [1])

    results = {}
    for c in cases:
        if c["reset_arena"]:
            uc.mem_write(ARENA_BASE, bytes(arena_zero))
        apply_ops(common_ops)
        apply_ops(c["patches"])
        write_u32(C["heap_g"], 0x12340000)
        uc.mem_write(COUNTS_ADDR, struct.pack("<3I", 0, 0, 0))
        uc.mem_write(C["iat_dialog"], struct.pack("<I", DLG_STUB))
        uc.mem_write(C["iat_sc"], struct.pack("<I", SC_STUB))

        completed, eax_o, edx_o, ecx_o, fpcw, st0b, fcode_str = run_once(
            c["fn"], c["eax"], c["edx"], c["ecx"], c["stack"]
        )
        rdata = []
        for addr, size in c["reads"]:
            raw = bytes(uc.mem_read(addr, size))
            rdata.append({"addr": addr, "size": size, "sha256": hashlib.sha256(raw).hexdigest(), "hex_head": raw[:512].hex()})
        results[c["id"]] = {
            "completed": 1 if completed else 0,
            "eax": eax_o,
            "edx": edx_o,
            "ecx": ecx_o,
            "stack_delta": 0,
            "fpcw": fpcw,
            "st0_hex": st0b.hex(),
            "fault_code": (0xC0000005 if fcode_str else 0),
            "fault_eip": int(fcode_str.rsplit("eip=", 1)[1], 16) if "eip=" in fcode_str else 0,
            "dlg_calls": struct.unpack("<I", bytes(uc.mem_read(COUNTS_ADDR, 4)))[0],
            "sc_calls": struct.unpack("<I", bytes(uc.mem_read(COUNTS_ADDR + 4, 4)))[0],
            "reads": rdata,
            "fault_detail": fcode_str,
        }
    uc.hook_del(h_code)
    return results
