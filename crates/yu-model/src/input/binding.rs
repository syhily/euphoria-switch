use std::collections::BTreeMap;

use crate::input::ButtonName;
use crate::input::button_code;
use crate::input::is_mouse_button;

#[derive(Clone, Debug, Default)]
pub struct InputBinding {
    pub(super) key_ids: BTreeMap<ButtonName, u16>,

    pub(super) count_ids: BTreeMap<ButtonName, u16>,

    pub(super) code_ids: rustc_hash::FxHashMap<u16, u16>,

    pub(super) key_code_by_id: Vec<Option<u16>>,

    pub(super) count_code_by_id: Vec<Option<u16>>,
}

impl InputBinding {
    pub fn from_sysvars(sysvars: &crate::sysvar_abi::SysVarTable) -> Self {
        let mut b = InputBinding {
            key_code_by_id: vec![None; sysvars.decls.len()],
            count_code_by_id: vec![None; sysvars.decls.len()],
            ..InputBinding::default()
        };
        for (id, decl) in sysvars.decls.iter().enumerate() {
            let id = id as u16;
            let name = decl.name.as_str();
            if let Some(rest) = name.strip_prefix("_CODE_") {
                if let Some(code) = button_code(rest) {
                    b.code_ids.insert(id, code);
                }
            } else if let Some(rest) = name.strip_prefix("_KEYNUM_") {
                b.count_ids.insert(format!("KEY_{rest}"), id);
                b.count_code_by_id[id as usize] = button_code(rest);
            } else if let Some(rest) = name.strip_prefix("_MOUSENUM_") {
                let button = format!("MOUSE_{rest}");
                b.count_ids.insert(button.clone(), id);
                b.count_code_by_id[id as usize] = button_code(&button);
            } else if let Some(rest) = name.strip_prefix("_KEY_") {
                b.key_ids.insert(format!("KEY_{rest}"), id);
                b.key_code_by_id[id as usize] = button_code(rest);
            } else if let Some(rest) = name.strip_prefix("_MOUSE_")
                && is_mouse_button(rest)
            {
                let button = format!("MOUSE_{rest}");
                b.key_ids.insert(button.clone(), id);
                b.key_code_by_id[id as usize] = button_code(&button);
            }
        }
        b
    }

    pub fn key_id(&self, button: &str) -> Option<u16> {
        self.key_ids.get(button).copied()
    }

    pub fn code_of_id(&self, id: u16) -> Option<u16> {
        self.code_ids.get(&id).copied()
    }

    pub fn key_code_of_id(&self, id: u16) -> Option<u16> {
        self.key_code_by_id.get(usize::from(id)).copied().flatten()
    }

    pub fn count_code_of_id(&self, id: u16) -> Option<u16> {
        self.count_code_by_id.get(usize::from(id)).copied().flatten()
    }
}
