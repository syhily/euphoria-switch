mod build;
mod commit;
mod preview;

use super::*;

pub struct Review {
    pub opt: Options,
    pub page: Vec<u8>,
    pub id: String,
    pub head: String,
    pub base: String,
    pub scenes: BTreeMap<String, Scene>,
    pub docs: documents::Index,
    pub store: Store,
}

impl Review {}

impl Review {}
