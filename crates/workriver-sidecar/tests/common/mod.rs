//! What the sidecar's tests share: the crate's `testing` module (the fake harness's adapter,
//! the rig over the real core, requests as the daemon writes them), the test daemon
//! endpoint, and the keeper of deliveries the delivery tests play the daemon with.
#![allow(dead_code)]

pub mod daemon;
pub mod keeper;

pub use workriver_sidecar::testing::*;
