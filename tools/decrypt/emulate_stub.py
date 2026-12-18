#!/usr/bin/env python3
"""SteelBox container of 乐园.exe, executed in Unicorn: the stub's S-box generator (0x401158),
key schedule (0x401244), CBC decryption (0x4014A3) and LZ decompressor (0x40182C).

Written next to this script: sbox_runtime.bin and header_sched.bin (the inputs of
blockcipher.py) and protection_module.bin (the decrypted protection module).
Needs the unicorn package.   Usage: emulate_stub.py [乐园.exe]
"""

import struct
import sys
from pathlib import Path
from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import *

EXE = Path(sys.argv[1] if len(sys.argv) > 1 else "乐园.exe").read_bytes()
STUB_TEXT = EXE[0x1000:0x9000]
STUB_RDATA = EXE[0x9000:0xA000]
STUB_DATA = EXE[0xA000:0xD000]
OUT = Path(__file__).resolve().parent

BASE = 0x400000
HEAP = 0x20000000
HEAP_TOP = 0x21000000
STACK = 0x30000000
STACK_TOP = 0x30100000
TRAP = 0x70000000
STOP = 0x7000FF00

API = {
    "HeapCreate": 0,
    "TerminateProcess": 1,
    "LoadLibraryW": 2,
    "GetModuleHandleA": 3,
    "GetModuleFileNameA": 4,
    "GetEnvironmentVariableA": 5,
    "GetVersionExA": 6,
    "HeapDestroy": 7,
    "VirtualFree": 8,
    "HeapFree": 9,
    "HeapAlloc": 10,
    "GetCommandLineA": 11,
    "GetVersion": 12,
    "ExitProcess": 13,
    "VirtualAlloc": 14,
    "HeapReAlloc": 15,
    "IsBadWritePtr": 16,
    "GetCurrentProcess": 17,
    "GetLastError": 18,
    "SetConsoleCtrlHandler": 19,
    "WriteFile": 20,
    "GetStdHandle": 21,
    "ReadFile": 22,
    "SetFilePointer": 23,
    "UnhandledExceptionFilter": 24,
    "FreeEnvironmentStringsA": 25,
    "FreeEnvironmentStringsW": 26,
    "WideCharToMultiByte": 27,
    "GetEnvironmentStrings": 28,
    "GetEnvironmentStringsW": 29,
    "SetHandleCount": 30,
    "GetFileType": 31,
    "GetStartupInfoA": 32,
    "RtlUnwind": 33,
    "GetProcAddress": 34,
    "LoadLibraryA": 35,
    "SetStdHandle": 36,
    "FlushFileBuffers": 37,
    "CloseHandle": 38,
    "CreateFileW": 39,
    "GetCPInfo": 40,
    "GetACP": 41,
    "GetOEMCP": 42,
    "MultiByteToWideChar": 43,
    "LCMapStringA": 44,
    "LCMapStringW": 45,
    "GetStringTypeA": 46,
    "GetStringTypeW": 47,
    "SetEndOfFile": 48,
}

ARGN = {
    "HeapCreate": 3,
    "TerminateProcess": 2,
    "LoadLibraryW": 1,
    "GetModuleHandleA": 1,
    "GetModuleFileNameA": 3,
    "GetEnvironmentVariableA": 3,
    "GetVersionExA": 1,
    "HeapDestroy": 1,
    "VirtualFree": 3,
    "HeapFree": 3,
    "HeapAlloc": 3,
    "GetCommandLineA": 0,
    "GetVersion": 0,
    "ExitProcess": 1,
    "VirtualAlloc": 4,
    "HeapReAlloc": 4,
    "IsBadWritePtr": 2,
    "GetCurrentProcess": 0,
    "GetLastError": 0,
    "SetConsoleCtrlHandler": 2,
    "WriteFile": 5,
    "GetStdHandle": 1,
    "ReadFile": 5,
    "SetFilePointer": 4,
    "UnhandledExceptionFilter": 1,
    "FreeEnvironmentStringsA": 1,
    "FreeEnvironmentStringsW": 1,
    "WideCharToMultiByte": 8,
    "GetEnvironmentStrings": 0,
    "GetEnvironmentStringsW": 0,
    "SetHandleCount": 1,
    "GetFileType": 1,
    "GetStartupInfoA": 1,
    "RtlUnwind": 4,
    "GetProcAddress": 2,
    "LoadLibraryA": 1,
    "SetStdHandle": 2,
    "FlushFileBuffers": 1,
    "CloseHandle": 1,
    "CreateFileW": 7,
    "GetCPInfo": 2,
    "GetACP": 0,
    "GetOEMCP": 0,
    "MultiByteToWideChar": 6,
    "LCMapStringA": 6,
    "LCMapStringW": 6,
    "GetStringTypeA": 4,
    "GetStringTypeW": 4,
    "SetEndOfFile": 1,
}


class Emu:
    def __init__(self):
        self.uc = Uc(UC_ARCH_X86, UC_MODE_32)
        self.uc.mem_map(BASE, 0x200000)
        self.uc.mem_write(BASE + 0x1000, STUB_TEXT)
        self.uc.mem_write(BASE + 0x9000, STUB_RDATA)
        self.uc.mem_write(BASE + 0xA000, STUB_DATA)
        self.uc.mem_map(HEAP, HEAP_TOP - HEAP)
        self.uc.mem_map(STACK, STACK_TOP - STACK)
        self.uc.mem_map(TRAP, 0x10000)
        self.heap = HEAP + 0x10000
        self.uc.reg_write(UC_X86_REG_ESP, STACK_TOP)
        for name, idx in API.items():
            iat = BASE + 0x9000 + idx * 4
            self.uc.mem_write(iat, struct.pack("<I", TRAP + idx * 0x10))
        self.uc.hook_add(UC_HOOK_CODE, self._code, begin=TRAP, end=TRAP + 0x10000 - 1)
        self.stopped = False

    def _code(self, uc, address, size, data):
        if STOP <= address < STOP + 0x10:
            self.stopped = True
            uc.emu_stop()
            return
        if not (TRAP <= address < TRAP + 0x10000):
            return
        idx = (address - TRAP) // 0x10
        name = list(API.keys())[list(API.values()).index(idx)]
        esp = uc.reg_read(UC_X86_REG_ESP)
        args = []
        for i in range(ARGN[name]):
            args.append(int.from_bytes(uc.mem_read(esp + 4 + i * 4, 4), "little"))
        eax = self._api(name, args)
        uc.reg_write(UC_X86_REG_EAX, eax)
        ret = int.from_bytes(uc.mem_read(esp, 4), "little")
        uc.reg_write(UC_X86_REG_ESP, esp + 4 + ARGN[name] * 4)
        uc.reg_write(UC_X86_REG_EIP, ret)

    def _api(self, name, args):
        if name == "HeapCreate":
            return 0x2F000000
        if name == "HeapDestroy":
            return 1
        if name in ("HeapAlloc", "VirtualAlloc"):
            size = args[1] if name == "HeapAlloc" else args[1]
            addr = (self.heap + 0xF) & ~0xF
            self.heap = addr + max(size, 1)
            return addr
        if name == "HeapReAlloc":
            addr = (self.heap + 0xF) & ~0xF
            self.heap = addr + max(args[2], 1)
            return addr
        if name in ("HeapFree", "VirtualFree"):
            return 1
        if name == "IsBadWritePtr":
            return 0
        if name in (
            "GetCurrentProcess",
            "GetLastError",
            "GetVersion",
            "GetACP",
            "GetOEMCP",
            "SetHandleCount",
            "SetStdHandle",
            "SetEndOfFile",
            "FlushFileBuffers",
            "CloseHandle",
            "SetConsoleCtrlHandler",
            "UnhandledExceptionFilter",
            "TerminateProcess",
            "ExitProcess",
        ):
            return 0
        if name == "GetStdHandle":
            return 0xFFFFFFF5
        if name == "GetFileType":
            return 1
        print("UNHANDLED API", name, [hex(a) for a in args])
        return 0

    def call(self, func, args):
        self.stopped = False
        esp = STACK_TOP - 0x1000
        self.uc.reg_write(UC_X86_REG_ESP, esp)
        for a in reversed(args):
            esp -= 4
            self.uc.mem_write(esp, struct.pack("<I", a & 0xFFFFFFFF))
        esp -= 4
        self.uc.mem_write(esp, struct.pack("<I", STOP))
        self.uc.reg_write(UC_X86_REG_ESP, esp)
        self.uc.emu_start(func, STOP + 0x10)
        return self.uc.reg_read(UC_X86_REG_EAX)


def main():
    emu = Emu()
    emu.call(0x401158, [])
    ptr = int.from_bytes(emu.uc.mem_read(BASE + 0xCB60, 4), "little")
    sbox = emu.uc.mem_read(ptr, 0x100)
    (OUT / "sbox_runtime.bin").write_bytes(sbox)

    keymat = EXE[0x1AA008 + 0x170 : 0x1AA008 + 0x17F]
    key_addr, sched_addr, data_addr = 0x20200000, 0x20201000, 0x20300000
    emu.uc.mem_write(key_addr, keymat)
    emu.call(0x401244, [sched_addr, key_addr])
    sched = emu.uc.mem_read(sched_addr, 0x3C)
    (OUT / "header_sched.bin").write_bytes(sched)

    entry = EXE[0x1AA1F8 : 0x1AA1F8 + 0x3EAF4]
    emu.uc.mem_write(data_addr, entry)
    emu.call(0x4014A3, [sched_addr, data_addr, len(entry) // 8])
    raw = emu.uc.mem_read(data_addr, len(entry))
    orig_len = struct.unpack_from("<I", raw, 0)[0]
    comp = bytes(raw[4:])
    src_addr, dst_addr = 0x20500000, 0x20600000
    emu.uc.mem_write(src_addr, comp)
    emu.call(0x40182C, [src_addr, len(comp), dst_addr, orig_len])
    module = emu.uc.mem_read(dst_addr, orig_len)
    (OUT / "protection_module.bin").write_bytes(module)
    print(
        f"S-box, key schedule and protection module ({len(module)} bytes) written to {OUT}/"
    )


if __name__ == "__main__":
    main()
