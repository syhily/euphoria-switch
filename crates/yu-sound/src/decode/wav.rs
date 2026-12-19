use std::io::Cursor;

use yu_diag::Diag;

use crate::decode::Codec;
use crate::decode::Pcm;
use crate::decode::display;
use crate::decode::scale_to_i16;
use crate::decode::wav_chunk;
use crate::error;
use crate::error::code;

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
                crate::acm::decode_acm_wave(name, &bytes[off..off + len], &bytes[data_off..data_off + data_len])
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
