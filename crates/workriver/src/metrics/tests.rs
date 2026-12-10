use super::*;

fn reading(cpu: Option<f32>) -> Reading {
    Reading { cpu, mem_used: 1, mem_total: 2, swap_used: 0, swap_total: 0, disks: vec![Disk { path: "/".into(), free: 1, total: 2 }] }
}

/// The last hour is the last [`KEEP`] samples, whatever their clock says (the time is only
/// shown): a clock set back keeps no sample longer, a gap drops none; a failed reading keeps
/// none and says why, until a reading again.
#[test]
fn the_last_hour_is_the_last_samples_and_a_failed_reading_says_why() {
    let load = Load::default();
    load.took(Ok(reading(None)), 0);
    load.took(Ok(reading(Some(60.0))), 5_000);
    let (s, error) = load.samples();
    assert_eq!((s.iter().map(|s| (s.at, s.cpu)).collect::<Vec<_>>(), error), (vec![(0, None), (5_000, Some(60.0))], None));
    load.took(Err("no answer".into()), 10_000);
    assert_eq!(load.samples().1.as_deref(), Some("no answer"));
    assert_eq!(load.samples().0.len(), 2, "a failed reading keeps no sample");
    load.took(Ok(reading(Some(7.0))), 10 * 3_600_000);
    let (s, error) = load.samples();
    assert_eq!((s.len(), error), (3, None), "a gap drops none; a reading again clears the error");
    // The clock set back two hours, and the samples go on from there.
    for n in 0..KEEP as i64 {
        load.took(Ok(reading(Some(1.0))), 10 * 3_600_000 - 7_200_000 + n * 5_000);
    }
    let s = load.samples().0;
    assert_eq!(s.len(), KEEP, "no more than the last hour's");
    assert_eq!(s.first().map(|s| s.at), Some(10 * 3_600_000 - 7_200_000), "the three before dropped, the one of the later clock with them");
}

/// This machine, read twice: the first reading has no CPU share, the second has one; the
/// memory and the home folder's filesystem are there.
#[test]
fn reads_this_machine() {
    let mut r = Reader::new().unwrap();
    let first = r.read().unwrap();
    assert_eq!(first.cpu, None);
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(200)));
    let second = r.read().unwrap();
    let cpu = second.cpu.expect("a share after a reading before");
    assert!((0.0..=100.0).contains(&cpu), "{second:?}");
    assert!(second.mem_total > 0 && second.mem_used <= second.mem_total && second.swap_used <= second.swap_total.max(second.swap_used), "{second:?}");
    let home = std::env::home_dir().unwrap().display().to_string();
    assert_eq!(second.disks.first().map(|d| d.path.as_str()), Some(home.as_str()), "{second:?}");
    assert!(second.disks.iter().all(|d| d.total > 0 && d.free <= d.total), "{second:?}");
}

/// A reading that panics, and one that does not answer, are each said as a failed reading:
/// the sampler neither ends nor waits in silence (P3-3).
#[tokio::test]
async fn a_reading_that_panics_or_does_not_answer_is_said() {
    let step = Duration::from_millis(20);
    let panics = Arc::new(Load::default());
    let run = tokio::spawn(every(Arc::clone(&panics), step, |_: Option<()>| panic!("broken")));
    tokio::time::sleep(step * 5).await;
    assert!(panics.samples().1.is_some_and(|why| why.contains("broken")), "{:?}", panics.samples().1);
    assert!(!run.is_finished(), "the sampler goes on");
    run.abort();
    let hangs = Arc::new(Load::default());
    let run = tokio::spawn(every(Arc::clone(&hangs), step, |_: Option<()>| {
        std::thread::sleep(Duration::from_millis(400));
        (None, Ok(reading(None)))
    }));
    tokio::time::sleep(step * 5).await;
    assert!(hangs.samples().1.is_some_and(|why| why.contains("not answered")), "{:?}", hangs.samples().1);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(hangs.samples().0.len(), 1, "its answer, when it comes, is kept");
    run.abort();
}
