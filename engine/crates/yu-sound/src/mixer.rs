use crate::state::{Layer, SoundState};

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
    if pan > 256 {
        -db
    } else {
        db
    }
}

pub fn pan_gains(pan: i64) -> (f32, f32) {
    let db = pan_hundredths_db(pan) as f64 / 100.0;
    let left = if db < 0.0 { 10f64.powf(db / 20.0) } else { 1.0 };
    let right = if db > 0.0 {
        10f64.powf(-db / 20.0)
    } else {
        1.0
    };
    (left as f32, right as f32)
}

pub fn volume_gain(volume: i64) -> f32 {
    let v = (volume.clamp(0, 256) as f32) / 256.0;
    v * v
}

impl SoundState {
    pub fn render(&self, out: &mut [f32], out_rate: u32, channels: usize) {
        self.render_with(out, out_rate, channels, true)
    }

    pub fn render_with(&self, out: &mut [f32], out_rate: u32, channels: usize, allow_decode: bool) {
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
            mix_layer(
                layer,
                gain,
                out,
                frames,
                out_rate,
                channels,
                allow_decode,
                &self.rt_silence_samples,
            );
        }

        self.movie.borrow_mut().render(out, out_rate, channels);

        if self
            .capture_active
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            if let Ok(mut slot) = self.debug_capture.lock() {
                if let Some(buffer) = slot.as_mut() {
                    buffer.extend_from_slice(out);
                }
            }
        }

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

fn note_rt_silence(counter: &std::sync::atomic::AtomicU64, frames: usize, channels: usize) {
    counter.fetch_add(
        frames.saturating_mul(channels) as u64,
        std::sync::atomic::Ordering::Relaxed,
    );
}

fn mix_layer(
    layer: &Layer,
    gain: f32,
    out: &mut [f32],
    frames: usize,
    out_rate: u32,
    channels: usize,
    allow_decode: bool,
    rt_silence: &std::sync::atomic::AtomicU64,
) {
    if !layer.state().audible() || layer.paused() {
        return;
    }
    if gain == 0.0 {
        return;
    }
    let (left_gain, right_gain) = pan_gains(layer.pan());

    let pitch = (layer.pitch().clamp(0, 512) + 256) as f64 / 512.0;

    let mut guard = layer.stream_mut();
    let Some(stream) = guard.as_mut() else { return };
    let src_rate = stream.sample_rate();
    let src_channels = usize::from(stream.channels());
    let total = stream.total_frames();
    if src_rate == 0 || src_channels == 0 || total == 0 {
        return;
    }
    let end_ms = layer.end_ms().max(0) as f64;
    let restart_ms = layer.restart_ms().max(0) as f64;
    let mut pos_ms = layer.playhead_ms();
    let step_ms = 1000.0 / out_rate as f64;

    let silent_frames = if layer.delay_ms() > 0.0 {
        ((layer.delay_ms() * f64::from(out_rate) / 1000.0).floor() as usize).min(frames)
    } else {
        0
    };

    if !allow_decode && silent_frames < frames {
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
            if allow_decode {
                pos_ms = restart_ms;
                stream.request_seek_ms(restart_ms as i64);
            } else {
                break;
            }
        }
        let src_pos = pos_ms * src_rate as f64 / 1000.0;
        if src_pos >= total as f64 {
            break;
        }
        let i0 = src_pos.floor() as u64;
        let frac = (src_pos - i0 as f64) as f32;
        let i1 = (i0 + 1).min(total - 1);

        let (l0, l1) = if allow_decode {
            match (stream.sample(i0, 0), stream.sample(i1, 0)) {
                (Some(a), Some(b)) => (a, b),
                _ => {
                    pos_ms += step_ms * pitch;
                    continue;
                }
            }
        } else {
            match (stream.peek(i0, 0), stream.peek(i1, 0)) {
                (Some(a), Some(b)) => (a, b),
                _ => {
                    note_rt_silence(rt_silence, 1, channels);
                    pos_ms += step_ms * pitch;
                    continue;
                }
            }
        };
        let o = f * channels;
        if channels == 1 {
            let s = lerp(l0, l1, frac);
            out[o] += s * gain;
        } else {
            let l = lerp(l0, l1, frac);
            let r = if src_channels >= 2 {
                match (stream.peek(i0, 1), stream.peek(i1, 1)) {
                    (Some(r0), Some(r1)) => lerp(r0, r1, frac),
                    _ => l,
                }
            } else {
                l
            };
            out[o] += l * gain * left_gain;
            out[o + 1] += r * gain * right_gain;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_evidence::{get, rows};

    /// `reverse/evidence/p2_system_media_vectors.json` `sound_and_movie_volume_pan` (real
    /// `BASS_SetConfig`/`BASS_ChannelSetAttribute` captures): every probed PAN and VOLUME value
    /// with the hundredth-dB the engine passed.
    #[test]
    fn pan_out_of_range_resets_to_center_per_0474() {
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p2_system_media_vectors.flat.tsv"
        ));
        let mut checked = 0;
        for (path, _) in &evidence {
            let Some(rest) = path.strip_prefix("sound_and_movie_volume_pan.pan_db_hundredths.")
            else {
                continue;
            };
            let pan: i64 = rest.parse().expect("pan value");
            let want: i64 = get(&evidence, path).parse().expect("dB hundredths");
            assert_eq!(pan_hundredths_db(pan), want, "PAN={pan}");
            checked += 1;
        }
        assert_eq!(checked, 9);
    }

    /// `p2_system_media_vectors_game.json` against the SDK run: SOUND/MOVIE volume & pan, FPS,
    /// INPUT, MOUSE, MOVIEINFO, YMVINFO, TASKINFO and FILEINFO are identical on the game build
    /// (its VFS lookup is a status-code API taking the raw path in ECX — the probe models that;
    /// every twin is the address check's handler-table entry).
    #[test]
    fn system_media_vectors_are_identical_on_the_game_build() {
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p2_system_media_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p2_system_media_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p2_system_media_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "9");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        for (twin, cmd) in [
            ("system", "23"),
            ("systeminfo", "35"),
            ("mouse", "55"),
            ("movie", "58"),
            ("task", "79"),
            ("ymv", "93"),
            ("fileinfo", "16"),
            ("system_display", "76"),
            ("task_cmd", "77"),
        ] {
            assert_eq!(
                get(&diff, &format!("twins.{twin}")),
                get(&check, &format!("handlers.{cmd}.game"))
            );
        }
        for twin in ["sound_volume", "movie_volume", "sound_pan", "path_resolver"] {
            assert_eq!(
                get(&diff, &format!("twins.{twin}")),
                get(&check, &format!("paired.{twin}.game"))
            );
        }
        assert_eq!(
            get(&diff, "twins.vfs_lookup"),
            get(&check, "derived.vfs_lookup.game")
        );
    }
}
