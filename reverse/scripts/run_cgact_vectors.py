#!/usr/bin/env python3
import json
from common import EVIDENCE_ROOT
from uc_cgact import CGAct
P=[(10,20,30,40),(50,60,70,80),(90,100,110,120),(130,140,150,160)]
Q=[(1,2,3,4),(5,6,7,8),(9,10,11,12),(13,14,15,16)]
out={}

def coords(c): return [c.coords[a] for a in (0x4273e9,0x4274c7,0x427589,0x42764a)]

c=CGAct(); c.setup_layer('A',2,2,P)
r=c.command([(0,b'A'),(8,-5),(9,99),(10,-7),(11,88)])
assert r==0 and c.lookup_names==['A']
assert coords(c)[-1]==[0,1,0,1],coords(c)
out['clamp_without_operation']={'coordinate_snapshots':coords(c),'lookups':c.lookup_names}

c.setup_layer('A',2,2,P); c.setup_layer('B',2,2,Q)
r=c.command([(0,b'A'),(1,b'B'),(8,-5),(9,99),(10,-7),(11,88),(31,1)])
assert r==0
assert coords(c)[-1]==[-5,99,-7,88],coords(c)
assert c.state('A')['pixels']==P
out['raw_reversed_region_with_operation']={'coordinate_snapshots':coords(c),'pixels':c.state('A')['pixels'],'flag7e':c.state('A')['flag7e']}
assert c.state('A')['flag7e']==0

c.setup_layer('A',2,2,P); c.setup_layer('B',2,2,Q)
r=c.command([(0,b'A'),(1,b'B'),(59,1)])
a,b=c.state('A'),c.state('B')
assert r==0 and c.lookup_names==['A','B'],c.lookup_names
assert b['pixels']==P and a['pixels']==P,(a,b)
assert a['ptr']!=b['ptr']
out['copy2_id_to_id2']={'lookups':c.lookup_names,'source_pixels':a['pixels'],'target_pixels':b['pixels'],'source_ptr':a['ptr'],'target_ptr':b['ptr'],'operation_trace':c.op_trace}

c.setup_layer('A',2,2,P)
r=c.command([(0,b'A'),(5,0x00808080),(20,1),(12,4),(13,4),(28,1),(54,1)])
s=c.state('A'); ops=[x[0] for x in c.op_trace]
assert r==0 and c.lookup_names==['A']
assert ops==['0x430838'],ops
assert s['w']==4 and s['h']==4 and s['pixels']!=[(128,128,128,0)]*16
out['size_is_terminal']={'operations':ops,'final_ptr':s['ptr'],'size':[4,4],'pixels':s['pixels'],'lookups':c.lookup_names}

c.setup_layer('A',2,2,P)
r=c.command([(0,b'A'),(5,0x00808080),(28,1),(54,1)])
s=c.state('A'); ops=[x[0] for x in c.op_trace]; ptrs=[x[-1] for x in c.op_trace]
assert r==0 and ops==['0x429f19'],ops
assert ptrs[0]!=s['ptr'] and s['pixels']==P
out['meido_is_terminal_over_rectpaint']={'operations':ops,'source_buffer_at_dispatch':hex(ptrs[0]),'final_ptr':s['ptr'],'pixels':s['pixels'],'lookups':c.lookup_names}

c.setup_layer('A',2,2,P); c.setup_layer('B',2,2,Q)
r=c.command([(0,b'A'),(5,0x00010203),(8,1),(9,1),(10,0),(11,0),(54,1)])
s=c.state('A')
assert r==0 and s['pixels']==P and s['flag7e']==1
out['rectpaint3_reversed_region']={'pixels':s['pixels'],'flag7e':s['flag7e'],'operations':[x[0] for x in c.op_trace]}

json.dump(out,(EVIDENCE_ROOT/'cgact_command_vectors.json').open('w'),indent=2)
print(json.dumps(out,indent=2))
print(f'CGACT command vectors: {len(out)}/{len(out)} passed')
