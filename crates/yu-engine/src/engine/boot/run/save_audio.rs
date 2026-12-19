use std::sync::Arc;
use std::sync::Mutex;

use yu_save::SaveHost;
use yu_save::SaveState;
use yu_sound::SoundHost;
use yu_sound::SoundState;
use yu_vm::Vm;

use crate::engine::EngineOptions;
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
        let sound_state = Arc::new(Mutex::new({ SoundState::new(Box::new(loader)) }));
        let yscm = vm.tables().boot.yscm.clone();
        vm.set_sound_host(Box::new(SoundHost::new(Arc::clone(&sound_state), yscm)));
        Some(sound_state)
    } else {
        None
    };
    let save_host = {
        let save_state = Arc::new(Mutex::new(SaveState::new(save_root, true)));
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
