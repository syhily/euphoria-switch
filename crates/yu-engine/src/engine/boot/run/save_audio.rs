use std::sync::Arc;
use std::sync::Mutex;

use yu_save::SaveHost;
use yu_save::SaveState;
use yu_sound::SoundHost;
use yu_sound::SoundState;
use yu_vm::Vm;

use crate::engine::EngineOptions;
use crate::engine::boot::detect_block_codec;
use crate::engine::boot::detect_save_container_version;
use crate::engine::sound::VfsSoundLoader;
use crate::project::Project;

type SoundAndSave = (Option<SaveHost>, Option<Arc<Mutex<SoundState>>>);
pub(crate) fn init_sound_and_save(
    opts: &EngineOptions,
    project: &Project,
    save_root: &std::path::Path,
    vm: &mut Vm,
) -> crate::CliResult<SoundAndSave> {
    let sound_state = if opts.os_sound {
        let loader = VfsSoundLoader {
            source: project.open_source()?,
        };
        let sound_state = Arc::new(Mutex::new({
            let mut sound = SoundState::new(Box::new(loader));
            sound.set_probe_opus(vm.semantics().is_v555_family());
            sound
        }));
        let yscm = vm.tables().boot.yscm.clone();
        vm.set_sound_host(Box::new(SoundHost::new(Arc::clone(&sound_state), yscm)));
        Some(sound_state)
    } else {
        None
    };
    let save_host = {
        let save_state = Arc::new(Mutex::new(SaveState::new(save_root, true)));
        if let Ok(mut state) = save_state.lock() {
            let codec = opts.save_codec.unwrap_or_else(|| detect_block_codec(project.root()));
            state.set_block_codec(codec);
            if vm.semantics().save_image == yu_vm::semantics::SaveImageMode::V555 {
                state.set_image_layout_override(Some(yu_save::image_block::LAYOUT_V555));
            }
            state.set_duplicate_dno_error(vm.semantics().save_mem_pack);
            if let Some(version) = detect_save_container_version(project.root()) {
                state.set_container_version(version);
                let wire = yu_save::profile::profile_for(version)
                    .map(|p| p.scriptpos)
                    .unwrap_or(yu_model::scriptpos::WIRE_GOSUB_U8);
                vm.set_scriptpos_wire(wire);
            }
        }
        let yscm = vm.tables().boot.yscm.clone();
        let host = SaveHost::new(save_state, yscm);
        host.state()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .refresh_slots();
        vm.set_save_host(Box::new(host.clone()));
        Some(host)
    };
    Ok((save_host, sound_state))
}
