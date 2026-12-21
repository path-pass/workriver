//! A made-up day of continuous output, not a measured average (perf.md 5).
//! Invoked explicitly by output-day.sh. No performance threshold.
use super::*;
use workriver::store::rusqlite::Connection;
use workriver_sidecar::file::{PAGE_BYTES, Writer};

const ROWS: u64 = 216_000;

pub(super) fn generate(path: &Path, target: bool, rows: u64) {
    let path = path.join("output.sqlite");
    Writer::open(&path, 1).unwrap();
    append(&path, target, rows);
}

pub fn append(path: &Path, target: bool, rows: u64) {
    let mut db = Connection::open(path).unwrap();
    let generation: u32 = db.query_row("SELECT coalesce(max(generation),1) FROM event", [], |r| r.get(0)).unwrap();
    let tx = db.transaction().unwrap();
    let mut insert = tx
        .prepare("INSERT INTO event(generation,turn,kind,at,body) VALUES(?5,?1,?2,?3,?4)")
        .unwrap();
    for n in 1..=rows {
        let kind = if n % 8 == 1 { "delta" } else { "message" };
        let body = if n == rows - 1 {
            format!("\"{}\"", "x".repeat(PAGE_BYTES - 1))
        } else if n == rows && target {
            format!(r#"{{"text":"marked{n:0111}"}}"#)
        } else {
            format!(r#"{{"text":"{n:0117}"}}"#)
        };
        assert_eq!(body.len(), if n == rows - 1 { PAGE_BYTES + 1 } else { 128 });
        insert
            .execute((
                (n - 1) / 15 + 1,
                kind,
                format!(
                    "2026-01-01T{:02}:{:02}:{:02}.{:03}Z",
                    (n - 1) / 9000,
                    (n - 1) / 150 % 60,
                    (n - 1) * 2 / 5 % 60,
                    (n - 1) * 400 % 1000
                ),
                body,
                generation,
            ))
            .unwrap();
    }
    drop(insert);
    tx.commit().unwrap();
}

pub fn measure(count: usize) -> i32 {
    assert!([1, 20].contains(&count));
    let (tx, rx) = std::sync::mpsc::channel();
    with_pair(
        "day",
        |opened, _| {
            let out = opened.parts().output;
            out.check_flush();
            assert!(
                out.at_commit
                    .set(Box::new(move |committed, agent, through| {
                        if committed {
                            tx.send((sidecars::clock().unwrap(), agent.to_owned(), through))
                                .unwrap();
                        }
                    }))
                    .is_ok()
            );
        },
        |server, w, _, _, _, root, run| {
            let intent = w.intent("day");
            let agents: Vec<_> = (0..count)
                .map(|_| {
                    w.n.put_agent(
                        Role::Worker,
                        &w.project,
                        Some(&intent),
                        &w.n.me,
                        &node::world::model("codex", None),
                    )
                    .id
                })
                .collect();
            let target = &agents[0];
            let disk = || {
                let du = Command::new("du").arg("-sk").arg(root).output().unwrap();
                assert!(du.status.success());
                String::from_utf8(du.stdout)
                    .unwrap()
                    .split_whitespace()
                    .next()
                    .unwrap()
                    .parse::<u64>()
                    .unwrap()
            };
            server.gates.cut.send_replace(true);
            run.until("machine offline", End::Event, || {
                server.bound(&w.n.me).is_none().then_some(())
            });
            for a in &agents {
                generate(
                    &workriver::dev::instance(&root.join("machine"), a).unwrap(),
                    a == target, ROWS,
                );
            }
            workriver::store::machine::sample_launches(&root.join("machine"),
                &agents.iter().map(|a|(a.clone(),1)).collect::<Vec<_>>()).unwrap();
            let source_kib = disk();
            assert!(rx.try_recv().is_err());
            fs::write(root.join("measure"), "").unwrap();
            server.gates.cut.send_replace(false);
            let mut pages = Vec::new();
            let mut ends = Vec::new();
            let mut peak_kib = source_kib;
            let mut sample_at = 1000;
            run.until("all marked histories committed", End::Event, || {
                for (at, a, n) in rx.try_iter() {
                    pages.push((a.clone(), n));
                    if n == ROWS {
                        ends.push((a, at, pages.len()));
                    }
                }
                if pages.len() >= sample_at {
                    peak_kib = peak_kib.max(disk());
                    sample_at += 1000;
                }
                (ends.len() >= count).then_some(())
            });
            let start: u64 = fs::read_to_string(root.join("connected")).unwrap().parse().unwrap();
            let seconds = |at| (at - start) as f64 / 1e9;
            let (_, at, total) = *ends.iter().find(|(a, _, _)| a == target.as_str()).unwrap();
            let elapsed = seconds(at);
            let db = Connection::open_with_flags(
                root.join("data/output.sqlite"),
                workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .unwrap();
            let mut order = agents.iter().map(|a| a.as_str()).collect::<Vec<_>>();
            order.sort();
            let rounds: Vec<u64> = (1..=431)
                .map(|n| n * 500)
                .chain([ROWS - 2, ROWS - 2, ROWS - 1, ROWS])
                .collect();
            assert_eq!(pages.len(), rounds.len() * count);
            for (group, n) in pages.chunks(count).zip(&rounds) {
                assert!(group.iter().map(|(a, _)| a.as_str()).eq(order.iter().copied()));
                assert!(group.iter().all(|(_, seq)| seq == n));
            }
            for a in &agents {
                let actual: (u64, u64, u64, u64, bool) = db
                    .query_row(
                        "SELECT count(*), sum(length(CAST(body AS BLOB))),sum(kind='delta'),sum(part>0),
                sum(seq=216000 AND body LIKE '%marked%') FROM output WHERE agent_id=?1",
                        [a.as_str()],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                    )
                    .unwrap();
                assert_eq!(actual, (ROWS + 1, 31_842_177, 27_000, 2, a == target));
            }
            let ahead = pages[..total - 1].iter().filter(|(a, _)| a == target.as_str()).count();
            // After the marker, only 128-byte last rows are left in this round.
            let bytes = 31_842_177 * count - 128 * (pages.len() - total);
            let pieces = count * 2;
            let ordinary = total - pieces;
            println!(
                "{}",
                json!({
                    "sample": "made-up day of continuous output, not a measured average",
                    "agents": count, "rows_each": ROWS, "body_bytes_each": 31_842_177,
                    "delta_each": 27_000, "large_each": 1, "seconds": elapsed,
                    "first_seconds": seconds(ends.first().unwrap().1),
                    "last_seconds": seconds(ends.last().unwrap().1),
                    "ahead_pages": ahead - 2, "ahead_pieces": 2, "ordinary_pages": ordinary,
                    "pieces": pieces, "commits": total, "body_bytes": bytes,
                    "pages_per_second": ordinary as f64 / elapsed,
                    "commits_per_second": total as f64 / elapsed,
                    "bytes_per_second": bytes as f64 / elapsed,
                    "source_kib": source_kib, "peak_sample_kib": peak_kib.max(disk()),
                    "target_rank": total - (rounds.len() - 1) * count,
                    "all_commits": pages.len(), "all_ordinary_pages": pages.len() - pieces,
                    "synchronous": "FULL", "fullfsync": cfg!(target_os="macos"),
                    "checkpoint_fullfsync": cfg!(target_os="macos")
                })
            );
        },
    );
    0
}
