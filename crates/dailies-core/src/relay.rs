//! The clean URLs relay (EN-6, ADR-0014): what the app's `LaunchAgent` runs. launchd binds
//! `127.0.0.1:443` and `[::1]:443` for it, as root, and hands it the listening sockets; the
//! relay passes each connection, byte for byte, to the proxy of the host that runs now. TLS
//! ends at the proxy, so the relay never sees what is sent.
//!
//! The agent's plist is static and signed, so it can't carry the proxy's port: the relay
//! reads it, for each connection, from the host lock file in the Dailies home.

use std::fs::File;
use std::io;
use std::net::SocketAddr;
use std::os::fd::{OwnedFd, RawFd};
use std::path::Path;

use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tracing::{debug, warn};

use crate::host::lock::HostInfo;
use crate::{DailiesHome, HomeError};

/// The Dailies home the relay serves: the one the running host wrote to `pointer`
/// ([`default_home_pointer`](crate::clean_urls::default_home_pointer)) while clean URLs are
/// on, since launchd starts the agent without the user's `DAILIES_HOME`; otherwise
/// `$DAILIES_HOME` or `~/.dailies`.
pub fn home(pointer: &Path) -> Result<DailiesHome, HomeError> {
    match std::fs::read_to_string(pointer) {
        Ok(path) if !path.trim().is_empty() => Ok(DailiesHome::new(path.trim())),
        _ => DailiesHome::from_env(),
    }
}

/// The listening sockets whose descriptors are `fds`, as launchd hands them to the agent.
/// Each is opened again through `/dev/fd`, which on macOS duplicates the descriptor
/// (`fd(4)`), so no descriptor is taken over unchecked; the originals stay open.
pub fn listeners_from_descriptors(
    fds: impl IntoIterator<Item = RawFd>,
) -> io::Result<Vec<std::net::TcpListener>> {
    fds.into_iter()
        .map(|fd| {
            let file = File::open(format!("/dev/fd/{fd}"))?;
            Ok(std::net::TcpListener::from(OwnedFd::from(file)))
        })
        .collect()
}

/// Relays every connection the `listeners` accept to the proxy of the host running on
/// `home`, until the task running it is aborted. A connection while no host runs is closed.
/// Fails only when a listener can't be used.
pub async fn run(listeners: Vec<std::net::TcpListener>, home: DailiesHome) -> io::Result<()> {
    let mut accepting = JoinSet::new();
    for listener in listeners {
        listener.set_nonblocking(true)?;
        let listener = TcpListener::from_std(listener)?;
        accepting.spawn(accept(listener, home.clone()));
    }
    while accepting.join_next().await.is_some() {}
    Ok(())
}

async fn accept(listener: TcpListener, home: DailiesHome) {
    loop {
        let (client, _) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                warn!(%error, "the clean URLs relay could not accept a connection");
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                continue;
            }
        };
        let home = home.clone();
        tokio::spawn(async move {
            if let Err(error) = relay(client, &home).await {
                debug!(%error, "a clean URLs connection ended with an error");
            }
        });
    }
}

/// Passes `client` on to the proxy until either side closes.
async fn relay(mut client: TcpStream, home: &DailiesHome) -> io::Result<()> {
    let Some(proxy) = proxy_addr(home).await? else {
        debug!("no Dailies host runs, so a clean URLs connection was closed");
        return Ok(());
    };
    let mut proxy = TcpStream::connect(proxy).await?;
    copy_bidirectional(&mut client, &mut proxy).await?;
    Ok(())
}

/// Where the running host's proxy listens, or `None` when no host runs.
async fn proxy_addr(home: &DailiesHome) -> io::Result<Option<SocketAddr>> {
    let lock = home.lock_file();
    let info = tokio::task::spawn_blocking(move || HostInfo::read(&lock))
        .await
        .map_err(io::Error::other)??;
    Ok(info.map(|info| info.proxy))
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::os::fd::AsRawFd;

    use super::*;

    #[test]
    fn a_listening_socket_is_taken_over_by_its_descriptor() {
        let original = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = original.local_addr().unwrap();

        let taken = listeners_from_descriptors([original.as_raw_fd()]).unwrap();

        let mut client = TcpStream::connect(addr).unwrap();
        client.write_all(b"hi").unwrap();
        let (mut accepted, _) = taken[0].accept().unwrap();
        let mut received = [0_u8; 2];
        accepted.read_exact(&mut received).unwrap();
        assert_eq!(&received, b"hi");
    }

    #[test]
    fn the_home_is_the_one_the_pointer_names_or_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let pointer = dir.path().join("clean-urls-home");
        std::fs::write(&pointer, "/Users/me/elsewhere\n").unwrap();

        assert_eq!(
            home(&pointer).unwrap().root(),
            Path::new("/Users/me/elsewhere")
        );
        assert_eq!(
            home(&dir.path().join("missing")).unwrap(),
            DailiesHome::from_env().unwrap()
        );
    }
}
