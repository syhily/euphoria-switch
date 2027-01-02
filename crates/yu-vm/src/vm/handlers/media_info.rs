mod commands;
mod info;
pub mod math3d;
mod movie;
mod movieinfo;
pub mod resolve;

use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::vm::Cmd;
use crate::vm::Vm;

impl Vm {
    pub(super) fn note_cg_asset_size(&mut self, cmd: &Cmd, args: &[ArgValue]) {
        if cmd.name != "CG" {
            return;
        }
        let Some(slot) = cmd
            .param_names
            .iter()
            .position(|p| p == "FILE")
            .and_then(|i| u8::try_from(i).ok())
        else {
            return;
        };
        self.note_cg_asset_size_slot(slot, args);
    }
    pub(in crate::vm) fn note_cg_asset_size_slot(&mut self, slot: u8, args: &[ArgValue]) {
        let key = args.iter().find(|a| a.slot == slot).and_then(|a| match &a.value {
            Value::Str(bytes) if !bytes.is_empty() => Some(bytes.clone()),
            _ => None,
        });
        let Some(key) = key else {
            return;
        };
        let (w, h) = self.resolve_asset_size(&key).unwrap_or((1, 1));
        if let Some(host) = self.hosts.graphics_host.as_mut() {
            host.note_asset_size(&key, w, h);
        }
    }
}
