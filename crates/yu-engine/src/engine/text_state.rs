use std::cell::RefCell;
use std::rc::Rc;

pub(crate) struct EngineText {
    pub(crate) text_composer: Rc<RefCell<yu_render::core::TextComposer>>,

    pub(crate) text_applied: usize,

    pub(crate) text_page_seq: u64,

    pub(crate) text_layer_seq: Vec<u8>,
}
