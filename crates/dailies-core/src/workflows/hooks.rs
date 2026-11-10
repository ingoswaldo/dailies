//! Lifecycle hooks (EN-8): the commands `[hooks]` lists for a point of a session's life,
//! run one after another in its worktree with its `DAILIES_*` variables. Their output goes
//! to the setup log, the host's log for now.

use dailies_domain::config::merge::HooksConfig;
use dailies_domain::config::placeholders::MissingValue;
use dailies_domain::environment::{LifecycleHook, PortVariableClash};
use dailies_domain::naming::SessionRef;
use tracing::{debug, info};

use super::OUTPUT_SHOWN;
use super::values::SessionValues;
use crate::app::Core;
use crate::procs::{self, CommandError};

/// Runs the commands `config` lists for `hook`, in order, stopping at the first that fails
/// or when the host starts to stop.
pub(super) async fn run(
    core: &Core,
    reference: &SessionRef,
    hook: LifecycleHook,
    config: &HooksConfig,
    values: &SessionValues<'_>,
) -> Result<(), HookError> {
    let commands = config.commands(hook);
    if commands.is_empty() {
        return Ok(());
    }
    let variables = values.variables()?;
    for template in commands {
        let as_written = || template.to_string();
        let command = template
            .render(|placeholder| values.command_value(placeholder))
            .map_err(|source| HookError::Placeholder {
                hook,
                command: as_written(),
                source,
            })?;
        // Commands can carry secrets, so only debug logs show them before they fail.
        debug!(session = %reference, %hook, command, "running a hook");
        let logged_session = reference.clone();
        let output = move |line: &str| {
            info!(session = %logged_session, %hook, line, "hook output");
        };
        let worktree = &values.session.worktree;
        tokio::select! {
            ran = procs::run_to_end(&core.host_env, &command, worktree, &variables, OUTPUT_SHOWN, output) => {
                ran.map_err(|source| HookError::Failed {
                    hook,
                    command: as_written(),
                    source,
                })?;
            }
            () = core.stopped() => return Err(HookError::HostStopping),
        }
    }
    info!(session = %reference, %hook, count = commands.len(), "ran the hooks");
    Ok(())
}

/// Why a hook stopped what it was part of.
#[derive(Debug, thiserror::Error)]
pub(crate) enum HookError {
    #[error("could not fill in the {hook} hook `{command}`")]
    Placeholder {
        hook: LifecycleHook,
        command: String,
        #[source]
        source: MissingValue,
    },
    /// Shows the command as `[hooks]` has it, so its placeholders stay as written.
    #[error("the {hook} hook `{command}` failed")]
    Failed {
        hook: LifecycleHook,
        command: String,
        #[source]
        source: CommandError,
    },
    #[error(transparent)]
    PortVariables(#[from] PortVariableClash),
    #[error("the Dailies host started to stop")]
    HostStopping,
}
