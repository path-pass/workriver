//! L1, machines.md 12.1. Run with --link control, --link D-A1 etc. or --link all.
//! The controls run the same scenario and checks without a kill. Keep the controls
//! and the cuts together when moving a row into the daily cases at its step.
use super::*;
use std::fs;
use std::os::unix::net::UnixListener;
use workriver_sidecar::process::start;
use workriver::link::SILENCE;

mod local;
mod commands;
pub use commands::post_files_reply;
pub mod day;
pub mod cost;
pub mod joining;
mod output;
pub mod reads;
pub use output::{batch_failure, interrupted_start, ended, raw_source, approval_from_earlier_start, approval_output, empty_output, output_without_identity, opening_output, output_boundary, output_pages, output_question, retry_output, live_rows, stopped_machine, turns, unreadable_output};
pub use local::machine_service;

fn data_node(given: &Path) -> Opened {
    let data = &daemon_node::data_dir(given).unwrap();
    let opened = daemon_node::Node::data(data, given, daemon_node::serve_lock(data).unwrap(), None).unwrap();
    assert_eq!(daemon_node::take_lock(data).is_ok(), !data.path().ends_with("machine"), "machine lock");
    assert!(daemon_node::serve_lock(data).is_err(), "the data service did not keep serve.lock");
    opened
}

fn data_up(data: &Path) -> Up {
    let opened = data_node(data);
    let spy = Arc::new(Spy::default());
    let _ = spy.queue.set(opened.handle().clone());
    Up { opened, rt: None, spy }
}

struct Row {
    point: &'static str,
    step: u8,
    data: Option<&'static str>,
    machine: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row { point: "KClose", step: 3, data: Some("D-KClose"), machine: None },
    Row { point: "KOrder", step: 3, data: Some("D-KOrder"), machine: None },
    Row { point: "KInsert", step: 3, data: None, machine: Some("M-KInsert") },
    Row { point: "KKeep", step: 3, data: None, machine: Some("M-KKeep") },
    Row { point: "KPause", step: 3, data: Some("link_pause_commands"), machine: None },
    Row { point: "KWork", step: 3, data: None, machine: Some("M-KWork") },
    Row { point: "KMark", step: 3, data: Some("D-KMark"), machine: Some("M-KMark") },
    Row { point: "KHalf", step: 3, data: Some("D-KHalf"), machine: None },
    Row { point: "KPost", step: 3, data: Some("D-KPost"), machine: None },
    Row { point: "KReply", step: 3, data: Some("D-KReply"), machine: Some("M-KReply") },
    Row { point: "KUpdate", step: 3, data: None, machine: Some("M-KUpdate") },
    Row { point: "KSave", step: 3, data: None, machine: Some("M-KSave") },
    Row { point: "Start", step: 3, data: Some("D-Start"), machine: None },
    Row { point: "End", step: 3, data: Some("D-End"), machine: None },
    Row { point: "Sweep", step: 3, data: Some("D-Sweep"), machine: None },
    Row { point: "O5", step: 2, data: Some("D-O5"), machine: None },
    Row { point: "O1", step: 2, data: Some("D-O1"), machine: None },
    Row { point: "O1M", step: 2, data: None, machine: Some("M-O1") },
    Row { point: "O2", step: 2, data: Some("D-O2"), machine: None },
    Row { point: "O3", step: 2, data: Some("D-O3"), machine: Some("M-O3") },
    Row { point: "O4", step: 2, data: Some("D-O4"), machine: Some("M-O4") },
    Row { point: "A1", step: 3, data: Some("D-A1"), machine: Some("M-A1") },
    Row { point: "A2", step: 3, data: Some("D-A2"), machine: Some("M-A2") },
    Row { point: "A3", step: 7, data: Some("D-A3"), machine: Some("M-A3") },
    Row { point: "A4", step: 6, data: Some("D-A4"), machine: Some("M-A4") },
    Row { point: "A5", step: 6, data: Some("D-A5"), machine: Some("M-A5") },
    Row { point: "T1", step: 7, data: Some("D-T1"), machine: Some("M-T1") },
    Row { point: "T2", step: 7, data: Some("D-T2"), machine: Some("M-T2") },
    Row { point: "P1", step: 6, data: Some("D-P1"), machine: Some("M-P1") },
    Row { point: "P2", step: 6, data: Some("D-P2"), machine: Some("M-P2") },
    Row { point: "C1", step: 6, data: Some("D-C1"), machine: Some("M-C1") },
    Row { point: "C2", step: 6, data: Some("D-C2"), machine: Some("M-C2") },
    Row { point: "C3", step: 7, data: Some("D-C3"), machine: Some("M-C3") },
    Row { point: "C4", step: 7, data: Some("D-C4"), machine: Some("M-C4") },
    Row { point: "C5", step: 7, data: Some("D-C5"), machine: Some("M-C5") },
    Row { point: "A6", step: 8, data: None, machine: Some("M-A6") },
    Row { point: "T3", step: 7, data: Some("D-T3"), machine: None },
];

/// A point's control and its selected cuts share one test process.
pub fn cases(args: &[String], isolated: bool) -> i32 {
    let mut results = Vec::new();
    let mut points = Vec::new();
    for row in ROWS {
        let selected = |name: &str| args.iter().any(|a| a == name || a == "all");
        let reports: &[&str] = match row.point {
            "Start" => &["link_start_confirmation_lost", "link_start_redispatched"],
            "End" => &["link_end_confirmation_lost"],
            "Sweep" => &["link_sweep_confirmation_lost", "link_sweep_redispatched"],
            _ => &[],
        };
        let cuts: Vec<_> = reports.iter().copied().chain(row.data).chain(row.machine).filter(|n| selected(n)).collect();
        if cuts.is_empty() && !selected(row.point) && !selected("control") {
            continue;
        }
        if !isolated {
            points.push((row.point, cuts));
            continue;
        }
        let control = runner::cell(row.point, || run(row.point, None));
        println!("control {} ... {}", row.point, if control { "ok" } else { "FAILED" });
        results.push(control);
        for name in cuts {
            let step = if row.point.starts_with(['O','K']) { row.step } else if name.starts_with('M') { row.step.max(8) } else { row.step };
            let ok = control && runner::cell(name, || run(row.point, Some(name)));
            println!(
                "test {name} (step {step}) ... {}",
                if !control {
                    "NO CONTROL"
                } else if ok {
                    "ok"
                } else {
                    "FAILED"
                }
            );
            results.push(ok);
        }
    }
    if !isolated {
        let jobs = runner::jobs();
        assert!(!points.is_empty(), "choose control, a point, a cell or all");
        let exe = std::env::current_exe().unwrap();
        let failed = runner::failures(&points, jobs, |(point, cuts)| {
            runner::run(point, Command::new(&exe).args(["--case", "--link", point]).args(cuts), jobs, None)
        });
        return i32::from(!failed.is_empty());
    }
    assert!(!results.is_empty(), "choose control, a point, a cell or all");
    i32::from(results.contains(&false))
}

struct Service {
    role: &'static str,
    machine_port: Option<u16>,
    child: Child,
    born: Option<u64>,
    reaped: bool,
}

impl Service {
    fn start(root: &Path, role: &'static str, port: u16, point: &str) -> Self {
        Self::start_with(root, role, port, point, &[])
    }

    fn start_with(root: &Path, role: &'static str, port: u16, point: &str, old: &[&str]) -> Self {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        if point=="KMark" && role=="--link-machine-service" {
            cmd.env("RUST_LOG","workriver::machine::command=warn")
                .stderr(fs::OpenOptions::new().append(true).create(true).open(root.join("warnings")).unwrap());
        }
        let child = cmd.arg(role).arg(root).arg(port.to_string()).arg(point)
            .args(old).env("SHELL", node::login_shell(root, "")).spawn().unwrap();
        let machine_port = (role == "--link-machine-service").then_some(port);
        let service = Self { role, machine_port, born: start(child.id()), child, reaped: false };
        assert!(service.born.is_some(), "the new child's start time");
        service
    }

    fn running(&self) -> bool {
        workriver_sidecar::process::runs(&workriver_sidecar::process::System, self.child.id(), self.born.unwrap()).unwrap()
    }

    fn check(&self) {
        assert!(self.running(), "service {} exited", self.child.id());
    }

    fn kill(&mut self) {
        self.reap();
        if let Some(port) = self.machine_port { node::reserve_again(port).unwrap(); }
    }

    fn reap(&mut self) {
        if !self.reaped {
            self.reaped = true;
            runner::stop(&mut self.child, self.role);
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.reap();
    }
}

// The gate is one shot. A restart never has to pass its own gate again.
fn hold(root: &Path, point: &str) {
    if fs::rename(root.join(point), root.join("held")).is_ok() {
        let mut s = std::os::unix::net::UnixStream::connect(root.join("gate")).unwrap();
        s.read_exact(&mut [0]).expect("the test releases the gate");
    }
}

pub fn host(dir: &Path) {
    let root = dir.parent().unwrap().parent().unwrap().parent().unwrap();
    if root.join("directories").exists() {
        cost::writer(dir,root);
        std::process::exit(0);
    }
    let launch = launch_of(dir);
    let generation = launch["generation"].as_u64().unwrap();
    writeln!(fs::OpenOptions::new().append(true).create(true).open(dir.join("starts")).unwrap(), "{generation}").unwrap();
    // O1 creates the instance directory. Only now can the first worker's
    // harness be told to stay silent until the launch deadline.
    if ["T1", "T2", "T3"].iter().any(|p| root.join(p).exists()) {
        fs::write(dir.join("mute"), "").unwrap();
    } else if dir.join("mute").exists() {
        fs::remove_file(dir.join("mute")).unwrap();
    }
    hold(root, "A6");
    hold(root, &format!("start-{}", launch["agent"].as_str().unwrap()));
    if root.join("C1").exists() {
        fs::write(root.join("machine/pause-close"), "").unwrap();
    }
}

/// A real machine and a data service with its consumer stopped so the
/// test can inspect exactly what the entry queued.
fn with_link(
    prepare: impl FnOnce(&workriver::link::server::Server),
    check: impl FnOnce(&workriver::link::server::Server, &World, u16, &str, &Handle, &Path, &mut Run),
) {
    with_pair("check", |opened, _| prepare(opened.link()), check)
}

fn with_pair(
    mode: &str,
    prepare: impl FnOnce(&Opened, &World),
    check: impl FnOnce(&workriver::link::server::Server, &World, u16, &str, &Handle, &Path, &mut Run),
) {
    let owner = Owner::new();
    let root = owner.data.parent().unwrap();
    node::here(&owner.data, &owner.data, 0);
    let opened = data_node(&owner.data);
    let n = node::Node::over(tempfile::tempdir().unwrap(), node::mid(node::A), opened.parts());
    let w = World::on(n);
    let bound = Bound::Sidecar { agent: w.manager.id.clone(), generation: w.manager.generation };
    let token = w.n.b.write(|u| access::issue(w.n.b, u, &bound)).unwrap();
    node::here(&root.join("machine"), &owner.data, 0);
    let server = opened.link();
    prepare(&opened, &w);
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let service = opened.listen(&rt).unwrap();
    let port = free_port();
    #[cfg(target_os = "macos")]
    assert_eq!(Command::new("lsof").args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN"]).status().unwrap().code(), Some(1));
    let mut run = Run {
        by: Instant::now() + 4 * Bounds::default().launch,
        machine: Service::start(root, "--link-machine-service", port, mode),
        data: None,
    };
    run.until("machine bound", End::Input, || server.bound(&w.n.me));
    // Sidecar upgrades need the machine to have received the confirmation.
    if mode == "check" { output::reached(&run, root, "walked\n"); }
    check(server, &w, port, token.expose(), opened.handle(), root, &mut run);
    run.machine.kill();
    service.abort();
}

pub fn removed_machine() {
    with_link(|_| {}, |_, w, port, token, _, _, _| {
        assert_eq!(upgrade_status(port, Some(token)), 101);
        w.n.raw().execute("UPDATE machine SET state='removed' WHERE id=?1", [w.n.me.as_str()]).unwrap();
        assert_eq!(upgrade_status(port, Some(token)), 401, "a machine removed after opening");
    });
}

pub fn different_command_table() {
    with_link(|_| {}, |_, w, port, token, _, _, _| {
        assert_eq!(upgrade_status(port, Some(token)), 101);
        w.n.raw().execute("UPDATE machine SET command_table=?2 WHERE id=?1", [w.n.me.as_str(), &workriver_unit::new_id()]).unwrap();
        assert_eq!(upgrade_status(port, Some(token)), 401, "another command table after opening");
    });
}

fn upgrade(port: u16, token: &str) -> impl std::future::Future<Output = Result<Stream, u16>> + use<> {
    use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Error};
    let mut req = format!("ws://127.0.0.1:{port}/api/sidecar").into_client_request().unwrap();
    req.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    async move {
        match tokio_tungstenite::connect_async(req).await {
            Ok((socket, _)) => Ok(socket),
            Err(Error::Http(r)) => Err(r.status().as_u16()),
            Err(_) => panic!("upgrade failed without an HTTP status"),
        }
    }
}

pub fn hello_uses_the_token() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    with_link(|server| {
        assert!(server.gates.notice.set(Arc::new(move |e| {
            if let Event::Connected { agent, generation, .. } = e { tx.try_send((agent.clone(), *generation)).unwrap(); }
        })).is_ok());
    }, |_, w, port, token, _, _, run| {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let mut ws = rt.block_on(upgrade(port, token)).unwrap();
        rt.block_on(ws.send(Message::text(hello(&AgentId::parse(&workriver_unit::new_id()).unwrap(), 9)))).unwrap();
        let connected = run.until("hello queued", End::Input, || rt.block_on(async {
            tokio::select! {
                message = rx.recv() => Some(message.expect("channel disconnected before hello queued")),
                frame = tokio::time::timeout(Duration::from_millis(20), ws.next()) => match frame {
                    Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => { ws.flush().await.unwrap(); None }
                    Ok(_) => panic!("hello refused or connection ended"),
                    Err(_) => None,
                },
            }
        }));
        assert_eq!(connected, (w.manager.id.clone(), w.manager.generation));
    });
}

pub fn replaced_during_check() {
    let (checked, when_checked) = std::sync::mpsc::channel();
    with_link(|server| {
        assert!(server.gates.checked.set(Arc::new(move |conn| { checked.send(conn).unwrap(); })).is_ok());
    }, |server, w, port, token, queue, root, run| {
        // Hold the machine after it took the link, outside the HTTP deadline.
        let gate = UnixListener::bind(root.join("gate")).unwrap();
        fs::write(root.join("checking"), "").unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let attempt = rt.spawn(upgrade(port, token));
        run.until("machine took the link", End::TestAction, || {
            assert!(!attempt.is_finished(), "upgrade ended before the check");
            root.join("held").exists().then_some(())
        });
        gate.set_nonblocking(true).unwrap();
        let mut held = run.until("the check held", End::TestAction, || incoming(&gate));
        let old = server.bound(&w.n.me).unwrap();
        let by = End::after(SILENCE + READ_BACK);
        server.hang_up_all();
        run.until("replacement bound", by, || server.bound(&w.n.me).filter(|m| !Arc::ptr_eq(&old, m)));
        held.write_all(&[1]).unwrap();
        run.until("upgrade answered", End::Input, || attempt.is_finished().then_some(()));
        assert_eq!(fs::read_to_string(root.join("checked")).unwrap(), "200");
        assert_eq!(rt.block_on(attempt).unwrap().err(), Some(503));
        let conn = when_checked.try_recv().unwrap();
        // Only removal of this registration by End queues Disconnected.
        run.until("the new link discarded the reservation", End::Event, || (queue.ends_waiting(conn) == 1).then_some(()));
    });
}

pub fn data_service(args: &[String]) -> i32 {
    let root = Path::new(&args[0]);
    let data = if root.join("shared").exists() { root.join("machine") } else { root.join("data") };
    let port = args[1].parse().unwrap();
    let point = args[2].as_str();
    let opened = data_up(&data);
    local::Remote::observe(root, &opened.opened);
    let bound = opened.opened.link().clone();
    if point.starts_with('K') {
        let log = output::observe(root.to_owned());
        let server = Arc::downgrade(&bound);
        assert!(bound.gates.command_test.set(Box::new(move |n, stage, status| {
            if status==409 && let Some(r) = server.upgrade().unwrap().command_refused(&node::mid(node::A)) {
                log(&format!("refusal {}",r.reason));
            }
            log(&format!("data-{stage} {n} {status}"));
        })).is_ok());
    }
    let working = point=="KWork";
    let point = if working { "A5" } else { point };
    if point.starts_with('O') {
        let dir = root.to_owned();
        assert!(opened.opened.parts().output.at_commit.set(Box::new(move |committed,_,_| {
            hold(&dir, if committed { "O3" } else { "O2" });
        })).is_ok());
    }
    if point == "O5" {
        let dir = root.to_owned();
        assert!(bound.gates.answering_output.set(Box::new(move || { hold(&dir,"answering"); None })).is_ok());
    }
    if point == "A5" {
        let cut = bound.gates.cut.clone();
        let gates = root.to_owned();
        std::thread::spawn(move || {
            Fixture.until("cut the link", End::TestAction, || gates.join("cut").exists().then_some(()));
            cut.send_replace(true);
            Fixture.until("restore the link", End::TestAction, || gates.join("restore").exists().then_some(()));
            cut.send_replace(false);
        });
    }
    if data.join("names.json").exists() {
        let mut case = Case::from_up(opened, &data, port);
        fs::write(root.join("reopened"), "").unwrap();
        if point == "KClose" {
            case.until("replay held",End::TestAction,|| root.join("held").exists().then_some(()));
            case.port = case.node.as_ref().unwrap().addr().port();
            let x = case.x();
            let by = End::By(close_deadline());
            case.ok("POST",&format!("/api/agents/{x}/close"),&case.user_token(),Some(json!({"generation":1})));
            case.closed(&x,1,by);
            fs::write(root.join("closed"),"").unwrap();
        }
        loop {
            std::thread::park();
        }
    }
    if matches!(point, "Start" | "End" | "Sweep") {
        let redispatch = root.join("redispatch").exists();
        let c = Case::build(opened, data, port, None, false, false);
        let u = c.users.as_ref().unwrap();
        let prepare = || publish_marker(root.join("prepared"), u.manager.as_str()).unwrap();
        {
            prepare();
            // The machine receives the opening answer after LinkOpened
            // was queued. The binding alone is visible before that enqueue.
            output::reached(&c, root, "connected\n");
            // Neither connection counter reaches u64::MAX in this test,
            // so the disconnect has no effect. Taking it from the FIFO
            // proves the consumer finished the opening.
            let queue = c.node.as_ref().unwrap().handle();
            let conn = Conn(u64::MAX);
            queue.put(Event::Disconnected { conn });
            c.until("opening handled", End::Event, || (queue.ends_waiting(conn) == 0).then_some(()));
        }
        if point == "Sweep" {
            c.n.raw().execute_batch(
                "CREATE TABLE receipts(id TEXT);
                 CREATE TRIGGER saw_receipt AFTER UPDATE OF result ON sweep
                 BEGIN INSERT INTO receipts VALUES(NEW.id); END;"
            ).unwrap();
            user_sweep(&c);
        } else {
            workriver::projects::start_manager_again(c.b(), &u.user, &u.project, |_| Ok(true)).unwrap();
        }
        if redispatch {
            // No dispatch precedes the first opening. Replace that link
            // while the first order is held on the way to the machine.
            c.until("first order", End::Event, || root.join("ordered").exists().then_some(()));
            bound.hang_up_all();
        }
        loop { std::thread::park(); }
    }
    if point.starts_with('O') {
        let mut case = Case::build(opened, data, port, None, false, false);
        case.until("machine registered", End::Input, || bound.bound(&case.n.me));
        fs::write(root.join("prepared"), "").unwrap();
        if point == "OSource" {
            let agent = &case.users.as_ref().unwrap().manager;
            case.until("machine reported an unreadable file", End::Event, || {
                output::trace(root).contains(&format!("failed {agent} cannot read output")).then_some(())
            });
            case.port = case.node.as_ref().unwrap().addr().port();
            let page = case.ok("GET", &format!("/api/agents/{agent}/output"), &case.user_token(), None);
            assert_eq!(page["stopped"], "source");
            fs::write(root.join("reported"), "").unwrap();
        }
        loop { std::thread::park(); }
    }
    let mut c = Case::build(opened, data, port, None, false, true);
    if point.starts_with('K') {
        let x = c.start_x_unwaited();
        up(&c, &x, 1);
        if point=="KPause" { commands::page(&mut c,root,&bound,&x); }
        if point == "KOrder" {
            let w = &c.parts().work;
            let task = w.add_task(&c.tl(), &c.names.intent, &node::world::new_task(workriver::work::Kind::Implement, "queued")).unwrap();
            w.assign(&c.tl(), &task, &x).unwrap();
        }
        fs::write(root.join("prepared"), "").unwrap();
        loop { std::thread::park(); }
    }
    if point == "A5" {
        let u = c.users.as_ref().unwrap();
        workriver::projects::start_manager_again(c.n.b, &u.user, &u.project, |_| Ok(true)).unwrap();
        up(&c, &u.manager, 2);
        let processes = |who| workriver::views::machine::of_agent(&c.parts().agents, who, &u.manager);
        let other = c.n.caller_of(&c.n.stand_agent(&c.names.lead));
        assert!(processes(&other).is_err());
        assert!(!root.join("listed").exists(), "a refused read reached the machine");
        fs::write(root.join("unreadable"), "").unwrap();
        let why = processes(&u.user).err().expect("a failed process read returned a list");
        assert!(why.to_string().contains("cannot be listed"), "{why}");
        fs::remove_file(root.join("unreadable")).unwrap();
        let shown = processes(&u.user).unwrap();
        let mut selected = shown.entries.into_iter().find(|e| e.entry.sidecar).expect("O6 did not read the machine's sidecar");
        // The old list has no fence. It cannot end the manager. Only
        // the entry that the user selected can appear in the receipt.
        selected.entry.fence = None;
        let pid = selected.entry.pid;
        let order = workriver::inputs::sweep(c.b(), &u.user, c.parts().me, vec![selected]).unwrap();
        let id = workriver::inputs::order(&order.id);
        wait_for_agent(&c, &u.manager, 2, "sweep confirmed", End::Input, |_| root.join("sweep-confirmed").exists());
        let result: String = c.n.raw().query_row("SELECT result FROM sweep WHERE id=?1 AND progress='confirmed'",
            [order.id.as_str()], |row| row.get(0)).unwrap();
        assert_eq!(pids(&serde_json::from_str(&result).unwrap(), "unverifiable"), vec![pid]);
        assert_eq!(fs::read_to_string(root.join("sweep-confirmed")).unwrap(), id.as_str());
        // Told of the lead's message, it may be in a short turn: idle again after it.
        wait_for_agent(&c, &u.manager, 2, "the manager goes on", End::Input, |state| state == AgentState::Idle);
        assert_eq!(upgrade_status(port, Some(&c.agent_token(&u.manager))), 401);
        let old = Bound::Sidecar { agent: u.manager.clone(), generation: 1 };
        let old = c.b().write(|unit| access::issue(c.b(), unit, &old)).unwrap();
        assert_eq!(upgrade_status(port, Some(old.expose())), 401);
        assert_eq!(upgrade_status(c.node.as_ref().unwrap().addr().port(), Some(old.expose())), 404);
    }
    // Read every committed change, including a stopped row overwritten
    // before the next read, and count settlements of the same delivery.
    c.n.raw()
        .execute_batch(
            "CREATE TABLE stopped(agent TEXT);
         CREATE TRIGGER saw_stop AFTER UPDATE OF state ON agent WHEN NEW.state = 'stopped'
         BEGIN INSERT INTO stopped VALUES(NEW.id); END;
         CREATE TABLE accounted(agent TEXT, generation INTEGER);
         CREATE TRIGGER saw_accounting AFTER UPDATE OF closed_generation ON agent
         WHEN NEW.closed_generation IS NOT NULL AND NEW.closed_generation=NEW.generation
         BEGIN INSERT INTO accounted VALUES(NEW.id, NEW.closed_generation); END;
         CREATE TABLE settled(thing TEXT);
         CREATE TRIGGER saw_effect AFTER UPDATE OF state ON delivery WHEN NEW.state = 'effect'
         BEGIN INSERT INTO settled VALUES(NEW.thing_id); END;",
        )
        .unwrap();
    if working {
        // A worker's death and new claim are one update (services.md 5.3).
        // Only the manager and lead pass through a stored stopped state.
        c.n.raw().execute_batch("CREATE TRIGGER saw_worker_claim AFTER UPDATE OF generation ON agent
            WHEN OLD.role='worker' AND OLD.state IN ('working','lost') AND NEW.state='starting'
            AND NEW.generation=OLD.generation+1 BEGIN INSERT INTO stopped VALUES(OLD.id); END;").unwrap();
    }
    if point == "Restart" {
        let x = c.start_x_unwaited();
        up(&c, &x, 1);
        let dir = root.join("machine/agents").join(x.as_str());
        crash(&dir, 1);
        wait_after_crash(&c, &x, 1, "first start died");
        assert_eq!(upgrade_status(port, Some(access::Secret::sample().expose())), 401);
        assert!(c.n.restarts(&x).is_empty());
        let old = c.post(&x, "reply");
        fs::write(root.join("Restart"), "").unwrap();
        fs::write(root.join("A4"), "").unwrap();
        assert_eq!(c.resume(&x), 2);
        publish_marker(root.join("prepared"), old.as_str()).unwrap();
        loop { std::thread::park(); }
    }
    if point == "T2" { fs::write(root.join("wait-exit"), "").unwrap(); }
    fs::write(root.join(point), "").unwrap();
    let x = c.start_x_unwaited();
    let dir = root.join("machine/agents").join(x.as_str());
    if point == "A2" {
        wait_for_agent(&c, &x, 1, "launch held", End::TestAction, |_| root.join("held").exists());
        c.close(&x, 1);
    } else if point.starts_with('T') {
        // The owner can read the recorded end once we publish "prepared".
        c.launch_deadline(&root.join("machine"), &x, 1);
    } else if !matches!(point, "A1" | "A3" | "A4" | "A6") {
        up(&c, &x, 1);
        if point.starts_with('C') {
            if matches!(point, "C3" | "C4" | "C5") {
                if point == "C4" {
                    fs::write(dir.join("shapes"), "far").unwrap();
                    let msg = thing(&c.post(&x, "spawn"));
                    wait_for_agent(&c, &x, 1, "the harness spawned its children", End::TestAction, |_| {
                        if dir.join("spawned-1").exists() { return true }
                        assert!(!c.dstate(&msg).0.ended(), "spawn prompt ended before its input");
                        false
                    });
                    let mut shapes = Shapes::new(&dir.join("spawned-1"));
                    shapes.try_read().expect("the published list of shapes");
                    assert!(shapes.alive("far"));
                    std::mem::forget(shapes);
                }
                crash(&dir, 1);
                wait_after_crash(&c, &x, 1, "worker stopped after crash");
            }
            c.close(&x, 1);
        } else {
            c.post(&x, if point == "A5" { "released" } else { "reply" });
        }
    }
    let first = matches!(point, "A6" | "T1" | "T2").then(|| bound.bound(&c.n.me).unwrap());
    fs::write(root.join("prepared"), "").unwrap();
    if let Some(first) = first {
        c.until("new machine bound", End::Input, || {
            let next = bound.bound(&c.n.me).filter(|b| b.start != first.start)?;
            publish_marker(root.join("remaining"), serde_json::to_vec(&next.remaining).unwrap()).unwrap();
            Some(())
        });
    }
    loop {
        std::thread::park();
    }
}

pub fn restart_cut() {
    scenario("Restart", None, false);
}

// The first give is still in the data service. Kill it, leaving the
// sidecar waiting for its batch. The very same message must come back.
fn first_give(run: &mut Run, root: &Path, data: &Path, port: u16, gate: UnixListener) {
    let x = Names::read(data).x.unwrap();
    let dir = root.join("machine/agents").join(x.as_str());
    let old = ThingId::parse(&fs::read_to_string(root.join("prepared")).unwrap()).unwrap();
    gate.set_nonblocking(true).unwrap();
    let _held = run.until("give before send", End::TestAction, || {
        assert_eq!(ro_agent(data, &x).unwrap(), (2, "starting".into()));
        incoming(&gate)
    });
    let by = End::By(launch_end(&recorded_time(&root.join("machine"), &x, 2)));
    let notices = || {
        ro(data).prepare("SELECT id FROM message WHERE recipient=?1 AND author='system'
            AND text=?2").unwrap().query_map((Recipient::Agent(x.clone()).code(), node::stand::RESTART),
            |r| r.get::<_,String>(0)).unwrap().collect::<Result<Vec<_>,_>>().unwrap()
    };
    let before = notices();
    assert_eq!(before.len(), 1);
    let notice = ThingId::parse(&before[0]).unwrap();
    assert_eq!(ro_position(data, &x), Some((2, 0)));
    assert_eq!(ro_state(data, &notice).as_deref(), Some("waiting"));
    run.data.take().unwrap().kill();
    run.data = Some(Service::start(root, "--link-data-service", port, "Restart"));
    run.until("the backlog ran", by, || {
        let (generation, state) = ro_agent(data, &x).unwrap();
        assert_eq!(generation, 2);
        assert!(!matches!(state.as_str(), "stopped" | "closed"));
        (ro_state(data, &old).as_deref() == Some("effect")).then_some(())
    });
    assert_eq!(notices(), before);
    let id = |m| workriver::delivery::prompt_id(m, &Recipient::Agent(x.clone()).code());
    let first = fs::read_to_string(root.join("first-batch")).unwrap();
    assert!(first.contains(&id(&notice)) && first.contains(&id(&old)));
    let log = fs::read_to_string(dir.join("harness.log")).unwrap();
    let prompts: Vec<_> = log.lines().filter(|l| l.starts_with("whole") && l.contains("\"t\":\"prompt\"")).collect();
    assert_eq!(prompts.len(), 2, "{prompts:?}");
    assert!(prompts[0].contains(&id(&notice)) && prompts[1].contains(&id(&old)));
}

fn prompts(dir: &Path, id: &str) -> usize {
    fs::read_to_string(dir.join("harness.log"))
        .unwrap_or_default()
        .lines()
        .filter(|l| l.starts_with("whole") && l.contains("\"t\":\"prompt\"") && l.contains(id))
        .count()
}

fn entry(dir: &Path, kind: &str, state: &str) -> bool {
    use workriver::store::rusqlite::{Connection, OpenFlags};
    let f = Connection::open_with_flags(dir.join("output.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    f.query_row("SELECT EXISTS(SELECT 1 FROM entry WHERE kind=?1 AND state=?2)", [kind, state], |r| r.get(0)).unwrap()
}

struct ShapeGuard(PathBuf);
impl Drop for ShapeGuard {
    fn drop(&mut self) {
        if let Ok(dirs) = fs::read_dir(self.0.join("agents")) {
            for dir in dirs.flatten().filter(|d| node::procs::instance(&d.path())) {
                drop(Shapes::new(&dir.path().join("spawned-1")));
            }
        }
        let left = left_made();
        if !left.is_empty() {
            report(format!("left: {left:?}"));
        }
    }
}

pub fn wait_failure() {
    use AgentState::*;
    for state in [Lost, Closed] {
        assert!(check_start(state, None).is_err(), "{state:?}");
    }
    assert!(check_start(Stopped, Some("failed")).is_err());
    assert!(check_start(Stopped, None).is_ok());
    assert_eq!(after_crash(Lost, None), Ok(false));
    assert_eq!(after_crash(Stopped, None), Ok(true));
    assert!(after_crash(Closed, None).is_err());
    assert!(after_crash(Starting, None).is_err());
    assert!(after_crash(Lost, Some("failed")).is_err());
    assert!(after_crash(Stopped, Some("failed")).is_err());
}

fn after_crash(state: AgentState, error: Option<&str>) -> Result<bool, &str> {
    // The connection may end before the machine can prove death.
    if let Some(why) = error { return Err(why) }
    match state {
        AgentState::Closed => Err("closed before the close was asked"),
        AgentState::Starting => Err("the worker started again"),
        _ => Ok(state == AgentState::Stopped),
    }
}

fn wait_after_crash(c: &Case, agent: &AgentId, generation: u32, what: &str) {
    c.until(what, End::Event, || {
        let a = c.agent(agent);
        assert_eq!(a.generation, generation, "{what}: {agent} changed generation");
        after_crash(a.state, a.start_error.as_deref()).unwrap_or_else(|e| panic!("{what}: {agent}: {e}")).then_some(())
    });
}

fn check_start(state: AgentState, error: Option<&str>) -> Result<(), &str> {
    match (state, error) {
        (_, Some(why)) => Err(why),
        (AgentState::Lost, _) => Err("lost"),
        (AgentState::Closed, _) => Err("closed"),
        _ => Ok(()),
    }
}

fn wait_for_agent(c: &Case, agent: &AgentId, generation: u32, what: &str, by: End, fact: impl Fn(AgentState) -> bool) {
    c.until(what, by, || {
        let a = c.agent(agent);
        // X1 and X12 may not have claimed the start yet. The old closed
        // row says nothing about the requested generation.
        if a.generation < generation { return None }
        assert_eq!(a.generation, generation, "{agent} started again");
        check_start(a.state, a.start_error.as_deref()).unwrap_or_else(|e| panic!("{what}: {agent}: {e}"));
        fact(a.state).then_some(())
    });
}

pub fn up(c: &Case, agent: &AgentId, generation: u32) {
    let by = End::By(c.launch_deadline(&c.data.with_file_name("machine"), agent, generation));
    wait_for_agent(c, agent, generation, &format!("{agent} start {generation}"), by, |state| state == AgentState::Idle);
}

struct Run {
    machine: Service,
    data: Option<Service>,
    by: Instant,
}

impl Wait for Run {
    // A control and its cuts share a process, each with its own guard.
    fn guard_end(&self) -> Instant { self.by }

    fn check(&self) {
        self.machine.check();
        if let Some(data) = &self.data { data.check(); }
    }

    fn dump(&self) -> String {
        let state = |s: &Service| (s.child.id(), s.running());
        format!("service (pid, running): machine {:?}, data {:?}", state(&self.machine), self.data.as_ref().map(state))
    }
}

fn incoming(listener: &UnixListener) -> Option<std::os::unix::net::UnixStream> {
    match listener.accept() {
        Ok((s, _)) => {
            s.set_nonblocking(false).unwrap();
            Some(s)
        }
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => None,
        Err(e) => panic!("{e}"),
    }
}

/// The three roles lose only their connection, in the middle of a turn.
pub fn disconnect() {
    run("A5", Some("link"));
}

pub fn late_holder() {
    run("A6", Some("M-late"));
}

fn run(point: &str, cut: Option<&str>) {
    if point.starts_with('K') { scenario(point, cut, true); }
    scenario(point, cut, false);
}

fn scenario(point: &str, cut: Option<&str>, shared: bool) {
    let mut owner = Owner::new();
    let root = owner.data.parent().unwrap().to_owned();
    let data = if shared {
        fs::write(root.join("shared"), "").unwrap();
        root.join("machine")
    } else { owner.data.clone() };
    owner.data = root.join("machine");
    let machine_dir = &owner.data;
    node::here(&data, &data, 0);
    let report = matches!(point, "Start" | "End" | "Sweep");
    if cut.is_some_and(|name| name.ends_with("_redispatched")) {
        fs::write(root.join("redispatch"), "").unwrap();
    }
    if !shared { node::here(machine_dir, if report { &root } else { &data }, 0); }
    let port = free_port();
    #[cfg(target_os = "macos")]
    assert_eq!(Command::new("lsof").args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN"]).status().unwrap().code(), Some(1));
    let gate = UnixListener::bind(root.join("gate")).unwrap();

    if cut==Some("link_pause_commands") { fs::write(root.join("pause"),"").unwrap(); }
    if point.starts_with('O') { fs::write(root.join("walk"), "").unwrap(); }
    let _shapes = (point == "C4").then(|| ShapeGuard(machine_dir.clone()));
    let mut run = Run {
        // One failure guard for the whole scenario, including setup,
        // three launches and the restart. It can never satisfy a check.
        by: Instant::now() + 4 * Bounds::default().launch,
        machine: Service::start(&root, "--link-machine-service", port, point),
        data: None,
    };
    run.until("machine listening", End::TestAction, || root.join("ready").exists().then_some(()));
    run.data = Some(Service::start(&root, "--link-data-service", port, point));
    run.until("worker named", End::TestAction, || root.join("prepared").exists().then_some(()));
    let service_point = point;
    let working = point=="KWork";
    let point = if working { "A5" } else { point };
    if point.starts_with('K') { return commands::interrupt(&mut run, &root, &data, port, gate, point, cut) }
    if report { return confirmation(&mut run, &root, port, point, cut) }
    if point == "Restart" { return first_give(&mut run, &root, &data, port, gate) }
    if point == "OSource" { return output::unreadable(&mut run, &root, &gate) }
    if point.starts_with('O') {
        return output::interrupt(&mut run, &root, port, gate, point, cut)
    }
    let names = Names::read(&data);
    let manager = || {
        let id: String = ro(&data).query_row("SELECT id FROM agent WHERE role='manager'", [], |r| r.get(0)).unwrap();
        AgentId::parse(&id).unwrap()
    };
    let manager = manager();
    let manager_before = ro_agent(&data, &manager).unwrap();
    let lead_before = ro_agent(&data, &names.lead).unwrap().0;
    let manager_dir = machine_dir.join("agents").join(manager.as_str());
    let manager_pid = sidecar_of(&manager_dir);
    if point == "A5" {
        assert!(manager_pid.is_some());
    } else {
        assert_eq!(manager_before.1, "closed");
        assert!(manager_pid.is_none());
    }
    let x = names.x.unwrap();
    let dir = machine_dir.join("agents").join(x.as_str());
    let close = point.starts_with('C') || point == "A2";
    let message = matches!(point, "A5" | "P1" | "P2");
    let thing = (close || message).then(|| {
        let id: String = ro(&data)
            .query_row(
                "SELECT thing_id FROM delivery WHERE agent_id=?1 AND kind=?2",
                [x.as_str(), if close { "close" } else { "message" }],
                |r| r.get(0),
            )
            .unwrap();
        ThingId::parse(&id).unwrap()
    });
    let prompt = message.then(|| workriver::delivery::prompt_id(thing.as_ref().unwrap(), &Recipient::Agent(x.clone()).code()));
    let current = || ro_agent(&data, &x).unwrap();
    let mut held = None;
    if point == "C1" {
        run.until("close begun", End::Input, || entry(&dir, "close", "begun").then_some(()));
    } else if point == "A5" {
        run.until("one actual input before output", End::Input, || {
            (prompts(&dir, prompt.as_ref().unwrap()) == 1 && ro_state(&data, thing.as_ref().unwrap()).as_deref() == Some("begun")).then_some(())
        });
    } else {
        gate.set_nonblocking(true).unwrap();
        let by = if point.starts_with('T') { End::By(launch_end(&recorded_time(machine_dir, &x, 1))) } else { End::TestAction };
        held = Some(run.until(point, by, || {
            if point.starts_with('T') {
                assert_eq!(current().1, "starting", "the launch settled before {point}");
            }
            incoming(&gate)
        }));
    }
    let mut old = [sidecar_of(&dir), harness_of(&dir)];
    let old_lead = sidecar_of(&machine_dir.join("agents").join(names.lead.as_str())).unwrap();
    let action = ActionId::launch(&x, 1);
    let tokens = || {
        ro(&data).query_row("SELECT COUNT(*) FROM token WHERE agent_id=?1 AND generation=1", [x.as_str()], |r| r.get::<_, i64>(0)).unwrap()
    };
    let state = || ro_state(&data, thing.as_ref().unwrap()).unwrap();
    let count = || prompts(&dir, prompt.as_ref().unwrap());
    let session = || ro(&data).query_row("SELECT session FROM agent WHERE id=?1", [x.as_str()], |r| r.get::<_, Option<String>>(0)).unwrap();
    let previous_session = session();
    match point {
        "A1" => {
            assert_eq!(tokens(), 2);
            assert!(old[0].is_none());
        }
        "A2" => {
            assert_eq!(state(), "waiting");
            assert!(old[0].is_none());
        }
        // The original launch result is durable and held before M8.
        // The harness has reported ready independently.
        "A3" => {
            let conn = workriver::store::rusqlite::Connection::open_with_flags(
                machine_dir.join("agents/machine.sqlite"), workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            ).unwrap();
            let kept: Option<String> = conn.query_row("SELECT launch_outcome FROM beside WHERE id=?1", [&action.0], |r| r.get(0)).unwrap();
            assert!(kept.is_some(), "no durable launch result before M8");
            run.until("ready before M8", End::Input, || {
                let (g, state) = current();
                assert_eq!(g, 1);
                assert!(matches!(state.as_str(), "starting" | "idle"), "{state}");
                (state == "idle").then_some(())
            });
            assert_eq!(current(), (1, "idle".into()));
            old = [sidecar_of(&dir), harness_of(&dir)];
        }
        "A4" | "A6" => assert_eq!(current(), (1, "starting".into())),
        "A5" => {
            run.until("the turn in progress", End::Input, || (current().1 == "working").then_some(()));
            assert!(previous_session.is_some());
        }
        "P1" => {
            assert_eq!(state(), "waiting");
            assert_eq!(count(), 0);
        }
        "P2" => {
            assert_ne!(state(), "effect");
            assert_eq!(count(), 1);
        }
        "C1" | "C2" => {
            assert_ne!(state(), "effect");
            if point == "C2" {
                assert!(file_rows(&dir).iter().any(|r| r.kind == "closed"));
            }
        }
        "C3" | "C4" | "C5" => {
            let id = workriver::delivery::close_id(thing.as_ref().unwrap());
            let record = machine(machine_dir).into_iter().find(|a| a.id == id);
            assert_eq!(
                record.map(|r| r.state),
                match point {
                    "C3" => None,
                    "C4" => Some("possibly_issued".into()),
                    _ => Some("done".into()),
                }
            );
        }
        "T1" | "T2" | "T3" => {
            assert_eq!(current(), (1, "starting".into()));
            let end = machine(machine_dir).into_iter().find(|a| a.id == format!("end:{x}/1"));
            assert_eq!(end.is_some_and(|a| a.state == "done" && a.outcome.is_some()), point == "T2");
            let sent = fs::read_to_string(root.join("signals")).unwrap_or_default();
            assert_eq!(sent.lines().count(), usize::from(point != "T1"));
        }
        _ => unreachable!(),
    }
    let deadline = || {
        use workriver::store::rusqlite::{Connection, OpenFlags};
        Connection::open_with_flags(machine_dir.join("agents/machine.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap()
            .query_row("SELECT deadline FROM beside WHERE id=?1", [&action.0], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    let finish = working.then(|| {
        let (s,check) = commands::working(&run,&root,&data,port,&gate,[&x,&names.lead,&manager],&names.intent);
        held = Some(s);
        assert_eq!(state(),"begun");
        assert_eq!(current().1,"working");
        check
    });
    let at = (point == "A4").then(deadline);
    println!("{service_point} reached");
    let machine_kill = cut.is_some_and(|n| n.starts_with('M'));
    let late = cut == Some("M-late");
    let mut reconnect = None;
    if cut == Some("link") {
        assert!(data.join("api.sock").exists(), "the data service must be listening on the socket file");
        let wrong = access::Secret::sample();
        assert_eq!(upgrade_status(port, Some(wrong.expose())), 401);
        fs::write(root.join("cut"), "").unwrap();
        run.until("only the bindings are lost", End::Event, || {
            assert_eq!(state(), "begun");
            [&x, &names.lead, &manager].into_iter().all(|id| {
                let (_, state) = ro_agent(&data, id).unwrap();
                assert!(!matches!(state.as_str(), "closed" | "stopped" | "starting"), "{state}");
                state == "lost"
            }).then_some(())
        });
        assert_eq!(upgrade_status(port, Some(wrong.expose())), 503);
        assert_eq!([sidecar_of(&dir), harness_of(&dir)], old);
        assert_eq!(count(), 1);
        reconnect = Some(End::By(reconnect_deadline() + SILENCE));
        fs::write(root.join("restore"), "").unwrap();
    } else if machine_kill {
        run.machine.kill();
        if point == "T2" { fs::remove_file(root.join("wait-exit")).unwrap(); }
        if point == "A6" {
            assert!(matches!(sidecars::holding(&dir), sidecars::Holding::Nothing(_)));
            if !late {
                held.take().unwrap().write_all(&[1]).unwrap();
                Fixture.until("the old child wrote its Holder", End::Event, || matches!(sidecars::holding(&dir), sidecars::Holding::Sidecar(_)).then_some(()));
            }
        }
        fs::remove_file(root.join("ready")).unwrap();
        let mut old_roles = vec![names.lead.as_str()];
        if manager_pid.is_some() { old_roles.push(manager.as_str()); }
        if working { old_roles.push(x.as_str()); }
        run.machine = Service::start_with(&root, "--link-machine-service", port, service_point, &old_roles);
        run.until("machine listening again", End::TestAction, || root.join("ready").exists().then_some(()));
        // The listener opens before M1. Only after the new start has
        // been handled does the old deadline no longer name this row.
        if matches!(point, "A6" | "T1" | "T2") {
            run.until("the new machine opening", End::Input, || root.join("remaining").exists().then_some(()));
        }
        if point == "A6" {
            let remaining: Vec<(String, Option<u32>)> = serde_json::from_slice(&fs::read(root.join("remaining")).unwrap()).unwrap();
            if late {
                assert_eq!(remaining, [(x.to_string(), Some(1))]);
                assert_eq!(current(), (1, "lost".into()));
                let token: String = ro(&data).query_row(
                    "SELECT secret FROM token WHERE agent_id=?1 AND generation=1 AND kind='sidecar'",
                    [x.as_str()], |r| r.get(0)).unwrap();
                assert_eq!(upgrade_status(port, Some(&token)), 401);
                let ended: u32 = ro(&data).query_row(
                    "SELECT count(*) FROM token WHERE agent_id=?1 AND generation=1 AND ended_at IS NOT NULL AND end_reason='the machine service started again'",
                    [x.as_str()], |r| r.get(0)).unwrap();
                assert_eq!(ended, 2);
                held.take().unwrap().write_all(&[1]).unwrap();
                let (pid, born) = old[0].unwrap();
                run.until("the old sidecar exited after refusal", End::Event, || (!alive(pid, born)).then_some(()));
                run.until("the look proved ordinary death", End::Event, || {
                    let (n, state) = current();
                    assert_eq!(n, 1);
                    assert!(matches!(state.as_str(), "lost" | "stopped"), "{state}");
                    (state == "stopped").then_some(())
                });
            } else {
                assert!(remaining.is_empty(), "{remaining:?}");
            }
        }
    } else if cut.is_some() {
        run.data.as_mut().unwrap().kill();
        run.data = Some(Service::start(&root, "--link-data-service", port, point));
        run.until("data reopened", End::TestAction, || root.join("reopened").exists().then_some(()));
        reconnect = Some(End::By(reconnect_deadline() + SILENCE));
    }
    let release = |mut s: std::os::unix::net::UnixStream| {
        // A gate in the killed process has no reader.
        if let Err(e) = s.write_all(&[1]) {
            assert!(cut.is_some() && e.kind() == std::io::ErrorKind::BrokenPipe, "{e}");
        }
    };
    // D-C5 holds only the old report, until the new service applies the record.
    if cut != Some("D-C5") && !(working && machine_kill) && let Some(s) = held.take() {
        release(s);
    }
    if let Some(by) = reconnect {
        // Only surviving sidecars reconnect. A4's harness starts after its first give.
        let bound = |id: &AgentId| root.join(id.as_str()).exists().then_some(());
        run.until("teamlead reconnected", by, || bound(&names.lead));
        if point == "A5" {
            run.until("manager reconnected", by, || bound(&manager));
        }
        if matches!(point, "A3" | "A4" | "A5" | "P1" | "P2") {
            run.until("worker reconnected", by, || bound(&x));
        }
    }
    if cut == Some("D-C5") {
        let id = workriver::delivery::close_id(thing.as_ref().unwrap());
        run.until("the close applied from the record", End::Recorded, || (fs::read_to_string(root.join("first-close")).ok().as_ref() == Some(&id)).then_some(()));
        assert_eq!(state(), "effect");
        fs::write(root.join("late"), "").unwrap();
        release(held.take().unwrap());
        run.until("the late report handled", End::Released, || (fs::read_to_string(root.join("handled")).ok().as_ref() == Some(&id)).then_some(()));
    }
    if point == "C1" {
        fs::write(dir.join("resume"), "").unwrap();
    }
    if machine_kill {
        for (pid, born) in old.into_iter().flatten() {
            run.until("old worker gone", End::Event, || (!alive(pid, born)).then_some(()));
        }
    } else {
        assert!(alive(old_lead.0, old_lead.1));
    }
    let g = if machine_kill && !close && !late { 2 } else { 1 };
    if close {
        run.until("close accounted", End::Input, || {
            assert!(matches!(state().as_str(), "waiting" | "begun" | "effect"));
            (current() == (1, "closed".into()) && state() == "effect").then_some(())
        });
        let outcome: String =
            ro(&data).query_row("SELECT close_outcome FROM agent WHERE id=?1 AND closed_generation=1", [x.as_str()], |r| r.get(0)).unwrap();
        if matches!(point, "C2" | "C3" | "C4" | "C5") {
            let times: i64 = ro(&data).query_row("SELECT count(*) FROM accounted WHERE agent=?1 AND generation=1", [x.as_str()], |r| r.get(0)).unwrap();
            assert_eq!(times, 1, "the close accounted once");
        }
        if point == "A2" {
            assert!(!dir.join("harness.log").exists() && harness_of(&dir).is_none());
        }
        if matches!(point, "C3" | "C4" | "C5") {
            let id = workriver::delivery::close_id(thing.as_ref().unwrap());
            let actions = machine(machine_dir);
            let done = actions.iter().find(|a| a.id == id).expect("the original close id");
            assert_eq!(done.state, "done");
            assert_eq!(done.generation, 1);
        }
        if point == "C4" && machine_kill {
            assert!(outcome.contains("interrupted"));
        }
    } else if point.starts_with('T') {
        run.until("launch settled with exit evidence", End::Input, || {
            let (generation, state) = current();
            assert_eq!(generation, g);
            assert_ne!(state, "closed");
            if machine_kill { assert_ne!(state, "stopped", "the new launch failed"); }
            (state == if machine_kill { "idle" } else { "stopped" }).then_some(())
        });
        if !machine_kill {
            run.until("the end was confirmed", End::Input, || root.join("confirmed-end").exists().then_some(()));
            let end = machine(machine_dir).into_iter().find(|a| a.id == format!("end:{x}/1")).unwrap();
            assert_eq!(end.state, "done");
            assert!(end.outcome.unwrap().to_string().contains("Signalled"));
        }
        let signals = fs::read_to_string(root.join("signals")).unwrap_or_default();
        assert_eq!(signals.lines().count(), usize::from(!(machine_kill && point == "T1")));
        if let Some((pid, born)) = old[0] {
            assert!(!alive(pid, born));
        }
    } else if !late {
        run.until("worker bound and up", End::Input, || {
            let (generation, state) = current();
            assert!(!matches!(state.as_str(), "closed" | "stopped"), "{state}");
            assert!(generation <= g, "worker passed start {g} and reached {generation}");
            (generation == g && matches!(state.as_str(), "idle" | "working")).then_some(())
        });
        if !machine_kill {
            if point == "A1" {
                assert_eq!(tokens(), 2, "X25 reissued the pair");
            }
            for (before, after) in old.into_iter().zip([sidecar_of(&dir), harness_of(&dir)]) {
                if let Some(id) = before {
                    assert_eq!(Some(id), after);
                    assert!(alive(id.0, id.1));
                }
            }
        }
        if message {
            if point == "A5" && !machine_kill {
                assert_eq!(state(), "begun");
                if matches!(cut, Some("D-A5" | "link")) {
                    run.until("the worker answered the new service's give", End::Input, || {
                        (fs::read_to_string(root.join("regiven")).ok().as_ref() == prompt.as_ref()).then_some(())
                    });
                }
                assert_eq!(state(), "begun");
                fs::write(dir.join("release"), "").unwrap();
            }
            let expected = if point == "A5" && machine_kill { "unknown" } else { "effect" };
            run.until("the message settled", End::Input, || {
                let s = state();
                assert!(s == expected || matches!(s.as_str(), "waiting" | "begun"), "{s}");
                (s == expected).then_some(())
            });
            assert_eq!(count(), 1);
        }
        assert_eq!(machine(machine_dir).iter().filter(|a| a.id == ActionId::launch(&x, g).0 && a.marked).count(), 1);
    }
    if let Some(id) = &thing
        && state() == "effect"
    {
        let times: i64 = ro(&data).query_row("SELECT COUNT(*) FROM settled WHERE thing=?1", [id.as_str()], |r| r.get(0)).unwrap();
        assert_eq!(times, 1, "one settlement");
    }
    if point == "A5" && !machine_kill {
        let stops: i64 = ro(&data).query_row("SELECT COUNT(*) FROM stopped WHERE agent=?1", [x.as_str()], |r| r.get(0)).unwrap();
        assert_eq!(stops, 0, "a live turn never stopped");
    }
    // A single row in the command table alone cannot prove how many times the
    // machine actually started a sidecar for that start.
    if point != "A2" || !machine_kill {
        let starts = fs::read_to_string(dir.join("starts")).unwrap();
        assert_eq!(starts.lines().filter(|n| *n == g.to_string()).count(), 1, "{starts}");
        if g > 1 {
            assert_eq!(starts.lines().filter(|n| *n == "1").count(), usize::from(old[0].is_some()), "{starts}");
        }
    }
    if !machine_kill {
        assert!(machine(machine_dir).iter().any(|a| a.id == action.0));
    }
    if !machine_kill && point == "A3" {
        run.until("original M8 confirmed", End::Input, || (fs::read_to_string(root.join(format!("confirmed-{x}"))).ok().as_deref() == Some(action.as_str())).then_some(()));
        assert_eq!(current(), (1, "idle".into()));
    }
    if !machine_kill && let Some(at) = at {
        assert_eq!(deadline(), at);
    }
    if point == "A5" {
        // The worker's first prompt is still begun at the cut (sidecar.md 5.1).
        let current_session = session().expect("the worker has a session");
        if machine_kill {
            assert_ne!(Some(current_session), previous_session);
        } else {
            assert_eq!(Some(current_session), previous_session);
        }
        let (pid, born) = manager_pid.unwrap();
        if !machine_kill {
            assert!(alive(pid, born));
        }
        run.until("manager resumed once", End::Input, || {
            (ro_agent(&data, &manager) == Some((manager_before.0 + u32::from(machine_kill), "idle".into()))).then_some(())
        });
    } else {
        assert_eq!(ro_agent(&data, &manager), Some(manager_before));
        assert!(sidecar_of(&manager_dir).is_none());
    }
    run.until("teamlead idle", End::Input, || {
        let (generation, state) = ro_agent(&data, &names.lead).unwrap();
        let expected = lead_before + u32::from(machine_kill);
        if generation < expected { return None }
        assert_eq!(generation, expected, "the teamlead started again");
        assert!(!matches!(state.as_str(), "stopped" | "closed"), "teamlead {generation} {state}");
        (state == "idle").then_some(())
    });
    if let Some(check) = finish { check(&run,machine_kill); }
    if late {
        // The worker's death can precede the teamlead's second launch.
        // Check the worker again after the teamlead has actually come up.
        assert_eq!(current(), (1, "stopped".into()));
        assert_eq!(fs::read_to_string(dir.join("starts")).unwrap().trim(), "1");
        assert!(!root.join("worker-bound").exists());
        assert!(harness_of(&dir).is_none());
    }
    run.check();
    assert!(Instant::now() < run.by, "run hung at completion");
}

/// No consumer runs here. The opening must commit the deaths and worker
/// claims itself, including when no later pass can rescue a stopped worker.
pub fn restart_rows() {
    use tokio_tungstenite::tungstenite::{self, Message, client::IntoClientRequest};
    use workriver_unit::new_id;
    use AgentState::*;
    let owner = Owner::new();
    node::here(&owner.data, &owner.data, 0);
    let opened = data_node(&owner.data);
    let w = World::on(node::Node::over(tempfile::tempdir().unwrap(), node::mid(node::A), opened.parts()));
    let team = w.team("working");
    let model = node::world::model("codex", None);
    let worker = || w.worker(&team, &model).0.id;
    let (a, b, c, d, e, f) = (worker(), worker(), worker(), worker(), worker(), worker());
    let finished = w.team("finished");
    let off = w.team("stopped");
    let launching = w.team("starting");
    let failed_team = w.team("failed");
    let done = w.worker(&finished, &model).0.id;
    let stopped = w.worker(&off, &model).0.id;
    let sql = w.n.raw();
    for (t, state) in [(&finished, "finished"), (&off, "stopped")] {
        sql.execute("UPDATE team SET state=?1 WHERE intent_id=?2", [state, t.intent.as_str()]).unwrap();
    }
    for (t, why) in [(&launching, None), (&failed_team, Some("launch failed"))] {
        sql.execute("UPDATE team SET state='starting', fail_reason=?1 WHERE intent_id=?2", (why, t.intent.as_str())).unwrap();
        w.n.set_life(&t.lead.id, "starting", false);
    }
    w.n.set_life(&a, "starting", false);
    w.n.set_life(&b, "lost", false);
    w.n.set_life(&c, "starting", false);
    w.n.set_life(&e, "closed", true);
    w.n.set_life(&f, "stopped", false);
    for id in [&c, &d] {
        w.n.sidecar_caller(&w.n.stand_agent(id));
    }
    let row = |id: &AgentId| { let r = w.n.row_of(id); (r.generation, r.state) };
    let server = opened.link();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let _serve = opened.listen(&rt).unwrap();
    let table = new_id();
    let opening = |data: &Path, start: &str, remaining: &serde_json::Value, acted: &serde_json::Value| {
        let stream = std::os::unix::net::UnixStream::connect(data.join("api.sock")).unwrap();
        stream.set_read_timeout(Some(SILENCE + READ_BACK)).unwrap();
        let mut req = "ws://localhost/api/v1/machine".into_client_request().unwrap();
        req.headers_mut().insert("x-workriver-machine", w.n.me.as_str().parse().unwrap());
        let (mut ws, _) = tungstenite::client(req, stream).unwrap();
        ws.send(Message::text(json!({"machine": w.n.me.as_str(), "command_table": table, "start": start,
            "remaining": remaining, "acted": acted}).to_string())).unwrap();
        ws
    };
    let bind = |start: &str, remaining, acted: &serde_json::Value| {
        let ws = opening(&owner.data, start, &remaining, acted);
        let m = Fixture.until("the opening committed", End::Input, || server.bound(&w.n.me));
        assert_eq!(m.start, start);
        assert_eq!(json!(m.remaining), remaining);
        drop(ws);
        Fixture.until("the connection ended", End::Event, || server.bound(&w.n.me).is_none().then_some(()));
    };
    let first = new_id();
    bind(&first, json!([]), &json!([]));
    assert_eq!(row(&a), (1, Starting));
    assert_eq!(row(&b), (1, Lost));
    let second = new_id();
    let left = json!([[c.as_str(), null], [d.as_str(), 1], [a.as_str(), 2], [new_id(), 1]]);
    // 7.3(a): the machine has restarted since the copy, and its very
    // first opening proves the copy predates another worker's launch.
    let copy = tempfile::Builder::new().permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700)).tempdir().unwrap();
    sql.execute("VACUUM INTO ?1", [copy.path().join("workriver.sqlite").to_str().unwrap()]).unwrap();
    let acted = json!([[worker(), 1]]);
    {
        node::here(copy.path(), copy.path(), 0);
        let old = data_node(copy.path());
        let db = old.parts().b;
        let old_server = old.link();
        let serving = old.listen(&rt).unwrap();
        let _ws = opening(copy.path(), &second, &left, &acted);
        let m = Fixture.until("the changed start bound", End::Input, || {
            assert!(old_server.refused(&w.n.me).is_none(), "opening refused");
            old_server.bound(&w.n.me)
        });
        assert_eq!(m.start, second);
        assert_eq!(access::older(db).unwrap().code(), "older.start");
        let machine = db.read(|v| workriver::projects::machine(db, v, &w.n.me)).unwrap().unwrap();
        assert_eq!(machine.service_start.as_ref(), Some(&first));
        for id in [&a, &b, &team.lead.id, &w.manager.id] {
            let held = db.read(|v| agents::agent(db, v, id)).unwrap().unwrap();
            assert_eq!((held.generation, held.state), row(id));
        }
        serving.abort();
    }
    // Back on the newer files, the same opening can act exactly once.
    // Failing the second claim must leave both the earlier claim and
    // the machine start untouched. The same opening can then succeed.
    sql.execute_batch("CREATE TRIGGER fail_second BEFORE UPDATE OF generation ON agent
        WHEN NEW.role='worker' AND NEW.generation=2 AND EXISTS(SELECT 1 FROM agent WHERE role='worker' AND generation=2)
        BEGIN SELECT RAISE(ABORT,'second claim failed'); END;").unwrap();
    let by = End::after(SILENCE + READ_BACK);
    let mut failed = opening(&owner.data, &second, &left, &acted);
    assert!(matches!(frame(&Fixture, "failed opening closed", by, &mut failed), Message::Close(_)));
    assert_eq!(row(&a), (1, Starting));
    assert_eq!(row(&b), (1, Lost));
    let recorded = || sql.query_row("SELECT service_start FROM machine WHERE id=?1", [w.n.me.as_str()], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(recorded(), first);
    sql.execute_batch("DROP TRIGGER fail_second;").unwrap();
    bind(&second, left.clone(), &acted);
    assert!(access::older(w.n.b).is_none());
    assert_eq!(recorded(), second);
    assert_eq!(row(&a), (2, Starting));
    assert_eq!(row(&b), (2, Starting));
    assert_eq!(row(&launching.lead.id), (2, Starting));
    assert_eq!(row(&failed_team.lead.id), (1, Stopped));
    assert_eq!(row(&c), (1, Lost));
    assert_eq!(row(&d), (1, Lost));
    for id in [&c, &d] {
        let ended: u32 = sql.query_row("SELECT count(*) FROM token WHERE agent_id=?1 AND generation=1
            AND ended_at IS NOT NULL AND end_reason='the machine service started again'", [id.as_str()], |r| r.get(0)).unwrap();
        assert_eq!(ended, 2, "{id}");
    }
    assert_eq!(row(&e), (1, Closed));
    for id in [&f, &done, &stopped, &w.manager.id, &team.lead.id] {
        assert_eq!(row(id), (1, Stopped), "{id}");
    }
    bind(&second, left, &acted);
    assert_eq!(row(&a), (2, Starting));
    assert_eq!(row(&b), (2, Starting));
    w.pass();
    assert_eq!(row(&w.manager.id), (2, Starting));
    assert_eq!(row(&team.lead.id), (2, Starting));
    sql.execute("UPDATE project SET state='archived'", []).unwrap();
    bind(&new_id(), json!([]), &acted);
    assert_eq!(row(&a), (2, Stopped));
    assert_eq!(row(&w.manager.id), (2, Stopped));
    w.pass();
    assert_eq!(row(&team.lead.id), (2, Stopped));
    assert_eq!(row(&a), (2, Stopped));
}

/// The real data service. The test drives the machine end of api.sock.
fn api() -> (Case, Arc<workriver::link::server::Server>) {
    let owner = Owner::new();
    let data = owner.data.clone();
    let port = free_port();
    #[cfg(target_os = "macos")]
    assert_eq!(Command::new("lsof").args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN"]).status().unwrap().code(), Some(1));
    node::here(&data, &data, port);
    let up = data_up(&data);
    let server = up.opened.link().clone();
    let c = Case::build(up, data, port, Some(owner), false, false);
    (c, server)
}

type MachineSocket = tokio_tungstenite::tungstenite::WebSocket<std::os::unix::net::UnixStream>;

fn frame(wait: &impl Wait, what: &str, by: End, ws: &mut MachineSocket) -> tokio_tungstenite::tungstenite::Message {
    use std::io::ErrorKind;
    use tokio_tungstenite::tungstenite::{Error, Message};
    ws.get_mut().set_read_timeout(Some(Duration::from_millis(20))).unwrap();
    wait.until(what, by, || match ws.read() {
        Ok(Message::Ping(_) | Message::Pong(_)) => None,
        Ok(message) => Some(message),
        Err(Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => None,
        Err(e) => panic!("{what}: {e}"),
    })
}

fn down(c: &Case, what: &str, by: End, ws: &mut MachineSocket) -> serde_json::Value {
    let tokio_tungstenite::tungstenite::Message::Text(text) = frame(c, what, by, ws) else {
        panic!("expected {what}, the link ended or sent an invalid frame");
    };
    serde_json::from_str(&text).unwrap()
}

fn bind(c: &Case, server: &workriver::link::server::Server, machine: &str, table: &str, start: &str, acted: serde_json::Value) -> MachineSocket {
    use tokio_tungstenite::tungstenite::{self, Message, client::IntoClientRequest};
    let mut req = "ws://localhost/api/v1/machine".into_client_request().unwrap();
    req.headers_mut().insert("x-workriver-machine", machine.parse().unwrap());
    let socket = std::os::unix::net::UnixStream::connect(c.data.join("api.sock")).unwrap();
    let (mut ws, _) = tungstenite::client(req, socket).unwrap();
    ws.send(Message::text(json!({"machine":machine,"start":start,"command_table":table,"remaining":[],"acted":acted}).to_string())).unwrap();
    let id = node::mid(machine);
    assert_eq!(down(c, "opening committed", End::after(SILENCE + READ_BACK), &mut ws), "opened");
    assert_eq!(server.bound(&id).unwrap().start, start);
    ws
}

fn post(c: &Case, method: &str, machine: &str, table: &str, value: serde_json::Value) -> String {
    let mut s = std::os::unix::net::UnixStream::connect(c.data.join("api.sock")).unwrap();
    // Before the request: macOS refuses it (EINVAL) once the other end has answered and closed.
    s.set_read_timeout(Some(BOUND)).unwrap();
    let body = value.to_string();
    write!(s, "POST /api/v1/{method} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\nx-workriver-machine: {machine}\r\nx-workriver-command-table: {table}\r\n\r\n{body}", body.len()).unwrap();
    let mut answer = String::new();
    s.read_to_string(&mut answer).unwrap();
    answer
}

pub fn older() {
    use workriver_unit::new_id;
    let (c, server) = api();
    let bind = |machine: &str, table: &str, start: &str, acted| bind(&c, &server, machine, table, start, acted);
    let table = new_id();
    let manager = &c.users.as_ref().unwrap().manager;
    let report = |n: u32, table: &str| post(&c, "outcome", node::A, table,
        json!({"Start":{"agent":manager,"generation":n,"result":{"Ok":1},"before":agents::CloseOutcome::default(),"left":{"Ok":null}}}));
    let user = c.user_token();
    let status = |id: &str| c.http("POST", &format!("/api/machines/{id}/remove"), &user, None).0;
    let first = new_id();
    let mut here = bind(node::A, &table, &first, json!([[manager, 1]]));
    assert!(report(2, &new_id()).starts_with("HTTP/1.1 401"));
    assert!(report(1, &table).starts_with("HTTP/1.1 200"));
    assert!(access::older(c.b()).is_none());
    // The same statement is harmless before we put the older data back.
    let db = c.n.raw();
    let copy = c.data.join("copy");
    db.execute("VACUUM INTO ?1", [copy.to_str().unwrap()]).unwrap();
    let b = node::mid(node::B);
    let worker = c.n.put_agent(Role::Worker, &c.users.as_ref().unwrap().project, Some(&c.names.intent),
        &b, &node::world::model("codex", None));
    let (remote_table, remote_start) = (new_id(), new_id());
    let connect = || bind(node::B, &remote_table, &remote_start, json!([[worker.id, 1]]));
    drop(connect());
    Fixture.until("remote connection ended", End::Event, || server.bound(&b).is_none().then_some(()));
    assert!(access::older(c.b()).is_none());
    db.execute("ATTACH ?1 AS previous", [copy.to_str().unwrap()]).unwrap();
    assert_eq!(db.execute("DELETE FROM agent WHERE id NOT IN (SELECT id FROM previous.agent)", []).unwrap(), 1);
    let subscribe = || {
        let mut stream = node::stream::Stream::open(c.port, &user).unwrap();
        assert_eq!(c.until("change stream opened", End::Input, || stream.try_next()).0, "stream");
        stream
    };
    let mut raised = subscribe();
    let away = connect();
    let why = access::older(c.b()).unwrap();
    assert!(why.contains("b started an agent"));
    c.until("projects changed", End::Input, || raised.try_next_change("projects"));
    let projects = || c.http("GET", "/api/projects", &user, None).1;
    assert_eq!(projects()["older"], json!({"code":"older.start","params":{"machine":"b"}}));
    assert_eq!(c.http("GET", "/api/machines", &user, None).0, 200);
    let (code, refused) = c.http("POST", "/api/machines", &user, Some(json!({"id":node::C,"name":"third"})));
    assert_eq!(code, 503);
    assert_eq!(refused["refused"], json!({"kind":"unavailable","code":"older.start","params":{"machine":"b"},"message":why.text()}));
    let during = report(1, &table);
    let recorded = || c.b().read(|v| workriver::projects::machine(c.b(), v, &c.n.me)).unwrap().unwrap().service_start.unwrap();
    // An order can already be on its way to the sending thread at the pause.
    // A read on the same queue must get through, with no sweep before it.
    server.order(agents::MachineOrder::Sweep(agents::ActionId(new_id()), agents::SweepTarget::Processes(Vec::new()), c.n.me.to_string()));
    std::thread::scope(|scope| {
        let read = scope.spawn(|| server.processes());
        let frame = down(&c, "processes request", End::Input, &mut here);
        assert!(frame["Processes"]["request"].is_string(), "{frame}");
        drop(here);
        c.until("the read returned after disconnect", End::Event, || read.is_finished().then_some(()));
        assert!(read.join().unwrap().is_err());
    });
    Fixture.until("first connection ended", End::Event, || server.bound(&c.n.me).is_none().then_some(()));
    let second = new_id();
    let here = bind(node::A, &table, &second, json!([[manager, 1]]));
    drop(here);
    Fixture.until("second connection ended", End::Event, || server.bound(&c.n.me).is_none().then_some(()));
    let held = recorded();
    assert_ne!(status(node::A), 200);
    drop(away);
    Fixture.until("machine cut off", End::Event, || server.bound(&node::mid(node::B)).is_none().then_some(()));
    assert_eq!(access::older(c.b()).as_ref(), Some(&why));
    let mut removed = subscribe();
    assert_eq!(status(node::B), 200);
    assert!(access::older(c.b()).is_none());
    c.until("projects changed", End::Input, || removed.try_next_change("projects"));
    assert!(projects()["older"].is_null());
    Fixture.until("second start handled even while cut off", End::Input, || (recorded() == second).then_some(()));
    let _here = bind(node::A, &table, &second, json!([[manager, 1]]));
    let ahead = report(2, &table);
    assert_eq!(held, first);
    assert!(refused.to_string().contains(why.text()), "{refused}");
    assert!(during.contains(why.text()), "{during}");
    assert!(ahead.starts_with("HTTP/1.1 503"), "{ahead}");
    assert!(access::older(c.b()).unwrap().contains("here started"));
    assert!(server.bound(&node::mid(node::A)).is_some());
    assert_ne!(status(node::A), 200);
}

enum Refusal {
    OtherMachine,
    OtherTable,
    FailedCommit,
}

pub fn outcome_other_machine() {
    sweep_report(Refusal::OtherMachine);
}

pub fn outcome_other_table() {
    sweep_report(Refusal::OtherTable);
}

pub fn outcome_failed_commit() {
    sweep_report(Refusal::FailedCommit);
}

fn user_sweep(c: &Case) -> workriver::inputs::Sweep {
    let user = &c.users.as_ref().unwrap().user;
    let entry = agents::Entry {
        pid: 999_999, start: 1, boot: "not this boot".into(), found: agents::Found::Marker("WORKRIVER_AGENT=none".into()),
        agent: c.names.lead.clone(), sidecar: false, fence: None, command: "none".into(),
    };
    let listed = agents::Listed { machine: c.n.me.clone(), entry, listed: agents::ListedAs::Leftover };
    workriver::inputs::sweep(c.b(), user, &c.n.me, vec![listed]).unwrap()
}

fn sweep_report(first: Refusal) {
    use workriver::inputs::{self, InputView};
    use workriver_unit::new_id;
    let (c, server) = api();
    let table = new_id();
    let mut ws = bind(&c, &server, node::A, &table, &new_id(), json!([]));
    let user = &c.users.as_ref().unwrap().user;
    let sweep = user_sweep(&c);
    let order = inputs::order(&sweep.id);
    let frame = down(&c, "sweep order", End::Input, &mut ws);
    assert_eq!(frame["Selected"]["order"]["Sweep"][0], json!(order));
    let report = agents::Swept { action: order, of: None, outcome: vec![], incomplete: vec![], superseded: false, failed: None };
    let send = |machine: &str, table: &str| post(&c, "outcome", machine, table, json!({"Selected":{"request":frame["Selected"]["request"],"swept":report}}));
    let receipt = || match c.b().read(|v| inputs::show_input(c.b(), v, user, &sweep.id)).unwrap() {
        InputView::Sweep(s, _) => s,
        _ => panic!("expected a sweep"),
    };
    match first {
        Refusal::OtherMachine => assert!(send(node::B, &table).starts_with("HTTP/1.1 401")),
        Refusal::OtherTable => assert!(send(node::A, &new_id()).starts_with("HTTP/1.1 401")),
        Refusal::FailedCommit => {
            let db = c.n.raw();
            db.execute_batch("CREATE TRIGGER fail_confirm AFTER UPDATE OF progress ON sweep BEGIN SELECT RAISE(ABORT,'failed'); END").unwrap();
            assert!(send(node::A, &table).starts_with("HTTP/1.1 503"));
            db.execute_batch("DROP TRIGGER fail_confirm").unwrap();
        }
    }
    assert_eq!(receipt(), sweep);
    assert!(send(node::A, &table).starts_with("HTTP/1.1 200"));
    assert_eq!(receipt().report, Some(report.as_close()));
}

/// Work recorded before the always-on service's first connection. No
/// further write or caller is needed for that service to get both orders.
pub fn first_opening() {
    use workriver_unit::new_id;
    let (c,server) = api();
    let users = c.users.as_ref().unwrap();
    workriver::projects::start_manager_again(c.b(), &users.user, &users.project, |_| Ok(true)).unwrap();
    let sweep = user_sweep(&c);
    c.settle();
    assert_eq!(c.agent(&users.manager).generation,1);
    assert_eq!(c.state(&users.manager),AgentState::Closed);
    let mut ws = bind(&c,&server,node::A,&new_id(),&new_id(),json!([]));
    let mut orders = Vec::new();
    for _ in 0..2 {
        let frame = down(&c,"first work",End::Event,&mut ws);
        if let Some(start) = frame["Order"]["Start"].as_object() {
            assert_eq!(start["agent"],json!(users.manager));
            assert_eq!(start["generation"],2);
            orders.push("start");
        } else {
            assert_eq!(frame["Selected"]["order"]["Sweep"][0],json!(workriver::inputs::order(&sweep.id)));
            orders.push("sweep");
        }
    }
    orders.sort();
    assert_eq!(orders,["start","sweep"]);
}

/// A machine can report only its own starts, ends, sweeps, output and observations.
pub fn reports_belong_to_the_machine() {
    use workriver_unit::new_id;
    use tokio_tungstenite::tungstenite::Message;
    let (c,server) = api();
    let (a,b) = (node::A,node::B);
    let (ta,tb) = (new_id(),new_id());
    let users = c.users.as_ref().unwrap();
    let _here = bind(&c,&server,a,&ta,&new_id(),json!([]));
    let mut away = bind(&c,&server,b,&tb,&new_id(),json!([]));
    c.settle();
    let put = |m:&str| c.n.put_agent(Role::Worker,&users.project,Some(&c.names.intent),&node::mid(m),&node::world::model("codex",None));
    let (local,remote) = (put(a),put(b));
    let user = c.user_token();
    let (code,_) = c.http("POST",&format!("/api/agents/{}/close",local.id),&user,Some(json!({"generation":local.generation})));
    assert_eq!(code,200);
    let thing:String = c.n.raw().query_row("SELECT thing_id FROM delivery WHERE agent_id=?1 AND kind='close'",[local.id.as_str()],|r|r.get(0)).unwrap();
    let before = c.agent(&local.id);
    let start = |id:&AgentId,g:u32| json!({"Start":{"agent":id,"generation":g,"result":{"Ok":1},"before":agents::CloseOutcome::default(),"left":{"Ok":null}}});
    let end = |id:&AgentId,g:u32| json!({"End":{"agent":id,"generation":g,"result":"NoChild","not_started":true}});
    let sweep = |action:String,of:Option<(AgentId,u32)>| json!({"Sweep":agents::Swept{action:agents::ActionId(action),of,outcome:vec![],incomplete:vec![],superseded:false,failed:Some("x".into())}});
    let out = |m:&str,t:&str,v| post(&c,"outcome",m,t,v).split_whitespace().nth(1).unwrap().parse::<u16>().unwrap();
    let g = local.generation;
    assert_eq!(remote.generation,g);
    for (name,m,t,v,want) in [
        ("start A from B",b,&tb,start(&local.id,g),401),
        ("end A from B",b,&tb,end(&local.id,g),401),
        ("start B from A",a,&ta,start(&remote.id,g),401),
        ("end B from A",a,&ta,end(&remote.id,g),401),
        ("own, other table",b,&ta,end(&remote.id,g),401),
        ("A's close from B",b,&tb,sweep(format!("close:{thing}"),None),401),
        ("A's close from B, named as B's",b,&tb,sweep(format!("close:{thing}"),Some((remote.id.clone(),g))),401),
        ("A's close from B, named as A's",b,&tb,sweep(format!("close:{thing}"),Some((local.id.clone(),g))),401),
        ("A's launch from B",b,&tb,sweep(agents::ActionId::launch(&local.id,g).0,None),401),
        ("close of nothing",b,&tb,sweep(format!("close:{}",new_id()),None),401),
        ("prompt as a sweep",b,&tb,sweep(format!("prompt:{thing}/1"),None),401),
        ("end of a wrong start",b,&tb,end(&remote.id,g+7),401),
    ] {
        assert_eq!(out(m,t,v),want,"{name}");
    }
    let file = "a".repeat(32);
    for v in [
        json!({"agent":local.id,"generation":g,"file":file}),
        json!({"agent":local.id,"generation":g,"file":file,"stopped":"source"}),
        json!({"agent":local.id,"generation":g,"stopped":"source"}),
    ] {
        let r = post(&c,"output",b,&tb,v);
        assert!(r.starts_with("HTTP/1.1 401"),"{r}");
    }
    let r = post(&c,"output",b,&tb,json!({"compare":[[local.id,file,g,9],[remote.id,file,g,9]]}));
    assert!(r.starts_with("HTTP/1.1 200") && r.contains("[0,401]") && !r.contains("[1,401]"),"{r}");

    // The last observation is a barrier on B's ordered connection.
    let seen = Arc::new(Mutex::new(Vec::<(String,u32)>::new()));
    let log = seen.clone();
    assert!(server.gates.notice.set(Arc::new(move |e:&agents::Event| match e {
        agents::Event::Report{agent,generation,..} | agents::Event::ChildExited{agent,generation,..} => log.lock().unwrap().push((agent.to_string(),*generation)),
        _ => {}
    })).is_ok());
    let obs = |id:&AgentId,g:u32| json!({"Observation":{"agent":id,"generation":g,"report":{"Observed":{"shows":"NotStarted","left":null}}}});
    for up in [json!({"Exited":{"agent":local.id,"generation":g,"child":1,"error":"dead"}}),obs(&local.id,g),obs(&remote.id,g+7),
        json!({"Exited":{"agent":remote.id,"generation":g+7,"child":1,"error":"dead"}}),obs(&remote.id,g)] {
        away.send(Message::text(up.to_string())).unwrap();
    }
    c.until("B's own observation",End::Event,|| (!seen.lock().unwrap().is_empty()).then_some(()));
    assert_eq!(*seen.lock().unwrap(),[(remote.id.to_string(),g)]);
    assert_eq!(c.agent(&local.id),before);
    assert!(access::older(c.b()).is_none());
    assert_eq!(out(b,&tb,start(&remote.id,g+3)),503);
    assert!(access::older(c.b()).is_some());
}

/// A local connection number is only unique within one opening.
pub fn two_links_one_cut() {
    use workriver_unit::new_id;
    use agents::reads::{Answer, Ask, Machines};
    let (c,server) = api();
    let (a,b) = (node::A,node::B);
    let (ta,tb,start) = (new_id(),new_id(),new_id());
    let users = c.users.as_ref().unwrap();
    let worker = c.n.put_agent(Role::Worker,&users.project,Some(&c.names.intent),&node::mid(b),&node::world::model("codex",None));
    let mut here = bind(&c,&server,a,&ta,&new_id(),json!([]));
    let mut away = bind(&c,&server,b,&tb,&start,json!([]));
    let issue = |id: &AgentId,generation| c.b().write(|u| access::issue(c.b(),u,&Bound::Sidecar {agent:id.clone(),generation})).unwrap();
    let local = c.n.put_agent(Role::Worker,&users.project,Some(&c.names.intent),&node::mid(a),&node::world::model("codex",None));
    let one = issue(&local.id,local.generation);
    let two = issue(&worker.id,worker.generation);
    let launch = agents::ActionId::launch(&local.id,local.generation);
    let wrong = agents::Swept { action:launch,of:Some((worker.id.clone(),worker.generation)),
        outcome:vec![],incomplete:vec![],superseded:false,failed:Some("wrong target".into()) };
    assert!(post(&c,"outcome",b,&tb,json!({"Sweep":wrong})).starts_with("HTTP/1.1 401"));
    let socket = c.data.join("api.sock");
    let check = |machine:&str,token:&str| {
        let mut s = std::os::unix::net::UnixStream::connect(&socket).unwrap();
        s.set_read_timeout(Some(BOUND)).unwrap();
        write!(s,"POST /api/v1/sidecar HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\nx-workriver-machine: {machine}\r\nx-workriver-connection: 1\r\nAuthorization: Bearer {token}\r\n\r\n").unwrap();
        let mut answer = String::new();
        s.read_to_string(&mut answer).unwrap();
        answer.split_whitespace().nth(1).unwrap().parse::<u16>().unwrap()
    };
    assert_eq!(check(a,two.expose()),401);
    assert_eq!(check(b,one.expose()),401);
    assert_eq!(check(a,one.expose()),200);
    let (reached,recv) = std::sync::mpsc::channel();
    let (resume,wait) = std::sync::mpsc::channel();
    let wait = Mutex::new(Some(wait));
    assert!(server.gates.checked.set(Arc::new(move |_| {
        if let Some(wait) = wait.lock().unwrap().take() {
            reached.send(()).unwrap();
            wait.recv_timeout(BOUND).unwrap();
        }
    })).is_ok());
    std::thread::scope(|scope| {
        let pending = scope.spawn(|| check(b,two.expose()));
        recv.recv_timeout(BOUND).unwrap();
        away = bind(&c,&server,b,&tb,&start,json!([]));
        resume.send(()).unwrap();
        assert_eq!(pending.join().unwrap(),503);
        assert_eq!(check(b,two.expose()),200);
        assert_eq!(check(a,one.expose()),503);
    });
    let seen = |boot:String| agents::Seen { boot, procs:vec![],dirs:vec![],incomplete:vec![],owners:vec![],git:None };
    let send = |machine:&str,table:&str,request:&serde_json::Value,boot:&str| {
        let r = post(&c,"processes",machine,table,json!({"request":request,"result":{"Ok":{"Processes":seen(boot.into())}}}));
        assert!(r.starts_with("HTTP/1.1 200"));
    };
    let read = |machine:&str| match server.ask(&node::mid(machine),Ask::Processes) {
        Ok(Answer::Processes(s)) => Some(s.boot),
        Err(_) => None,
        _ => panic!("wrong kind of answer"),
    };
    let request = |ws:&mut MachineSocket| loop {
        let frame = down(&c,"processes",End::Input,ws);
        if let Some(id) = frame["Processes"]["request"].as_str() { break json!(id) }
    };
    std::thread::scope(|scope| {
        let first = scope.spawn(|| read(a));
        let ra = request(&mut here);
        let second = scope.spawn(|| read(b));
        let rb = request(&mut away);
        assert_ne!(ra,rb);
        send(b,&tb,&ra,"wrong machine");
        away = bind(&c,&server,b,&tb,&start,json!([]));
        assert_eq!(second.join().unwrap(),None);
        let again = scope.spawn(|| read(b));
        let next = request(&mut away);
        assert_ne!(rb,next);
        send(b,&tb,&rb,"late");
        send(b,&tb,&next,"new");
        send(b,&tb,&next,"duplicate");
        assert_eq!(again.join().unwrap().as_deref(),Some("new"));
        send(a,&ta,&ra,"first");
        assert_eq!(first.join().unwrap().as_deref(),Some("first"));
    });
}

/// A machine of another build (sidecar.md 3.2): its sidecar's `hello` is refused by its number,
/// also when the rest of it does not decode here. Only that connection ends: the link and its
/// other agent go on. Red: the number not read over a link, so the first two were bound and
/// given their deliveries, and the third ended the whole link.
pub fn other_protocol() {
    use tokio_tungstenite::tungstenite::Message;
    use workriver_sidecar::protocol::PROTOCOL;
    use workriver_unit::new_id;
    let (c, server) = api();
    let users = c.users.as_ref().unwrap();
    let b = node::mid(node::B);
    let _here = bind(&c, &server, node::A, &new_id(), &new_id(), json!([]));
    // Its teamlead is told of a worker that did not start.
    c.delegate(&c.user_token());
    let (table, start) = (new_id(), new_id());
    let mut away = bind(&c, &server, node::B, &table, &start, json!([]));
    let agents: Vec<_> = (0..4).map(|_| c.n.put_agent(Role::Worker, &users.project, Some(&c.names.intent), &b, &node::world::model("codex", None))).collect();
    let mut tokens = std::collections::HashMap::new();
    for a in &agents {
        let issue = |bound| c.b().write(|u| access::issue(c.b(), u, &bound)).unwrap();
        let (agent, generation) = (a.id.clone(), a.generation);
        c.n.raw().execute("DELETE FROM token WHERE agent_id=?1", [a.id.as_str()]).unwrap();
        issue(Bound::Agent { agent: agent.clone(), generation });
        tokens.insert(a.id.to_string(), issue(Bound::Sidecar { agent, generation }).expose().to_owned());
        assert_eq!(c.n.raw().execute("UPDATE agent SET state='starting' WHERE id=?1", [a.id.as_str()]).unwrap(), 1);
    }
    let odd: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../workriver-sidecar/tests/__fixtures__/frames/other_protocol/to_daemon_hello.json")).unwrap()).unwrap();
    let hello = |a: &AgentId, protocol: u32| json!({"jsonrpc":"2.0","method":"hello","params":{"protocol":protocol,"agent":a,"generation":1,"harness":"codex","turn":0,"head":0,"file":"f"}});
    let hellos = [hello(&agents[0].id, PROTOCOL - 1), hello(&agents[1].id, PROTOCOL + 1), odd, hello(&agents[3].id, PROTOCOL)];
    for (conn, (a, h)) in agents.iter().zip(&hellos).enumerate() {
        let answer = {
            let mut s = std::os::unix::net::UnixStream::connect(c.data.join("api.sock")).unwrap();
            s.set_read_timeout(Some(BOUND)).unwrap();
            write!(s, "POST /api/v1/sidecar HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\nx-workriver-machine: {}\r\nx-workriver-connection: {conn}\r\nAuthorization: Bearer {}\r\n\r\n", node::B, tokens[a.id.as_str()]).unwrap();
            let mut answer = String::new();
            s.read_to_string(&mut answer).unwrap();
            answer
        };
        assert!(answer.starts_with("HTTP/1.1 200"), "connection {conn}: {answer}");
        away.send(Message::text(json!({"Frame":{"conn":conn,"frame":h}}).to_string())).unwrap();
    }
    // What each connection was sent, up to the last one's first batch.
    let mut sent: [Vec<String>; 4] = Default::default();
    while sent[3].len() < 2 {
        let f = down(&c, "the answers", End::Input, &mut away);
        if let Some(conn) = f["Send"]["conn"].as_u64() {
            let m = &f["Send"]["frame"];
            sent[conn as usize].push(format!("{} {}", m["method"].as_str().unwrap(), m["params"]["reason"].as_str().unwrap_or_default()));
        } else if let Some(conn) = f["HangUp"]["conn"].as_u64() {
            sent[conn as usize].push("hang up".into());
        }
    }
    let refused = vec!["refused protocol".to_owned(), "hang up".to_owned()];
    assert_eq!(sent, [refused.clone(), refused.clone(), refused, vec!["give ".to_owned(), "events ".to_owned()]]);
    assert_eq!(server.bound(&b).unwrap().start, start, "the link is the same one");
    let name = c.b().read(|v| workriver::projects::machine(c.b(), v, &b)).unwrap().unwrap().name;
    for (a, update) in agents.iter().zip([format!("Update workriver on {name}"), "Update workriver where the data service runs".into(), "Update workriver where the data service runs".into()]) {
        let row = c.agent(&a.id);
        assert_eq!(row.state, AgentState::Stopped);
        assert!(row.start_error.as_deref().is_some_and(|w| workriver::work::Cause::of(w).to_string().contains(&update)), "{:?}", row.start_error);
        assert_eq!(c.count(&format!("SELECT count(*) FROM agent_position WHERE agent_id = '{}'", a.id)), 0);
    }
    assert_eq!(c.agent(&agents[3].id).state, AgentState::Starting, "its harness is not up yet");
}

pub fn processes_other_table() {
    use workriver_unit::new_id;
    let (c, server) = api();
    let table = new_id();
    let mut ws = bind(&c, &server, node::A, &table, &new_id(), json!([]));
    std::thread::scope(|scope| {
        let read = scope.spawn(|| server.processes());
        let frame = down(&c, "processes request", End::Input, &mut ws);
        let request = frame["Processes"]["request"].as_str().unwrap();
        let seen = agents::Seen { boot: new_id(), procs: vec![], dirs: vec![], incomplete: vec![], owners: vec![], git: None };
        let answer = |table: &str| post(&c, "processes", node::A, table, json!({"request":request,"result":{"Ok":{"Processes":seen}}}));
        assert!(answer(&new_id()).starts_with("HTTP/1.1 401"));
        assert!(answer(&table).starts_with("HTTP/1.1 200"));
        drop(ws);
        c.until("the process list returned", End::Input, || read.is_finished().then_some(()));
        assert_eq!(read.join().unwrap(), Ok(seen));
    });
}

// Pass the link and unrelated traffic through unchanged. Hand the test the
// whole outcome before forwarding it, so it can check both sides of the commit.
fn confirmation(run: &mut Run, root: &Path, port: u16, point: &str, cut: Option<&str>) {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::{UnixListener, UnixStream};
    let data = root.join("data");
    let manager = AgentId::parse(&fs::read_to_string(root.join("prepared")).unwrap()).unwrap();
    let socket = data.join("api.sock");
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let listener = Arc::new(rt.block_on(async { UnixListener::bind(root.join("api.sock")).unwrap() }));
    let confirmed = {
        let root = root.to_owned();
        move || output::trace(&root).lines().any(|s| s.starts_with("confirmed "))
    };
    let next = |released: bool| {
        let listener = listener.clone();
        let socket = socket.clone();
        let confirmed = confirmed.clone();
        let point = point.to_owned();
        rt.spawn(async move {
            loop {
                let mut client = BufReader::new(listener.accept().await.unwrap().0);
                let mut head = String::new();
                assert_ne!(client.read_line(&mut head).await.unwrap(), 0);
                if head != "POST /api/v1/outcome HTTP/1.1\r\n" {
                    let mut server = UnixStream::connect(&socket).await.unwrap();
                    server.write_all(head.as_bytes()).await.unwrap();
                    tokio::spawn(async move { let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await; });
                    continue
                }
                if released {
                    // End's confirmation frees the launch to send its own report.
                    assert!(confirmed(), "{point} sent again after its answer was released");
                    return None
                }
                while !head.ends_with("\r\n\r\n") { assert_ne!(client.read_line(&mut head).await.unwrap(), 0); }
                let n = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
                let mut body = vec![0; n];
                client.read_exact(&mut body).await.unwrap();
                assert!(client.buffer().is_empty(), "bytes after the outcome");
                // The sender may have given up while data reopened. Ask the kernel
                // directly: Tokio can report WouldBlock before it sees the EOF.
                let mut client = client.into_inner().into_std().unwrap();
                match client.read(&mut [0]) {
                    Ok(0) => continue,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    other => panic!("expected the sender to wait for the answer, got {other:?}"),
                }
                let client = UnixStream::from_std(client).unwrap();
                let server = UnixStream::connect(&socket).await.unwrap();
                return Some((client, server, head, body))
            }
        })
    };
    let receive = |run: &Run| {
        let task = next(false);
        run.until("same outcome before sender completion", End::Event, || {
            assert!(!confirmed(), "{point} sender ended without confirmation");
            task.is_finished().then_some(())
        });
        rt.block_on(task).unwrap().unwrap()
    };
    let send = |run: &Run, mut server: UnixStream, head: &str, body: &[u8]| {
        let request = [head.as_bytes(), body].concat();
        let task = rt.spawn(async move {
            server.write_all(&request).await.unwrap();
            let mut answer = String::new();
            server.read_to_string(&mut answer).await.unwrap();
            answer
        });
        run.until("complete outcome answer", End::Event, || task.is_finished().then_some(()));
        let answer = rt.block_on(task).unwrap();
        let (headers, bytes) = answer.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 200 ") && headers.lines().any(|h| h.eq_ignore_ascii_case("content-length: 2")));
        assert_eq!(bytes, "ok");
        assert!(!confirmed(), "{point} sender ended before the answer was released");
        answer
    };

    let (mut client, server, head, body) = receive(run);
    assert!(head.contains(&format!("x-workriver-machine: {}\r\n", node::A)));
    let message: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let result = &message[point];
    let (action, execution, expected) = if point == "Sweep" {
        let swept: agents::Swept = serde_json::from_value(message["Selected"]["swept"].clone()).unwrap();
        assert_eq!(swept.as_close().unverifiable[0].pid, 999_999);
        let id = swept.action.0.strip_prefix("order:").unwrap();
        let progress: String = ro(&data).query_row("SELECT progress FROM sweep WHERE id=?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(progress, "accepted");
        (swept.action.clone(), "termed", swept.as_close().json())
    } else {
        assert_eq!(result["agent"], manager.as_str());
        assert_eq!(result["generation"], 2);
        assert_eq!(ro_agent(&data, &manager).unwrap(), (2, "starting".into()));
        if point == "Start" {
            let error = result["result"]["Err"]["Failed"].as_str().unwrap();
            assert!(error.contains("sidecar cannot be started"));
            (ActionId::launch(&manager, 2), "marked", error.to_owned())
        } else {
            assert_eq!(result["result"], "NoChild");
            assert_eq!(result["not_started"], true);
            (ActionId(format!("end:{manager}/2")), "end:done", workriver::work::Cause::TooLate.stored())
        }
    };
    let check = || {
        let db = ro(&data);
        let stored: String = if let Some(id) = action.0.strip_prefix("order:") {
            let count: u32 = db.query_row("SELECT count(*) FROM receipts WHERE id=?1", [id], |r| r.get(0)).unwrap();
            assert_eq!(count, 1, "{point}: expected one sweep receipt");
            db.query_row("SELECT result FROM sweep WHERE id=?1 AND progress='confirmed'", [id], |r| r.get(0)).unwrap()
        } else {
            let count: u32 = db.query_row("SELECT count(*) FROM message WHERE text=?1",
                [format!("Agent {manager} could not start.")], |r| r.get(0)).unwrap();
            assert_eq!(count, 1, "{point}: expected one start failure message");
            db.query_row("SELECT start_error FROM agent WHERE id=?1 AND generation=2 AND state='stopped'",
                [manager.as_str()], |r| r.get(0)).unwrap()
        };
        assert_eq!(stored, expected);
        let log = output::trace(root);
        let event = format!("{execution} {action}");
        assert_eq!(log.lines().filter(|s| *s == event).count(), 1, "{log}");
        assert!(!log.contains("signalled "), "{log}");
    };
    if root.join("redispatch").exists() {
        fs::write(root.join("captured"), "").unwrap();
        let (mut second, other, repeated, bytes) = receive(run);
        let identity = |h: &str| h.lines().filter(|l| l.starts_with("x-workriver-")).collect::<String>();
        assert_eq!(identity(&repeated), identity(&head));
        let mut again: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        // Each sender reads the time left afresh. The stored result is the same.
        let mut first = message;
        if point == "Start" {
            for m in [&mut first, &mut again] {
                let left = m["Start"].as_object_mut().unwrap().remove("left").unwrap();
                assert!(left["Ok"]["secs"].is_u64(), "{left}");
            }
        }
        assert_eq!(again, first);
        let answer = send(run, server, &head, &body);
        check();
        let reply = send(run, other, &repeated, &bytes);
        check();
        rt.block_on(client.write_all(answer.as_bytes())).unwrap();
        rt.block_on(second.write_all(reply.as_bytes())).unwrap();
        drop((client, second));
        let confirmed = format!("confirmed {action}");
        run.until("both senders confirmed", End::Event, || {
            (output::trace(root).lines().filter(|s| *s == confirmed).count() == 2).then_some(())
        });
        check();
        return
    }
    let mut answer = send(run, server, &head, &body);
    check();
    if let Some(cut) = cut {
        if cut.starts_with("D-") {
            run.data.as_mut().unwrap().kill();
            run.data = Some(Service::start(root, "--link-data-service", port, point));
            run.until("data reopened", End::TestAction, || root.join("reopened").exists().then_some(()));
        }
        drop(client);
        let (again, server, repeated, bytes) = receive(run);
        assert!(repeated == head && bytes == body, "the {point} identity or report changed");
        client = again;
        answer = send(run, server, &head, &body);
    }
    rt.block_on(client.write_all(answer.as_bytes())).unwrap();
    drop(client);
    let watch = next(true);
    run.until("machine confirmed the order", End::Event, || (watch.is_finished() || confirmed()).then_some(()));
    watch.abort();
    if let Err(e) = rt.block_on(watch) && !e.is_cancelled() {
        std::panic::resume_unwind(e.into_panic());
    }
    if point == "End" {
        output::reached(run, root, &format!("reported launch:{manager}/2"));
    }
    let log = output::trace(root);
    assert!(log.lines().any(|s| s == format!("confirmed {action}")));
    assert_eq!(log.lines().filter(|s| s.starts_with("marked ")).count(), usize::from(point == "Start"));
    check();
}

/// Either the first post fails, or it succeeds but its confirmation is lost.
pub fn processes_retry(status: u16) {
    let (c, server) = api();
    use std::io::{BufRead, BufReader};
    use tokio_tungstenite::tungstenite::{accept, Message};
    let owner = Owner::new();
    let root = owner.data.parent().unwrap();
    fs::create_dir_all(&owner.data).unwrap();
    let api = UnixListener::bind(owner.data.join("api.sock")).unwrap();
    let port = free_port();
    #[cfg(target_os = "macos")]
    assert_eq!(Command::new("lsof").args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN"]).status().unwrap().code(), Some(1));
    node::here(&root.join("machine"), &owner.data, 0);
    let mut machine = Service::start(root, "--link-machine-service", port, "processes");
    api.set_nonblocking(true).unwrap();
    let stream = Fixture.until("the machine connected", End::Input, || {
        machine.check();
        incoming(&api)
    });
    let by = End::after(SILENCE + READ_BACK);
    let mut ws = accept(stream).unwrap();
    let opening = down(&c, "machine opening", by, &mut ws);
    assert_eq!(opening["machine"], node::A);
    let table = opening["command_table"].as_str().unwrap();
    let bound = bind(&c, &server, node::A, table, opening["start"].as_str().unwrap(), json!([]));
    ws.send(Message::text(r#""opened""#)).unwrap();
    let answer = |machine: &mut Service| {
        let stream = Fixture.until("the machine's process answer", End::Input, || {
            machine.check();
            incoming(&api)
        });
        stream.set_read_timeout(Some(BOUND)).unwrap();
        let mut s = BufReader::new(stream);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") { assert_ne!(s.read_line(&mut head).unwrap(), 0) }
        assert!(head.starts_with("POST /api/v1/processes "), "the machine opened a new link instead of repeating the answer");
        let n = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
        let mut body = vec![0; n];
        s.read_exact(&mut body).unwrap();
        let message: serde_json::Value = serde_json::from_slice(&body).unwrap();
        (s.into_inner(), message)
    };
    std::thread::scope(|scope| {
        let read = scope.spawn(|| server.processes());
        let mut bound = bound;
        let frame = down(&c, "processes request", End::Input, &mut bound);
        let request = frame["Processes"]["request"].as_str().unwrap();
        ws.send(Message::text(frame.to_string())).unwrap();
        let (mut first, body) = answer(&mut machine);
        assert_eq!(body["request"], request);
        let accept = || {
            let response = post(&c, "processes", node::A, table, body.clone());
            assert!(response.starts_with("HTTP/1.1 200"), "{response}");
            response
        };
        if status == 200 {
            drop(accept());
        } else {
            write!(first, "HTTP/1.1 {status} Refused\r\nContent-Length: 0\r\n\r\n").unwrap();
        }
        drop(first);
        let (mut again, repeated) = answer(&mut machine);
        let reply = post(&c, "processes", node::A, table, repeated.clone());
        again.write_all(reply.as_bytes()).unwrap();
        drop(again);
        c.until("the process list returned", End::Input, || read.is_finished().then_some(()));
        let result = read.join().unwrap();
        if status == 413 {
            assert_eq!(repeated["request"], request);
            assert_eq!(repeated["result"]["Err"], "too large to send");
            assert!(result.is_err());
        } else {
            assert_eq!(repeated, body);
            assert_eq!(body["result"], json!({"Ok":{"Processes":result.unwrap()}}));
        }
        Fixture.until("the machine finished posting the answer", End::Input, || {
            machine.check();
            (fs::read_to_string(root.join("processes-confirmed")).ok().as_deref() == Some(request)).then_some(())
        });
    });
    machine.kill();
}
