use super::*;
use crate::{agents::{Event, Launch, Local, Report}, access::Secret, machine::Machine};
use workriver_sidecar::protocol::ToDaemon;

// A real child, held until the machine ends it. No harness or live account.
fn open(r: &Rig) -> Arc<Machine> {
    Machine::open_with(&r.data, 0, vec!["/bin/sh".into(), "-c".into(), "kill -STOP $$".into(), "sh".into()]).unwrap()
}

pub(crate) struct Child(Arc<Machine>, Launch);

impl Drop for Child {
    fn drop(&mut self) {
        let l = &self.1;
        self.0.sidecars.kill(&l.agent, l.generation);
        loop {
            if let Event::ChildExited { agent, generation, .. } = self.0.queue.next_report() {
                assert_eq!((agent, generation), (l.agent.clone(), l.generation));
                break
            }
        }
    }
}

pub(crate) fn start(r: &Rig, m: &Arc<Machine>, generation: u32) -> Child {
    start_as(r,m,generation,&r.w.manager)
}

fn launch(r: &Rig, generation: u32, who: &access::AgentRef) -> Launch {
    Launch {
        agent: who.id.clone(), generation, role: access::Role::Manager,
        project: r.w.project.clone(), intent: None, name: "manager".into(), harness: "codex".into(),
        harness_path: Some("/bin/sh".into()), model: None, dir: "/".into(), resume: None,
        agent_token: Secret::read(r.w.n.agent_token(who)).unwrap(), sidecar_token: Secret::sample(),
    }
}

#[test]
fn a_failed_spawn_never_grants_the_agent_a_local_write() {
    let r = Rig::new();
    let missing = r.w.n.data.join("absent");
    let m = Machine::open_with(&r.data,0,vec![missing.into_os_string()]).unwrap();
    let l = launch(&r,1,&r.w.manager);
    m.sidecars.start(l.clone(),&mut Vec::new());
    assert!(matches!(m.queue.next_report(),Event::Report { report:Report::Spawned(Err(_),_),.. }));
    r.rt.block_on(call(&m,request("POST",POST,&l.agent_token,"application/json",r.post()),401));
    assert!(m.sidecars.record().unwrap().pending().unwrap().is_none());
}

fn start_as(r: &Rig, m: &Arc<Machine>, generation: u32, who: &access::AgentRef) -> Child {
    let l = launch(r,generation,who);
    m.sidecars.start(l.clone(), &mut Vec::new());
    loop {
        match m.queue.next_report() {
            Event::Report { report: Report::Spawned(result, _), .. } => { result.unwrap(); break }
            Event::Swept(s) => panic!("launch failed: {:?}", s.failed),
            _ => {}
        }
    }
    Child(m.clone(), l)
}

#[test]
fn one_sender_does_not_hold_up_another_childs_send_or_close() {
    let r = Rig::new();
    let m = open(&r);
    let team = r.w.team("other");
    let [a,b,_other] = [(); 3].map(|_| {
        let (worker,_) = r.w.worker(&team,&model("claude",None));
        start_as(&r,&m,1,&worker)
    });
    m.sidecars.sender(&a.1.agent_token, |id,g| {
        assert!(m.sidecars.children_unlocked());
        let held = crate::agents::ActionId::launch(id,g);
        let matched = crate::agents::ActionId::launch(&b.1.agent,1);
        let locks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = locks.clone();
        m.sidecars.gate(crate::agents::sidecars::Gates {
            sweep_at: Some(Arc::new(move |point, action| {
                if point == "state_lock" {
                    assert_ne!(action, &held, "lookup would block on another child's state");
                    if action == &matched { seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
                }
            })),
            ..Default::default()
        });
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let send = || m.sidecars.sender(&b.1.agent_token, |id,g| (id.clone(),g));
                assert_eq!(send(),Some((b.1.agent.clone(),1)));
                m.sidecars.ending(&b.1.sidecar_token,&ToDaemon::Stopped {seq:1,reason:None,no_session:false});
                // A scan of running states must reach A here if it skipped A before B closed.
                assert_eq!(send(),None);
            });
        });
        assert_eq!(locks.load(std::sync::atomic::Ordering::Relaxed), 3, "both sends and the close observed");
    }).unwrap();
}

#[test]
fn one_sender_does_not_hold_up_another_childs_exit() {
    let r = Rig::new();
    let m = open(&r);
    let a = start(&r,&m,1);
    let (worker,_) = r.w.worker(&r.w.team("other"),&model("claude",None));
    let mut other = Some(start_as(&r,&m,1,&worker));
    let exited = m.sidecars.sender(&a.1.agent_token, |_,_| {
        // Fail before the lookup itself would deadlock on the sender's guard.
        if !m.sidecars.children_unlocked() { return false }
        drop(other.take()); // Signals the other child and waits for its exit report.
        true
    });
    assert_eq!(exited,Some(true));
    assert!(m.sidecars.sender(&a.1.agent_token,|_,_| ()).is_some());
}

#[test]
fn a_later_start_revokes_the_still_live_child() {
    if crate::alone::in_parent() { return }
    let r = Rig::new();
    let ready = r.w.n.data.join("ready");
    assert!(std::process::Command::new("mkfifo").arg(&ready).status().unwrap().success());
    // Drop the marker and close --lock-fd, but stay alive through the next spawn.
    let m = Machine::open_with(&r.data,0,vec![
        "/usr/bin/env".into(), "-i".into(), "/bin/bash".into(), "-c".into(),
        r#"eval "exec $3>&-" && : > "$1"; kill -STOP $$"#.into(), "sh".into(), ready.clone().into(),
    ]).unwrap();
    let first = start(&r,&m,1);
    std::fs::File::open(&ready).unwrap();
    let owns = |c: &Child| m.sidecars.sender(&c.1.agent_token,|_,g| g);
    assert_eq!(owns(&first),Some(1));
    let next = start(&r,&m,2);
    assert!(m.sidecars.child_pid(&first.1.agent,1).is_some());
    assert_eq!(owns(&next),Some(2));
    assert_eq!(owns(&first),None);
}

#[test]
fn the_child_owns_its_commands_across_a_cut_only_until_it_ends() {
    if crate::alone::in_parent() { return }
    let r = Rig::new();
    let m = open(&r);
    let who = |token: &Secret| m.sidecars.sender(token, |a,g| (a.clone(),g));
    let first = start(&r,&m,1);
    let old = first.1.agent_token.clone();
    let _up = m.connected();
    assert_eq!(who(&old), Some((r.w.manager.id.clone(),1)));
    assert_eq!(who(&first.1.sidecar_token), None);
    assert_eq!(who(&node::fixture_user(r.w.n.b).unwrap()), None);
    m.disconnected();
    assert!(who(&old).is_some());
    drop(first);
    assert!(who(&old).is_none());
    let next = start(&r,&m,2);
    assert!(who(&old).is_none());
    let closed = ToDaemon::Closed { seq: 1, outcome: Default::default() };
    m.sidecars.ending(&old,&closed);
    assert_eq!(who(&next.1.agent_token), Some((r.w.manager.id.clone(),2)));
    m.sidecars.ending(&next.1.sidecar_token,&closed);
    assert!(who(&next.1.agent_token).is_none());
    drop(next);
    m.sidecars.release_record();
    drop(m);
    let reopened = open(&r);
    assert!(reopened.sidecars.sender(&old, |_,_| ()).is_none());
}

use axum::{body::{Body, to_bytes}, extract::Request};
use hyper::service::Service;
use hyper_util::service::TowerToHyperService;

fn request(method: &str, path: &str, token: &Secret, media: &str, body: impl Into<Body>) -> Request {
    Request::builder().method(method).uri(path).header("host","localhost")
        .header("authorization",format!("Bearer {}", token.expose())).header("content-type",media)
        .header("x-workriver-command","not an identity").body(body.into()).unwrap()
}

async fn call(m: &Arc<Machine>, req: Request, status: u16) -> Value {
    let res = TowerToHyperService::new(http::sidecar::machine(m.clone())).call(req).await.unwrap();
    assert_eq!(res.status(),status);
    let bytes = to_bytes(res.into_body(),usize::MAX).await.unwrap();
    if status != 200 { return Value::Null }
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn the_machine_checks_each_agent_request_before_handling_it() {
    let r = Rig::new();
    let m = open(&r);
    let a = start(&r,&m,1);
    let service = TowerToHyperService::new(http::sidecar::machine(m.clone()));
    let status = |req: Request| r.rt.block_on(service.call(req)).unwrap().status().as_u16();
    let mut seen = Vec::new();
    for (method,path) in [("POST",POST),("GET","/api/kept/1"),("GET","/api/kept"),("GET","/api/agents")] {
        let req = |p: &str| request(method,p,&a.1.agent_token,"application/json","");
        let mut wrong = req(path);
        wrong.headers_mut().insert("host","elsewhere".parse().unwrap());
        let mut two = req(path);
        two.headers_mut().append("authorization","Bearer extra".parse().unwrap());
        seen.push([status(wrong),status(two),status(req(&format!("http://localhost{path}")))]);
    }
    assert_eq!(seen,[[400,401,400];4]);
    assert!(m.sidecars.record().unwrap().pending().unwrap().is_none());
}

#[test]
fn reads_refuse_bodies_even_before_a_link_is_available() {
    let r = Rig::new();
    let m = open(&r);
    let a = start(&r,&m,1);
    for path in ["/api/agents","/api/kept/1","/api/kept"] {
        for (name,value) in [("content-length","1"),("transfer-encoding","chunked")] {
            let mut req = request("GET",path,&a.1.agent_token,"","x");
            req.headers_mut().insert(name,value.parse().unwrap());
            r.rt.block_on(call(&m,req,400));
        }
    }
}

#[test]
fn both_storage_failures_are_logged_without_the_bearer() {
    use std::io::Seek;
    if crate::alone::in_parent() { return }
    let r = Rig::new();
    let m = open(&r);
    let a = start(&r,&m,1);
    let mut log = tempfile::tempfile().unwrap();
    tracing_subscriber::fmt().with_writer(log.try_clone().unwrap()).with_ansi(false)
        .with_max_level(tracing::Level::WARN).init();
    m.sidecars.release_record();
    for (method,path) in [("POST",POST),("GET","/api/kept/1")] {
        r.rt.block_on(call(&m,request(method,path,&a.1.agent_token,"application/json",""),503));
    }
    log.rewind().unwrap();
    let mut text = String::new();
    log.read_to_string(&mut text).unwrap();
    assert!(!text.contains(a.1.agent_token.expose()));
    assert_eq!(text.matches("the machine's record is closed").count(),2);
}

/// Cut off, a machine keeps commands. Told it was removed, it keeps no more; what it kept can
/// be read, with no answer made up.
#[test]
fn a_machine_told_it_was_removed_keeps_no_new_command() {
    let r = Rig::new();
    let m = open(&r);
    let a = start(&r,&m,1);
    let token = &a.1.agent_token;
    let post = || request("POST",POST,token,"application/json",r.post());
    let kept = || request("GET","/api/kept/1",token,"","");
    assert_eq!(r.rt.block_on(call(&m,post(),200)),json!({"kept":1}));
    let before = r.rt.block_on(call(&m,kept(),200));
    // The service's own machine is never removed: only its answer to one that was is needed.
    r.w.n.raw().execute("UPDATE machine SET state='removed'",[]).unwrap();
    let client = crate::link::client::Client::new(m.id.clone(),m.sidecars.record().unwrap());
    let (tx,mut openings) = tokio::sync::mpsc::unbounded_channel();
    m.sidecars.gate(crate::agents::sidecars::Gates {
        output: Some(Arc::new(move |at| if at == "opening" { let _ = tx.send(()); })), ..Default::default()
    });
    r.rt.block_on(async {
        tokio::select! {
            biased;
            _ = m.gone() => {}
            _ = async { openings.recv().await; openings.recv().await } => panic!("it opens again: it was not told that it was removed"),
            end = client.run(&m.socket,&[],Some(&m)) => panic!("the machine service stays up: {end:?}"),
            // Answered, the client opens no more: only this ends the wait when it told nobody.
            _ = tokio::time::sleep(crate::link::SILENCE) => panic!("nothing told the machine that it was removed"),
        }
    });
    r.rt.block_on(call(&m,post(),410));
    r.rt.block_on(call(&m,request("GET","/api/agents",token,"",""),410));
    assert_eq!(r.rt.block_on(call(&m,kept(),200)),before);
    assert!(before["outcome"].is_null() && before.get("blocked").is_none(), "{before}");
    r.rt.block_on(call(&m,request("GET","/api/kept/2",token,"",""),404));
}

/// The request passed the entry before the machine learnt it: the last check is where the
/// command would be kept.
#[test]
fn a_command_whose_body_was_read_before_the_removal_is_not_kept() {
    let r = Rig::new();
    let m = open(&r);
    let a = start(&r,&m,1);
    let told = Arc::downgrade(&m);
    m.sidecars.gate(crate::agents::sidecars::Gates {
        output: Some(Arc::new(move |at| if at == "body-received" { told.upgrade().unwrap().was_removed() })), ..Default::default()
    });
    r.rt.block_on(call(&m,request("POST",POST,&a.1.agent_token,"application/json",r.post()),410));
    assert!(m.sidecars.record().unwrap().pending().unwrap().is_none());
}

#[test]
fn only_business_writes_enter_the_table_and_only_the_sender_sees_them() {
    let r = Rig::new();
    let m = open(&r);
    let a = start(&r,&m,1);
    let token = &a.1.agent_token;
    let post = |path: &str,t: &Secret| request("POST",path,t,"application/json",r.post());
    let record = m.sidecars.record().unwrap();
    r.rt.block_on(async {
        let mut two = post(POST,token);
        two.headers_mut().append("authorization","Bearer extra".parse().unwrap());
        call(&m,two,401).await;
        call(&m,post(POST,&a.1.sidecar_token),401).await;
        call(&m,post(POST,&node::fixture_user(r.w.n.b).unwrap()),401).await;
        for path in ["/api/chat/read","/api/machines","/api/v1/command","/api/projects","/api/other"] {
            call(&m,post(path,token),404).await;
        }
        call(&m,post("/api/chat/post?agent=other",token),400).await;
        let path = format!("/api/tasks/{}/start",new_id());
        call(&m,request("POST",&path,token,"application/json",vec![0; (1<<20)+1]),413).await;
        assert!(record.pending().unwrap().is_none());
        assert_eq!(call(&m,post(POST,token),200).await,json!({"kept":1}));
        let (_,_,c) = record.pending().unwrap().unwrap();
        assert_eq!((&c.agent,c.generation,c.body),(&r.w.manager.id,1,r.post().into_bytes()));
        assert_eq!(call(&m,post(&path,token),200).await,json!({"kept":2}));
    });
    drop(a);
    let next = start(&r,&m,2);
    let kept = |n| request("GET",&format!("/api/kept/{n}"),&next.1.agent_token,"application/json","");
    let one = r.rt.block_on(call(&m,kept(1),200));
    assert_eq!(one["size"],r.post().len());
    assert_eq!(one["generation"],1);
    assert!(one.get("body").is_none());
    let mut other = record.pending().unwrap().unwrap().2;
    other.agent = crate::ids::AgentId::parse(&new_id()).unwrap();
    let n = record.keep(&other).unwrap();
    r.rt.block_on(call(&m,kept(n),404));
}

fn attachment(r: &Rig, bytes: &[u8]) -> Vec<u8> {
    let mut body = format!("--B\r\nContent-Disposition: form-data; name=\"post\"\r\n\r\n{}\r\n--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.bin\"\r\n\r\n", r.post()).into_bytes();
    body.extend(bytes);
    body.extend(b"\r\n--B--\r\n");
    body
}

const MULTIPART: &str = "multipart/form-data; boundary=B";

#[test]
fn a_kept_post_keeps_the_file_bytes_but_shows_only_the_filename() {
    let r = Rig::new();
    let m = open(&r);
    let a = start(&r,&m,1);
    let token = &a.1.agent_token;
    let bytes = attachment(&r,&[255,0,128]);
    let post = request("POST",POST,token,MULTIPART,bytes.clone());
    assert_eq!(r.rt.block_on(call(&m,post,200)),json!({"kept":1}));
    let kept = r.rt.block_on(call(&m,request("GET","/api/kept/1",token,"",""),200));
    assert_eq!(kept["filenames"],json!(["a.bin"]));
    assert_eq!(m.sidecars.record().unwrap().pending().unwrap().unwrap().2.body,bytes);
}

#[test]
fn queries_stream_the_message_and_list_with_the_agents_rights() {
    let r = Rig::new();
    let m = open(&r);
    let a = start(&r,&m,1);
    let w = &r.w;
    let text = "xyz".repeat(30000);
    let mut post: Value = serde_json::from_str(&r.post()).unwrap();
    post["text"] = json!(text);
    let answer = r.send(&r.head(1),&post.to_string(),200);
    let path = format!("/api/messages/{}",answer["recorded"].as_str().unwrap());
    projects::add_todo(w.n.b,&w.mc,&w.project,&projects::NewTodo { title:"a".into(),text:text.clone(),size:None }).unwrap();
    let list = format!("/api/projects/{}/todos?state=open", w.project);
    let token = &a.1.agent_token;
    let get = |p: &str| request("GET",p,token,"","");
    r.rt.block_on(async {
        call(&m,get(&path),503).await;
        let _up = m.connected();
        let brief = call(&m,get("/api/brief"),200).await;
        assert_eq!(brief["agent"]["id"],w.manager.id.as_str());
        call(&m,request("GET","/api/brief",&a.1.sidecar_token,"",""),401).await;
        let message = call(&m,get(&path),200).await;
        assert!(message["message"]["text"] == text);
        let todos = call(&m,get(&list),200).await;
        assert!(todos["items"][0]["text"] == text);
        // The page's alone: this service has no such route.
        let schedules = format!("/api/projects/{}/schedules", w.project);
        for page in ["/api/machines", &schedules, &format!("{schedules}/first?at=08:00&zone=UTC"), &format!("{schedules}/{}", workriver::ids::ScheduleId::new())] {
            call(&m,get(page),404).await;
        }
        call(&m,request("GET",&path,&a.1.sidecar_token,"",""),401).await;
        let mut wrong = get(&path);
        wrong.headers_mut().insert("host","elsewhere".parse().unwrap());
        call(&m,wrong,400).await;
        assert!(m.sidecars.record().unwrap().pending().unwrap().is_none());
    });
    let user = node::fixture_user(w.n.b).unwrap();
    let team = w.team("other");
    let (worker,_) = w.worker(&team,&model("claude",None));
    let denied = Secret::read(w.n.agent_token(&worker)).unwrap();
    let page = TowerToHyperService::new(http::data_router(r.entry.clone(),r.server.clone()));
    let response = r.rt.block_on(page.call(request("GET",&list,&denied,"",""))).unwrap();
    assert!(response.status().is_client_error());
    let old = token.clone();
    drop(a);
    // The data service still accepts this start. Only the machine saw its exit.
    for (p,t,status) in [(&list[..],&denied,response.status().as_u16()),(&path[..],&user,401),("/api/brief",&user,401),("/api/machines",&old,404),(POST,&old,404),(&path[..],&old,200)] {
        let mut s = UnixStream::connect(w.n.data.join("api.sock")).unwrap();
        write!(s,"GET /api/v1/read{p} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nAuthorization: Bearer {}\r\n\r\n",t.expose()).unwrap();
        Rig::answer(s,&Value::Null,status);
    }
    r.rt.block_on(call(&m,request("GET",&path,&old,"",""),401));
}

#[tokio::test]
async fn a_query_yields_before_eof_but_requires_exactly_the_announced_bytes() {
    use tokio::io::AsyncWriteExt;
    use http_body_util::BodyExt;
    for tail in [b"" as &[u8], b"bc", b"bcd"] {
        let (s,mut other) = tokio::net::UnixStream::pair().unwrap();
        other.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\na").await.unwrap();
        let mut body = http::response::stream(s).await.unwrap().into_body();
        assert_eq!(body.frame().await.unwrap().unwrap().into_data().unwrap(), "a");
        other.write_all(tail).await.unwrap();
        drop(other);
        let rest = to_bytes(body,100).await;
        if tail == b"bc" { assert_eq!(rest.unwrap(),"bc") } else { assert!(rest.is_err()) }
    }
}

pub(crate) fn pair() -> (Rig, Arc<Machine>) {
    let mut r = Rig::unbound();
    let m = open(&r);
    r.table = m.sidecars.record().unwrap().identity().unwrap();
    r.bind();
    (r,m)
}

fn walk(r: &Rig, m: &Arc<Machine>) -> tokio::task::JoinHandle<()> {
    r.rt.spawn(m.clone().output(r.table.clone(),m.link.subscribe()))
}

#[test]
fn the_first_online_post_waits_for_its_saved_answer() {
    let (r,m) = pair();
    let a = start(&r,&m,1);
    let token = &a.1.agent_token;
    let (tx,rx) = mpsc::channel();
    m.sidecars.gate(crate::agents::sidecars::Gates {
        output: Some(Arc::new(move |event| {
            if matches!(event, "body-received" | "kept" | "chose-command" | "command 1" | "stored-answer") {
                tx.send(event.to_owned()).unwrap();
            }
        })),
        ..Default::default()
    });
    let _up = m.connected();
    let sender = walk(&r,&m);
    let post = |body| r.rt.block_on(call(&m,request("POST",POST,token,"application/json",body),200));
    let saved = |n| m.sidecars.record().unwrap().kept(&a.1.agent,n).unwrap().unwrap()["outcome"].clone();
    let one = post(r.post());
    assert!(one["recorded"].is_string(),"{one}");
    assert_eq!(saved(1),one);
    assert!(rx.try_iter().eq(["body-received","kept","chose-command","command 1","stored-answer"]));
    assert_eq!(r.state(),(1,1,1));
    let two = post("{".into());
    assert!(two["refused"].is_string(),"{two}");
    assert_eq!(saved(2),two);
    assert_eq!(r.notices(2,a.1.agent.as_str(),None),0);
    sender.abort();
}

#[test]
fn unregistered_table_leaves_the_command_undecided() {
    let r = Rig::unbound();
    r.send(&r.head(1),&r.post(),503);
    assert_eq!(r.state(),(0,0,0));
    r.bind();
    r.send(&r.head(1),&r.post(),200);
    assert_eq!(r.state(),(1,1,1));
}

#[test]
fn a_lost_online_refusal_keeps_the_head_and_its_one_notice() {
    let (r,m) = pair();
    let a = start(&r,&m,1);
    let token = &a.1.agent_token;
    let (tx,rx) = mpsc::channel();
    let (go,wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    r.server.gates.command_test.set(Box::new(move |n,stage,code| {
        if stage == "end" && n == 1 {
            tx.send(code).unwrap();
            let _ = wait.lock().unwrap().recv();
        }
    })).ok().unwrap();
    let (saved,done) = mpsc::channel();
    m.sidecars.gate(crate::agents::sidecars::Gates {
        output: Some(Arc::new(move |event| if event == "saved 2" { saved.send(()).unwrap() })),
        ..Default::default()
    });
    let _up = m.connected();
    let sender = walk(&r,&m);
    let req = request("POST",POST,token,"application/json","{");
    let machine = m.clone();
    let first = r.rt.spawn(async move { call(&machine,req,200).await });
    assert_eq!(rx.recv().unwrap(),200);
    let second = request("POST",POST,token,"application/json",r.post());
    assert_eq!(r.rt.block_on(call(&m,second,200)),json!({"kept":2}));
    assert_eq!(r.notices(1,a.1.agent.as_str(),None),0);
    m.disconnected();
    assert_eq!(r.rt.block_on(first).unwrap(),json!({"kept":1}));
    assert_eq!(m.sidecars.record().unwrap().pending().unwrap().unwrap().0,1);
    go.send(()).unwrap();
    let _again = m.connected();
    assert_eq!(rx.recv().unwrap(),200);
    assert_eq!(r.notices(1,a.1.agent.as_str(),None),1);
    go.send(()).unwrap();
    done.recv().unwrap();
    assert_eq!(r.state(),(2,1,1));
    sender.abort();
}

fn row(r: &Rig) -> crate::store::machine::Command {
    crate::store::machine::Command {
        agent:r.w.manager.id.clone(),generation:1,method:"POST".into(),path:POST.into(),
        operation:POST.into(),content_type:Some("application/json".into()),filenames:vec![],body:r.post().into_bytes(),
    }
}

#[test]
fn a_refusal_is_replayed_when_the_waiting_caller_leaves() {
    let (r,m) = pair();
    let _up = m.connected();
    let mut cmd = row(&r);
    cmd.body = b"{".to_vec();
    let receipt = m.keep(&cmd).unwrap();
    let record = m.sidecars.record().unwrap();
    let original = record.pending().unwrap().unwrap();
    let (tx,rx) = mpsc::channel();
    let (go,wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let end = tx.clone();
    r.server.gates.command_test.set(Box::new(move |n,stage,code| {
        if n == 1 && stage == "end" {
            let _ = end.send(Some(code));
            let _ = wait.lock().unwrap().recv();
        }
    })).ok().unwrap();
    // A premature save must also wake the test waiting for the replay.
    m.sidecars.gate(crate::agents::sidecars::Gates {
        output: Some(Arc::new(move |event| if event == "saved 1" { let _ = tx.send(None); })),
        ..Default::default()
    });
    let sender = walk(&r,&m);
    assert_eq!(rx.recv().unwrap(),Some(200));
    assert_eq!(r.notices(1,cmd.agent.as_str(),None),0);
    drop(receipt);
    go.send(()).unwrap();
    assert_eq!(rx.recv().unwrap(),Some(200));
    assert_eq!(record.pending().unwrap(),Some(original));
    assert_eq!(r.notices(1,cmd.agent.as_str(),None),1);
    go.send(()).unwrap();
    assert_eq!(rx.recv().unwrap(),None);
    assert!(record.kept(&cmd.agent,1).unwrap().unwrap()["outcome"]["refused"].is_string());
    assert!(record.pending().unwrap().is_none());
    sender.abort();
}

#[test]
fn a_cut_after_an_online_refusal_keeps_it_pending_for_one_notice() {
    cut_after_answer(true);
}

#[test]
fn a_cut_after_an_online_success_still_saves_it_once() {
    cut_after_answer(false);
}

fn cut_after_answer(refused: bool) {
    let (r,m) = pair();
    let _up = m.connected();
    let mut cmd = row(&r);
    if refused { cmd.body = b"{".to_vec(); }
    let receipt = m.keep(&cmd).unwrap();
    let record = m.sidecars.record().unwrap();
    let original = record.pending().unwrap().unwrap();
    let (tx,rx) = mpsc::channel();
    let machine = Arc::downgrade(&m);
    let cut = std::sync::OnceLock::new();
    m.sidecars.gate(crate::agents::sidecars::Gates {
        output: Some(Arc::new(move |event| match event {
            "answered" => { cut.get_or_init(|| machine.upgrade().unwrap().disconnected()); }
            "left" | "saved 1" => { let _ = tx.send(event.to_owned()); }
            _ => {}
        })), ..Default::default()
    });
    let sender = walk(&r,&m);
    assert_eq!(r.rt.block_on(receipt.answer()),json!({"kept":1}));
    let event = rx.recv().unwrap();
    assert_eq!(r.notices(1,cmd.agent.as_str(),None),0);
    if refused {
        assert_eq!(event,"left");
        assert_eq!(record.pending().unwrap(),Some(original));
        let _again = m.connected();
        assert_eq!(rx.recv().unwrap(),"saved 1");
        assert_eq!(r.notices(1,cmd.agent.as_str(),None),1);
        assert!(record.kept(&cmd.agent,1).unwrap().unwrap()["outcome"]["refused"].is_string());
    } else {
        assert_eq!(event,"saved 1");
        assert_eq!(r.state(),(1,1,1));
        assert!(record.kept(&cmd.agent,1).unwrap().unwrap()["outcome"]["recorded"].is_string());
    }
    assert!(record.pending().unwrap().is_none());
    sender.abort();
}

#[test]
fn a_cut_after_saving_cannot_change_the_answer_already_given() {
    let (r,m) = pair();
    let _up = m.connected();
    let (tx,rx) = mpsc::channel();
    m.sidecars.gate(crate::agents::sidecars::Gates {
        output: Some(Arc::new(move |event| if event == "saved 1" { tx.send(()).unwrap() })),
        ..Default::default()
    });
    let receipt = m.keep(&row(&r)).unwrap();
    let sender = walk(&r,&m);
    rx.recv().unwrap();
    m.disconnected();
    assert!(r.rt.block_on(receipt.answer())["recorded"].is_string());
    sender.abort();
}

mod transfer;

#[test]
fn expired_upload_and_etag() {
    use std::time::{Duration, SystemTime};
    use workriver_unit::seeded;
    if crate::alone::in_parent() { return }
    let r = Rig::new();
    let b = r.w.n.b;
    let page = TowerToHyperService::new(http::data_router(r.entry.clone(), r.server.clone()));
    let start = SystemTime::now();
    seeded::start(1, start);
    let user = access::sign_in(b).unwrap();
    let upload = attachment(&r, b"hello");
    let sent = r.rt.block_on(page.call(request("POST", POST, &user, MULTIPART, upload.clone()))).unwrap();
    assert_eq!(sent.status(), 200);
    let file: String = b.read(|v| Ok::<_, Fault>(v.conn().query_row("SELECT id FROM attachment", [], |row| row.get(0)).unwrap())).unwrap();
    let path = format!("/api/attachments/{file}");
    let get = || request("GET", &path, &user, "", "");
    let bytes = r.rt.block_on(page.call(get())).unwrap();
    assert_eq!(bytes.status(), 200);
    let cached = || {
        let mut req = get();
        req.headers_mut().insert("if-none-match", bytes.headers()["etag"].clone());
        r.rt.block_on(page.call(req)).unwrap().status()
    };
    assert_eq!(cached(), 304);

    // The budget sees a live session. Time advances only as the body is read.
    let end = start + Duration::from_secs(30 * 86400);
    seeded::set(end - Duration::from_secs(1));
    let body = Body::from_stream(futures_util::stream::once(async move {
        seeded::set(end);
        Ok::<_, std::io::Error>(upload)
    }));
    let before = r.state();
    let answer = r.rt.block_on(page.call(request("POST", POST, &user, MULTIPART, body))).unwrap();
    assert_eq!(seeded::now(), Some(end));
    assert_eq!(answer.status(), 401);
    assert_eq!(r.state(), before);
    assert_eq!(cached(), 401);
    seeded::stop();
}

fn stream_at(r: &Rig, now: std::time::SystemTime) -> (Secret, axum::body::BodyDataStream) {
    use futures_util::StreamExt;
    workriver_unit::seeded::start(1, now);
    let user = access::sign_in(r.w.n.b).unwrap();
    let page = TowerToHyperService::new(http::data_router(r.entry.clone(), r.server.clone()));
    let response = r.rt.block_on(page.call(request("GET", "/api/changes", &user, "", ""))).unwrap();
    assert_eq!(response.status(), 200);
    let mut stream = response.into_body().into_data_stream();
    let opened = r.rt.block_on(stream.next()).unwrap().unwrap();
    assert!(opened.starts_with(b"event: stream"));
    (user, stream)
}

#[test]
fn reset_ends_a_stream_before_its_next_notice() {
    use futures_util::{FutureExt, StreamExt};
    let r = Rig::new();
    let user = access::sign_in(r.w.n.b).unwrap();
    let page = TowerToHyperService::new(http::data_router(r.entry.clone(), r.server.clone()));
    // Freeze the stream's clock, leaving the socket's own deadline alone.
    let clock = tokio::runtime::Builder::new_current_thread().enable_time().start_paused(true).build().unwrap();
    let mut stream = clock.block_on(async {
        let response = page.call(request("GET", "/api/changes", &user, "", "")).await.unwrap();
        assert_eq!(response.status(), 200);
        let mut stream = response.into_body().into_data_stream();
        assert!(stream.next().await.unwrap().unwrap().starts_with(b"event: stream"));
        stream
    });
    r.rt.block_on(crate::link::client::password(&r.w.n.data.join("api.sock"), "case", "synthetic fixture phrase")).unwrap();
    clock.block_on(async {
        assert!(stream.next().now_or_never().is_none(), "reset woke the stream before its next check");
        let before = tokio::time::Instant::now();
        r.entry.changes.publish("work");
        assert!(stream.next().await.is_none(), "a notice escaped after reset");
        assert_eq!(tokio::time::Instant::now(), before, "needed a keepalive to end the stream");
    });
}

#[test]
fn idle_stream_ends_without_traffic() {
    use futures_util::StreamExt;
    use std::time::{Duration, SystemTime};
    if crate::alone::in_parent() { return }
    let r = Rig::new();
    let start = SystemTime::now();
    let (_, mut stream) = stream_at(&r, start);
    workriver_unit::seeded::set(start + Duration::from_secs(30 * 86400));
    r.rt.block_on(async {
        // One product keepalive (15 seconds) plus the scheduling margin.
        let end = tokio::time::timeout(Duration::from_secs(17), stream.next()).await.expect("EOF at the idle check");
        assert!(end.is_none(), "an expired stream sent another event");
    });
    workriver_unit::seeded::stop();
}

#[test]
fn another_tab_extends_a_stream() {
    use futures_util::StreamExt;
    use std::time::{Duration, SystemTime};
    use workriver_unit::seeded;
    if crate::alone::in_parent() { return }
    let r = Rig::new();
    let start = SystemTime::now();
    let day = Duration::from_secs(86400);
    r.rt.block_on(crate::link::client::password(&r.w.n.data.join("api.sock"), "case", "synthetic fixture phrase")).unwrap();
    let (user, mut stream) = stream_at(&r, start);
    seeded::set(start + day * 29);
    let page = TowerToHyperService::new(http::data_router(r.entry.clone(), r.server.clone()));
    let other = r.rt.block_on(page.call(request("GET", "/api/session", &user, "", ""))).unwrap();
    assert_eq!(other.status(), 200);
    seeded::set(start + day * 31);
    r.entry.changes.publish("projects");
    let notice = r.rt.block_on(stream.next()).unwrap().unwrap();
    assert!(notice.starts_with(b"event: change"));
    // A pending notice is checked when given, and giving it on day 31
    // did not advance last use past the other tab's request on day 29.
    r.entry.changes.publish("work");
    seeded::set(start + day * 59);
    assert!(r.rt.block_on(stream.next()).is_none());
    seeded::stop();
}

#[test]
fn other_port_cannot_act() {
    use crate::access::password::VERIFIES;
    use std::sync::atomic::Ordering::Relaxed;
    if crate::alone::in_parent() { return }
    let r = Rig::new();
    let secret = "synthetic fixture phrase";
    r.rt.block_on(crate::link::client::password(&r.w.n.data.join("api.sock"), "case", secret)).unwrap();
    let page = TowerToHyperService::new(http::data_router(r.entry.clone(), r.server.clone()));
    let input = json!({"name":"case", "password":secret}).to_string();
    let sessions = || r.w.n.b.read(|v| Ok::<_, Fault>(
        v.conn().query_row("SELECT count(*) FROM session", [], |row| row.get::<_, i64>(0)).unwrap()
    )).unwrap();
    let before = sessions();
    let send = |media: &[&str], body: Body| {
        let mut req = Request::builder().method("POST").uri("/api/sign-in")
            .header("host", "localhost").header("origin", "http://localhost:8123");
        for &m in media { req = req.header("content-type", m); }
        r.rt.block_on(page.call(req.body(body).unwrap())).unwrap().status()
    };
    for media in [&[][..], &["text/plain"], &["application/x-www-form-urlencoded"], &["application/jsonx"], &["application/json", "text/plain"]] {
        assert_eq!(send(media, Body::from(input.clone())), 415);
    }
    let unread = Body::from_stream(futures_util::stream::poll_fn::<Result<String, std::io::Error>, _>(
        |_| panic!("read a non-JSON body")
    ));
    assert_eq!(send(&["text/plain"], unread), 415);
    assert_eq!(VERIFIES.load(Relaxed), 0);
    let preflight = Request::builder().method("OPTIONS").uri("/api/sign-in").header("host", "localhost")
        .header("origin", "http://localhost:8123").header("access-control-request-method", "POST")
        .header("access-control-request-headers", "content-type").body(Body::empty()).unwrap();
    let reply = r.rt.block_on(page.call(preflight)).unwrap();
    assert!(!reply.headers().contains_key("access-control-allow-origin"));
    assert_eq!(sessions(), before);
    assert_eq!(send(&["application/json; charset=utf-8"], Body::from(input)), 200);
    assert_eq!(sessions(), before + 1);
    assert_eq!(VERIFIES.load(Relaxed), 1);
}
