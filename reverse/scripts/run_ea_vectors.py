#!/usr/bin/env python3
import json,struct
from common import EVIDENCE_ROOT
from uc_cg import CG
from uc_cgact import CGAct
out={}

def tree(c):
 root=c.DATA+0x2e100;c.e.p32(root,c.LAYERS['A']);c.e.p32(0x7e04a4,root)
 c.e.p32(c.LAYERS['A']+0,c.LAYERS['B']);c.u.mem_write(c.LAYERS['A']+0x30,b'\x01');c.e.p32(c.LAYERS['B']+0xc,c.LAYERS['C']);c.u.mem_write(c.LAYERS['B']+0x30,b'\0');c.e.p32(c.LAYERS['A']+0xc,0);c.u.mem_write(c.LAYERS['C']+0x30,b'\0');c.e.p32(c.LAYERS['C']+0xc,0)
 return root

c=CG();c.setup_layer('A',2,2,[(1,2,3,4)]*4);c.set_ea('A');c.e.p32(0x7e04e0,c.DATA+0x2f000);r=c.run_cmd(0x42041c,1,[(0,b'A\0'),(1,0)]);r=c.run_cmd(0x42041c,1,[(0,b'A\0'),(1,0)]);e=c.ea('A');assert e=={'live_e':1,'pending_e':0,'pending_e_flag':1,'live_a':256,'pending_a':0,'pending_a_flag':0}
out['same_tick_repeated_e']={'live_e':e['live_e'],'pending_e':e['pending_e'],'flag':e['pending_e_flag']}

c=CG();c.setup_layer('A',2,2,[(1,2,3,4)]*4);c.set_ea('A',pe=0,pef=1,pa=128,paf=1);c.e.p32(0x7e04e0,c.DATA+0x2f000);r=c.command([(0,b'A'),(5,1),(54,1)]);e=c.ea('A');assert e['pending_e']==0 and e['pending_e_flag']==1 and e['pending_a']==128 and e['pending_a_flag']==1
out['normal_cgact_no_flush']=e

c=CG()
for n in ('A','B','C'):c.setup_layer(n,2,2,[(1,2,3,4)]*4)
c.set_ea('A',pe=0,pef=1,pa=128,paf=1);c.set_ea('B',pe=0,pef=1,pa=64,paf=1);c.set_ea('C',pe=1,pef=0,pa=32,paf=1);root=tree(c);c.flush(root)
assert c.flush_order==['A','B','C'];a,b,cc=c.ea('A'),c.ea('B'),c.ea('C')
assert (a['live_e'],a['live_a'])==(0,128) and (b['live_e'],b['live_a'])==(0,64) and (cc['live_e'],cc['live_a'])==(1,32)
assert all(x['pending_e_flag']==0 and x['pending_a_flag']==0 for x in (a,b,cc))
out['frame_flush_preorder']={'order':c.flush_order,'live':[a,b,cc],'pending_flags_cleared':True}

c=CG()
for n in ('A','B','C'):c.setup_layer(n,2,2,[(1,2,3,4)]*4)
c.set_ea('A',pe=0,pef=1,pa=128,paf=1);c.set_ea('B',pe=0,pef=1,pa=64,paf=1);c.set_ea('C',e=0,pe=1,pef=0,pa=32,paf=1);tree(c);c.e.p32(0x7e04e0,c.DATA+0x2f000);r=c.command([(0,b'A/'),(54,1)])
a,b,cc=c.ea('A'),c.ea('B'),c.ea('C');assert (a['live_e'],a['live_a'])==(0,128) and (b['live_e'],b['live_a'])==(0,64) and (cc['live_e'],cc['live_a'])==(0,32)
out['group_cgact_early_flush']={'order':c.flush_order,'live':[a,b,cc]}

c=CG();c.setup_layer('A',2,2,[(1,2,3,4)]*4);c.set_ea('A',pe=0,pef=1,pa=128,paf=1);c.e.p32(0x7e04e0,c.DATA+0x2f000);old=CGAct.state(c,'A')['pixels'];r=c.run_cmd(0x42041c,1,[(0,b'A\0'),(29,b'x\0')]);new=CGAct.state(c,'A');e=c.ea('A')
assert r==0 and c.file_rebinds and new['pixels']==[(0x21,)*4]*4 and e['pending_e']==0 and e['pending_a']==128
out['file_rebind_keeps_pending']={'old_pixels':old,'new_pixels':new['pixels'],'pending_e':e['pending_e'],'pending_a':e['pending_a']}

c=CG();c.setup_layer('A',2,2,[(1,2,3,4)]*4);img=c.r32(c.LAYERS['A']+0x34);c.e.p32(img+0x50,2);c.e.custom(0x4374f8,img,0,0,[])
assert c.releases==[(img,img)] and struct.unpack('<Q',c.u.mem_read(img+0x50,8))[0]==1 and c.r32(img+0x90)
out['cgend_release_path']={'released':[[hex(a),hex(b)] for a,b in c.releases],'refcount':1,'buffer_kept':True,'scope':'release function direct call; full CGEND ID decode is in ea_sequence_vectors.json'}
with (EVIDENCE_ROOT/'ea_lifecycle_vectors.json').open('w') as f:json.dump(out,f,indent=2)
print(json.dumps(out,indent=2));print(f'EA lifecycle vectors: {len(out)}/{len(out)} passed')
