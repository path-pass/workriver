//! W33 goes from a user to the machine process and back. Only X13 writes.
use super::*;
use std::fs;

fn program(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

fn start(root: &Path) -> Serve {
    let data = root.join("data");
    node::here(&data, &data, 0);
    let shell = node::login_shell(root, &format!("export PATH='{}'", root.display()));
    Serve::with(&data, &[("SHELL", shell.to_str().unwrap()), ("WORKRIVER_TEST", "forbidden")]).unwrap()
}

fn route() -> String { format!("/api/machines/{A}/harnesses") }

fn fifo(path: &Path) -> fs::File {
    assert!(Command::new("mkfifo").arg(path).status().unwrap().success());
    fs::OpenOptions::new().read(true).write(true).open(path).unwrap()
}

fn forked(wait: bool) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    // Open both ends in the program before it forks. Even a child first
    // scheduled after the answer inherits the read end and can report.
    let release = fifo(&root.join("hold"));
    let writer = fifo(&root.join("report"));
    let mut report = fs::File::open(root.join("report")).unwrap();
    program(&root.join("claude"), &format!(r#"
exec 3>"$PATH/report" 4<"$PATH/hold"
(read line <&4; echo survived >&3) &
echo "$$ $!" > "$PATH/pids"
echo '2.1.340 (Claude Code)'
{}
"#, if wait { "wait" } else { "" }));
    let s = start(root);
    let result = ok(post(s.port, &route(), &session(&s), &json!({"programs":[{"harness":"claude"}]})));
    let pids = fs::read_to_string(root.join("pids")).unwrap();
    let [parent, child]: [u32; 2] = pids.split_whitespace().map(|p| p.parse().unwrap()).collect::<Vec<_>>().try_into().unwrap();
    // The machine waits for the program. Its group kill stops the child
    // from doing any more work before the kernel necessarily shows an exit.
    assert!(System.row(parent).unwrap().is_none_or(|r| r.exited), "program {parent} still running at {result}");
    drop(release);
    drop(writer);
    let mut byte = [0];
    assert_eq!(report.read(&mut byte).unwrap(), 0, "child {child} survived at {result}");
    if wait { assert_eq!(result["programs"][0]["reason"], "timeout") }
    else { assert_eq!(result["programs"][0]["version"], "2.1.340") }
}

#[test]
fn w33_forked_child_holding_stdout_does_not_delay_the_version() { forked(false) }

#[test]
fn w33_forked_child_and_program_end_at_the_bound() { forked(true) }

// Block until the program reports in. An HTTP answer or disconnect
// before that point must fail the test even if no program was started.
fn checking(root: &Path, port: u16, token: &str, body: Value) -> (TcpStream, fs::File) {
    use std::os::fd::AsRawFd;
    let path = root.join("entered");
    let _writer = fifo(&path);
    let mut pipe = fs::File::open(path).unwrap();
    let reply = send_request(port, "POST", &route(), &[("Authorization", &format!("Bearer {token}"))], Some(&body.to_string()));
    let input = |fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    let mut fds = [input(pipe.as_raw_fd()), input(reply.as_raw_fd())];
    let timeout = reply.read_timeout().unwrap().unwrap().as_millis().try_into().unwrap();
    // SAFETY: both descriptors and both poll entries live through the call.
    let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) };
    assert!(n >= 0, "{}", std::io::Error::last_os_error());
    assert_eq!(fds[1].revents, 0, "answered before the program's marker");
    assert_eq!(fds[0].revents, libc::POLLIN, "no program marker");
    pipe.read_exact(&mut [0]).unwrap();
    (reply, pipe)
}

fn changes_group(root: &Path) -> fs::File {
    assert!(Path::new("/usr/bin/perl").is_file(), "these tests need /usr/bin/perl");
    let file = root.join("claude");
    fs::write(&file, r#"#!/usr/bin/perl
setpgrp(0, getpgrp(getppid())) or die;
open(my $hold, '<', "$ENV{PATH}/hold") or die;
open(my $pid, '>', "$ENV{PATH}/pid") or die;
print $pid "$$";
close $pid;
open(my $entered, '>', "$ENV{PATH}/entered") or die;
syswrite($entered, "x") or die;
<$hold>;
"#).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
    fifo(&root.join("hold"))
}

#[test]
fn w33_a_program_that_changes_groups_times_out_without_losing_the_next_version() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let _release = changes_group(root);
    program(&root.join("codex"), "echo 'codex-cli 0.174.0'");
    let s = start(root);
    let a = post(s.port, &route(), &session(&s), &json!({"programs":[{"harness":"claude"},{"harness":"codex"}]}));
    let pid = fs::read_to_string(root.join("pid")).unwrap().parse().unwrap();
    assert!(System.row(pid).unwrap().is_none_or(|r| r.exited), "{pid} still running at {} {}", a.status, a.body);
    let result = ok(a);
    assert_eq!(result["programs"][0]["reason"], "timeout");
    assert_eq!(result["programs"][1]["version"], "0.174.0");
}

#[test]
fn w33_a_program_that_changes_groups_ends_within_the_bound_even_offline() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let _release = changes_group(root);
    let mut s = start(root);
    let (_reply, mut pipe) = checking(root, s.port, &session(&s), json!({"programs":[{"harness":"claude"}]}));
    let pid = fs::read_to_string(root.join("pid")).unwrap().parse().unwrap();
    assert!(!System.row(pid).unwrap().unwrap().exited);
    s.pair.child.kill().unwrap();
    s.pair.child.wait().unwrap();
    // Either cancellation or the program's own timeout can end it. It
    // keeps the writer until it dies, blocked on the hold pipe.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let _ = tx.send(pipe.read(&mut [0])); });
    let bound = Duration::from_secs(5) + Duration::from_secs(2);
    let end = rx.recv_timeout(bound).unwrap_or_else(|e| panic!("program {pid} still running past the bound: {e}"));
    assert_eq!(end.unwrap(), 0, "program {pid} still writing");
    assert!(s.pair.machine.as_mut().unwrap().try_wait().unwrap().is_none());
}

#[test]
fn w33_an_unknown_machine_is_refused_before_lookup() {
    let tmp = TempDir::new().unwrap();
    let s = start(tmp.path());
    let a = post(s.port, &format!("/api/machines/{B}/harnesses"), &session(&s), &json!({"programs":[{"harness":"claude"}]}));
    assert_eq!(a.status, 422);
    assert_eq!(a.code(), "projects.machine_not_registered");
}

fn during_confirmation(sign_out: bool) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let mut release = fifo(&root.join("release"));
    let s = start(root);
    let page = session(&s);
    let claude = root.join("claude");
    program(&claude, "echo 2.1.340");
    let first = ok(post(s.port, &route(), &page, &json!({"programs":[{"harness":"claude"}]})));
    assert_eq!(first["programs"][0]["version"], "2.1.340");
    program(&claude, r#"
exec 3<"$PATH/release"
printf x > "$PATH/entered"
read line <&3 || exit 1
echo 2.1.340
"#);
    let port = s.port;
    let user = session(&s);
    let (mut second, _) = checking(root, port, &page, json!({"confirm":first["request"]}));
    if sign_out {
        ok(post(port, "/api/sign-out", &page, &json!({})));
    } else {
        ok(post(port, &route(), &user, &json!({"programs":[{"harness":"codex"}]})));
    }
    writeln!(release, "go").unwrap();
    let mut raw = Vec::new();
    second.read_to_end(&mut raw).unwrap();
    let a = parse(&raw);
    assert_eq!(a.status, if sign_out { 401 } else { 422 }, "{}", a.body);
    if !sign_out { assert_eq!(a.code(), "projects.check_again") }
    assert_eq!(ok(get(port, "/api/machines", &user))["items"][0]["harnesses"], json!([]));
}

#[test]
fn w33_signing_out_during_confirmation_prevents_the_write() { during_confirmation(true) }

#[test]
fn w33_a_newer_look_during_confirmation_requires_another_check() { during_confirmation(false) }

#[test]
fn w33_looks_only_on_request_and_rechecks_before_one_write() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let claude = root.join("claude");
    program(&claude, r#"
[ "$#" = 1 ] && [ "$1" = --version ] && [ "$PWD" = / ] || exit 1
if /usr/bin/env | /usr/bin/grep -q '^WORKRIVER_'; then exit 2; fi
echo "$PPID" >> "$PATH/calls"
echo '2.1.340 (Claude Code)'
"#);
    program(&root.join("codex"), r#"echo wrong > "$PATH/wrong""#);
    let s = start(root);
    let user = session(&s);
    let page = session(&s);
    let rows = || ok(get(s.port, "/api/machines", &user))["items"][0]["harnesses"].clone();
    assert_eq!(rows(), json!([]));
    assert!(!root.join("calls").exists());
    let look = |b: Value| ok(post(s.port, &route(), &page, &b));
    let found = look(json!({"programs":[{"harness":"claude"}]}));
    assert_eq!(found["machine"], A);
    assert_eq!(found["programs"][0]["path"], json!(claude));
    assert_eq!(found["programs"][0]["version"], "2.1.340", "{found}");
    assert_eq!(fs::read_to_string(root.join("calls")).unwrap().trim(), s.machine.as_ref().unwrap().id().to_string());
    assert!(!root.join("wrong").exists());
    assert_eq!(rows(), json!([]));
    let confirm = json!({"confirm":found["request"]});
    program(&claude, "echo '2.1.341 (Claude Code)'");
    let changed = look(confirm.clone());
    assert_eq!(changed["programs"][0]["version"], "2.1.341");
    assert_ne!(changed["request"], found["request"]);
    assert_eq!(post(s.port, &route(), &user, &confirm).status, 422);
    assert_eq!(rows(), json!([]));
    let ask = json!({"confirm":changed["request"]});
    assert_eq!(ok(post(s.port, &route(), &user, &ask)), "added");
    assert_eq!(rows()[0]["version"], "2.1.341");
    assert_eq!(post(s.port, &route(), &user, &ask).status, 422);
}

#[test]
fn w33_only_the_user_can_ask_and_confirm() {
    let (fx, s, token) = served();
    let sidecar: String = store(&fx).query_row("SELECT secret FROM token WHERE kind='sidecar' AND ended_at IS NULL LIMIT 1", [], |r| r.get(0)).unwrap();
    ok(post(s.port, "/api/sign-out", &token, &json!({})));
    let marker = fx.data.join("called");
    let path = fx.data.join("program");
    program(&path, &format!("echo ran > '{}'", marker.display()));
    for body in [json!({"programs":[{"harness":"codex","path":path}]}), json!({"confirm":"no"})] {
        assert_eq!(request(s.port, "POST", &route(), &[], Some(&body.to_string())).status, 401);
        assert_eq!(post(s.port, &route(), &token, &body).status, 401);
        // A sidecar is only authenticated on the connection that sent hello.
        assert_eq!(post(s.port, &route(), &sidecar, &body).status, 401);
        assert_eq!(request(s.port, "POST", &route(), &[("x-workriver-machine", A)], Some(&body.to_string())).status, 401);
        for role in [&fx.manager, &fx.worker] {
            assert_eq!(post(s.port, &route(), role, &body).status, 403);
        }
    }
    assert!(!marker.exists());
}

#[test]
fn w33_an_edited_path_is_one_program_and_a_failure_never_writes() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let s = start(root);
    let user = session(&s);
    let ask = |body: Value| post(s.port, &route(), &user, &body);
    let file = root.join("codex ' ; $(echo wrong)");
    let body = json!({"programs":[{"harness":"codex","path":file}]});
    for bad in [json!([]), json!([{"harness":"other"}]), json!([{"harness":"claude","path":"relative"}]),
        json!([{"harness":"codex"},{"harness":"codex"}])] {
        assert_eq!(ask(json!({"programs":bad})).status, 422);
    }
    let bad = ok(ask(json!({"programs":[{"harness":"codex"}]})));
    assert_eq!(bad["programs"][0]["reason"], "not_found");
    assert_eq!(ask(json!({"confirm":bad["request"]})).status, 422);
    fs::write(&file, "no").unwrap();
    assert_eq!(ok(ask(body.clone()))["programs"][0]["reason"], "not_executable");
    for (script, reason) in [("exit 3", "failed"), ("echo '<bad>'", "no_version"),
        ("/usr/bin/yes 0.1.2", "too_long"), ("exec /bin/sleep 60", "timeout")] {
        program(&file, script);
        let result = ok(ask(body.clone()));
        assert_eq!(result["programs"][0]["reason"], reason, "{result}");
    }
    program(&file, r#"[ "$0" = "$PATH/codex ' ; \$(echo wrong)" ] && echo 'codex-cli 0.174.0'"#);
    let good = ok(ask(body));
    assert_eq!(good["programs"][0]["version"], "0.174.0");
    assert_eq!(ok(get(s.port, "/api/machines", &user))["items"][0]["harnesses"], json!([]));
    let mut s = s;
    let child = s.pair.machine.as_mut().unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    let a = post(s.port, &route(), &user, &json!({"confirm":good["request"]}));
    assert_eq!(a.status, 503);
    assert_eq!(ok(get(s.port, "/api/machines", &user))["items"][0]["harnesses"], json!([]));
}

#[test]
fn w33_a_failed_second_insert_leaves_neither_program() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let s = start(root);
    let user = session(&s);
    let ask = |body: Value| post(s.port, &route(), &user, &body);
    program(&root.join("claude"), "echo 2.1.340");
    program(&root.join("codex"), "echo 'codex-cli 0.174.0'");
    let both = json!({"programs":[{"harness":"claude"},{"harness":"codex"}]});
    let check = || {
        let answer = ok(ask(both.clone()));
        assert_eq!(answer["programs"].as_array().unwrap().len(), 2);
        json!({"confirm":answer["request"]})
    };
    let db = workriver::store::rusqlite::Connection::open(s.data.join("workriver.sqlite")).unwrap();
    db.execute_batch("CREATE TRIGGER refuse_second BEFORE INSERT ON machine_harness
        WHEN NEW.harness='codex' BEGIN SELECT RAISE(ABORT, 'second'); END;").unwrap();
    let earlier = check();
    let current = check();
    assert_eq!(ask(earlier).status, 422);
    assert_eq!(ask(current).status, 500);
    let rows = || ok(get(s.port, "/api/machines", &user))["items"][0]["harnesses"].clone();
    assert_eq!(rows(), json!([]));
    db.execute_batch("DROP TRIGGER refuse_second").unwrap();
    assert_eq!(ok(ask(check())), "added");
    assert_eq!(rows().as_array().unwrap().len(), 2);
}

#[test]
fn w33_the_other_programs_version_is_not_a_match() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let s = start(root);
    program(&root.join("claude"), "echo 'codex-cli 0.174.0'");
    program(&root.join("codex"), "echo '2.1.340 (Claude Code)'");
    let user = session(&s);
    let answer = ok(post(s.port, &route(), &user, &json!({"programs":[{"harness":"claude"},{"harness":"codex"}]})));
    for item in answer["programs"].as_array().unwrap() {
        assert_eq!(item["reason"], "no_version", "{answer}");
    }
    assert_eq!(post(s.port, &route(), &user, &json!({"confirm":answer["request"]})).status, 422);
}

fn confirm(s: &Serve, user: &str, programs: Value) {
    let found = ok(post(s.port, &route(), user, &json!({"programs":programs})));
    assert_eq!(ok(post(s.port, &route(), user, &json!({"confirm":found["request"]}))), "added");
}

fn failed_manager(s: &Serve, user: &str, harness: &str) -> Value {
    let mut stream = Stream::open(s.port, user).unwrap();
    stream.next();
    let model = json!({"harness":harness});
    let made = ok(post(s.port, "/api/projects", user, &json!({"title":"notes","manager":model,"lead":model})));
    let project = made["project"]["id"].as_str().unwrap();
    let until = Instant::now() + workriver::agents::sidecars::Bounds::default().launch + Duration::from_secs(3);
    loop {
        let row = ok(get(s.port, &format!("/api/projects/{project}"), user))["manager"].take();
        assert_eq!(row["machine"], A);
        if row["state"] == "stopped" {
            assert_eq!(row["harness"], harness);
            return row;
        }
        assert!(row["generation"] == 0 || row["state"] == "starting", "{row}");
        stream.change_by("agents", until);
    }
}

#[test]
fn missing_program_keeps_registration() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let codex = root.join("codex");
    program(&codex, "echo 'codex-cli 0.174.0'");
    program(&root.join("claude"), "echo 2.1.340");
    let s = start(root);
    let user = session(&s);
    confirm(&s, &user, json!([{"harness":"codex"},{"harness":"claude"}]));
    let machines = || ok(get(s.port, "/api/machines", &user));
    let before = machines();
    assert_eq!(before["items"][0]["harnesses"][1]["path"], json!(codex));
    fs::rename(&codex, root.join("moved")).unwrap();
    let row = failed_manager(&s, &user, "codex");
    assert_eq!(machines(), before);
    assert_start_error(&row, "cannot_run", "was not found or cannot be run");
}

fn assert_start_error(row: &Value, code: &str, why: &str) {
    let reason = &row["start_error"];
    assert_eq!((&reason["agent"], &reason["harness"]), (&row["name"], &json!("codex")));
    assert_eq!(reason["kind"], format!("harness_{code}"));
    let said = serde_json::from_value::<workriver::work::Cause>(reason.clone()).unwrap().to_string();
    assert!(said.contains(why), "{said}");
    assert_eq!(row["harness_error"], code);
}

#[test]
fn missing_program_without_registration_says_to_add_it() {
    let tmp = TempDir::new().unwrap();
    program(&tmp.path().join("codex"), "echo 'codex-cli 0.174.0'");
    let s = start(tmp.path());
    let user = session(&s);
    let row = failed_manager(&s, &user, "codex");
    assert_start_error(&row, "not_added", "has not been added");
    assert_eq!(ok(get(s.port, "/api/machines", &user))["items"][0]["harnesses"], json!([]));
}

fn remove(machine: &str, harness: &str) -> String {
    format!("/api/machines/{machine}/harnesses/{harness}/remove")
}

fn list(s: &Serve, user: &str, machine: &str) -> Value {
    let all = ok(get(s.port, "/api/machines", user));
    all["items"].as_array().unwrap().iter().find(|m| m["id"] == machine).unwrap()["harnesses"].clone()
}

#[test]
fn remove_one_harness() {
    // Only A connects. B has two programs and a previous check.
    let fx = Fx::with(|w, _, _| {
        let db = w.n.b;
        let mut rows = db.read(|v| workriver::agents::harnesses(db, v, &w.user, &w.n.me)).unwrap();
        for h in &mut rows {
            h.machine = mid(B);
            h.passed_version = Some("1.2.3".into());
            db.write(|u| workriver::agents::dev::put_harness(db, u, h)).unwrap();
        }
    });
    let (fx, s, user) = serve_fx(fx);
    let before = list(&s, &user, A);
    let far = list(&s, &user, B);
    assert_eq!(far[0]["harness"], "claude");
    assert_eq!(far[1]["harness"], "codex");
    let path = remove(B, "codex");
    let receipt = ok(post(s.port, &path, &user, &json!({})));
    assert_eq!(receipt["machine"]["id"], B);
    assert_eq!(receipt["machine"]["harnesses"], json!([far[0]]));
    assert_eq!(list(&s, &user, A), before);
    assert_eq!(list(&s, &user, B), json!([far[0]]));
    let db = store(&fx);
    let retained: (Option<String>, String, String) = db.query_row(
        "SELECT path, version, passed_version FROM machine_harness WHERE machine_id=?1 AND harness='codex'",
        [B], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
    assert_eq!(retained.0, None);
    assert_eq!(retained.1, far[1]["version"]);
    assert_eq!(retained.2, "1.2.3");
    let brief = ok(get(s.port, "/api/brief", &fx.manager));
    assert!(!brief["harnesses"]["items"].as_array().unwrap().iter().any(|h| h["machine"] == B && h["harness"] == "codex"));
    ok(post(s.port, &format!("/api/machines/{B}/remove"), &user, &json!({})));
    assert_eq!(post(s.port, &remove(B, "claude"), &user, &json!({})).code(), "projects.machine_removed");
    assert_eq!(list(&s, &user, B), json!([far[0]]));
}

#[test]
fn remove_one_harness_only_as_the_user_on_the_data_service() {
    let (fx, s, user) = served();
    let path = remove(A, "codex");
    let before = list(&s, &user, A);
    let expired = session(&s);
    ok(post(s.port, "/api/sign-out", &expired, &json!({})));
    let sidecar: String = store(&fx).query_row("SELECT secret FROM token WHERE kind='sidecar' AND ended_at IS NULL LIMIT 1", [], |r| r.get(0)).unwrap();
    for who in [&fx.manager, &fx.teamlead, &fx.worker, &fx.blind, &fx.other_worker] {
        let a = post(s.port, &path, who, &json!({"actor":"user"}));
        assert_eq!(a.status, 403);
        assert_eq!(a.json()["refused"]["params"]["row"], "W33a");
        assert!(!a.body.contains(who));
    }
    for who in [&sidecar, &expired] {
        assert_eq!(post(s.port, &path, who, &json!({})).status, 401);
    }
    assert_eq!(request(s.port, "POST", &path, &[("x-workriver-machine", A)], Some("{}")).status, 401);
    for who in [&user, &fx.manager, &fx.teamlead] {
        assert_eq!(post(machine_port(&fx, &s), &path, who, &json!({})).status, 404);
    }
    let unknown = workriver_unit::new_id();
    assert_eq!(post(s.port, &remove(&unknown, "codex"), &user, &json!({})).code(), "projects.machine_not_registered");
    assert_eq!(post(s.port, &remove(A, "unknown"), &user, &json!({})).status, 422);
    assert_eq!(list(&s, &user, A), before);

    let lead = || agent_row(&s, &user, fx.team.lead.id.as_str());
    let running = lead();
    assert_eq!(running["harness"], "codex");
    assert_eq!(running["state"], "idle");
    ok(post(s.port, &path, &user, &json!({})));
    assert_eq!(lead()["state"], "idle");
    assert_eq!(lead()["generation"], running["generation"]);
    let start = format!("/api/intents/{}/agents", fx.team.intent.as_str());
    let denied = post(s.port, &start, &fx.teamlead, &json!({"name":"extra","harness":"codex"}));
    refused_in_state(denied, r#"Harness "codex" has not been added on this machine. Harnesses available: claude"#);
}

#[test]
fn remove_one_harness_then_add_again_checks_twice() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let codex = root.join("codex");
    program(&codex, r#"echo checked >> "$PATH/checks"
echo 'codex-cli 0.174.0'"#);
    program(&root.join("claude"), "echo 2.1.340");
    let s = start(root);
    let user = session(&s);
    confirm(&s, &user, json!([{"harness":"codex"}]));
    let first = list(&s, &user, A)[0].clone();
    confirm(&s, &user, json!([{"harness":"claude"}]));
    let both = list(&s, &user, A);
    assert_eq!(both[1], first, "leaving Codex unchecked must keep it");
    let mut stream = Stream::open(s.port, &user).unwrap();
    stream.next();
    ok(post(s.port, &remove(A, "codex"), &user, &json!({})));
    stream.change("agents");
    assert_eq!(list(&s, &user, A), json!([both[0]]));
    assert!(codex.is_file());
    let row = failed_manager(&s, &user, "codex");
    assert_start_error(&row, "not_added", "has not been added");
    let checks = || fs::read_to_string(root.join("checks")).unwrap().lines().count();
    assert_eq!(checks(), 2);
    confirm(&s, &user, json!([{"harness":"codex"}]));
    assert_eq!(checks(), 4);
    let again = list(&s, &user, A);
    assert_eq!(again[0], both[0]);
    assert_eq!(again[1]["path"], json!(codex));
    assert_eq!(again[1]["version"], "0.174.0");
}
