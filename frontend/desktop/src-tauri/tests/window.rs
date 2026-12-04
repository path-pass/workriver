//! The window, on the real executable (client.md 2). Run with `--features test-hooks`: each
//! test opens a window on the screen for a few seconds.
#![cfg(feature = "test-hooks")]

mod common;

use std::time::Duration;

use common::{Client, one_at_a_time};
use serde_json::json;

/// The heights of the views `service` and `terminal`, as their documents see them.
fn heights(c: &mut Client) -> (i64, i64) {
    let s = c.eval("service", "innerHeight").as_i64().unwrap();
    let t = c.eval("terminal", "innerHeight").as_i64().unwrap();
    (s, t)
}

/// Decision 146's first check (C1's first commit): the terminal's pane is a second view of the
/// one window, docked at its bottom; the client's Rust side sets both views' frames, for the
/// pane's height and for the window's size.
#[test]
fn the_pane_is_a_second_view_of_the_window() {
    let _one = one_at_a_time();
    let home = tempfile::tempdir().unwrap();
    let mut c = Client::start(home.path(), &[]);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(c.eval("service", "location.href"), "tauri://localhost/service.html");
    assert_eq!(c.eval("terminal", "location.href"), "tauri://localhost/terminal.html");
    let (s0, t0) = heights(&mut c);
    assert_eq!(t0, 28, "collapsed, the pane is its bar");
    c.send(json!({"pane": 300}));
    c.wait(|v| v["pane"].is_string(), Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(300));
    let (s1, t1) = heights(&mut c);
    assert_eq!(t1, 300);
    assert_eq!(s0 + t0, s1 + t1, "the page gives the pane what it takes");
    c.send(json!({"size": [900, 600]}));
    c.wait(|v| v["size"].is_array(), Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(500));
    let (s2, t2) = heights(&mut c);
    assert_eq!(t2, 300, "the pane keeps its height when the window is resized");
    assert_eq!(s1 - s2, 200, "the page takes the window's change");
    c.send(json!({"pane": 5000}));
    c.wait(|v| v["pane"].is_string(), Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(300));
    let (s3, _) = heights(&mut c);
    assert!(s3 > 0, "the page keeps some room under an open pane");
    assert!(c.quit().success());
}
