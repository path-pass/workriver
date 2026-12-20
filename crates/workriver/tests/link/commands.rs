//! An agent's local HTTP request, through the two services and their real stores.
use super::*;
use serde_json::Value;
use std::os::unix::net::UnixStream;

struct Agent<'a> {
    data: &'a Path,
    port: u16,
    id: &'a AgentId,
}

impl Agent<'_> {
    fn request(&self, path: &str, body: Option<Value>) -> TcpStream {
        // Use this launch's credential only for this connection. A new
        // machine start must have issued a new one before lookup works.
        let token: String = ro(self.data).query_row("SELECT secret FROM token WHERE agent_id=?1
            AND kind='agent' AND ended_at IS NULL", [self.id.as_str()], |r| r.get(0)).unwrap();
        Case::request(self.port, if body.is_some() { "POST" } else { "GET" }, path, &token, body)
    }

    fn kept(&self, n: i64) -> Value {
        let (status, row) = Case::response(self.request(&format!("/api/kept/{n}"),None));
        assert_eq!(status,200);
        assert_eq!(row["seq"],n);
        row
    }

    fn check_post(&self, n: i64, text: &str) -> Value {
        let (count, id, author, deliveries): (i64,String,String,i64) = ro(self.data).query_row(
            "SELECT count(*),id,author,(SELECT count(*) FROM delivery WHERE thing_id=m.id)
             FROM message m WHERE text=?1", [text], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
        assert_eq!((count,author.as_str(),deliveries),(1,self.id.as_str(),1));
        let result = json!({"seq":n,"recorded":id});
        assert_eq!(self.kept(n)["outcome"],result);
        result
    }
}

fn record(root: &Path) -> workriver::store::rusqlite::Connection {
    use workriver::store::rusqlite::{Connection,OpenFlags};
    Connection::open_with_flags(root.join("machine/agents/machine.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap()
}

fn local(root: &Path) -> (i64,i64) {
    record(root).query_row("SELECT count(*),count(outcome) FROM command",[],|r| Ok((r.get(0)?,r.get(1)?))).unwrap()
}

fn position(data: &Path) -> (i64, i64) {
    ro(data).query_row("SELECT command_seq,(SELECT count(*) FROM message WHERE text='first post')
        FROM machine WHERE id=?1",[node::A],|r| Ok((r.get(0)?,r.get(1)?))).unwrap()
}

// Only command sockets pass through here. Never intercept an opening or a credential.
struct Request {
    caller: UnixStream,
    head: String,
    body: Vec<u8>,
    identity: Value,
}

impl Request {
    fn take(run: &Run, root: &Path, relay: &UnixListener, seq: i64, kept: bool) -> Self {
        use std::io::{BufRead,BufReader};
        relay.set_nonblocking(true).unwrap();
        let mut s = BufReader::new(run.until("command at relay",End::TestAction,|| {
            let log = output::trace(root);
            assert!(!log.contains(&format!("saved {seq}\n")),"answered without the relay");
            incoming(relay)
        }));
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") { assert_ne!(s.read_line(&mut head).unwrap(),0); }
        let field = |name| head.lines().find_map(|l| l.strip_prefix(name)).unwrap();
        let identity: Value = serde_json::from_str(field("x-workriver-command: ")).unwrap();
        assert_eq!(identity["seq"],seq);
        assert_eq!(identity["kept"],kept);
        let mut body = vec![0;field("Content-Length: ").parse().unwrap()];
        s.read_exact(&mut body).unwrap();
        Self { caller:s.into_inner(), head,body,identity }
    }

    fn send(&self, data: &Path, n: usize) -> UnixStream {
        let mut s = UnixStream::connect(data.join("api.sock")).unwrap();
        s.write_all(self.head.as_bytes()).unwrap();
        s.write_all(&self.body[..n]).unwrap();
        s
    }

    fn answer(&mut self, mut s: UnixStream, status: u16) -> String {
        let raw = response(&mut s,status);
        self.caller.write_all(raw.as_bytes()).unwrap();
        self.caller.shutdown(std::net::Shutdown::Write).unwrap();
        raw.split_once("\r\n\r\n").unwrap().1.to_owned()
    }
}

fn response(s: &mut UnixStream, status: u16) -> String {
    let mut raw = String::new();
    s.read_to_string(&mut raw).unwrap();
    assert!(raw.starts_with(&format!("HTTP/1.1 {status} ")),"{raw}");
    raw
}

fn stop_data(run: &mut Run, root: &Path, port: u16) {
    run.data.take().unwrap().kill();
    output::reached(run,root,"left\n");
    assert_eq!(upgrade_status(port,Some(access::Secret::sample().expose())),503);
}

fn reopen(run: &mut Run, root: &Path, port: u16, point: &str) {
    run.data = Some(Service::start(root,"--link-data-service",port,point));
    run.until("data reopened",End::TestAction,|| root.join("reopened").exists().then_some(()));
}

fn notices(data: &Path, intent: &IntentId, to: &AgentId, seq: Option<i64>) {
    let db = ro(data);
    let mut q = db.prepare("SELECT m.text,m.author,m.recipient,m.intent_id,m.thread_root,d.agent_id FROM message m
        LEFT JOIN delivery d ON d.thing_id=m.id WHERE m.text LIKE '%workriver kept %'").unwrap();
    let mut rows = q.query([]).unwrap();
    if let Some(n) = seq {
        let r = rows.next().unwrap().expect("one refusal notice");
        assert_eq!(r.get::<_,String>(0).unwrap(),format!("Command {n} was refused. See workriver kept {n}."));
        assert_eq!(r.get::<_,String>(1).unwrap(),"system");
        assert_eq!(r.get::<_,String>(2).unwrap(),format!("agent:{to}"));
        assert_eq!(r.get::<_,String>(3).unwrap(),intent.as_str());
        assert_eq!(r.get::<_,Option<String>>(4).unwrap(),None);
        assert_eq!(r.get::<_,String>(5).unwrap(),to.as_str());
    }
    assert!(rows.next().unwrap().is_none());
}

pub(super) fn page(c: &mut Case, root: &Path, server: &workriver::link::server::Server, x: &AgentId) {
    c.post(x,"released");
    wait_for_agent(c,x,1,"turn waiting for release",End::Input,|s|s==AgentState::Working);
    let binding = server.bound(&c.n.me).unwrap();
    let paused = root.join("pause").exists();
    if paused {
        let absent = AgentId::parse(&workriver_unit::new_id()).unwrap();
        workriver::dev::serve::seed_pause(c.b(),&node::mid(node::B),&absent,1).unwrap();
    }
    c.port = c.node.as_ref().unwrap().addr().port();
    let code = c.ok("POST","/api/codes",&c.user_token(),None);
    let login = c.ok("POST","/api/sign-in","",Some(json!({"code":code["code"]})));
    let session = login["token"].as_str().unwrap();
    let projects = c.ok("GET","/api/projects",session,None);
    let (status,result) = c.http("POST","/api/machines",session,Some(json!({"id":node::C,"name":"third"})));
    if paused {
        let why = access::older(c.b()).expect("work paused");
        assert_eq!(projects["older"],json!({"code":"older.start","params":{"machine":"b"}}));
        assert_eq!(status,503);
        assert_eq!(result["refused"],json!({"kind":"unavailable","code":"older.start","params":{"machine":"b"},"message":why.text()}));
    } else { assert_eq!(status,200); }
    fs::write(root.join("prepared"),"").unwrap();
    c.until("output stored",End::TestAction,|| {
        assert!(Arc::ptr_eq(&binding,&server.bound(&c.n.me).expect("pause lost the link")));
        root.join("copied").exists().then_some(())
    });
    if paused {
        c.ok("POST",&format!("/api/machines/{}/remove",node::B),session,None);
        assert!(access::older(c.b()).is_none());
    }
    loop { std::thread::park(); }
}

pub(super) fn interrupt(run: &mut Run, root: &Path, data: &Path, port: u16, gate: UnixListener, point: &str, cut: Option<&str>) {
    let names = Names::read(data);
    let x = Agent { data, port, id: names.x.as_ref().unwrap() };
    let read = format!("/api/intents/{}", names.intent);
    assert_eq!(Case::response(x.request(&read,None)).0, 200, "agent read through the machine");
    let post = |text: &str| x.request("/api/chat/post",Some(json!({
        "place":format!("intent:{}",names.intent),"to":"teamlead","text":text
    })));
    let lead = Agent { data, port, id: &names.lead };
    let offline = cut.is_some();
    if point=="KPause" {
        for (n,text) in [(1,"first post"),(2,"last post")] {
            let reply = Case::response(post(text));
            if offline {
                assert_eq!(reply,(200,json!({"kept":n})));
                assert!(x.kept(n)["outcome"].is_null());
            } else { assert_eq!(reply,(200,x.check_post(n,text))); }
        }
        let output = output::copy(data);
        let copied = || output.query_row("SELECT count(*) FROM output WHERE agent_id=?1 AND body LIKE '%\"hi\"%'",
            [x.id.as_str()],|r|r.get::<_,i64>(0)).unwrap();
        assert_eq!(copied(),0);
        fs::write(root.join("machine/agents").join(x.id.as_str()).join("release"),"").unwrap();
        run.until("a page copied during the turn",End::Event,|| {
            let log = output::trace(root);
            assert!(!log.contains("failed ") && !log.contains("left\n"),"{log}");
            (copied()>0).then_some(())
        });
        if offline {
            assert!(output::trace(root).contains("data-end 1 503"));
            assert_eq!(local(root),(2,0));
            assert_eq!(position(data),(0,0));
            assert_eq!(Case::response(x.request(&read,None)).0,200);
        }
        fs::write(root.join("copied"),"").unwrap();
        let log = output::reached(run,root,"saved 2\n");
        assert_eq!(log.lines().filter(|l|l.starts_with("data-committed ")).collect::<Vec<_>>(),
            ["data-committed 1 0","data-committed 2 0"]);
        x.check_post(1,"first post");
        x.check_post(2,"last post");
        notices(data,&names.intent,x.id,None);
        return
    }
    if point=="KMark" {
        let relay = UnixListener::bind(root.join("relay")).unwrap();
        let caller = post("first post");
        let mut first = Request::take(run,root,&relay,1,false);
        let original = first.identity["mark"].as_str().unwrap().to_owned();
        let mark: String = record(root).query_row("SELECT mark FROM command WHERE seq=1",[],|r|r.get(0)).unwrap();
        assert_eq!(original,mark);
        if !offline {
            let answer = first.answer(first.send(data,first.body.len()),200);
            let result = Case::response(caller);
            assert_eq!(result,(200,x.check_post(1,"first post")));
            assert_eq!(response(&mut first.send(data,first.body.len()),200).split_once("\r\n\r\n").unwrap().1,answer);
            let caller = post("first post");
            let mut second = Request::take(run,root,&relay,2,false);
            assert_eq!(first.body,second.body);
            assert_ne!(second.identity["mark"],original);
            second.answer(second.send(data,second.body.len()),200);
            let (status,next) = Case::response(caller);
            assert_eq!(status,200);
            assert_ne!(result.1["recorded"],next["recorded"]);
            assert_eq!(next,x.kept(2)["outcome"]);
            assert!(response(&mut first.send(data,first.body.len()),409).ends_with("older than 2"));
            assert_eq!(position(data),(2,2));
            return
        }
        // Another request won this number. Its online refusal has no notice yet.
        let other = workriver_unit::new_id();
        first.head = first.head.replace(&original,&other);
        first.body.fill(b' ');
        let answer: Value = serde_json::from_str(&first.answer(first.send(data,first.body.len()),200)).unwrap();
        assert!(answer["refused"].is_string());
        assert_eq!(answer["mark"],other);
        assert_eq!(Case::response(caller),(200,json!({"kept":1})));
        let why = "another mark for command 1";
        let blocked = |run: &Run,times| {
            let mut retry = Request::take(run,root,&relay,1,true);
            assert_eq!(retry.identity["mark"],original);
            assert_eq!(retry.answer(retry.send(data,retry.body.len()),409),why);
            run.until("machine refused the answer",End::Event,|| {
                let log = output::trace(root);
                assert!(!log.lines().any(|l| l.starts_with("saved ")),"{log}");
                (log.matches(&format!("unsaved {why}")).count()==times).then_some(())
            });
            assert_eq!(output::trace(root).matches(&format!("refusal {why}")).count(),times);
            let log = fs::read_to_string(root.join("warnings")).unwrap();
            assert_eq!(log.matches(why).count(),times);
            notices(data,&names.intent,x.id,None);
            assert_eq!(position(data),(1,0));
            assert_eq!(ro(data).query_row("SELECT command_mark FROM machine WHERE id=?1",[node::A],|r|r.get::<_,String>(0)).unwrap(),other);
        };
        blocked(run,1);
        for (n,a) in [(2,&lead),(3,&x)] {
            let req = a.request("/api/chat/post",Some(json!({"place":format!("intent:{}",names.intent),"text":"pending","to":"user"})));
            assert_eq!(Case::response(req),(200,json!({"kept":n})));
        }
        let check = || {
            for (n,a,b) in [(1,&x,&lead),(2,&lead,&x),(3,&x,&lead)] {
                let row = a.kept(n);
                assert_eq!(row["blocked"],why);
                assert!(row["outcome"].is_null());
                assert_eq!(Case::response(b.request(&format!("/api/kept/{n}"),None)).0,404);
            }
            assert_eq!(local(root),(3,0));
        };
        check();
        if cut==Some("D-KMark") {
            stop_data(run,root,port);
            reopen(run,root,port,point);
        } else {
            run.machine.kill();
            run.machine = Service::start_with(root,"--link-machine-service",port,point,&[names.lead.as_str(),x.id.as_str()]);
        }
        blocked(run,2);
        if cut==Some("M-KMark") {
            for a in [lead.id,x.id] {
                run.until("agent resumed",End::Input,|| (ro_agent(data,a)==Some((2,"idle".into()))).then_some(()));
            }
        }
        check();
        return
    }
    if point=="KHalf" {
        let relay = UnixListener::bind(root.join("relay")).unwrap();
        let caller = post("first post");
        let mut first = Request::take(run,root,&relay,1,false);
        let half = first.body.len()/2;
        let mut s = first.send(data,half);
        run.until("data read half",End::TestAction,|| {
            let log = output::trace(root);
            assert!(!log.contains("data-ready") && !log.contains("data-end"),"{log}");
            log.contains(&format!("data-body 1 {half}\n")).then_some(())
        });
        assert_eq!(position(data),(0,0));
        assert_eq!(local(root),(1,0));
        if offline {
            stop_data(run,root,port);
            assert_eq!(Case::response(caller),(200,json!({"kept":1})));
            assert_eq!(position(data),(0,0));
            reopen(run,root,port,point);
            let mut retry = Request::take(run,root,&relay,1,true);
            first.identity["kept"] = json!(true);
            assert_eq!((retry.identity.clone(),&retry.body),(first.identity,&first.body));
            retry.answer(retry.send(data,retry.body.len()),200);
        } else {
            s.write_all(&first.body[half..]).unwrap();
            first.answer(s,200);
            assert_eq!(Case::response(caller),(200,x.check_post(1,"first post")));
        }
        let log = output::reached(run,root,"saved 1\n");
        assert_eq!(log.matches("data-committed 1 0\n").count(),1);
        x.check_post(1,"first post");
        assert_eq!(position(data),(1,1));
        return
    }
    if point=="KClose" {
        gate.set_nonblocking(true).unwrap();
        if offline { stop_data(run,root,port); }
        fs::write(root.join("data-ready"),"").unwrap();
        let caller = post("first post");
        if offline {
            assert_eq!(Case::response(caller.try_clone().unwrap()),(200,json!({"kept":1})));
            reopen(run,root,port,point);
        }
        let mut held = run.until("first command before write",End::TestAction,|| incoming(&gate));
        if offline {
            run.until("page close accounted",End::TestAction,|| root.join("closed").exists().then_some(()));
            assert_eq!(ro_agent(data,x.id),Some((1,"closed".into())));
        }
        assert_eq!(local(root),(1,0));
        assert_eq!(position(data),(0,0));
        held.write_all(&[1]).unwrap();
        output::reached(run,root,"saved 1\n");
        if offline {
            // A closed worker no longer has the right to look up its row.
            let result: String = record(root).query_row("SELECT outcome FROM command WHERE seq=1",[],|r|r.get(0)).unwrap();
            let result: Value = serde_json::from_str(&result).unwrap();
            assert_eq!(result["seq"],1);
            assert!(result["refused"].as_str().is_some_and(|s|s.contains("closed")),"{result}");
        } else { assert_eq!(Case::response(caller),(200,x.check_post(1,"first post"))); }
        let add = format!("/api/intents/{}/tasks",names.intent);
        let (status,result) = Case::response(lead.request(&add,Some(json!({"kind":"implement","title":"next","text":"make"}))));
        assert_eq!(status,200);
        assert_eq!(result,lead.kept(2)["outcome"]);
        assert_eq!(result["recorded"],ro(data).query_row("SELECT id FROM task WHERE title='next'",[],|r|r.get::<_,String>(0)).unwrap());
        assert_eq!(position(data),(2,i64::from(!offline)));
        notices(data,&names.intent,x.id,offline.then_some(1));
        return
    }
    if point=="KOrder" {
        let task: String = ro(data).query_row("SELECT id FROM task WHERE agent_id=?1",[x.id.as_str()],|r|r.get(0)).unwrap();
        if offline { stop_data(run,root,port); }
        let start = format!("/api/tasks/{task}/start");
        let evidence = format!("/api/tasks/{task}/evidence");
        let mut replies = vec![];
        for (n,a,path,body) in [(1,&x,&start,json!({})),(2,&lead,&start,json!({})),
            (3,&x,&evidence,json!({"command":"test","result":"pass"}))] {
            let (status,reply) = Case::response(a.request(path,Some(body)));
            assert_eq!(status,200);
            if offline {
                assert_eq!(reply,json!({"kept":n}));
                assert!(a.kept(n)["outcome"].is_null());
            }
            replies.push(reply);
        }
        if offline {
            assert_eq!(Case::response(x.request(&read,None)).0,503);
            assert_eq!(local(root),(3,0));
            reopen(run,root,port,point);
        }
        let log = run.until("all three decisions",End::Event,|| {
            let log = output::trace(root);
            assert!(!log.contains("unsaved "),"{log}");
            log.contains("saved 3\n").then_some(log)
        });
        assert_eq!(log.lines().filter(|l| l.starts_with("data-end ")).collect::<Vec<_>>(),
            ["data-end 1 200","data-end 2 200","data-end 3 200"]);
        let (count,id): (i64,String) = ro(data).query_row("SELECT count(*),e.id FROM evidence e JOIN task t ON t.id=e.task_id
            WHERE t.id=?1 AND t.state='doing' AND t.agent_id=?2 AND e.agent_id=?2 AND e.command='test' AND e.result='pass'",
            [task.as_str(),x.id.as_str()],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
        assert_eq!(count,1);
        let results = [x.kept(1),lead.kept(2),x.kept(3)].map(|v|v["outcome"].clone());
        assert_eq!(results[0],json!({"seq":1,"recorded":null}));
        assert_eq!(results[1]["seq"],2);
        assert!(results[1]["refused"].is_string(),"{results:?}");
        assert_eq!(results[2],json!({"seq":3,"recorded":id}));
        if !offline { assert_eq!(replies,results); }
        notices(data,&names.intent,lead.id,offline.then_some(2));
        assert_eq!(local(root),(3,3));
        assert_eq!(position(data),(3,0));
        return
    }
    let (stage, inserted, committed, saved) = match point {
        "KInsert" => ("inserting",0,0,0),
        "KKeep" => ("kept",1,0,0),
        "KPost" => ("data-posted",1,0,0),
        "KReply" => ("data-end",1,1,0),
        "KUpdate" => ("updating",1,1,0),
        "KSave" => ("stored-answer",1,1,1),
        _ => unreachable!(),
    };
    gate.set_nonblocking(true).unwrap();
    fs::write(root.join(stage),"").unwrap();
    let queued = matches!(point,"KUpdate"|"KSave");
    if queued { fs::write(root.join("answered"),"").unwrap(); }
    let caller = post("first post");
    caller.set_nonblocking(true).unwrap();
    let wait = |at: &str| run.until(at,End::TestAction,|| {
        let held = incoming(&gate);
        assert!(matches!(caller.peek(&mut [0]), Err(e) if e.kind()==std::io::ErrorKind::WouldBlock),
            "caller answered before {at}");
        let log = output::trace(root);
        assert!(!log.contains("unsaved ") && !log.contains("saved 1"),"{log}");
        held
    });
    if queued {
        let mut answered = wait("answered");
        assert_eq!(Case::response(post("next post")),(200,json!({"kept":2})));
        answered.write_all(&[1]).unwrap();
    }
    let mut held = wait(stage);
    caller.set_nonblocking(false).unwrap();
    let rows = (inserted+i64::from(queued),saved);
    assert_eq!(local(root),rows);
    assert_eq!(position(data),(committed,committed));
    let original: Option<String> = ro(data).query_row("SELECT id FROM message WHERE text='first post'",
        [],|r|r.get(0)).optional().unwrap();
    println!("{point} reached ({})",if data.ends_with("machine") { "shared" } else { "separate" });
    let machine = cut.is_some_and(|s| s.starts_with('M'));
    let mut reply = None;
    if machine {
        run.machine.kill();
        let mut bytes = Vec::new();
        if let Err(e) = (&caller).read_to_end(&mut bytes) {
            assert_eq!(e.kind(),std::io::ErrorKind::ConnectionReset);
        }
        assert!(bytes.is_empty(),"answered before {stage}");
        assert_eq!(local(root),rows);
        if point == "KReply" { held.write_all(&[1]).unwrap(); }
        fs::remove_file(root.join("ready")).unwrap();
        run.machine = Service::start_with(root,"--link-machine-service",port,point,&[names.lead.as_str(),x.id.as_str()]);
        run.until("worker resumed",End::Input,|| {
            let (g,state) = ro_agent(data,x.id).unwrap();
            if g < 2 { return None }
            assert_eq!(g,2);
            assert!(!matches!(state.as_str(),"closed"|"stopped"),"{state}");
            (state=="idle").then_some(())
        });
    } else if cut.is_some() {
        run.data.take().unwrap().kill();
        assert_eq!(Case::response(caller),(200,json!({"kept":1})));
        assert_eq!(position(data),(committed,committed));
        reopen(run,root,port,point);
    } else {
        held.write_all(&[1]).unwrap();
        reply = Some(Case::response(caller));
    }
    let lost = machine && inserted==0;
    if committed == 1 { assert!(original.is_some()); }
    if !lost {
        if !machine || saved == 0 { output::reached(run,root,"saved 1\n"); }
        let answer = x.check_post(1,"first post");
        assert_eq!(x.kept(1)["generation"],1);
        if let Some(id) = original { assert_eq!(answer["recorded"],id); }
        if let Some(response) = reply { assert_eq!(response,(200,answer)); }
    }
    let n = if lost { 1 } else { 2 };
    if queued {
        let log = output::reached(run,root,"saved 2\n");
        let sent = log.split_once("command 2\n").unwrap().0;
        assert!(sent.contains("stored-answer\n"),"second sent before first was saved: {log}");
        x.check_post(n,"next post");
    } else {
        let response = Case::response(post("next post"));
        assert_eq!(response,(200,x.check_post(n,"next post")));
    }
    assert_eq!(local(root),(n,n));
    assert_eq!(position(data),(n,n-1));
    let log = output::trace(root);
    let attempts = if cut.is_some() && matches!(point,"KPost"|"KReply"|"KUpdate") { 2 } else { 1 };
    assert_eq!(log.lines().filter(|l| *l=="command 1").count(),attempts,"{log}");
    assert_eq!(log.matches("data-committed 1 0\n").count(),1,"{log}");
}

// A5 supplies the live turn and checks the begun delivery. Keep its worker's
// command behind the first send until the machine is killed or released.
pub(super) fn working<'a>(run: &Run, root: &'a Path, data: &'a Path, port: u16, gate: &UnixListener,
    ids: [&'a AgentId;3], intent: &IntentId) -> (UnixStream, impl FnOnce(&Run,bool) + use<'a>) {
    let before = ids.map(|id| {
        let dir = root.join("machine/agents").join(id.as_str());
        let session: String = ro(data).query_row("SELECT session FROM agent WHERE id=?1",[id.as_str()],|r|r.get(0)).unwrap();
        let old = [sidecar_of(&dir).unwrap(),harness_of(&dir).unwrap()];
        (id,dir,session,old,ro_agent(data,id).unwrap().0)
    });
    let x = Agent { data,port,id:ids[0] };
    gate.set_nonblocking(true).unwrap();
    fs::write(root.join("command"),"").unwrap();
    let caller = x.request("/api/chat/post",Some(json!({"place":format!("intent:{intent}"),"to":"teamlead","text":"first post"})));
    let held = run.until("working sender selected",End::TestAction,|| incoming(gate));
    assert_eq!(local(root),(1,0));
    assert_eq!(position(data),(0,0));
    (held,move |run: &Run,killed| {
        let log = run.until("original command answered",End::Event,|| {
            let log = output::trace(root);
            assert!(!log.contains("unsaved "),"{log}");
            log.contains("saved 1\n").then_some(log)
        });
        assert_eq!(log.matches("data-committed 1 0\n").count(),1,"{log}");
        let result = x.check_post(1,"first post");
        assert_eq!(x.kept(1)["generation"],1);
        if !killed { assert_eq!(Case::response(caller),(200,result)); }
        for (id,dir,session,old,generation) in before {
            let deaths: i64 = ro(data).query_row("SELECT count(*) FROM stopped WHERE agent=?1",[id.as_str()],|r|r.get(0)).unwrap();
            assert_eq!(deaths,i64::from(killed),"{id}");
            if killed {
                for (pid,born) in old { run.until("old process gone",End::Event,|| (!alive(pid,born)).then_some(())); }
                assert_eq!(launch_of(&dir)["resume"],session);
                let tokens: (i64,i64) = ro(data).query_row("SELECT count(DISTINCT kind),count(*)-count(ended_at)
                    FROM token WHERE agent_id=?1 AND generation=?2",(id.as_str(),generation),|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
                assert_eq!(tokens,(2,0),"old credentials for {id}");
            }
            assert_eq!(fs::read_to_string(dir.join("starts")).unwrap().lines().count(),1+usize::from(killed));
        }
    })
}
