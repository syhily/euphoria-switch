use yu_diag::Diag;

use crate::event::ArgValue;
use crate::event::CapturedImage;
use crate::event::Domain;
use crate::event::message::VmEvent;
use crate::event::movie::MovieInfo;
use crate::event::movie::NumberedCg;
use crate::value::Value;

pub trait GraphicsHost {
    fn apply_event(&mut self, ev: &VmEvent);

    fn take_command_rows(&mut self) -> Option<String> {
        None
    }

    fn take_command_state(&mut self) -> Option<String> {
        None
    }

    fn apply_numbered_cg(&mut self, batch: NumberedCg<'_>) {
        let mut id = batch.prefix.to_vec();
        for (i, name) in batch.names.iter().enumerate() {
            id.truncate(batch.prefix.len());
            id.extend_from_slice(name);
            id.extend_from_slice(batch.suffix);
            let arg = ArgValue::new(batch.slot, Value::Int(i as i64 + 1));
            self.apply_cg(&id, None, &[arg], batch.frame, Some(batch.script), Some(batch.pc));
        }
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
        let mut all = Vec::with_capacity(args.len() + 2);
        all.push(ArgValue::new(0, Value::Str(id.to_vec())));
        if let Some(n) = idno {
            all.push(ArgValue::new(1, Value::Int(n)));
        }
        all.extend_from_slice(args);
        self.apply_domain(Domain::Graphics, "CG", &all, frame, script, pc);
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
        self.apply_event(&VmEvent::DomainCall {
            frame,
            domain,
            name: name.to_string(),
            args: args.to_vec(),
            script,
            pc,
        });
    }

    fn query(&mut self, command: &str, args: &[ArgValue]) -> Result<Value, Diag>;

    fn note_asset_size(&mut self, _key: &[u8], _width: u32, _height: u32) {}

    fn note_movie(&mut self, _key: &[u8], _info: MovieInfo) {}

    fn set_pointer(&mut self, _x: i64, _y: i64) {}

    fn pointer(&self) -> Option<(i64, i64)> {
        None
    }

    fn capture_layer(&mut self, _id: &[u8]) -> Result<Option<CapturedImage>, Diag> {
        Ok(None)
    }

    fn restore_layer(&mut self, _id: &[u8], _image: &CapturedImage) -> Result<bool, Diag> {
        Ok(false)
    }
}
