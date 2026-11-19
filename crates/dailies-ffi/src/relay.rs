//! The clean URLs relay (EN-6, ADR-0014), for the app's `LaunchAgent`: the agent checks out
//! the sockets launchd bound on port 443 for it and hands their descriptors here.

use std::os::fd::RawFd;

use dailies_core::clean_urls::default_home_pointer;
use dailies_core::relay;

use crate::RUNTIME;
use crate::records::CoreError;

/// Relays every connection the listening sockets `listeners` accept to the proxy of the
/// running host: the one whose Dailies home the host wrote for the agent while clean URLs
/// are on, else `$DAILIES_HOME` or `~/.dailies`. Runs until the process ends. `listeners`
/// are the descriptors `launch_activate_socket(3)` gave the agent. Fails only when they
/// can't be used.
#[uniffi::export]
pub fn run_clean_url_relay(listeners: Vec<RawFd>) -> Result<(), CoreError> {
    let home = relay::home(&default_home_pointer()).map_err(|error| CoreError::failed(&error))?;
    let listeners =
        relay::listeners_from_descriptors(listeners).map_err(|error| CoreError::failed(&error))?;
    let runtime = RUNTIME.as_ref().map_err(|error| {
        CoreError::failed(&format!("could not start the async runtime: {error}"))
    })?;
    runtime
        .block_on(relay::run(listeners, home))
        .map_err(|error| CoreError::failed(&error))
}
