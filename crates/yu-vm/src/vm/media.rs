use rustc_hash::FxHashMap;

use crate::vm::MoviePlayerState;

pub struct Media {
    pub(crate) asset_size_cache: FxHashMap<Vec<u8>, Option<(u32, u32)>>,

    pub(crate) movie_meta_cache: FxHashMap<Vec<u8>, Option<yu_model::event::MovieInfo>>,

    pub(crate) movie: MoviePlayerState,
}

impl Media {
    pub fn movie_mode(&self) -> bool {
        self.movie.file.is_some()
    }
    pub fn movie_state(&self) -> &MoviePlayerState {
        &self.movie
    }
}
