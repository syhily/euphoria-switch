#!/usr/bin/env python3
import struct
from collections import deque
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_EDI,UC_X86_REG_ESI,UC_X86_REG_ESP,UC_X86_REG_EIP
from uc_kernels import Engine
class Scheduler(Engine):
 def __init__(self):
  super().__init__();self.u=self.uc;self.DATA=0x12000000;self.u.mem_map(self.DATA,0x200000);self.order=[];self.markers={};self.nodes={};self.trace=deque(maxlen=30)
  self.u.hook_add(UC_HOOK_CODE,self.code)
 def ret(self,v=0):
  sp=self.u.reg_read(UC_X86_REG_ESP);dst=self.r32(sp);self.u.reg_write(UC_X86_REG_ESP,sp+4);self.u.reg_write(UC_X86_REG_EIP,dst);self.u.reg_write(UC_X86_REG_EAX,v)
 def r32(self,a):return struct.unpack('<I',self.u.mem_read(a,4))[0]
 def code(self,u,a,s,d):
  self.trace.append(hex(a))
  if a in (0x56d3dc,0x404598):self.ret(0);return
  if a==0x56d3a0:
   p=u.reg_read(UC_X86_REG_ESP)+4;dst=self.r32(p);u.mem_write(dst,b'\0'*8);self.ret(0);return
  if a in self.markers:
   cur=self.r32(0x7e04c4);self.order.append(self.markers[a].get(cur,hex(cur)));self.ret(0xffffffff);return
 def manager(self,names):
  M=self.DATA+0x40000;self.p32(M,M+0x1000);self.p32(M+0x20,len(names))
  for i,name in enumerate(names):
   node=M+0x1000+i*0x100;ctx=M+0x3000+i*0x2000;handlers=M+0x20000+i*0x1000;table=M+0x30000+i*0x1000
   self.u.mem_write(node,b'\0'*0x100);self.u.mem_write(ctx,b'\0'*0x2000)
   self.p32(node+0x34,ctx);self.p32(node,ctx);self.p32(node+4,ctx+8);self.p32(node+0x10,M)
   self.p32(ctx,1);self.p32(ctx+4,0);self.u.mem_write(ctx+0x30,b'\0');self.u.mem_write(ctx+9,b'\0')
   self.p32(ctx+0x8010,0);self.p32(ctx+0x8014,table);self.p32(table,handlers);self.p32(handlers,(0x0f000100+i))
   self.u.mem_write(ctx+0x8004,b'\x01\x01');self.p32(ctx+0x8008,0);self.p32(ctx+0x800c,0)
   self.markers[0x0f000100+i]={ctx:name,node:name};self.nodes[name]=(node,ctx,handlers)
   if i:self.p32(M+0x1000+(i-1)*0x100+0xc,node);self.p32(node+8,M+0x1000+(i-1)*0x100)
  self.p32(0x7e0158,0);self.p32(0x7e015c,0);self.p32(0x7e04c4,0);self.p32(0x7e04c8,0);self.u.mem_write(0x596700,b'\0');self.u.mem_write(0x7e0288,b'\x01');self.u.mem_write(0x7e05e8,b'\0');self.u.mem_write(0x7e0274,b'\0')
  return M
 def run_loop(self,M):self.order=[];self.custom(0x404208,M,0,0,[]);return list(self.order)
