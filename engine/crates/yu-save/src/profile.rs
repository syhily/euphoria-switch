use crate::image_block::{self, Layout};
use yu_rt::scriptpos::{ScriptPosWire, WIRE_GOSUB_U16, WIRE_GOSUB_U8};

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
       
       
       
       
       
        0x00C0 => Some(SaveProfile {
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
       
       
       
       
       
       
       
       
        0x01E0 => Some(SaveProfile {
            image_layout: Some(image_block::LAYOUT_0495),
            btype0_var_id: Btype0VarId::Actual,
            scriptpos: WIRE_GOSUB_U8,
        }),
       
       
        0x01E1 => Some(SaveProfile {
            image_layout: Some(image_block::LAYOUT_0495),
            btype0_var_id: Btype0VarId::Actual,
            scriptpos: WIRE_GOSUB_U8,
        }),
       
        0x01E6 => Some(SaveProfile {
            image_layout: Some(image_block::LAYOUT_0495),
            btype0_var_id: Btype0VarId::Actual,
            scriptpos: WIRE_GOSUB_U8,
        }),
       
       
       
        0x01DA | 0x01EF => Some(SaveProfile {
            image_layout: Some(image_block::LAYOUT_0495),
            btype0_var_id: Btype0VarId::Actual,
            scriptpos: WIRE_GOSUB_U8,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_block::{LAYOUT_0292, LAYOUT_0466, LAYOUT_0479, LAYOUT_0495};

   
   
    #[test]
    fn observed_containers_have_expected_profiles() {
        let cases = [
            (
                0x00C0,
                Some(LAYOUT_0466),
                Btype0VarId::Actual,
                WIRE_GOSUB_U16,
            ),
            (
                0x0107,
                Some(LAYOUT_0292),
                Btype0VarId::Zero,
                WIRE_GOSUB_U16,
            ),
            (0x0138, Some(LAYOUT_0479), Btype0VarId::Zero, WIRE_GOSUB_U16),
            (
                0x01DA,
                Some(LAYOUT_0495),
                Btype0VarId::Actual,
                WIRE_GOSUB_U8,
            ),
            (
                0x01E0,
                Some(LAYOUT_0495),
                Btype0VarId::Actual,
                WIRE_GOSUB_U8,
            ),
            (
                0x01E1,
                Some(LAYOUT_0495),
                Btype0VarId::Actual,
                WIRE_GOSUB_U8,
            ),
            (
                0x01E6,
                Some(LAYOUT_0495),
                Btype0VarId::Actual,
                WIRE_GOSUB_U8,
            ),
            (
                0x01EF,
                Some(LAYOUT_0495),
                Btype0VarId::Actual,
                WIRE_GOSUB_U8,
            ),
        ];
        for (version, layout, var_id, scriptpos) in cases {
            let profile = profile_for(version).unwrap_or_else(|| panic!("{version:#x} has no profile"));
            assert_eq!(profile.image_layout, layout, "{version:#x} image block layout");
            assert_eq!(profile.btype0_var_id, var_id, "{version:#x} var_id policy");
            assert_eq!(
                profile.scriptpos, scriptpos,
                "{version:#x} SCRIPTPOS line format"
            );
        }
    }

    #[test]
    fn unknown_versions_have_no_profile_and_never_invent_a_layout() {
        for version in [0x0139, 0x01DB, 0x01FF, 0x0555] {
            assert!(profile_for(version).is_none(), "{version:#x} must have no profile");
        }
    }

   
    #[test]
    fn image_layout_query_delegates_to_profile() {
        for version in [
            0x00C0, 0x0107, 0x0138, 0x01DA, 0x01E0, 0x01E1, 0x01E6, 0x01EF,
        ] {
            assert_eq!(
                image_block::layout_for_container_version(version),
                profile_for(version).and_then(|p| p.image_layout),
                "{version:#x}"
            );
        }
        assert_eq!(image_block::layout_for_container_version(0x0555), None);
    }
}
