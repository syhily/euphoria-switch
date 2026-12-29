use yu_format::movie::mpeg::MPEG_AUDIO_LAYER_III;
use yu_format::movie::mpeg::MovieCodec;
use yu_format::movie::mpeg::audio_elementary_stream;
use yu_format::movie::mpeg::audio_stream_layer;
use yu_format::movie::mpeg::is_audio_stream;
use yu_format::movie::mpeg::pes_packets;
use yu_format::movie::mpeg::probe_codec;

const PACK: [u8; 12] = [0x00, 0x00, 0x01, 0xba, 0x21, 0x00, 0x01, 0x00, 0x01, 0x80, 0x05, 0x7d];

const SYSTEM: [u8; 12] = [0x00, 0x00, 0x01, 0xbb, 0x00, 0x06, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00];

const PROGRAM_END: [u8; 4] = [0x00, 0x00, 0x01, 0xb9];

fn padding(len: usize) -> Vec<u8> {
    let mut out = vec![0x00, 0x00, 0x01, 0xbc, (len >> 8) as u8, len as u8];
    out.resize(6 + len, 0);
    out
}

fn pes(id: u8, header: &[u8], payload: &[u8]) -> Vec<u8> {
    let len = header.len() + payload.len();
    let mut out = vec![0x00, 0x00, 0x01, id, (len >> 8) as u8, len as u8];
    out.extend_from_slice(header);
    out.extend_from_slice(payload);
    out
}

fn pts_header() -> Vec<u8> {
    vec![0x21, 0x00, 0x01, 0x00, 0x01]
}

fn stuffing_and_std_header() -> Vec<u8> {
    vec![0xff, 0xff, 0x40, 0x00, 0x0f]
}

fn plain_header() -> Vec<u8> {
    vec![0x0f]
}

fn fixture() -> Vec<u8> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../yu-engine/tests/movie/fixtures/mp3_track.bin"
    );
    std::fs::read(path).expect("mp3_track.bin fixture")
}

#[test]
fn mpeg1_pack_header() {
    assert_eq!(probe_codec(&[0x00, 0x00, 0x01, 0xba, 0x21]), MovieCodec::Mpeg1);

    assert_eq!(probe_codec(&[0x00, 0x00, 0x01, 0xba, 0x2f]), MovieCodec::Mpeg1);
}

#[test]
fn mpeg2_pack_header() {
    assert_eq!(probe_codec(&[0x00, 0x00, 0x01, 0xba, 0x44]), MovieCodec::Mpeg2);
}

#[test]
fn other_and_truncated() {
    assert_eq!(probe_codec(b"RIFF\x00\x00\x00\x00AVI "), MovieCodec::Other);

    assert_eq!(probe_codec(&[0x00, 0x00, 0x01, 0xba]), MovieCodec::Other);
    assert_eq!(probe_codec(b""), MovieCodec::Other);
}

#[test]
fn walks_pes_packets_past_pack_system_and_padding() {
    let mut stream = PACK.to_vec();
    stream.extend_from_slice(&SYSTEM);
    stream.extend(padding(3));
    stream.extend(pes(0xe0, &plain_header(), b"VIDEO"));
    stream.extend(pes(0xc0, &pts_header(), b"MP3A"));
    stream.extend(pes(0xc1, &stuffing_and_std_header(), b"MP3B"));
    stream.extend_from_slice(&PROGRAM_END);
    stream.extend(pes(0xc0, &plain_header(), b"AFTER-END"));

    let packets: Vec<(u8, &[u8])> = pes_packets(&stream).collect();
    assert_eq!(
        packets,
        vec![
            (0xe0, b"VIDEO".as_slice()),
            (0xc0, b"MP3A".as_slice()),
            (0xc1, b"MP3B".as_slice())
        ]
    );
}

#[test]
fn unbounded_video_packet_resyncs_at_the_next_start_code() {
    let mut video = vec![0x00, 0x00, 0x01, 0xe0, 0x00, 0x00, 0x0f];
    video.extend_from_slice(b"VIDEO\x02\x03\x04garbage");

    let mut stream = PACK.to_vec();
    stream.extend(video);
    stream.extend(pes(0xc0, &pts_header(), b"MP3"));

    let ids: Vec<u8> = pes_packets(&stream).map(|(id, _)| id).collect();
    assert_eq!(ids, vec![0xe0, 0xc0]);
    assert_eq!(audio_stream_layer(&stream), None);
}

#[test]
fn audio_stream_layer_reads_the_first_audio_frame_header() {
    assert!(is_audio_stream(0xc0));
    assert!(is_audio_stream(0xdf));
    assert!(!is_audio_stream(0xbf));
    assert!(!is_audio_stream(0xe0));

    let mut layer3 = PACK.to_vec();
    layer3.extend(pes(0xe0, &plain_header(), b"VIDEO"));
    layer3.extend(pes(0xc0, &pts_header(), &[0xff, 0xfb, 0x90, 0x00, 0x00]));
    assert_eq!(audio_stream_layer(&layer3), Some(MPEG_AUDIO_LAYER_III));

    let mut layer2 = PACK.to_vec();
    layer2.extend(pes(0xc0, &plain_header(), &[0xff, 0xfd, 0x80, 0x00]));
    assert_eq!(audio_stream_layer(&layer2), Some(2));

    let mut video_only = PACK.to_vec();
    video_only.extend(pes(0xe0, &plain_header(), b"VIDEO"));
    assert_eq!(audio_stream_layer(&video_only), None);
}

#[test]
fn audio_elementary_stream_concatenates_only_the_first_audio_stream() {
    let mut stream = PACK.to_vec();
    stream.extend(pes(0xc0, &stuffing_and_std_header(), b"FIRST-"));
    stream.extend(pes(0xc1, &plain_header(), b"OTHER"));
    stream.extend(pes(0xe0, &pts_header(), b"VIDEO"));
    stream.extend(pes(0xc0, &pts_header(), b"SECOND"));
    stream.extend_from_slice(&PROGRAM_END);

    assert_eq!(audio_elementary_stream(&stream), Some(b"FIRST-SECOND".to_vec()));

    let mut video_only = PACK.to_vec();
    video_only.extend(pes(0xe0, &plain_header(), b"VIDEO"));
    assert_eq!(audio_elementary_stream(&video_only), None);
    assert_eq!(audio_elementary_stream(&[]), None);
}

#[test]
fn mp3_fixture_reports_layer_iii_and_yields_an_elementary_stream() {
    let bytes = fixture();
    assert_eq!(probe_codec(&bytes[..5]), MovieCodec::Mpeg1);
    assert_eq!(audio_stream_layer(&bytes), Some(MPEG_AUDIO_LAYER_III));

    let packets: Vec<(u8, &[u8])> = pes_packets(&bytes).collect();
    assert!(
        packets.iter().any(|(id, _)| *id == 0xe0),
        "fixture carries a video stream"
    );
    assert!(
        packets.iter().any(|(id, _)| *id == 0xc0),
        "fixture carries an audio stream"
    );

    let stream = audio_elementary_stream(&bytes).expect("audio elementary stream");
    assert!(stream.len() > 1024, "audio payload too small: {}", stream.len());
    assert_eq!(stream[..2], [0xff, 0xfb], "MP3 frame sync + MPEG-1 Layer III header");
}
