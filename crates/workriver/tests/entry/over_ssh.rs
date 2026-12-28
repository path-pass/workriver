//! A machine that reaches the data service over ssh (machines.md 3.2, 4), through an `sshd` of
//! the test's own: a high port of the loopback, with keys and settings made in a directory of the
//! test. The `ssh` first on the machine service's PATH is a script that names those settings, so
//! that nothing here reads or writes the `~/.ssh` of who runs the test.
use super::*;
use std::os::unix::process::CommandExt;

const NAME: &str = "always-on";
/// The product's executable: what the user runs to join.
const PRODUCT: &str = env!("CARGO_BIN_EXE_workriver");

struct Ssh {
    dir: TempDir,
    port: u16,
    sshd: Option<std::process::Child>,
}

fn signal(pid: u32, sig: i32) {
    // SAFETY: kill with a pid this test read of its own children and theirs.
    unsafe { libc::kill(pid as i32, sig); }
}

/// Each running process as (pid, parent, command line).
fn processes() -> Vec<(u32, u32, String)> {
    let out = Command::new("ps").args(["-axww", "-o", "pid=,ppid=,command="]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).lines().filter_map(|line| {
        let (pid, rest) = line.trim_start().split_once(' ')?;
        let (parent, command) = rest.trim_start().split_once(' ')?;
        Some((pid.parse().ok()?, parent.parse().ok()?, command.to_owned()))
    }).collect()
}

impl Ssh {
    /// `more`: lines of the user's own settings for the always-on machine.
    fn new(more: &str) -> Self {
        let dir = workriver_sidecar::testing::output_dir();
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        node::reserve(listener);
        let mut ssh = Self { dir, port, sshd: None };
        for key in ["host", "user"] {
            let made = Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-C", key, "-f"]).arg(ssh.at(key)).output().unwrap();
            assert!(made.status.success(), "{made:?}");
        }
        let at = |name: &str| ssh.at(name).display().to_string();
        fs::write(ssh.at("sshd_config"), format!("Port {port}\nListenAddress 127.0.0.1\nHostKey {}\nAuthorizedKeysFile {}\nPidFile none\n\
            StrictModes no\nUsePAM no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nPermitUserRC no\n", at("host"), at("authorized"))).unwrap();
        fs::write(ssh.at("config"), format!("Host {NAME}\nHostName 127.0.0.1\nPort {port}\nIdentityFile {}\nIdentitiesOnly yes\nIdentityAgent none\n\
            UserKnownHostsFile {}\nGlobalKnownHostsFile /dev/null\n{more}", at("user"), at("known"))).unwrap();
        fs::create_dir(ssh.at("bin")).unwrap();
        // `effective`: what ssh makes of our arguments over the user's settings.
        fs::write(ssh.at("bin/ssh"), format!("#!/bin/sh\n/usr/bin/ssh -G -F '{config}' \"$@\" > '{}' 2>/dev/null\n\
            echo $$ >> '{}'\nexec /usr/bin/ssh -F '{config}' \"$@\"\n", at("effective"), at("started"), config = at("config"))).unwrap();
        fs::set_permissions(ssh.at("bin/ssh"), fs::Permissions::from_mode(0o700)).unwrap();
        ssh.knows(true);
        ssh.lets_in(true);
        ssh.up();
        ssh
    }

    fn at(&self, name: &str) -> PathBuf { self.dir.path().join(name) }

    fn read(&self, name: &str) -> String { fs::read_to_string(self.at(name)).unwrap_or_default() }

    /// Whether the host's key is one the user has seen before.
    fn knows(&self, host: bool) {
        let line = format!("[127.0.0.1]:{} {}", self.port, self.read("host.pub"));
        fs::write(self.at("known"), if host { line.as_str() } else { "" }).unwrap();
    }

    fn lets_in(&self, user: bool) {
        fs::write(self.at("authorized"), if user { self.read("user.pub") } else { String::new() }).unwrap();
    }

    fn up(&mut self) {
        let log = fs::File::create(self.at("sshd.log")).unwrap();
        self.sshd = Some(Command::new("/usr/sbin/sshd").args(["-D", "-e", "-f"]).arg(self.at("sshd_config")).stderr(log).spawn()
            .expect("these tests need /usr/sbin/sshd"));
        until("sshd listens", || self.read("sshd.log").contains("Server listening on"));
    }

    /// The daemon and what serves each connection.
    fn serving(&self) -> Vec<u32> {
        let all = processes();
        let mut found = vec![self.sshd.as_ref().unwrap().id()];
        let mut at = 0;
        while let Some(parent) = found.get(at).copied() {
            found.extend(all.iter().filter(|p| p.1 == parent).map(|p| p.0));
            at += 1;
        }
        found
    }

    fn down(&mut self) {
        if self.sshd.is_none() { return }
        for pid in self.serving() { signal(pid, libc::SIGKILL) }
        self.sshd.take().unwrap().wait().unwrap();
    }

    /// The pid of each ssh started, in order.
    fn started(&self) -> Vec<u32> { self.read("started").lines().map(|l| l.parse().unwrap()).collect() }

    /// The user's one command on the machine that joins.
    fn join(&self, remote: &Remote, s: &Serve) {
        fs::remove_file(remote.data.join("workriver.json")).unwrap();
        let out = init(&remote.data, NAME, &from_page(&s.data)).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{out:?}");
    }

    fn start(&self, remote: &mut Remote) {
        let to = |name| fs::OpenOptions::new().create(true).append(true).open(self.at(name)).unwrap();
        let path = format!("{}:{}", self.at("bin").display(), std::env::var("PATH").unwrap());
        let mut machine = Command::new(&remote.exe);
        machine.args(["machine", "--data"]).arg(&remote.data)
            .env("SHELL", node::login_shell(&remote.data, "")).env("PATH", path).env("RUST_LOG", "warn").env("NO_COLOR", "1")
            .stdout(to("machine.out")).stderr(to("machine.log")).process_group(0);
        // As in a terminal, also when these tests run in the background of a script.
        // SAFETY: signal is async-signal-safe.
        unsafe { machine.pre_exec(|| { libc::signal(libc::SIGINT, libc::SIG_DFL); Ok(()) }); }
        remote.child = Some(machine.spawn().unwrap());
    }
}

impl Drop for Ssh {
    fn drop(&mut self) {
        if std::thread::panicking() { eprintln!("machine:\n{}\nsshd:\n{}", self.read("machine.log"), self.read("sshd.log")) }
        self.down();
    }
}

fn from_page(data: &Path) -> String { json!({"machine_id": B, "socket": data.join("api.sock")}).to_string() }

fn init(data: &Path, ssh: &str, join: &str) -> Command {
    let mut cmd = Command::new(PRODUCT);
    cmd.args(["init", "--data"]).arg(data).arg(format!("--ssh={ssh}")).arg(format!("--join={join}"));
    cmd
}

fn bound(s: &Serve) {
    assert_eq!(s.stdout.recv_timeout(Duration::from_secs(90)).unwrap(), format!("bound {B}"));
}

/// Our ssh and what was started with it: the forward's path is on its command line.
fn left(remote: &Remote) -> Vec<String> {
    let mark = remote.data.join("link.sock").display().to_string();
    processes().into_iter().map(|p| p.2).filter(|command| command.contains(&mark)).collect()
}

fn offline(s: &Serve, user: &str) {
    until("B offline", || ok(get(s.port, "/api/machines", user))["items"].as_array().unwrap().iter().any(|m| m["id"] == B && m["connected"] == false));
}

// --- the settings ---

#[test]
fn init_joins_with_what_the_page_gives_and_can_be_run_again() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("new 'data'");
    let page = from_page(Path::new("/srv/workriver-data"));
    let join = |ssh: &str, page: &str| init(&data, ssh, page).output().unwrap();
    let file = data.parent().unwrap().canonicalize().unwrap().join("new 'data'/workriver.json");
    let next = format!("next: workriver machine --data '{}/new '\\''data'\\'''\n", tmp.path().display());
    let out = join(NAME, &page);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(String::from_utf8(out.stdout).unwrap(), format!("{}\n{next}", file.display()));
    let bytes = fs::read(&file).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), json!({"machine_id": B, "socket": "/srv/workriver-data/api.sock", "ssh": NAME}));
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
    // An installer runs it again; the same settings in another form are the same settings.
    fs::write(&file, serde_json::to_vec(&json!({"ssh": NAME, "socket": "/srv/workriver-data/api.sock", "machine_id": B})).unwrap()).unwrap();
    let bytes = fs::read(&file).unwrap();
    let out = join(NAME, &page);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(String::from_utf8(out.stdout).unwrap(), format!("already joined: {}\n{next}", file.display()));
    for (ssh, page) in [("other", page.clone()), (NAME, from_page(Path::new("/elsewhere"))), (NAME, page.replace(B, node::C))] {
        let out = join(ssh, &page);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        let why = String::from_utf8(out.stderr).unwrap();
        assert!(out.stdout.is_empty() && why.contains(file.to_str().unwrap()) && why.contains("nothing was changed"), "{why}");
        assert_eq!(fs::read(&file).unwrap(), bytes);
    }
    // Neither form of init writes over the other's file.
    let own = |data: &Path| Command::new(PRODUCT).args(["init", "--name", "desk", "--page-port", "0", "--data"]).arg(data).output().unwrap();
    let out = own(&data);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(String::from_utf8(out.stderr).unwrap().contains("start `workriver machine --data DIR`"));
    assert_eq!(fs::read(&file).unwrap(), bytes);
    let here = tmp.path().join("here");
    assert!(own(&here).status.success());
    let before = fs::read(here.join("workriver.json")).unwrap();
    assert_eq!(init(&here, NAME, &page).output().unwrap().status.code(), Some(1));
    assert_eq!(fs::read(here.join("workriver.json")).unwrap(), before);
}

#[test]
fn init_refuses_what_could_be_an_option_a_word_of_a_shell_or_a_third_field() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    let page = from_page(Path::new("/srv/data"));
    let refused = |ssh: &str, page: &str, field: &str| {
        let out = init(&data, ssh, page).output().unwrap();
        let why = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(1), "{ssh} {page}: {why}");
        assert!(out.stdout.is_empty() && why.contains(field), "{ssh} {page}: {why}");
        assert!(!data.exists(), "{ssh} {page}");
    };
    for name in ["", "-oProxyCommand=x", "-p", "user@-oProxyCommand=x", "@host", "user@", "a b", "a;b", "$(x)", "`x`", "a/b", "a:22", "a\nb", "a'b", "%h", "höst"] {
        refused(name, &page, "ssh");
    }
    for socket in ["relative/api.sock", "/a:b/api.sock", "/a\\b/api.sock", "/a%h/api.sock", "/a${HOME}/api.sock", "/a\nb/api.sock"] {
        refused(NAME, &json!({"machine_id": B, "socket": socket}).to_string(), "socket");
    }
    refused(NAME, &from_page(Path::new(&format!("/{}", "x".repeat(120)))), "socket");
    refused(NAME, &json!({"machine_id": "desk", "socket": "/a/api.sock"}).to_string(), "machine_id");
    refused(NAME, &json!({"machine_id": B}).to_string(), "socket");
    refused(NAME, &json!({"machine_id": B, "socket": "/a/api.sock", "ssh": "x"}).to_string(), "ssh");
    refused(NAME, &json!({"machine_id": B, "socket": "/a/api.sock", "mirrors": "/a"}).to_string(), "mirrors");
    refused(NAME, &json!([B, "/a/api.sock"]).to_string(), "--join");
    refused(NAME, "{", "--join");
    // The end of the forward here is under the data directory.
    for name in ["x".repeat(100), "a:b".into(), "a%h".into()] {
        let data = tmp.path().join(name);
        let out = init(&data, NAME, &page).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(String::from_utf8(out.stderr).unwrap().contains("link.sock"));
        assert!(!data.exists());
    }
    for more in [&["--ssh", NAME][..], &["--join", &page], &["--ssh", NAME, "--join", &page, "--name", "desk"], &["--ssh", NAME, "--join", &page, "--page-port", "0"], &[]] {
        let out = Command::new(PRODUCT).args(["init", "--data"]).arg(&data).args(more).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{more:?}: {out:?}");
        assert!(!data.exists());
    }
}

#[test]
fn a_file_with_an_ssh_name_is_only_of_a_machine_that_joined() {
    let tmp = workriver_sidecar::testing::output_dir();
    let data = tmp.path().join("data");
    let run = |role: &str| {
        let out = Command::new(PRODUCT).args([role, "--data"]).arg(&data).env("SHELL", node::login_shell(tmp.path(), "")).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        String::from_utf8(out.stderr).unwrap()
    };
    let joined = json!({"machine_id": B, "socket": "/srv/data/api.sock", "ssh": NAME});
    let bytes = configure(&data, &joined);
    let why = run("serve");
    assert!(why.contains("workriver.json") && why.contains(&format!("workriver machine --data '{}'", data.display())), "{why}");
    assert_eq!(fs::read(data.join("workriver.json")).unwrap(), bytes);
    // By hand: each field is said by its name, and nothing of the always-on machine's is taken.
    for (field, value) in [("machine_name", json!("desk")), ("page_port", json!(0)), ("mirrors", json!("/a")), ("ssh", json!("-oProxyCommand=x")), ("ssh", Value::Null), ("socket", json!("/a%h/api.sock"))] {
        let mut file = joined.clone();
        file[field] = value;
        configure(&data, &file);
        for role in ["serve", "machine"] {
            let why = run(role);
            assert!(why.contains("workriver.json") && why.contains(field), "{role} {field}: {why}");
        }
    }
    assert!(!data.join("agents").exists() && !data.join("workriver.sqlite").exists());
}

// --- the connection ---

#[test]
fn over_ssh_a_machine_works_and_comes_back_by_itself_with_what_it_kept() {
    let (mut remote, fx) = Remote::new();
    let (fx, s, user) = serve_fx(fx);
    let mut ssh = Ssh::new("");
    ssh.join(&remote, &s);
    ssh.start(&mut remote);
    bound(&s);
    until("the terminal says so", || ssh.read("machine.out") == format!("connected to {NAME}\n"));
    assert_eq!(fs::metadata(remote.data.join("link.sock")).unwrap().permissions().mode() & 0o777, 0o600);
    let (i, id) = delegate(&s, &user, fx.w.project.as_str());
    let (pb, token) = remote.launch(&s, &user, &id, &projects::project_dir(&remote.data, &fx.w.project));
    let add = |title: &str, code| run(&mut agent(pb, &token, &["task", "add", &i, "--kind", "research", "--title", title, "--text", "search"]), code);
    made(&add("title 1", 0), "task ");
    let output = workriver::store::rusqlite::Connection::open(s.data.join("output.sqlite")).unwrap();
    until("its output arrives", || output.query_row("SELECT count(*) FROM output WHERE agent_id=?1", [&id], |r| r.get::<_, i64>(0)).unwrap() > 0);

    // ssh ends: another one, and the same agent.
    let first = ssh.started();
    signal(first[0], libc::SIGKILL);
    bound(&s);
    assert_eq!(ssh.started().len(), 2);
    assert_eq!(left(&remote).iter().filter(|c| c.starts_with("/usr/bin/ssh")).count(), 1, "{:?}", left(&remote));

    // The network is away for a while.
    ssh.down();
    offline(&s, &user);
    for n in 2..=4 { assert!(add(&format!("title {n}"), 4).contains(&format!("number {n}"))) }
    ssh.up();
    bound(&s);
    let db = workriver::store::rusqlite::Connection::open(remote.data.join("agents/machine.sqlite")).unwrap();
    until("the kept commands", || db.query_row("SELECT count(*) FROM command WHERE outcome IS NOT NULL", [], |r| r.get::<_, i64>(0)).unwrap() == 4);
    let mut tasks = store(&fx).prepare("SELECT title FROM task WHERE intent_id=?1 ORDER BY rowid").unwrap()
        .query_map([&i], |r| r.get::<_, String>(0)).unwrap().map(Result::unwrap).collect::<Vec<_>>();
    tasks.retain(|t| t.starts_with("title "));
    assert_eq!(tasks, ["title 1", "title 2", "title 3", "title 4"]);
    assert_eq!(agent_row(&s, &user, &id)["generation"], 1);
    assert_eq!(ssh.read("machine.out"), format!("connected to {NAME}\n"), "said once");
}

#[test]
fn over_ssh_a_data_service_that_starts_again_keeps_the_ssh() {
    let (mut remote, fx) = Remote::new();
    let (fx, mut s, user) = serve_fx(fx);
    let ssh = Ssh::new("");
    ssh.join(&remote, &s);
    ssh.start(&mut remote);
    bound(&s);
    let (i, id) = delegate(&s, &user, fx.w.project.as_str());
    let (pb, token) = remote.launch(&s, &user, &id, &projects::project_dir(&remote.data, &fx.w.project));
    let before = ssh.started();
    s.pair.child.kill().unwrap();
    s.pair.child.wait().unwrap();
    // It tries in vain, more than once, with its ssh as it is.
    until("two tries", || ssh.read("machine.log").matches("cannot open the machine link").count() >= 2);
    assert!(run(&mut agent(pb, &token, &["task", "add", &i, "--kind", "research", "--title", "while down", "--text", "search"]), 4).contains("number 1"));
    s.pair.child = Serve::command(&fx.data).stdout(std::process::Stdio::null()).spawn().unwrap();
    let db = workriver::store::rusqlite::Connection::open(remote.data.join("agents/machine.sqlite")).unwrap();
    until("the kept command", || db.query_row("SELECT outcome IS NOT NULL FROM command WHERE seq=1", [], |r| r.get::<_, bool>(0)).unwrap());
    assert_eq!(ssh.started(), before);
    assert!(processes().iter().any(|p| p.0 == before[0]), "the same ssh runs");
}

#[test]
fn over_ssh_nothing_stays_connected_when_the_service_ends_or_the_machine_is_removed() {
    let (mut remote, fx) = Remote::new();
    let (_fx, s, user) = serve_fx(fx);
    let ssh = Ssh::new("");
    ssh.join(&remote, &s);
    let gone = |remote: &Remote| {
        until("no ssh is left here", || left(remote).is_empty());
        until("no connection is left there", || ssh.serving().len() == 1);
    };
    // The last is Ctrl-C: the terminal sends it to all that run in it.
    for (end, all) in [(libc::SIGKILL, false), (libc::SIGTERM, false), (libc::SIGINT, true)] {
        ssh.start(&mut remote);
        bound(&s);
        assert!(!left(&remote).is_empty() && ssh.serving().len() > 1, "the control");
        let pid = remote.child.as_ref().unwrap().id() as i32;
        // SAFETY: the child of this test, or the group it leads.
        unsafe { libc::kill(if all { -pid } else { pid }, end); }
        remote.child.take().unwrap().wait().unwrap();
        gone(&remote);
    }
    // Ended before ssh is let in.
    let count = ssh.started().len();
    for pid in ssh.serving() { signal(pid, libc::SIGSTOP) }
    ssh.start(&mut remote);
    until("ssh begins", || ssh.started().len() > count && left(&remote).iter().any(|c| c.starts_with("/usr/bin/ssh")));
    remote.cut();
    until("no ssh is left here", || left(&remote).is_empty());
    for pid in ssh.serving() { signal(pid, libc::SIGCONT) }

    ssh.start(&mut remote);
    bound(&s);
    let count = ssh.started().len();
    ok(post(s.port, &format!("/api/machines/{B}/remove"), &user, &json!({})));
    gone(&remote);
    assert!(remote.child.as_mut().unwrap().try_wait().unwrap().is_none(), "what was kept here can still be read");
    // Longer than its first wait before another try.
    std::thread::sleep(3 * workriver::link::RETRY_FIRST);
    assert_eq!(ssh.started().len(), count);
    assert!(left(&remote).is_empty());
}

#[test]
fn over_ssh_a_host_not_seen_before_and_a_key_not_let_in_are_said_in_sshs_words() {
    let (mut remote, fx) = Remote::new();
    let (_fx, s, user) = serve_fx(fx);
    remote.exe = PRODUCT.into();
    // The user's own settings would take the host's key.
    let ssh = Ssh::new("StrictHostKeyChecking accept-new\n");
    ssh.join(&remote, &s);
    ssh.knows(false);
    ssh.lets_in(false);
    ssh.start(&mut remote);
    let log = || ssh.read("machine.log");
    until("the host is refused", || log().contains("cannot open the machine link error=Host key verification failed."));
    assert!(log().contains("host key is known for"), "the line before the last is said too");
    assert_eq!(ssh.read("known"), "", "no key was taken");
    ssh.knows(true);
    until("the key is refused", || log().contains("Permission denied (publickey)"));
    assert!(ok(get(s.port, "/api/machines", &user))["items"].as_array().unwrap().iter().any(|m| m["id"] == B && m["ever_connected"] == false));
    // Several tries, and each line of ssh's own once.
    until("it goes on trying", || log().matches("cannot open the machine link").count() >= 4);
    assert_eq!(log().lines().filter(|l| l.contains("ssh says: Host key verification failed.")).count(), 1);
    assert_eq!(ssh.read("machine.out"), "");
    ssh.lets_in(true);
    bound(&s);
    until("the terminal says so", || ssh.read("machine.out") == format!("connected to {NAME}\n"));
}

#[test]
fn over_ssh_the_users_own_settings_neither_stop_it_nor_widen_it() {
    let (mut remote, fx) = Remote::new();
    let (_fx, s, _) = serve_fx(fx);
    let taken = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let shared = workriver_sidecar::testing::output_dir();
    let ssh = Ssh::new(&format!("LocalForward 127.0.0.1:{} 127.0.0.1:1\nExitOnForwardFailure yes\nControlMaster auto\nControlPath {}\nControlPersist 60\n\
        ForwardAgent yes\nBatchMode no\nStrictHostKeyChecking no\nServerAliveInterval 0\n", taken.local_addr().unwrap().port(), shared.path().join("shared").display()));
    ssh.join(&remote, &s);
    ssh.start(&mut remote);
    bound(&s);
    assert_eq!(ssh.started().len(), 1, "it stayed the first time");
    assert_eq!(fs::read_dir(shared.path()).unwrap().count(), 0, "no shared connection was made");
    let effective = ssh.read("effective");
    for line in ["batchmode yes", "forwardagent no", "stricthostkeychecking true", "exitonforwardfailure no", "connecttimeout 10", "serveraliveinterval 10", "serveralivecountmax 3"] {
        assert!(effective.lines().any(|l| l == line), "{line}: {effective}");
    }
}

/// About a minute: ssh finds by itself that nothing answers.
#[test]
fn over_ssh_a_network_that_answers_nothing_ends_and_comes_back() {
    let (mut remote, fx) = Remote::new();
    let (_fx, s, user) = serve_fx(fx);
    let ssh = Ssh::new("");
    ssh.join(&remote, &s);
    ssh.start(&mut remote);
    bound(&s);
    let first = ssh.started()[0];
    let frozen = ssh.serving();
    for pid in &frozen { signal(*pid, libc::SIGSTOP) }
    let by = Instant::now() + Duration::from_secs(60);
    while processes().iter().any(|p| p.0 == first) {
        assert!(Instant::now() < by, "ssh holds on to a dead connection");
        std::thread::sleep(Duration::from_millis(200));
    }
    offline(&s, &user);
    for pid in &frozen { signal(*pid, libc::SIGCONT) }
    bound(&s);
    assert!(ssh.started().len() > 1);
}

/// Half a minute: ssh runs on without the forward (`ExitOnForwardFailure=no`), and is not kept so.
#[test]
fn over_ssh_a_forward_that_cannot_be_made_is_said_and_made_later() {
    let (mut remote, fx) = Remote::new();
    let (_fx, s, _) = serve_fx(fx);
    let ssh = Ssh::new("");
    remote.exe = PRODUCT.into();
    ssh.join(&remote, &s);
    let place = remote.data.join("link.sock");
    fs::create_dir_all(place.join("in the way")).unwrap();
    ssh.start(&mut remote);
    let by = Instant::now() + Duration::from_secs(60);
    while !ssh.read("machine.log").contains("cannot open the machine link error=") {
        assert!(Instant::now() < by, "nothing is said");
        std::thread::sleep(Duration::from_millis(200));
    }
    let log = ssh.read("machine.log");
    assert!(log.contains("cannot bind to path") && log.contains("error=Could not request local forwarding."), "ssh's words: {log}");
    until("that ssh is ended", || !processes().iter().any(|p| p.0 == ssh.started()[0]));
    fs::remove_dir_all(&place).unwrap();
    bound(&s);
}
