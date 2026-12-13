#!/usr/bin/env python3
import json,struct
from common import EVIDENCE_ROOT
from uc_cg import CG
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EDX,UC_X86_REG_ESP
class Full(CG):
 def __init__(self):
  super().__init__();self.e.p32(0x5b34ec,0);self.e.p32(0x5b34f0,0);self.e.cdecl(0x403254,[])
class Info(Full):
 def __init__(self):
  super().__init__();self.info_calls=[]
 def code(self,u,a,s,d):
  if a==0x44d3c8:
   esp=u.reg_read(UC_X86_REG_ESP)
   self.info_calls.append({'slot':u.reg_read(UC_X86_REG_EAX),'index':u.reg_read(UC_X86_REG_EDX),
     'value':self.r32(esp+0xc)|(self.r32(esp+0x10)<<32),'value_signed':struct.unpack('<q',struct.pack('<II',self.r32(esp+0xc),self.r32(esp+0x10)))[0]})
   self.ret(0);return
  super().code(u,a,s,d)
 def info(self,name,kw):
  recs=bytearray();expr=bytearray();args=[(0,name.encode()+b'\0',1),(kw,b'\x4c\x08\x00'+struct.pack('<q',0),0),(20,b'\x48\x03\x00\x40\x05\x00',1)]
  for k,raw,typ in args:
   off=len(expr);expr+=raw;recs+=struct.pack('<BBHII',k,0,typ,len(raw),off)
  self.u.mem_write(self.DATA+0x100,b'\0'*0x100)
  for k,raw,typ in args:self.u.mem_write(self.DATA+0x100+k,bytes([1]))
  self.u.mem_write(self.DATA+0x1000,bytes(expr));self.u.mem_write(self.DATA+0x2000,bytes(recs))
  self.e.p32(self.DATA+0x500+4*4,self.DATA+0x100);self.e.p32(self.DATA+0x600+4*4,self.DATA+0x200)
  self.e.p32(self.CTX+0x8018,self.DATA+0x3000);self.e.p32(self.CTX+0x801c,self.DATA+0x4000);self.e.p32(self.CTX+0x8020,self.DATA+0x1000)
  self.u.mem_write(self.DATA+0x3000,b'\x03');self.e.p32(self.DATA+0x4000,self.DATA+0x2000);self.e.p32(self.CTX+0x8010,0);self.e.p32(0x7e04d8,0)
  self.u.mem_write(0x660280,b'\0'*0x1000);self.u.mem_write(0x660b00,b'\0'*0x400);self.lookup_names=[];self.info_calls=[]
  self.e.cdecl(0x437600,[])
  assert len(self.info_calls)==1,self.info_calls
  return self.info_calls[0]['value_signed']

out={}
def snap(c,n):return c.ea(n)

c=Info();c.setup_layer('A',2,2,[(1,2,3,4)]*4);c.set_ea('A',e=1,a=256)
c.run_cmd(0x42041c,1,[(0,b'A\0'),(2,128),(1,0)])
pending=c.ea('A')
assert pending['pending_a']==128 and pending['pending_e']==0 and pending['pending_a_flag']==1 and pending['pending_e_flag']==1
assert c.info('A',2)==1 and c.info('A',3)==256
c.command([(0,b'A'),(5,0x00008080),(54,1)])
assert c.ea('A')['live_e']==1 and c.info('A',2)==1 and c.info('A',3)==256
before_flush={'live_e':c.info('A',2),'live_a':c.info('A',3),'ea':c.ea('A')}
c.flush(c.LAYERS['A'])
after_flush={'live_e':c.info('A',2),'live_a':c.info('A',3),'ea':c.ea('A')}
assert after_flush['live_e']==0 and after_flush['live_a']==128 and after_flush['ea']['pending_e_flag']==0 and after_flush['ea']['pending_a_flag']==0
out['cg_cginfo_cgact_flush']={'pending':pending,'before_flush':before_flush,'after_flush':after_flush,'flush_order':c.flush_order}

c=Info();c.setup_layer('A',2,2,[(1,2,3,4)]*4);c.set_ea('A',e=1,a=200)
for _ in range(2):c.run_cmd(0x42041c,1,[(0,b'A\0'),(2,30,0,0x100)])
rel=c.ea('A');before=c.info('A',3);assert rel['pending_a']==230 and rel['live_a']==200 and before==200
c.flush(c.LAYERS['A'])
out['relative_alpha_uses_live']={'after_two_writes':rel,'cginfo_before_flush':before,'after_flush':c.ea('A')}

def tree(c):
 root=c.DATA+0x2e100;c.e.p32(root,c.LAYERS['A']);c.e.p32(0x7e04a4,root)
 c.e.p32(c.LAYERS['A']+0,c.LAYERS['B']);c.u.mem_write(c.LAYERS['A']+0x30,b'\x01');c.e.p32(c.LAYERS['B']+0xc,c.LAYERS['C']);c.u.mem_write(c.LAYERS['B']+0x30,b'\0');c.e.p32(c.LAYERS['A']+0xc,0);c.u.mem_write(c.LAYERS['C']+0x30,b'\0');c.e.p32(c.LAYERS['C']+0xc,0)
 return root
c=Info()
for n in ('A','B','C'):c.setup_layer(n,2,2,[(1,2,3,4)]*4)
c.set_ea('A',e=1,a=200,pe=0,pef=1,pa=64,paf=1);c.set_ea('B',e=1,a=200,pe=0,pef=1,pa=64,paf=1);c.set_ea('C',e=1,a=200,pe=0,pef=1,pa=32,paf=1)
tree(c);c.e.p32(0x7e04e0,c.DATA+0x2f000)
c.command([(0,b'A/'),(54,1)])
grp={'flush_order':c.flush_order,'A':c.ea('A'),'B':c.ea('B'),'C':c.ea('C'),'info_B':[c.info('B',2),c.info('B',3)],'info_C':[c.info('C',2),c.info('C',3)]}
assert grp['flush_order'][:3]==['A','B','C'] and grp['B']['live_e']==0 and grp['C']['live_e']==0
assert grp['info_B']==[0,64] and grp['info_C']==[0,32]
out['group_cgact_flushes_before_operation']=grp

c=Info();c.setup_layer('A',2,2,[(1,2,3,4)]*4);c.setup_layer('B',2,2,[(9,9,9,9)]*4)
for i,n in enumerate(('A','B')):
 img=c.r32(c.LAYERS[n]+0x34)
 for off in (0x4c,0x1f8):
  buf=c.DATA+0xb000+i*0x100+(off&0xff)
  c.u.mem_write(buf,b'\0');c.e.p32(img+off,buf)
c.set_ea('A',e=1,a=200);c.set_ea('B',e=1,a=256,pe=0,pef=1,pa=0,paf=0)
c.command([(0,b'A'),(1,b'B'),(58,1)])
cp={'A':c.ea('A'),'B':c.ea('B'),'info_B':[c.info('B',2),c.info('B',3)]}
assert cp['B']['pending_e']==0 and cp['B']['pending_e_flag']==1 and cp['info_B'][1]==200
out['copy_keeps_target_pending_e']=cp

c=Info();c.setup_layer('A',2,2,[(1,2,3,4)]*4);c.set_ea('A',e=1,a=200)
c.run_cmd(0x42041c,1,[(0,b'A\0'),(2,128)])
old=c.state('A');c.e.p32(0x7e04e0,c.DATA+0x2f000)
c.run_cmd(0x42041c,1,[(0,b'A\0'),(29,b'x\0')])
after=c.state('A')
assert after['pixels']==[(0x21,)*4]*4 and c.ea('A')['pending_a']==128 and c.info('A',3)==200
out['file_rebind_keeps_pending']={'old_pixels':old['pixels'],'new_pixels':after['pixels'],'pending':c.ea('A'),'live_a':c.info('A',3)}

c=Info();c.setup_layer('A',2,2,[(1,2,3,4)]*4);c.set_ea('A',e=1,a=200)
c.run_cmd(0x42041c,1,[(0,b'A\0'),(2,128)])
c.command([(0,b'A'),(8,1),(10,1),(9,1),(11,1),(37,1)])
assert c.state('A')['w']==4 and c.ea('A')['pending_a']==128 and c.info('A',3)==200
out['resize_keeps_pending']={'size':[c.state('A')['w'],c.state('A')['h']],'pending':c.ea('A'),'live_a':c.info('A',3)}

with (EVIDENCE_ROOT/'ea_sequence_vectors.json').open('w') as f:json.dump(out,f,indent=2)
print(json.dumps(out,indent=2));print(f'EA sequence vectors: {len(out)}/{len(out)} passed')
