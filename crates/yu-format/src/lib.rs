#![allow(clippy::result_large_err)]

pub mod code;
pub mod codec;
pub mod container;
pub mod image_ext;
pub mod json;
pub mod key;
pub mod literal;
pub mod movie;
pub mod scenario;
pub mod snappy;
pub mod text;
pub mod ycg;
pub mod ydg;
pub mod ymv;
pub mod yscf;
pub mod yscm;
pub mod yser;
pub mod yslb;
pub mod yssd;
pub mod yssfs;
pub mod ystb;
pub mod ystd;
pub mod ystl;
pub mod ysvr;

use std::borrow::Cow;

pub use codec::Codec;
pub use codec::auto;
pub use text::CharMap;
pub use text::CodecConfig;
pub use text::DisplayConfig;
pub use text::StringDomain;
pub use text::TextCodec;
pub use text::TextRule;
pub use text::TextTransform;
pub use text::TunnelTable;
pub use yscm::CommandTable;
pub use yslb::LabelRecord;
pub use yslb::YslLabels;
pub use ystb::Segments;
pub use ystd::YstdHeader;
pub use ystl::ScriptList;
pub use ysvr::Init;
pub use ysvr::VarDecl;
pub use ysvr::VarDecls;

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
