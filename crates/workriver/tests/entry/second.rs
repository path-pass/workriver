//! Two machine services, one data service. A different executable on each
//! machine lets the fake adapter reject even a valid path on the wrong one.
use super::*;
use super::team::made;
use std::fs;

#[path = "unreachable.rs"]
mod unreachable;
#[path = "over_ssh.rs"]
mod over_ssh;

struct Remote {
    data: PathBuf,
    exe: PathBuf,
    child: Option<std::process::Child>,
}

impl Remote {
    fn new() -> (Self, Fx) { Self::with(|_| ()) }

    /// [`Remote::new`], with `extra` written to the records before they are served.
    fn with(extra: impl FnOnce(&World)) -> (Self, Fx) {
        let dir = workriver_sidecar::testing::output_dir();
        let exe = dir.path().join("remote");
        fs::copy(EXE, &exe).unwrap();
        let fx = Fx::with(|w,_,worker| {
            w.n.ask(&worker.0.id, 1);
            let detected = workriver::dev::seed::harnesses(&[], &exe).unwrap();
            workriver::agents::record_harnesses(w.n.b, &mid(B), &detected.into_iter().filter(|h|h.harness=="codex").collect::<Vec<_>>()).unwrap();
            extra(w);
        });
        let data = dir.keep();
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
        // Started as installed, through the link to its version (packaging/install.sh). Its sidecars
        // run the version itself: one started through the link does not take `exe` for its stand-in.
        std::os::unix::fs::symlink(&exe, data.join("current")).unwrap();
        configure(&data, &json!({"machine_id":B,"machine_name":"second","page_port":0,"socket":fx.data.join("api.sock")}));
        (Self { data, exe, child: None }, fx)
    }

    fn connect(&mut self, s: &Serve) { self.connect_with(s, &std::env::var("PATH").unwrap()) }

    fn connect_with(&mut self, s: &Serve, path: &str) {
        self.child = Some(Command::new(self.data.join("current")).args(["machine","--data"]).arg(&self.data)
            .env("SHELL",node::login_shell(&self.data,"")).env("PATH",path).spawn().unwrap());
        let line = s.stdout.recv_timeout(workriver::link::SILENCE + Duration::from_secs(1)).unwrap();
        assert_eq!(line,format!("bound {B}"));
    }

    fn cut(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            child.wait().unwrap();
            node::released(&self.data, node::MACHINE_LOCK);
        }
    }

    fn disconnect(&mut self,s:&Serve,user:&str) {
        self.cut();
        until("B offline",|| ok(get(s.port,"/api/machines",user))["items"].as_array().unwrap().iter()
            .any(|m|m["id"]==B && m["connected"]==false));
    }

    fn launch(&self,s:&Serve,user:&str,id:&str,dir:&Path) -> (u16,String) {
        let token = settled(s,user,&AgentId::parse(id).unwrap(),0);
        let home = self.data.join("agents").join(id);
        let read = |name:&str| serde_json::from_slice::<Value>(&fs::read(home.join(name)).unwrap()).unwrap();
        let launch = read("launch.json");
        assert_eq!(launch["generation"],1);
        assert_eq!(launch["dir"],json!(dir));
        assert_eq!(launch["harness_path"],json!(self.exe));
        assert!(!s.data.join("agents").join(id).exists());
        let pid = read("harness.json")["pid"].as_u64().unwrap();
        #[cfg(target_os="linux")]
        assert_eq!(fs::read_link(format!("/proc/{pid}/cwd")).unwrap(),dir);
        #[cfg(target_os="macos")]
        {
            let out = Command::new("/usr/sbin/lsof").args(["-a","-p",&pid.to_string(),"-d","cwd","-Fn"]).output().unwrap();
            assert!(out.status.success());
            assert!(String::from_utf8(out.stdout).unwrap().lines().any(|l|l==format!("n{}",dir.display())));
        }
        (launch["port"].as_u64().unwrap() as u16,token)
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        fs::write(workriver::dev::end_file(&self.data),b"").unwrap();
        self.cut();
        let until = Instant::now()+Duration::from_secs(20);
        while !node::procs::left(&self.data).unwrap().is_empty() {
            if Instant::now()>=until { panic!("second machine left processes") }
            std::thread::sleep(Duration::from_millis(50));
        }
        fs::remove_dir_all(&self.data).unwrap();
    }
}

#[test]
fn delegate_ready() {
    let (mut remote,fx) = Remote::new();
    let (fx,s,user) = serve_fx(fx);
    let draft = || draft_on(&s,&user,fx.w.project.as_str());
    let id = draft();
    let delegate = |id:&str, body:Value| post(s.port,&format!("/api/intents/{id}/delegate"),&user,&body);
    let unchanged = || assert_eq!(ok(get(s.port,&format!("/api/intents/{id}"),&user))["intent"]["state"],"draft");
    let choice = json!({"machine":B});
    assert_eq!(delegate(&id,choice.clone()).code(),"machine.not_connected");
    unchanged();
    remote.connect(&s);
    assert_eq!(delegate(&id,json!({"machine":B,"lead":{"harness":"claude"}})).code(),"work.lead_missing");
    unchanged();
    let mut stream = Stream::open(s.port,&user).unwrap();
    stream.next();
    remote.cut();
    loop {
        stream.change("projects");
        if ok(get(s.port,"/api/machines",&user))["items"].as_array().unwrap().iter().any(|m|m["id"]==B && m["connected"]==false) { break }
    }
    assert_eq!(delegate(&id,choice.clone()).code(),"machine.cut_off");
    unchanged();
    remote.connect(&s);
    ok(delegate(&id,choice.clone()));
    ok(delegate(&draft(),json!({"machine":A})));
    let changed = draft();
    ok(post(s.port,&format!("/api/intents/{changed}/lead"),&user,&json!({"harness":"claude"})));
    ok(delegate(&changed,json!({"machine":B,"lead":{"harness":"codex"}})));
    ok(post(s.port,&format!("/api/machines/{B}/harnesses/codex/remove"),&user,&json!({})));
    assert_eq!(delegate(&draft(),choice.clone()).code(),"work.lead_missing");
    remote.disconnect(&s,&user);
    let removed = draft();
    ok(post(s.port,&format!("/api/machines/{B}/remove"),&user,&json!({})));
    assert_eq!(delegate(&removed,choice).code(),"work.machine_not_active");
    assert_eq!(ok(get(s.port,&format!("/api/intents/{removed}"),&user))["intent"]["state"],"draft");
}

#[test]
fn delegate_to_second() {
    let (mut remote,fx) = Remote::new();
    let (fx,s,user) = serve_fx(fx);
    remote.connect(&s);
    let pa = machine_port(&fx,&s);
    let manager = |args:&[&str]| run(&mut agent(pa,&fx.manager,args),0);
    let i = made(&manager(&["intent","add",fx.w.project.as_str(),"--title","Search","--text","Fix search"]),"intent ");
    manager(&["intent","delegate",&i,"--machine",B]);
    let intent = || ok(get(s.port,&format!("/api/intents/{i}"),&user));
    let id = lead_id(&s,&user,&i);
    let project = projects::project_dir(&remote.data,&fx.w.project);
    let (pb,token) = remote.launch(&s,&user,&id,&project);
    assert_ne!(pa,pb);
    let lead = |args:&[&str]| run(&mut agent(pb,&token,args),0);
    let brief = lead(&["brief"]);
    assert!(brief.contains(project.to_str().unwrap()));
    assert!(!brief.contains(s.data.to_str().unwrap()));
    let line_args = |repo:&str| ["line","add",&i,"--title","work","--repository",repo,"--branch","feat/search","--base","main"].map(str::to_owned);
    let line = |repo:&str,code| run(&mut agent(pb,&token,&line_args(repo).each_ref().map(String::as_str)),code);
    assert!(line(fx.w.local_here.as_str(),1).contains("local path"));
    let l = made(&line(fx.w.remote.as_str(),0),"line ");
    let task = made(&lead(&["task","add",&i,"--line",&l,"--kind","implement","--title","Fix","--text","Search"]),"task ");
    let a = made(&lead(&["agent","start",&i,"author","--harness","codex"]),"agent ");
    let (port,author) = remote.launch(&s,&user,&a,&project);
    assert_eq!(port,pb);
    lead(&["task","assign",&task,&a]);
    let worker = |args:&[&str]| run(&mut agent(pb,&author,args),0);
    worker(&["task","start",&task]);
    worker(&["task","evidence",&task,"--command","check","--result","found","--passed"]);
    let shot = project.join("shot.png");
    fs::write(&shot,"seen on b").unwrap();
    worker(&["task","deliver",&task,"--text","done","--attach",shot.to_str().unwrap()]);
    assert_eq!(task_row(&s,&user,&task)["evidence"][0]["result"],"found");
    let review = made(&lead(&["task","add",&i,"--line",&l,"--kind","review","--reviews",&task,"--blind","--title","Check","--text","Read"]),"task ");
    let dir = project.join("review");
    fs::create_dir(&dir).unwrap();
    let b = made(&lead(&["task","assign",&review,"--new","reader","--harness","codex","--dir",dir.to_str().unwrap()]),&format!("task {review} assigned to agent "));
    let (port,reader) = remote.launch(&s,&user,&b,&dir);
    assert_eq!(port,pb);
    let inspect = |args:&[&str]| run(&mut agent(pb,&reader,args),0);
    // The bytes are at the data service; each reader has its copy on the machine it runs on.
    let output = task_row(&s,&user,&task)["output"]["id"].as_str().unwrap().to_owned();
    lead(&["task","edit",&review,"--input",&output]);
    let on_b = |who:&str| super::outputs::kept_copy(&remote.data,&who,b"seen on b","png");
    assert!(run(&mut agent(pb,&reader,&["output","show",&output]),1).contains("missing"));
    inspect(&["task","start",&review]);
    for (who,token,name) in [(&id,&token,"shot.png"),(&b,&reader,"attachment 1")] {
        let shown = run(&mut agent(pb,token,&["output","show",&output]),0);
        assert!(shown.contains(&format!("\n  1. 9 bytes image/png \"{name}\"\n     {}\n",on_b(who))),"{shown}");
        assert_eq!(fs::read(on_b(who)).unwrap(),b"seen on b");
        assert!(!s.data.join("agents").join(who).exists());
    }
    let shown = manager(&["output","show",&output]);
    assert!(shown.contains(&super::outputs::kept_copy(&s.data,&fx.agents[0],b"seen on b","png")),"{shown}");
    inspect(&["task","deliver",&review,"--reviewed",&sha("abc"),"--text","checked"]);
    lead(&["line","close",&l,"--text","ready"]);
    let q = made(&lead(&["merge","request",&l,"--branch","feat/search","--sha",&sha("abc")]),"merge request ");
    assert_eq!(intent()["merge_requests"][0]["id"],q);
    assert!(manager(&["chat","read","--intent",&i]).contains(&q));
    assert_eq!(count(&fx),2);
    let db = workriver::store::rusqlite::Connection::open(remote.data.join("agents/machine.sqlite")).unwrap();
    for who in [&id,&a,&b] {
        let n:i64 = db.query_row("SELECT count(*) FROM command WHERE agent_id=?1 AND generation=1 AND outcome IS NOT NULL",[who],|r|r.get(0)).unwrap();
        assert!(n>0);
    }
}

fn lead_id(s:&Serve,user:&str,i:&str) -> String {
    let until = Instant::now()+workriver::agents::sidecars::Bounds::default().launch+Duration::from_secs(3);
    loop {
        let row = ok(get(s.port,&format!("/api/intents/{i}"),user));
        assert!(row["team"]["fail_reason"].is_null(),"{}",row["team"]["fail_reason"]);
        if let Some(id) = row["team"]["lead"].as_str() { break id.to_owned() }
        assert!(Instant::now()<until,"no team");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn draft_on(s:&Serve,user:&str,project:&str) -> String {
    let draft = ok(post(s.port,&format!("/api/projects/{project}/intents"),user,&json!({"title":"B","goal":"fix"})));
    draft["intent"]["id"].as_str().unwrap().to_owned()
}

fn delegate(s:&Serve,user:&str,project:&str) -> (String,String) {
    let i = draft_on(s,user,project);
    ok(post(s.port,&format!("/api/intents/{i}/delegate"),user,&json!({"machine":B})));
    let id = lead_id(s,user,&i);
    (i,id)
}

#[test]
fn other_project_stays_private() {
    let (mut remote,fx) = Remote::new();
    let (fx,s,user) = serve_fx(fx);
    remote.connect(&s);
    let pa = machine_port(&fx,&s);
    let p = ok(post(s.port,"/api/projects",&user,&json!({"title":"remote","manager":{"harness":"codex"},"lead":{"harness":"codex"}})));
    let project = p["project"]["id"].as_str().unwrap();
    let (i,id) = delegate(&s,&user,project);
    let dir = projects::project_dir(&remote.data,&workriver::ids::ProjectId::parse(project).unwrap());
    let (pb,token) = remote.launch(&s,&user,&id,&dir);
    let post_one = |intent:&str,text:&str| {
        let r = ok(crate::post_files(s.port,&user,&json!({"place":format!("intent:{intent}"),"text":text}),&[("private.txt",b"private file")]));
        r["message"]["id"].as_str().unwrap().to_owned()
    };
    let local = post_one(fx.team.intent.as_str(),"local only");
    let other = post_one(&i,"second only");
    let file = &rows_of(&fx,&local)[0].0;
    let (approval,card) = the_request(&fx);
    let refused = |port,who:&str,path:&str| {
        let r = get(port,path,who);
        assert!(matches!(r.status,401|403|404),"{path} on {port} returned {}",r.status);
        for secret in ["private file","local only","second only","private.txt",who] { assert!(!r.body.contains(secret),"{path}"); }
    };
    for (path,via) in [
        (format!("/api/messages/{local}"),true),
        (format!("/api/chat?place=intent:{}",fx.team.intent),true),
        (format!("/api/tasks/{}",fx.implement),true),
        (format!("/api/messages/{card}"),true),
        (format!("/api/attachments/{file}"),false),
        (format!("/api/approvals/{approval}"),false),
        (format!("/api/agents/{}/waiting",fx.worker_id),false),
    ] {
        assert_eq!(get(s.port,&path,&user).status,200,"{path}");
        if via { assert_eq!(get(pa,&path,&fx.teamlead).status,200,"{path}"); }
        for port in [s.port,pb,pa] { refused(port,&token,&path); }
    }
    let path = format!("/api/messages/{other}");
    assert!(ok(get(pb,&path,&token)).to_string().contains("second only"));
    refused(pa,&token,&path);
    for port in [s.port,pa] { refused(port,&fx.manager,&path); }
    refused(pb,&fx.manager,&format!("/api/messages/{local}"));
    let batch = format!("/api/messages?ids={other},{local},{card}");
    for port in [s.port,pb] {
        let r = get(port,&batch,&token);
        assert!(!r.body.contains("local only") && !r.body.contains(&card));
        if r.status == 200 { assert_eq!(r.json()["items"].as_array().unwrap().len(),1); }
        else { assert_eq!(r.status,403); }
    }

    let lead = |args:&[&str]| run(&mut agent(pb,&token,args),0);
    let l = line(pb,&token,&i,&repository(&s,&user,project));
    let task = made(&lead(&["task","add",&i,"--line",&l,"--kind","implement","--title","private work","--text","private work"]),"task ");
    let review = made(&lead(&["task","add",&i,"--line",&l,"--kind","review","--reviews",&task,"--blind","--title","Check","--text","read me"]),"task ");
    let who = made(&lead(&["task","assign",&review,"--new","reader","--harness","codex"]),&format!("task {review} assigned to agent "));
    let (_,reader) = remote.launch(&s,&user,&who,&dir);
    // What is added to its own task is part of what it asks; to another's, not here.
    lead(&["task","note",&review,"--text","read this too"]);
    lead(&["task","note",&task,"--text","private note"]);
    let root:String = store(&fx).query_row("SELECT thread_root FROM task WHERE id=?1",[&review],|r|r.get(0)).unwrap();
    ok(post(s.port,"/api/chat/post",&user,&json!({"place":format!("intent:{i}"),"root":root,"text":"for the reviewer"})));
    for port in [s.port,pb] {
        let mine = ok(get(port,&format!("/api/tasks/{review}"),&reader)).to_string();
        assert!(mine.contains("read me") && mine.contains("read this too") && !mine.contains("private note") && !mine.contains("private work"));
        let thread = ok(get(port,&format!("/api/chat?place=intent:{i}&root={root}"),&reader)).to_string();
        assert!(thread.contains("for the reviewer") && !thread.contains("second only"));
        refused(port,&reader,&path);
        refused(port,&reader,&format!("/api/tasks/{task}"));
        refused(port,&reader,&format!("/api/messages/{local}"));
    }
}

#[test]
fn second_machine_roles_cannot_delegate_or_read_another_project() {
    let (mut remote,fx) = Remote::new();
    let (fx,s,user) = serve_fx(fx);
    remote.connect(&s);
    let pa = machine_port(&fx,&s);
    let p = ok(post(s.port,"/api/projects",&user,&json!({"title":"remote","manager":{"harness":"codex"},"lead":{"harness":"codex"}})));
    let project = p["project"]["id"].as_str().unwrap();
    let (i,id) = delegate(&s,&user,project);
    let dir = projects::project_dir(&remote.data,&workriver::ids::ProjectId::parse(project).unwrap());
    let (pb,lead) = remote.launch(&s,&user,&id,&dir);
    let run_lead = |args:&[&str]| run(&mut agent(pb,&lead,args),0);
    let l = line(pb,&lead,&i,&repository(&s,&user,project));
    let task = made(&run_lead(&["task","add",&i,"--line",&l,"--kind","implement","--title","own","--text","own"]),"task ");
    let review = made(&run_lead(&["task","add",&i,"--line",&l,"--kind","review","--reviews",&task,"--blind","--title","Check","--text","read"]),"task ");
    let w = made(&run_lead(&["agent","start",&i,"author","--harness","codex"]),"agent ");
    let (_,worker) = remote.launch(&s,&user,&w,&dir);
    let r = made(&run_lead(&["task","assign",&review,"--new","reader","--harness","codex"]),&format!("task {review} assigned to agent "));
    let (_,reader) = remote.launch(&s,&user,&r,&dir);
    let local = fx.team.intent.as_str();
    let other = fx.w.project.as_str();
    let m = ok(crate::post_files(s.port,&user,&json!({"place":format!("intent:{local}"),"text":"SECRET-A"}),&[("SECRET-A.txt",b"SECRET-A")]));
    let m = m["message"]["id"].as_str().unwrap().to_owned();
    let file = rows_of(&fx,&m)[0].0.to_string();
    let (approval,_) = the_request(&fx);
    let title = ok(get(s.port,&format!("/api/intents/{local}"),&user))["intent"]["title"].as_str().unwrap().to_owned();
    let line = fx.line.to_string();
    let paths = [
        format!("/api/intents/{local}"),format!("/api/intents/{local}/tasks"),format!("/api/tasks/{}",fx.implement),
        format!("/api/projects/{other}"),format!("/api/projects/{other}/sidebar"),format!("/api/projects/{other}/merges"),
        format!("/api/projects/{other}/intents?state=under_way"),format!("/api/projects/{other}/todos"),
        format!("/api/agents?project={other}&state=live"),format!("/api/agents?project={other}&intent={local}&state=live"),
        format!("/api/agents/{}",fx.worker_id),format!("/api/agents/{}/output",fx.worker_id),
        format!("/api/agents/{}/processes",fx.worker_id),format!("/api/agents/{}/waiting",fx.worker_id),
        format!("/api/machines/{A}/processes"),format!("/api/machines/{A}/load"),"/api/unread".into(),"/api/needs".into(),
        format!("/api/chat?place=project:{other}"),format!("/api/chat?place=intent:{local}"),
        format!("/api/messages/{m}"),format!("/api/messages?ids={m}"),format!("/api/attachments/{file}"),
        format!("/api/lines/{line}/diff"),format!("/api/approvals/{approval}"),format!("/api/approvals/{approval}/request"),
        "/api/changes".into(),"/api/projects".into(),"/api/brief".into(),
    ];
    // Use a draft in their own project. Neither the draft state nor a
    // project mismatch can mask a missing delegation permission.
    let draft = draft_on(&s,&user,project);
    let before = task_row(&s,&user,fx.implement.as_str());
    for (name,token) in [("lead",&lead),("worker",&worker),("reader",&reader)] {
        let denied = run(&mut agent(pb,token,&["intent","delegate",&draft,"--machine",B]),1);
        assert!(denied.contains("intent.delegate"),"{name}: {denied}");
        for path in &paths {
            for port in [s.port,pb,pa] {
                let a = get(port,path,token);
                for secret in ["SECRET-A",&title,local,fx.worker_id.as_str()] {
                    assert!(path.contains(secret) || !a.body.contains(secret),"{name} {port} {path}");
                }
                match a.status {
                    401|403|404 => {}
                    200 if path == "/api/brief" => assert_ne!(port,pa),
                    200 => assert_eq!(a.json()["items"],json!([]),"{name} {port} {path}"),
                    status => panic!("{name} {port} {path}: {status}"),
                }
            }
        }
        for args in [
            &["task","add",local,"--line",fx.line.as_str(),"--kind","research","--title","x","--text","x"][..],
            &["agent","start",local,"spy","--harness","codex"],
            &["intent","delegate",local,"--machine",B],
            &["intent","add",other,"--title","x","--text","x"],
            &["intent","add",project,"--title","x","--text","x"],
            &["chat","post","--intent",local,"--to","teamlead","--text","x"],
        ] {
            run(&mut agent(pb,token,args),1);
        }
    }
    assert_eq!(task_row(&s,&user,fx.implement.as_str()),before);
    assert_eq!(ok(get(s.port,&format!("/api/intents/{draft}"),&user))["intent"]["state"],"draft");
    ok(post(s.port,&format!("/api/intents/{draft}/delegate"),&user,&json!({"machine":B})));
}

/// A line's machine pushes with its git, and the always-on one makes the copy with another: the
/// one that has none is named, and not the other.
#[test]
fn a_missing_git_is_said_of_the_machine_that_has_none() {
    use crate::copies::{a_line_on_b, code_until};
    let mut line = None;
    let (mut remote, fx) = Remote::with(|w| line = Some(a_line_on_b(w)));
    let line = line.unwrap();
    // It pushes by the path, not over ssh.
    configure(&remote.data, &json!({"machine_id": B, "machine_name": "second", "page_port": 0, "socket": fx.data.join("api.sock"), "mirrors": fx.data.join("mirror")}));
    let app = projects::project_dir(&remote.data, &fx.w.project).join("app");
    fs::create_dir_all(&app).unwrap();
    git(&app, &["init", "-q", "-b", "main"]);
    commit(&app, "a.txt", "1\n", "the base");
    git(&app, &["checkout", "-qb", "feat/x"]);
    commit(&app, "a.txt", "2\n", "work");
    // What is first on the PATH of each: a git that is not there, or nothing, and so the real one.
    let bins = [TempDir::new().unwrap(), TempDir::new().unwrap()];
    let [here, there] = bins.each_ref().map(|bin| format!("{}:{}", bin.path().display(), std::env::var("PATH").unwrap()));
    let missing = |bin: &TempDir| {
        fs::write(bin.path().join("git"), "#!/bin/sh\nexit 127\n").unwrap();
        fs::set_permissions(bin.path().join("git"), fs::Permissions::from_mode(0o755)).unwrap();
    };
    missing(&bins[0]);
    let s = Serve::with(&fx.data, &[("PATH", &here)]).unwrap();
    let (_fx, s, user) = settled_fx(fx, s);
    let says = |machine: &str| {
        let c = code_until(&s, &user, &line, |c| c["failed"]["kind"] == "no_git");
        assert_eq!((&c["failed"]["machine"], &c["machine"]["name"]), (&json!(machine), &json!("b")), "{c}");
    };
    remote.connect_with(&s, &there);
    says("here");
    remote.disconnect(&s, &user);
    fs::remove_file(bins[0].path().join("git")).unwrap();
    missing(&bins[1]);
    remote.connect_with(&s, &there);
    says("b");
}

use std::os::unix::net::{UnixListener,UnixStream};
use std::sync::mpsc::{channel,Receiver};
use std::net::Shutdown;

/// Only B goes through this socket. The test can keep its process answer
/// in flight or cut just its WebSocket, leaving both services running.
struct Link {
    path: PathBuf,
    stop: std::sync::mpsc::Sender<()>,
    bound: Receiver<UnixStream>,
    answers: Receiver<std::sync::mpsc::Sender<()>>,
    gate: std::sync::Arc<std::sync::Mutex<()>>,
    /// The next file asked for is cut in its middle.
    cut_file: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Link {
    fn new(remote:&Remote,s:&Serve) -> Self {
        use std::io::{BufRead,BufReader};
        let path = remote.data.join("link.sock");
        configure(&remote.data,&json!({"machine_id":B,"machine_name":"second","page_port":0,"socket":path}));
        let listener = UnixListener::bind(&path).unwrap();
        let socket = s.data.join("api.sock");
        let (links,bound) = channel();
        let (hold,answers) = channel();
        let gate = std::sync::Arc::new(std::sync::Mutex::new(()));
        let latch = gate.clone();
        let cut_file = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cut = cut_file.clone();
        let (stop,stopped) = channel();
        std::thread::spawn(move || {
            for client in listener.incoming() {
                if stopped.try_recv().is_ok() { break }
                let Ok(client) = client else { break };
                let (socket,links,hold,latch,cut) = (socket.clone(),links.clone(),hold.clone(),latch.clone(),cut.clone());
                std::thread::spawn(move || -> std::io::Result<()> {
                    let mut input = BufReader::new(client);
                    let mut line = String::new();
                    if input.read_line(&mut line)? == 0 { return Ok(()) }
                    let opening = line.starts_with("GET /api/v1/machine ");
                    if opening {
                        drop(latch.lock().unwrap());
                        if links.send(input.get_ref().try_clone()?).is_err() { return Ok(()) }
                    } else if line.starts_with("POST /api/v1/processes ") {
                        let (send,wait) = channel();
                        if hold.send(send).is_ok() { let _ = wait.recv(); }
                    }
                    let file = line.starts_with("GET /api/v1/read/api/attachments/");
                    let most = if file && cut.swap(false,std::sync::atomic::Ordering::SeqCst) { 4096 } else { u64::MAX };
                    let mut data = UnixStream::connect(socket)?;
                    data.write_all(line.as_bytes())?;
                    let mut back = input.get_ref().try_clone()?;
                    let reply = data.try_clone()?;
                    std::thread::spawn(move || {
                        let _ = std::io::copy(&mut std::io::Read::take(reply,most),&mut back);
                        let _ = back.shutdown(Shutdown::Both);
                    });
                    let _ = std::io::copy(&mut input,&mut data);
                    let _ = data.shutdown(Shutdown::Write);
                    Ok(())
                });
            }
        });
        Self {path,stop,bound,answers,gate,cut_file}
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // Dropping the listener needs to wake accept, too.
        let _ = self.stop.send(());
        let _ = UnixStream::connect(&self.path);
    }
}

pub(super) fn until(what:&str,mut fact:impl FnMut()->bool) {
    // SILENCE is also the longest wait between two tries of the link.
    let by = Instant::now()+workriver::link::SILENCE+Duration::from_secs(15);
    while !fact() {
        assert!(Instant::now()<by,"{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn two_links_one_cut() {
    let (mut remote,fx) = Remote::new();
    let (fx,mut s,user) = serve_fx(fx);
    let link = Link::new(&remote,&s);
    remote.connect(&s);
    let by = workriver::link::SILENCE;
    let first = link.bound.recv_timeout(by).unwrap();
    let pa = machine_port(&fx,&s);
    let (i,id) = delegate(&s,&user,fx.w.project.as_str());
    let dir = projects::project_dir(&remote.data,&fx.w.project);
    let (pb,token) = remote.launch(&s,&user,&id,&dir);
    let local = fx.team.intent.as_str();
    let far = line(pb,&token,&i,fx.w.remote.as_str());
    let add = |port,who:&str,intent:&str,title:&str,code| run(&mut agent(port,who,
        &["task","add",intent,"--line",if intent == local { fx.line.as_str() } else { &far },"--kind","research","--title",title,"--text","search"]),code);
    let port = s.port;
    let manager = &fx.teamlead;
    let (a,b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| add(pa,manager,local,"first on A",0));
        let b = add(pb,&token,&i,"first on B",0);
        (made(&a.join().unwrap(),"task "),made(&b,"task "))
    });
    assert_ne!(a,b);
    assert!(kept(pa,manager,&["1"],0).contains(&a));
    assert!(kept(pb,&token,&["2"],0).contains(&b));
    assert_eq!(task_row(&s,&user,&a)["title"],"first on A");
    assert_eq!(task_row(&s,&user,&b)["title"],"first on B");
    let read = send_request(port,"GET",&format!("/api/machines/{B}/processes"),&[("Authorization",&format!("Bearer {user}"))],None);
    let held = link.answers.recv_timeout(by).unwrap();
    // A can start a real worker, answer a request, write, close and sweep
    // while B's answer to an earlier request has not arrived.
    ok(get(port,&format!("/api/machines/{A}/processes"),&user));
    let worker = made(&run(&mut agent(pa,manager,&["agent","start",local,"helper","--harness","codex","--dir",fx.data.to_str().unwrap()]),0),"agent ");
    settled(&s,&user,&AgentId::parse(&worker).unwrap(),0);
    let (approval,_) = the_request(&fx);
    ok(post(port,&format!("/api/approvals/{approval}/answer"),&user,&json!({"option":"accept"})));
    add(pa,manager,local,"while held",0);
    ok(post(port,&format!("/api/agents/{worker}/close"),&user,&json!({"generation":1})));
    until("worker closed",|| agent_row(&s,&user,&worker)["state"]=="closed");
    let sweep = ok(post(port,&format!("/api/machines/{A}/sweep"),&user,&json!({"processes":[entry_json(&worker,999999)]})));
    let sid = sweep["sweep"]["id"].as_str().unwrap();
    until("A's sweep",|| !ok(get(port,&format!("/api/inputs/{sid}"),&user))["input"]["sweep"]["report"].is_null());
    let block = link.gate.lock().unwrap();
    first.shutdown(Shutdown::Both).unwrap();
    let mut raw = Vec::new();
    (&read).read_to_end(&mut raw).unwrap();
    assert_ne!(parse(&raw).status,200);
    assert!(add(pb,&token,&i,"while cut",4).contains("number 3"));
    add(pa,manager,local,"A still up",0);
    drop(block);
    assert_eq!(s.stdout.recv_timeout(by).unwrap(),format!("bound {B}"));
    let _same = link.bound.recv_timeout(by).unwrap();
    drop(held);
    let db = workriver::store::rusqlite::Connection::open(remote.data.join("agents/machine.sqlite")).unwrap();
    let recorded = |seq:i64| db.query_row("SELECT outcome IS NOT NULL FROM command WHERE seq=?1",[seq],|r|r.get::<_,bool>(0)).unwrap();
    until("B's saved command",|| recorded(3));
    let list = |port,who:&str,intent:&str| run(&mut agent(port,who,&["task","list",intent]),0);
    assert_eq!(list(pb,&token,&i).matches("while cut").count(),1);
    assert_eq!(agent_row(&s,&user,&id)["generation"],1);
    assert_eq!(list(pa,manager,local).matches("first on A").count(),1);

    // A machine restart replaces its own launches. A data restart
    // reconnects the two services with the same agents and command tables.
    remote.disconnect(&s,&user);
    remote.connect(&s);
    let next = settled(&s,&user,&AgentId::parse(&id).unwrap(),1);
    let launch:Value = serde_json::from_slice(&fs::read(remote.data.join("agents").join(&id).join("launch.json")).unwrap()).unwrap();
    assert_eq!(launch["generation"],2);
    let pb = launch["port"].as_u64().unwrap() as u16;
    assert_eq!(get(pb,"/api/brief",&token).status,401);
    assert_eq!(list(pb,&next,&i).matches("first on B").count(),1);
    assert_eq!(list(pa,manager,local).matches("A still up").count(),1);
    s.pair.child.kill().unwrap();
    s.pair.child.wait().unwrap();
    assert!(add(pb,&next,&i,"data down B",4).contains("number 4"));
    assert!(add(pa,manager,local,"data down A",4).contains("number 5"));
    s.pair.child = Serve::command(&fx.data).stdout(std::process::Stdio::null()).spawn().unwrap();
    until("both machines reconnected",|| recorded(4) && commands(&fx).query_row("SELECT outcome IS NOT NULL FROM command WHERE seq=5",[],|r|r.get::<_,bool>(0)).unwrap());
    assert_eq!(list(pb,&next,&i).matches("data down B").count(),1);
    assert_eq!(list(pa,manager,local).matches("data down A").count(),1);
}

fn repository(s:&Serve,user:&str,project:&str) -> String {
    let made = ok(post(s.port,&format!("/api/projects/{project}/repositories"),user,&json!({"name":"remote","source":{"kind":"remote","url":"https://example.org/remote.git"}})));
    made["repository"]["id"].as_str().unwrap().to_owned()
}

/// A line of the intent, made by its teamlead.
pub(super) fn line(port:u16,token:&str,intent:&str,repository:&str) -> String {
    made(&run(&mut agent(port,token,&["line","add",intent,"--title","work","--repository",repository,"--branch","feat/x","--base","main"]),0),"line ")
}

fn to_lead(s:&Serve,user:&str,intent:&str,text:&str) -> String {
    let sent = ok(post(s.port,"/api/chat/post",user,&json!({"place":format!("intent:{intent}"),"text":text,"to":"teamlead"})));
    sent["message"]["id"].as_str().unwrap().to_owned()
}

// The fake harness produces no output. Its receipt still identifies the
// start that took the message, on either machine.
fn taken_by(fx:&Fx,message:&str,lead:&str,generation:u64) {
    let db = store(fx);
    until("the fake harness took the message",|| db.query_row(
        "SELECT state='not_done' AND reason='no_output' AND generation=?3 FROM delivery WHERE thing_id=?1 AND agent_id=?2",
        workriver::store::rusqlite::params![message,lead,generation],|r|r.get::<_,bool>(0)).unwrap());
}

#[test]
fn message_reaches_the_always_on_teamlead() {
    let (fx,s,user) = served_up();
    let lead = fx.team.lead.id.as_str();
    let generation = agent_row(&s,&user,lead)["generation"].as_u64().unwrap();
    let message = to_lead(&s,&user,fx.team.intent.as_str(),"control");
    taken_by(&fx,&message,lead,generation);
}

#[test]
fn cut_after_choice_keeps_the_team_on_the_chosen_machine() {
    let (mut remote,fx) = Remote::new();
    let (fx,s,user) = serve_fx(fx);
    remote.connect(&s);
    let i = draft_on(&s,&user,fx.w.project.as_str());
    let path = format!("/api/intents/{i}");
    let delegate = |machine:&str| post(s.port,&format!("{path}/delegate"),&user,&json!({"machine":machine}));

    // Keep the connection open for the choice but prevent this service
    // from executing the order before we cut it.
    let pid = remote.child.as_ref().unwrap().id();
    assert!(System.signal_child(pid,libc::SIGSTOP).unwrap());
    ok(delegate(B));
    remote.disconnect(&s,&user);
    assert_eq!(ok(get(s.port,&path,&user))["intent"]["machine"],B);
    assert_eq!(delegate(A).code(),"work.intent_not_draft");
    remote.connect(&s);
    let id = lead_id(&s,&user,&i);
    assert_eq!(agent_row(&s,&user,&id)["machine"],B);
    let token = settled(&s,&user,&AgentId::parse(&id).unwrap(),0);
    let launch:Value = serde_json::from_slice(&fs::read(remote.data.join("agents").join(&id).join("launch.json")).unwrap()).unwrap();
    assert!(!s.data.join("agents").join(&id).exists());
    let pb = launch["port"].as_u64().unwrap() as u16;
    let worker = made(&run(&mut agent(pb,&token,&["agent","start",&i,"author","--harness","codex"]),0),"agent ");
    settled(&s,&user,&AgentId::parse(&worker).unwrap(),0);
    let generation = launch["generation"].as_u64().unwrap();
    taken_by(&fx,&to_lead(&s,&user,&i,"control"),&id,generation);

    remote.disconnect(&s,&user);
    let message = to_lead(&s,&user,&i,"while cut");
    let g = agent_row(&s,&user,&worker)["generation"].clone();
    ok(post(s.port,&format!("/api/agents/{worker}/close"),&user,&json!({"generation":g})));
    assert_ne!(agent_row(&s,&user,&worker)["state"],"closed");
    let state:String = store(&fx).query_row("SELECT state FROM delivery WHERE thing_id=?1",[&message],|r|r.get(0)).unwrap();
    assert_eq!(state,"waiting");
    remote.connect(&s);
    until("worker closed",|| agent_row(&s,&user,&worker)["state"]=="closed");
    taken_by(&fx,&message,&id,generation+1);
}

/// A cut keeps work on B. Its removal ends every role, including a blind
/// worker, without applying a command B had only kept or losing its receipt.
#[test]
fn removal_ends_the_second_team_and_leaves_its_kept_command_there() {
    let (mut remote,fx) = Remote::new();
    let (fx,s,user) = serve_fx(fx);
    let link = Link::new(&remote,&s);
    remote.connect(&s);
    let first = link.bound.recv_timeout(workriver::link::SILENCE).unwrap();
    let (i,id) = delegate(&s,&user,fx.w.project.as_str());
    let dir = projects::project_dir(&remote.data,&fx.w.project);
    let (pb,lead) = remote.launch(&s,&user,&id,&dir);
    let by_lead = |args:&[&str]| run(&mut agent(pb,&lead,args),0);
    let l = line(pb,&lead,&i,fx.w.remote.as_str());
    let task = made(&by_lead(&["task","add",&i,"--line",&l,"--kind","implement","--title","work","--text","work"]),"task ");
    let review = made(&by_lead(&["task","add",&i,"--line",&l,"--kind","review","--reviews",&task,"--blind","--title","check","--text","check"]),"task ");
    let worker = made(&by_lead(&["agent","start",&i,"author","--harness","codex"]),"agent ");
    remote.launch(&s,&user,&worker,&dir);
    let blind = made(&by_lead(&["task","assign",&review,"--new","reader","--harness","codex"]),&format!("task {review} assigned to agent "));
    remote.launch(&s,&user,&blind,&dir);
    let block = link.gate.lock().unwrap();
    first.shutdown(Shutdown::Both).unwrap();
    until("B cut",|| ok(get(s.port,"/api/machines",&user))["items"].as_array().unwrap().iter()
        .any(|m|m["id"]==B && m["connected"]==false));
    let add = ["agent","start",&i,"pending","--harness","codex"];
    let kept = run(&mut agent(pb,&lead,&add),4);
    assert!(kept.contains("number 6"),"{kept}");
    let receipt = || ok(get(pb,"/api/kept/6",&lead));
    let before = receipt();
    assert!(before["outcome"].is_null());
    for who in [&id,&worker,&blind] {
        assert_ne!(agent_row(&s,&user,who)["state"],"closed");
    }
    ok(post(s.port,&format!("/api/machines/{B}/remove"),&user,&json!({})));
    drop(block);
    until("B learnt of removal",|| get(pb,"/api/agents",&lead).status==410);
    assert_eq!(receipt(),before);
    assert_eq!(post(pb,&format!("/api/intents/{i}/agents"),&lead,&json!({"name":"late","harness":"codex"})).status,410);
    assert_eq!(get(pb,"/api/kept/7",&lead).status,404);
    let db = store(&fx);
    for who in [&id,&worker,&blind] {
        let a = agent_row(&s,&user,who);
        assert_eq!(a["machine"],B);
        assert_eq!(a["state"],"closed");
        assert_eq!(a["situation"]["row"],"machine_removed");
        assert_eq!(db.query_row("SELECT count(*) FROM token WHERE agent_id=?1 AND ended_at IS NULL",[who],|r|r.get::<_,i64>(0)).unwrap(),0);
    }
    assert_eq!(db.query_row("SELECT count(*) FROM agent WHERE intent_id=?1",[&i],|r|r.get::<_,i64>(0)).unwrap(),3);
    assert_eq!(post(s.port,&format!("/api/intents/{i}/start-again"),&user,&json!({})).code(),"work.machine_removed");
    let a = run(&mut agent(machine_port(&fx,&s),&fx.teamlead,&["task","add",fx.team.intent.as_str(),"--line",fx.line.as_str(),"--kind","research","--title","on A","--text","still here"]),0);
    assert_eq!(task_row(&s,&user,&made(&a,"task "))["title"],"on A");
}

/// B was connected at W12 but never got to run the team. W7 accounts for
/// the requested start even if X1 had not reached the claim before the cut.
#[test]
fn removal_fails_the_second_teams_waiting_start() {
    let (mut remote,fx) = Remote::new();
    let (fx,s,user) = serve_fx(fx);
    remote.connect(&s);
    let i = draft_on(&s,&user,fx.w.project.as_str());
    let path = format!("/api/intents/{i}");
    assert!(System.signal_child(remote.child.as_ref().unwrap().id(),libc::SIGSTOP).unwrap());
    ok(post(s.port,&format!("{path}/delegate"),&user,&json!({"machine":B})));
    remote.disconnect(&s,&user);
    ok(post(s.port,&format!("/api/machines/{B}/remove"),&user,&json!({})));
    let row = ok(get(s.port,&path,&user));
    assert_eq!(row["intent"]["machine"],B);
    let team = &row["team"];
    assert_eq!(team["machine"],B);
    assert_eq!(team["state"],"failed");
    assert_eq!(team["fail_reason"],json!({"kind":"machine_removed"}));
    assert_eq!(team["tried"],store(&fx).query_row("SELECT start_try FROM intent WHERE id=?1",[&i],|r|r.get::<_,i64>(0)).unwrap());
    let id = team["lead"].as_str().unwrap();
    let lead = agent_row(&s,&user,id);
    assert_eq!(lead["state"],"closed");
    assert_eq!(lead["start_again"],false);
    assert!(lead["removed_machine"].is_string());
    assert_eq!(post(s.port,&format!("{path}/start-again"),&user,&json!({})).code(),"work.machine_removed");
    assert!(!s.data.join("agents").join(id).exists());
}

/// One manager and three launches. A file may have rows from more than one
/// start. A and B can use the same row numbers in different files.
#[test]
fn move_back_real_links() {
    let (mut remote,fx) = Remote::new();
    let (fx,s,user) = serve_fx(fx);
    remote.connect(&s);
    let p = ok(post(s.port,"/api/projects",&user,&json!({"title":"moving","manager":{"harness":"codex"},"lead":{"harness":"codex"}})));
    let project = p["project"]["id"].as_str().unwrap();
    let pid = workriver::ids::ProjectId::parse(project).unwrap();
    let path = format!("/api/projects/{project}");
    let manager = || ok(get(s.port,&path,&user))["manager"].clone();
    let id = manager()["id"].as_str().unwrap().to_string();
    let agent = AgentId::parse(&id).unwrap();
    let output = format!("/api/agents/{id}/output");
    let change = format!("{path}/manager-machine");
    let mut rows = Vec::new();
    let mut receipts = Vec::new();
    for (g,machine,data) in [(1,A,&fx.data),(2,B,&remote.data),(3,A,&fx.data)] {
        if g>1 {
            ok(post(s.port,&format!("/api/agents/{id}/close"),&user,&json!({"generation":g-1})));
            until("closed through",|| manager()["closed_generation"]==g-1 && manager()["state"]=="closed");
            let target = json!({"machine":machine});
            assert_eq!(post(machine_port(&fx,&s),&change,&user,&target).status,404);
            ok(post(s.port,&change,&user,&target));
            assert_eq!(manager()["generation"],g-1);
            assert_eq!(manager()["id"],id);
            ok(post(s.port,&format!("{path}/start-again"),&user,&json!({})));
        }
        until("manager claimed",|| manager()["generation"]==g);
        let token = settled(&s,&user,&agent,g-1);
        let launch:Value = serde_json::from_slice(&fs::read(data.join("agents").join(&id).join("launch.json")).unwrap()).unwrap();
        assert_eq!(launch["generation"],g);
        assert_eq!(launch["dir"],json!(projects::manager_dir(data,&pid)));
        assert!(launch["resume"].is_null());
        let port = launch["port"].as_u64().unwrap() as u16;
        // Receipt 1 lives independently in A's and B's command tables.
        // The same manager sees A's again with its new token on return.
        if g < 3 {
            assert_eq!(get(port,"/api/kept/1",&token).status,404);
            let args = ["intent","add",project,"--title",machine,"--text","by this start"];
            let intent = made(&run(&mut super::agent(port,&token,&args),0),"intent ");
            receipts.push(intent);
        }
        let receipt = kept(port,&token,&["1"],0);
        assert!(receipt.contains(&receipts[if g == 2 { 1 } else { 0 }]));
        if g > 1 { assert!(!receipt.contains(&receipts[if g == 2 { 0 } else { 1 }])); }
        let row = || ok(get(s.port,&output,&user))["items"].as_array().unwrap().iter().find(|r|r["generation"]==g).cloned();
        until("a frame from this start",|| row().is_some());
        rows.push(row().unwrap());
        for r in &rows {
            let source = format!("file={}&generation={}",r["file"].as_str().unwrap(),r["generation"]);
            let raw = ok(get(s.port,&format!("{output}?raw=1&{source}"),&user));
            let single = ok(get(s.port,&format!("{output}?row={}&{source}",r["seq"]),&user));
            assert_eq!(single["item"]["generation"],r["generation"]);
            assert!(raw["items"].as_array().unwrap().contains(&single["item"]));
        }
    }
    remote.disconnect(&s,&user);
    assert_eq!(get(s.port,&format!("{output}?row={}&file={}&generation=2",rows[1]["seq"],rows[1]["file"].as_str().unwrap()),&user).code(),"machine.cut_off");
    assert!(ok(get(s.port,&output,&user))["items"].as_array().unwrap().contains(&rows[1]));
}

/// On another machine a message's file is fetched to it, by the same command. One cut in its
/// middle gives no path, and the same command fetches it. A message with a file sent while the
/// machine is cut off keeps its place before the next, and its file is there to fetch after.
#[test]
fn a_messages_file_reaches_the_second_machine() {
    let (mut remote,fx) = Remote::new();
    let (fx,s,user) = serve_fx(fx);
    let link = Link::new(&remote,&s);
    remote.connect(&s);
    let by = workriver::link::SILENCE;
    let first = link.bound.recv_timeout(by).unwrap();
    let (i,id) = delegate(&s,&user,fx.w.project.as_str());
    let dir = projects::project_dir(&remote.data,&fx.w.project);
    let (port,token) = remote.launch(&s,&user,&id,&dir);
    let sent = |text: &str,bytes: &[u8]| ok(crate::post_files(s.port,&user,&json!({"place":format!("intent:{i}"),"text":text,"to":"teamlead"}),&[("shot.png",bytes)]))["message"]["id"].as_str().unwrap().to_owned();
    let show = |m: &str| agent(port,&token,&["chat","show",m]);
    let copy = |bytes: &[u8]| super::outputs::kept_copy(&remote.data,&id,bytes,"png");

    let picture = vec![7; 1 << 16];
    let large = sent("a large one",&picture);
    link.cut_file.store(true,std::sync::atomic::Ordering::SeqCst);
    let out = show(&large).output().unwrap();
    let (text,error) = (String::from_utf8(out.stdout).unwrap(),String::from_utf8(out.stderr).unwrap());
    assert!(out.status.code() == Some(5) && text.ends_with("\n  | a large one\n"),"{text}");
    assert_eq!(error,"Files not fetched; run the same command to try again:\n  1. 65536 bytes image/png \"shot.png\": the file did not arrive whole\n");
    let files = remote.data.join("agents").join(&id).join("files");
    assert_eq!(fs::read_dir(&files).unwrap().count(),0);
    assert!(run(&mut show(&large),0).contains(&format!("\n     {}\n",copy(&picture))));
    assert_eq!(fs::read(copy(&picture)).unwrap(),picture);
    assert!(!s.data.join("agents").join(&id).join("files").exists(),"the copy is where the agent runs");
    taken_by(&fx,&large,&id,1);

    let block = link.gate.lock().unwrap();
    first.shutdown(Shutdown::Both).unwrap();
    until("B is cut off",|| !show(&large).output().unwrap().status.success());
    let (late,plain) = (sent("first, with a file",b"late"),to_lead(&s,&user,&i,"second, without"));
    drop(block);
    for m in [&late,&plain] { taken_by(&fx,m,&id,1); }
    let given = super::messages::prompts(&remote.data,&id);
    let at = |m: &str| given.iter().position(|p| p.contains(m)).unwrap();
    assert!(at(&late) < at(&plain),"{given:?}");
    assert!(given[at(&late)].contains(&format!("\n[workriver] Files: 1. `workriver chat show {late}` gives you your own copies.\n\nfirst, with a file")),"{given:?}");
    assert!(!given[at(&plain)].contains("Files: "),"{given:?}");
    run(&mut show(&late),0);
    assert_eq!(fs::read(copy(b"late")).unwrap(),b"late");
}
