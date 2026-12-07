//! The proxy that serves session URLs over HTTPS, its plain HTTP redirect, the local
//! certificate authority, and the control endpoint clients call (EN-6, NF-7). All of them
//! listen on loopback only.

pub(crate) mod auth;
pub(crate) mod ca;
pub(crate) mod control;
mod redirect;
pub(crate) mod resolver;
mod routes;
mod server;

pub(crate) use redirect::Redirect;
pub(crate) use routes::Routes;
pub(crate) use server::Proxy;
