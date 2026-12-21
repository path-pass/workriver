//! The two roles for perf/approval.perf.ts. Keep the development seed, hosts,
//! browser sign-in and shutdown. Only this test enables local agent requests.
use std::{env, fs, path::PathBuf, sync::{Arc, OnceLock}};
use workriver::{agents::sidecars::Gates, dev, machine::Machine, node};
use workriver_sidecar::testing::measure_mark;

static DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn run() -> anyhow::Result<()> {
    let args: Vec<_> = env::args().collect();
    let binary = env::var_os("WORKRIVER_NEXT").unwrap();
    if args[1] == "open" {
        use std::os::unix::process::CommandExt;
        return Err(std::process::Command::new(binary).args(&args[1..]).exec().into())
    }
    let data = PathBuf::from(&args[3]);
    let dir = DIR.get_or_init(|| data.join("measure"));
    // SAFETY: called directly at entry before starting any thread.
    unsafe { dev::serve::the_users_marker_consumed()? };
    dev::where_seeded(&data)?;
    if args[1] == "machine" {
        let port = env::var("SAMPLE_PORT")?.parse()?;
        let machine = Machine::open_with(&data, port, vec![binary, "host".into()])?;
        machine.sidecars.gate(Gates {
            agent_requests: true,
            output: Some(Arc::new(|event| {
                measure_mark(dir, event);
                if event == "walked" && dir.join("resume").exists() {
                    fs::read(dir.join("resume")).unwrap();
                    measure_mark(dir, "released");
                }
            })),
            ..Default::default()
        });
        return machine.run()
    }
    let lock = node::serve_lock(&data)?;
    let held = fs::File::open(&data)?;
    held.lock()?;
    dev::user::forget_earlier_start(&data)?;
    let before = dev::user::before_listening(data.clone());
    let opened = node::Node::data(&data, lock, Some(args[5].parse()?), Some(before))?;
    dev::measure::service(opened.parts());
    opened.on_opening(|machine, result| match result {
        Ok(()) => {
            measure_mark(DIR.get().unwrap(), &format!("bound {machine}"));
            println!("bound {machine}");
        }
        Err(code) => println!("refused {machine}: {code}"),
    });
    let gates = &opened.link().gates;
    assert!(gates.command_test.set(Box::new(|n, stage, status| {
        measure_mark(dir, &format!("data-{stage} {n} {status}"));
    })).is_ok());
    let cut = gates.cut.clone();
    if dir.join("cut").exists() {
        std::thread::spawn(move || {
            fs::read(dir.join("cut")).unwrap();
            cut.send_replace(true);
        });
    }
    let mut node = opened.start()?;
    dev::user::write_serving(&data, node.addr().port(), &workriver_unit::new_id().replace('-', ""))?;
    println!("serving {} on {}", data.display(), node.addr());
    node.run().map_err(anyhow::Error::msg)
}
