pub struct Reports {
    pub(crate) script_errors: Vec<String>,

    pub(crate) script_error_reported: bool,

    pub(crate) unimplemented_reported: std::collections::BTreeSet<String>,

    pub(crate) aligned_stub_reported: std::collections::BTreeSet<String>,

    pub(crate) taskinfo_type_reported: std::collections::BTreeSet<String>,
}

impl Reports {
    pub fn script_errors(&self) -> &[String] {
        &self.script_errors
    }
    pub(crate) fn script_error_reported(&self) -> bool {
        self.script_error_reported
    }
    pub(crate) fn mark_script_error_reported(&mut self) {
        self.script_error_reported = true;
    }
}
