#![allow(clippy::result_large_err)]

pub mod codec;
pub mod code;
pub mod container;
pub mod key;
pub mod yscm;
pub mod yslb;
pub mod ystb;
pub mod movie;
pub mod yscf;
pub mod yser;
pub mod ymv;
pub mod snappy;
pub mod yssd;
pub mod literal;
pub mod image_ext;
pub mod scenario;
pub mod ycg;
pub mod ydg;
pub mod yssfs;
pub mod ystd;
pub mod ystl;
pub mod ysvr;
pub mod json;
pub mod text;

use std::borrow::Cow;

pub use codec::{auto, Codec};
pub use yscm::CommandTable;
pub use yslb::{LabelRecord, YslLabels};
pub use ystb::Segments;
pub use ystl::ScriptList;
pub use ysvr::{Init, VarDecl, VarDecls};
pub use ystd::YstdHeader;
pub use text::{
    CharMap, CodecConfig, DisplayConfig, StringDomain, TextCodec, TextRule, TextTransform,
    TunnelTable,
};

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedScript {
   
    pub script_id: u32,
   
    pub groups: Vec<Group>,
   
    pub labels: LabelTable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
   
    pub command: Cow<'static, str>,
   
    pub windows: Vec<Window>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
   
    pub bytes: [u8; 12],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabelTable {
   
    pub entries: Vec<LabelRef>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LabelRef {
   
    pub name: String,
   
    pub group: u32,
}
