//! What the sidecar's tests share: the crate's `testing` module (the fake harness's adapter,
//! the rig over the real core, requests as the daemon writes them) and the test daemon
//! endpoint. Delivery through the real daemon is tested in `crates/workriver/tests`.
#![allow(dead_code)]

pub mod daemon;

pub use workriver_sidecar::testing::*;
