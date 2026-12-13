#!/usr/bin/env python3
import json
from common import EVIDENCE_ROOT
from uc_cgact import CGAct
class PathProbe(CGAct):
 def __init__(self):
  super().__init__()
  for base in (0x5965a0,0x596600):
   for i in range(256):self.e.p32(base+i*4,0x7fffffff)
 def code(self,u,a,s,d):
  if a in (0x410c34,0x41004c,0x40171c,0x4016d8):
   self.path.append(hex(a));self.ret(0);return
  super().code(u,a,s,d)
def size2(feature):
 c=PathProbe();c.path=[];c.u.mem_write(0x5b34ec,bytes([feature]));c.u.mem_write(0x59604c,b'\x01');c.u.mem_write(0x5966f4,b'\x01')
 c.setup_layer('A',2,2,[(1,2,3,4)]*4);c.setup_layer('B',4,4,[(1,2,3,4)]*16);c.command([(0,b'A'),(1,b'B'),(21,1),(12,4),(13,4)]);return c.path
def size4(kernel):
 c=PathProbe();c.path=[];c.e.p32(0x5b34cc,kernel)
 for addr,val in ((0x791468,0),(0x79146c,2),(0x791478,1),(0x79147c,1),(0x791488,4),(0x791490,2),(0x791494,4),(0x791498,0x10000000),(0x79149c,0x10100000)):c.e.p32(addr,val)
 c.e.custom(0x41cffc,0,0,0,[]);return c.path
def level(cfg):
 c=PathProbe()
 for addr,val in cfg:c.e.p32(addr,val)
 c.e.cdecl(0x403254,[]);return hex(c.r32(0x5b34cc))
levels={'level1':level(((0x59604c,0),(0x596050,0))),
        'level2':level(((0x59604c,1),(0x596050,0))),
        'level3':level(((0x59604c,1),(0x596050,1)))}
assert levels=={'level1':'0x40171c','level2':'0x4016d8','level3':'0x4016d8'},levels
out={'startup_cpu_levels':levels,'size2_cpu_feature_0':size2(0),'size2_cpu_feature_1':size2(1),'size4_divide_pointer':size4(0x40171c),'size4_pavgb_pointer':size4(0x4016d8)}
assert out['size2_cpu_feature_0']==['0x41004c']
assert out['size2_cpu_feature_1']==['0x410c34']
assert set(out['size4_divide_pointer'])=={'0x40171c'}
assert set(out['size4_pavgb_pointer'])=={'0x4016d8'}
with (EVIDENCE_ROOT/'default_paths.json').open('w') as f:json.dump(out,f,indent=2)
print(json.dumps(out,indent=2));print(f'default-path vectors: {len(out)}/{len(out)} passed')
