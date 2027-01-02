use crate::error;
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

impl ScriptMeta {
    pub fn script_label(&mut self, script: u32) -> std::rc::Rc<str> {
        if let Some(hit) = self.script_labels.get(&script) {
            return std::rc::Rc::clone(hit);
        }
        let label: std::rc::Rc<str> = std::rc::Rc::from(format!("s{script}").as_str());
        self.script_labels.insert(script, std::rc::Rc::clone(&label));
        label
    }
    pub(crate) fn diag_at(&self) -> Option<error::DiagAt> {
        let (script, pc) = self.cur_call?;
        Some(error::DiagAt {
            script: format!("s{script}"),
            pc,
            cmd: Some(self.cur_call_cmd.clone()),
        })
    }
}
