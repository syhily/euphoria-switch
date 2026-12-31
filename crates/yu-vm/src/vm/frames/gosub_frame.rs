use yu_model::value::Value;

#[derive(Clone, Debug, Default)]
pub struct GosubFrame {
    pub return_script: u32,
    pub return_pc: u32,
    pub base_a: u8,
    pub args: [Option<Value>; 16],
    pub arg_flags: [bool; 16],
    pub(crate) arg_mask: u16,
    pub ret: [Option<Value>; 16],
    pub ret_flags: [bool; 16],
    pub(crate) ret_mask: u16,
    pub if_depth: usize,
    pub loop_depth: usize,
    pub vertical_text: bool,
}

impl GosubFrame {
    pub fn new(return_script: u32, return_pc: u32, base_a: u8) -> Self {
        Self {
            return_script,
            return_pc,
            base_a,
            ..Default::default()
        }
    }

    #[inline]
    pub(crate) fn set_arg(&mut self, idx: usize, value: Value) {
        self.args[idx] = Some(value);
        self.arg_flags[idx] = true;
        self.arg_mask |= 1u16 << idx;
    }

    #[inline]
    pub(crate) fn set_ret(&mut self, idx: usize, value: Value) {
        self.ret[idx] = Some(value);
        self.ret_flags[idx] = true;
        self.ret_mask |= 1u16 << idx;
    }

    #[inline]
    pub(crate) fn clear_args_into(&mut self, pool: &mut Vec<Vec<u8>>) {
        let mut mask = self.arg_mask;
        if mask == 0 {
            return;
        }
        self.arg_mask = 0;
        while mask != 0 {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            if let Some(Value::Str(mut buf)) = self.args[i].take()
                && pool.len() < 32
                && buf.capacity() <= 4096
            {
                buf.clear();
                pool.push(buf);
            }
            self.arg_flags[i] = false;
        }
    }

    #[inline]
    pub(crate) fn clear_ret_into(&mut self, pool: &mut Vec<Vec<u8>>) {
        let mut mask = self.ret_mask;
        if mask == 0 {
            return;
        }
        self.ret_mask = 0;
        while mask != 0 {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            if let Some(Value::Str(mut buf)) = self.ret[i].take()
                && pool.len() < 32
                && buf.capacity() <= 4096
            {
                buf.clear();
                pool.push(buf);
            }
            self.ret_flags[i] = false;
        }
    }
}
