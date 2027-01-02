use yu_diag::Boundary;
use yu_diag::Diag;
use yu_model::code;
use yu_model::diag;
use yu_model::event::VmEvent;

use crate::vm::Vm;

impl Vm {
    pub(crate) fn emit_domain(
        &mut self,
        domain: yu_model::event::Domain,
        name: impl Into<String>,
        args: Vec<yu_model::event::ArgValue>,
    ) {
        let frame = self.clock.frame();
        let script = Some(self.cursor.cur_script);
        let pc = Some(self.cursor.cur_pc);
        self.hosts.emit(VmEvent::DomainCall {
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
        if matches!(
            domain,
            yu_model::event::Domain::Graphics
                | yu_model::event::Domain::Window
                | yu_model::event::Domain::Menu
                | yu_model::event::Domain::System
        ) && self.hosts.graphics_host.is_some()
        {
            self.emit_domain_slice(domain, name, &args);
            return;
        }
        self.emit_domain(domain, name.to_string(), args);
    }

    pub(crate) fn emit_domain_slice(
        &mut self,
        domain: yu_model::event::Domain,
        name: &str,
        args: &[yu_model::event::ArgValue],
    ) {
        let frame = self.clock.frame;
        let script = Some(self.cursor.cur_script);
        let pc = Some(self.cursor.cur_pc);
        if let Some(host) = self.hosts.graphics_host.as_mut() {
            host.apply_domain(domain, name, args, frame, script, pc);
        }
    }

    pub(crate) fn report(&mut self, d: Diag) {
        let d = self.locate(d);
        self.outbox.emit_diag(d);
    }

    pub(crate) fn report_unimplemented(&mut self, name: &str, detail: &str) {
        if !self.reports.unimplemented_reported.contains(name) {
            self.reports.unimplemented_reported.insert(name.to_string());
            self.report(diag::cmd_unimplemented(name, detail.to_string()));
        }
    }

    pub(crate) fn report_unimplemented_variant(&mut self, command: &str, variant: &str, detail: &str) {
        let key = format!("{command}/{variant}");
        if self.reports.unimplemented_reported.insert(key) {
            self.report(diag::cmd_unimplemented(command, detail.to_string()));
        }
    }

    pub(crate) fn report_aligned_stub(&mut self, name: &str, detail: &str) {
        if !self.reports.aligned_stub_reported.contains(name) {
            self.reports.aligned_stub_reported.insert(name.to_string());
            self.report(diag::info(
                code::rt::CMD_ALIGNED_STUB,
                Boundary::Script,
                format!("{name}: {detail}"),
            ));
        }
    }
}
