use std::cell::RefCell;
use std::rc::Rc;

use yu_diag::Diag;
use yu_model::event::ArgValue;
use yu_model::event::CapturedImage;
use yu_model::event::CgActCall;
use yu_model::event::Domain;
use yu_model::event::GraphicsHost;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::state::GfxState;
use crate::state::TextureSampler;

pub trait LayerCapture {
    fn capture(&mut self, state: &GfxState, id: &[u8]) -> Result<Option<CapturedImage>, Diag>;

    fn restore(&mut self, state: &mut GfxState, id: &[u8], image: &CapturedImage) -> Result<bool, Diag>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GfxTraceConfig {
    pub trace_rows: bool,
    pub trace_state: bool,
    pub trace_state_frames: Option<Vec<(u64, u64)>>,
}

impl GfxTraceConfig {
    pub fn from_env() -> Self {
        let trace_state_frames = std::env::var("EUPHORIA_COMMAND_TRACE_STATE_FRAMES")
            .ok()
            .and_then(|raw| parse_frame_ranges(&raw));
        Self {
            trace_rows: std::env::var_os("EUPHORIA_COMMAND_TRACE_ROWS").is_some(),
            trace_state: std::env::var_os("EUPHORIA_COMMAND_TRACE_STATE").is_some(),
            trace_state_frames,
        }
    }
}

pub(crate) fn parse_frame_ranges(raw: &str) -> Option<Vec<(u64, u64)>> {
    let raw = raw.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("all") {
        return None;
    }
    let mut ranges = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if let Some((a, b)) = part.split_once('-') {
            if let (Ok(a), Ok(b)) = (a.trim().parse(), b.trim().parse()) {
                ranges.push((a, b));
            }
        } else if let Ok(a) = part.parse() {
            ranges.push((a, a));
        }
    }
    Some(ranges)
}

pub struct GfxHost {
    state: Rc<RefCell<GfxState>>,

    sampler: Option<Box<dyn TextureSampler>>,

    capture: Option<Box<dyn LayerCapture>>,

    trace: GfxTraceConfig,

    pending_rows: Option<String>,

    pending_state: Option<String>,
}

impl GfxHost {
    pub fn new(state: Rc<RefCell<GfxState>>) -> Self {
        Self::with_trace_config(state, GfxTraceConfig::default())
    }

    pub fn with_trace_config(state: Rc<RefCell<GfxState>>, trace: GfxTraceConfig) -> Self {
        Self {
            state,
            sampler: None,
            capture: None,
            trace,
            pending_rows: None,
            pending_state: None,
        }
    }

    fn rows_enabled(&self) -> bool {
        self.trace.trace_rows
    }

    fn state_enabled(&self, frame: u64) -> bool {
        if !self.trace.trace_state {
            return false;
        }
        match &self.trace.trace_state_frames {
            None => true,
            Some(ranges) => ranges.iter().any(|&(lo, hi)| lo <= frame && frame <= hi),
        }
    }

    fn record_rows(&mut self, name: &str, args: &[ArgValue], direct: Option<(&[u8], Option<i64>)>, frame: u64) {
        if self.rows_enabled() {
            self.pending_rows = Some(self.state.borrow_mut().trace_command_rows(name, args, direct));
        }
        if self.state_enabled(frame) {
            self.pending_state = Some(String::new());
        }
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
            frame,
            ..
        } = ev
        {
            self.record_rows(name, args, None, *frame);
        }
    }

    fn take_command_rows(&mut self) -> Option<String> {
        self.pending_rows.take()
    }

    fn take_command_state(&mut self) -> Option<String> {
        self.pending_state.take()?;
        Some(self.state.borrow().trace_state_snapshot())
    }

    fn apply_numbered_cg(&mut self, batch: yu_model::event::NumberedCg<'_>) {
        let frame = batch.frame;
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
        if let Some(paths) = paths {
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
        if self.state_enabled(frame) {
            self.pending_state = Some(String::new());
        }
    }

    fn apply_cgact_prebound(&mut self, call: &CgActCall<'_>) {
        let frame = call.frame;
        let trace_args = if self.rows_enabled() || self.state_enabled(frame) {
            let mut args = smallvec::SmallVec::<[ArgValue; 12]>::new();
            for index in 0..4 {
                if let Some(bytes) = call.ids[index] {
                    args.push(ArgValue {
                        slot: call.id_slots[index],
                        value: Value::Str(bytes.to_vec()),
                        reference: None,
                        offset: false,
                        compound: 0,
                    });
                }
            }
            for index in 0..4 {
                if let Some(n) = call.idnos[index] {
                    args.push(ArgValue {
                        slot: call.idno_slots[index],
                        value: Value::Int(n),
                        reference: None,
                        offset: false,
                        compound: 0,
                    });
                }
            }
            args.extend(call.params.iter().cloned());
            Some(args)
        } else {
            None
        };
        self.state.borrow_mut().apply_cgact_prebound(call);
        if let Some(args) = trace_args {
            self.record_rows("CGACT", &args, None, frame);
        }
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
        self.record_rows("CG", args, Some((id, idno)), frame);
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
        self.state.borrow_mut().on_domain(domain, name, args, frame, script, pc);
        if domain == Domain::Graphics {
            self.record_rows(name, args, None, frame);
        }
    }

    fn query(&mut self, command: &str, args: &[ArgValue]) -> Result<Value, Diag> {
        let GfxHost { state, sampler, .. } = self;
        let sampler = sampler.as_mut().map(|boxed| boxed.as_mut() as &mut dyn TextureSampler);
        state.borrow().query_info_with(command, args, sampler)
    }

    fn note_asset_size(&mut self, key: &[u8], width: u32, height: u32) {
        self.state
            .borrow_mut()
            .set_asset_size(key, crate::layer::SizeU32 { width, height });
    }

    fn note_movie(&mut self, key: &[u8], info: yu_model::event::MovieInfo) {
        self.state.borrow_mut().set_movie_meta(key, info);
    }

    fn set_pointer(&mut self, x: i64, y: i64) {
        self.state.borrow_mut().set_pointer(x, y);
    }

    fn pointer(&self) -> Option<(i64, i64)> {
        Some(self.state.borrow().pointer())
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
