#!/usr/bin/env python3
import json,struct
from common import EVIDENCE_ROOT
from uc_let import Let
def q64(o,a):return struct.unpack('<q',o.u.mem_read(a,8))[0]
def counter(o,i):return q64(o,0x661740+i*8)
def cstate(o,i):return o.u.mem_read(0x661340+i,1)[0]
def bind_mouse_l(o):
 o.u.mem_write(0x6658c3+125,b'\x05')
o=Let();bind_mouse_l(o);o.u.mem_write(0x661340+5,bytes([2]));o.e.p32(0x661740+5*8,1);o.e.p32(0x661744+5*8,0)
assert o.run(125,o.rhs_int(3))==0 and o.eval_int(o.ref(125))==3
o.e.cdecl(0x4517dc,[5]);after_inc=o.eval_int(o.ref(125))
assert after_inc==4 and counter(o,5)==4
out={'let_then_event_increment':{'after_let':3,'after_producer':after_inc,'counter':counter(o,5),'state':cstate(o,5),'producer':'0x4517dc'}}

o=Let();bind_mouse_l(o);o.u.mem_write(0x661340+5,bytes([2]));o.e.p32(0x661740+5*8,7);o.e.p32(0x661744+5*8,0)
o.e.cdecl(0x4517f4,[5]);reset=(o.eval_int(o.ref(125)),counter(o,5),cstate(o,5))
o.e.cdecl(0x4517c4,[5]);dec=(o.eval_int(o.ref(125)),counter(o,5),cstate(o,5))
assert reset==(-1,-1,0) and dec==(-2,-2,0)
out['reset_then_decrement']={'after_reset':reset,'after_decrement':dec,'producers':['0x4517f4','0x4517c4']}

o=Let();o.e.p32(0x7e0684,0x7f);o.e.p32(0x7e0688,0x7f);o.e.cdecl(0x4517dc,[5]);lat=(o.r32(0x7e0684),o.r32(0x7e0688))
assert lat==(0x7f,0x7f)
out['generic_event_leaves_latches']={'keylast':lat[0],'mouselast':lat[1]}

o=Let();bind_mouse_l(o);o.u.mem_write(0x661340+5,b'\x00');o.e.p32(0x661740+5*8,1);o.e.p32(0x661744+5*8,0)
assert o.run(125,o.rhs_int(-5))==0 and o.eval_int(o.ref(125))==-5
out['state0_negative_write']={'state':0,'rhs':-5,'read_back':o.eval_int(o.ref(125))}

o=Let();bind_mouse_l(o);o.u.mem_write(0x661340+5,b'\x00');o.e.p32(0x661740+5*8,1);o.e.p32(0x661744+5*8,0)
assert o.run(125,o.rhs_int(3))==0 and o.eval_int(o.ref(125))==0
out['state0_positive_write_zeroes']={'state':0,'rhs':3,'read_back':o.eval_int(o.ref(125))}

with (EVIDENCE_ROOT/'input_loop_vectors.json').open('w') as f:json.dump(out,f,indent=2)
print(json.dumps(out,indent=2));print(f'input loop vectors: {len(out)}/{len(out)} passed')
