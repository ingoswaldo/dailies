//! The clean URLs relay (EN-6, ADR-0014): what the app's `LaunchAgent` runs. launchd binds
//! `127.0.0.1:443` and `[::1]:443` for it, as root, and hands it the listening sockets; the
//! relay passes each connection, byte for byte, to the proxy of the host that runs now. TLS
//! ends at the proxy, so the relay never sees what is sent.
//!
//! The agent's plist is static and signed, so it can't carry the proxy's port: the relay
//! reads it, for each connection, from the host lock file in the Dailies home.

use std::io;
use std::net::SocketAddr;

use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tracing::{debug, warn};

use crate::DailiesHome;
use crate::host::lock::HostInfo;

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
