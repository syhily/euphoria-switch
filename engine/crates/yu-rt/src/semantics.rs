#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SjisCodeMode {
   
   
   
   
    Inert,
   
   
   
   
   
    FirstChar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptDeclMode {
   
    Runtime,
   
   
   
    LoadTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefIntParamMode {
   
    Value,
   
   
   
   
   
   
   
   
   
   
    SlotId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextMode {
   
    Attributes,
   
    FileArray,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextInfoMode {
   
    Query,
   
    Inert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowPayloadMode {
   
    Exact,
   
   
   
   
   
   
   
   
   
   
   
    RecordDelimited,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveImageMode {
   
    ContainerProfile,
   
    V555,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReturnCodeMode {
   
    Legacy,
   
    EndOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SemanticProfile {
   
   
   
   
    pub ysc_version: u32,
   
    pub window_payload: WindowPayloadMode,
   
    pub text: TextMode,
   
    pub textinfo: TextInfoMode,
   
    pub returncode: ReturnCodeMode,
   
    pub varinfo_sjis: SjisCodeMode,
   
    pub script_decls: ScriptDeclMode,
   
    pub ref_int_param: RefIntParamMode,
   
   
   
   
   
    pub partial_index: bool,
   
    pub save_image: SaveImageMode,
   
   
   
   
   
   
   
    pub save_mem_pack: bool,
}

impl SemanticProfile {
   
   
   
   
   
   
    #[must_use]
    pub fn from_yscm_version(version: u32) -> Self {
       
       
       
       
       
       
       
       
       
       
       
       
       
       
       
       
       
       
       
        let v555 = is_v555_family_version(version);
        Self {
            ysc_version: version,
            window_payload: if v555 {
                WindowPayloadMode::RecordDelimited
            } else {
                WindowPayloadMode::Exact
            },
            text: if v555 {
                TextMode::FileArray
            } else {
                TextMode::Attributes
            },
            textinfo: if v555 {
                TextInfoMode::Inert
            } else {
                TextInfoMode::Query
            },
            returncode: if v555 {
                ReturnCodeMode::EndOnly
            } else {
                ReturnCodeMode::Legacy
            },
            varinfo_sjis: if v555 {
                SjisCodeMode::FirstChar
            } else {
                SjisCodeMode::Inert
            },
            script_decls: if v555 {
                ScriptDeclMode::LoadTime
            } else {
                ScriptDeclMode::Runtime
            },
            ref_int_param: if v555 {
                RefIntParamMode::SlotId
            } else {
                RefIntParamMode::Value
            },
            partial_index: v555,
           
           
           
           
            save_image: if version == 555 {
                SaveImageMode::V555
            } else {
                SaveImageMode::ContainerProfile
            },
            save_mem_pack: v555,
        }
    }

   
   
   
   
   
   
   
    #[must_use]
    pub fn from_boot(boot: &crate::tables::BootTables) -> Self {
        let mut profile = Self::from_yscm_version(boot.yscm.version);
       
        let has_mem = ["SAVE", "LOAD"].iter().any(|name| {
            boot.yscm
                .index_of(name)
                .and_then(|i| boot.yscm.commands.get(i))
                .is_some_and(|c| c.params.iter().any(|p| p.name == "MEM"))
        });
        profile.save_mem_pack = has_mem;
        profile
    }

   
   
   
   
   
    #[must_use]
    pub fn is_v555(&self) -> bool {
        self.ysc_version == 555
    }

   
   
   
    #[must_use]
    pub fn is_v555_family(&self) -> bool {
        is_v555_family_version(self.ysc_version)
    }
}

#[must_use]
pub fn is_v555_family_version(version: u32) -> bool {
    (500..=555).contains(&version)
}

#[cfg(test)]
mod tests {
    use super::*;

   
   
    #[test]
    fn sjis_mode_follows_yscm_version() {
        for version in [450, 466, 474, 479, 480, 481, 486, 494, 495] {
            let p = SemanticProfile::from_yscm_version(version);
            assert_eq!(p.ysc_version, version);
            assert_eq!(p.window_payload, WindowPayloadMode::Exact, "{version}");
            assert_eq!(p.text, TextMode::Attributes, "{version}");
            assert_eq!(p.textinfo, TextInfoMode::Query, "{version}");
            assert_eq!(p.returncode, ReturnCodeMode::Legacy, "{version}");
            assert_eq!(p.varinfo_sjis, SjisCodeMode::Inert, "{version}");
            assert_eq!(p.script_decls, ScriptDeclMode::Runtime, "{version}");
            assert_eq!(p.ref_int_param, RefIntParamMode::Value, "{version}");
            assert_eq!(p.save_image, SaveImageMode::ContainerProfile, "{version}");
            assert!(!p.save_mem_pack, "{version}");
        }
        let p = SemanticProfile::from_yscm_version(555);
        assert_eq!(p.ysc_version, 555);
        assert_eq!(p.window_payload, WindowPayloadMode::RecordDelimited);
        assert_eq!(p.text, TextMode::FileArray);
        assert_eq!(p.textinfo, TextInfoMode::Inert);
        assert_eq!(p.returncode, ReturnCodeMode::EndOnly);
        assert_eq!(p.varinfo_sjis, SjisCodeMode::FirstChar);
        assert_eq!(p.script_decls, ScriptDeclMode::LoadTime);
        assert_eq!(p.ref_int_param, RefIntParamMode::SlotId);
        assert_eq!(p.save_image, SaveImageMode::V555);
        assert!(p.save_mem_pack);

       
       
        let p = SemanticProfile::from_yscm_version(500);
        assert_eq!(p.ysc_version, 500);
        assert_eq!(p.window_payload, WindowPayloadMode::RecordDelimited);
        assert_eq!(p.text, TextMode::FileArray);
        assert_eq!(p.textinfo, TextInfoMode::Inert);
        assert_eq!(p.returncode, ReturnCodeMode::EndOnly);
        assert_eq!(p.varinfo_sjis, SjisCodeMode::FirstChar);
        assert_eq!(p.script_decls, ScriptDeclMode::LoadTime);
        assert_eq!(p.ref_int_param, RefIntParamMode::SlotId);
        assert!(p.partial_index);
        assert_eq!(p.save_image, SaveImageMode::ContainerProfile);
        assert!(p.save_mem_pack);
        assert!(!p.is_v555(), "the exact-555 predicate must not swallow 0.500");
        assert!(p.is_v555_family());

       
       
       
        for version in [501, 530, 554] {
            let p = SemanticProfile::from_yscm_version(version);
            assert_eq!(p.ysc_version, version);
            assert_eq!(p.window_payload, WindowPayloadMode::RecordDelimited, "{version}");
            assert_eq!(p.text, TextMode::FileArray, "{version}");
            assert_eq!(p.textinfo, TextInfoMode::Inert, "{version}");
            assert_eq!(p.returncode, ReturnCodeMode::EndOnly, "{version}");
            assert_eq!(p.varinfo_sjis, SjisCodeMode::FirstChar, "{version}");
            assert_eq!(p.script_decls, ScriptDeclMode::LoadTime, "{version}");
            assert_eq!(p.ref_int_param, RefIntParamMode::SlotId, "{version}");
            assert!(p.partial_index, "{version}");
            assert_eq!(p.save_image, SaveImageMode::ContainerProfile, "{version}");
            assert!(p.save_mem_pack, "{version}");
            assert!(!p.is_v555(), "{version}: the exact-555 predicate must not swallow 554");
            assert!(p.is_v555_family(), "{version}");
        }

       
        for version in [556, 600] {
            assert!(!is_v555_family_version(version), "{version}");
            let p = SemanticProfile::from_yscm_version(version);
            assert_eq!(p.ysc_version, version);
            assert_eq!(p.window_payload, WindowPayloadMode::Exact, "{version}");
            assert_eq!(p.text, TextMode::Attributes, "{version}");
            assert_eq!(p.textinfo, TextInfoMode::Query, "{version}");
            assert_eq!(p.returncode, ReturnCodeMode::Legacy, "{version}");
            assert_eq!(p.varinfo_sjis, SjisCodeMode::Inert, "{version}");
            assert_eq!(p.script_decls, ScriptDeclMode::Runtime, "{version}");
            assert_eq!(p.ref_int_param, RefIntParamMode::Value, "{version}");
            assert_eq!(p.save_image, SaveImageMode::ContainerProfile, "{version}");
            assert!(!p.save_mem_pack, "{version}");
        }
    }
}
