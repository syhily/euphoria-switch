use crate::vm::frames::GosubFrame;
use crate::vm::frames::IfFrame;
use crate::vm::frames::LoopFrame;

#[derive(Clone, Debug)]
pub struct ExecState {
    pub script_id: u32,
    pub pc: u32,
    pub base_a: u8,
    pub text_line: i64,
    pub next_voice: i64,
    #[allow(clippy::vec_box)]
    pub frames: Vec<Box<GosubFrame>>,
    #[allow(clippy::vec_box)]
    pub(crate) free_frames: Vec<Box<GosubFrame>>,
    pub(crate) str_pool: Vec<Vec<u8>>,
    pub if_stack: Vec<IfFrame>,
    pub loops: Vec<LoopFrame>,
    pub task_ints: [i64; 16],
    pub task_floats: [f64; 16],
    pub task_strs: [Vec<u8>; 16],
}

impl ExecState {
    pub fn new(script_id: u32, pc: u32) -> Self {
        Self {
            script_id,
            pc,
            base_a: 0,
            text_line: 0,
            next_voice: 0,
            frames: vec![Box::new(GosubFrame::new(script_id, pc, 0))],
            free_frames: Vec::new(),
            str_pool: Vec::new(),
            if_stack: Vec::new(),
            loops: Vec::new(),
            task_ints: [0; 16],
            task_floats: [0.0; 16],
            task_strs: std::array::from_fn(|_| Vec::new()),
        }
    }

    #[inline]
    pub(crate) fn take_str_buf(&mut self) -> Vec<u8> {
        self.str_pool.pop().unwrap_or_default()
    }

    #[inline]
    pub(crate) fn recycle_str_buf(&mut self, mut buf: Vec<u8>) {
        if self.str_pool.len() < 32 && buf.capacity() <= 4096 {
            buf.clear();
            self.str_pool.push(buf);
        }
    }

    #[inline]
    pub(crate) fn alloc_frame(&mut self, return_script: u32, return_pc: u32, base_a: u8) -> Box<GosubFrame> {
        if let Some(mut frame) = self.free_frames.pop() {
            frame.return_script = return_script;
            frame.return_pc = return_pc;
            frame.base_a = base_a;
            frame.if_depth = 0;
            frame.loop_depth = 0;
            frame.vertical_text = false;
            frame
        } else {
            Box::new(GosubFrame::new(return_script, return_pc, base_a))
        }
    }

    #[inline]
    pub(crate) fn clear_caller_ret(&mut self) {
        if let Some(caller) = self.frames.last_mut() {
            caller.clear_ret_into(&mut self.str_pool);
        }
    }

    #[inline]
    pub(crate) fn recycle_frame(&mut self, mut frame: Box<GosubFrame>) {
        if self.free_frames.len() < 16 {
            frame.clear_args_into(&mut self.str_pool);
            frame.clear_ret_into(&mut self.str_pool);
            self.free_frames.push(frame);
        }
    }
}
