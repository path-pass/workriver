//! A machine that reaches the data service over ssh (machines.md 3.2, 4), through an `sshd` of
//! the test's own: a high port of the loopback, with keys and settings made in a directory of the
//! test. The `ssh` first on the machine service's PATH is a script that names those settings; the
//! next one only fails. So nothing here reads or writes the `~/.ssh` of who runs the test, and
//! the name it asks for is one that no settings of theirs have.
use super::*;
use std::os::unix::process::CommandExt;

const NAME: &str = "workriver-test.invalid";
/// The product's executable: what the user runs to join.
const PRODUCT: &str = env!("CARGO_BIN_EXE_workriver");

/// The machine that joins, and its way there. It has the machine service, to end it first.
struct Ssh {
    remote: Remote,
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
    fn new(more: &str) -> (Self, Fx) {
        let (remote, fx) = Remote::new();
        let dir = workriver_sidecar::testing::output_dir();
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        node::reserve(listener);
        let mut ssh = Self { remote, dir, port, sshd: None };
        for key in ["host", "user"] {
            let made = Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-C", key, "-f"]).arg(ssh.at(key)).output().unwrap();
            assert!(made.status.success(), "{made:?}");
        }
        let at = |name: &str| ssh.at(name).display().to_string();
        fs::write(ssh.at("sshd_config"), format!("Port {port}\nListenAddress 127.0.0.1\nHostKey {}\nAuthorizedKeysFile {}\nPidFile none\n\
            StrictModes no\nUsePAM no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nPermitUserRC no\n\
            SetEnv HOME={far} ZDOTDIR={far} PATH={far}:/usr/bin:/bin\n", at("host"), at("authorized"), far = at("far"))).unwrap();
        // A session there has nothing of who runs the tests, and its git waits while `hold` is there.
        fs::create_dir(ssh.at("far")).unwrap();
        let git = Command::new("/bin/sh").args(["-c", "command -v git"]).output().unwrap();
        fs::write(ssh.at("far/git-receive-pack"), format!("#!/bin/sh\nif [ -e '{hold}' ]; then echo >> '{}'; while [ -e '{hold}' ]; do sleep 0.05; done; fi\n\
            exec '{}' receive-pack \"$@\"\n", at("held"), String::from_utf8(git.stdout).unwrap().trim(), hold = at("hold"))).unwrap();
        fs::write(ssh.at("config"), format!("Host {NAME}\nHostName 127.0.0.1\nPort {port}\nIdentityFile {}\nIdentitiesOnly yes\nIdentityAgent none\n\
            UserKnownHostsFile {}\nGlobalKnownHostsFile /dev/null\n{more}", at("user"), at("known"))).unwrap();
        fs::create_dir(ssh.at("bin")).unwrap();
        // `effective`: what ssh makes of our arguments over the user's settings. A push's has files of its own.
        fs::write(ssh.at("bin/ssh"), format!("#!/bin/sh\n[ \"$1\" = -N ] || of=-push\n/usr/bin/ssh -G -F '{config}' \"$@\" > '{}'$of 2>/dev/null\n\
            echo $$ >> '{}'$of\nexec /usr/bin/ssh -F '{config}' \"$@\"\n", at("effective"), at("started"), config = at("config"))).unwrap();
        for name in ["bin/ssh", "far/git-receive-pack"] { fs::set_permissions(ssh.at(name), fs::Permissions::from_mode(0o700)).unwrap() }
        ssh.knows(true);
        ssh.lets_in(true);
        ssh.up();
        (ssh, fx)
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
    fn join(&self, s: &Serve) {
        fs::remove_file(self.remote.data.join("workriver.json")).unwrap();
        let out = init(&self.remote.data, NAME, &from_page(&s.data)).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{out:?}");
    }

    /// Where the machine service looks for ssh.
    fn path(&self) -> String {
        format!("{}:{}/tests/entry/__fixtures__/no-ssh:{}", self.at("bin").display(), env!("CARGO_MANIFEST_DIR"), std::env::var("PATH").unwrap())
    }

    fn start(&mut self) {
        let to = |name| fs::OpenOptions::new().create(true).append(true).open(self.at(name)).unwrap();
        let mut machine = Command::new(&self.remote.exe);
        machine.args(["machine", "--data"]).arg(&self.remote.data)
            .env("SHELL", node::login_shell(&self.remote.data, "")).env("PATH", self.path()).env("RUST_LOG", "warn").env("NO_COLOR", "1")
            .stdout(to("machine.out")).stderr(to("machine.log")).process_group(0);
        // As in a terminal, also when these tests run in the background of a script.
        // SAFETY: signal is async-signal-safe.
        unsafe { machine.pre_exec(|| { libc::signal(libc::SIGINT, libc::SIG_DFL); Ok(()) }); }
        self.remote.child = Some(machine.spawn().unwrap());
    }

    fn gone(&self) {
        until("no ssh is left here", || self.left().is_empty());
        until("no connection is left there", || self.serving().len() == 1);
    }

    fn ends_the_first(&self) {
        let by = Instant::now() + Duration::from_secs(90);
        while processes().iter().any(|p| p.0 == self.started()[0]) {
            assert!(Instant::now() < by, "the first ssh is still there");
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// Our ssh, a push's too, and what was started with it, by the paths on their command lines.
    fn left(&self) -> Vec<String> {
        let marks = [self.remote.data.join("link.sock"), self.remote.data.join("pushes"), self.at("config")].map(|p| p.display().to_string());
        processes().into_iter().map(|p| p.2).filter(|command| marks.iter().any(|m| command.contains(m))).collect()
    }
}

impl Drop for Ssh {
    fn drop(&mut self) {
        // While the machine service lives it can start ssh again: it goes before the script does.
        self.remote.cut();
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

/// Before all others: what would reach the ssh of who runs the tests does not.
#[test]
fn over_ssh_a_test_without_its_own_ssh_reaches_none() {
    let (mut ssh, fx) = Ssh::new("");
    let (_fx, s, _) = serve_fx(fx);
    ssh.remote.exe = PRODUCT.into();
    ssh.join(&s);
    fs::remove_file(ssh.at("bin/ssh")).unwrap();
    // Asked first, so that nothing is started if it is not so.
    let next = Command::new("/bin/sh").args(["-c", "command -v ssh"]).env("PATH", ssh.path()).output().unwrap();
    assert_eq!(String::from_utf8(next.stdout).unwrap(), concat!(env!("CARGO_MANIFEST_DIR"), "/tests/entry/__fixtures__/no-ssh/ssh\n"));
    ssh.start();
    until("it fails", || ssh.read("machine.log").contains("cannot open the machine link error=no ssh of the test's own"));
}

#[test]
fn over_ssh_a_machine_works_and_comes_back_by_itself_with_what_it_kept() {
    let (mut ssh, fx) = Ssh::new("");
    let (fx, s, user) = serve_fx(fx);
    ssh.join(&s);
    ssh.start();
    bound(&s);
    until("the terminal says so", || ssh.read("machine.out") == format!("connected to {NAME}\n"));
    // For the command that upgrades it. This machine's own service has no such name.
    let said = ok(get(s.port, "/api/machines", &user))["items"].as_array().unwrap().iter().map(|m| (m["id"] == B, m["ssh"].clone(), m["data"].clone())).collect::<Vec<_>>();
    assert!(said.contains(&(true, json!(NAME), json!(ssh.remote.data))) && said.contains(&(false, Value::Null, json!(s.data))), "{said:?}");
    assert_eq!(fs::metadata(ssh.remote.data.join("link.sock")).unwrap().permissions().mode() & 0o777, 0o600);
    let (i, id) = delegate(&s, &user, fx.w.project.as_str());
    let (pb, token) = ssh.remote.launch(&s, &user, &id, &projects::project_dir(&ssh.remote.data, &fx.w.project));
    let line = super::second::line(pb, &token, &i, fx.w.remote.as_str());
    let add = |title: &str, code| run(&mut agent(pb, &token, &["task", "add", &i, "--line", &line, "--kind", "research", "--title", title, "--text", "search"]), code);
    made(&add("title 1", 0), "task ");
    let output = workriver::store::rusqlite::Connection::open(s.data.join("output.sqlite")).unwrap();
    until("its output arrives", || output.query_row("SELECT count(*) FROM output WHERE agent_id=?1", [&id], |r| r.get::<_, i64>(0)).unwrap() > 0);

    // ssh ends: another one, and the same agent.
    let first = ssh.started();
    signal(first[0], libc::SIGKILL);
    bound(&s);
    assert_eq!(ssh.started().len(), 2);
    assert_eq!(ssh.left().iter().filter(|c| c.starts_with("/usr/bin/ssh")).count(), 1, "{:?}", ssh.left());

    // The network is away for a while.
    ssh.down();
    offline(&s, &user);
    for n in 2..=4 { assert!(add(&format!("title {n}"), 4).contains(&format!("number {}", n + 1))) }
    ssh.up();
    bound(&s);
    let db = workriver::store::rusqlite::Connection::open(ssh.remote.data.join("agents/machine.sqlite")).unwrap();
    until("the kept commands", || db.query_row("SELECT count(*) FROM command WHERE outcome IS NOT NULL", [], |r| r.get::<_, i64>(0)).unwrap() == 5);
    let mut tasks = store(&fx).prepare("SELECT title FROM task WHERE intent_id=?1 ORDER BY rowid").unwrap()
        .query_map([&i], |r| r.get::<_, String>(0)).unwrap().map(Result::unwrap).collect::<Vec<_>>();
    tasks.retain(|t| t.starts_with("title "));
    assert_eq!(tasks, ["title 1", "title 2", "title 3", "title 4"]);
    assert_eq!(agent_row(&s, &user, &id)["generation"], 1);
    assert_eq!(ssh.read("machine.out"), format!("connected to {NAME}\n"), "said once");
}

#[test]
fn over_ssh_a_data_service_that_starts_again_keeps_the_ssh() {
    let (mut ssh, fx) = Ssh::new("");
    let (fx, mut s, user) = serve_fx(fx);
    ssh.join(&s);
    ssh.start();
    bound(&s);
    let (i, id) = delegate(&s, &user, fx.w.project.as_str());
    let (pb, token) = ssh.remote.launch(&s, &user, &id, &projects::project_dir(&ssh.remote.data, &fx.w.project));
    let line = super::second::line(pb, &token, &i, fx.w.remote.as_str());
    let before = ssh.started();
    s.pair.child.kill().unwrap();
    s.pair.child.wait().unwrap();
    // It tries in vain, more than once, with its ssh as it is.
    until("a try", || ssh.read("machine.log").contains("cannot open the machine link"));
    std::thread::sleep(3 * workriver::link::RETRY_FIRST);
    assert!(run(&mut agent(pb, &token, &["task", "add", &i, "--line", &line, "--kind", "research", "--title", "while down", "--text", "search"]), 4).contains("number 2"));
    s.pair.child = Serve::command(&fx.data).stdout(std::process::Stdio::null()).spawn().unwrap();
    let db = workriver::store::rusqlite::Connection::open(ssh.remote.data.join("agents/machine.sqlite")).unwrap();
    until("the kept command", || db.query_row("SELECT outcome IS NOT NULL FROM command WHERE seq=2", [], |r| r.get::<_, bool>(0)).unwrap());
    assert_eq!(ssh.started(), before);
    assert!(processes().iter().any(|p| p.0 == before[0]), "the same ssh runs");
}

#[test]
fn over_ssh_nothing_stays_connected_when_the_service_ends_or_the_machine_is_removed() {
    let (mut ssh, fx) = Ssh::new("ForkAfterAuthentication yes\n");
    let (_fx, s, user) = serve_fx(fx);
    ssh.join(&s);
    // The third is Ctrl-C: the terminal sends it to all that run in it. In the last, ssh hears no TERM.
    for (end, all, deaf) in [(libc::SIGKILL, false, false), (libc::SIGTERM, false, false), (libc::SIGINT, true, false), (libc::SIGKILL, false, true)] {
        ssh.start();
        bound(&s);
        assert!(!ssh.left().is_empty() && ssh.serving().len() > 1, "the control");
        if deaf { signal(*ssh.started().last().unwrap(), libc::SIGSTOP) }
        let pid = ssh.remote.child.as_ref().unwrap().id() as i32;
        // SAFETY: the child of this test, or the group it leads.
        unsafe { libc::kill(if all { -pid } else { pid }, end); }
        ssh.remote.child.take().unwrap().wait().unwrap();
        ssh.gone();
    }
    // Ended before ssh is let in.
    let count = ssh.started().len();
    for pid in ssh.serving() { signal(pid, libc::SIGSTOP) }
    ssh.start();
    until("ssh begins", || ssh.started().len() > count && ssh.left().iter().any(|c| c.starts_with("/usr/bin/ssh")));
    ssh.remote.cut();
    until("no ssh is left here", || ssh.left().is_empty());
    for pid in ssh.serving() { signal(pid, libc::SIGCONT) }

    ssh.start();
    bound(&s);
    let count = ssh.started().len();
    ok(post(s.port, &format!("/api/machines/{B}/remove"), &user, &json!({})));
    ssh.gone();
    assert!(ssh.remote.child.as_mut().unwrap().try_wait().unwrap().is_none(), "what was kept here can still be read");
    // Longer than its first wait before another try.
    std::thread::sleep(3 * workriver::link::RETRY_FIRST);
    assert_eq!(ssh.started().len(), count);
    assert!(ssh.left().is_empty());
}

#[test]
fn over_ssh_a_host_not_seen_before_and_a_key_not_let_in_are_said_once_in_sshs_words() {
    // The user's own settings would take the host's key.
    let (mut ssh, fx) = Ssh::new("StrictHostKeyChecking accept-new\n");
    let (_fx, s, user) = serve_fx(fx);
    ssh.remote.exe = PRODUCT.into();
    ssh.join(&s);
    ssh.knows(false);
    ssh.lets_in(false);
    ssh.start();
    let said = |ssh: &Ssh, why: &str| ssh.read("machine.log").lines().filter(|l| l.contains("cannot open the machine link error=") && l.contains(why)).count();
    let host = "Host key verification failed.";
    let key = "Permission denied (publickey)";
    until("the host is refused, and again", || ssh.started().len() >= 3);
    assert_eq!(said(&ssh, host), 1);
    assert_eq!(ssh.read("known"), "", "no key was taken");
    ssh.knows(true);
    until("the key is refused", || said(&ssh, key) == 1);
    assert!(ok(get(s.port, "/api/machines", &user))["items"].as_array().unwrap().iter().any(|m| m["id"] == B && m["ever_connected"] == false));
    let count = ssh.started().len();
    until("it goes on trying", || ssh.started().len() > count);
    assert_eq!((said(&ssh, host), said(&ssh, key), ssh.read("machine.out").as_str()), (1, 1, ""));
    ssh.lets_in(true);
    bound(&s);
    until("the terminal says so", || ssh.read("machine.out") == format!("connected to {NAME}\n"));
    // After a connection the same reason is news.
    ssh.lets_in(false);
    signal(*ssh.started().last().unwrap(), libc::SIGKILL);
    until("the key is refused again", || said(&ssh, key) == 2);
}

#[test]
fn over_ssh_the_users_own_settings_neither_stop_it_nor_widen_it() {
    let taken = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let own = workriver_sidecar::testing::output_dir();
    let at = |name: &str| own.path().join(name).display().to_string();
    fs::create_dir(at("shared")).unwrap();
    fs::write(at("file"), "the user's").unwrap();
    // As far from ours as each can be.
    let fixed = "BatchMode no\nStrictHostKeyChecking no\nVerifyHostKeyDNS yes\nNoHostAuthenticationForLocalhost yes\nNoHostAuthenticationForProxyCommand yes\n\
        CheckHostIP yes\nUpdateHostKeys yes\nForwardAgent yes\nForwardX11 yes\nGSSAPIDelegateCredentials yes\nAddKeysToAgent yes\nPermitLocalCommand yes\n\
        ForkAfterAuthentication yes\nExitOnForwardFailure yes\nStreamLocalBindUnlink yes\nTunnel yes\n\
        ConnectTimeout 99\nServerAliveInterval 99\nServerAliveCountMax 99\nLogLevel QUIET\n";
    let (mut ssh, fx) = Ssh::new(&format!("IgnoreUnknown NoHostAuthenticationForProxyCommand,OfAnotherSsh\nOfAnotherSsh yes\n{fixed}LocalForward 127.0.0.1:{} 127.0.0.1:1\nLocalForward {} 127.0.0.1:1\n\
        ControlMaster auto\nControlPath {}\nControlPersist 60\nClearAllForwardings yes\nStreamLocalBindMask 0777\nLocalCommand touch '{}'\n", taken.local_addr().unwrap().port(), at("file"), at("shared/connection"), at("ran")));
    let (_fx, s, _) = serve_fx(fx);
    // Without the one that drops their own forwards here; that ours stands shows what we made of it.
    let theirs = Command::new("/usr/bin/ssh").args(["-G", "-N", "-o", "ClearAllForwardings=no", "-F"]).arg(ssh.at("config")).arg(NAME).output().unwrap();
    let theirs = String::from_utf8(theirs.stdout).unwrap();
    let known = ssh.read("known");
    ssh.join(&s);
    ssh.start();
    bound(&s);
    let ours = ssh.read("effective");
    for key in fixed.lines().map(|l| l.split_once(' ').unwrap().0) {
        let of = |all: &str| all.lines().find(|l| l.split(' ').next().unwrap() == key.to_lowercase()).map(str::to_owned);
        // An ssh that does not know this one cannot be told it by the user either.
        if key == "NoHostAuthenticationForProxyCommand" && of(&theirs).is_none() { continue }
        assert!(of(&theirs).is_some() && of(&ours).is_some(), "{key} is a name ssh knows");
        assert_ne!(of(&ours), of(&theirs), "{key}");
    }
    assert_eq!(ssh.started().len(), 1, "one call, and it stayed");
    assert_eq!(fs::metadata(ssh.remote.data.join("link.sock")).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(fs::read_dir(at("shared")).unwrap().count(), 0, "no shared connection was made");
    assert_eq!(fs::read_to_string(at("file")).unwrap(), "the user's");
    assert!(!own.path().join("ran").exists(), "no command of theirs ran");
    assert_eq!(ssh.read("known"), known);
    ssh.remote.cut();
    ssh.gone();
}

/// An intent on the machine that joined, whose repository is cloned there, and what the data service has of it.
struct Code { intent: String, port: u16, token: String, repository: String, clone: PathBuf, copy: PathBuf }

impl Code {
    fn new(ssh: &Ssh, fx: &Fx, s: &Serve, user: &str) -> Self {
        let (intent, lead) = delegate(s, user, fx.w.project.as_str());
        let project = projects::project_dir(&ssh.remote.data, &fx.w.project);
        let (port, token) = ssh.remote.launch(s, user, &lead, &project);
        let clone = project.join("app");
        fs::create_dir_all(&clone).unwrap();
        git(&clone, &["init", "-q", "-b", "main"]);
        commit(&clone, "a.txt", "one", "first");
        git(&clone, &["checkout", "-qb", "feat/x"]);
        let repository = fx.w.remote.to_string();
        let copy = s.data.join(format!("mirror/{repository}.git"));
        Self { intent, port, token, repository, clone, copy }
    }

    /// The change of the list has every line looked at.
    fn line(&self) -> String {
        made(&run(&mut agent(self.port, &self.token, &["line", "add", &self.intent, "--title", "work", "--repository", &self.repository, "--branch", "feat/x", "--base", "main"]), 0), "line ")
    }

    fn commit(&self, text: &str) -> String { commit(&self.clone, "a.txt", text, text) }

    fn has(&self, line: &str) -> Option<String> {
        use workriver_scan::mirror::{Holds, pair};
        match pair(&self.copy, line) { Ok(Holds::Pair(held)) => Some(held.pair.head), _ => None }
    }
}

#[test]
fn over_ssh_a_lines_code_arrives_whatever_the_users_settings_say() {
    let taken = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let own = workriver_sidecar::testing::output_dir();
    let fixed = "BatchMode no\nStrictHostKeyChecking no\nForwardAgent yes\nPermitLocalCommand yes\nForkAfterAuthentication yes\nExitOnForwardFailure yes\n\
        RequestTTY force\nSessionType none\nStdinNull yes\nRemoteCommand echo theirs\n";
    let (mut ssh, fx) = Ssh::new(&format!("{fixed}LocalForward 127.0.0.1:{} 127.0.0.1:1\nControlMaster auto\nControlPath {}\nControlPersist 60\n",
        taken.local_addr().unwrap().port(), own.path().join("connection").display()));
    let (fx, s, user) = serve_fx(fx);
    ssh.join(&s);
    ssh.start();
    bound(&s);
    let code = Code::new(&ssh, &fx, &s, &user);
    let first = code.commit("two");
    let one = code.line();
    // There was no copy: the data service made it.
    until("the code arrives", || code.has(&one).as_ref() == Some(&first));
    let second = code.commit("three");
    let two = code.line();
    until("the new commit arrives", || [&one, &two].iter().all(|l| code.has(l).as_ref() == Some(&second)));
    let ours = ssh.read("effective-push");
    for (key, value) in [("batchmode", "yes"), ("stricthostkeychecking", "true"), ("forwardagent", "no"), ("permitlocalcommand", "no"), ("forkafterauthentication", "no"),
        ("requesttty", "false"), ("sessiontype", "default"), ("stdinnull", "no"), ("clearallforwardings", "yes")] {
        assert!(ours.lines().any(|l| l == format!("{key} {value}")), "{key}: {ours}");
    }
    assert!(!ours.contains("localforward ") && !ours.contains("remotecommand echo"), "{ours}");
    assert_eq!(fs::read_dir(own.path()).unwrap().count(), 0, "no shared connection was made");
    assert_eq!(ssh.started().len(), 1, "a push is no try of the link");
    ssh.remote.cut();
    ssh.gone();
}

/// A copy that went away is brought again after one read. And over ssh each push that fails has
/// the list given anew, by which the same is said again: the page is told of it once.
#[test]
fn over_ssh_a_lost_copy_is_brought_again_and_a_push_that_goes_on_failing_is_told_once() {
    let (mut ssh, fx) = Ssh::new("");
    // For a line that has just ended the list is given again without any read.
    fx.w.n.raw().execute("UPDATE line SET ended_at = '2020-01-01T00:00:00.000Z' WHERE state = 'closed'", []).unwrap();
    let (fx, s, user) = serve_fx(fx);
    ssh.join(&s);
    ssh.start();
    bound(&s);
    let code = Code::new(&ssh, &fx, &s, &user);
    let (head, line) = (code.commit("two"), code.line());
    let read = |what: &str| get(s.port, &format!("/api/lines/{line}/{what}"), &user);
    // Then the machine's last answer is heard, and a list that was still due is given.
    let arrives = || {
        until("the code arrives", || code.has(&line).as_ref() == Some(&head));
        std::thread::sleep(3 * workriver::code::PACE);
    };
    arrives();
    fs::remove_dir_all(&code.copy).unwrap();
    assert_eq!(read("diff").code(), "diff.not_arrived");
    arrives();
    assert_eq!(ok(read("diff"))["to"], json!(head));

    let mut told = Stream::open(s.port, &user).ok().unwrap();
    assert_eq!(told.next().0, "stream");
    let pushes = || ssh.read("started-push").lines().count();
    let before = pushes();
    ssh.lets_in(false);
    code.commit("three");
    to_lead(&s, &user, &code.intent, "go on");
    let mut news = 0;
    // As the third begins, all that the first two brought was said.
    until("three pushes began", || {
        while let Some((_, notice)) = told.try_next() { news += usize::from(notice["kinds"].as_array().unwrap().contains(&json!("code"))) }
        pushes() == before + 3
    });
    assert_eq!(news, 1, "{}", s.log());
    let now = ok(read("code"));
    assert!(now["failed"]["detail"].as_str().unwrap().contains("Permission denied"), "{now}");
}

#[test]
fn over_ssh_why_a_push_ended_is_said_by_this_systems_ssh_and_git() {
    use workriver_scan::mirror::{Definition, Far, Format, Pushed, Reason, Seen, look, make};
    let (ssh, _fx) = Ssh::new("");
    let (place, id) = (ssh.at("place"), workriver::ids::RepositoryId::new());
    fs::create_dir(&place).unwrap();
    git(&place, &["init", "-q", "-b", "main"]);
    commit(&place, "a.txt", "one", "first");
    make(&ssh.at(""), id.as_str(), Format::Sha1).unwrap();
    let Seen::Pair(pair) = look(&place, &[Definition { branch: "main".into(), base: "main".into() }]).unwrap().lines.remove(0) else { panic!("no branch") };
    let far = Far::new(NAME.into(), format!("'{}' -o BatchMode=yes", ssh.at("bin/ssh").display())).unwrap();
    let push = |mirror: &str| far.push(&ssh.at("own.git"), &place, &ssh.at(mirror), LineId::new().as_str(), &pair, None, Duration::from_secs(60));
    let (there, said) = (format!("{id}.git"), |end| match end { Pushed::Unknown(Reason::Other { detail }) => detail, other => panic!("{other:?}") });
    assert!(matches!(push(&there), Pushed::Done { .. }), "the control");
    assert_eq!(push("none.git"), Pushed::Failed(Reason::NoMirror));
    fs::write(ssh.at("far/git-receive-pack"), "#!/bin/sh\necho 'not on this computer' >&2; exit 127\n").unwrap();
    assert_eq!(said(push(&there)), "not on this computer");
    ssh.lets_in(false);
    assert!(said(push(&there)).contains("Permission denied"));
    ssh.knows(false);
    assert_eq!(said(push(&there)), "Host key verification failed.");
}

#[test]
fn over_ssh_a_push_outlasts_a_cut_and_not_the_service_nor_the_machines_removal() {
    let (mut ssh, fx) = Ssh::new("");
    let (fx, mut s, user) = serve_fx(fx);
    ssh.join(&s);
    ssh.start();
    bound(&s);
    let code = Code::new(&ssh, &fx, &s, &user);
    // One more push came to the other side and waits there.
    let held = |ssh: &Ssh, before: usize| until("a push is under way", || ssh.read("held").lines().count() > before);
    fs::write(ssh.at("hold"), "").unwrap();
    let (first, one) = (code.commit("two"), code.line());
    held(&ssh, 0);
    // As long as it takes, commands are answered and output arrives.
    let output = workriver::store::rusqlite::Connection::open(s.data.join("output.sqlite")).unwrap();
    let rows = || output.query_row("SELECT count(*) FROM output", [], |r| r.get::<_, i64>(0)).unwrap();
    let before = rows();
    made(&run(&mut agent(code.port, &code.token, &["task", "add", &code.intent, "--line", &one, "--kind", "research", "--title", "t", "--text", "search"]), 0), "task ");
    to_lead(&s, &user, &code.intent, "go on");
    until("output arrives", || rows() > before);
    assert_eq!(code.has(&one), None);
    // Cut off, and it arrives.
    drop(s);
    fs::remove_file(ssh.at("hold")).unwrap();
    until("the push under way ends", || code.has(&one).as_ref() == Some(&first));
    // Serve waits for its own machine to be the first that is bound.
    let b = ssh.remote.child.as_ref().unwrap().id();
    signal(b, libc::SIGSTOP);
    s = Serve::with_log(&fx.data, &[], None).unwrap();
    signal(b, libc::SIGCONT);
    let user = session(&s);
    bound(&s);
    fs::write(ssh.at("hold"), "").unwrap();
    let (second, two) = (code.commit("three"), code.line());
    held(&ssh, 1);
    let again = |ssh: &mut Ssh, end| {
        let before = ssh.read("held").lines().count();
        signal(ssh.remote.child.as_ref().unwrap().id(), end);
        ssh.remote.child.take().unwrap().wait().unwrap();
        ssh.gone();
        ssh.start();
        held(ssh, before);
    };
    for end in [libc::SIGKILL, libc::SIGTERM] {
        assert!(ssh.serving().len() > 3, "the control: the link's and the push's");
        again(&mut ssh, end);
        assert_eq!(code.has(&two), None);
    }
    fs::remove_file(ssh.at("hold")).unwrap();
    until("what was not pushed arrives after all", || code.has(&two).as_ref() == Some(&second));
    fs::write(ssh.at("hold"), "").unwrap();
    code.commit("four");
    again(&mut ssh, libc::SIGTERM);
    ok(post(s.port, &format!("/api/machines/{B}/remove"), &user, &json!({})));
    ssh.gone();
    assert!(ssh.remote.child.as_mut().unwrap().try_wait().unwrap().is_none(), "what was kept here can still be read");
}

/// About a minute: ssh finds by itself that nothing answers.
#[test]
fn over_ssh_a_network_that_answers_nothing_ends_and_comes_back() {
    let (mut ssh, fx) = Ssh::new("");
    let (_fx, s, user) = serve_fx(fx);
    ssh.join(&s);
    ssh.start();
    bound(&s);
    let frozen = ssh.serving();
    for pid in &frozen { signal(*pid, libc::SIGSTOP) }
    ssh.ends_the_first();
    offline(&s, &user);
    for pid in &frozen { signal(*pid, libc::SIGCONT) }
    bound(&s);
    assert!(ssh.started().len() > 1);
}

/// About a minute: the link is silent, then its next opening, and only then is ssh to blame.
#[test]
fn over_ssh_an_ssh_that_hangs_here_is_ended_and_another_started() {
    let (mut ssh, fx) = Ssh::new("");
    let (_fx, s, _) = serve_fx(fx);
    ssh.join(&s);
    ssh.start();
    bound(&s);
    signal(ssh.started()[0], libc::SIGSTOP);
    ssh.ends_the_first();
    bound(&s);
    assert_eq!(ssh.started().len(), 2);
}

/// Half a minute: an ssh that runs on without the forward is not kept so.
#[test]
fn over_ssh_a_forward_that_cannot_be_made_is_said_and_made_later() {
    let (mut ssh, fx) = Ssh::new("");
    let (_fx, s, _) = serve_fx(fx);
    ssh.remote.exe = PRODUCT.into();
    ssh.join(&s);
    // What is at the place and is no socket is not ours: it stays, and no ssh is started.
    let place = ssh.remote.data.join("link.sock");
    fs::write(&place, "the user's").unwrap();
    let script = ssh.read("bin/ssh");
    fs::write(ssh.at("bin/ssh"), format!("#!/bin/sh\necho $$ >> '{}'\nprintf '%s\\a' {} \"$1\" >&2\nprintf '\\n\\n' >&2\nexec sleep 100\n", ssh.at("started").display(), "x".repeat(5000))).unwrap();
    ssh.start();
    until("it is said", || ssh.read("machine.log").contains(&format!("cannot open the machine link error={} is no socket", place.display())));
    assert_eq!((fs::read_to_string(&place).unwrap().as_str(), ssh.started().len()), ("the user's", 0));
    fs::remove_file(&place).unwrap();
    let by = Instant::now() + Duration::from_secs(60);
    while !ssh.read("machine.log").contains("error=xxx") {
        assert!(Instant::now() < by, "nothing is said");
        std::thread::sleep(Duration::from_millis(200));
    }
    ssh.ends_the_first();
    let longest = ssh.read("machine.log").lines().map(str::len).max().unwrap();
    assert!(longest < 1000 && !ssh.read("machine.log").contains('\u{7}'), "{longest}");
    fs::write(ssh.at("bin/ssh"), script).unwrap();
    signal(*ssh.started().last().unwrap(), libc::SIGKILL);
    bound(&s);
}
