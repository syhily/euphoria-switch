use std::collections::BTreeSet;

use rustc_hash::FxHashMap;

use crate::layer::MovieInfo;
use crate::layer::MovieOverlay;
use crate::layer::SizeU32;
use crate::layer::SubtitleOverlay;
use crate::state::AssetLoader;
use crate::state::MovieLoader;

pub struct Assets {
    pub(super) asset_loader: Option<AssetLoader>,

    pub(super) movie_loader: Option<MovieLoader>,

    pub resident_assets: crate::ResidentAssets,

    pub(super) asset_sizes: FxHashMap<Vec<u8>, SizeU32>,

    pub(super) movie_metas: FxHashMap<Vec<u8>, MovieInfo>,

    pub(super) ymv_info: Option<MovieInfo>,

    pub(super) movie_overlay: Option<MovieOverlay>,

    pub(super) subtitle_overlay: Option<SubtitleOverlay>,

    pub preload_pending: BTreeSet<Vec<u8>>,

    pub(super) preloaded: BTreeSet<Vec<u8>>,
}
