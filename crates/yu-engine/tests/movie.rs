use std::cell::RefCell;
use std::rc::Rc;
use yu_diag::{Boundary, Diag};
use yu_rt::event::{MovieBackend, MovieGeometry, MovieHost};

use yu_engine::movie::*;

#[derive(Default)]
struct FakeHost {
    label: &'static str,
    open_ok: bool,
    playing: bool,

    events: Rc<RefCell<Vec<String>>>,
}

impl FakeHost {
    fn new(label: &'static str, open_ok: bool) -> Self {
        Self {
            label,
            open_ok,
            ..Self::default()
        }
    }

    fn events(&self) -> Rc<RefCell<Vec<String>>> {
        self.events.clone()
    }

    fn record(&self, event: impl Into<String>) {
        self.events.borrow_mut().push(event.into());
    }
}

impl MovieHost for FakeHost {
    fn open(&mut self, _file: &[u8], _bytes: &[u8]) -> Result<(), Diag> {
        self.record("open");
        if self.open_ok {
            Ok(())
        } else {
            Err(Diag::recoverable("movie.decode", Boundary::Data)
                .with_detail(format!("{} open failed", self.label)))
        }
    }

    fn set_playing(&mut self, playing: bool) -> Result<(), Diag> {
        self.playing = playing;
        self.record(format!("play:{playing}"));
        Ok(())
    }

    fn set_volume(&mut self, volume: i64) {
        self.record(format!("volume:{volume}"));
    }

    fn set_geometry(&mut self, geometry: MovieGeometry) {
        self.record(format!("geometry:{}/{}", geometry.x, geometry.y));
    }

    fn is_playing(&mut self) -> bool {
        self.playing
    }

    fn backend_label(&self) -> &'static str {
        self.label
    }

    fn close(&mut self) {
        self.record("close");
    }
}

fn selector_with(
    mode: MovieBackend,
    builtin: FakeHost,
    external: Option<FakeHost>,
) -> MovieHostSelector {
    MovieHostSelector::new(
        mode,
        Box::new(builtin),
        external.map(|host| Box::new(host) as Box<dyn MovieHost>),
    )
}

#[test]
fn auto_falls_back_to_builtin_when_external_fails() {
    let external = FakeHost::new("external", false);
    let events = external.events();
    let mut host = selector_with(
        MovieBackend::Auto,
        FakeHost::new("builtin", true),
        Some(external),
    );
    host.open(b"a.mp4", b"data")
        .expect("builtin should handle it");
    assert_eq!(host.backend_label(), "builtin");
    assert!(
        events.borrow().iter().any(|event| event == "close"),
        "after external failure the partially initialized resources must be closed"
    );
}

#[test]
fn auto_mpeg1_program_stream_skips_external() {
    let external = FakeHost::new("external", true);
    let events = external.events();
    let mut host = selector_with(
        MovieBackend::Auto,
        FakeHost::new("builtin", true),
        Some(external),
    );
    let bytes = [0x00, 0x00, 0x01, 0xba, 0x21, 0x00];
    host.open(b"a.mpg", &bytes).expect("builtin");
    assert_eq!(host.backend_label(), "builtin");
    assert_eq!(
        events.borrow().as_slice(),
        ["close"],
        "an MPEG-1 PS should only clean up before a movie change, never attempt an external open"
    );
}

#[test]
fn auto_prefers_external_when_it_opens() {
    let mut host = selector_with(
        MovieBackend::Auto,
        FakeHost::new("builtin", true),
        Some(FakeHost::new("external", true)),
    );
    host.open(b"a.mp4", b"data").expect("external");
    assert_eq!(host.backend_label(), "external");
}

#[test]
fn reopen_closes_previous_backend() {
    let external = FakeHost::new("external", true);
    let events = external.events();
    let mut host = selector_with(
        MovieBackend::Auto,
        FakeHost::new("builtin", true),
        Some(external),
    );
    host.open(b"a.mp4", b"data").expect("external");
    assert_eq!(host.backend_label(), "external");
    host.open(b"b.mp4", b"data").expect("external");
    assert_eq!(
        events.borrow().as_slice(),
        ["close", "open", "close", "open"],
        "a cleanup close before the first open is harmless; a real movie change must close then open"
    );
}

#[test]
fn explicit_external_does_not_fall_back() {
    let mut host = selector_with(
        MovieBackend::External,
        FakeHost::new("builtin", true),
        Some(FakeHost::new("external", false)),
    );
    let error = host
        .open(b"a.mp4", b"data")
        .expect_err("must fail explicitly");
    assert_eq!(error.code, "movie.decode");
    assert_eq!(host.backend_label(), "none");
}

#[test]
fn external_without_factory_reports_capability_gap() {
    let mut host = selector_with(MovieBackend::External, FakeHost::new("builtin", true), None);
    let error = host
        .open(b"a.mp4", b"data")
        .expect_err("no external backend must fail");
    assert_eq!(error.code, "movie.decode");
    assert!(error.detail.contains("external video decode backend"));
}

#[test]
fn pending_geometry_and_volume_are_replayed_after_open() {
    let external = FakeHost::new("external", true);
    let events = external.events();
    let mut host = selector_with(
        MovieBackend::Auto,
        FakeHost::new("builtin", true),
        Some(external),
    );
    let geometry = MovieGeometry {
        x: 3.0,
        y: 4.0,
        sx: 0.0,
        sy: 0.0,
    };

    host.set_geometry(geometry);
    host.set_volume(128);
    host.open(b"a.mp4", b"data").expect("external");

    let log = events.borrow();
    assert!(log.iter().any(|event| event == "open"));
    assert!(log.iter().any(|event| event == "volume:128"));
    assert!(log.iter().any(|event| event == "geometry:3/4"));
    drop(log);

    host.set_playing(true).expect("play");
    assert!(events.borrow().iter().any(|event| event == "play:true"));
    host.set_volume(64);
    host.set_playing(false).expect("pause");
    assert_eq!(host.backend_label(), "external");
    assert!(!host.is_playing());
}

#[test]
fn builtin_mode_ignores_external() {
    let mut host = selector_with(
        MovieBackend::Builtin,
        FakeHost::new("builtin", true),
        Some(FakeHost::new("external", true)),
    );
    host.open(b"a.mpg", b"data").expect("builtin");
    assert_eq!(host.backend_label(), "builtin");
}

#[test]
fn unavailable_host_has_clear_diagnostic() {
    let mut host = UnavailableMovieHost;
    let error = host.open(b"a.mp4", b"data").expect_err("必须失败");
    assert_eq!(error.code, "movie.decode");
    assert_eq!(error.boundary, Boundary::Platform);
    assert!(error.detail.contains("auto/builtin"));
    assert!(
        !host.is_playing(),
        "cannot report “playing” without a decoder"
    );
}
