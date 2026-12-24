//! A machine cut off for two minutes while work waits for it (page.md 7.2). The clock of the
//! data service is the test's: it stands still until the test moves it.
use super::*;

const TWO_MINUTES: u64 = 120_000;

/// The data service's clock, held at `at` milliseconds.
struct Clock { data: PathBuf, at: u64 }

impl Clock {
    /// Held where it is now, a little ahead so that nothing recorded so far lies after it.
    fn hold(s: &Serve) -> Self {
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64 + 1000;
        let mut c = Self { data: s.data.clone(), at };
        c.pass(0);
        c
    }

    fn write(&self) {
        let new = self.data.join("clock.new");
        fs::write(&new, self.at.to_string()).unwrap();
        fs::rename(new, self.data.join("clock")).unwrap();
    }

    /// Returns once the service has taken it.
    fn pass(&mut self, ms: u64) {
        self.at += ms;
        self.write();
        until("the service takes the clock", || !self.data.join("clock").exists());
    }
}

/// (machine, since, count) of each row, as the page draws them.
fn rows(s: &Serve, user: &str) -> Vec<(String, u64, u64)> {
    ok(get(s.port, "/api/needs", user))["cut_off"].as_array().expect("the machines cut off").iter()
        .map(|r| (r["machine"].as_str().unwrap().to_owned(), r["since_ms"].as_u64().unwrap(), r["agents"].as_u64().unwrap()))
        .collect()
}

/// The page left open: it reads again only when the change stream says so.
fn told(stream: &mut Stream, s: &Serve, user: &str, want: &[(String, u64, u64)]) {
    let by = Instant::now() + Duration::from_secs(20);
    loop {
        stream.change_by("projects", by);
        if rows(s, user) == want { break }
    }
}

fn opened(s: &Serve, user: &str) -> Stream {
    let mut stream = Stream::open(s.port, user).unwrap();
    stream.next();
    stream
}

fn footer(s: &Serve, user: &str) -> (u64, u64, u64) {
    let all = ok(get(s.port, "/api/projects", user));
    let n = |key: &str| all[key].as_u64().unwrap();
    (n("cut_off_machines"), n("unconnected_machines"), n("troubled_machines"))
}

/// B holds still, so that what is delegated to it is recorded and not taken.
fn delegate_untaken(remote: &Remote, s: &Serve, user: &str, project: &str, n: usize) -> Vec<String> {
    assert!(System.signal_child(remote.child.as_ref().unwrap().id(), libc::SIGSTOP).unwrap());
    (0..n).map(|_| {
        let i = draft_on(s, user, project);
        ok(post(s.port, &format!("/api/intents/{i}/delegate"), user, &json!({"machine":B})));
        i
    }).collect()
}

fn abandon(s: &Serve, user: &str, i: &str) {
    ok(post(s.port, &format!("/api/intents/{i}/abandon"), user, &json!({"note":"stop"})));
}

#[test]
fn unreachable_needs_work() {
    let (mut remote, fx) = Remote::new();
    let (fx, s, user) = serve_fx(fx);
    let project = fx.w.project.as_str();
    let mut clock = Clock::hold(&s);

    // Never connected: nothing can be delegated there and nothing is counted, ever.
    assert_eq!(footer(&s, &user), (0, 1, 0));
    clock.pass(10 * TWO_MINUTES);
    assert_eq!(rows(&s, &user), []);

    remote.connect(&s);
    assert_eq!(footer(&s, &user), (0, 0, 0));

    // Two starts not taken. Counted from the cut, not from the time it was added.
    let work = delegate_untaken(&remote, &s, &user, project, 2);
    clock.pass(5000);
    remote.disconnect(&s, &user);
    let cut = clock.at;
    assert_eq!(footer(&s, &user), (1, 0, 1), "the footer says a cut at once");
    clock.pass(TWO_MINUTES - 1);
    assert_eq!(rows(&s, &user), [], "a millisecond before");
    let mut open = opened(&s, &user);
    clock.pass(1);
    told(&mut open, &s, &user, &[(B.into(), cut, 2)]);
    assert_eq!(rows(&s, &user), [(B.into(), cut, 2)], "exactly two minutes");
    let needs = ok(get(s.port, "/api/needs", &user));
    assert_eq!(needs["cut_off"][0]["name"], "b");
    assert_eq!(ok(get(s.port, "/api/projects", &user))["items"].as_array().unwrap().len(), needs["project_titles"].as_object().unwrap().len(), "of no project");

    // Cancelled one by one: the count, then the row.
    abandon(&s, &user, &work[0]);
    assert_eq!(rows(&s, &user), [(B.into(), cut, 1)]);
    abandon(&s, &user, &work[1]);
    assert_eq!(rows(&s, &user), []);

    // The machine takes a start, then goes: its agent counts once, not with its start.
    remote.connect(&s);
    let (_, lead) = delegate(&s, &user, project);
    settled(&s, &user, &AgentId::parse(&lead).unwrap(), 0);
    remote.disconnect(&s, &user);
    let cut = clock.at;
    clock.pass(TWO_MINUTES);
    told(&mut open, &s, &user, &[(B.into(), cut, 1)]);

    // Back: gone by itself.
    remote.connect(&s);
    told(&mut open, &s, &user, &[]);
    let token = settled(&s, &user, &AgentId::parse(&lead).unwrap(), 1);
    assert!(!token.is_empty());

    // Its last agent closed, then cut: nothing waits there.
    let g = agent_row(&s, &user, &lead)["generation"].clone();
    ok(post(s.port, &format!("/api/agents/{lead}/close"), &user, &json!({"generation":g})));
    until("the lead closed", || agent_row(&s, &user, &lead)["state"] == "closed");
    remote.disconnect(&s, &user);
    let cut = clock.at;
    clock.pass(2 * TWO_MINUTES);
    assert_eq!(rows(&s, &user), []);

    // Work asked for after the two minutes: at once, still since the cut.
    let mut open = opened(&s, &user);
    let intent = agent_row(&s, &user, &lead)["intent"].as_str().unwrap().to_owned();
    ok(post(s.port, &format!("/api/intents/{intent}/start-again"), &user, &json!({})));
    open.change("work");
    assert_eq!(rows(&s, &user), [(B.into(), cut, 1)]);

    // Removed: the notice ends with it, and so does its place in the footer.
    ok(post(s.port, &format!("/api/machines/{B}/remove"), &user, &json!({})));
    told(&mut open, &s, &user, &[]);
    assert_eq!(footer(&s, &user), (0, 0, 0));
}

/// A cut is on record: a restart of the data service does not count it anew. A machine that
/// was connected when the service stopped is counted from its start.
#[test]
fn unreachable_after_a_restart() {
    let (mut remote, fx) = Remote::new();
    let (fx, mut s, user) = serve_fx(fx);
    remote.connect(&s);
    let mut clock = Clock::hold(&s);
    delegate_untaken(&remote, &s, &user, fx.w.project.as_str(), 1);
    remote.disconnect(&s, &user);
    let cut = clock.at;
    clock.pass(TWO_MINUTES - 1);
    assert_eq!(rows(&s, &user), []);

    // The two services on the first machine stop. Only the data service is back.
    let stop = |s: &mut Serve| {
        for child in s.pair.machine.iter_mut().chain([&mut s.pair.child]) {
            child.kill().unwrap();
            child.wait().unwrap();
        }
    };
    stop(&mut s);
    clock.write();
    s.pair.child = Command::new(EXE).args(["serve", "--data"]).arg(&fx.data).args(["--port", &s.port.to_string()])
        .env("SHELL", node::login_shell(fx.data.parent().unwrap(), "")).env_remove("WORKRIVER_TOKEN").stdout(std::process::Stdio::null()).spawn().unwrap();
    until("the service answers", || TcpStream::connect(("127.0.0.1", s.port)).is_ok());
    assert!(!clock.data.join("clock").exists());
    let started = clock.at;
    let mut open = opened(&s, &user);
    clock.pass(1);
    told(&mut open, &s, &user, &[(B.into(), cut, 1)]);
    clock.pass(TWO_MINUTES - 2);
    assert_eq!(rows(&s, &user).len(), 1);
    clock.pass(1);
    let by = Instant::now() + Duration::from_secs(10);
    loop {
        open.change_by("projects", by);
        if rows(&s, &user).len() == 2 { break }
    }
    let both = rows(&s, &user);
    assert_eq!((both[0].clone(), both[1].0.as_str(), both[1].1), ((B.into(), cut, 1), A, started), "the longest cut first");
}

/// Two machines fall due one after the other and come back one after the other.
#[test]
fn unreachable_one_after_the_other() {
    let (mut remote, fx) = Remote::new();
    let (fx, mut s, user) = serve_fx(fx);
    remote.connect(&s);
    let mut clock = Clock::hold(&s);
    delegate_untaken(&remote, &s, &user, fx.w.project.as_str(), 1);
    remote.disconnect(&s, &user);
    let b = clock.at;
    clock.pass(30_000);
    cut_first(&mut s, &user);
    let a = clock.at;
    let mut open = opened(&s, &user);
    let who = |s: &Serve| rows(s, &user).into_iter().map(|r| (r.0, r.1)).collect::<Vec<_>>();
    let until_told = |open: &mut Stream, s: &Serve, want: &[(String, u64)]| {
        let by = Instant::now() + Duration::from_secs(30);
        loop {
            open.change_by("projects", by);
            if who(s) == want { break }
        }
    };
    let (row_a, row_b) = ((A.to_owned(), a), (B.to_owned(), b));
    clock.pass(TWO_MINUTES - 30_000);
    until_told(&mut open, &s, &[row_b.clone()]);
    clock.pass(30_000);
    until_told(&mut open, &s, &[row_b, row_a.clone()]);
    remote.connect(&s);
    until_told(&mut open, &s, &[row_a]);
    start_first(&mut s);
    until_told(&mut open, &s, &[]);
}

/// While the service is paused it still tells of a machine that fell due.
#[test]
fn unreachable_while_paused() {
    let (_, fx) = Remote::new();
    let mut cmd = Serve::command(&fx.data);
    cmd.args(["--seed-older", fx.worker_id.as_str()]);
    let log = fx.data.with_extension("paused.log");
    let pair = served::Pair::spawn(cmd, &fx.data, &log, Duration::from_secs(60), None).unwrap();
    let mut s = Serve { pair, stopped: None };
    account::prepare(&s);
    let user = session(&s);
    assert!(ok(get(s.port, "/api/projects", &user))["older"].is_object(), "paused");
    let mut clock = Clock::hold(&s);
    cut_first(&mut s, &user);
    let mut open = opened(&s, &user);
    clock.pass(TWO_MINUTES);
    let by = Instant::now() + Duration::from_secs(10);
    open.change_by("projects", by);
    assert_eq!(rows(&s, &user).len(), 1);
    assert!(ok(get(s.port, "/api/projects", &user))["older"].is_object(), "still paused");
}

/// The reason beside a message: what keeps the agent from running whatever its machine does,
/// then the cut, then its place.
#[test]
fn unreachable_beside_a_message() {
    let (mut remote, fx) = Remote::new();
    let (fx, s, user) = serve_fx(fx);
    remote.connect(&s);
    let (i, lead) = delegate(&s, &user, fx.w.project.as_str());
    settled(&s, &user, &AgentId::parse(&lead).unwrap(), 0);
    remote.disconnect(&s, &user);
    until("the lead is lost", || agent_row(&s, &user, &lead)["state"] == "lost");
    let m = to_lead(&s, &user, &i, "while cut");
    let said = |m: &str| ok(get(s.port, &format!("/api/messages/{m}"), &user))["message"]["delivery"].clone();
    assert_eq!((said(&m)["word"].clone(), said(&m)["beside"].clone()), (json!("not_delivered"), json!({"kind":"machine_cut_off","machine":"b"})));
    let agents = |token: &str| get(s.port, "/api/needs", token).status;
    assert_eq!((agents(&user), agents(&fx.manager)), (200, 403), "the user's alone");
    ok(post(s.port, &format!("/api/machines/{B}/remove"), &user, &json!({})));
    assert_eq!(said(&m)["beside"]["kind"], "machine_removed");
}

/// The always-on machine's own service, stopped and started again.
fn cut_first(s: &mut Serve, user: &str) {
    let child = s.pair.machine.as_mut().unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    until("A offline", || ok(get(s.port, "/api/machines", user))["items"].as_array().unwrap().iter().any(|m| m["id"] == A && m["connected"] == false));
}

fn start_first(s: &mut Serve) {
    let child = Command::new(EXE).args(["machine", "--data"]).arg(&s.pair.data)
        .env("SHELL", node::login_shell(s.pair.data.parent().unwrap(), "")).env_remove("WORKRIVER_TOKEN").spawn().unwrap();
    s.pair.machine = Some(child);
}
