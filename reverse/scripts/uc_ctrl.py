#!/usr/bin/env python3
"""Function-level emulation of pure-logic handlers in the real 0.474 SDK exe (Unicorn).
Scenario: LOOPEND (0x440620) on a synthetic task context (ctx). Records before/after."""
import struct, pefile
from common import SDK_EXE
from unicorn import Uc, UC_ARCH_X86, UC_MODE_32
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_EAX
pe = pefile.PE(str(SDK_EXE)); BASE = pe.OPTIONAL_HEADER.ImageBase; IMG = SDK_EXE.read_bytes()
uc = Uc(UC_ARCH_X86, UC_MODE_32); pages=set()
for s in pe.sections:
    v=BASE+s.VirtualAddress; span=max(s.Misc_VirtualSize, s.SizeOfRawData)
    for p in range((v//0x1000)*0x1000, ((v+span)//0x1000+1)*0x1000, 0x1000): pages.add(p)
runs=[]
for p in sorted(pages):
    if runs and p==runs[-1][1]: runs[-1][1]=p+0x1000
    else: runs.append([p,p+0x1000])
for a,b in runs: uc.mem_map(a,b-a)
for s in pe.sections:
    v=BASE+s.VirtualAddress; uc.mem_write(v, IMG[s.PointerToRawData:s.PointerToRawData+s.SizeOfRawData])
STACK=0x100000; uc.mem_map(STACK,0x20000); TOP=STACK+0x20000-0x1000; RET=0x0F000000; uc.mem_map(RET,0x1000)
CTX=0x10000000; uc.mem_map(CTX,0x10000)
uc.mem_write(0x7e04c4, struct.pack('<I', CTX))
def rd(a): return struct.unpack('<I', uc.mem_read(a,4))[0]
def r64(a): return struct.unpack('<q', uc.mem_read(a,8))[0]
def call(addr):
    esp=TOP-4; uc.mem_write(esp, struct.pack('<I', RET)); uc.reg_write(UC_X86_REG_ESP, esp); uc.reg_write(UC_X86_REG_EBP, TOP)
    uc.emu_start(addr, RET, count=100000); return uc.reg_read(UC_X86_REG_EAX)
def scenario(name, ld, counter, limit, body_pc, pc_before):
    uc.mem_write(CTX, b'\0'*0x10000)
    uc.mem_write(CTX+0x550, bytes([ld]))
    uc.mem_write(CTX+0x590+(ld)*4 - 4 + 4, struct.pack('<I', body_pc))   # body_pc[ld-1] lives at 0x590 + ld*4
    uc.mem_write(CTX+0x790+ld*8, struct.pack('<q', counter))            # counter[ld-1] at 0x790 + ld*8
    uc.mem_write(CTX+0x990+ld*8, struct.pack('<q', limit))              # limit[ld-1]  at 0x990 + ld*8
    uc.mem_write(CTX+0x8010, struct.pack('<I', pc_before))
    uc.mem_write(CTX+0x551+ld-1, bytes([2]))                            # loop_ifdepth[ld-1] = 2
    ret = call(0x440620)
    ld2 = uc.mem_read(CTX+0x550,1)[0]
    print(f'{name:34s} in: ld={ld} counter={counter} limit={limit} pc={pc_before}  ->  ret={ret:#x} ld={ld2} '
          f'counter[0]={r64(CTX+0x790)} counter[1]={r64(CTX+0x798)} pc={rd(CTX+0x8010)} if_depth={uc.mem_read(CTX+0xa,1)[0]} body[0]={rd(CTX+0x594):#x}')
scenario('A: counter<limit (continue)', 1, 1, 3, 0x1234, 0x1300)
scenario('B: counter==limit (exit)', 1, 3, 3, 0x1234, 0x1300)
scenario('C: infinite limit=-1 (continue)', 1, 1000, -1, 0x1234, 0x1300)
scenario('D: nested, inner exits', 2, 5, 5, 0x1234, 0x1300)
scenario('E: LOOPEND with no loop (ld=0)', 0, 0, 0, 0x1234, 0x1300)
print('error string @0x1a658:', bytes(uc.mem_read(BASE+0x1a658, 40)))
