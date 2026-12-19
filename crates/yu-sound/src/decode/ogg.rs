use std::io::Cursor;

use yu_diag::Diag;

use crate::decode::Codec;
use crate::decode::Pcm;
use crate::decode::display;
use crate::decode::opus::decode_opus;
use crate::error;
use crate::error::code;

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
                ));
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
