//! The proxy that serves session URLs, and the control endpoint clients call (EN-6, NF-7).
//! Both listen on loopback only.

pub(crate) mod auth;
pub(crate) mod control;
mod routes;
mod server;

pub(crate) use routes::Routes;
pub(crate) use server::Proxy;
