use super::*;

#[derive(Clone)]
pub struct JsonlFile(Arc<JsonlSink>);

impl JsonlFile {
    pub fn create(path: impl AsRef<std::path::Path>) -> io::Result<Self> {
        let file = File::create(path)?;
        let (tx, rx) = std::sync::mpsc::sync_channel::<LogMsg>(JSONL_QUEUE);
        let sink = Arc::new(JsonlSink {
            tx,
            dropped: AtomicU64::new(0),
        });
        let dropped_tail = Arc::clone(&sink);
        std::thread::Builder::new()
            .name("yu-log-jsonl".to_string())
            .spawn(move || {
                let mut out = std::io::BufWriter::with_capacity(JSONL_BUF, file);
                'main: loop {
                    match rx.recv() {
                        Ok(LogMsg::Line(line)) => {
                            let _ = out.write_all(line.as_bytes());
                            let _ = out.write_all(b"\n");
                        }
                        Ok(LogMsg::Flush(ack)) => {
                            let _ = out.flush();
                            let _ = ack.send(());
                            continue;
                        }
                        Ok(LogMsg::Shutdown) | Err(_) => break 'main,
                    }

                    loop {
                        match rx.try_recv() {
                            Ok(LogMsg::Line(line)) => {
                                let _ = out.write_all(line.as_bytes());
                                let _ = out.write_all(b"\n");
                            }
                            Ok(LogMsg::Flush(ack)) => {
                                let _ = out.flush();
                                let _ = ack.send(());
                            }
                            Ok(LogMsg::Shutdown) => break 'main,

                            Err(std::sync::mpsc::TryRecvError::Empty) => break,
                            Err(std::sync::mpsc::TryRecvError::Disconnected) => break 'main,
                        }
                    }
                    let _ = out.flush();
                }
                let dropped = dropped_tail.dropped.load(Ordering::Relaxed);
                if dropped > 0 {
                    let _ = writeln!(
                        out,
                        "{{\"sub\":\"log\",\"level\":\"warn\",\"target\":\"yu-log\",\
                         \"file\":null,\"line\":null,\"message\":\"write queue full, dropped {dropped} lines\"}}"
                    );
                }
                let _ = out.flush();
            })
            .map_err(|error| io::Error::other(format!("failed to start the JSONL writer thread: {error}")))?;
        Ok(Self(sink))
    }

    pub(super) fn write_owned(&self, line: String) {
        match self.0.tx.try_send(LogMsg::Line(line)) {
            Ok(()) => {}

            Err(std::sync::mpsc::TrySendError::Full(_)) => {
                self.0.dropped.fetch_add(1, Ordering::Relaxed);
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {}
        }
    }

    pub(crate) fn write_raw(&self, line: &str) {
        self.write_owned(line.to_string());
    }

    pub fn flush(&self) {
        let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel(0);
        if self.0.tx.send(LogMsg::Flush(ack_tx)).is_ok() {
            let _ = ack_rx.recv_timeout(std::time::Duration::from_millis(1000));
        }
    }

    pub fn write_diag(&self, diag: &Diag) {
        self.write_owned(diag.to_json_line_with_sub("diag"));
    }

    pub fn write_log_line(&self, level: &str, target: &str, message: &str) {
        self.write_owned(crate::facade::json_line(level, target, None, None, message));
    }
}
