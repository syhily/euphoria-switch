use southstar_codecs::minimp3;

const PUMP_PACKET_LIMIT: u32 = 64;

pub(super) struct Mp3Track {
    stream: Vec<u8>,

    cursor: usize,

    decoder: minimp3::Decoder,

    pcm: [f32; minimp3::MAX_SAMPLES_PER_FRAME],

    rate: u32,

    samples: u64,
}

impl Mp3Track {
    pub(super) fn new(stream: Vec<u8>) -> Self {
        Self {
            stream,
            cursor: 0,
            decoder: minimp3::Decoder::new(),
            pcm: [0.0; minimp3::MAX_SAMPLES_PER_FRAME],
            rate: 0,
            samples: 0,
        }
    }

    pub(super) fn rate(&self) -> u32 {
        self.rate
    }

    pub(super) fn finished(&self) -> bool {
        self.cursor >= self.stream.len()
    }

    pub(super) fn resident_bytes(&self) -> usize {
        self.stream.len()
    }

    pub(super) fn pump(&mut self, until: f64, out: &mut Vec<i16>, time: &mut f64) -> u32 {
        let mut packets = 0u32;
        while *time <= until && self.cursor < self.stream.len() && packets < PUMP_PACKET_LIMIT {
            let (samples, info) = self
                .decoder
                .decode_frame(&self.stream[self.cursor..], Some(&mut self.pcm));
            if info.frame_bytes == 0 {
                break;
            }
            self.cursor += info.frame_bytes;
            if samples == 0 {
                continue;
            }
            self.rate = info.hz;
            self.samples += samples as u64;
            let channels = info.channels as usize;
            push_interleaved(&self.pcm[..samples * channels], channels, out);
            *time = self.samples as f64 / f64::from(self.rate);
            packets += 1;
        }
        packets
    }
}

fn push_interleaved(pcm: &[f32], channels: usize, out: &mut Vec<i16>) {
    for frame in pcm.chunks_exact(channels.max(1)) {
        let left = frame[0];
        let right = frame.get(1).copied().unwrap_or(left);
        out.push((left * 32767.0) as i16);
        out.push((right * 32767.0) as i16);
    }
}
