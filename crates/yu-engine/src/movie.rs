use yu_diag::{Boundary, Diag};
use yu_rt::event::{MovieAudioInfo, MovieBackend, MovieFrame, MovieGeometry, MovieHost};

use crate::engine::EngineOptions;

#[must_use]
pub fn build_movie_host(opts: &EngineOptions) -> Box<dyn MovieHost> {
    let builtin = || -> Box<dyn MovieHost> { Box::new(yu_platform::movie::PlmMovieHost::new()) };
    match opts.movie_backend {
        MovieBackend::Builtin => builtin(),
        MovieBackend::External => match &opts.movie_external_factory {
            Some(factory) => factory.create(),
            None => {
                log::warn!(
                    target: "yu-kernel",
                    "[movie] movie_backend=external, but this host injected no external decode backend; playback will report an explicit diagnostic"
                );
                Box::new(UnavailableMovieHost)
            }
        },
        MovieBackend::Auto => match &opts.movie_external_factory {
            Some(factory) => Box::new(MovieHostSelector::new(
                MovieBackend::Auto,
                builtin(),
                Some(factory.create()),
            )),
            None => builtin(),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Active {
    Builtin,
    External,
}

pub struct MovieHostSelector {
    mode: MovieBackend,
    builtin: Box<dyn MovieHost>,
    external: Option<Box<dyn MovieHost>>,
    active: Option<Active>,

    pending_geometry: Option<MovieGeometry>,

    pending_volume: Option<i64>,
}

impl MovieHostSelector {
    pub fn new(
        mode: MovieBackend,
        builtin: Box<dyn MovieHost>,
        external: Option<Box<dyn MovieHost>>,
    ) -> Self {
        Self {
            mode,
            builtin,
            external,
            active: None,
            pending_geometry: None,
            pending_volume: None,
        }
    }

    fn active_host_mut(&mut self) -> Option<&mut (dyn MovieHost + 'static)> {
        match self.active {
            Some(Active::Builtin) => Some(self.builtin.as_mut()),
            Some(Active::External) => self.external.as_mut().map(|host| host.as_mut()),
            None => None,
        }
    }

    fn apply_pending(&mut self) {
        let geometry = self.pending_geometry;
        let volume = self.pending_volume;
        let Some(host) = self.active_host_mut() else {
            return;
        };
        if let Some(geometry) = geometry {
            host.set_geometry(geometry);
        }
        if let Some(volume) = volume {
            host.set_volume(volume);
        }
    }

    fn close_hosts(&mut self) {
        self.builtin.close();
        if let Some(host) = self.external.as_mut() {
            host.close();
        }
        self.active = None;
    }

    fn open_builtin(&mut self, file: &[u8], bytes: &[u8]) -> Result<(), Diag> {
        self.builtin.open(file, bytes)?;
        self.active = Some(Active::Builtin);
        self.apply_pending();
        Ok(())
    }

    fn open_external(&mut self, file: &[u8], bytes: &[u8]) -> Result<(), Diag> {
        let Some(host) = self.external.as_mut() else {
            return Err(Diag::recoverable("movie.decode", Boundary::Platform).with_detail(
                "movie_backend=external, but this host injected no external video decode backend".to_string(),
            ));
        };
        host.open(file, bytes)?;
        self.active = Some(Active::External);
        self.apply_pending();
        log::info!(
            target: "yu-kernel",
            "[movie] the external backend opened {}",
            String::from_utf8_lossy(file)
        );
        Ok(())
    }
}

impl MovieHost for MovieHostSelector {
    fn open(&mut self, file: &[u8], bytes: &[u8]) -> Result<(), Diag> {
        self.close_hosts();

        if self.mode == MovieBackend::Auto
            && self.external.is_some()
            && yu_format::movie::probe_codec(
                &bytes[..bytes.len().min(yu_format::movie::PROBE_BYTES)],
            ) == yu_format::movie::MovieCodec::Mpeg1
        {
            match self.open_builtin(file, bytes) {
                Ok(()) => return Ok(()),
                Err(error) => {
                    log::info!(
                        target: "yu-kernel",
                        "[movie] builtin pl_mpeg cannot open the MPEG-1 PS {}; trying external: {}",
                        String::from_utf8_lossy(file),
                        error
                    );
                    if self.open_external(file, bytes).is_ok() {
                        return Ok(());
                    }
                    return Err(error);
                }
            }
        }
        match self.mode {
            MovieBackend::Builtin => self.open_builtin(file, bytes),
            MovieBackend::External => self.open_external(file, bytes),
            MovieBackend::Auto => {
                if self.external.is_some() {
                    match self.open_external(file, bytes) {
                        Ok(()) => return Ok(()),
                        Err(error) => {
                            if let Some(host) = self.external.as_mut() {
                                host.close();
                            }
                            log::info!(
                                target: "yu-kernel",
                                "[movie] the external backend cannot open {}; falling back to builtin pl_mpeg: {}",
                                String::from_utf8_lossy(file),
                                error
                            );
                        }
                    }
                }
                match self.open_builtin(file, bytes) {
                    Ok(()) => Ok(()),
                    Err(mut builtin_error) => {
                        if builtin_error.detail.is_empty() {
                            builtin_error.detail =
                                "neither builtin pl_mpeg nor the optional external backend can parse this movie"
                                    .to_string();
                        }
                        Err(builtin_error)
                    }
                }
            }
        }
    }

    fn set_playing(&mut self, playing: bool) -> Result<(), Diag> {
        match self.active_host_mut() {
            Some(host) => host.set_playing(playing),
            None => Ok(()),
        }
    }

    fn set_volume(&mut self, volume: i64) {
        self.pending_volume = Some(volume);
        if let Some(host) = self.active_host_mut() {
            host.set_volume(volume);
        }
    }

    fn set_geometry(&mut self, geometry: MovieGeometry) {
        self.pending_geometry = Some(geometry);
        if let Some(host) = self.active_host_mut() {
            host.set_geometry(geometry);
        }
    }

    fn is_playing(&mut self) -> bool {
        self.active_host_mut().is_some_and(|host| host.is_playing())
    }

    fn media_size(&mut self) -> Option<(u32, u32)> {
        self.active_host_mut().and_then(|host| host.media_size())
    }

    fn frame(&mut self, now_ms: u64) -> Option<MovieFrame<'_>> {
        self.active_host_mut()?.frame(now_ms)
    }

    fn take_frame(&mut self, now_ms: u64) -> Option<(u32, u32, Vec<u8>)> {
        self.active_host_mut()?.take_frame(now_ms)
    }

    fn recycle_frame_buffer(&mut self, rgba: Vec<u8>) {
        if let Some(host) = self.active_host_mut() {
            host.recycle_frame_buffer(rgba);
        }
    }

    fn take_audio(&mut self, out: &mut Vec<i16>) -> Option<MovieAudioInfo> {
        self.active_host_mut()?.take_audio(out)
    }

    fn take_audio_limited(
        &mut self,
        out: &mut Vec<i16>,
        max_frames: usize,
    ) -> Option<MovieAudioInfo> {
        self.active_host_mut()?.take_audio_limited(out, max_frames)
    }

    fn audio_written_pts(&self) -> Option<f64> {
        match self.active {
            Some(Active::Builtin) => self.builtin.audio_written_pts(),
            Some(Active::External) => self
                .external
                .as_deref()
                .and_then(|host| host.audio_written_pts()),
            None => None,
        }
    }

    fn set_av_clock(&mut self, clock_ms: Option<u64>) {
        if let Some(host) = self.active_host_mut() {
            host.set_av_clock(clock_ms);
        }
    }

    fn backend_label(&self) -> &'static str {
        match self.active {
            Some(Active::Builtin) => self.builtin.backend_label(),
            Some(Active::External) => self
                .external
                .as_deref()
                .map_or("external", |host| host.backend_label()),
            None => "none",
        }
    }

    fn close(&mut self) {
        self.close_hosts();

        self.pending_volume = None;
    }
}

pub struct UnavailableMovieHost;

impl MovieHost for UnavailableMovieHost {
    fn open(&mut self, _file: &[u8], _bytes: &[u8]) -> Result<(), Diag> {
        Err(Diag::recoverable("movie.decode", Boundary::Platform).with_detail(
            "movie_backend=external, but this host has no external video decode backend; pick auto/builtin or inject one in the host"
                .to_string(),
        ))
    }

    fn set_playing(&mut self, _playing: bool) -> Result<(), Diag> {
        Ok(())
    }

    fn set_volume(&mut self, _volume: i64) {}

    fn set_geometry(&mut self, _geometry: MovieGeometry) {}

    fn is_playing(&mut self) -> bool {
        false
    }

    fn backend_label(&self) -> &'static str {
        "external(unavailable)"
    }

    fn close(&mut self) {}
}
