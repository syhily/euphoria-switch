#!/usr/bin/env python3
import struct,math
from uc_kernels import Engine

e=Engine(); u=e.uc
for tag,addr in {0x4c:0x41e6e4,0x46:0x41e750,0x2b:0x41ecf8,0x2d:0x41f370,0x2a:0x41f3d4,0x2f:0x41f44c,0x25:0x41f500,0x52:0x41e7d8}.items():
    e.p32(0x798e60+tag*4,addr)

def i64(v):return b'\x4c\x08\x00'+struct.pack('<q',v)
def f64(v):return b'\x46\x08\x00'+struct.pack('<d',v)
def op(tag):return bytes([tag,0,0])
def evaluate(expr,float_input=False):
    u.mem_write(e.SRC,expr)
    e.cdecl(0x41d8c0 if float_input else 0x41d890,[e.SRC,len(expr)])
    if float_input:
        from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EDX
        raw=u.reg_read(UC_X86_REG_EAX)|(u.reg_read(UC_X86_REG_EDX)<<32)
        return raw-(1<<64) if raw&(1<<63) else raw
    return struct.unpack('<q',u.mem_read(0x7931c0,8))[0]
def signed(v):return v-(1<<64) if v&(1<<63) else v
MIN=-(1<<63);MAX=(1<<63)-1
cases=[
 ('MAX+1',i64(MAX)+i64(1)+op(0x2b)),
 ('MIN-1',i64(MIN)+i64(1)+op(0x2d)),
 ('MAX*2',i64(MAX)+i64(2)+op(0x2a)),
 ('MIN*-1',i64(MIN)+i64(-1)+op(0x2a)),
 ('unary -MIN',i64(MIN)+op(0x52)),
 ('MIN/-1',i64(MIN)+i64(-1)+op(0x2f)),
 ('MIN%-1',i64(MIN)+i64(-1)+op(0x25)),
 ('1/0',i64(1)+i64(0)+op(0x2f)),
 ('1%0',i64(1)+i64(0)+op(0x25)),
 ('-7/2',i64(-7)+i64(2)+op(0x2f)),
 ('-7%2',i64(-7)+i64(2)+op(0x25)),
]
for name,expr in cases:print(name,evaluate(expr))
for name,v in [('1.9',1.9),('-1.9',-1.9),('2^63',float(1<<63)),('-2^63-4096',float(MIN)-4096.0),('+Inf',float('inf')),('-Inf',float('-inf')),('NaN',float('nan'))]:
 print('float->int',name,evaluate(f64(v),True))
