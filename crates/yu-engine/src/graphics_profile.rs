use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;
use std::time::Instant;

use yu_diag::Diag;
use yu_model::event::ArgValue;
use yu_model::event::CapturedImage;
use yu_model::event::CgActCall;
use yu_model::event::Domain;
use yu_model::event::GraphicsHost;
use yu_model::event::MovieInfo;
use yu_model::event::NumberedCg;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_vm::Vm;

#[derive(Debug, Default, PartialEq)]
pub struct HostCost {
    pub calls: u64,
    pub items: u64,
    pub elapsed: Duration,
}

pub type GraphicsProfile = BTreeMap<&'static str, HostCost>;

#[derive(Debug, PartialEq)]
pub struct PumpSample {
    pub scheduler: yu_vm::task::PumpProfile,
    pub tasks_stepped: u64,
    pub logical_frames: u32,
    pub sound: Option<GraphicsProfile>,
}

type Counters = Rc<RefCell<GraphicsProfile>>;

pub(crate) struct HostCounters {
    pub graphics: Counters,
    pub sound: Option<Counters>,
}

struct TimedHost<H: ?Sized> {
    host: Box<H>,
    costs: Counters,
}

pub(crate) fn attach(vm: &mut Vm) -> HostCounters {
    let host = vm.take_graphics_host().expect("engine graphics host");
    let graphics = Counters::default();
    vm.set_graphics_host(Box::new(TimedHost {
        host,
        costs: graphics.clone(),
    }));
    let sound = vm.take_sound_host().map(|host| {
        let costs = Counters::default();
        vm.set_sound_host(Box::new(TimedHost {
            host,
            costs: costs.clone(),
        }));
        costs
    });
    vm.set_pump_profile(true);
    HostCounters { graphics, sound }
}

impl<H: ?Sized> TimedHost<H> {
    fn measure<T>(&mut self, key: &'static str, items: usize, run: impl FnOnce(&mut H) -> T) -> T {
        let start = Instant::now();
        let result = run(self.host.as_mut());
        let elapsed = start.elapsed();
        let mut costs = self.costs.borrow_mut();
        let cost = costs.entry(key).or_default();
        cost.calls += 1;
        cost.items += items as u64;
        cost.elapsed += elapsed;
        result
    }
}

fn command(name: &str) -> &'static str {
    match name {
        "CG" => "cg",
        "CGACT" => "cgact",
        "CGEND" => "cgend",
        _ => "other_domain",
    }
}

impl yu_model::event::SoundHost for TimedHost<dyn yu_model::event::SoundHost> {
    fn advance(&mut self, now_ms: u32) {
        self.measure("advance", 1, |host| host.advance(now_ms));
    }

    fn apply_event(&mut self, event: &VmEvent) {
        let key = match event {
            VmEvent::FrameStart { .. } => "frame_start",
            VmEvent::FrameEnd { .. } => "frame_end",
            _ => "command",
        };
        self.measure(key, 1, |host| host.apply_event(event));
    }

    fn query(&mut self, command: &str, args: &[ArgValue]) -> Result<Value, Diag> {
        self.measure("query", 1, |host| host.query(command, args))
    }
}

impl GraphicsHost for TimedHost<dyn GraphicsHost> {
    fn take_command_rows(&mut self) -> Option<String> {
        self.host.take_command_rows()
    }

    fn take_command_state(&mut self) -> Option<String> {
        self.host.take_command_state()
    }

    fn apply_event(&mut self, ev: &VmEvent) {
        let key = match ev {
            VmEvent::FrameStart { .. } => "frame_start",
            VmEvent::FrameEnd { .. } => "frame_end",
            VmEvent::DomainCall { name, .. } => command(name),
            _ => "other_event",
        };
        self.measure(key, 1, |host| host.apply_event(ev));
    }

    fn apply_numbered_cg(&mut self, batch: NumberedCg<'_>) {
        self.measure("numbered_cg", batch.names.len(), |host| host.apply_numbered_cg(batch));
    }

    fn apply_cgact_prebound(&mut self, call: &CgActCall<'_>) {
        self.measure("cgact", 1, |host| host.apply_cgact_prebound(call));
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
        self.measure("cg", 1, |host| host.apply_cg(id, idno, args, frame, script, pc));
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
        self.measure(command(name), 1, |host| {
            host.apply_domain(domain, name, args, frame, script, pc)
        });
    }

    fn query(&mut self, command: &str, args: &[ArgValue]) -> Result<Value, Diag> {
        self.measure("query", 1, |host| host.query(command, args))
    }

    fn note_asset_size(&mut self, key: &[u8], width: u32, height: u32) {
        self.measure("asset_size", 1, |host| host.note_asset_size(key, width, height));
    }

    fn note_movie(&mut self, key: &[u8], info: MovieInfo) {
        self.measure("movie", 1, |host| host.note_movie(key, info));
    }

    fn set_pointer(&mut self, x: i64, y: i64) {
        self.measure("pointer", 1, |host| host.set_pointer(x, y));
    }

    fn pointer(&self) -> Option<(i64, i64)> {
        self.host.pointer()
    }

    fn capture_layer(&mut self, id: &[u8]) -> Result<Option<CapturedImage>, Diag> {
        self.measure("capture", 1, |host| host.capture_layer(id))
    }

    fn restore_layer(&mut self, id: &[u8], image: &CapturedImage) -> Result<bool, Diag> {
        self.measure("restore", 1, |host| host.restore_layer(id, image))
    }
}
