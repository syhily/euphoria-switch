use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;

const RING_CAPACITY: usize = 128 * 1024;

const WINDOW_CAPACITY: usize = 512 * 1024;

const WINDOW_CHUNK: usize = 128 * 1024;

trait Source: Read + Seek {}

impl<T: Read + Seek> Source for T {}

pub(crate) struct BitBuffer {
    pub(super) bytes: Vec<u8>,

    pub(super) bit_index: usize,

    pub(crate) has_ended: bool,

    pub(crate) has_io_error: bool,

    pub(super) complete: bool,

    pub(super) discard_read_bytes: bool,

    backing: Backing,
}

impl BitBuffer {
    pub(crate) fn with_memory(bytes: Vec<u8>) -> BitBuffer {
        BitBuffer {
            bytes,
            bit_index: 0,
            has_ended: false,
            has_io_error: false,
            complete: true,
            discard_read_bytes: false,
            backing: Backing::Memory,
        }
    }

    pub(crate) fn with_reader(reader: impl Read + Seek + 'static, len: u64) -> BitBuffer {
        BitBuffer {
            bytes: Vec::with_capacity(WINDOW_CAPACITY),
            bit_index: 0,
            has_ended: false,
            has_io_error: false,
            complete: false,
            discard_read_bytes: true,
            backing: Backing::Reader(ReaderSource {
                reader: Box::new(reader),
                window_start: 0,
                len: usize::try_from(len).unwrap_or(usize::MAX),
            }),
        }
    }

    pub(crate) fn ring() -> BitBuffer {
        BitBuffer {
            bytes: Vec::with_capacity(RING_CAPACITY),
            bit_index: 0,
            has_ended: false,
            has_io_error: false,
            complete: false,
            discard_read_bytes: true,
            backing: Backing::Ring,
        }
    }

    pub(crate) fn len(&self) -> usize {
        match &self.backing {
            Backing::Memory => self.bytes.len(),
            Backing::Ring => self.bytes.len(),
            Backing::Reader(source) => source.len,
        }
    }

    pub(crate) fn capacity(&self) -> usize {
        self.bytes.capacity()
    }

    pub(crate) fn bits_left(&self) -> usize {
        (self.bytes.len() << 3).saturating_sub(self.bit_index)
    }

    pub(crate) fn byte_position(&self) -> usize {
        self.bit_index >> 3
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn write(&mut self, data: &[u8]) {
        if matches!(self.backing, Backing::Memory) {
            return;
        }
        if self.discard_read_bytes {
            self.discard_read();
        }
        self.bytes.extend_from_slice(data);
        self.complete = false;
        self.has_ended = false;
    }

    pub(crate) fn signal_end(&mut self) {
        self.complete = true;
    }

    pub(crate) fn rewind(&mut self) {
        self.seek(0);
    }

    pub(crate) fn seek(&mut self, position: usize) {
        self.has_ended = false;
        match &mut self.backing {
            Backing::Reader(source) => {
                if source.reader.seek(SeekFrom::Start(position as u64)).is_ok() {
                    source.window_start = position;
                    self.bytes.clear();
                    self.bit_index = 0;
                } else {
                    self.has_io_error = true;
                    self.has_ended = true;
                }
            }
            Backing::Ring if position != 0 => {}
            Backing::Ring => {
                self.bit_index = 0;
                self.bytes.clear();
                self.complete = false;
            }
            Backing::Memory if position < self.bytes.len() => self.bit_index = position << 3,
            Backing::Memory => {}
        }
    }

    pub(crate) fn tell(&self) -> usize {
        let start = match &self.backing {
            Backing::Reader(source) => source.window_start,
            _ => 0,
        };
        start + (self.bit_index >> 3)
    }

    pub(crate) fn discard_read(&mut self) {
        let byte_pos = self.bit_index >> 3;
        if byte_pos == self.bytes.len() {
            self.bit_index = 0;
            self.bytes.clear();
        } else if byte_pos > 0 {
            self.bytes.drain(..byte_pos);
            self.bit_index -= byte_pos << 3;
        } else {
            return;
        }
        if let Backing::Reader(source) = &mut self.backing {
            source.window_start += byte_pos;
        }
    }

    pub(super) fn pull(&mut self) -> bool {
        if !matches!(self.backing, Backing::Reader(_)) || self.has_ended {
            return false;
        }
        if self.discard_read_bytes {
            self.discard_read();
        }
        if self.bytes.len() == self.bytes.capacity() {
            self.bytes.reserve(WINDOW_CHUNK);
        }
        let chunk = (self.bytes.capacity() - self.bytes.len()).min(WINDOW_CHUNK);
        let start = self.bytes.len();
        self.bytes.resize(start + chunk, 0);
        let mut filled = 0;
        let mut exhausted = false;
        let Backing::Reader(source) = &mut self.backing else {
            return false;
        };
        while filled < chunk {
            match source.reader.read(&mut self.bytes[start + filled..start + chunk]) {
                Ok(0) => {
                    exhausted = true;
                    break;
                }
                Ok(count) => filled += count,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => {
                    self.has_io_error = true;
                    exhausted = true;
                    break;
                }
            }
        }
        self.bytes.truncate(start + filled);
        if exhausted {
            self.has_ended = true;
        }
        filled > 0
    }
}

enum Backing {
    Memory,

    Ring,

    Reader(ReaderSource),
}

struct ReaderSource {
    reader: Box<dyn Source>,

    window_start: usize,

    len: usize,
}
