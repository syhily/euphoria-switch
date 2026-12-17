use std::cell::RefCell;
use std::rc::Rc;

use yu_log::Diag;
use yu_rt::event::{ArgValue, CapturedImage, Domain, GraphicsHost, VmEvent};
use yu_rt::value::Value;

use crate::state::{GfxState, TextureSampler};

pub trait LayerCapture {
    fn capture(&mut self, state: &GfxState, id: &[u8]) -> Result<Option<CapturedImage>, Diag>;

    fn restore(
        &mut self,
        state: &mut GfxState,
        id: &[u8],
        image: &CapturedImage,
    ) -> Result<bool, Diag>;
}

pub struct GfxHost {
    state: Rc<RefCell<GfxState>>,

    sampler: Option<Box<dyn TextureSampler>>,

    capture: Option<Box<dyn LayerCapture>>,

    trace_rows: Option<bool>,

    pending_rows: Option<String>,
}

fn trace_rows_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("EUPHORIA_COMMAND_TRACE_ROWS").is_some())
}

impl GfxHost {
    pub fn new(state: Rc<RefCell<GfxState>>) -> Self {
        Self {
            state,
            sampler: None,
            capture: None,
            trace_rows: None,
            pending_rows: None,
        }
    }

    fn rows_enabled(&mut self) -> bool {
        if let Some(on) = self.trace_rows {
            return on;
        }
        let on = trace_rows_enabled();
        self.trace_rows = Some(on);
        on
    }

    fn record_rows(&mut self, name: &str, args: &[ArgValue], direct: Option<(&[u8], Option<i64>)>) {
        if !self.rows_enabled() {
            return;
        }
        self.pending_rows = Some(
            self.state
                .borrow_mut()
                .trace_command_rows(name, args, direct),
        );
    }

    pub fn set_texture_sampler(&mut self, sampler: Box<dyn TextureSampler>) {
        self.sampler = Some(sampler);
    }

    pub fn set_layer_capture(&mut self, capture: Box<dyn LayerCapture>) {
        self.capture = Some(capture);
    }

    pub fn state(&self) -> Rc<RefCell<GfxState>> {
        self.state.clone()
    }
}

impl GraphicsHost for GfxHost {
    fn apply_event(&mut self, ev: &VmEvent) {
        self.state.borrow_mut().on_event(ev);
        if let VmEvent::DomainCall {
            domain: Domain::Graphics,
            name,
            args,
            ..
        } = ev
        {
            self.record_rows(name, args, None);
        }
    }

    fn take_command_rows(&mut self) -> Option<String> {
        self.pending_rows.take()
    }

    fn apply_numbered_cg(&mut self, batch: yu_rt::event::NumberedCg<'_>) {
        let paths = self.rows_enabled().then(|| {
            let mut path = Vec::with_capacity(64);
            path.extend_from_slice(b":/W0/");
            path.extend_from_slice(batch.prefix);
            let start = path.len();
            batch
                .names
                .iter()
                .map(|name| {
                    path.truncate(start);
                    path.extend_from_slice(name);
                    path.extend_from_slice(batch.suffix);
                    path.clone()
                })
                .collect::<Vec<_>>()
        });
        self.state.borrow_mut().apply_numbered_cg(batch);
        let Some(paths) = paths else {
            return;
        };
        let state = self.state.borrow();
        let mut recorded = String::from("[");
        for (i, path) in paths.iter().enumerate() {
            if i > 0 {
                recorded.push(',');
            }
            let id = crate::layer::LayerId::from_slice(path);
            if state.nodes_contains(&id) {
                state.trace_row_public(&id, &mut recorded);
            } else {
                recorded.push_str("null");
            }
        }
        self.pending_rows = Some(recorded + "]");
    }

    fn apply_cg(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        args: &[ArgValue],
        frame: u64,
        script: Option<u32>,
        pc: Option<u32>,
    ) {
        self.state
            .borrow_mut()
            .apply_cg_parts(id, idno, args, frame, script, pc);
        self.record_rows("CG", args, Some((id, idno)));
    }

    fn apply_domain(
        &mut self,
        domain: Domain,
        name: &str,
        args: &[ArgValue],
        frame: u64,
        script: Option<u32>,
        pc: Option<u32>,
    ) {
        self.state
            .borrow_mut()
            .on_domain(domain, name, args, frame, script, pc);
        if domain == Domain::Graphics {
            self.record_rows(name, args, None);
        }
    }

    fn query(&mut self, command: &str, args: &[ArgValue]) -> Result<Value, Diag> {
        let GfxHost { state, sampler, .. } = self;
        let sampler = sampler
            .as_mut()
            .map(|boxed| boxed.as_mut() as &mut dyn TextureSampler);
        state.borrow().query_info_with(command, args, sampler)
    }

    fn note_asset_size(&mut self, key: &[u8], width: u32, height: u32) {
        self.state
            .borrow_mut()
            .set_asset_size(key, crate::layer::SizeU32 { width, height });
    }

    fn note_movie(&mut self, key: &[u8], info: yu_rt::event::MovieInfo) {
        self.state.borrow_mut().set_movie_meta(key, info);
    }

    fn set_pointer(&mut self, x: i64, y: i64) {
        self.state.borrow_mut().set_pointer(x, y);
    }

    fn capture_layer(&mut self, id: &[u8]) -> Result<Option<CapturedImage>, Diag> {
        let GfxHost { state, capture, .. } = self;
        match capture {
            Some(capture) => {
                let state = state.borrow();
                capture.capture(&state, id)
            }
            None => Ok(None),
        }
    }

    fn restore_layer(&mut self, id: &[u8], image: &CapturedImage) -> Result<bool, Diag> {
        let GfxHost { state, capture, .. } = self;
        match capture {
            Some(capture) => {
                let mut state = state.borrow_mut();
                capture.restore(&mut state, id, image)
            }
            None => Ok(false),
        }
    }
}
