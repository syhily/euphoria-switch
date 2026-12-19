use crate::error;
use crate::error::code;
use crate::state::Fade;
use crate::state::PlayState;
use crate::state::SoundState;
use crate::state::display;
use crate::state::layer::Layer;
use crate::state::layer::start_play;
use crate::state::layer::stop_play;
use crate::state::load_file::LoadOutcome;
use crate::state::prefetch_stream;
use crate::state::reset_for_load;

#[derive(Clone, Debug, Default)]
pub struct SoundCommand {
    pub id: Vec<u8>,

    pub file: Option<Vec<u8>>,

    pub file_present: bool,
    pub e: Option<i64>,
    pub play: Option<i64>,
    pub pause: Option<i64>,
    pub fade: Option<i64>,
    pub start: Option<i64>,
    pub restart: Option<i64>,
    pub end: Option<i64>,
    pub loop_: Option<i64>,
    pub volume: Option<i64>,
    pub pan: Option<i64>,
    pub pitch: Option<i64>,
}

impl SoundState {
    pub fn apply_sound(&mut self, cmd: &SoundCommand) {
        let Some(norm) = crate::path::normalize(&cmd.id) else {
            self.report(error::recoverable(
                code::LAYER_INVALID_ID,
                format!(
                    "SOUND[ID] contains spaces and path characters: official normalization returns -1; the whole command is not applied ({})",
                    display(&cmd.id)
                ),
            ));
            return;
        };
        let key = norm.key;

        let file_present = cmd.file_present || cmd.file.is_some();

        let mut layer = match self.layers.remove(&key) {
            Some(layer) => layer,
            None => {
                let create = match (file_present, norm.trailing_slash) {
                    (true, false) => Some(false),
                    (false, true) => Some(true),
                    (true, true) => {
                        self.report(error::recoverable(
                            code::LAYER_INVALID_ID,
                            format!(
                                "SOUND[ID] ends with `/` and carries FILE: official returns an error (0x18bac); the command is not applied ({})",
                                display(&cmd.id)
                            ),
                        ));
                        return;
                    }
                    (false, false) => None,
                };
                let Some(container) = create else {
                    return;
                };
                if !self.parent_exists(&key) {
                    self.report(error::recoverable(
                        code::LAYER_MISSING,
                        format!(
                            "SOUND[ID]'s parent layer does not exist: official does not create intermediate nodes (0x18786); the command is not applied ({})",
                            display(&cmd.id)
                        ),
                    ));
                    return;
                }
                if container { Layer::container() } else { Layer::new() }
            }
        };

        let same_file_reuse = cmd.file.as_ref().is_some_and(|file| {
            layer.file_arg == *file
                && !layer.resolved.is_empty()
                && layer.meta.is_some()
                && layer.stream.borrow().is_some()
        });
        if let Some(file) = &cmd.file {
            if same_file_reuse {
                reset_for_load(&mut layer);
            } else if self.load_file(&mut layer, file) == LoadOutcome::NotFound {
                self.layers.insert(key, layer);
                return;
            }
        }

        if let Some(e) = cmd.e {
            layer.enabled = e != 0;
        }

        if let Some(v) = cmd.volume {
            if !(0..=256).contains(&v) {
                self.report(error::recoverable(
                    code::ARG_RANGE,
                    format!("SOUND[VOLUME={v}] out of range (0..256); clamped per engine semantics"),
                ));
            }
            let target = v.clamp(0, 256);
            layer.volume_target = target;
            if cmd.play.is_some() {
                layer.fade_ms = cmd.fade.unwrap_or(0).max(0);
            } else {
                layer.volume_current = target;
                if layer.state == PlayState::Playing {
                    layer.state = PlayState::Steady;
                    layer.fade = Fade::none();
                } else if layer.state != PlayState::FadingOut {
                    layer.fade = Fade::none();
                }
            }
        }

        if let Some(p) = cmd.pan {
            if !(0..=512).contains(&p) {
                self.report(error::recoverable(
                    code::ARG_RANGE,
                    format!("SOUND[PAN={p}] out of range (0..512); the engine restores the default 256"),
                ));
                layer.pan = 256;
            } else {
                layer.pan = p;
            }
        }
        if let Some(p) = cmd.pitch {
            if !(0..=512).contains(&p) {
                self.report(error::recoverable(
                    code::ARG_RANGE,
                    format!("SOUND[PITCH={p}] out of range (0..512); the engine restores the default 256"),
                ));
                layer.pitch = 256;
            } else {
                layer.pitch = p;
            }
        }

        if let Some(l) = cmd.loop_ {
            if l < 0 {
                self.report(error::recoverable(
                    code::ARG_RANGE,
                    format!("SOUND[LOOP={l}] < 0; not evidenced; treated as 0 (infinite)"),
                ));
                layer.loop_setting = 0;
            } else {
                layer.loop_setting = l;
            }
            layer.loop_count = 0;
        }

        if let Some(s) = cmd.start {
            layer.start_ms = normalize_start(s, layer.total_ms);
        }
        if let Some(r) = cmd.restart {
            layer.restart_ms = normalize_start(r, layer.total_ms);
        }
        if let Some(e) = cmd.end {
            layer.end_ms = if e > layer.total_ms { layer.total_ms } else { e };
        }

        if let Some(play) = cmd.play {
            let fade = cmd.fade.unwrap_or(0).max(0);
            layer.fade_ms = fade;
            if play != 0 {
                start_play(&mut layer, fade);
            } else {
                stop_play(&mut layer, fade);
            }
        }

        if let Some(p) = cmd.pause {
            layer.paused = p != 0;
        }

        if cmd.file.is_some() && cmd.play.is_none() && layer.stream.borrow().is_some() {
            layer.state = PlayState::Loaded;
        }
        let should_prefetch = layer.state.audible() && !layer.paused;
        let position = layer.position_ms;

        if should_prefetch && !self.async_decode {
            self.tick_decode_us = self.tick_decode_us.saturating_add(prefetch_stream(&layer, position));
        }
        self.layers.insert(key, layer);
    }
}

fn normalize_start(value: i64, total_ms: i64) -> i64 {
    if value < 0 {
        value
    } else if value >= total_ms {
        0
    } else {
        value
    }
}
