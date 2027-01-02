use yu_model::value::Value;

pub struct Scratch {
    pub(crate) eval_scratch: Vec<yu_model::expr::Slot>,

    pub(crate) str_scratch: Vec<u8>,

    pub(crate) call_ret_scratch: Vec<(u8, Value)>,

    pub(crate) domain_args_scratch: Vec<yu_model::event::ArgValue>,

    pub(crate) domain_args_small: smallvec::SmallVec<[yu_model::event::ArgValue; 12]>,

    pub(crate) cgact_id_scratch: [Vec<u8>; 4],
}
