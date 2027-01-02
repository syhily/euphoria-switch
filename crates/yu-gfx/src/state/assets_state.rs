use std::collections::BTreeSet;

use rustc_hash::FxHashMap;

use crate::HoldKind;
use crate::SizeU32;
use crate::layer::MovieInfo;
use crate::layer::MovieOverlay;
use crate::layer::SubtitleOverlay;
use crate::state::AlphaProber;
use crate::state::AssetLoader;
use crate::state::MovieLoader;

pub struct Assets {
    pub(super) asset_loader: Option<AssetLoader>,

    pub(super) alpha_prober: Option<AlphaProber>,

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

impl Assets {
    pub fn set_resident_assets(&mut self, assets: crate::ResidentAssets) {
        self.resident_assets = assets;
    }
    pub fn asset_size(&self, key: &[u8]) -> Option<SizeU32> {
        self.asset_sizes.get(key).copied()
    }
    pub fn set_alpha_prober(&mut self, probe: impl Fn(&[u8]) -> Option<bool> + 'static) {
        self.alpha_prober = Some(Box::new(probe));
    }

    pub(crate) fn probe_alpha_channel(&self, key: &[u8]) -> Option<bool> {
        self.alpha_prober.as_ref()?(key)
    }

    pub fn set_asset_loader(&mut self, load: impl Fn(&[u8], HoldKind) -> Option<crate::Pixels> + 'static) {
        self.asset_loader = Some(std::rc::Rc::new(load));
    }
    pub fn clear_asset_loader(&mut self) {
        self.asset_loader = None;
    }

    pub fn set_movie_loader(&mut self, load: impl Fn(&[u8], u32) -> Option<crate::Pixels> + 'static) {
        self.movie_loader = Some(Box::new(load));
    }
    pub fn resident_assets(&self) -> crate::ResidentAssets {
        self.resident_assets.clone()
    }
    pub fn take_preloads(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.preload_pending).into_iter().collect()
    }
}
