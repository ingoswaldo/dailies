//! The clean URLs relay (EN-6, ADR-0014), for the app's `LaunchAgent`: it checks out the
//! sockets launchd bound on port 443 for it, and relays their connections to the proxy.

use std::os::fd::OwnedFd;

use dailies_core::DailiesHome;

use crate::RUNTIME;
use crate::records::CoreError;

/// The name of the agent plist's `Sockets` entry that holds its listening sockets.
const LISTENERS: &str = "Listeners";

/// Checks out the listening sockets launchd holds for the calling `LaunchAgent` under
/// `Listeners`, then relays every connection they accept to the proxy of the host running on
/// `home` (`$DAILIES_HOME` or `~/.dailies` when `None`), until the process ends. Fails when
/// launchd has no sockets for it, as when it isn't run by launchd, or they can't be used.
#[uniffi::export]
pub fn run_clean_url_relay(home: Option<String>) -> Result<(), CoreError> {
    let home = match home {
        Some(home) => DailiesHome::new(home),
        None => DailiesHome::from_env().map_err(|error| CoreError::failed(&error))?,
    };
    let listeners = launchd_sockets(LISTENERS)?
        .into_iter()
        .map(std::net::TcpListener::from)
        .collect();
    let runtime = RUNTIME.as_ref().map_err(|error| {
        CoreError::failed(&format!("could not start the async runtime: {error}"))
    })?;
    runtime
        .block_on(dailies_core::relay::run(listeners, home))
        .map_err(|error| CoreError::failed(&error))
}

/// The sockets launchd holds for this job under `name`, each now owned here.
#[cfg(target_os = "macos")]
fn launchd_sockets(name: &str) -> Result<Vec<OwnedFd>, CoreError> {
    use std::ffi::CString;
    use std::os::fd::{FromRawFd, RawFd};

    use nix::libc::{c_char, c_int, c_void, free, size_t};

    // launch(3): in libSystem, which every macOS program links.
    unsafe extern "C" {
        fn launch_activate_socket(
            name: *const c_char,
            fds: *mut *mut c_int,
            count: *mut size_t,
        ) -> c_int;
    }

    let name = CString::new(name).map_err(|error| CoreError::failed(&error))?;
    let mut fds: *mut c_int = std::ptr::null_mut();
    let mut count: size_t = 0;
    // SAFETY: `name` is a valid C string, and `fds` and `count` point at locals for launchd
    // to fill in.
    let failed = unsafe { launch_activate_socket(name.as_ptr(), &raw mut fds, &raw mut count) };
    if failed != 0 || fds.is_null() {
        return Err(CoreError::failed(&format!(
            "launchd gave no sockets: {}",
            std::io::Error::from_raw_os_error(failed)
        )));
    }
    // SAFETY: on success launchd gives an array of `count` descriptors it allocated with
    // malloc, each an open socket this job owns from now on; the array is read once, then
    // freed, and each descriptor is owned by one `OwnedFd`.
    let sockets = unsafe {
        let owned = std::slice::from_raw_parts(fds, count)
            .iter()
            .map(|&fd: &RawFd| OwnedFd::from_raw_fd(fd))
            .collect();
        free(fds.cast::<c_void>());
        owned
    };
    Ok(sockets)
}

/// Only macOS's launchd hands out sockets.
#[cfg(not(target_os = "macos"))]
fn launchd_sockets(_name: &str) -> Result<Vec<OwnedFd>, CoreError> {
    Err(CoreError::failed(
        &"the clean URLs relay runs only under macOS's launchd",
    ))
}
