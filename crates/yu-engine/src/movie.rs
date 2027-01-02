pub mod mpeg;

use yu_model::event::MovieHost;

pub fn build_movie_host() -> Box<dyn MovieHost> {
    Box::new(mpeg::MpegMovieHost::new())
}
