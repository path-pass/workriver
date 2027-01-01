//! The two roles for perf/approval.perf.ts. Keep the development seed, hosts,
//! browser sign-in and shutdown.
use std::{env, fs, io::Write, path::PathBuf, sync::{Arc, OnceLock}};
use workriver::{agents::sidecars::Gates, dev, machine::Machine, node};
use workriver_sidecar::testing::measure_mark;

static DIR: OnceLock<PathBuf> = OnceLock::new();

// Microseconds on the same monotonic clock as Node's process.hrtime.
// On macOS mach_absolute_time excludes sleep (CLOCK_UPTIME_RAW).
fn mark(dir: &std::path::Path, timing: bool, event: &str) {
    if !timing { return measure_mark(dir, event) }
    #[cfg(target_os = "macos")]
    let clock = libc::CLOCK_UPTIME_RAW;
    #[cfg(not(target_os = "macos"))]
    let clock = libc::CLOCK_MONOTONIC;
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: a valid timespec and the platform's monotonic clock.
    assert_eq!(unsafe { libc::clock_gettime(clock, &mut t) }, 0);
    let us = t.tv_sec * 1_000_000 + t.tv_nsec / 1000;
    let line = format!("{us} {event}\n");
    fs::OpenOptions::new().append(true).open(dir.join("events")).unwrap().write_all(line.as_bytes()).unwrap();
}

fn settings(path: &std::path::Path, values: &workriver::store::FlushSettings) {
    let file = path.file_name().unwrap().to_str().unwrap();
    fs::write(DIR.get().unwrap().join(format!("{file}.json")), serde_json::json!(values).to_string()).unwrap();
}

pub fn run() -> anyhow::Result<()> {
    let args: Vec<_> = env::args().collect();
    let binary = env::var_os("WORKRIVER_NEXT").unwrap();
    if args[1] == "open" {
        use std::os::unix::process::CommandExt;
        return Err(std::process::Command::new(binary).args(&args[1..]).exec().into())
    }
    let given = PathBuf::from(&args[3]);
    let checked = node::data_dir(&given)?;
    let data = checked.path();
    let dir = DIR.get_or_init(|| data.join("measure"));
    // SAFETY: called directly at entry before starting any thread.
    unsafe { workriver::node::clear_environment() };
    dev::where_seeded(data)?;
    let timing = dir.join("timing").exists();
    let control = dir.join("control").exists();
    // Exclude the card's preparation service, which also opens these files.
    if timing || !dir.join("cut").exists() {
        workriver::store::OBSERVE_FLUSH.set(settings).unwrap();
    }
    if args[1] == "machine" {
        let port = env::var("SAMPLE_PORT")?.parse()?;
        let machine = Machine::open_with(&checked, port, vec![binary, "host".into()])?;
        machine.sidecars.gate(Gates {
            output: (!control).then(|| Arc::new(move |event: &str| {
                mark(dir, timing, event);
                if event == "walked" && dir.join("resume").exists() {
                    fs::read(dir.join("resume")).unwrap();
                    measure_mark(dir, "released");
                }
            }) as workriver::agents::sidecars::OutputTap),
            ..Default::default()
        });
        return machine.run()
    }
    let lock = node::serve_lock(&checked)?;
    let held = fs::File::open(data)?;
    held.lock()?;
    dev::user::forget_earlier_start(data)?;
    let opened = node::Node::data(&checked, &given, lock, Some(args[5].parse()?))?;
    if dir.join("resend").exists() {
        let p = opened.parts();
        p.b.on_commit(move |_, raised| {
            for id in raised.of::<workriver::ids::MessageId>() { measure_mark(dir, &format!("message {id}")); }
            for id in raised.of::<workriver::ids::ThingId>() { measure_mark(dir, &format!("closing {id}")); }
        });
        p.output.check_flush();
        // One machine, one page at a time. Take the two maxima after each commit.
        let times = p.output.writer_times.get_or_init(Default::default);
        assert!(p.output.at_commit.set(Box::new(move |ok, agent, through| {
            if ok {
                let [wait, hold] = times.each_ref().map(|n| n.swap(0, std::sync::atomic::Ordering::Relaxed));
                measure_mark(dir, &format!("copy {agent} {through} {wait} {hold}"));
            }
        })).is_ok());
    } else if !timing && !control { dev::measure::service(opened.parts()); }
    opened.on_opening(|machine, result| match result {
        Ok(()) => {
            let dir = DIR.get().unwrap();
            mark(dir, dir.join("timing").exists(), &format!("bound {machine}"));
            println!("bound {machine}");
        }
        Err(code) => println!("refused {machine}: {code}"),
    });
    let gates = &opened.link().gates;
    if !control {
        let ahead = dir.join("ahead");
        let hold = ahead.exists();
        assert!(gates.command_test.set(Box::new(move |n, stage, status| {
            mark(dir, timing, &format!("data-{stage} {n} {status}"));
            if hold && stage == "ready" && n % 2 == 1 {
                fs::read(&ahead).unwrap();
            }
        })).is_ok());
    }
    let cut = gates.cut.clone();
    if dir.join("cut").exists() {
        std::thread::spawn(move || {
            fs::read(dir.join("cut")).unwrap();
            cut.send_replace(true);
            if timing {
                fs::read(dir.join("restore")).unwrap();
                cut.send_replace(false);
            }
        });
    }
    let mut node = opened.start()?;
    dev::user::write_serving(data, node.addr().port(), &workriver_unit::new_id().replace('-', ""))?;
    println!("serving {} on {}", data.display(), node.addr());
    node.run().map_err(anyhow::Error::msg)
}
