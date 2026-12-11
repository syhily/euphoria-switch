use crate::mixer::volume_gain;

const RING_SAMPLES: usize = 1 << 20;
const RING_MASK: usize = RING_SAMPLES - 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MovieAudioStats {
    pub pushed_frames: u64,
    pub played_frames: u64,
    pub dropped_frames: u64,
    pub underrun_frames: u64,
}

pub struct MovieAudio {
    ring: Vec<i16>,
   
    read: usize,
   
    len: usize,
   
    rate: u32,
   
   
   
   
   
    out_rate: u32,
   
    channels: u16,
   
    volume: i64,
   
    playing: bool,
   
    phase: f64,
   
   
   
   
   
    end_pts: Option<f64>,
    stats: MovieAudioStats,
}

impl Default for MovieAudio {
    fn default() -> Self {
        Self::new()
    }
}

impl MovieAudio {
    #[must_use]
    pub fn new() -> Self {
        Self {
            ring: Vec::new(),
            read: 0,
            len: 0,
            rate: 0,
            out_rate: 0,
            channels: 2,
            volume: 256,
            playing: false,
            phase: 0.0,
            end_pts: None,
            stats: MovieAudioStats::default(),
        }
    }

   
    pub fn clear(&mut self) {
        self.read = 0;
        self.len = 0;
        self.rate = 0;
        self.out_rate = 0;
        self.channels = 2;
        self.phase = 0.0;
        self.end_pts = None;
    }

    pub fn set_volume(&mut self, volume: i64) {
        self.volume = volume;
    }

    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
    }

   
    pub fn push(&mut self, sample_rate: u32, channels: u16, samples: &[i16]) {
        self.push_with_pts(sample_rate, channels, samples, None);
    }

   
    pub fn push_with_pts(
        &mut self,
        sample_rate: u32,
        channels: u16,
        samples: &[i16],
        end_pts: Option<f64>,
    ) {
        if sample_rate == 0 || channels == 0 || samples.is_empty() {
            return;
        }
        if self.rate != sample_rate || self.channels != channels {
            self.clear();
            self.rate = sample_rate;
            self.channels = channels;
        }
        if self.ring.is_empty() {
           
            self.ring = vec![0i16; RING_SAMPLES];
        }
        let src_ch = usize::from(channels);
        let frames = samples.len() / src_ch;
        let cap_frames = RING_SAMPLES / 2;
       
       
        let skip = frames.saturating_sub(cap_frames);
        let frames = frames - skip;
        if self.len + frames > cap_frames {
            let drop = self.len + frames - cap_frames;
            self.read = (self.read + drop * 2) & RING_MASK;
            self.len -= drop;
            self.stats.dropped_frames += drop as u64;
        }
        if skip > 0 {
            self.stats.dropped_frames += skip as u64;
        }
        for i in skip..skip + frames {
            let (l, r) = if src_ch == 1 {
                let v = samples[i];
                (v, v)
            } else {
                let base = i * src_ch;
                (samples[base], samples[base + 1])
            };
            let at = (self.read + self.len * 2) & RING_MASK;
            self.ring[at] = l;
            self.ring[at + 1] = r;
            self.len += 1;
        }
        self.end_pts = end_pts;
        self.stats.pushed_frames += frames as u64;
    }

   
   
   
   
    pub fn render(&mut self, out: &mut [f32], out_rate: u32, channels: usize) {
       
       
       
       
       
       
        if out_rate != 0 {
            self.out_rate = out_rate;
        }
        if out_rate == 0 || channels == 0 || self.rate == 0 || !self.playing {
            return;
        }
        let out_frames = out.len() / channels;
        if out_frames == 0 {
            return;
        }
        let gain = volume_gain(self.volume);
        let ratio = f64::from(self.rate) / f64::from(out_rate);
        let cap_frames = RING_SAMPLES / 2;
        let mut produced = 0usize;
       
       
       
       
        const I16_SCALE: f32 = 1.0 / 32768.0;
        while produced < out_frames {
            if self.len == 0 {
                self.stats.underrun_frames += (out_frames - produced) as u64;
                break;
            }
            let a = self.read & RING_MASK;
            let (l0, r0) = (
                self.ring[a] as f32 * I16_SCALE,
                self.ring[a + 1] as f32 * I16_SCALE,
            );
           
            let (l1, r1) = if self.len >= 2 {
                let b = (self.read + 2) & RING_MASK;
                (
                    self.ring[b] as f32 * I16_SCALE,
                    self.ring[b + 1] as f32 * I16_SCALE,
                )
            } else {
                (l0, r0)
            };
            let t = self.phase as f32;
            let l = l0 + (l1 - l0) * t;
            let r = r0 + (r1 - r0) * t;
            if channels == 1 {
                out[produced] += (l + r) * 0.5 * gain;
            } else {
                let base = produced * channels;
                out[base] += l * gain;
                out[base + 1] += r * gain;
            }
            produced += 1;
            self.phase += ratio;
            while self.phase >= 1.0 {
                self.read = (self.read + 2) & RING_MASK;
                self.len -= 1;
                self.phase -= 1.0;
                if self.len == 0 {
                    break;
                }
            }
            if self.phase >= 1.0 {
               
                self.phase = 0.0;
                if produced < out_frames {
                    self.stats.underrun_frames += (out_frames - produced) as u64;
                }
                break;
            }
            debug_assert!(self.len <= cap_frames);
        }
        self.stats.played_frames += produced as u64;
    }

    #[must_use]
    pub fn stats(&self) -> MovieAudioStats {
        self.stats
    }

    #[must_use]
    pub fn queued_frames(&self) -> usize {
        self.len
    }

   
   
    #[must_use]
    pub fn free_frames(&self) -> usize {
        (RING_SAMPLES / 2).saturating_sub(self.len)
    }

   
   
   
   
    #[must_use]
    pub fn audible_pts(&self) -> Option<f64> {
        let end = self.end_pts?;
        if !end.is_finite() || self.rate == 0 {
           
            return None;
        }
        Some(end - self.len as f64 / f64::from(self.rate))
    }

    #[must_use]
    pub fn rate(&self) -> u32 {
        self.rate
    }

   
    #[must_use]
    pub fn out_rate(&self) -> u32 {
        self.out_rate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_rate_passthrough_and_volume_curve() {
        let mut m = MovieAudio::new();
        m.set_playing(true);
        m.set_volume(256);
       
        let mut pcm = Vec::with_capacity(960);
        for _ in 0..480 {
            pcm.push(1000);
            pcm.push(-1000);
        }
        m.push(48_000, 2, &pcm);
        let mut out = vec![0.0f32; 960];
        m.render(&mut out, 48_000, 2);
        let g = volume_gain(256) / 32768.0;
        assert!((out[0] - 1000.0 * g).abs() < 0.001);
        assert!((out[1] + 1000.0 * g).abs() < 0.001);
        assert_eq!(m.stats().played_frames, 480);
        assert_eq!(m.queued_frames(), 0);
    }

    #[test]
    fn volume_zero_consumes_silently() {
        let mut m = MovieAudio::new();
        m.set_playing(true);
        m.set_volume(0);
        m.push(48_000, 2, &[1234i16; 960]);
        let mut out = vec![0.0f32; 960];
        m.render(&mut out, 48_000, 2);
        assert!(out.iter().all(|v| *v == 0.0));
        assert_eq!(m.queued_frames(), 0, "muted output must still be consumed to avoid lag after unmute");
    }

    #[test]
    fn resample_half_rate_consumes_half_source() {
        let mut m = MovieAudio::new();
        m.set_playing(true);
        m.set_volume(256);
       
        let mut pcm = Vec::with_capacity(2 * 2000);
        for i in 0..2000 {
            let v = i as i16;
            pcm.push(v);
            pcm.push(v);
        }
        m.push(48_000, 2, &pcm);
        let mut out = vec![0.0f32; 480 * 2];
        m.render(&mut out, 24_000, 2);
        assert_eq!(m.stats().played_frames, 480);
        assert_eq!(m.queued_frames(), 2000 - 960);
    }

    #[test]
    fn mono_downmix_and_underrun_silence() {
        let mut m = MovieAudio::new();
        m.set_playing(true);
        m.set_volume(256);
        m.push(48_000, 2, &[1000i16; 2]);

        let mut out = vec![0.0f32; 2];
        m.render(&mut out, 48_000, 1);
        let g = volume_gain(256) / 32768.0;
        assert!((out[0] - 1000.0 * g).abs() < 0.001);
        assert_eq!(out[1], 0.0, "underrun on frame 2 stays silent");
        assert!(m.stats().underrun_frames > 0);
    }

    #[test]
    fn clear_drops_queue_and_format() {
        let mut m = MovieAudio::new();
        m.push(48_000, 2, &[100i16; 96]);
        assert_eq!(m.queued_frames(), 48);
        m.clear();
        assert_eq!(m.queued_frames(), 0);
        assert_eq!(m.rate(), 0);
    }

   
   
   
   
   
   
    #[test]
    fn out_rate_recorded_before_any_push() {
        let mut m = MovieAudio::new();
        assert_eq!(m.out_rate(), 0, "initially unknown");
       
        let mut out = [0.0f32; 32];
        m.render(&mut out, 48_000, 2);
        assert_eq!(m.out_rate(), 48_000, "the device rate is independent of the movie; record it first");
        assert_eq!(m.rate(), 0, "source rate still unknown");

       
        m.render(&mut out, 44_100, 2);
        assert_eq!(m.out_rate(), 44_100, "路由变化后设备率要更新");
    }

   
    #[test]
    fn out_rate_pairs_with_source_rate() {
        let mut m = MovieAudio::new();
        m.set_playing(true);
        let mut pcm = Vec::new();
        for _ in 0..480 {
            pcm.push(1000i16);
            pcm.push(-1000i16);
        }
        m.push(48_000, 2, &pcm);
        let mut out = vec![0.0f32; 960];
        m.render(&mut out, 44_100, 2);
        let (src, device) = (m.rate(), m.out_rate());
        assert_eq!((src, device), (48_000, 44_100), "两端都要可读");
        assert_ne!(src, device, "不等即在重采样(issue #5 头号嫌疑)");
    }
}
