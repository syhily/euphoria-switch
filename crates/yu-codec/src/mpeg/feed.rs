use crate::mpeg::bits::BitStream;
use crate::mpeg::buffer::BitBuffer;
use crate::mpeg::demux::Demux;
use crate::mpeg::demux::is_audio;

pub(super) struct Feed {
    pub(super) demux: Demux,

    pub(super) video_stream: Option<i32>,

    pub(super) audio_stream: Option<i32>,

    pub(super) video_buffer: BitBuffer,

    pub(super) audio_es: Vec<u8>,
}

impl Feed {
    pub(super) fn read_packets(&mut self, requested: Option<i32>) -> bool {
        while let Some(packet) = self.demux.decode() {
            let data = self.demux.data(&packet);
            let stream = packet.stream;
            let mut routed = false;
            if Some(stream) == self.video_stream {
                self.video_buffer.write(data);
                routed = true;
            } else if is_audio(stream) && self.audio_stream.is_none_or(|known| known == stream) {
                self.audio_stream.get_or_insert(stream);
                self.audio_es.extend_from_slice(data);
                routed = true;
            }
            if Some(stream) == requested || (requested.is_none() && routed) {
                return true;
            }
        }
        if self.demux.has_ended() {
            self.video_buffer.signal_end();
        }
        false
    }
}

pub(super) struct VideoTrack<'a> {
    pub(super) feed: &'a mut Feed,
}

impl<'a> VideoTrack<'a> {
    pub(super) fn new(feed: &'a mut Feed) -> VideoTrack<'a> {
        VideoTrack { feed }
    }
}

impl BitStream for VideoTrack<'_> {
    fn buffer(&mut self) -> &mut BitBuffer {
        &mut self.feed.video_buffer
    }

    fn refill(&mut self) -> bool {
        let requested = self.feed.video_stream;
        self.feed.read_packets(requested)
    }
}
