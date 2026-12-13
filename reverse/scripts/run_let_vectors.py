#!/usr/bin/env python3
import json,struct
from common import EVIDENCE_ROOT
from uc_let import Let
from unicorn.x86_const import UC_X86_REG_ESP
class InpLet(Let):
 def __init__(self):
  super().__init__();self.inp_index=0;self.e.p32(0x798e60+0x56*4,0xf000500)
 def ref(self,slot,index=None):
  if index is not None:
   self.inp_index=index
   return b'\x56\x03\x00\x40\x7a\x00'
  return super().ref(slot,index)
 def code(self,u,a,s,d):
  if a==0xf000500:
   self.e.p32(0x7989c8,self.r32(0x7989c8)+6);self.e.p32(0x793160,122);self.e.p32(0x793168,self.inp_index);self.e.p32(0x79316c,0);self.ret(0);return
  super().code(u,a,s,d)
out={}

l=Let();assert l.run(110,l.rhs_int(0x123))==0;v=l.eval_int(l.ref(110));assert v==0x123
out['menu_int']={'written':0x123,'read_back':v,'backing':hex(l.r32(0x7e0168))}
l=Let();assert l.run(110,l.rhs_float(1.9),rhs_type=2)==0;v=l.eval_int(l.ref(110));assert v==1
out['menu_float_to_int']={'written':1.9,'read_back':v}

for slot,name,addr in ((96,'window_min',0x7e0698),(97,'window_close',0x7e069c),(98,'window_caption',0x7e06a0),(123,'keylast',0x7e0684),(124,'mouselast',0x7e0688)):
 l=Let();l.u.mem_write(addr,b'\x7f');assert l.run(slot,l.rhs_int(0))==0;v=l.eval_int(l.ref(slot));assert v==0
 out[name]={'initial':0x7f,'written':0,'read_back':v}

for slot,name,off in ((100,'text',0x38),(101,'text_flag',0x3c)):
 l=Let();dest=l.r32(l.TXT+off);l.u.mem_write(dest,b'abc\0');l.e.p32(l.TXT+0x68,7);assert l.run(slot,l.rhs_str(b''),rhs_type=0)==0
 value,n=l.eval_str(l.ref(slot));assert value==b'' and n==0 and l.r32(l.TXT+0x68)==7
 out[name]={'read_back':value.decode(),'length':n,'cursor_or_pointer_68':l.r32(l.TXT+0x68)}

for state,rhs,expected in ((2,3,3),(0,3,0),(2,0,0)):
 l=Let();l.u.mem_write(0x6658c3+125,b'\x05');l.u.mem_write(0x661340+5,bytes([state]));l.e.p32(0x661740+5*8,1);l.e.p32(0x661744+5*8,0)
 assert l.run(125,l.rhs_int(rhs))==0;v=l.eval_int(l.ref(125));assert v==expected,(state,rhs,v)
 out[f'mouse_l_state{state}_rhs{rhs}']={'state':state,'rhs':rhs,'read_back':v,'counter_index':5}

l=InpLet();l.u.mem_write(0x661340+1,b'\x02');assert l.run(122,l.rhs_int(2),index=1)==0;v=l.r32(0x661748);assert v==2
out['inp_valid_index']={'index':1,'rhs':2,'read_back':v,'lvalue':'controlled slot/index result; real LET branch and store'}
l=InpLet();l.e.p32(0x661740,7);l.e.p32(0x661744,0);assert l.run(122,l.rhs_int(2),index=0)==0;v=l.r32(0x661740);assert v==7
out['inp_zero_index_ignored']={'index':0,'before':7,'rhs':2,'read_back':v,'lvalue':'controlled slot/index result; real LET branch and store'}

with (EVIDENCE_ROOT/'let_command_vectors.json').open('w') as f:json.dump(out,f,indent=2)
print(json.dumps(out,indent=2));print(f'LET command vectors: {len(out)}/{len(out)} passed')
