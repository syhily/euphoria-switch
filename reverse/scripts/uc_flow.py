#!/usr/bin/env python3
import struct
from unicorn.x86_const import UC_X86_REG_EAX
from uc_let import Let
class Flow(Let):
 def code(self,u,a,s,d):
  if a==0xf000600:self.ret(1000);return
  super().code(u,a,s,d)
 def execute(self,addr,cmd,args,raw_mode=False,pc=0x100):
  recs=bytearray();expr=bytearray()
  for kw,raw,typ,data in args:
   off=len(expr);expr+=raw;recs+=struct.pack('<BBHII',kw,0,typ,len(raw) if data is None else data,off)
  self.u.mem_write(self.DATA+0x100,b'\0'*0x100);self.u.mem_write(self.DATA+0x200,b'\0'*0x100)
  if raw_mode:self.u.mem_write(self.DATA+0x100,b'\x02'*0x100)
  self.e.p32(0x7e04e8,self.DATA+0x500);self.e.p32(0x7e04ec,self.DATA+0x600);self.e.p32(self.DATA+0x500+cmd*4,self.DATA+0x100);self.e.p32(self.DATA+0x600+cmd*4,self.DATA+0x200)
  self.u.mem_write(self.DATA+0x1000,bytes(expr));self.u.mem_write(self.DATA+0x2000,bytes(recs));self.e.p32(self.CTX+0x8018,self.DATA+0x3000);self.e.p32(self.CTX+0x801c,self.DATA+0x4000);self.e.p32(self.CTX+0x8020,self.DATA+0x1000)
  self.u.mem_write(self.DATA+0x3000+pc,bytes([len(args)]));self.e.p32(self.DATA+0x4000+pc*4,self.DATA+0x2000);self.e.p32(self.CTX+0x8010,pc);self.e.p32(0x7e04d8,pc);self.e.p32(0x56d3dc,0xf000600)
  self.next_alloc=0x14000000;self.e.cdecl(addr,[]);return self.u.reg_read(UC_X86_REG_EAX)
 def i64(self,v):return b'\x4c\x08\x00'+struct.pack('<q',v)
 def q64(self,a):return struct.unpack('<q',self.u.mem_read(a,8))[0]
 def state(self):return {'pc':self.r32(self.CTX+0x8010),'if_depth':self.u.mem_read(self.CTX+0xa,1)[0],'loop_depth':self.u.mem_read(self.CTX+0x550,1)[0]}
