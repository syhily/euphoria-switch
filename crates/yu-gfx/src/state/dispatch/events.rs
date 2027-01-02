use std::rc::Rc;

use yu_diag::Diag;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;

use crate::error;
use crate::state::GfxState;
use crate::state::dispatch::note_at;
use crate::state::text::TextPending;
use crate::state::text::text_layer_path;

impl GfxState {
    pub fn on_domain(
        &mut self,
        domain: Domain,
        name: &str,
        args: &[ArgValue],
        frame: u64,
        script: Option<u32>,
        pc: Option<u32>,
    ) {
        self.invalidate_frame();
        self.frame = frame;

        self.script.cur_call = script.zip(pc);
        self.script.cur_call_cmd.clear();
        self.script.cur_call_cmd.push_str(name);
        match domain {
            Domain::Graphics => self.dispatch(name, args),
            Domain::Window => self.dispatch_window(name, args),
            Domain::Movie => self.dispatch_movie(name, args),
            Domain::Menu => self.dispatch_menu(name, args),
            Domain::System => self.apply_system_host_command(name, args),
            _ => {}
        }
        self.script.cur_call = None;
    }

    pub fn flush_pending_ea(&mut self) {
        let mut changed = Vec::new();
        for node in self.tree.nodes.values_mut() {
            if !node.layer.has_pending_ea() {
                continue;
            }
            let layer = Rc::make_mut(&mut node.layer);
            if layer.flush_pending_ea() {
                changed.push(layer.id.clone());
            }
        }
        for id in changed {
            self.invalidate_order(&id);
        }
    }

    pub fn on_event(&mut self, ev: &VmEvent) {
        self.flush_catch_up_diags();
        self.invalidate_frame();
        match ev {
            VmEvent::FrameStart { frame } => {
                self.frame = *frame;
                self.tree.frame_start_seq = self.tree.texture_seq;

                self.diag.diags.clear();
                self.diag.last_diag_key = None;
                self.diag.diags_rev = self.diag.diags_rev.wrapping_add(1);

                self.surfaces.surfaces.borrow_mut().begin_tick();
                self.retry_deferred_ops();
            }
            VmEvent::FrameEnd { frame } => {
                self.frame = *frame;
                self.flush_pending_ea();
                self.flush_pending_removals();
                self.retire_frozen_pixels();
                self.retire_surface_versions();
                self.surfaces.surfaces.borrow_mut().end_tick();
            }
            VmEvent::Text { frame, id, bytes } => {
                self.frame = *frame;
                self.text.current_text = text_layer_path(id);
                let pending = self.text.text_pending.get_or_insert_with(TextPending::default);
                pending.bytes.extend_from_slice(bytes);

                pending.flags = None;
                pending.style = self.text.style.clone();
                pending.frame = *frame;
            }
            VmEvent::DomainCall {
                frame,
                domain,
                name,
                args,
                script,
                pc,
            } => {
                self.frame = *frame;

                self.script.cur_call = script.zip(*pc);
                self.script.cur_call_cmd.clear();
                self.script.cur_call_cmd.push_str(name);
                match domain {
                    Domain::Graphics => self.dispatch(name, args),
                    Domain::Window => self.dispatch_window(name, args),
                    Domain::Movie => self.dispatch_movie(name, args),
                    Domain::Menu => self.dispatch_menu(name, args),
                    Domain::System => self.apply_system_host_command(name, args),

                    _ => {}
                }
                self.drain_readback_failure(name);
                self.script.cur_call = None;
            }
        }
        self.drain_readback_failure("");
    }

    pub(crate) fn drain_readback_failure(&mut self, command: &str) -> bool {
        let Some(diag) = crate::surface::composite::take_readback_failure() else {
            return false;
        };
        let label = match (command, self.script.cur_call_cmd.as_str()) {
            ("", "") => std::borrow::Cow::Borrowed("CGACT"),
            ("", current) => std::borrow::Cow::Owned(current.to_string()),
            (command, _) => std::borrow::Cow::Borrowed(command),
        };
        self.push_diag(&label, diag);
        true
    }

    pub(crate) fn diag_at(&self) -> Option<error::DiagAt> {
        let (script, pc) = self.script.cur_call?;
        Some(error::DiagAt {
            script: format!("s{script}"),
            pc,
            cmd: Some(self.script.cur_call_cmd.clone()),
        })
    }

    pub fn push_diag(&mut self, command: &str, d: Diag) {
        self.diag.diags_rev = self.diag.diags_rev.wrapping_add(1);

        let same_as_last = self
            .diag
            .last_diag_key
            .as_ref()
            .is_some_and(|k| k.0 == d.code.as_ref() && k.1 == command && k.2 == d.detail);
        if same_as_last {
            let cur = self.script.cur_call;
            let label = cur.map(|(script, _)| self.script_label(script));
            if let Some(key) = self.diag.last_diag_key.as_ref()
                && let Some(existing) = self.diag.diags.get_mut(&**key)
            {
                existing.count = existing.count.saturating_add(1);

                if let (Some(label), Some((_, pc))) = (label, cur) {
                    note_at(existing, &label, pc, &self.script.cur_call_cmd);
                }
                return;
            }
        }
        let at = self.diag_at();
        let key: std::rc::Rc<(String, String, String)> =
            std::rc::Rc::new((d.code.to_string(), command.to_string(), d.detail.clone()));
        match self.diag.diags.get_mut(&*key) {
            Some(existing) => {
                existing.count = existing.count.saturating_add(1);
                if let Some(at) = at {
                    existing.push_at(&at);
                }
            }
            None => {
                let mut frame_diag = error::FrameDiag::new(d.code.to_string(), d.severity, command, d.detail.clone());
                if let Some(at) = at {
                    frame_diag.push_at(&at);
                }
                self.diag.diags.insert(std::rc::Rc::clone(&key), frame_diag);
            }
        }
        self.diag.last_diag_key = Some(key);
    }
}
