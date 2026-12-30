mod sound_mixer;

use std::sync::atomic::AtomicU64;

pub use sound_mixer::SoundMixer;

use crate::state::Layer;
use crate::state::SoundState;
use crate::stream::Stream;

const PAN_FULL: i64 = 10_000;

pub fn pan_hundredths_db(pan: i64) -> i64 {
    if !(0..=512).contains(&pan) {
        return 0;
    }
    let gauge = if pan <= 256 { pan } else { 512 - pan };
    if gauge <= 0 {
        return if pan > 256 { PAN_FULL } else { -PAN_FULL };
    }
    let db = ((gauge as f64 / 256.0).log10() * 4000.0).round() as i64;
    let db = db.clamp(-PAN_FULL, 0);
    if pan > 256 { -db } else { db }
}

pub fn pan_gains(pan: i64) -> (f32, f32) {
    let db = pan_hundredths_db(pan) as f64 / 100.0;
    let left = if db < 0.0 { 10f64.powf(db / 20.0) } else { 1.0 };
    let right = if db > 0.0 { 10f64.powf(-db / 20.0) } else { 1.0 };
    (left as f32, right as f32)
}

pub fn volume_gain(volume: i64) -> f32 {
    let v = (volume.clamp(0, 256) as f32) / 256.0;
    v * v
}

impl SoundState {
    pub(crate) fn render_with(&self, out: &mut [f32], out_rate: u32, channels: usize) {
        for v in out.iter_mut() {
            *v = 0.0;
        }
        if out_rate == 0 || channels == 0 {
            return;
        }
        let frames = out.len() / channels;
        for (id, layer) in self.layers_iter() {
            if !layer.state().audible() || layer.paused() {
                continue;
            }
            if layer.is_container() && !layer.has_stream() {
                continue;
            }

            let gain = volume_gain(self.effective_for_key(id));
            mix_layer(MixLayerInput {
                layer,
                gain,
                out,
                frames,
                out_rate,
                channels,
                rt_silence: &self.rt_silence_samples,
            });
        }

        self.movie.borrow_mut().render(out, out_rate, channels);

        let mut clipped = 0u64;
        for v in out.iter_mut() {
            if *v > 1.0 || *v < -1.0 {
                clipped += 1;
            }
            *v = v.clamp(-1.0, 1.0);
        }
        if clipped > 0 {
            self.clipped_samples
                .fetch_add(clipped, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

fn note_rt_silence(counter: &AtomicU64, frames: usize, channels: usize) {
    counter.fetch_add(
        frames.saturating_mul(channels) as u64,
        std::sync::atomic::Ordering::Relaxed,
    );
}

struct MixLayerInput<'a> {
    layer: &'a Layer,
    gain: f32,
    out: &'a mut [f32],
    frames: usize,
    out_rate: u32,
    channels: usize,
    rt_silence: &'a AtomicU64,
}

fn mix_layer(input: MixLayerInput<'_>) {
    let MixLayerInput {
        layer,
        gain,
        out,
        frames,
        out_rate,
        channels,
        rt_silence,
    } = input;
    if !layer.state().audible() || layer.paused() {
        return;
    }
    if gain == 0.0 {
        return;
    }
    let (left_gain, right_gain) = pan_gains(layer.pan());

    let pitch = (layer.pitch().clamp(0, 512) + 256) as f64 / 512.0;

    let Some(shared) = layer.stream.as_ref() else { return };
    let mut guard = Stream::lock(shared);
    let stream = &mut *guard;
    let src_rate = stream.sample_rate();
    let src_channels = usize::from(stream.channels());
    let total = stream.total_frames();
    if src_rate == 0 || src_channels == 0 || total == 0 {
        return;
    }
    let end_ms = layer.end_ms().max(0) as f64;
    let mut pos_ms = layer.playhead_ms();
    let step_ms = 1000.0 / out_rate as f64;

    let silent_frames = if layer.delay_ms() > 0.0 {
        ((layer.delay_ms() * f64::from(out_rate) / 1000.0).floor() as usize).min(frames)
    } else {
        0
    };

    if silent_frames < frames {
        if stream.seek_pending() {
            note_rt_silence(rt_silence, frames - silent_frames, channels);
            return;
        }
        let sounded = frames - silent_frames;
        let last_pos_ms = pos_ms + step_ms * pitch * sounded as f64;
        let need_frame = (last_pos_ms.max(0.0) * src_rate as f64 / 1000.0).ceil() as u64 + 2;
        if need_frame < total && !stream.covers(need_frame) {
            note_rt_silence(rt_silence, sounded, channels);
            return;
        }
    }

    for f in 0..frames {
        if f < silent_frames {
            continue;
        }

        if end_ms > 0.0 && pos_ms >= end_ms {
            break;
        }
        let src_pos = pos_ms * src_rate as f64 / 1000.0;
        if src_pos >= total as f64 {
            break;
        }
        let i0 = src_pos.floor() as u64;
        let frac = (src_pos - i0 as f64) as f32;
        let i1 = (i0 + 1).min(total - 1);

        if let Some((l0, l1)) = stream.peek_pair(i0, i1) {
            let o = f * channels;
            if channels == 1 {
                out[o] += lerp(l0, l1, frac) * gain;
            } else {
                let (r0, r1) = if src_channels >= 2 {
                    match stream.peek_pair_ch(i0, i1, 1) {
                        Some(pair) => pair,
                        None => (l0, l1),
                    }
                } else {
                    (l0, l1)
                };
                out[o] += lerp(l0, l1, frac) * gain * left_gain;
                out[o + 1] += lerp(r0, r1, frac) * gain * right_gain;
            }
        } else {
            note_rt_silence(rt_silence, 1, channels);
            pos_ms += step_ms * pitch;
            continue;
        }
        pos_ms += step_ms * pitch;
    }

    let keep_from = (pos_ms.max(0.0) * src_rate as f64 / 1000.0).floor() as u64;
    let safety_margin = (src_rate as u64) / 4;

    stream.discard_before(keep_from.saturating_sub(safety_margin));
}

fn lerp(a: i16, b: i16, frac: f32) -> f32 {
    let a = a as f32 / 32768.0;
    let b = b as f32 / 32768.0;
    a * (1.0 - frac) + b * frac
}
