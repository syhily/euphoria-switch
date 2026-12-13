use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use yu_log::Diag;
use yu_rt::event::{ArgValue, CapturedImage, Domain, GraphicsHost, MovieInfo, NumberedCg, VmEvent};
use yu_rt::value::Value;
use yu_rt::Vm;

#[derive(Debug, Default, PartialEq)]
pub struct HostCost {
    pub calls: u64,
    pub items: u64,
    pub elapsed: Duration,
}

pub type GraphicsProfile = BTreeMap<&'static str, HostCost>;

struct TimedHost {
    host: Box<dyn GraphicsHost>,
    costs: Rc<RefCell<GraphicsProfile>>,
}

pub(crate) fn attach(vm: &mut Vm) -> Rc<RefCell<GraphicsProfile>> {
    let host = vm.take_graphics_host().expect("engine graphics host");
    let costs = Rc::new(RefCell::new(GraphicsProfile::new()));
    vm.set_graphics_host(Box::new(TimedHost {
        host,
        costs: costs.clone(),
    }));
    costs
}

impl TimedHost {
    fn measure<T>(&mut self, key: &'static str, items: usize, run: impl FnOnce(&mut dyn GraphicsHost) -> T) -> T {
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

impl GraphicsHost for TimedHost {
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

    fn capture_layer(&mut self, id: &[u8]) -> Result<Option<CapturedImage>, Diag> {
        self.measure("capture", 1, |host| host.capture_layer(id))
    }

    fn restore_layer(&mut self, id: &[u8], image: &CapturedImage) -> Result<bool, Diag> {
        self.measure("restore", 1, |host| host.restore_layer(id, image))
    }
}
