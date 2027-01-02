//! Internal controls on the separate release build (tests/product.sh).
use super::*;

fn command(home: &Path) -> Command {
    let binary = PathBuf::from(std::env::var_os("WORKRIVER_PRODUCT").expect("run tests/product.sh"));
    assert!(binary.is_absolute());
    let mut cmd = Command::new(binary);
    cmd.env_clear().env("HOME", home).env("TMPDIR", home).env("PATH", "/usr/bin:/bin")
        .env("SHELL", node::login_shell(home, r#"cat "$HOME/data/lock" > "$HOME/at-login""#)).current_dir(home);
    cmd
}

#[test]
#[ignore = "tests/product.sh runs the isolated release build"]
fn the_agent_commands_and_the_two_services_are_public_and_host_needs_its_lock() {
    let tmp = TempDir::new().unwrap();
    let run = |args: &[&str], status| {
        let out = command(tmp.path()).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(status), "{args:?}: {out:?}");
        String::from_utf8(if status == 0 { out.stdout } else { out.stderr }).unwrap()
    };
    let help = run(&["--help"], 0);
    let commands: Vec<_> = help.split_once("Commands:").unwrap().1.lines()
        .take_while(|line| !line.starts_with("Options:")).filter_map(|line| line.split_whitespace().next()).collect();
    assert_eq!(commands, ["brief", "guide", "chat", "todo", "intent", "rules", "schedule", "task", "output", "line", "agent", "finding", "commit", "merge", "team", "kept", "account", "init", "serve", "machine"]);
    let init = run(&["init", "--help"], 0);
    for option in ["--data", "--name", "--page-port", "47820"] { assert!(init.contains(option), "{init}"); }
    assert!(run(&["kept"], 2).contains("this command is for an agent workriver started"));
    for arg in ["seed", "--fake-harness", "open", "status"] {
        assert!(run(&[arg], 2).contains(arg));
    }
    for role in ["serve", "machine"] {
        assert!(run(&[role], 2).contains("--data"));
        let parent = tmp.path().canonicalize().unwrap().join(role);
        for missing in [parent.join("missing"), parent.clone()] {
            let why = run(&[role, "--data", missing.to_str().unwrap()], 1);
            assert!(!parent.exists(), "{why}");
            assert_eq!(why.trim(), format!("the data directory {} does not exist; run `workriver init --data DIR --name NAME` once", missing.display()));
        }
        for arg in ["--harness", "--seed-older", "--port"] {
            assert!(run(&[role, "--data", ".", arg, "1"], 2).contains(arg));
        }
    }
    // The installer goes by the exit status (packaging/install.sh); a question makes nothing.
    let (nowhere, data) = (tmp.path().join("nowhere"), tmp.path().join("nowhere/data"));
    let data = data.to_str().unwrap();
    assert!(run(&["check-data", "--data", data], 0).contains("is not there yet"));
    assert!(run(&["check-data", "--data", data, "--stopped"], 1).contains("is not there"));
    assert!(run(&["check-data"], 2).contains("--data") && !nowhere.exists());
    assert!(run(&["host", "."], 2).contains("--lock-fd"));
    assert!(run(&["host", "--lock-fd", "999999", "."], 75).contains("no descriptor"));
    std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(tmp.path().join("lock"), "unchanged").unwrap();
    assert!(run(&["host", "--lock-fd", "0", "."], 75).contains("descriptor 0 is not"));
    assert_eq!(std::fs::read(tmp.path().join("lock")).unwrap(), b"unchanged");
}

use std::fs;
use std::process::{Child, Stdio};
use workriver::{access, agents, store::{Sqlite, rusqlite::Connection as Db}};
use workriver_sidecar::{host::lock::Holder, launch::{HarnessFile, Launch}};
use workriver::settings;
use std::os::unix::fs::{DirBuilderExt, symlink};

fn init(root: &Path, data: &Path, name: &str, port: u16) -> Command {
    let mut cmd = command(root);
    cmd.args(["init", "--data"]).arg(data).args(["--name", name, "--page-port"]).arg(port.to_string());
    cmd
}

fn initialize(data: &Path, port: u16) -> String {
    let out = init(data.parent().unwrap(), data, "case-host", port).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let real = data.canonicalize().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(),
        format!("{}/workriver.json\nnext: workriver serve --data '{}'\n", real.display(), data.display()));
    let file = settings::for_serve(&real, data).unwrap();
    assert_eq!(file.machine_name, "case-host");
    assert_eq!(file.page_port, port);
    assert_eq!(file.socket, data.join("api.sock"));
    assert_eq!(&file.machine_id.as_str()[14..15], "7");
    file.machine_id.to_string()
}

fn list(dir: &Path) -> BTreeSet<std::ffi::OsString> {
    fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name()).collect()
}

fn refused(cmd: &mut Command) -> String {
    let out = cmd.output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stdout.is_empty());
    String::from_utf8(out.stderr).unwrap()
}

#[test]
#[ignore = "tests/product.sh runs the isolated release build"]
fn init_writes_only_private_settings() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("new data");
    initialize(&data, 0);
    assert_eq!(list(&data), BTreeSet::from(["workriver.json".into()]));
    assert_eq!(fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(fs::metadata(data.join(settings::FILE)).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
#[ignore = "tests/product.sh runs the isolated release build"]
fn init_prints_a_literal_shell_argument() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let data = root.join("desk!! '\"$HOME`pwd`\\");
    let out = init(root, &data, "desk", 0).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    let next = text.lines().nth(1).unwrap().strip_prefix("next: workriver serve --data ").unwrap();
    let mut shell = Command::new("/bin/bash").env_clear().env("HOME", root).current_dir(root)
        .args(["--norc", "--noprofile", "-i"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    writeln!(shell.stdin.take().unwrap(), "echo first\nprintf %s {next}").unwrap();
    let arg = shell.wait_with_output().unwrap();
    assert!(arg.status.success());
    assert_eq!(arg.stdout.strip_prefix(b"first\n").unwrap(), data.as_os_str().as_bytes());
}

#[test]
#[ignore = "tests/product.sh runs the isolated release build"]
fn init_refuses_unsafe_or_existing_target() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let data = root.join("data");
    let link = root.join("link");
    fs::DirBuilder::new().mode(0o700).create(&data).unwrap();
    symlink(&data, &link).unwrap();
    let before = list(&data);
    for path in [link.join(""), data.clone()] {
        if path == data { fs::set_permissions(&data, fs::Permissions::from_mode(0o755)).unwrap(); }
        let why = refused(&mut init(root, &path, "desk", 0));
        assert!(why.contains("must be a directory of this account that only it may enter"), "{why}");
        assert_eq!(list(&data), before);
        assert_eq!(fs::read_link(&link).unwrap(), data);
    }
    assert_eq!(fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o755);
    let missing = root.join("missing/data");
    assert_eq!(refused(&mut init(root, &missing, "desk", 0)),
        format!("the parent {} of the data directory must exist\n", missing.parent().unwrap().display()));
    assert!(!missing.parent().unwrap().exists());
}

#[test]
#[ignore = "tests/product.sh runs the isolated release build"]
fn init_twice_keeps_the_first_file() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    initialize(&data, 0);
    let before = list(&data);
    let file = data.canonicalize().unwrap().join(settings::FILE);
    let bytes = fs::read(&file).unwrap();
    let why = refused(&mut init(tmp.path(), &data, "other", 0));
    assert_eq!(why, format!("{} exists: start `workriver serve --data DIR`\n", file.display()));
    assert_eq!(list(&data), before);
    assert_eq!(fs::read(file).unwrap(), bytes);
}

#[test]
#[ignore = "tests/product.sh runs the isolated release build"]
fn init_validates_settings_before_publication() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("hidden\nline")).unwrap();
    symlink("hidden\nline", root.join("alias")).unwrap();
    for (dir, name, why) in [("data", "  ", "machine_name"), (&"d".repeat(110), "desk", "socket"),
        ("large", &"n".repeat(65536), "65536"), ("two\nlines", "desk", "control character"),
        ("alias/data", "desk", "control character")] {
        let data = root.join(dir);
        assert!(refused(&mut init(root, &data, name, 0)).contains(why));
        assert!(!data.exists(), "{}", data.display());
    }
}

#[test]
#[ignore = "tests/product.sh runs the isolated release build"]
fn two_inits_publish_once() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    let children = ["one", "two"].map(|name| init(tmp.path(), &data, name, 0)
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap());
    let mut results = children.map(|c| c.wait_with_output().unwrap());
    let name = if results[0].status.success() { "one" } else { results.swap(0, 1); "two" };
    assert!(results[0].status.success(), "{results:?}");
    assert_eq!(results[1].status.code(), Some(1));
    assert!(String::from_utf8_lossy(&results[1].stderr).contains("workriver.json exists: start"));
    assert_eq!(settings::read(&data).unwrap().machine_name, name);
    assert_eq!(list(&data), BTreeSet::from(["workriver.json".into()]));
}

struct Services {
    data: PathBuf,
    serve: Option<Child>,
    machine: Option<Child>,
    port: u16,
}

impl Services {
    fn new(data: &Path) -> Self {
        Self { data: data.to_owned(), port: 0, serve: None, machine: None }
    }

    fn start_both(&mut self, machine: &str) {
        self.start("serve");
        self.start("machine");
        let c = Db::open_with_flags(self.data.join("workriver.sqlite"), workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        while !c.query_row("SELECT service_start IS NOT NULL FROM machine WHERE id=?1 AND name='case-host'", [machine], |r| r.get::<_, bool>(0)).unwrap() {
            self.check();
            std::thread::yield_now();
        }
    }

    fn account(&self) {
        let mut setup = command(self.data.parent().unwrap());
        setup.args(["account", "password", "case", "--data"]).arg(&self.data);
        let line = format!("{}\n", account::PASSWORD);
        assert!(account::terminal(setup, &[&line, &line]).status.success());
    }

    fn start(&mut self, role: &str) {
        let mut cmd = command(self.data.parent().unwrap());
        cmd.arg(role).arg("--data").arg(&self.data)
            .env("WORKRIVER_SIDECAR_FAIL", "start:output").env("WORKRIVER_UNRELATED", "test");
        if role == "serve" {
            let child = self.serve.insert(cmd.stdout(Stdio::piped()).spawn().unwrap());
            let stdout = child.stdout.take().unwrap();
            let ready = std::io::BufReader::new(stdout).lines().next().expect("serve exited").unwrap();
            self.port = ready.strip_prefix("serving on 127.0.0.1:").unwrap().parse().unwrap();
            assert!(!matches!(self.port, 0 | 47820));
            assert_eq!(request(self.port, "GET", "/", &[], None).status, 200);
        } else {
            self.machine = Some(cmd.spawn().unwrap());
        }
    }

    fn check(&mut self) {
        for child in [&mut self.serve, &mut self.machine].into_iter().flatten() {
            assert_eq!(child.try_wait().unwrap(), None, "service exited");
        }
    }

    fn stop(child: &mut Option<Child>) {
        if let Some(mut c) = child.take() {
            // A Child that has not been waited on still owns its pid.
            let _ = c.kill();
            c.wait().unwrap();
        }
    }

    fn idle(&mut self, user: &str, project: &str, role: &str, generation: u32) -> String {
        let url = format!("/api/agents?project={project}&state=live");
        let by = Instant::now() + agents::sidecars::Bounds::default().launch + Duration::from_secs(3);
        loop {
            self.check();
            let reply = ok(get(self.port, &url, user));
            let rows = reply["items"].as_array().unwrap();
            for row in rows {
                assert!(row["start_error"].is_null(), "{}: {}", row["role"], row["start_error"]);
            }
            if let Some(row) = rows.iter().find(|r| r["role"] == role) {
                let g = row["generation"].as_u64().unwrap();
                assert!(g <= u64::from(generation), "{role} started again");
                if g == u64::from(generation) && row["state"] == "idle" {
                    return row["id"].as_str().unwrap().into();
                }
            }
            assert!(Instant::now() < by, "{role} did not become idle: {reply}");
            std::thread::yield_now();
        }
    }

    fn processes(&self, id: &str, generation: u32) -> [ListedProcess; 2] {
        let dir = self.data.join("agents").join(id);
        let sidecar = Holder::read(&dir.join("lock")).unwrap();
        let harness = HarnessFile::read(&dir).unwrap();
        assert_eq!(sidecar.generation, Some(generation));
        assert_eq!(harness.generation, generation);
        let pair = [ListedProcess { hold: System.hold(sidecar.pid).unwrap(), start: sidecar.start },
            ListedProcess { hold: System.hold(harness.pid.unwrap()).unwrap(), start: harness.start.unwrap() }];
        assert!(pair.iter().all(|p| p.running().unwrap()));
        pair
    }
}

impl Drop for Services {
    fn drop(&mut self) {
        Self::stop(&mut self.serve);
        Self::stop(&mut self.machine);
        let by = Instant::now() + workriver_sidecar::host::CLOSE_ALL + Duration::from_secs(3);
        // After fork the lock can be held before its new holder is written.
        // A signal to that sidecar ends its own harness (sidecar.md 2.5).
        let mut sent = BTreeSet::new();
        loop {
            let left = node::procs::left(&self.data).unwrap();
            if left.is_empty() { return }
            for entry in fs::read_dir(self.data.join("agents")).unwrap() {
                let dir = entry.unwrap().path();
                if !node::procs::instance(&dir) { continue }
                let Ok(who) = Holder::read(&dir.join("lock")) else { continue };
                if !sent.contains(&(who.pid, who.start)) && let Ok(hold) = System.hold(who.pid) {
                    let sidecar = ListedProcess { hold, start: who.start };
                    if sidecar.signal(libc::SIGTERM).unwrap_or(false) { sent.insert((who.pid, who.start)); }
                }
            }
            if Instant::now() >= by {
                if std::thread::panicking() { eprintln!("cleanup: {left:?}"); return }
                panic!("cleanup: {left:?}");
            }
            std::thread::yield_now();
        }
    }
}

#[test]
#[ignore = "tests/product.sh runs the isolated release build"]
fn init_through_a_linked_parent() {
    let tmp = TempDir::new().unwrap();
    let link = tmp.path().join("alias");
    fs::create_dir(tmp.path().join("real")).unwrap();
    symlink("real", &link).unwrap();
    let data = link.join("data");
    let machine = initialize(&data, 0);
    let mut s = Services::new(&data);
    s.start_both(&machine);
    s.account();
    s.check();
}

#[test]
#[ignore = "tests/product.sh runs the isolated release build"]
fn serve_names_the_spelling_used_by_init() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let link = root.join("alias");
    symlink(root, &link).unwrap();
    let data = link.join("desk's data");
    assert!(init(root, &data, "desk", 0).output().unwrap().status.success());
    let real = data.canonicalize().unwrap();
    let why = refused(command(root).args(["serve", "--data"]).arg(&real));
    assert!(why.contains(data.join("api.sock").to_str().unwrap()), "{why}");
    assert!(why.contains(&format!("workriver serve --data '{}/desk'\\''s data'", link.display())), "{why}");
    assert_eq!(list(&real), BTreeSet::from(["workriver.json".into(), "serve.lock".into()]));
}

#[test]
#[ignore = "tests/product.sh runs the isolated release build"]
fn init_after_a_premature_start() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    fs::DirBuilder::new().mode(0o700).create(&data).unwrap();
    for role in ["serve", "machine"] {
        let why = refused(command(tmp.path()).args([role, "--data"]).arg(&data));
        assert!(why.ends_with("file not found; run `workriver init --data DIR --name NAME` once\n"), "{why}");
    }
    let mut expected = list(&data);
    expected.insert(settings::FILE.into());
    initialize(&data, 0);
    assert_eq!(list(&data), expected);
    Services::new(&data).start("serve");
}

#[test]
#[ignore = "tests/product.sh runs the isolated release build"]
fn busy_page_port_keeps_identity() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    assert_ne!(port, 47820);
    let machine = initialize(&data, port);
    let why = refused(command(tmp.path()).args(["serve", "--data"]).arg(&data));
    assert!(why.contains(&format!("127.0.0.1:{port} cannot be listened on")), "{why}");
    node::reserve(listener);
    let mut s = Services::new(&data);
    s.start("serve");
    assert_eq!(s.port, port);
    assert_eq!(settings::read(&data).unwrap().machine_id.as_str(), machine);
}

/// The internal restart control uses the real release executable throughout.
/// This is separate from the password and browser case in product-path.md.
#[test]
#[ignore = "tests/product.sh runs the isolated release build"]
fn the_release_starts_three_agents_and_replaces_them_once_on_machine_restart() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let data = root.join("data");
    let machine = initialize(&data, 0);
    let original = fs::read(data.join(settings::FILE)).unwrap();
    let mut s = Services::new(&data);
    s.start_both(&machine);
    let store = data.join("workriver.sqlite");
    assert_eq!(fs::read(root.join("at-login")).unwrap(), fs::read(data.join("lock")).unwrap(),
        "the login shell ran before its parent recorded its identity");
    assert_eq!(fs::read(data.join("workriver.json")).unwrap(), original);
    for (role, service) in [("serve", "data"), ("machine", "machine")] {
        let second = command(root).args([role, "--data"]).arg(&data).output().unwrap();
        assert_eq!(second.status.code(), Some(1));
        assert_eq!(String::from_utf8(second.stderr).unwrap().trim(),
            format!("the {service} service already runs on {}", data.canonicalize().unwrap().display()));
        s.check();
    }
    Services::stop(&mut s.serve);

    // The internal restart control supplies the program record.
    // No development entry runs here.
    let db = || Sqlite::open(&store, &workriver::store::schema()).unwrap();
    let me = node::mid(&machine);
    let program = root.join("claude");
    let node = std::env::var("PRODUCT_NODE").unwrap();
    fs::write(&program, format!("#!{node}\n{}", include_str!("__fixtures__/claude.cjs"))).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    {
        let b = db();
        agents::record_harnesses(&b, &me, &[agents::Detected { harness: "claude".into(), path: program.display().to_string(),
            version: Some("2.1.340".into()), models: None }]).unwrap();
    }
    fs::write(data.join("end"), "").unwrap();
    s.start("serve");
    s.account();
    let login = ok(request(s.port, "POST", "/api/sign-in", &[], Some(&account::body())));
    let user = login["token"].as_str().unwrap();
    let model = json!({"harness":"claude"});
    let made = ok(post(s.port, "/api/projects", user, &json!({"title":"notes", "manager":model, "lead":model})));
    let p = made["project"]["id"].as_str().unwrap();
    let manager = s.idle(user, p, "manager", 1);
    let intent = ok(post(s.port, &format!("/api/projects/{p}/intents"), user, &json!({"title":"second line", "goal":"write it"})));
    let i = intent["intent"]["id"].as_str().unwrap();
    ok(post(s.port, &format!("/api/intents/{i}/delegate"), user, &json!({"machine":machine})));
    let lead = s.idle(user, p, "teamlead", 1);

    // T14's command transport is L3. Prepare only its claim while
    // serve is stopped. The same machine keeps both running agents.
    Services::stop(&mut s.serve);
    let custom = root.join("worker");
    fs::create_dir(&custom).unwrap();
    let worker = {
        let b = db();
        let row = access::rows().iter().find(|r| r.id == "T14").unwrap();
        let new = workriver::work::NewWorker { name: "one".into(), harness: "claude".into(), model: None,
            dir: Some(custom.display().to_string()) };
        b.write(|u| agents::claim_worker(&b, u, &me, row, &ProjectId::parse(p).unwrap(),
            &IntentId::parse(i).unwrap(), &new, &AgentId::parse(&lead).unwrap(), None)).unwrap().to_string()
    };
    s.start("serve");
    assert_eq!(s.idle(user, p, "worker", 1), worker);
    let agents = [("manager", manager, data.join("projects").join(p)), ("teamlead", lead, data.join("repos").join(p)), ("worker", worker, custom)];
    let old: Vec<_> = agents.iter().flat_map(|(_, id, _)| s.processes(id, 1)).collect();
    Services::stop(&mut s.machine);
    s.start("machine");
    for (role, id, _) in &agents {
        assert_eq!(&s.idle(user, p, role, 2), id);
        s.processes(id, 2);
    }
    let by = Instant::now() + workriver_sidecar::host::CLOSE_ALL + Duration::from_secs(3);
    while old.iter().any(|p| p.running().unwrap()) {
        s.check();
        assert!(Instant::now() < by, "an earlier sidecar or harness survived");
        std::thread::yield_now();
    }
    let starts: Vec<Value> = fs::read_to_string(root.join("starts")).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(starts.len(), 6);
    for (role, id, cwd) in agents {
        let file = Launch::read(&data.join("agents").join(&id)).unwrap();
        let tag = agents::sidecars::read_tag(&data).unwrap().unwrap();
        assert_eq!(file.marker, format!("{id}/2/{tag}"));
        assert_eq!(file.daemon, format!("ws://127.0.0.1:{}/api/sidecar", file.port));
        assert_ne!(file.port, s.port);
        for g in [1, 2] {
            let start = starts.iter().find(|r| r["agent"] == id && r["generation"] == g).unwrap();
            assert_eq!(start["cwd"], json!(cwd.canonicalize().unwrap()), "{role} {g}");
            assert_eq!(start["home"], json!(data.canonicalize().unwrap()));
            assert_ne!(start["port"], s.port);
            if g == 2 { assert_eq!(start["port"], file.port); }
        }
    }
}
