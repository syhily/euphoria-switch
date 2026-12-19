mod runtime;
mod text;

use yu_model::input::InputBinding;
use yu_model::input::InputState;
use yu_model::value::Value;
use yu_model::value::VariableStore;

use crate::task::MAIN_TASK_ID;
use crate::task::Scheduler;
use crate::task::TaskView;
use crate::vm::ExecState;
use crate::vm::HostClock;
use crate::vm::HostLocalTime;
use crate::vm::HostPaths;
use crate::vm::MovieState;
use crate::vm::TableSet;
use crate::vm::Vm;
use crate::vm::take_skip_flag;

impl Vm {
    pub fn tables(&self) -> &TableSet {
        &self.tables
    }

    pub fn semantics(&self) -> crate::semantics::SemanticProfile {
        self.semantics
    }

    pub fn set_data_loose(&mut self, loose: bool) {
        self.data_loose = loose;
    }

    pub fn data_loose(&self) -> bool {
        self.data_loose
    }

    pub fn movie_mode(&self) -> bool {
        self.movie.file.is_some()
    }

    pub fn movie_state(&self) -> &MovieState {
        &self.movie
    }

    pub(crate) fn main_script_id(&self) -> Option<u32> {
        self.exec.get(MAIN_TASK_ID).map(|st| st.script_id)
    }

    pub fn scheduler(&self) -> &Scheduler {
        &self.scheduler
    }

    pub(crate) fn task_view(&self) -> &[TaskView] {
        &self.task_view
    }

    pub fn store(&self) -> &VariableStore {
        &self.store
    }

    pub(crate) fn store_mut(&mut self) -> &mut VariableStore {
        &mut self.store
    }

    pub fn write_variable(
        &mut self,
        var: yu_model::value::VarRef,
        indices: &[i64],
        value: &Value,
    ) -> Result<(), yu_diag::Diag> {
        self.store.write(var, indices, value)
    }

    pub fn declare_variable(
        &mut self,
        var: yu_model::value::VarRef,
        ty: yu_model::value::ElemType,
        dims: &[usize],
        init: &Value,
    ) {
        self.store.declare(var, ty, dims, init);
    }

    pub fn install_script_file(&mut self, id: u32, file: Box<yu_model::tables::ScriptFile>) {
        #[cfg(yu_aot)]
        self.archive_compatible.take();
        let scripts = &mut self.tables.scripts;
        scripts.resize_with(id as usize + 1, || None);
        scripts[id as usize] = Some(file);
    }

    pub fn input(&self) -> &InputState {
        &self.input
    }

    pub fn binding(&self) -> &InputBinding {
        &self.binding
    }

    pub fn fps(&self) -> u32 {
        self.fps
    }

    pub fn skip(&self) -> bool {
        self.skip
    }

    pub fn take_skip(&mut self) -> bool {
        take_skip_flag(&mut self.skip)
    }

    pub fn now_ms(&self) -> u32 {
        self.live_clock.map_or(self.now_ms, |clock| clock.now_ms())
    }

    pub fn set_live_clock(&mut self, clock: Option<HostClock>) {
        self.live_clock = clock;
    }

    pub fn tick_now_ms(&self) -> u32 {
        self.now_ms
    }

    pub fn start_ms(&self) -> u32 {
        self.start_ms
    }

    pub fn debug_sysvar(&self, id: u16, indices: &[i64]) -> Result<Value, yu_diag::Diag> {
        let st = ExecState::new(0, 0);
        let result = crate::sysvar::read(
            self,
            &st,
            yu_model::value::VarRef::new(yu_model::value::VarSpace::At, id),
            indices,
        );

        if let Some(state) = self.extensions.as_ref() {
            state.read_diags.borrow_mut().clear();
        }
        result
    }

    pub fn local_time(&self) -> Option<HostLocalTime> {
        self.local_time
    }

    pub fn debug_mode(&self) -> bool {
        self.debug_mode
    }

    pub fn argv(&self) -> &[Vec<u8>] {
        &self.argv
    }

    #[must_use]
    pub fn drop_files_len(&self) -> usize {
        self.extensions
            .as_ref()
            .map_or(self.drop_files.len(), |state| state.drop_files.len())
    }

    #[must_use]
    pub fn drop_file(&self, index: usize) -> Option<&[u8]> {
        match self.extensions.as_ref() {
            Some(state) => state.drop_files.get(index).map(Vec::as_slice),
            None => self.drop_files.get(index).map(Vec::as_slice),
        }
    }

    #[must_use]
    pub fn last_text_lines(&self) -> usize {
        self.extensions
            .as_ref()
            .map_or(self.last_text_lines, |state| state.last_text_lines)
    }

    #[must_use]
    pub fn live_tasks(&self) -> usize {
        self.scheduler.live_tasks()
    }

    pub(crate) fn current_task(&self) -> &str {
        &self.cur_task
    }

    pub fn screen(&self) -> (u32, u32) {
        self.screen
    }

    pub fn set_screen(&mut self, width: u32, height: u32) {
        self.screen = (width, height);
    }

    pub(crate) fn exec_of(&self, id: &str) -> Option<&ExecState> {
        if let Some((slot_id, st)) = &self.exec_slot
            && slot_id == id
        {
            return Some(st);
        }
        self.exec.get(id).map(|st| &**st)
    }

    pub(crate) fn flush_exec_slot(&mut self) {
        if let Some((id, st)) = self.exec_slot.take() {
            self.exec.insert(id, st);
        }
        self.exec_slot_seq = u64::MAX;
    }

    pub(crate) fn input_state_mut(&mut self) -> &mut InputState {
        &mut self.input
    }

    pub fn take_cursor_warp(&mut self) -> Option<(Option<i64>, Option<i64>)> {
        self.input.take_cursor_warp()
    }

    pub fn screen_color(&self) -> u32 {
        self.screen_color
    }

    pub fn host_paths(&self) -> &HostPaths {
        &self.paths
    }

    pub fn media_readonly(&self) -> bool {
        self.media_readonly
    }

    pub fn os_sound(&self) -> bool {
        self.os_sound
    }

    pub fn dx_mode(&self) -> u32 {
        self.dx_mode
    }

    pub fn window_init_pos(&self) -> i64 {
        self.window_init_pos
    }

    pub fn save_path_type(&self) -> i64 {
        self.save_path_type
    }

    pub fn disk_free_bytes(&self) -> Option<u64> {
        self.disk_free_bytes
    }

    pub fn text_total(&self) -> i64 {
        self.text_total
    }

    pub fn engine_version(&self) -> u32 {
        self.semantics.ysc_version
    }

    pub fn sysvars(&self) -> &yu_model::sysvar_abi::SysVarTable {
        &self.tables.boot.sysvars
    }

    pub fn table_provenance(&self) -> Vec<String> {
        vec![
            format!(
                "ysc: v{} ({} commands)",
                self.tables.boot.yscm.version,
                self.tables.boot.yscm.len()
            ),
            format!(
                "ysl: v{} ({} labels)",
                self.tables.boot.labels.version,
                self.tables.boot.labels.len()
            ),
            format!(
                "ysv: v{} ({} records)",
                self.tables.boot.vars.version,
                self.tables.boot.vars.records.len()
            ),
            format!(
                "yst_list: v{} ({} entries)",
                self.tables.boot.scripts.version,
                self.tables.boot.scripts.len()
            ),
            format!(
                "yscfg: v{} ({}x{})",
                self.tables.boot.config.version, self.tables.boot.config.width, self.tables.boot.config.height
            ),
            format!(
                "sysvars: {} entries <- fixed {} ABI",
                self.tables.boot.sysvars.len(),
                yu_model::sysvar_abi::ABI_VERSION
            ),
        ]
    }
}
