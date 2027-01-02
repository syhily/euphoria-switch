use crate::table::ParamTable;

pub struct ScriptMeta {
    pub params: ParamTable,

    pub(super) script_labels: rustc_hash::FxHashMap<u32, std::rc::Rc<str>>,

    pub(super) cur_call: Option<(u32, u32)>,

    pub(super) cur_call_cmd: String,

    pub cg_names: Vec<Option<std::rc::Rc<str>>>,

    pub(super) cgact_names: Vec<Option<std::rc::Rc<str>>>,

    pub(super) cgact_slot_plan: Vec<Option<crate::state::cgact::CgActSlot>>,

    pub cgend_names: Vec<Option<std::rc::Rc<str>>>,

    pub(super) menu_names: Vec<Option<std::rc::Rc<str>>>,
}
