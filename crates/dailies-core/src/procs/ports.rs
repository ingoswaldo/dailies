//! Port allocation (EN-5): the process's preferred port, or the next free one after it.

use std::collections::HashSet;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

use dailies_domain::environment::{ProcessName, port_candidates};
use dailies_domain::naming::{ProjectName, SessionSlug};
use tokio::net::TcpSocket;

/// The first of the process's port candidates that no session has and nothing on this
/// machine listens on. `None` when every session port is taken.
pub(crate) fn allocate_port(
    project: &ProjectName,
    slug: &SessionSlug,
    process: &ProcessName,
    allocated: &HashSet<u16>,
) -> Option<u16> {
    port_candidates(project, slug, process).find(|port| !allocated.contains(port) && is_free(*port))
}

/// Whether nothing listens on `port` at any address, IPv4 or IPv6, loopback or not.
fn is_free(port: u16) -> bool {
    [
        SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)),
        SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)),
    ]
    .into_iter()
    .all(|addr| !is_taken_at(addr))
}

/// Whether binding the wildcard `addr` fails because the port is in use. Without
/// `SO_REUSEADDR` such a bind conflicts with any socket on the port in that address family;
/// with it (std's `TcpListener` sets it), macOS lets it through. A family this machine
/// doesn't have says nothing.
fn is_taken_at(addr: SocketAddr) -> bool {
    let socket = match addr {
        SocketAddr::V4(_) => TcpSocket::new_v4(),
        SocketAddr::V6(_) => TcpSocket::new_v6(),
    };
    let Ok(socket) = socket else {
        return false;
    };
    if socket.set_reuseaddr(false).is_err() {
        return false;
    }
    matches!(socket.bind(addr), Err(error) if error.kind() == io::ErrorKind::AddrInUse)
}
