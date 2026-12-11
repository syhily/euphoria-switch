use yu_log::{Boundary, Diag, Loc, Severity};

pub mod code {
   
    pub const COMMAND_UNIMPLEMENTED: &str = "gfx.command.unimplemented";
   
    pub const COMMAND_UNKNOWN: &str = "gfx.command.unknown";
   
    pub const ARG_MISSING: &str = "gfx.arg.missing";
   
    pub const ARG_TYPE: &str = "gfx.arg.type";
   
    pub const LAYER_MISSING: &str = "gfx.layer.missing";
   
    pub const LAYER_INVALID_ID: &str = "gfx.layer.invalid_id";
   
   
   
   
   
   
   
   
    pub const LAYER_ALREADY_ABSENT: &str = "gfx.layer.already_absent";
   
    pub const LAYER_KIND: &str = "gfx.layer.kind";
   
    pub const TEXTURE_MISSING: &str = "gfx.texture.missing";
   
    pub const BLEND_UNSUPPORTED: &str = "gfx.blend.unsupported";
   
    pub const BLEND_UNVERIFIED: &str = "gfx.blend.unverified";
   
    pub const TRANSITION_UNSUPPORTED: &str = "gfx.transition.unsupported";
   
    pub const MASK_UNSUPPORTED: &str = "gfx.mask.unsupported";
   
    pub const IMAGE_RID_UNSUPPORTED: &str = "gfx.image.rid.unsupported";
   
    pub const PERF: &str = "gfx.perf";
   
   
    pub const AFFINE_UNVERIFIED: &str = "gfx.affine.unverified";
   
   
    pub const AFFINE_EFFECT_UNVERIFIED: &str = "gfx.affine.effect-unverified";
   
    pub const GROUP_UNSUPPORTED: &str = "gfx.group.unsupported";
   
    pub const COPY_UNSUPPORTED: &str = "gfx.copy.unsupported";
   
    pub const PARTS_UNSUPPORTED: &str = "gfx.parts.unsupported";
   
    pub const IMAGEOP_UNSUPPORTED: &str = "gfx.imageop.unsupported";
   
    pub const TEXT_UNSUPPORTED: &str = "gfx.text.unsupported";
   
   
   
   
   
   
   
    pub const TEXT_EMPTY: &str = "gfx.text.empty";
   
   
   
   
    pub const TEXT_IMAGE_GLYPH: &str = "gfx.text.image_glyph";
   
    pub const PARAM_NONVISUAL: &str = "gfx.param.nonvisual";
   
    pub const IMAGE_SIZE_UNSUPPORTED: &str = "gfx.image.size.unsupported";
   
    pub const WINDOW_UNSUPPORTED: &str = "gfx.window.unsupported";
   
    pub const LOG_TRUNCATED: &str = "gfx.log.truncated";
   
    pub const INFO_MULTI: &str = "gfx.info.multi";
   
    pub const INFO_MISSING: &str = "gfx.info.missing";
   
    pub const INFO_UNSUPPORTED: &str = "gfx.info.unsupported";
   
    pub const INFO_ASSET_SIZE: &str = "gfx.info.asset_size";
   
    pub const INTERNAL: &str = "gfx.internal";
   
    pub const TABLE_MISSING: &str = "gfx.table.missing";
   
    pub const CONFIG_PROBE_ORDER_MISSING: &str = "gfx.config.probe_order_missing";
   
    pub const COPY_NO_BACKBUFFER: &str = "gfx.copy.source.no_backbuffer";
   
    pub const COPY_SOURCE_GONE: &str = "gfx.copy.source.gone";
   
   
    pub const COPY_SNAPSHOT_MISSING: &str = "gfx.copy.source.snapshot_missing";
}

pub fn fatal(code: &'static str, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Fatal, Boundary::Domain).with_detail(detail)
}

pub fn recoverable(code: &'static str, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Recoverable, Boundary::Domain).with_detail(detail)
}

pub fn unimplemented(code: &'static str, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Unimplemented, Boundary::Domain).with_detail(detail)
}

pub fn info(code: &'static str, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Info, Boundary::Domain).with_detail(detail)
}

pub fn verbose(code: &'static str, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Verbose, Boundary::Domain).with_detail(detail)
}

pub fn at_command(mut diag: Diag, frame: u64, command: &str) -> Diag {
    diag.where_ = Loc::script(
        format!("gfx@frame{frame}"),
        None,
        0,
        Some(command.to_string()),
    );
    diag
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DiagAt {
   
    pub script: String,
    pub pc: u32,
    pub cmd: Option<String>,
}

impl DiagAt {
    pub fn display(&self) -> String {
        format!("{} pc{}", self.script, self.pc)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameDiag {
    pub code: String,
    pub severity: &'static str,
    pub command: String,
    pub detail: String,
   
    pub count: u32,
   
   
   
    pub at: Vec<DiagAt>,
   
    pub at_more: u64,
}

pub const MAX_FRAME_AT: usize = 8;

impl FrameDiag {
    pub fn new(
        code: impl Into<String>,
        severity: Severity,
        command: &str,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            severity: severity.as_str(),
            command: command.to_string(),
            detail: detail.into(),
            count: 1,
            at: Vec::new(),
            at_more: 0,
        }
    }

   
    pub fn push_at(&mut self, at: &DiagAt) {
        if self.at.contains(at) {
            return;
        }
        if self.at.len() < MAX_FRAME_AT {
            self.at.push(at.clone());
        } else {
            self.at_more += 1;
        }
    }

   
    pub fn at_display(&self) -> String {
        let mut parts: Vec<String> = self.at.iter().map(|a| a.display()).collect();
        if self.at_more > 0 {
            parts.push(format!("+{}", self.at_more));
        }
        parts.join(",")
    }
}
