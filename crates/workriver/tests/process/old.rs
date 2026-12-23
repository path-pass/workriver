//! The machine service's start (sidecar.md 2.1), before any listener or consumer.
use super::*;
use workriver_sidecar::{host::lock, launch, process};

struct Restart {
    rt: Sidecars,
    queue: Handle,
    table: Arc<Held>,
    agents: Vec<AgentId>,
    lock: std::fs::File,
    owner: Owner,
}

impl Restart {
    fn new(args: &[&str], bounds: Bounds) -> Self {
        let owner = Owner::new();
        let checked = daemon_node::data_dir(&owner.data).unwrap();
        let data = checked.path();
        let tag = {
            let _lock = daemon_node::take_lock(&checked).unwrap();
            sidecars::tag(data).unwrap()
        };
        let port = free_port();
        let mut d = DaemonProcess::spawn(data, port, args);
        let agents = d.ready(data).iter().map(|a| AgentId::parse(a).unwrap()).collect();
        d.kill();
        let file = daemon_node::take_lock(&checked).unwrap();
        lock::Holder::me(None).unwrap().write(&file, &data.join("lock")).unwrap();
        let queue = Handle::new();
        let settings = sidecars::Settings {
            data: data.to_owned(), port, path: String::new(), tag, command: vec![], bounds,
        };
        let rt = Sidecars::new(settings, queue.clone());
        let table = Arc::new(Held::default());
        rt.gate(sidecars::Gates { table: Some(table.clone()), ..Default::default() });
        Self { rt, queue, table, agents, lock: file, owner }
    }

    fn three() -> Self {
        Self::new(&["--world", "", "--script", "old"], Bounds::default())
    }

    fn sidecar(&self, a: &AgentId) -> (u32, u64) {
        sidecar_of(&self.rt.dir(a)).unwrap()
    }

    fn generation(&self, a: &AgentId) -> u32 {
        launch::Launch::read(&self.rt.dir(a)).unwrap().generation
    }

    fn start(&self, a: &AgentId) -> (AgentId, Option<u32>) {
        (a.clone(), Some(self.generation(a)))
    }
}

pub fn command_table() {
    let r = Restart::three();
    let data = &r.owner.data;
    let old: Vec<_> = r.agents.iter().map(|a| r.sidecar(a)).collect();
    let file = data.join("agents/machine.sqlite");
    std::fs::rename(&file, data.join("saved")).unwrap();
    std::fs::create_dir(&file).unwrap();
    node::here(data, data, 0);
    drop(r.lock);
    let checked = daemon_node::data_dir(data).unwrap();
    let result = workriver::machine::Machine::open(&checked, 0);
    let why = result.err().expect("listening without opening the command table").to_string();
    assert!(why.contains(&file.display().to_string()), "{why}");
    let sends = || connection_log().matches("ending a previous sidecar").count();
    assert_eq!(sends(), 0);
    for (a, &(pid, start)) in r.agents.iter().zip(&old) {
        assert!(alive(pid, start));
        assert!(matches!(lock::try_once(&r.rt.dir(a)), Err(lock::Refused::Held)));
    }
    let _lock = daemon_node::take_lock(&checked).unwrap();
    // The same children are provable even with the table broken.
    assert!(r.rt.end_old_sidecars().unwrap().is_empty());
    assert_eq!(sends(), old.len());
    for (pid, start) in old {
        assert_eq!(r.table.sends_to(pid), [libc::SIGKILL]);
        exited(pid, start);
    }
}

pub fn three() {
    let r = Restart::three();
    let worker = &r.agents[2];
    let dir = r.rt.dir(worker);
    let (hp, hs) = harness_of(&dir).unwrap();
    let marker = launch::Launch::read(&dir).unwrap().marker;
    // Regression controls only: neither process is named by the lock's file.
    let (_marked, marked) = marked_process(&dir, "marked", (launch::MARKER, &marker));
    let (_same, same) = marked_process(&dir, "same", ("OTHER", &marker));
    let mut expected = Vec::new();
    for (a, role) in r.agents.iter().zip(["manager", "teamlead", "worker"]) {
        assert_eq!(launch::Launch::read(&r.rt.dir(a)).unwrap().role, role);
        let (pid, start) = r.sidecar(a);
        assert!(alive(pid, start));
        expected.push((pid, libc::SIGKILL));
    }
    let left = r.rt.end_old_sidecars().unwrap();
    expected.sort();
    let mut sent = guard(&r.table.sends).clone();
    sent.sort();
    assert_eq!(sent, expected);
    for a in &r.agents {
        let (pid, start) = r.sidecar(a);
        exited(pid, start);
        assert!(lock::try_once(&r.rt.dir(a)).is_ok());
    }
    assert!(!r.queue.look_pending(worker), "restart arranged a look at a leftover harness");
    assert!(left.is_empty(), "{left:?}");
    assert!(alive(hp, hs));
    // Only an ordinary look asked for this agent starts the harness's grace.
    let first = Instant::now();
    assert_eq!(r.rt.observe(worker, r.generation(worker)), Observed::NotKnown(Unknown::Runs));
    let bounds = Bounds::default();
    let end = first + bounds.harness_term + bounds.harness_kill + 3 * bounds.look_most + READ_BACK;
    Fixture.until("the harness dead at a look", End::By(end), || {
        assert!(r.queue.look_pending(worker), "a look is owed until the harness exits");
        let Event::Look { agent } = r.queue.try_report()? else { panic!("expected a look") };
        assert_eq!(&agent, worker);
        match r.rt.observe(worker, r.generation(worker)) {
            Observed::Dead => Some(()),
            Observed::NotKnown(Unknown::Runs) => None,
            other => panic!("unexpected look: {other:?}"),
        }
    });
    assert!(!process::runs(&process::System, hp, hs).unwrap());
    let sends = guard(&r.table.sent_at);
    assert_eq!(sends[3..].iter().map(|s| (s.0, s.1)).collect::<Vec<_>>(), [(hp, libc::SIGTERM), (hp, libc::SIGKILL)]);
    assert!(sends[3].2 - first >= bounds.harness_term);
    assert!(sends[4].2 - sends[3].2 >= bounds.harness_kill);
    assert!(alive(marked.0, marked.1) && alive(same.0, same.1));
}

// The lock can come free before the process table shows the exit.
fn exited(pid: u32, start: u64) {
    Fixture.until("the previous sidecar's exit", End::Event, || (!process::runs(&process::System, pid, start).unwrap()).then_some(()));
}

pub enum Damage { BadMode, NoHolder, CutShort }

pub fn damaged(damage: Damage) {
    let r = Restart::three();
    let agent = AgentId::parse("0193a000-0000-7000-8000-000000000001").unwrap();
    let dir = r.rt.dir(&agent);
    std::fs::create_dir(&dir).unwrap();
    let mode = if matches!(damage, Damage::BadMode) { 0o755 } else { 0o700 };
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
    let _lock = matches!(damage, Damage::NoHolder).then(|| lock::try_once(&dir).unwrap());
    if matches!(damage, Damage::CutShort) {
        std::fs::write(dir.join(launch::LAUNCH_FILE), "{").unwrap();
    }
    let result = r.rt.end_old_sidecars();
    // The fixture's cleanup must be able to try this lock too.
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let left = result.unwrap();
    if matches!(damage, Damage::CutShort) {
        assert!(left.is_empty(), "{left:?}");
    } else {
        assert_eq!(left, [(agent, None)]);
    }
    for a in &r.agents {
        let (pid, start) = r.sidecar(a);
        assert_eq!(r.table.sends_to(pid), [libc::SIGKILL]);
        exited(pid, start);
    }
}

pub fn changed_mode() {
    let r = Restart::three();
    let a = &r.agents[0];
    let dir = r.rt.dir(a);
    let (pid, start) = r.sidecar(a);
    let mut launch = launch::Launch::read(&dir).unwrap();
    launch.marker = "wrong".into();
    std::fs::write(dir.join(launch::LAUNCH_FILE), serde_json::to_vec(&launch).unwrap()).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let left = r.rt.end_old_sidecars();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(left.unwrap(), [r.start(a)]);
    assert_eq!(r.table.sends_to(pid), [libc::SIGKILL]);
    exited(pid, start);
}

pub fn other_start() {
    let r = Restart::three();
    let a = &r.agents[0];
    let (pid, start) = r.sidecar(a);
    *guard(&r.table.other_start) = Some(pid);
    assert_eq!(r.rt.end_old_sidecars().unwrap(), [r.start(a)]);
    assert!(r.table.sends_to(pid).is_empty());
    assert!(alive(pid, start));
}

pub fn omitted() {
    let r = Restart::three();
    let a = &r.agents[0];
    let (pid, start) = r.sidecar(a);
    *guard(&r.table.omitted) = Some(pid);
    let left = r.rt.end_old_sidecars().unwrap();
    assert!(r.table.sends_to(pid).is_empty());
    assert_eq!(left, [r.start(a)]);
    assert!(alive(pid, start));
}

pub fn other_machine() {
    let r = Restart::three();
    let (pid, start) = r.sidecar(&r.agents[0]);
    let other = lock::Holder { pid, start, boot: process::boot().unwrap(), generation: None };
    other.write(&r.lock, &r.owner.data.join("lock")).unwrap();
    assert!(r.rt.end_old_sidecars().unwrap_err().contains("another process"));
    assert!(guard(&r.table.sends).is_empty());
}

pub fn unproved() {
    let r = Restart::three();
    let file = r.rt.dir(&r.agents[0]).join("lock");
    let mut holder = lock::Holder::read(&file).unwrap();
    holder.boot.push_str("-other");
    std::fs::write(file, serde_json::to_vec(&holder).unwrap()).unwrap();
    let dir = r.rt.dir(&r.agents[1]);
    // A live process with the exact marker, named by the file, but no descriptor of it.
    name_in_lock(&dir, harness_of(&dir).unwrap());
    *guard(&r.table.change) = Some((r.sidecar(&r.agents[2]).0, true));
    let mut expected: Vec<_> = r.agents.iter().map(|a| r.start(a)).collect();
    expected.sort();
    let mut left = r.rt.end_old_sidecars().unwrap();
    left.sort();
    assert_eq!(left, expected);
    assert!(guard(&r.table.sends).is_empty());
    for a in &r.agents {
        let (pid, start) = r.sidecar(a);
        assert!(alive(pid, start));
    }
}

pub fn unlisted() {
    let r = Restart::three();
    r.table.unlistable.store(true, Ordering::SeqCst);
    assert!(r.rt.end_old_sidecars().unwrap_err().contains("cannot be listed"));
    assert!(guard(&r.table.sends).is_empty());
}

pub fn held() {
    // The hook waits for the Holder within BOUND. Give that wait its full budget.
    let bounds = Bounds { look_most: 2 * BOUND, ..Bounds::default() };
    let r = Restart::new(&["--world", "", "--starting"], bounds);
    let worker = &r.agents[0];
    let dir = r.rt.dir(worker);
    let (pid, start) = r.sidecar(worker);
    let hold = r.owner.data.with_extension("hold");
    assert!(matches!(sidecars::holding(&dir), sidecars::Holding::Nothing(_)));
    // The lead's send releases the worker between the two looks.
    *guard(&r.table.before) = Some(Box::new(move |who, _| {
        if who != pid {
            std::fs::remove_file(&hold).unwrap();
            Fixture.until("the worker's Holder", End::Event, || matches!(sidecars::holding(&dir), sidecars::Holding::Sidecar(_)).then_some(()));
        }
    }));
    let left = r.rt.end_old_sidecars().unwrap();
    assert_eq!(r.table.sends_to(pid), [libc::SIGKILL]);
    exited(pid, start);
    assert!(lock::try_once(&r.rt.dir(worker)).is_ok());
    assert!(!left.contains(&r.start(worker)));
}

pub fn surviving() {
    let r = Restart::three();
    let mut expected: Vec<_> = r.agents.iter().map(|a| r.start(a)).collect();
    expected.sort();
    let a = r.sidecar(&r.agents[0]).0;
    let b = r.sidecar(&r.agents[1]).0;
    let c = r.sidecar(&r.agents[2]).0;
    guard(&r.table.refuse).insert(a);
    *guard(&r.table.survives) = Some(b);
    guard(&r.table.no_descriptor).insert(c);
    let mut left = r.rt.end_old_sidecars().unwrap();
    left.sort();
    assert_eq!(left, expected);
    assert_eq!(*guard(&r.table.refused), [(a, libc::SIGKILL)]);
    assert_eq!(*guard(&r.table.sends), [(b, libc::SIGKILL)]);
    for a in &r.agents {
        let (pid, start) = r.sidecar(a);
        assert!(alive(pid, start));
    }
    // An ordinary look starts the waiter for a sidecar that leaves later.
    let lead = &r.agents[1];
    assert_eq!(r.rt.observe(lead, r.generation(lead)), Observed::NotKnown(Unknown::Held));
    crash(&r.rt.dir(lead), r.generation(lead));
    r.queue.look_after(&r.agents[0], BOUND);
    let report = Fixture.until("the look when the lock came free", End::after(BOUND), || r.queue.try_report());
    assert!(matches!(report, Event::Look { agent } if agent == *lead), "no look when the lock came free");
}

pub fn scope() {
    // Regression control only: no lock in the directory being read names this sidecar.
    let other = Owner::new();
    let tag = {
        let _lock = daemon_node::take_lock(&daemon_node::data_dir(&other.data).unwrap()).unwrap();
        sidecars::tag(&other.data).unwrap()
    };
    let mut d = DaemonProcess::spawn(&other.data, free_port(), &["--world", ""]);
    d.ready(&other.data);
    d.kill();
    let dir = other.data.join("agents").join(Names::read(&other.data).lead.as_str());
    let foreign = sidecar_of(&dir).unwrap();
    assert!(launch::Launch::read(&dir).unwrap().marker.ends_with(&tag));

    let r = Restart::three();
    let mut expected: Vec<_> = r.agents.iter().map(|a| r.start(a)).collect();
    expected.sort();
    // The right lock and pid are not enough with a different agent or directory tag.
    let [a, b] = &r.agents[..2] else { unreachable!() };
    let own = sidecars::read_tag(&r.owner.data).unwrap().unwrap();
    guard(&r.table.markers).insert(r.sidecar(a).0, format!("{}/{}/{own}", r.agents[2], r.generation(a)));
    guard(&r.table.markers).insert(r.sidecar(b).0, format!("{b}/{}/{tag}", r.generation(b)));
    *guard(&r.table.descendant) = Some(r.sidecar(&r.agents[2]).0);
    let mut left = r.rt.end_old_sidecars().unwrap();
    left.sort();
    assert_eq!(left, expected);
    assert!(guard(&r.table.sends).is_empty());
    assert!(alive(foreign.0, foreign.1));
}
