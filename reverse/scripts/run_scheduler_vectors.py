#!/usr/bin/env python3
import json
from common import EVIDENCE_ROOT
from uc_scheduler import Scheduler
out={}
s=Scheduler();M=s.manager(['A','B','C']);out['base_order']=s.run_loop(M);assert out['base_order']==['C','B','A']

passes=[]
for wait in (2,1,0):
 frame_s=Scheduler();frame_M=frame_s.manager(['A','B','C']);frame_s.p32(frame_s.nodes['B'][1]+0x8008,wait)
 passes.append({'wait_before':wait,'order':frame_s.run_loop(frame_M),'wait_after':frame_s.r32(frame_s.nodes['B'][1]+0x8008)})
assert [x['order'] for x in passes]==[['C','A'],['C','B','A'],['C','B','A']],passes
out['wait_frames']={'frames':passes}

s=Scheduler();M=s.manager(['A','B','C']);s.u.mem_write(s.nodes['B'][1]+9,b'\x01');order=s.run_loop(M)
assert order==['C','A'],order
out['click_wait']={'order':order,'waiting_task_remains_current':s.r32(0x7e04c4)==s.nodes['B'][1]}

s=Scheduler();M=s.manager(['A','B','C']);s.p32(s.nodes['A'][1],1);s.p32(s.nodes['B'][1],2);s.p32(s.nodes['C'][1],3);s.p32(0x7e0158,2);s.p32(0x7e015c,0);order=s.run_loop(M)
assert order==['C','A'],order
out['frame_timestamp_skip']={'order':order,'skipped':'B','global_timestamp':[2,0]}

s=Scheduler();M=s.manager(['A','B','C']);bnode=s.nodes['B'][0];s.custom(0x449f14,bnode,0,0,[]);head=s.r32(M);first_next=s.r32(head+0xc)
assert head==s.nodes['A'][0] and first_next==s.nodes['C'][0] and s.r32(M+0x20)==2
out['taskend_unlink']={'head':'A','after_head':'C','count':2}

s=Scheduler();M=s.manager(['A','B','C']);new=s.DATA+0x50000;nctx=s.DATA+0x51000;nh=s.DATA+0x52000;ntab=s.DATA+0x53000
s.u.mem_write(new,b'\0'*0x100);s.u.mem_write(nctx,b'\0'*0x2000);s.p32(new+0x34,nctx);s.p32(nctx,1);s.p32(nctx+4,0);s.u.mem_write(nctx+0x30,b'\0');s.u.mem_write(nctx+9,b'\0');s.p32(nctx+0x8010,0);s.p32(nctx+0x8014,ntab);s.p32(ntab,nh);s.p32(nh,0x0f000103);s.u.mem_write(nctx+0x8004,b'\x01\x01');s.p32(nctx+0x8008,0);s.p32(nctx+0x800c,0);s.u.mem_write(0x7e0158,b'\0');s.u.mem_write(0x7e015c,b'\0');s.u.mem_write(0x596700,b'\0');s.u.mem_write(0x7e0288,b'\x01');s.u.mem_write(0x7e05e8,b'\0');s.u.mem_write(0x7e0274,b'\0')
old_head=s.r32(M);s.p32(M,new);s.p32(new+0xc,old_head);s.p32(old_head+8,new);s.p32(M+0x20,4);s.markers[0x0f000103]={nctx:'D',new:'D'}
order=s.run_loop(M);assert order==['C','B','A','D'],order
out['new_task_first_run']={'order':order,'insertion':'head','first_run':'end of the current scheduler pass after older tasks'}
with (EVIDENCE_ROOT/'scheduler_vectors.json').open('w') as f:json.dump(out,f,indent=2)
print(json.dumps(out,indent=2));print(f'scheduler vectors: {len(out)}/{len(out)} passed')
