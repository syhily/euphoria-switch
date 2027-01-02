#![allow(clippy::unwrap_used)]

use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;

use yu_codec::mpeg::AudioFrame;
use yu_codec::mpeg::Decoder as Mpeg;
use yu_codec::mpeg::Frame;

const MP2_FIXTURE: &[u8] = include_bytes!("fixtures/mp2_track.bin");

const MP3_FIXTURE: &[u8] = include_bytes!("fixtures/mp3_track.bin");

const FIXTURES: [&[u8]; 2] = [MP2_FIXTURE, MP3_FIXTURE];

type FrameHash = (f64, usize, usize, u64, u64, u64);

type AudioHash = (f64, u32, u32, usize, u64);

const MP2_FIXTURE_LEN: usize = 55296;

const MP2_AUDIO_FRAMES: usize = 63;

const MP2_AUDIO_SAMPLES: usize = 72576;

const MP2_AUDIO_VALUES: usize = MP2_AUDIO_SAMPLES * 2;

const MP2_AUDIO_RMS: f64 = 0.06264;

const FIXTURE_SAMPLE_RATE: u32 = 48_000;

const STEREO: u32 = 2;

const MP2_FRAMES: [FrameHash; 35] = [
    (
        0.0,
        160,
        120,
        11281324403265363387,
        5115918802375018602,
        8373551843454204673,
    ),
    (
        0.041666666666666664,
        160,
        120,
        11722431375950704134,
        11686403725615639042,
        16454571064375741897,
    ),
    (
        0.08333333333333333,
        160,
        120,
        12243652489645313748,
        14043871127466691765,
        4273220193448192300,
    ),
    (
        0.125,
        160,
        120,
        1275395979728624488,
        16766194090590694085,
        17291282100182062229,
    ),
    (
        0.16666666666666666,
        160,
        120,
        18249562211776846697,
        15976904614763121677,
        5430818885843169954,
    ),
    (
        0.20833333333333334,
        160,
        120,
        11196245148223543628,
        1832283613308617397,
        12787399888724500928,
    ),
    (
        0.25,
        160,
        120,
        3747111391602239917,
        5850559875932619190,
        15276590752452545478,
    ),
    (
        0.2916666666666667,
        160,
        120,
        9354882098920363780,
        6169243643396790843,
        14166381902479646832,
    ),
    (
        0.3333333333333333,
        160,
        120,
        2405797037522818593,
        16275087925859348876,
        13830313575960546093,
    ),
    (
        0.375,
        160,
        120,
        12962677956206621642,
        12033160005293190257,
        697419732201129955,
    ),
    (
        0.4166666666666667,
        160,
        120,
        14248947182702988134,
        3742221849119155582,
        2705348676819716796,
    ),
    (
        0.4583333333333333,
        160,
        120,
        7727721762982095533,
        12611834983409538754,
        2020246160677839976,
    ),
    (
        0.5,
        160,
        120,
        657938597294074448,
        6626328956641730758,
        2947824569909343829,
    ),
    (
        0.5416666666666666,
        160,
        120,
        1701600515182343215,
        6137125708270165651,
        11837312080908060319,
    ),
    (
        0.5833333333333334,
        160,
        120,
        8175741482293798179,
        17131925611373541543,
        16835614283993244146,
    ),
    (
        0.625,
        160,
        120,
        6599744915750355146,
        8341891185469887234,
        4685755023183915541,
    ),
    (
        0.6666666666666666,
        160,
        120,
        2699471234192429111,
        14261492415379291025,
        17823838012731001614,
    ),
    (
        0.7083333333333334,
        160,
        120,
        3353561914926545533,
        7617245452391446306,
        12910250280175361877,
    ),
    (
        0.75,
        160,
        120,
        7811735638427417316,
        6016081047443174425,
        4235702653308741304,
    ),
    (
        0.7916666666666666,
        160,
        120,
        14213281049285813864,
        7330439614596881831,
        10221521319862398874,
    ),
    (
        0.8333333333333334,
        160,
        120,
        18023423212850982010,
        13078027284590163867,
        1402350368119235756,
    ),
    (
        0.875,
        160,
        120,
        14409870279241018480,
        14413314702997320645,
        12510049945999962149,
    ),
    (
        0.9166666666666666,
        160,
        120,
        12009638250321518851,
        5625208391268716903,
        1793949362953743665,
    ),
    (
        0.9583333333333334,
        160,
        120,
        8501188672557753188,
        17089512916478619777,
        16462811996649583840,
    ),
    (
        1.0,
        160,
        120,
        16898529759673638862,
        10228411468298400231,
        9294839231493135932,
    ),
    (
        1.0416666666666667,
        160,
        120,
        1834138242583529664,
        8958975904283928233,
        33011554662050878,
    ),
    (
        1.0833333333333333,
        160,
        120,
        4297485273225340867,
        12521260093633459953,
        7048072573029116959,
    ),
    (
        1.125,
        160,
        120,
        10935183046414744859,
        4864670105565009432,
        4476032213790818266,
    ),
    (
        1.1666666666666667,
        160,
        120,
        5718571950212077839,
        8069807942534964415,
        14472831283447928615,
    ),
    (
        1.2083333333333333,
        160,
        120,
        1934475050425709024,
        1043686656456815730,
        9042045367749847853,
    ),
    (
        1.25,
        160,
        120,
        16856985533018979712,
        15606203949237275696,
        17736021677175401404,
    ),
    (
        1.2916666666666667,
        160,
        120,
        2380752566808971096,
        8136050892716842740,
        13434207377571960653,
    ),
    (
        1.3333333333333333,
        160,
        120,
        11819536594469381896,
        2956553628146576247,
        10698447325382038334,
    ),
    (
        1.375,
        160,
        120,
        6721217140331754086,
        11078069662843949894,
        14644522812940544259,
    ),
    (
        1.4166666666666667,
        160,
        120,
        16069984185212902983,
        10079505679309197898,
        1474075237432281934,
    ),
];

const MP3_FIXTURE_LEN: usize = 20480;

const MP3_FRAMES: [FrameHash; 24] = [
    (
        0.0,
        160,
        120,
        18249517144225259389,
        16671351988949309483,
        14580398473870495054,
    ),
    (
        0.041666666666666664,
        160,
        120,
        1379299108838962527,
        7856553748139400645,
        6687883014665428910,
    ),
    (
        0.08333333333333333,
        160,
        120,
        15275729342303617877,
        5874783366745526628,
        15668037302741848505,
    ),
    (
        0.125,
        160,
        120,
        15548548617825903201,
        15693579753708515442,
        13696134620909147208,
    ),
    (
        0.16666666666666666,
        160,
        120,
        1966315697507281625,
        941985008995183967,
        619524465170113543,
    ),
    (
        0.20833333333333334,
        160,
        120,
        17256364042349012175,
        1301512590916316674,
        6271353483801709205,
    ),
    (
        0.25,
        160,
        120,
        17718154557295765385,
        6562657525651437937,
        11479627677031396356,
    ),
    (
        0.2916666666666667,
        160,
        120,
        11977505132821264338,
        13938896927209593517,
        8630555996704059357,
    ),
    (
        0.3333333333333333,
        160,
        120,
        14878362615795038725,
        14103540905405677323,
        17881164983796855867,
    ),
    (
        0.375,
        160,
        120,
        9675327614311893473,
        1852316350357246428,
        14533504927529087295,
    ),
    (
        0.4166666666666667,
        160,
        120,
        9364659552578495848,
        4153465602952149801,
        10547038154693463067,
    ),
    (
        0.4583333333333333,
        160,
        120,
        6834238993561111638,
        13595697377579683977,
        15715401356023805728,
    ),
    (
        0.5,
        160,
        120,
        2450076247899992915,
        5504878781346384048,
        1818779988066388199,
    ),
    (
        0.5416666666666666,
        160,
        120,
        3632734101945310356,
        393143552133349315,
        14796570767684103989,
    ),
    (
        0.5833333333333334,
        160,
        120,
        14169927241413746993,
        8574386787564920979,
        9623098686058903736,
    ),
    (
        0.625,
        160,
        120,
        4095713316100107856,
        1053971402970627470,
        17756160145638408764,
    ),
    (
        0.6666666666666666,
        160,
        120,
        12147815194523798225,
        6565670794848551074,
        15997740974564830392,
    ),
    (
        0.7083333333333334,
        160,
        120,
        8922144408193493407,
        10471164786965055885,
        7628241010266559613,
    ),
    (
        0.75,
        160,
        120,
        17546917016933623367,
        2328196126709994623,
        2570518352952960064,
    ),
    (
        0.7916666666666666,
        160,
        120,
        2925328857881417733,
        6414257545753124493,
        15593358195485745578,
    ),
    (
        0.8333333333333334,
        160,
        120,
        11050769799492874250,
        13584465316087549663,
        4867418399705947994,
    ),
    (
        0.875,
        160,
        120,
        2090004747707933845,
        14679061999156567108,
        10203375834036799110,
    ),
    (
        0.9166666666666666,
        160,
        120,
        14459232010901341460,
        15250145451912563893,
        7121686710399389617,
    ),
    (
        0.9583333333333334,
        160,
        120,
        9227424079567032897,
        11885870332794817997,
        4689283448820404719,
    ),
];

const MP3_AUDIO: [u64; 43] = [
    0x3c3799c0a95d48b1,
    0x45836e972e14a3fd,
    0x2f3d667bfe2ea461,
    0xa07126cc682c67c1,
    0x6491ccd060c0f385,
    0x82eba42021f68101,
    0xf81e18076b93a475,
    0xf5598f8d58cca889,
    0x5643b788b72c5aed,
    0xc15505fb368808fd,
    0x2a5a776fc9baccd1,
    0x469df7d7b83a5fa1,
    0x7bacb65a6b1d6fb1,
    0xb72d9b0253b20ec1,
    0x4f587cbba5e8e501,
    0xe1bff07326968011,
    0x23e4bdb244cd2801,
    0xea4937a1c5534b01,
    0x5475b3f82c91886d,
    0x7db64ae30292d6b5,
    0x4c3f2f6ff7786685,
    0xa508f4f95cdbc3d5,
    0xc81cc36e382cb0dd,
    0xb43c452496abe9f9,
    0x4dbbceea38d59491,
    0x4cea7579e853c045,
    0xfdbfada8effff87d,
    0x9d26233037fe79dd,
    0xa0b3f0e4f288f491,
    0xdd4f24a09fac20c5,
    0xac2b39871b19ae01,
    0x1bded50dca8ed899,
    0x74238bb4fffcc9a5,
    0xb1acd144f4988aa1,
    0xab47d2bc1b2f51fd,
    0xd43877bcb401c1f9,
    0x7568307a2ba2e281,
    0x3b2ec57e5c76e1f5,
    0x94d0b5c6e8243ed5,
    0xfe1c035c9a5fc049,
    0xde00dab630215a21,
    0xb3484c2d79d7b955,
    0x8cd9291c0afb2649,
];

#[derive(Clone, Default)]
struct Position(std::rc::Rc<std::cell::Cell<usize>>);

struct ChunkedReader {
    data: &'static [u8],

    position: Position,

    chunk: usize,
}

fn chunked(data: &'static [u8], chunk: usize) -> (ChunkedReader, Position) {
    let position = Position::default();
    let reader = ChunkedReader {
        data,
        position: position.clone(),
        chunk,
    };
    (reader, position)
}

impl Read for ChunkedReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let at = self.position.0.get();
        let count = self.chunk.min(out.len()).min(self.data.len() - at);
        out[..count].copy_from_slice(&self.data[at..at + count]);
        self.position.0.set(at + count);
        Ok(count)
    }
}

impl Seek for ChunkedReader {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let base = self.position.0.get() as i64;
        let target = match to {
            SeekFrom::Start(offset) => offset as i64,
            SeekFrom::Current(delta) => base + delta,
            SeekFrom::End(delta) => self.data.len() as i64 + delta,
        };
        let target = target.clamp(0, self.data.len() as i64) as usize;
        self.position.0.set(target);
        Ok(target as u64)
    }
}

struct Failing;

impl Read for Failing {
    fn read(&mut self, _out: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("disk"))
    }
}

impl Seek for Failing {
    fn seek(&mut self, _to: SeekFrom) -> std::io::Result<u64> {
        Err(std::io::Error::other("disk"))
    }
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn sample_hash(samples: &[f32]) -> u64 {
    let bits: Vec<u8> = samples
        .iter()
        .flat_map(|sample| sample.to_bits().to_le_bytes())
        .collect();
    fnv(&bits)
}

fn frame_hash(frame: &Frame<'_>) -> FrameHash {
    (
        frame.time,
        frame.width,
        frame.height,
        fnv(frame.y.data),
        fnv(frame.cr.data),
        fnv(frame.cb.data),
    )
}

fn audio_hash(frame: &AudioFrame<'_>) -> AudioHash {
    (
        frame.time,
        frame.sample_rate,
        frame.channels,
        frame.samples,
        sample_hash(frame.interleaved),
    )
}

fn drain(mpeg: &mut Mpeg) -> (Vec<FrameHash>, Vec<AudioHash>) {
    let mut frames = Vec::new();
    let mut audio = Vec::new();
    while let Some(frame) = mpeg.decode_video() {
        frames.push(frame_hash(&frame));
        while let Some(frame) = mpeg.decode_audio() {
            audio.push(audio_hash(&frame));
        }
    }
    while let Some(frame) = mpeg.decode_audio() {
        audio.push(audio_hash(&frame));
    }
    (frames, audio)
}

#[test]
fn memory_path_matches_the_golden_video() {
    let (frames, audio) = drain(&mut Mpeg::with_bytes(MP2_FIXTURE.to_vec()));
    assert_eq!(MP2_FIXTURE.len(), MP2_FIXTURE_LEN);
    assert_eq!(frames, MP2_FRAMES);
    assert_eq!(audio.len(), MP2_AUDIO_FRAMES);
    assert_eq!(audio.iter().map(|frame| frame.3).sum::<usize>(), MP2_AUDIO_SAMPLES);
    assert!(
        audio
            .iter()
            .all(|frame| frame.1 == FIXTURE_SAMPLE_RATE && frame.2 == STEREO)
    );

    let (frames, audio) = drain(&mut Mpeg::with_bytes(MP3_FIXTURE.to_vec()));
    assert_eq!(MP3_FIXTURE.len(), MP3_FIXTURE_LEN);
    assert_eq!(frames, MP3_FRAMES);
    assert_eq!(audio.iter().map(|frame| frame.4).collect::<Vec<_>>(), MP3_AUDIO);
}

#[test]
fn mp2_audio_matches_ffmpeg_levels() {
    let mut mpeg = Mpeg::with_bytes(MP2_FIXTURE.to_vec());
    let mut energy = 0.0f64;
    let mut samples = 0usize;
    while let Some(frame) = mpeg.decode_audio() {
        for &sample in frame.interleaved {
            energy += f64::from(sample * sample);
        }
        samples += frame.interleaved.len();
    }
    assert_eq!(samples, MP2_AUDIO_VALUES);
    let rms = (energy / samples as f64).sqrt();
    assert!(
        (rms - MP2_AUDIO_RMS).abs() < 1e-4,
        "per-sample RMS {rms:.5} must match ffmpeg's {MP2_AUDIO_RMS}"
    );
}

#[test]
fn audio_stream_is_reported_before_the_first_frame() {
    for fixture in FIXTURES {
        let mut mpeg = Mpeg::with_bytes(fixture.to_vec());
        assert!(mpeg.width() > 0);
        assert!(mpeg.has_audio(), "fixture carries an audio stream");
        assert_eq!(
            mpeg.sample_rate(),
            FIXTURE_SAMPLE_RATE,
            "probed from the first audio frame header"
        );
    }
}

#[test]
fn streaming_path_matches_memory_path() {
    for fixture in FIXTURES {
        let expected = drain(&mut Mpeg::with_bytes(fixture.to_vec()));
        for chunk in [1, 7, 64, 4096, 1 << 16] {
            let (reader, position) = chunked(fixture, chunk);
            let actual = drain(&mut Mpeg::with_reader(reader, fixture.len() as u64));
            assert_eq!(actual, expected, "chunk {chunk}");
            assert_eq!(position.0.get(), fixture.len(), "chunk {chunk} reads to the end");
        }
    }
}

#[test]
fn reader_duration_matches_memory_duration() {
    for fixture in FIXTURES {
        let expected = Mpeg::with_bytes(fixture.to_vec()).duration();
        let (reader, _) = chunked(fixture, 13);
        let actual = Mpeg::with_reader(reader, fixture.len() as u64).duration();
        assert_eq!(actual, expected, "duration differs");
        assert!(expected > 0.5 && expected < 2.0, "duration {expected}");
    }
}

#[test]
fn rewind_on_a_reader_replays_the_first_frames() {
    let (reader, _) = chunked(MP2_FIXTURE, 5);
    let mut mpeg = Mpeg::with_reader(reader, MP2_FIXTURE.len() as u64);
    let first = mpeg.decode_video().map(|frame| frame_hash(&frame));
    let second = mpeg.decode_video().map(|frame| frame_hash(&frame));
    let first_audio = mpeg.decode_audio().map(|frame| audio_hash(&frame));
    mpeg.rewind();
    assert_eq!(mpeg.decode_video().map(|frame| frame_hash(&frame)), first);
    assert_eq!(mpeg.decode_video().map(|frame| frame_hash(&frame)), second);
    assert_eq!(mpeg.decode_audio().map(|frame| audio_hash(&frame)), first_audio);
}

#[test]
fn io_error_marks_the_source_failed() {
    let mut mpeg = Mpeg::with_reader(Failing, 4096);
    assert_eq!(mpeg.width(), 0);
    assert!(mpeg.source_failed());
    assert!(mpeg.demux_ended());
}

#[test]
fn truncated_reader_ends_cleanly() {
    let (reader, _) = chunked(MP2_FIXTURE, 4096);
    let mut mpeg = Mpeg::with_reader(reader, MP2_FIXTURE.len() as u64 + (1 << 20));
    let actual = drain(&mut mpeg);
    assert_eq!(actual, drain(&mut Mpeg::with_bytes(MP2_FIXTURE.to_vec())));
    assert!(mpeg.demux_ended());
}
