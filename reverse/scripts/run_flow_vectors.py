#!/usr/bin/env python3
import json
from common import EVIDENCE_ROOT
from uc_flow import Flow
out={}
for limit in (3,0,-2):
 f=Flow();f.u.mem_write(f.CTX+0xa,b'\x04');r=f.execute(0x440384,41,[(0,f.i64(limit),1,None),(0,b'',0,0x3000)],raw_mode=True)
 s=f.state();s.update(counter=f.q64(f.CTX+0x798),limit=f.q64(f.CTX+0x998),body=f.r32(f.CTX+0x594),exit=f.r32(f.CTX+0x694),if_snapshot=f.u.mem_read(f.CTX+0x551,1)[0],return_code=r)
 assert s['loop_depth']==1 and s['counter']==1 and s['limit']==limit and s['body']==0x101 and s['exit']==0x3000 and s['if_snapshot']==4
 assert s['pc']==(0x3000 if limit==0 else 0x100)
 out[f'loop_{limit}']=s

for addr,name in ((0x43e8c0,'ifbreak'),(0x43e948,'ifcontinue')):
 f=Flow();f.u.mem_write(f.CTX+0xa,b'\x03');f.u.mem_write(f.CTX+0x550,b'\x07');f.e.p32(f.CTX+0x150,0x2222);f.e.p32(f.CTX+0x50,0x1111);f.u.mem_write(f.CTX+0xc,b'\x05')
 r=f.execute(addr,32 if name=='ifbreak' else 33,[(0,f.i64(2),1,None)])
 s=f.state();expected_depth=2 if name=='ifbreak' else 1;expected_pc=0x2222 if name=='ifbreak' else 0x1111
 assert s=={'pc':expected_pc,'if_depth':expected_depth,'loop_depth':5},s
 out[name+'_n2']=s
 f=Flow();f.u.mem_write(f.CTX+0xa,b'\x03');f.e.p32(f.CTX+0x8010,0x100);r=f.execute(addr,32 if name=='ifbreak' else 33,[(0,f.i64(0),1,None)])
 assert f.state()=={'pc':0x100,'if_depth':3,'loop_depth':0}
 out[name+'_n0']=f.state()

for addr,name,cmd in ((0x4404d8,'loopbreak',42),(0x440590,'loopcontinue',43)):
 f=Flow();f.u.mem_write(f.CTX+0x550,b'\x02');f.u.mem_write(f.CTX+0xa,b'\x07');f.u.mem_write(f.CTX+0x552,b'\x05');f.e.p32(f.CTX+0x698,0x3000);f.e.p32(f.CTX+0x7a0,4);f.e.p32(f.CTX+0x9a0,9)
 r=f.execute(addr,cmd,[(0,f.i64(1),1,None)]);s=f.state();s.update(counter=f.q64(f.CTX+0x7a0),limit=f.q64(f.CTX+0x9a0))
 assert s['pc']==0x3000 and s['loop_depth']==2 and s['if_depth']==5
 if name=='loopbreak':assert s['counter']==0 and s['limit']==0
 else:assert s['counter']==4 and s['limit']==9
 out[name]=s
 f=Flow();f.u.mem_write(f.CTX+0x550,b'\x02');r=f.execute(addr,cmd,[(0,f.i64(0),1,None)]);assert f.state()=={'pc':0x100,'if_depth':0,'loop_depth':2}
 out[name+'_n0']=f.state()

f=Flow();r=f.execute(0x44e460,86,[(0,f.i64(3),1,None)]);assert r==0xffffffff and f.r32(f.CTX+0x8008)==3
out['wait_frame']={'return':hex(r),'frames':f.r32(f.CTX+0x8008)}
f=Flow();r=f.execute(0x44e460,86,[(0,f.i64(0),1,None)]);assert r==0 and f.r32(f.CTX+0x8008)==0
out['wait_zero']={'return':r,'frames':0}
f=Flow();r=f.execute(0x44e460,86,[(1,f.i64(5),1,None)]);assert r==0xffffffff and f.r32(f.CTX+0x800c)==1005
out['wait_time']={'return':hex(r),'now':1000,'deadline':f.r32(f.CTX+0x800c)}
with (EVIDENCE_ROOT/'flow_command_vectors.json').open('w') as f:json.dump(out,f,indent=2)
print(json.dumps(out,indent=2));print(f'flow entry vectors: {len(out)}/{len(out)} passed')
