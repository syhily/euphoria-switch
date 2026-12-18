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
