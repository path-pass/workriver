//! Optional marks for perf/copy.perf.ts. Each line is one append, on the browser's epoch.
use crate::agents::sidecars::Gates;
use crate::ids::{MessageId, ThingId};
use std::path::Path;
use std::sync::Arc;
use workriver_sidecar::testing::measure_mark;

#[inline(never)]
pub fn machine(data: &Path) -> Gates {
    let dir = data.join("measure");
    Gates {
        output: Some(Arc::new(move |event| {
            if let Some(agent) = event.strip_prefix("send ").and_then(|s| s.split_whitespace().next()) {
                let gate = dir.join(agent);
                if !dir.join("held").exists() && gate.symlink_metadata().is_ok_and(|m| std::os::unix::fs::FileTypeExt::is_fifo(&m.file_type())) {
                    std::fs::write(dir.join("held"), workriver_sidecar::testing::epoch().to_string()).unwrap();
                    std::fs::read(&gate).unwrap();
                    measure_mark(&dir, "released");
                }
            }
            if event.starts_with("close ") || event.starts_with("failed ") || event.starts_with("retry ") || matches!(event, "connected" | "walked") {
                measure_mark(&dir, event)
            }
        })),
        ..Default::default()
    }
}

#[inline(never)]
pub fn service(p: crate::node::Parts) {
    let dir = p.data.join("measure");
    if !dir.is_dir() { return }
    p.output.check_flush();
    let without_flush = dir.join("without-flush").exists();
    p.b.measure_writes(without_flush);
    if without_flush { measure_mark(&dir, "main-flush-off"); }
    p.b.on_commit(move |_, raised| {
        for id in raised.of::<MessageId>() {
            let [wait, held, commit] = raised.1;
            measure_mark(&dir, &format!("message {id} {wait} {held} {commit}"));
        }
        for id in raised.of::<ThingId>() {
            measure_mark(&dir, &format!("closing {id}"));
        }
    });
    let dir = p.data.join("measure");
    assert!(p.output.at_commit.set(Box::new(move |committed, agent, seq| {
        if committed { measure_mark(&dir, &format!("copy {agent} {seq}")); }
    })).is_ok());
}
