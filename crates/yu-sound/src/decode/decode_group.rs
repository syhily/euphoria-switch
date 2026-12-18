use super::*;

pub fn decode(name: &[u8], bytes: &[u8]) -> Result<Pcm, Diag> {
    if bytes.len() >= 4 && &bytes[0..4] == b"OggS" {
        return decode_ogg(name, bytes);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return decode_wav(name, bytes);
    }
    Err(error::recoverable(
        code::DECODE_FAILED,
        format!(
            "unrecognized audio container ({} bytes; only OGG/RIFF WAVE are evidenced)",
            bytes.len()
        ),
    ))
}

pub(super) fn decode_ogg(name: &[u8], bytes: &[u8]) -> Result<Pcm, Diag> {
    if crate::meta::ogg_is_opus(bytes) {
        return decode_opus(name, bytes);
    }
    let mut reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(bytes)).map_err(|e| {
        error::recoverable(
            code::DECODE_FAILED,
            format!("OGG header parse failed ({}): {e}", display(name)),
        )
    })?;
    let channels = u16::from(reader.ident_hdr.audio_channels);
    let sample_rate = reader.ident_hdr.audio_sample_rate;
    let mut samples = Vec::new();
    loop {
        match reader.read_dec_packet_itl() {
            Ok(Some(packet)) => samples.extend_from_slice(&packet),
            Ok(None) => break,
            Err(e) => {
                return Err(error::recoverable(
                    code::DECODE_FAILED,
                    format!("OGG decode failed ({}): {e}", display(name)),
                ))
            }
        }
    }
    if channels == 0 || sample_rate == 0 {
        return Err(error::fatal(
            code::DECODE_FAILED,
            format!(
                "invalid OGG header ({}): channels={channels} rate={sample_rate}",
                display(name)
            ),
        ));
    }
    Ok(Pcm {
        samples,
        channels,

        bits: 16,
        sample_rate,
        codec: Codec::Ogg,
    })
}

pub(super) fn decode_opus(name: &[u8], bytes: &[u8]) -> Result<Pcm, Diag> {
    let mut reader = opus_pure::OggOpusReader::new(Cursor::new(bytes)).map_err(|e| {
        error::recoverable(
            code::DECODE_FAILED,
            format!("Ogg Opus header parse failed ({}): {e}", display(name)),
        )
    })?;
    let head = reader.head().clone();
    let channels = usize::from(head.channel_count);
    if channels == 0 {
        return Err(error::fatal(
            code::DECODE_FAILED,
            format!("invalid Ogg Opus header ({}): channels=0", display(name)),
        ));
    }
    let mut decoder = head.decoder(48_000).map_err(|e| {
        error::recoverable(
            code::DECODE_FAILED,
            format!("Ogg Opus decoder init failed ({}): {e}", display(name)),
        )
    })?;
    let mut trim = opus_pure::Trim::new(&head, 48_000, channels).map_err(|e| {
        error::recoverable(
            code::DECODE_FAILED,
            format!("Ogg Opus pre-skip parse failed ({}): {e}", display(name)),
        )
    })?;
    let mut packet = opus_pure::OggPacket::new(Vec::new(), -1, false);
    let mut block = vec![0i16; opus_pure::MAX_PACKET_SAMPLES * channels];
    let mut samples: Vec<i16> = Vec::new();
    loop {
        match reader.read_packet_into(&mut packet) {
            Ok(false) => break,
            Ok(true) => {
                let n = decoder
                    .decode_s16(&packet.data, opus_pure::MAX_PACKET_SAMPLES, &mut block)
                    .map_err(|e| {
                        error::recoverable(
                            code::DECODE_FAILED,
                            format!("Ogg Opus decode failed ({}): {e}", display(name)),
                        )
                    })?;
                let audio = trim.keep(&packet, &block[..n * channels]);
                samples.extend_from_slice(audio);
            }
            Err(e) => {
                return Err(error::recoverable(
                    code::DECODE_FAILED,
                    format!("Ogg Opus packet read failed ({}): {e}", display(name)),
                ))
            }
        }
    }
    Ok(Pcm {
        samples,
        channels: channels as u16,
        bits: 16,

        sample_rate: 48_000,

        codec: Codec::Ogg,
    })
}

pub(super) fn decode_wav(name: &[u8], bytes: &[u8]) -> Result<Pcm, Diag> {
    match wav_chunk(bytes, b"fmt ") {
        Some((off, len)) if len >= 2 => {
            let tag = u16::from_le_bytes([bytes[off], bytes[off + 1]]);
            if tag == 1 {
                decode_wav_pcm(name, bytes)
            } else {
                let (data_off, data_len) = wav_chunk(bytes, b"data").ok_or_else(|| {
                    error::recoverable(
                        code::DECODE_FAILED,
                        format!(
                            "WAVE missing data chunk ({}); official -0x2760 fails the same way",
                            display(name)
                        ),
                    )
                })?;
                crate::acm::decode_acm_wave(
                    name,
                    &bytes[off..off + len],
                    &bytes[data_off..data_off + data_len],
                )
            }
        }

        _ => decode_wav_pcm(name, bytes),
    }
}

pub(super) fn decode_wav_pcm(name: &[u8], bytes: &[u8]) -> Result<Pcm, Diag> {
    let mut reader = match hound::WavReader::new(Cursor::new(bytes)) {
        Ok(reader) => reader,

        Err(hound::Error::Unsupported) => {
            return Err(error::recoverable(
                code::DECODE_FAILED,
                format!("unsupported WAVE encoding ({})", display(name)),
            ));
        }
        Err(e) => {
            return Err(error::recoverable(
                code::DECODE_FAILED,
                format!("WAVE header parse failed ({}): {e}", display(name)),
            ));
        }
    };

    let spec = reader.spec();
    if spec.channels == 0 || spec.sample_rate == 0 {
        return Err(error::fatal(
            code::DECODE_FAILED,
            format!(
                "invalid WAVE header ({}): channels={} rate={}",
                display(name),
                spec.channels,
                spec.sample_rate
            ),
        ));
    }
    let mut samples: Vec<i16> = Vec::new();
    match spec.sample_format {
        hound::SampleFormat::Int => {
            let max = if spec.bits_per_sample >= 32 {
                i32::MAX as f64
            } else {
                ((1i64 << (spec.bits_per_sample.max(1) - 1)) - 1) as f64
            };
            for s in reader.samples::<i32>() {
                let v = s.map_err(|e| {
                    error::recoverable(
                        code::DECODE_FAILED,
                        format!("WAVE sample read failed ({}): {e}", display(name)),
                    )
                })?;
                samples.push(scale_to_i16(f64::from(v) / max));
            }
        }
        hound::SampleFormat::Float => {
            for s in reader.samples::<f32>() {
                let v = s.map_err(|e| {
                    error::recoverable(
                        code::DECODE_FAILED,
                        format!("WAVE sample read failed ({}): {e}", display(name)),
                    )
                })?;
                samples.push(scale_to_i16(f64::from(v)));
            }
        }
    }
    Ok(Pcm {
        samples,
        channels: spec.channels,
        bits: spec.bits_per_sample,
        sample_rate: spec.sample_rate,
        codec: Codec::Wav,
    })
}
