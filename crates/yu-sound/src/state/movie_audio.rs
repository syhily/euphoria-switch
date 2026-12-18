use super::*;

impl SoundState {
    pub fn movie_audio_push(&mut self, info: yu_model::event::MovieAudioInfo, samples: &[i16]) {
        self.movie
            .get_mut()
            .push(info.sample_rate, info.channels, samples);
    }

    pub fn movie_audio_push_with_pts(
        &mut self,
        info: yu_model::event::MovieAudioInfo,
        samples: &[i16],
        end_pts: Option<f64>,
    ) {
        self.movie
            .get_mut()
            .push_with_pts(info.sample_rate, info.channels, samples, end_pts);
    }

    pub fn movie_audio_set_volume(&mut self, volume: i64) {
        self.movie.get_mut().set_volume(volume);
    }

    pub fn movie_audio_set_playing(&mut self, playing: bool) {
        self.movie.get_mut().set_playing(playing);
    }

    pub fn movie_audio_clear(&mut self) {
        self.movie.get_mut().clear();
    }

    #[must_use]
    pub fn movie_audio_stats(&self) -> crate::movie::MovieAudioStats {
        self.movie.borrow().stats()
    }

    #[must_use]
    pub fn movie_audio_queued_frames(&self) -> usize {
        self.movie.borrow().queued_frames()
    }

    #[must_use]
    pub fn movie_audio_free_frames(&self) -> usize {
        self.movie.borrow().free_frames()
    }

    #[must_use]
    pub fn movie_audio_audible_pts(&self) -> Option<f64> {
        self.movie.borrow().audible_pts()
    }

    #[must_use]
    pub fn movie_audio_rates(&self) -> (u32, u32) {
        let movie = self.movie.borrow();
        (movie.rate(), movie.out_rate())
    }
}
