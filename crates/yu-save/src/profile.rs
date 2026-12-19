use yu_model::scriptpos::ScriptPosWire;
use yu_model::scriptpos::WIRE_GOSUB_U8;
use yu_model::scriptpos::WIRE_GOSUB_U16;

use crate::image_block::Layout;
use crate::image_block::{self};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btype0VarId {
    Zero,

    Actual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveProfile {
    pub image_layout: Option<Layout>,

    pub btype0_var_id: Btype0VarId,

    pub scriptpos: ScriptPosWire,
}

#[must_use]
pub fn profile_for(version: u32) -> Option<SaveProfile> {
    match version {
        0x00c0 => Some(SaveProfile {
            image_layout: Some(image_block::LAYOUT_0466),
            btype0_var_id: Btype0VarId::Actual,
            scriptpos: WIRE_GOSUB_U16,
        }),

        0x0107 => Some(SaveProfile {
            image_layout: Some(image_block::LAYOUT_0292),
            btype0_var_id: Btype0VarId::Zero,
            scriptpos: WIRE_GOSUB_U16,
        }),

        0x0138 => Some(SaveProfile {
            image_layout: Some(image_block::LAYOUT_0479),
            btype0_var_id: Btype0VarId::Zero,
            scriptpos: WIRE_GOSUB_U16,
        }),

        0x01e0 => Some(SaveProfile {
            image_layout: Some(image_block::LAYOUT_0495),
            btype0_var_id: Btype0VarId::Actual,
            scriptpos: WIRE_GOSUB_U8,
        }),

        0x01e1 => Some(SaveProfile {
            image_layout: Some(image_block::LAYOUT_0495),
            btype0_var_id: Btype0VarId::Actual,
            scriptpos: WIRE_GOSUB_U8,
        }),

        0x01e6 => Some(SaveProfile {
            image_layout: Some(image_block::LAYOUT_0495),
            btype0_var_id: Btype0VarId::Actual,
            scriptpos: WIRE_GOSUB_U8,
        }),

        0x01da | 0x01ef => Some(SaveProfile {
            image_layout: Some(image_block::LAYOUT_0495),
            btype0_var_id: Btype0VarId::Actual,
            scriptpos: WIRE_GOSUB_U8,
        }),
        _ => None,
    }
}
