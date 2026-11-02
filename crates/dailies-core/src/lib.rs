//! Dailies' core: the host, the public API, wiring, supervision and the multi-step workflows
//! (architecture §4.10).
//!
//! In M0 the features (git, env, db, procs, proxy, store) start as modules of this crate and
//! move to their own crates once they settle (architecture §8). Its `api` module, still to
//! come, will be the only way shells and the CLI reach the core.
