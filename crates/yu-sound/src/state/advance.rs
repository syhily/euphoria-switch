use std::collections::BTreeMap;

use crate::error;
use crate::error::code;
use crate::state::Fade;
use crate::state::PlayState;
use crate::state::SoundState;
use crate::state::layer::Layer;
use crate::state::layer::advance_layer;

impl SoundState {
    pub fn set_frame(&mut self, frame: u64) {
        self.frame = frame;
    }

    pub fn effective_for_key(&self, key: &[u8]) -> i64 {
        let mut acc: Option<i64> = None;
        let mut start = 0usize;
        loop {
            let next = key[start..].iter().position(|&b| b == b'/').map(|p| start + p);
            let end = next.unwrap_or(key.len());
            if let Some(layer) = self.layers.get(&key[..end]) {
                let own = if layer.enabled {
                    layer.volume_current.clamp(0, 256)
                } else {
                    0
                };
                acc = Some(match acc {
                    None => own,
                    Some(parent) => (own * parent) >> 8,
                });
            }
            match next {
                Some(pos) => start = pos + 1,
                None => break,
            }
        }
        acc.unwrap_or(0)
    }

    pub fn effective_volume(&self, id: &[u8]) -> i64 {
        match crate::path::normalize(id) {
            Some(n) => self.effective_for_key(&n.key),
            None => 0,
        }
    }

    pub fn apply_soundend(&mut self, id: &[u8]) -> bool {
        let Some(norm) = crate::path::normalize(id) else {
            self.report(error::recoverable(
                code::LAYER_INVALID_ID,
                "SOUNDEND[ID] contains spaces and path characters: official normalization returns -1; the command is not applied".to_string(),
            ));
            return false;
        };

        if !self.layers.contains_key(&norm.key) {
            return false;
        }
        if norm.trailing_slash {
            let mut prefix = norm.key.clone();
            prefix.push(b'/');
            let mut leaves: Vec<Vec<u8>> = self
                .layers
                .iter()
                .filter(|(k, l)| !l.container && k.starts_with(&prefix))
                .map(|(k, _)| k.clone())
                .collect();
            leaves.push(norm.key.clone());
            for key in leaves {
                release_layer(&mut self.layers, &key);
            }
        } else {
            release_layer(&mut self.layers, &norm.key);
        }
        true
    }

    pub(super) fn parent_exists(&self, key: &[u8]) -> bool {
        match key.iter().rposition(|&b| b == b'/') {
            Some(pos) => self.layers.contains_key(&key[..pos]),
            None => true,
        }
    }

    pub fn advance(&mut self, now_ms: u32) {
        let now = i64::from(now_ms);
        if now < self.clock_ms {
            self.clock_ms = now;
            return;
        }
        let delta = now - self.clock_ms;
        self.clock_ms = now;
        if self.external_clock {
            if !self.async_decode {
                self.prefetch_layers();
            }
            self.drain_stream_errors();
            return;
        }
        self.advance_delta(delta);
        if !self.async_decode {
            self.prefetch_layers();
        }
        self.drain_stream_errors();
    }

    pub fn advance_samples(&mut self, frames: usize, out_rate: u32) {
        if frames == 0 || out_rate == 0 {
            return;
        }
        let delta_ms = frames as f64 * 1000.0 / f64::from(out_rate);
        for layer in self.layers.values_mut() {
            advance_layer(layer, delta_ms);
        }
    }

    pub fn render_and_advance(&mut self, out: &mut [f32], out_rate: u32, channels: usize) {
        self.render_with(out, out_rate, channels, self.async_decode);
        if let Some(frames) = out.len().checked_div(channels) {
            self.advance_samples(frames, out_rate);
        }
    }

    pub fn advance_ms(&mut self, delta_ms: u32) {
        self.clock_ms = self.clock_ms.saturating_add(i64::from(delta_ms));
        self.advance_delta(i64::from(delta_ms));
        self.prefetch_layers();
        self.drain_stream_errors();
    }

    pub(super) fn advance_delta(&mut self, delta: i64) {
        if delta <= 0 {
            return;
        }
        for layer in self.layers.values_mut() {
            advance_layer(layer, delta as f64);
        }
    }
}

fn release_layer(layers: &mut BTreeMap<Vec<u8>, Layer>, key: &[u8]) {
    let Some(layer) = layers.get_mut(key) else {
        return;
    };
    if layer.state == PlayState::Stopped {
        return;
    }
    layer.file_arg.clear();
    layer.resolved.clear();
    layer.stream.replace(None);
    layer.start_ms = 0;
    layer.restart_ms = 0;
    layer.fade = Fade::none();
    layer.state = PlayState::Stopped;
}
