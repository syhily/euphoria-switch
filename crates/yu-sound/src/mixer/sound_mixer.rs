use std::sync::Arc;
use std::sync::Mutex;

use crate::state::SoundState;
use crate::stream::LEAD_MS;
use crate::stream::Stream;

#[derive(Default)]
pub struct SoundMixer {
    plan: Vec<DecodeItem>,
}

struct DecodeItem {
    stream: Arc<Mutex<Stream>>,
    playhead_ms: i64,
    pending_seek_ms: Option<i64>,
}

impl SoundMixer {
    pub fn render_and_advance(&mut self, state: &Mutex<SoundState>, out: &mut [f32], out_rate: u32, channels: usize) {
        let frames = out.len().checked_div(channels);
        let budget_ms = frames.map_or(0, |frames| (frames as i64 * 2000) / i64::from(out_rate.max(1)));
        {
            let state = SoundState::lock(state);
            state.decode_plan(&mut self.plan);
        }
        for item in &self.plan {
            decode_item(item, budget_ms);
        }
        let mut state = SoundState::lock(state);
        state.render_with(out, out_rate, channels);
        state.finish_decode_plan(&self.plan);
        if let Some(frames) = frames {
            state.advance_samples(frames, out_rate);
        }
        state.drain_stream_errors();
    }
}

impl SoundState {
    fn decode_plan(&self, plan: &mut Vec<DecodeItem>) {
        plan.clear();
        for (id, layer) in self.layers_iter() {
            if !layer.state.audible() || layer.paused || self.effective_for_key(id) == 0 {
                continue;
            }
            let Some(stream) = layer.stream.as_ref() else {
                continue;
            };
            plan.push(DecodeItem {
                stream: Arc::clone(stream),
                playhead_ms: layer.position_ms,
                pending_seek_ms: layer.pending_seek_ms,
            });
        }
    }

    fn finish_decode_plan(&mut self, plan: &[DecodeItem]) {
        for layer in self.layers.values_mut() {
            let Some(stream) = layer.stream.as_ref() else {
                continue;
            };
            if let Some(item) = plan.iter().find(|item| Arc::ptr_eq(&item.stream, stream))
                && layer.pending_seek_ms == item.pending_seek_ms
            {
                layer.pending_seek_ms = None;
            }
        }
    }
}

fn decode_item(item: &DecodeItem, budget_ms: i64) {
    let mut stream = Stream::lock(&item.stream);
    if let Some(ms) = item.pending_seek_ms {
        stream.request_seek_ms(ms);
    }
    let rate = i64::from(stream.sample_rate());
    if rate == 0 {
        return;
    }
    let playhead_frame = stream.frame_at(item.playhead_ms);
    let have_ms = stream.window_end().saturating_sub(playhead_frame) as i64 * 1000 / rate;
    let lead_ms = LEAD_MS.min(have_ms + budget_ms);
    stream.prefetch(item.playhead_ms, lead_ms);
}
