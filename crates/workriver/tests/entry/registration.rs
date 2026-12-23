use super::*;

struct Second(std::process::Child);

impl Drop for Second {
    fn drop(&mut self) {
        // The owned child has not been reaped, so its pid cannot be reused.
        if self.0.try_wait().unwrap().is_none() {
            self.0.kill().unwrap();
            self.0.wait().unwrap();
        }
    }
}

#[test]
fn two_machine_open() {
    for first in [false, true] {
        let root = TempDir::new().unwrap();
        let data = root.path().join("data");
        let local = root.path().join("local");
        let second = root.path().join("second");
        here(&data, &data, 0);
        here(&local, &data, 0);
        let pair = served::Pair::start_pair(Serve::command(&data), &data, &root.path().join("log"),
            workriver::link::SILENCE + Duration::from_secs(1), None, &local, first).unwrap();
        let s = Serve { pair, stopped: None };
        account::prepare(&s);
        let page = session(&s);
        let read = || ok(get(s.port, "/api/machines", &page));
        let machine = |id: &str| read()["items"].as_array().unwrap().iter().find(|m| m["id"] == id).unwrap().clone();
        assert_eq!(read()["socket"], json!(data.join("api.sock")));
        assert_eq!(machine(A)["version"], env!("CARGO_PKG_VERSION"));
        let m = ok(post(s.port, "/api/machines", &page, &json!({"id":B,"name":"second"})));
        assert_eq!(m["machine"]["id"], B);
        assert_eq!(machine(B)["connected"], false);
        assert_eq!(machine(B)["ever_connected"], false);
        assert!(machine(B)["heard_at_ms"].is_number());
        let mut stream = Stream::open(s.port, &page).unwrap();
        stream.next();
        configure(&second, &json!({"machine_id":B,"machine_name":"second","page_port":0,"socket":read()["socket"]}));
        let mut cmd = Command::new(EXE);
        cmd.args(["machine","--data"]).arg(&second).env("SHELL", node::login_shell(root.path(), ""));
        let child = Second(cmd.spawn().unwrap());
        let line = s.stdout.recv_timeout(workriver::link::SILENCE + Duration::from_secs(1)).unwrap();
        assert_eq!(line, format!("bound {B}"));
        stream.change("projects");
        assert_eq!(machine(B)["ever_connected"], true);
        assert_eq!(machine(B)["connected"], true);
        assert_eq!(machine(B)["heard_at_ms"], Value::Null);
        assert_eq!(machine(B)["version"], env!("CARGO_PKG_VERSION"));
        assert!(second.join("agents/machine.sqlite").exists());
        assert!(local.join("agents/machine.sqlite").exists());
        assert!(!second.join("workriver.sqlite").exists());
        assert!(!read().to_string().contains(&page));

        let project = ok(post(s.port, "/api/projects", &page, &json!({"title":"one","manager":{"harness":"codex"},"lead":{"harness":"codex"}})));
        let p = project["project"]["id"].as_str().unwrap();
        let draft = ok(post(s.port, &format!("/api/projects/{p}/intents"), &page, &json!({"title":"test","goal":"test"})));
        let id = draft["intent"]["id"].as_str().unwrap();
        let stale = post(s.port, &format!("/api/intents/{id}/delegate"), &page, &json!({"machine":B}));
        assert_eq!(stale.code(), "work.always_on_only");
        assert_eq!(ok(get(s.port, &format!("/api/intents/{id}"), &page))["intent"]["state"], "draft");

        drop(child);
        loop {
            stream.change("projects");
            if machine(B)["heard_at_ms"].is_number() { break }
        }
        assert_eq!(machine(A)["connected"], true);
        assert_eq!(machine(B)["connected"], false);
        assert_eq!(machine(A)["heard_at_ms"], Value::Null);
        assert_eq!(machine(B)["ever_connected"], true);
    }
}
