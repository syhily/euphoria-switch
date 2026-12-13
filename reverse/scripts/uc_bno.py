#!/usr/bin/env python3
import struct,json
from uc_cgact import CGAct
from unicorn.x86_const import UC_X86_REG_ESP
class BNO(CGAct):
 def __init__(self,pattern=b'\x7f'+b'\xff'*7,outline=0,drawmode=0):
  super().__init__();self.pattern=pattern;self.raster=0;self.blit=[];self.e.p32(0x5b353c,1)
  self.e.p32(0x7e07a4+4,0x1400f000);self.e.p32(0x7e07c4+4,8);self.e.p32(0x78dc40+8*4,8)
  for a in (0x5b35a0,0x5b35c0):self.e.p32(a+4,0x00010203)
  self.e.p32(0x5b3540+4,8);self.e.p32(0x5b3560+4,8);self.e.p32(0x5b3580+4,8)
  self.u.mem_write(0x5b35e0+1,b'\0');self.u.mem_write(0x5b35e8+1,b'\0');self.u.mem_write(0x5b35f0+1,b'\0');self.u.mem_write(0x5b35f8+1,bytes([drawmode]))
 def code(self,u,a,size,ud):
  if a==0x43d4c8:
   self.raster+=1;esp=u.reg_read(UC_X86_REG_ESP);wp=self.r32(esp+0x18);hp=self.r32(esp+0x1c)
   if wp:self.e.p32(wp,8)
   if hp:self.e.p32(hp,8)
   u.mem_write(0x1400f000,self.pattern);self.ret(0);return
  if a in (0x405d88,0x4078f0):
   esp=u.reg_read(UC_X86_REG_ESP);self.blit.append((a,[self.r32(esp+o) for o in (0x18,0x1c,0x24,0x28,0x30)],bytes(u.mem_read(0x1400f000,8)).hex()))
  super().code(u,a,size,ud)
 def run(self,x=0,y=0,string=b'A',set_value=None,w=8):
  self.setup_layer('A',w,8,[(10,20,30,40)]*(w*8));self.raster=0;self.blit=[]
  args=[(0,b'A'),(7,string),(8,x),(9,y),(56,1),(57,1)]
  if set_value is not None:args.append((5,set_value))
  r=self.command(args)
  return r,self.state('A'),self.raster,self.blit
if __name__=='__main__':
 b=BNO();print(b.run())
