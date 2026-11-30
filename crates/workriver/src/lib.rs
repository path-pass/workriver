//! The next model (docs/design/next): its modules at their final paths, built one slice at
//! a time. The binary in `main.rs` is the present system; it neither uses nor is used by
//! this library, and is replaced by it in the last slice.
//!
//! Each module that owns tables has the shape of code.md 4.3: `mod.rs` (its outward
//! functions and rules, generic over the backend), `store.rs` (its storage port and change
//! notice) and `sqlite.rs` (the port for the SQLite backend, the only file of the module
//! that names the store).

pub mod access;
pub mod ids;
pub mod projects;
