#!/usr/bin/env python3
import json,struct
from common import EVIDENCE_ROOT
from uc_kernels import Engine
class Dirty(Engine):
 def __init__(self):
  super().__init__();self.uc.mem_map(0x12000000,0x800000)
 def layer(self,base,w,h):
  img=base+0x1000;buf=base+0x2000;self.uc.mem_write(base,b'\0'*0x8000);self.p32(base+0x34,img);self.p32(img+0x70,w);self.p32(img+0x74,h);self.p32(img+0x90,buf);return img
 def i32(self,a):return struct.unpack('<i',self.uc.mem_read(a,4))[0]
 def rect(self,img):
  return {'rect':[self.i32(img+o) for o in (0x28,0x30,0x38,0x40)],'valid':self.uc.mem_read(img+0x48,1)[0],'subtree':self.uc.mem_read(img+0x4a,1)[0],'count':self.i32(img+4)}
 def propagate(self,node):self.custom(0x408320,node,0,0,[])
 def touch(self,node):self.custom(0x426b68,node,0,0,[])

def scene(child=(2,3,4,4),parent=(0,0,8,8)):
 d=Dirty();pa=d.uc.mem_map if False else 0x12100000;ch=0x12200000
 pi=d.layer(pa,*parent[2:]);ci=d.layer(ch,*child[2:])
 d.p32(ch+0x10,pa);d.p32(pa+0x10,0)
 d.p32(pi+0x60,parent[0]);d.p32(pi+0x68,parent[1]);d.p32(ci+0x60,child[0]);d.p32(ci+0x68,child[1])
 return d,pa,ch,pi,ci
out={}

d,pa,ch,pi,ci=scene((2,3,4,4));d.propagate(ch);out['child_inside']=d.rect(pi)
assert out['child_inside']['rect']==[2,3,5,6] and out['child_inside']['valid']==1 and out['child_inside']['subtree']==1

d,pa,ch,pi,ci=scene((6,6,4,4));d.propagate(ch);out['overhang_not_clipped']=d.rect(pi)
assert out['overhang_not_clipped']['rect']==[6,6,9,9]

d,pa,ch,pi,ci=scene((8,0,4,4));d.propagate(ch);out['outside_start_skipped']=d.rect(pi)
assert out['outside_start_skipped']['valid']==0 and out['outside_start_skipped']['rect']==[0,0,0,0]

d,pa,ch,pi,ci=scene((-2,1,4,4));d.propagate(ch);out['negative_origin_kept']=d.rect(pi)
assert out['negative_origin_kept']['rect']==[-2,1,1,4]

d,pa,ch,pi,ci=scene((2,3,4,4));ch2=0x12300000;ci2=d.layer(ch2,2,2);d.p32(ch2+0x10,pa);d.p32(ci2+0x60,1);d.p32(ci2+0x68,5);d.propagate(ch2);d.propagate(ch);out['two_children_union']=d.rect(pi)
assert out['two_children_union']['rect']==[1,3,5,6]

d=Dirty();gp=0x12100000;pa=0x12200000;ch=0x12300000
gi=d.layer(gp,32,32);pi=d.layer(pa,16,16);ci=d.layer(ch,4,4)
d.p32(pa+0x10,gp);d.p32(gp+0x10,0);d.p32(ch+0x10,pa)
d.p32(pi+0x60,2);d.p32(pi+0x68,3);d.p32(ci+0x60,1);d.p32(ci+0x68,1)
d.propagate(ch)
out['ancestor_uses_own_bounds']={'parent':d.rect(pi),'grandparent':d.rect(gi)}
assert out['ancestor_uses_own_bounds']['parent']['rect']==[1,1,4,4]
assert out['ancestor_uses_own_bounds']['grandparent']['rect']==[2,3,17,18]

d=Dirty();gp=0x12100000;pa=0x12200000;ch=0x12300000
gi=d.layer(gp,32,32);pi=d.layer(pa,16,16);ci=d.layer(ch,4,4)
d.p32(pa+0x10,gp);d.p32(gp+0x10,0);d.p32(ch+0x10,pa)
d.p32(pi+0x60,100);d.p32(pi+0x68,50);d.p32(ci+0x60,2);d.p32(ci+0x68,3)
d.propagate(ch)
out['ancestor_outside_skipped']={'parent':d.rect(pi),'grandparent':d.rect(gi)}
assert out['ancestor_outside_skipped']['grandparent']['valid']==0

d=Dirty();pa=0x12100000;ch=0x12200000;pi=d.layer(pa,8,8);ci=d.layer(ch,4,4)
d.p32(pa+0,ch);d.p32(ch+0x10,pa);d.p32(pa+0x10,0)
d.touch(pa)
out['touch_marks_node_and_ancestors']={'parent':d.rect(pi),'child':d.rect(ci)}
assert out['touch_marks_node_and_ancestors']['parent']['subtree']==1 and out['touch_marks_node_and_ancestors']['child']['subtree']==0

with (EVIDENCE_ROOT/'render_dirty_vectors.json').open('w') as f:json.dump(out,f,indent=2)
print(json.dumps(out,indent=2));print(f'render dirty vectors: {len(out)}/{len(out)} passed')
