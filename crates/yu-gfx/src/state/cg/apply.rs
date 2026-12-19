use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::layer::TextureRef;
use crate::path;
use crate::state::GfxState;
use crate::state::frame::FastCg;
use crate::state::query::int_arg;
use crate::state::take_file;

impl GfxState {
    pub fn apply_cg_parts(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        args: &[ArgValue],
        frame: u64,
        script: Option<u32>,
        pc: Option<u32>,
    ) {
        self.frame = frame;
        match self.try_apply_cg_fast(id, idno, args) {
            FastCg::NoOp => return,
            FastCg::Changed => {
                self.invalidate_frame();
                return;
            }
            FastCg::Miss => {}
        }
        self.invalidate_frame();
        self.cur_call = script.zip(pc);
        self.cur_call_cmd.clear();
        self.cur_call_cmd.push_str("CG");
        let mut params: smallvec::SmallVec<[(std::rc::Rc<str>, EngineValue, bool); 8]> = smallvec::SmallVec::new();
        let mut compound: smallvec::SmallVec<[(std::rc::Rc<str>, u8); 8]> = smallvec::SmallVec::new();
        for a in args {
            let Some(name) = self.cg_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CG", a.slot);
                continue;
            };
            if a.compound > 2 {
                compound.push((name.clone(), a.compound));
            }
            params.push((name, EngineValue::from_value(&a.value), a.offset));
        }
        self.apply_cg_resolved_with_compound(id, idno, &params, &compound);
        self.cur_call = None;
    }

    pub(crate) fn apply_cg(&mut self, args: &[ArgValue]) {
        let mut id: Option<&[u8]> = None;
        let mut idno: Option<i64> = None;

        let mut params: smallvec::SmallVec<[(std::rc::Rc<str>, EngineValue, bool); 8]> = smallvec::SmallVec::new();
        let mut compound: smallvec::SmallVec<[(std::rc::Rc<str>, u8); 8]> = smallvec::SmallVec::new();
        for a in args {
            let Some(name) = self.cg_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CG", a.slot);
                continue;
            };
            if a.compound > 2 {
                compound.push((name.clone(), a.compound));
            }
            match &*name {
                "ID" => match &a.value {
                    Value::Str(b) => id = Some(b.as_slice()),
                    _ => self.arg_type("CG", "ID", "string", &a.value),
                },
                "IDNO" => match int_arg(&a.value) {
                    Some(n) => idno = Some(n),
                    None => self.arg_type("CG", "IDNO", "integer", &a.value),
                },
                _ => params.push((name, EngineValue::from_value(&a.value), a.offset)),
            }
        }
        let Some(id) = id else {
            self.push_diag(
                "CG",
                error::recoverable(error::code::ARG_MISSING, "CG missing ID (cannot locate the layer)"),
            );
            return;
        };
        self.apply_cg_resolved_with_compound(id, idno, &params, &compound);
    }

    pub fn apply_cg_resolved(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        params: &[(std::rc::Rc<str>, EngineValue, bool)],
    ) {
        self.apply_cg_resolved_with_compound(id, idno, params, &[]);
    }

    pub(crate) fn apply_cg_resolved_with_compound(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        params: &[(std::rc::Rc<str>, EngineValue, bool)],
        compound: &[(std::rc::Rc<str>, u8)],
    ) {
        if path::space_error(id) {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::LAYER_INVALID_ID,
                    format!(
                        "ID `{}` holds a space (classifier error 100242): command skipped",
                        String::from_utf8_lossy(id)
                    ),
                ),
            );
            return;
        }
        let mut file_diags = Vec::new();
        let mut file = take_file(params, &mut file_diags);

        let empty_file = matches!(&file, Some(TextureRef::SolidBlack1x1));
        let dir_shaped_file = matches!(&file, Some(TextureRef::Asset(k))
            if k.last().is_some_and(|b| *b == b'/' || *b == 0x5c));
        if dir_shaped_file {
            file = Some(TextureRef::SolidBlack1x1);
        }
        let trailing = id.ends_with(b"/");
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        let is_dir = path::normalize_into(id, idno, trailing, &mut path_buf);
        for d in file_diags {
            self.push_diag("CG", d);
        }

        let (existing, parsed_path) = match self.nodes.get(path_buf.as_slice()) {
            Some(node) => (Some(node.layer.is_group()), node.layer.id.clone()),
            None => (None, LayerId::from_slice(&path_buf)),
        };
        let parsed = path::ParsedPath {
            path: parsed_path,
            is_dir,
        };
        if !self.parent_group_exists(&parsed.path) {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!(
                        "layer `{}`'s parent set does not exist or is not a layer group (engine error 0x18786): command rejected and nothing created",
                        parsed.path.display()
                    ),
                ),
            );
            return;
        }
        if is_dir {
            self.apply_cg_group(&parsed.path, existing, file.is_some(), params, compound);
            return;
        }
        if existing == Some(true) {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::LAYER_KIND,
                    format!(
                        "`{}` is already a layer group; cannot be used as an image layer",
                        parsed.path.display()
                    ),
                ),
            );
            return;
        }
        self.apply_cg_image(super::image::CgImageRequest {
            path: &parsed.path,
            existing,
            file,
            empty_file,
            dir_shaped_file,
            params,
            compound,
        });
    }

    pub fn apply_numbered_cg(&mut self, batch: yu_model::event::NumberedCg<'_>) {
        let property = self
            .cg_names
            .get(usize::from(batch.slot))
            .and_then(Option::as_ref)
            .filter(|name| matches!(name.as_ref(), "LINT" | "LINT2"))
            .cloned();
        let simple_prefix = !batch.prefix.is_empty()
            && !batch.prefix.starts_with(b":")
            && !batch.prefix.contains(&b'/')
            && !batch.suffix.contains(&b'/')
            && batch.suffix.last().is_some_and(u8::is_ascii_digit);
        let mut path = Vec::with_capacity(64);
        path.extend_from_slice(b":/W0/");
        let base = path.len();
        path.extend_from_slice(batch.prefix);
        let start = path.len();
        if !batch.names.is_empty() {
            self.frame = batch.frame;
        }
        let mut changed = false;
        for (i, name) in batch.names.iter().enumerate() {
            path.truncate(start);
            path.extend_from_slice(name);
            path.extend_from_slice(batch.suffix);
            let value = (i + 1) as i64;
            if let Some(property) = &property
                && simple_prefix
                && !name.contains(&b'/')
                && let Some(node) = self.nodes.get_mut(path.as_slice()).filter(|n| n.accepts_fast_cg(false))
            {
                changed |= matches!(node.set_number(property, value), FastCg::Changed);
                continue;
            }
            if changed {
                self.invalidate_frame();
                changed = false;
            }
            let arg = ArgValue::new(batch.slot, Value::Int(value));
            self.apply_cg_parts(
                &path[base..],
                None,
                &[arg],
                batch.frame,
                Some(batch.script),
                Some(batch.pc),
            );
        }
        if changed {
            self.invalidate_frame();
        }
    }
}
