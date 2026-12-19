use crate::CliResult;
use crate::Failure;
use crate::engine::CompatMode;
use crate::engine::EngineOptions;
use crate::engine::boot::BootBundle;
use crate::engine::boot::boot;
use crate::project::Project;
pub(crate) fn boot_with_compat(project: &mut Project, opts: &mut EngineOptions) -> CliResult<(BootBundle, CompatMode)> {
    if std::env::var_os("EUPHORIA_COMMAND_TRACE").is_some() || std::env::var_os("EUPHORIA_COMMAND_COVERAGE").is_some() {
        opts.record_events = true;
    }
    if opts.translate.is_some() {
        opts.tuning.font_fallback = true;
    }
    let requested_compat = opts.compat;
    let (boot_bundle, resolved_compat) = match requested_compat {
        CompatMode::Auto => {
            project.set_checksum_policy(CompatMode::Strict.checksum_policy());
            match boot(&project, &opts) {
                Ok(bundle) => (bundle, CompatMode::Strict),
                Err(strict_failure) => {
                    log::warn!(
                        target : "yu-kernel",
                        "[boot] compat-mode=auto: strict startup failed; retrying loose: {strict_failure}"
                    );
                    project.set_checksum_policy(CompatMode::Loose.checksum_policy());
                    match boot(&project, &opts) {
                        Ok(bundle) => (bundle, CompatMode::Loose),
                        Err(loose_failure) => {
                            return Err(Failure::new(
                                strict_failure.exit,
                                format!(
                                    "compat mode auto: both strict and loose startup failed\n\
                                             strict: {strict_failure}\n\
                                             loose: {loose_failure}"
                                ),
                            ));
                        }
                    }
                }
            }
        }
        mode => {
            project.set_checksum_policy(mode.checksum_policy());
            (boot(&project, &opts)?, mode)
        }
    };
    opts.compat = resolved_compat;
    log::info!(
        target : "yu-kernel",
        "[boot] compat-mode: requested={} resolved={} checksum-policy={:?}",
        requested_compat.as_str(), resolved_compat.as_str(), project.checksum_policy()
    );
    Ok((boot_bundle, resolved_compat))
}
