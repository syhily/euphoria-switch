use super::*;

pub(super) fn frame_digest_env() -> Option<std::io::BufWriter<std::fs::File>> {
    let path = std::env::var("EUPHORIA_FRAME_DIGEST").ok()?;
    std::fs::File::create(path)
        .ok()
        .map(std::io::BufWriter::new)
}

pub fn vm_store_text(store: &yu_rt::value::VariableStore) -> String {
    store.store_text()
}

pub(super) fn write_frame_digest(
    sink: &mut Option<std::io::BufWriter<std::fs::File>>,
    frame: u64,
    surface: &Surface,
) {
    use std::io::Write;
    let Some(file) = sink.as_mut() else {
        return;
    };
    let digest = crate::sha::sha256_hex(&surface.rgba);
    let mut rgb = Vec::with_capacity(surface.rgba.len() / 4 * 3);
    for pixel in surface.rgba.chunks_exact(4) {
        rgb.extend_from_slice(&pixel[..3]);
    }
    let rgb_digest = crate::sha::sha256_hex(&rgb);
    let _ = writeln!(
        file,
        "{{\"frame\":{frame},\"width\":{},\"height\":{},\"digest\":\"{digest}\",\"rgb_digest\":\"{rgb_digest}\"}}",
        surface.width, surface.height
    );
    let _ = file.flush();
}

pub(super) fn dump_frame_surface(
    dir: &std::path::Path,
    frames: Option<&HashSet<u64>>,
    all: bool,
    frame: u64,
    surface: &Surface,
) {
    if !all && !frames.is_some_and(|set| set.contains(&frame)) {
        return;
    }
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(format!("frame_{frame:06}.rgba")), &surface.rgba);
}

#[derive(Clone)]
pub struct TraceSink(Rc<RefCell<TraceSinkInner>>);

pub(super) struct TraceSinkInner {
    pub(super) file: Option<std::io::BufWriter<std::fs::File>>,
    pub(super) coverage_file: Option<std::io::BufWriter<std::fs::File>>,
    pub(super) coverage_seen: HashSet<(u32, u32)>,
    pub(super) frame_limit: u64,
    pub(super) frames: u64,
    pub(super) pending_snapshot: Option<u64>,
}

impl Drop for TraceSinkInner {
    fn drop(&mut self) {
        use std::io::Write;
        if let Some(file) = self.file.as_mut() {
            let _ = file.flush();
        }
        if let Some(file) = self.coverage_file.as_mut() {
            let _ = file.flush();
        }
    }
}

impl TraceSink {
    pub(super) fn from_env() -> Option<Self> {
        let path = std::env::var("EUPHORIA_COMMAND_TRACE").ok();
        let coverage_path = std::env::var("EUPHORIA_COMMAND_COVERAGE").ok();
        if path.is_none() && coverage_path.is_none() {
            return None;
        }
        let file = path.and_then(|path| {
            std::fs::File::create(path)
                .ok()
                .map(std::io::BufWriter::new)
        });
        let coverage_file = coverage_path.and_then(|path| {
            std::fs::File::create(path)
                .ok()
                .map(std::io::BufWriter::new)
        });
        let frame_limit = std::env::var("EUPHORIA_COMMAND_TRACE_FRAMES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(u64::MAX);
        Some(Self(Rc::new(RefCell::new(TraceSinkInner {
            file,
            coverage_file,
            coverage_seen: HashSet::new(),
            frame_limit,
            frames: 0,
            pending_snapshot: None,
        }))))
    }

    pub(super) fn record_coverage(&self, script: u32, pc: u32) {
        use std::io::Write;
        let mut inner = self.0.borrow_mut();
        if inner.coverage_file.is_none() || !inner.coverage_seen.insert((script, pc)) {
            return;
        }
        if let Some(file) = inner.coverage_file.as_mut() {
            let _ = writeln!(file, "{{\"script\":{script},\"pc\":{pc}}}");
        }
    }

    pub(super) fn open(&self) -> bool {
        self.0.borrow().file.is_some()
    }

    pub(super) fn write(&self, line: &str) {
        use std::io::Write;
        let mut inner = self.0.borrow_mut();
        if let Some(file) = inner.file.as_mut() {
            let _ = file.write_all(line.as_bytes());
            let _ = file.write_all(b"\n");
        }
    }

    pub(super) fn queue_snapshot(&self, frame: u64) {
        self.0.borrow_mut().pending_snapshot = Some(frame);
    }

    pub(super) fn take_pending_snapshot(&self) -> Option<u64> {
        self.0.borrow_mut().pending_snapshot.take()
    }

    pub(super) fn write_snapshot(&self, frame: u64, snapshot: &str) {
        if !self.open() {
            return;
        }
        self.write(&format!(
            "{{\"frame\":{frame},{}",
            snapshot.trim_start_matches('{')
        ));
        self.frame_ended();
    }

    pub(super) fn frame_ended(&self) {
        use std::io::Write;
        let mut inner = self.0.borrow_mut();
        inner.frames += 1;
        if let Some(file) = inner.coverage_file.as_mut() {
            let _ = file.flush();
        }
        if inner.frames >= inner.frame_limit {
            if let Some(mut file) = inner.file.take() {
                let _ = file.flush();
            }
            if let Some(mut coverage) = inner.coverage_file.take() {
                let _ = coverage.flush();
            }
        }
    }
}

pub(super) struct TraceHost {
    pub(super) inner: Box<dyn yu_rt::event::GraphicsHost>,
    pub(super) sink: TraceSink,
    pub(super) rows_name: Option<(String, u64)>,
    pub(super) frame: u64,
}

impl TraceHost {
    pub(super) fn log_domain(
        &self,
        domain: yu_rt::event::Domain,
        name: &str,
        args: &[yu_rt::event::ArgValue],
        frame: u64,
        script: Option<u32>,
        pc: Option<u32>,
    ) {
        if !self.sink.open() {
            return;
        }
        let line = yu_rt::json::to_jsonl(&[yu_rt::event::VmEvent::DomainCall {
            frame,
            domain,
            name: name.to_string(),
            args: args.to_vec(),
            script,
            pc,
        }]);
        self.sink.write(line.trim_end_matches('\n'));
    }

    pub(super) fn log_rows(&mut self, name: &str, frame: u64, batch: bool) {
        if !self.sink.open() {
            return;
        }
        if let Some(rows) = self.inner.take_command_rows() {
            self.sink.write(&format!(
                "{{\"frame\":{frame},\"kind\":\"gfx_rows\",\"name\":\"{name}\",\"batch\":{batch},\"rows\":{rows}}}"
            ));
        }
        if let Some(state) = self.inner.take_command_state() {
            self.sink.write(&format!(
                "{{\"frame\":{frame},\"kind\":\"gfx_state\",\"name\":\"{name}\",\"batch\":{batch},\"state\":{state}}}"
            ));
        }
    }
}
