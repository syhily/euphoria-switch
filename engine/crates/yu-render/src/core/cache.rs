#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ImageSource {
    Asset(Vec<u8>),
    Solid,
    Snapshot(u64),
   
    Movie { asset: Vec<u8>, frame: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ImageOpSig {
   
    Size {
        bilinear: bool,
        width: u32,
        height: u32,
    },
   
    Reverse,
   
    Horizontal,
   
    Vertical,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ImageCacheKey {
    pub source: ImageSource,
    pub op: ImageOpSig,
    pub region: Option<(i64, i64, i64, i64)>,
}

pub type SizeSource = ImageSource;

pub type SizeKey = ImageCacheKey;
