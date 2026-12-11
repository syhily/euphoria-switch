pub mod table {
   
    pub const MISSING: &str = "table.missing";
   
    pub const INCOMPLETE: &str = "table.incomplete";
   
    pub const BAD_MAGIC: &str = "table.bad_magic";
   
    pub const VERSION: &str = "table.version";
   
    pub const REFERENCE: &str = "table.reference";
   
    pub const UNSUPPORTED: &str = "table.unsupported";
   
    pub const FALLBACK: &str = "table.fallback";
}

pub mod fmt {
   
    pub const LAYOUT: &str = "fmt.layout";
   
    pub const OUT_OF_BOUNDS: &str = "fmt.out_of_bounds";
   
    pub const RECORD: &str = "fmt.record";
   
    pub const UNSUPPORTED: &str = "fmt.unsupported";
}

pub mod rt {
   
    pub const CMD_UNIMPLEMENTED: &str = "rt.cmd.unimplemented";
   
   
    pub const CMD_ALIGNED_STUB: &str = "rt.cmd.aligned_stub";
   
    pub const CMD_UNKNOWN: &str = "rt.cmd.unknown";
   
    pub const CMD_WINDOWS: &str = "rt.cmd.windows";
   
    pub const CMD_SLOT: &str = "rt.cmd.slot";
   
    pub const TASK: &str = "rt.task";
   
    pub const SCRIPT_POS: &str = "rt.scriptpos";
   
    pub const NESTING: &str = "rt.nesting";
   
    pub const LABEL: &str = "rt.label";
   
    pub const VAR_UNDECLARED: &str = "rt.var.undeclared";
   
    pub const VAR_SHAPE: &str = "rt.var.shape";
   
    pub const VAR_TYPE: &str = "rt.var.type";
   
    pub const EXPR_MALFORMED: &str = "rt.expr.malformed";
   
   
   
   
    pub const WINDOW_LENGTH_STALE: &str = "rt.window.length_stale";
   
    pub const EXPR_UNSUPPORTED: &str = "rt.expr.unsupported";
   
    pub const EXPR_DIV_ZERO: &str = "rt.expr.div_zero";
   
    pub const SYSVAR_UNIMPLEMENTED: &str = "rt.sysvar.unimplemented";
   
    pub const SYSVAR_READONLY: &str = "rt.sysvar.readonly";
   
    pub const SYSVAR_WRITE: &str = "rt.sysvar.write";
   
   
    pub const SYSVAR_COMPAT: &str = "rt.sysvar.compat";
   
    pub const SCRIPT_ERROR: &str = "rt.script.error";
   
    pub const INTERNAL: &str = "rt.internal";
   
    pub const UNDETERMINED: &str = "rt.undetermined";
   
    pub const MOVIE_ASSET: &str = "rt.movie.asset";
   
    pub const MOVIE_FILE: &str = "rt.movie.file";
   
    pub const MOVIE_PLAYBACK: &str = "rt.movie.playback";
   
    pub const CSV: &str = "rt.csv";
   
    pub const TEXT_FLAG: &str = "rt.text.flag";
   
    pub const TEXT_LAYER: &str = "rt.text.layer";
   
    pub const TEXT_FILE: &str = "rt.text.file";
   
    pub const TEXT_FILE_LINES: &str = "rt.text.file.lines";
   
   
    pub const TEXT_OUT_LIMIT: &str = "rt.text.out.limit";
   
    pub const PRODUCT_TRACE: &str = "rt.product.trace";
   
    pub const PARAM_SLOT_TRACE: &str = "rt.param.slot";
   
    pub const MEM_TRACE: &str = "rt.mem.trace";
   
    pub const FILEINFO_TRACE: &str = "rt.fileinfo.trace";
   
    pub const SYSTEM_TRACE: &str = "rt.system.trace";
}

pub const ALL_CODES: &[&str] = &[
    table::MISSING,
    table::INCOMPLETE,
    table::BAD_MAGIC,
    table::VERSION,
    table::REFERENCE,
    table::UNSUPPORTED,
    table::FALLBACK,
    fmt::LAYOUT,
    fmt::OUT_OF_BOUNDS,
    fmt::RECORD,
    fmt::UNSUPPORTED,
    rt::CMD_UNIMPLEMENTED,
    rt::CMD_UNKNOWN,
    rt::CMD_WINDOWS,
    rt::CMD_SLOT,
    rt::TASK,
    rt::SCRIPT_POS,
    rt::NESTING,
    rt::LABEL,
    rt::VAR_UNDECLARED,
    rt::VAR_SHAPE,
    rt::VAR_TYPE,
    rt::EXPR_MALFORMED,
    rt::EXPR_UNSUPPORTED,
    rt::EXPR_DIV_ZERO,
    rt::SYSVAR_UNIMPLEMENTED,
    rt::SYSVAR_READONLY,
    rt::SYSVAR_WRITE,
    rt::SCRIPT_ERROR,
    rt::INTERNAL,
    rt::UNDETERMINED,
    rt::MOVIE_ASSET,
    rt::MOVIE_FILE,
    rt::MOVIE_PLAYBACK,
    rt::CSV,
    rt::TEXT_FLAG,
    rt::TEXT_LAYER,
    rt::TEXT_FILE,
    rt::TEXT_FILE_LINES,
    rt::TEXT_OUT_LIMIT,
    rt::PRODUCT_TRACE,
    rt::PARAM_SLOT_TRACE,
    rt::MEM_TRACE,
    rt::FILEINFO_TRACE,
    rt::SYSTEM_TRACE,
];

pub fn is_registered(code: &str) -> bool {
    ALL_CODES.contains(&code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn codes_are_unique_and_namespaced() {
        let mut seen = BTreeSet::new();
        for code in ALL_CODES {
            assert!(seen.insert(*code), "duplicate code: {code}");
            assert!(
                code.starts_with("table.") || code.starts_with("fmt.") || code.starts_with("rt."),
                "code lacks yu-rt namespace: {code}"
            );
        }
    }
}
