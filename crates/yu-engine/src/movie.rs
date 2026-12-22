pub mod plm;

use yu_model::event::MovieHost;

pub fn build_movie_host() -> Box<dyn MovieHost> {
    Box::new(plm::PlmMovieHost::new())
}
