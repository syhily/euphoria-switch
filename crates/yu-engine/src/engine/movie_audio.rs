pub(crate) struct MovieAudio {
    pub(crate) movie_audio_buf: Vec<i16>,

    pub(crate) movie_audio_file: Option<Vec<u8>>,

    pub(crate) movie_audio_samples: u64,

    pub(crate) movie_audio_track: bool,

    pub(crate) movie_audio_born: bool,

    pub(crate) movie_audio_rate_pending: bool,

    pub(crate) movie_audio_silent_ticks: u32,

    pub(crate) movie_audio_stats_base: yu_sound::movie::MovieAudioStats,

    pub(crate) movie_audio_silent_warned: bool,

    pub(crate) movie_clock: Option<(f64, u64, f64)>,

    pub(crate) last_movie_av_clock: Option<u64>,
}
