use super::*;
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

    pub fn tables_mut(&mut self) -> &mut TableSet {
        #[cfg(yu_aot)]
        self.archive_compatible.take();
        &mut self.tables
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

    pub fn store_mut(&mut self) -> &mut VariableStore {
        &mut self.store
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
            crate::value::VarRef::new(crate::value::VarSpace::At, id),
            indices,
        );

        if let Some(state) = self.other.as_ref() {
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
        self.other
            .as_ref()
            .map_or(self.drop_files.len(), |state| state.drop_files.len())
    }

    #[must_use]
    pub fn drop_file(&self, index: usize) -> Option<&[u8]> {
        match self.other.as_ref() {
            Some(state) => state.drop_files.get(index).map(Vec::as_slice),
            None => self.drop_files.get(index).map(Vec::as_slice),
        }
    }

    #[must_use]
    pub fn last_text_lines(&self) -> usize {
        self.other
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
        if let Some((slot_id, st)) = &self.exec_slot {
            if slot_id == id {
                return Some(st);
            }
        }
        self.exec.get(id).map(|st| &**st)
    }

    pub(crate) fn flush_exec_slot(&mut self) {
        if let Some((id, st)) = self.exec_slot.take() {
            self.exec.insert(id, st);
        }
        self.exec_slot_seq = u64::MAX;
    }

    pub fn input_state_mut(&mut self) -> &mut InputState {
        &mut self.input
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

    pub fn sysvars(&self) -> &crate::sysvar_abi::SysVarTable {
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
                self.tables.boot.config.version,
                self.tables.boot.config.width,
                self.tables.boot.config.height
            ),
            format!(
                "sysvars: {} entries <- fixed {} ABI",
                self.tables.boot.sysvars.len(),
                crate::sysvar_abi::ABI_VERSION
            ),
        ]
    }

    pub fn texts(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.texts
    }

    pub fn current_text(&self) -> Vec<u8> {
        self.text.bytes.clone()
    }

    pub fn text_flags(&self) -> Vec<u8> {
        self.text.flags.clone()
    }

    pub fn text_bytes(&self) -> &[u8] {
        &self.text.bytes
    }

    pub fn text_flags_ref(&self) -> &[u8] {
        &self.text.flags
    }

    pub fn text_output_mode(&self) -> u8 {
        self.text.output_mode
    }

    pub(crate) fn text_window_none(&self) -> bool {
        self.text.window().is_none()
    }

    pub(crate) fn text_line_complete_now(&self) -> bool {
        self.text.line_complete()
    }

    pub fn text_state(&self) -> crate::text::TextSnapshot {
        crate::text::TextSnapshot::from(&self.text)
    }

    pub fn text_frame(&self, since: usize) -> crate::text::TextFrame {
        self.text.text_frame(since)
    }

    pub fn text_steps_len(&self) -> usize {
        self.text.steps_len()
    }

    pub fn text_page_clear_seq(&self) -> u64 {
        self.text.page_clear_seq
    }

    pub(crate) fn text_advance_buttons(&self) -> (bool, bool) {
        (
            self.input.text_click_requested(&self.text.click_buttons),
            self.input.text_skip_requested(&self.text.skip_buttons),
        )
    }

    pub fn text_layer_id(&self) -> &[u8] {
        &self.text.layer_id
    }

    pub fn set_text_layer_probe(
        &mut self,
        probe: Option<Box<dyn FnMut(&[u8]) -> Option<(i64, i64)>>>,
    ) {
        self.text_layer_probe = probe;
    }

    #[must_use]
    pub fn translation_stats(&self) -> Option<crate::translation::TranslationStats> {
        self.translation
            .as_ref()
            .map(crate::translation::TranslationTable::stats)
    }

    #[must_use]
    pub fn translation_counts(&self) -> Option<(usize, usize, usize)> {
        self.translation.as_ref().map(|table| {
            (
                table.word_count(),
                table.scenario_count(),
                table.call_count(),
            )
        })
    }

    pub fn set_text_window(&mut self, size: Option<(i64, i64)>) {
        self.text.set_window(size);
    }

    pub fn set_text_click(&mut self, click: bool) {
        self.text.click = click;
    }

    pub(crate) fn append_text_for_script(
        &mut self,
        script_id: u32,
        bytes: &[u8],
    ) -> yu_format::Codec {
        let _ = script_id;
        let codec = self.display.codec();
        self.text.append_text_with_codec(codec, bytes);
        codec
    }

    pub(crate) fn script_text_codec(&self, _script_id: u32) -> yu_format::Codec {
        self.script_codec
    }

    pub(crate) fn name_text_codec(&self) -> yu_format::Codec {
        self.name_codec
    }

    pub(crate) fn set_text(&mut self, bytes: Vec<u8>) {
        self.text.bytes = bytes;
    }

    pub(crate) fn clear_text(&mut self) {
        self.text.clear();
    }

    pub(crate) fn set_text_flags(&mut self, bytes: Vec<u8>) {
        self.text.flags = bytes;
    }

    pub(crate) fn menu_code(&self) -> i64 {
        self.menu_code
    }

    pub fn set_menu_code(&mut self, code: i64) {
        self.menu_code = code;
    }

    pub(crate) fn window_exec(&self, which: &str) -> i64 {
        match which {
            "MAX" => self.window_exec_max,
            "MIN" => self.window_exec_min,
            "CAPTION" => self.window_exec_caption,

            _ => self.window_exec_close,
        }
    }

    pub(crate) fn set_window_exec(&mut self, which: &str, v: i64) {
        let v = i64::from(v as i8);
        match which {
            "MAX" => self.window_exec_max = v,
            "MIN" => self.window_exec_min = v,
            "CAPTION" => self.window_exec_caption = v,
            _ => self.window_exec_close = v,
        }
    }

    pub fn request_window_close(&mut self) {
        self.set_window_exec("CLOSE", 1);
    }

    pub fn request_window_maximize(&mut self) {
        self.set_window_exec("MAX", 1);
    }

    pub fn request_window_minimize(&mut self) {
        self.set_window_exec("MIN", 1);
    }

    pub fn request_window_caption(&mut self) {
        self.set_window_exec("CAPTION", 1);
    }

    pub fn pending_dialogs(&self) -> &[crate::dialog::DialogRequest] {
        &self.dialogs
    }

    pub fn dialog_of_task(&self, task: &str) -> Option<u64> {
        self.dialogs.iter().find(|d| d.task == task).map(|d| d.id)
    }

    pub fn clipboard(&self) -> &[u8] {
        &self.clipboard
    }

    pub fn set_clipboard(&mut self, bytes: Vec<u8>) {
        self.clipboard = bytes;
    }

    pub fn command_enable(&self) -> &[u8] {
        &self.command_enable
    }

    pub fn unimplemented_cmds(&self) -> &BTreeMap<String, u64> {
        &self.unimplemented_cmds
    }

    pub fn executed_commands(&self) -> u64 {
        self.executed
    }

    pub fn aot_stats(&self) -> AotStats {
        self.aot_stats
    }

    pub fn set_native_profile(&mut self, enabled: bool) {
        self.native_profile = enabled.then(Box::default);
    }

    pub fn take_native_profile(&mut self) -> Option<NativeProfile> {
        self.native_profile.as_deref_mut().map(std::mem::take)
    }

    pub fn command_hits(&self) -> &[u64] {
        &self.command_hits.by_opcode
    }

    pub fn set_unfused(&mut self, enabled: bool) {
        self.unfused = enabled;
    }

    pub fn script_slot_hits(&self) -> u64 {
        self.script_slot_hits
    }

    pub fn script_error_reported(&self) -> bool {
        self.script_error_reported
    }

    pub(crate) fn note_script_slot(&mut self) {
        self.script_slot_hits = self.script_slot_hits.saturating_add(1);
    }

    pub(crate) fn mark_script_error_reported(&mut self) {
        self.script_error_reported = true;
    }

    pub fn set_fps(&mut self, fps: u32, skip: bool) {
        self.fps = fps;
        self.skip = skip;
    }

    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }
}
