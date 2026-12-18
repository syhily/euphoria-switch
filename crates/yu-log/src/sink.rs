use crate::Diag;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

pub trait LogSink {
    fn emit(&mut self, diag: &Diag) -> io::Result<()>;

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub struct JsonlSink<W: Write> {
    writer: W,
}

impl<W: Write> JsonlSink<W> {
    pub fn new(writer: W) -> Self {
        Self { writer }
    }

    pub fn into_inner(self) -> W {
        self.writer
    }
}

impl JsonlSink<BufWriter<File>> {
    pub fn create(path: impl AsRef<Path>) -> io::Result<Self> {
        let file = File::create(path)?;
        Ok(Self::new(BufWriter::new(file)))
    }
}

impl<W: Write> LogSink for JsonlSink<W> {
    fn emit(&mut self, diag: &Diag) -> io::Result<()> {
        self.writer.write_all(diag.to_json_line().as_bytes())?;
        self.writer.write_all(b"\n")
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

#[derive(Default)]
pub struct MemorySink {
    records: Vec<Diag>,
}

impl MemorySink {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn records(&self) -> &[Diag] {
        &self.records
    }

    pub fn take(&mut self) -> Vec<Diag> {
        std::mem::take(&mut self.records)
    }

    pub fn clear(&mut self) {
        self.records.clear();
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

impl LogSink for MemorySink {
    fn emit(&mut self, diag: &Diag) -> io::Result<()> {
        self.records.push(diag.clone());
        Ok(())
    }
}

pub struct NullSink;

impl LogSink for NullSink {
    fn emit(&mut self, _diag: &Diag) -> io::Result<()> {
        Ok(())
    }
}
