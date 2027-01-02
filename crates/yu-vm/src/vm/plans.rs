use std::rc::Rc;

use crate::vm::LabelTarget;
use crate::vm::plan::CompiledScript;

pub struct Plans {
    pub(crate) label_cache: rustc_hash::FxHashMap<(u32, u32), LabelTarget>,

    pub(crate) handler_of: Vec<crate::vm::handlers::HandlerKind>,

    pub(crate) sysvar_kinds: Vec<crate::sysvar::SysvarKind>,

    pub(crate) param_plans: Vec<Vec<(usize, yu_model::expr::ParamTy)>>,

    pub(crate) param_names: Vec<Rc<[String]>>,

    pub(crate) compiled: Vec<Option<CompiledScript>>,

    pub(crate) fused_commands: Option<usize>,

    #[cfg(yu_aot)]
    pub(crate) archive_compatible: std::cell::OnceCell<bool>,
}
