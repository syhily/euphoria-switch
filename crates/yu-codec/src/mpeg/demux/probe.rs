use crate::mpeg::demux::Demux;
use crate::mpeg::demux::INVALID_TIMESTAMP;

const MIN_DURATION_PROBE: i64 = 64 * 1024;

const MAX_DURATION_PROBE: i64 = 4096 * 1024;

impl Demux {
    pub(super) fn start_time(&mut self, stream: i32) -> f64 {
        if self.start_pts != INVALID_TIMESTAMP {
            return self.start_pts;
        }
        let previous_position = self.buffer.tell();
        let previous_start_code = self.start_code;
        self.rewind();
        while let Some(packet) = self.decode() {
            if packet.stream == stream {
                self.start_pts = packet.pts;
            }
            if self.start_pts != INVALID_TIMESTAMP {
                break;
            }
        }
        self.seek_to(previous_position);
        self.start_code = previous_start_code;
        self.start_pts
    }

    pub(crate) fn duration(&mut self, stream: i32) -> f64 {
        let file_size = self.buffer.len();
        if self.duration != INVALID_TIMESTAMP && self.probed_file_size == file_size {
            return self.duration;
        }
        let previous_position = self.buffer.tell();
        let previous_start_code = self.start_code;
        let mut range = MIN_DURATION_PROBE;
        while range <= MAX_DURATION_PROBE {
            let mut probe = file_size as i64 - range;
            if probe < 0 {
                probe = 0;
                range = MAX_DURATION_PROBE;
            }
            self.seek_to(probe as usize);
            self.current_packet.len = 0;
            let mut last_pts = INVALID_TIMESTAMP;
            while let Some(packet) = self.decode() {
                if packet.pts != INVALID_TIMESTAMP && packet.stream == stream {
                    last_pts = packet.pts;
                }
            }
            if last_pts != INVALID_TIMESTAMP {
                self.duration = last_pts - self.start_time(stream);
                break;
            }
            range *= 2;
        }
        self.seek_to(previous_position);
        self.start_code = previous_start_code;
        self.probed_file_size = file_size;
        self.duration
    }
}
