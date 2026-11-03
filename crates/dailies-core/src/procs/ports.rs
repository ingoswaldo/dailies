//! Port allocation (EN-5): the process's preferred port, or the next free one after it.

use std::collections::HashSet;
use std::net::{Ipv4Addr, TcpListener};

use dailies_domain::environment::{ProcessName, port_candidates};
use dailies_domain::naming::{ProjectName, SessionSlug};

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

/// Whether nothing listens on `127.0.0.1:<port>` right now.
fn is_free(port: u16) -> bool {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
}
