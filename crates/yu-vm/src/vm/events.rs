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

    pub fn events_dropped(&self) -> u64 {
        self.events_dropped
    }

    pub fn diags(&self) -> &[Diag] {
        &self.diags
    }

    pub fn take_diags(&mut self) -> Vec<Diag> {
        std::mem::take(&mut self.diags)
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
                yu_model::event::Domain::Graphics
                    | yu_model::event::Domain::Window
                    | yu_model::event::Domain::Menu
                    | yu_model::event::Domain::System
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
        if self.compact_trace.is_some() {
            let excluded = self
                .compact_trace
                .as_ref()
                .map_or(&[][..], |c| c.excluded_slots.as_slice());
            let fp_ex = self.store.store_fingerprint_cached_excluding(excluded);
            let task_order = self.current_task_order(task);
            self.write_compact_command_state(st, task, cmd, script_id, &task_order, &fp_ex);
            return;
        }
        let fingerprint = self.store.store_fingerprint_cached();
        let generation = self.store.generation();
        let task_order = self.current_task_order(task);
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

    fn current_task_order(&self, current: &crate::task::TaskNode) -> Vec<String> {
        use crate::task::Effect;

        let mut entries: Vec<(i64, u64, String)> = Vec::new();
        if !self.scheduler.nodes().is_empty() {
            for node in self.scheduler.nodes() {
                entries.push((node.priority, node.seq, node.id.clone()));
            }
        } else {
            for view in &self.task_view {
                entries.push((view.priority, view.seq, view.id.clone()));
            }
        }
        if !entries.iter().any(|(_, _, id)| id == &current.id) {
            entries.push((current.priority, current.seq, current.id.clone()));
        }
        let mut next_seq = self.scheduler.next_seq().max(
            entries
                .iter()
                .map(|(_, seq, _)| *seq)
                .max()
                .unwrap_or(0)
                .saturating_add(1),
        );
        for effect in &self.pending_effects {
            match effect {
                Effect::SpawnTask(seed) => {
                    if let Some(entry) = entries.iter_mut().find(|(_, _, id)| id == &seed.id) {
                        entry.0 = seed.priority;
                    } else {
                        entries.push((seed.priority, next_seq, seed.id.clone()));
                        next_seq = next_seq.saturating_add(1);
                    }
                }
                Effect::SetEnabled(_, _) | Effect::RequestExtraFrame => {}
                Effect::SetActive(_, _) => {}
                Effect::FinishTask(id) => entries.retain(|(_, _, existing)| existing != id),
            }
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        entries.into_iter().map(|(_, _, id)| id).collect()
    }

    fn write_compact_command_state(
        &mut self,
        st: &ExecState,
        task: &crate::task::TaskNode,
        cmd: &Cmd,
        script_id: u32,
        task_order: &[String],
        fingerprint: &str,
    ) {
        use std::io::Write;

        let order = task_order.join("|");
        let row = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            script_id,
            cmd.pc,
            cmd.name,
            task.id,
            task.wait_frames,
            task.deadline_ms.unwrap_or(0),
            task.priority,
            task.enabled as u8,
            task.active as u8,
            task.finished as u8,
            st.if_stack.len(),
            st.loops.len(),
            st.frames.len().saturating_sub(1),
            self.now_ms,
            self.store.len(),
            fingerprint,
            order,
        );
        if let Some(compact) = self.compact_trace.as_mut() {
            let mut next = Vec::with_capacity(32 + row.len());
            next.extend_from_slice(&compact.chain);
            next.extend_from_slice(row.as_bytes());
            compact.chain = yu_model::sysvar_abi::sha256_digest(&next);
            compact.count += 1;
            if let Some(writer) = compact.writer.as_mut() {
                let _ = writer.write_all(row.as_bytes());
                if compact.count % 8192 == 0 {
                    let _ = writer.flush();
                }
            }
        }
    }
}
