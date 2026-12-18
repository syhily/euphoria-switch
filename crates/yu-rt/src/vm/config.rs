use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostLocalTime {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub millisecond: i64,
}

impl HostLocalTime {
    #[must_use]
    pub fn new(
        year: i64,
        month: i64,
        day: i64,
        hour: i64,
        minute: i64,
        second: i64,
        millisecond: i64,
    ) -> Option<Self> {
        if !(1..=12).contains(&month)
            || !(1..=31).contains(&day)
            || !(0..=23).contains(&hour)
            || !(0..=59).contains(&minute)
            || !(0..=59).contains(&second)
            || !(0..=999).contains(&millisecond)
        {
            return None;
        }
        Some(Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
            millisecond,
        })
    }
}

#[derive(Clone, Debug)]
pub struct BootConfig {
    pub entry_label: String,

    pub fps: u32,

    pub start_ms: u32,

    pub local_time: Option<HostLocalTime>,

    pub frame_ms: u32,

    pub script_key: [u8; 4],

    pub debug_mode: bool,

    pub argv: Vec<Vec<u8>>,

    pub screen_color: u32,

    pub paths: HostPaths,

    pub save_root: Option<std::path::PathBuf>,

    pub system_root: Option<std::path::PathBuf>,

    pub media_readonly: bool,

    pub os_sound: bool,

    pub dx_mode: u32,

    pub window_init_pos: i64,

    pub save_path_type: i64,

    pub disk_free_bytes: Option<u64>,

    pub rng_seed: u32,

    pub math3d_position_scale: f64,

    pub sjis_lead_remap: Option<u16>,

    pub yscf_lenient: bool,

    pub record_events: bool,

    pub codecs: CodecConfig,

    pub display: DisplayConfig,

    pub translation: Option<crate::translation::TranslationTable>,
}

#[derive(Clone, Debug, Default)]
pub struct HostPaths {
    pub system_path: Option<Vec<u8>>,
    pub save_path: Option<Vec<u8>>,
    pub appdata_path: Option<Vec<u8>>,
    pub personal_path: Option<Vec<u8>>,
    pub project_path: Option<Vec<u8>>,
}

impl Default for BootConfig {
    fn default() -> Self {
        Self {
            entry_label: "SYSTEM_START".to_string(),
            fps: 60,
            start_ms: 0,
            local_time: None,
            frame_ms: 16,
            script_key: crate::tables::DEFAULT_SCRIPT_KEY,
            debug_mode: false,
            argv: Vec::new(),
            screen_color: 32,
            paths: HostPaths::default(),
            save_root: None,
            system_root: None,
            media_readonly: false,
            os_sound: true,
            dx_mode: 0,
            window_init_pos: 0,
            save_path_type: 0,
            disk_free_bytes: None,
            rng_seed: 5489,
            math3d_position_scale: 1.0,

            sjis_lead_remap: None,
            yscf_lenient: false,
            record_events: true,
            codecs: CodecConfig::default(),
            display: DisplayConfig::default(),
            translation: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum VmError {
    Fatal(Diag),
    Diag(Diag),
}

#[derive(Clone, Debug, PartialEq)]
pub struct MovieState {
    pub file: Option<Vec<u8>>,

    pub playing: bool,

    pub geometry: crate::event::MovieGeometry,

    pub volume: i64,
}

impl Default for MovieState {
    fn default() -> Self {
        Self {
            file: None,
            playing: false,
            geometry: crate::event::MovieGeometry::default(),
            volume: 256,
        }
    }
}
