use std::io::Cursor;

use yu_diag::Diag;

use crate::decode::Codec;
use crate::decode::Pcm;
use crate::decode::display;
use crate::error;
use crate::error::code;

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
                ));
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
