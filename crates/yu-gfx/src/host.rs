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
    fn capture(&mut self, state: &mut GfxState, id: &[u8]) -> Result<Option<CapturedImage>, Diag>;

    fn restore(&mut self, state: &mut GfxState, id: &[u8], image: &CapturedImage) -> Result<bool, Diag>;
}

pub struct GfxHost {
    state: Rc<RefCell<GfxState>>,
    sampler: Option<Box<dyn TextureSampler>>,
    capture: Option<Box<dyn LayerCapture>>,
}

impl GfxHost {
    pub fn new(state: Rc<RefCell<GfxState>>) -> Self {
        Self {
            state,
            sampler: None,
            capture: None,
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
    }

    fn apply_numbered_cg(&mut self, batch: yu_model::event::NumberedCg<'_>) {
        self.state.borrow_mut().apply_numbered_cg(batch);
    }

    fn apply_cgact_prebound(&mut self, call: &CgActCall<'_>) {
        self.state.borrow_mut().apply_cgact_prebound(call);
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
    }

    fn query(&mut self, command: &str, args: &[ArgValue]) -> Result<Value, Diag> {
        let GfxHost { state, sampler, .. } = self;
        let sampler = sampler.as_mut().map(|boxed| boxed.as_mut() as &mut dyn TextureSampler);
        state.borrow_mut().query_info_with(command, args, sampler)
    }

    fn note_asset_size(&mut self, key: &[u8], width: u32, height: u32) {
        self.state
            .borrow_mut()
            .set_asset_size(key, crate::layer::SizeU32 { width, height });
    }

    fn set_vertical_text(&mut self, active: bool) {
        self.state.borrow_mut().text.set_vertical_text(active);
    }

    fn note_movie(&mut self, key: &[u8], info: yu_model::event::MovieInfo) {
        self.state.borrow_mut().set_movie_meta(key, info);
    }

    fn set_pointer(&mut self, x: i64, y: i64) {
        self.state.borrow_mut().pointer_state.set_pointer(x, y);
    }

    fn pointer(&self) -> Option<(i64, i64)> {
        Some(self.state.borrow().pointer_state.pointer())
    }

    fn capture_layer(&mut self, id: &[u8]) -> Result<Option<CapturedImage>, Diag> {
        let GfxHost { state, capture, .. } = self;
        match capture {
            Some(capture) => {
                let mut state = state.borrow_mut();
                capture.capture(&mut state, id)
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
