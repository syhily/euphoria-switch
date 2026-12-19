use yu_diag::Boundary;
use yu_diag::Diag;
use yu_model::code;
use yu_model::diag;
use yu_model::event::VmEvent;

use crate::task::Effect;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;

impl Vm {
    pub fn events(&self) -> &[VmEvent] {
        &self.events
    }

    pub fn take_events(&mut self) -> Vec<VmEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn drain_events(&mut self, out: &mut Vec<VmEvent>) {
        out.append(&mut self.events);
    }

    pub fn events_dropped(&self) -> u64 {
        self.events_dropped
    }

    pub fn event_jsonl(&self) -> String {
        yu_model::json::to_jsonl(&self.events)
    }

    pub fn diags(&self) -> &[Diag] {
        &self.diags
    }

    pub fn take_diags(&mut self) -> Vec<Diag> {
        std::mem::take(&mut self.diags)
    }

    pub fn clear_diags(&mut self) {
        self.diags.clear();
    }

    pub fn script_errors(&self) -> &[String] {
        &self.script_errors
    }

    pub(crate) fn emit_domain(
        &mut self,
        domain: yu_model::event::Domain,
        name: impl Into<String>,
        args: Vec<yu_model::event::ArgValue>,
    ) {
        let frame = self.frame();
        let script = Some(self.cur_script);
        let pc = Some(self.cur_pc);
        self.emit(VmEvent::DomainCall {
            frame,
            domain,
            name: name.into(),
            args,
            script,
            pc,
        });
    }

    pub(crate) fn emit_domain_borrowed(
        &mut self,
        domain: yu_model::event::Domain,
        name: &str,
        args: Vec<yu_model::event::ArgValue>,
    ) {
        if !self.record_events
            && matches!(
                domain,
                yu_model::event::Domain::Graphics | yu_model::event::Domain::Window
            )
            && self.graphics_host.is_some()
        {
            let frame = self.frame;
            let script = Some(self.cur_script);
            let pc = Some(self.cur_pc);
            if let Some(host) = self.graphics_host.as_mut() {
                host.apply_domain(domain, name, &args, frame, script, pc);
            }
            return;
        }
        self.emit_domain(domain, name, args);
    }

    pub(crate) fn emit_domain_slice(
        &mut self,
        domain: yu_model::event::Domain,
        name: &str,
        args: &[yu_model::event::ArgValue],
    ) {
        let frame = self.frame;
        let script = Some(self.cur_script);
        let pc = Some(self.cur_pc);
        if let Some(host) = self.graphics_host.as_mut() {
            host.apply_domain(domain, name, args, frame, script, pc);
        }
    }

    pub(crate) fn emit_flow(&mut self, ev: VmEvent) {
        if self.record_events {
            self.emit(ev);
        }
    }

    pub(crate) fn emit_diag(&mut self, d: Diag) {
        self.diags.push(d);
    }

    pub(crate) fn report(&mut self, d: Diag) {
        let d = self.locate(d);
        let code = d.code.to_string();
        let detail = d.detail.clone();
        self.emit(VmEvent::Diag {
            frame: self.frame,
            code,
            detail,
        });
        self.emit_diag(d);
    }

    pub(crate) fn report_unimplemented(&mut self, name: &str, detail: &str) {
        match self.unimplemented_cmds.get_mut(name) {
            Some(hit) => *hit += 1,
            None => {
                self.unimplemented_cmds.insert(name.to_string(), 1);
            }
        }
        if !self.unimplemented_reported.contains(name) {
            self.unimplemented_reported.insert(name.to_string());
            self.report(diag::cmd_unimplemented(name, detail.to_string()));
        }
    }

    pub(crate) fn report_unimplemented_variant(&mut self, command: &str, variant: &str, detail: &str) {
        match self.unimplemented_cmds.get_mut(command) {
            Some(hit) => *hit += 1,
            None => {
                self.unimplemented_cmds.insert(command.to_string(), 1);
            }
        }
        let key = format!("{command}/{variant}");
        if self.unimplemented_reported.insert(key) {
            self.report(diag::cmd_unimplemented(command, detail.to_string()));
        }
    }

    pub(crate) fn report_aligned_stub(&mut self, name: &str, detail: &str) {
        if !self.aligned_stub_reported.contains(name) {
            self.aligned_stub_reported.insert(name.to_string());
            self.report(diag::info(
                code::rt::CMD_ALIGNED_STUB,
                Boundary::Script,
                format!("{name}: {detail}"),
            ));
        }
    }

    pub(crate) fn note_unimplemented(&mut self, name: &str) {
        match self.unimplemented_cmds.get_mut(name) {
            Some(hit) => *hit += 1,
            None => {
                self.unimplemented_cmds.insert(name.to_string(), 1);
            }
        }
    }

    pub(crate) fn emit_command_state(
        &mut self,
        st: &ExecState,
        task: &crate::task::TaskNode,
        cmd: &Cmd,
        script_id: u32,
    ) {
        let generation = self.store.generation();
        let fingerprint = match &self.command_state_fingerprint {
            Some((cached_generation, fingerprint)) if *cached_generation == generation => fingerprint.clone(),
            _ => {
                let fingerprint = self.store.store_fingerprint();
                self.command_state_fingerprint = Some((generation, fingerprint.clone()));
                fingerprint
            }
        };
        let mut task_order: Vec<String> = self.scheduler.nodes().iter().map(|node| node.id.clone()).collect();
        if task_order.is_empty() {
            task_order = self.task_view.iter().map(|view| view.id.clone()).collect();
        }
        if task_order.is_empty() {
            task_order.push(task.id.clone());
        }
        self.emit(VmEvent::CommandState {
            frame: self.frame,
            script: script_id,
            pc: cmd.pc,
            name: cmd.name.clone(),
            task: task.id.clone(),
            wait_frames: task.wait_frames,
            deadline_ms: task.deadline_ms,
            priority: task.priority,
            enabled: task.enabled,
            active: task.active,
            finished: task.finished,
            task_order,
            if_depth: st.if_stack.len(),
            loop_depth: st.loops.len(),
            gosub_depth: st.frames.len().saturating_sub(1),
            now_ms: self.now_ms,
            store_slots: self.store.len(),
            store_generation: generation,
            store_fingerprint: fingerprint,
        });
    }

    pub(crate) fn push_effect(&mut self, e: Effect) {
        self.pending_effects.push(e);
    }
}
