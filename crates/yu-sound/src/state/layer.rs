mod layer_group;
pub use layer_group::Layer;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileType {
    None,
    Ogg = 1,
    Wav = 2,
}

impl FileType {
    pub const fn value(self) -> i64 {
        self as i64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryField {
    Exist,
    E,
    Play,
    Pause,
    Volume,
    Pan,
    Pitch,
    FileType,
    File,
    Start,
    Restart,
    End,
    Loop,
    LoopCount,
    Time,
    TotalTime,
    Channel,
    Bit,
    Sampling,
    DataLeft,
    DataRight,
    Codec,
}

impl QueryField {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "EXIST" => Self::Exist,
            "E" => Self::E,
            "PLAY" => Self::Play,
            "PAUSE" => Self::Pause,
            "VOLUME" => Self::Volume,
            "PAN" => Self::Pan,
            "PITCH" => Self::Pitch,
            "FILETYPE" => Self::FileType,
            "FILE" => Self::File,
            "START" => Self::Start,
            "RESTART" => Self::Restart,
            "END" => Self::End,
            "LOOP" => Self::Loop,
            "LOOPCOUNT" => Self::LoopCount,
            "TIME" => Self::Time,
            "TOTALTIME" => Self::TotalTime,
            "CHANNEL" => Self::Channel,
            "BIT" => Self::Bit,
            "SAMPLE" | "SAMPLING" => Self::Sampling,
            "DATALEFT" => Self::DataLeft,
            "DATARIGHT" => Self::DataRight,
            "CODEC" => Self::Codec,
            _ => return None,
        })
    }

    pub const fn order(self) -> u8 {
        match self {
            Self::Exist => 0,
            Self::E => 1,
            Self::Play => 2,
            Self::Pause => 3,
            Self::Volume => 4,
            Self::Pan => 5,
            Self::Pitch => 6,
            Self::FileType => 7,
            Self::File => 8,
            Self::Start => 9,
            Self::Restart => 10,
            Self::End => 11,
            Self::Loop => 12,
            Self::LoopCount => 13,
            Self::Time => 14,
            Self::TotalTime => 15,
            Self::Channel => 16,
            Self::Bit => 17,
            Self::Sampling => 18,
            Self::DataLeft => 19,
            Self::DataRight => 20,
            Self::Codec => 21,
        }
    }
}

pub(super) fn start_play(layer: &mut Layer, fade_ms: i64) {
    if layer.stream.borrow().is_none() {
        return;
    }
    match layer.state {
        PlayState::Stopped | PlayState::Loaded => {
            if layer.end_ms <= layer.start_ms {
                layer.start_ms = 0;
            }

            layer.delay_ms = if layer.start_ms < 0 {
                -layer.start_ms as f64
            } else {
                0.0
            };
            layer.set_position(layer.start_ms.max(0).min(layer.total_ms.max(0)));

            layer.state = PlayState::Playing;
            if fade_ms > 0 {
                layer.volume_current = 0;
                layer.fade = Fade {
                    active: true,
                    start_ms: 0,
                    duration_ms: fade_ms,
                    from: 0,
                    to: layer.volume_target,
                };
            } else {
                layer.volume_current = layer.volume_target;
                layer.fade = Fade::none();
            }
        }
        PlayState::Playing | PlayState::Steady => {
            if fade_ms > 0 {
                layer.fade = Fade {
                    active: true,
                    start_ms: 0,
                    duration_ms: fade_ms,
                    from: layer.volume_current,
                    to: layer.volume_target,
                };
            } else {
                layer.volume_current = layer.volume_target;
            }
        }
        PlayState::FadingOut => {
            layer.fade = Fade::none();
            layer.state = PlayState::Stopped;
        }
    }
}

pub(super) fn stop_play(layer: &mut Layer, fade_ms: i64) {
    if !layer.state.audible() {
        return;
    }
    if fade_ms > 0 {
        layer.state = PlayState::FadingOut;
        layer.fade = Fade {
            active: true,
            start_ms: 0,
            duration_ms: fade_ms,
            from: layer.volume_current,
            to: 0,
        };
    } else {
        layer.state = PlayState::Stopped;
        layer.fade = Fade::none();
        layer.delay_ms = 0.0;

        layer.volume_current = 256;
        layer.volume_target = 256;
    }
}

pub(super) fn advance_layer(layer: &mut Layer, delta_ms: f64) {
    if !layer.state.audible() || layer.paused {
        return;
    }

    if layer.fade.active {
        layer.fade.start_ms += delta_ms.round() as i64;
        if layer.fade.start_ms >= layer.fade.duration_ms {
            layer.volume_current = layer.fade.to;
            layer.fade.active = false;
            if layer.state == PlayState::Playing {
                layer.state = PlayState::Steady;
            } else if layer.state == PlayState::FadingOut {
                layer.state = PlayState::Stopped;
                layer.volume_current = 256;
                layer.volume_target = 256;
                layer.fade = Fade::none();
                layer.delay_ms = 0.0;
                return;
            }
        } else {
            let num = (layer.fade.to - layer.fade.from) * layer.fade.start_ms;
            layer.volume_current = layer.fade.from + div_round(num, layer.fade.duration_ms.max(1));
        }
    }

    if layer.delay_ms > 0.0 {
        let take = delta_ms.min(layer.delay_ms);
        layer.delay_ms -= take;
        return;
    }

    let speed = layer.pitch.clamp(0, 512);
    let advance = delta_ms * (speed + 256) as f64 / 512.0;
    layer.playhead_ms += advance;
    layer.position_ms = layer.playhead_ms.round() as i64;

    if layer.position_ms >= layer.end_ms {
        let next = layer.loop_count.saturating_add(1);

        if layer.loop_setting != 0 && next == layer.loop_setting {
            layer.loop_setting = 0;
            layer.loop_count = 0;
            layer.set_position(0);

            layer.start_ms = 0;
            layer.restart_ms = 0;
            layer.delay_ms = 0.0;
            layer.state = PlayState::Stopped;
        } else {
            layer.loop_count = next;

            if layer.restart_ms < 0 {
                layer.delay_ms = -layer.restart_ms as f64;
                layer.set_position(0);
            } else {
                layer.delay_ms = 0.0;
                layer.set_position(layer.restart_ms);
            }
        }
    }
}

pub(super) fn pcm_data_sample_inner(layer: &Layer, right: bool) -> i64 {
    let Some(meta) = layer.meta.as_ref() else {
        return -1;
    };

    if !matches!(meta.channels, 1 | 2) || !matches!(meta.bits, 8 | 16) {
        return -1;
    }
    let mut guard = layer.stream_mut();
    let Some(stream) = guard.as_mut() else {
        return -1;
    };
    let rate = stream.sample_rate() as f64;
    if rate == 0.0 {
        return -1;
    }
    let total = stream.total_frames();

    let frame = (layer.playhead_ms * rate / 1000.0).floor() as i64;
    if frame < 0 || frame as u64 >= total {
        return -1;
    }

    let abs16 = |v: i16| -> i64 { i64::from(i32::from(v).wrapping_abs() as i16) };
    if !right {
        return stream.sample(frame as u64, 0).map(abs16).unwrap_or(-1);
    }
    if meta.channels == 1 {
        return -1;
    }
    if meta.bits == 8 {
        return stream.sample(frame as u64, 1).map(abs16).unwrap_or(-1);
    }

    let next = frame as u64 + 1;
    if next >= total {
        return -1;
    }
    stream.sample(next, 0).map(abs16).unwrap_or(-1)
}
