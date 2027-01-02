pub(crate) struct SubtitleTrack {
    pub(crate) subtitles: Option<crate::subtitles::SubtitleStore>,

    pub(crate) subtitles_checked: bool,

    pub(crate) subtitle_raster: Option<crate::subtitles::SubtitleRasterizer>,

    pub(crate) subtitle_raster_failed: bool,

    pub(crate) subtitle_current: Option<(Vec<u8>, usize)>,
}
