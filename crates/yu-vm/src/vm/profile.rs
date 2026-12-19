use yu_model::event::VmEvent;

use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::HandlerKind;
pub use crate::vm::profiler::VaractOpStats;

pub type CommandProfile = (Vec<(String, u64, u64)>, u64);
use crate::vm::Vm;

impl Vm {
    pub fn handler_kind(&self, opcode: u8) -> Option<HandlerKind> {
        self.handler_of.get(opcode as usize).copied()
    }

    pub fn varact_op_stats(&self) -> VaractOpStats {
        VaractOpStats {
            ops: self.prof.varact_ops,
            bytes: self.prof.varact_bytes,
        }
    }

    pub fn set_command_profile_sample(&mut self, sample: u64) {
        self.prof.sample = sample.max(1);
    }

    pub fn set_command_profile(&mut self, on: bool) {
        self.prof.commands = on;
    }

    pub fn reset_command_profile(&mut self) {
        self.prof.ns.fill(0);
        self.prof.hits.fill(0);
        self.prof.calls = 0;
        self.prof.sites.clear();
        self.prof.varact_ops = [0; 8];
        self.prof.varact_bytes = 0;
    }

    pub fn take_command_profile(&mut self, limit: usize) -> CommandProfile {
        let total_ns = self.prof.ns.iter().copied().fold(0u64, u64::saturating_add);
        let mut rows: Vec<(String, u64, u64)> = self
            .prof
            .ns
            .iter()
            .enumerate()
            .filter(|(_, ns)| **ns > 0)
            .map(|(index, ns)| {
                let name = u8::try_from(index)
                    .ok()
                    .and_then(|index| self.tables.boot.yscm.command(index))
                    .map(|decl| decl.name.clone())
                    .unwrap_or_else(|| format!("#{index}"));
                let hits = self.prof.hits.get(index).copied().unwrap_or(0);
                (name, hits, *ns)
            })
            .collect();
        rows.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        rows.truncate(limit);
        self.prof.ns.fill(0);
        self.prof.hits.fill(0);
        self.prof.calls = 0;
        (rows, total_ns)
    }

    pub fn set_pump_profile(&mut self, enabled: bool) {
        self.scheduler.set_pump_profile(enabled);
    }

    pub fn set_pump_cap(&mut self, cap: Option<usize>) {
        self.scheduler.set_pump_cap(cap);
    }

    pub(crate) fn record_command(&mut self, st: &ExecState, cmd: &Cmd, args: Vec<yu_model::event::ArgValue>) {
        self.command_hits.add(cmd.opcode, 1);
        if !self.record_events {
            return;
        }
        self.executed += 1;
        self.emit(VmEvent::Command {
            frame: self.frame,
            script: st.script_id,
            pc: cmd.pc,
            name: cmd.name.clone(),
            args,
        });
    }
}
