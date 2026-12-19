use yu_model::event::VmEvent;

use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::HandlerKind;
use crate::vm::Vm;

impl Vm {
    pub fn top_commands(&self, limit: usize) -> Vec<(String, u64)> {
        let mut out: Vec<(String, u64)> = self
            .command_hits
            .by_opcode
            .iter()
            .enumerate()
            .filter(|(_, hits)| **hits > 0)
            .map(|(index, hits)| {
                let name = u8::try_from(index)
                    .ok()
                    .and_then(|index| self.tables.boot.yscm.command(index))
                    .map(|decl| decl.name.clone())
                    .unwrap_or_else(|| format!("#{index}"));
                (name, *hits)
            })
            .collect();
        out.sort_by_key(|x| std::cmp::Reverse(x.1));
        out.truncate(limit);
        out
    }

    pub fn handler_kind(&self, opcode: u8) -> Option<HandlerKind> {
        self.handler_of.get(opcode as usize).copied()
    }

    pub fn take_command_hit_deltas(&mut self) -> Vec<(u8, u64)> {
        let mut out = Vec::new();
        for (index, total) in self.command_hits.by_opcode.iter().copied().enumerate() {
            let Some(mark) = self.hit_mark.get_mut(index) else {
                continue;
            };
            if total != *mark {
                let delta = total.saturating_sub(*mark);
                *mark = total;
                if let Ok(opcode) = u8::try_from(index) {
                    out.push((opcode, delta));
                }
            }
        }
        out
    }

    pub fn command_name(&self, opcode: u8) -> String {
        self.tables
            .boot
            .yscm
            .command(opcode)
            .map(|decl| decl.name.clone())
            .unwrap_or_else(|| format!("#{opcode}"))
    }

    pub fn varact_stats(&self) -> [u64; 6] {
        let other = self
            .prof
            .varact_calls
            .saturating_sub(self.prof.varact_init_calls)
            .saturating_sub(self.prof.varact_type_calls);
        [
            self.prof.varact_calls,
            self.prof.varact_init_calls,
            self.prof.varact_type_calls,
            other,
            self.restore_skips,
            self.restore_rows,
        ]
    }

    pub fn take_varact_sites(&mut self, limit: usize) -> Vec<((u32, u32), u64)> {
        let mut out: Vec<((u32, u32), u64)> = self.prof.varact_sites.iter().map(|(k, v)| (*k, *v)).collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out.truncate(limit);
        self.prof.varact_sites.clear();
        out
    }

    pub fn varact_op_stats(&self) -> ([u64; 8], u64) {
        (self.prof.varact_ops, self.prof.varact_bytes)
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
        self.prof.varact_sites.clear();
        self.prof.sites.clear();
        self.prof.varact_calls = 0;
        self.prof.varact_init_calls = 0;
        self.prof.varact_type_calls = 0;
        self.restore_skips = 0;
        self.restore_rows = 0;
        self.prof.varact_ops = [0; 8];
        self.prof.varact_bytes = 0;
    }

    pub fn take_command_profile(&mut self, limit: usize) -> (Vec<(String, u64, u64)>, u64) {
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
