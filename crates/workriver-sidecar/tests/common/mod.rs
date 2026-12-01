//! What the sidecar's tests share: the crate's `testing` module (the fake harness's adapter,
//! the rig over the real core, requests as the daemon writes them) and the test daemon
//! endpoint.
#![allow(dead_code)]

pub mod daemon;

pub use workriver_sidecar::testing::*;
