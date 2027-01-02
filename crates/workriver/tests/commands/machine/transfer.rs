//! Control the other end of the machine's one-request sockets.
use super::*;
use futures_util::{SinkExt,StreamExt};
use std::{io::{BufRead, BufReader}, os::unix::net::UnixListener};
use tokio_tungstenite::{connect_async,tungstenite::{client::IntoClientRequest,Message}};

fn intercept(m: &mut Arc<Machine>) -> UnixListener {
    let path = m.socket.with_file_name("relay");
    Arc::get_mut(m).unwrap().socket = path.clone();
    UnixListener::bind(path).unwrap()
}

struct Exchange(UnixStream,String,Vec<u8>);

fn read_head(input: &mut impl BufRead) -> String {
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") { assert_ne!(input.read_line(&mut head).unwrap(),0); }
    head
}

#[test]
fn a_cut_read_is_short_even_for_an_http_10_client() {
    let (r,mut m) = pair();
    let relay = intercept(&mut m);
    let a = start(&r,&m,1);
    let _up = m.connected();
    let path = r.w.n.data.join("agent");
    let _enter = r.rt.enter();
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    let (_stop,rx) = tokio::sync::oneshot::channel();
    r.rt.spawn(http::serve_within(listener,http::sidecar::machine(m),rx,1));
    let mut client = BufReader::new(UnixStream::connect(path).unwrap());
    write!(client.get_mut(),"GET /api/agents HTTP/1.0\r\nHost: localhost\r\nAuthorization: Bearer {}\r\n\r\n",a.1.agent_token.expose()).unwrap();
    let mut peer = BufReader::new(relay.accept().unwrap().0);
    assert!(read_head(&mut peer).starts_with("GET /api/v1/read/api/agents HTTP/1.1"));
    peer.get_mut().write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 3\r\nContent-Type: text/plain\r\n\r\na").unwrap();
    let head = read_head(&mut client).to_ascii_lowercase();
    assert!(head.contains(" 404 ") && head.contains("\r\ncontent-length: 3\r\n") && head.contains("\r\ncontent-type: text/plain\r\n"),"{head}");
    let mut body = [0;3];
    client.read_exact(&mut body[..1]).unwrap();
    assert_eq!(body[0],b'a');
    drop(peer);
    assert_eq!(client.read_exact(&mut body[1..]).unwrap_err().kind(),std::io::ErrorKind::UnexpectedEof);
}

impl Exchange {
    fn take(listener: &UnixListener) -> Self {
        let mut input = BufReader::new(listener.accept().unwrap().0);
        let head = read_head(&mut input);
        let size = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
        let mut body = vec![0;size];
        input.read_exact(&mut body).unwrap();
        Self(input.into_inner(),head,body)
    }

    fn command(&self, seq: i64, kept: bool) -> Value {
        assert!(self.1.starts_with("POST /api/v1/command "));
        assert!(!self.1.to_lowercase().contains("authorization:"));
        let head = self.1.lines().find_map(|l| l.strip_prefix("x-workriver-command: ")).unwrap();
        let h: Value = serde_json::from_str(head).unwrap();
        assert_eq!(h["seq"],seq);
        assert_eq!(h["kept"],kept);
        h["mark"].clone()
    }

    fn forward(&self, r: &Rig) -> UnixStream {
        let mut server = UnixStream::connect(r.w.n.data.join("api.sock")).unwrap();
        server.write_all(self.1.as_bytes()).unwrap();
        server.write_all(&self.2).unwrap();
        server
    }

    fn reply(mut self, r: &Rig) {
        let mut server = self.forward(r);
        std::io::copy(&mut server,&mut self.0).unwrap();
    }
}

fn events(m: &Machine) -> mpsc::Receiver<String> {
    let (tx,rx) = mpsc::channel();
    m.sidecars.gate(crate::agents::sidecars::Gates {
        output: Some(Arc::new(move |s| {
            if ["saved ","unsaved ","round ","failed ","retry ","close "].iter().any(|p| s.starts_with(p)) {
                let _ = tx.send(s.to_owned());
            }
        })), ..Default::default()
    });
    rx
}

fn post(r: &Rig, a: &Child, req: Request) -> tokio::task::JoinHandle<Value> {
    let m = a.0.clone();
    r.rt.spawn(async move { call(&m,req,200).await })
}

#[test]
fn a_short_wrong_extra_or_oversize_answer_never_releases_the_head() {
    for fault in ["short","wrong","extra","large","404","503","409"] {
        let (r,mut m) = pair();
        let listener = intercept(&mut m);
        let log = events(&m);
        let _up = m.connected();
        let first = m.keep(&row(&r)).unwrap();
        assert_eq!(r.rt.block_on(m.keep(&row(&r)).unwrap().answer()),json!({"kept":2}));
        let sender = walk(&r,&m);
        let record = m.sidecars.record().unwrap();
        let original = record.pending().unwrap().unwrap();
        let mut x = Exchange::take(&listener);
        let mark = x.command(1,false);
        assert_eq!(mark,original.1);
        let mut body = json!({"seq":if fault=="wrong" {2} else {1},"mark":mark,"recorded":"ok"}).to_string();
        let size = if fault=="large" { (4<<20)+1 } else { body.len() };
        match fault {
            "short" => { body.pop(); }
            "extra" => body.push('x'),
            "404"|"503"|"409" => {
                write!(x.0,"HTTP/1.1 {fault} Error\r\nContent-Length: 3\r\n\r\ngap").unwrap();
            }
            _ => {}
        }
        if !fault.starts_with(['4','5']) {
            // In one write: the machine may close as soon as it has read the head.
            x.0.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\n\r\n{body}").as_bytes()).unwrap();
        }
        drop(x);
        let event = log.recv().unwrap();
        assert!(event.starts_with("unsaved "),"{fault}: {event}");
        assert_eq!(record.pending().unwrap().as_ref(),Some(&original));
        assert_eq!(r.rt.block_on(first.answer()),json!({"kept":1}));
        assert_eq!(m.blocked().as_deref(),(fault=="409").then_some("gap"));
        sender.abort();
    }
}

#[test]
fn each_agent_sees_the_order_error_only_on_its_own_pending_rows() {
    let (r,mut m) = pair();
    let relay = intercept(&mut m);
    let a = start(&r,&m,1);
    let b = start_as(&r,&m,1,&r.w.team("other").lead);
    let _up = m.connected();
    let sender = walk(&r,&m);
    let first = m.keep(&row(&r)).unwrap();
    Exchange::take(&relay).reply(&r);
    let saved = r.rt.block_on(first.answer());
    assert!(saved["recorded"].is_string());
    let head = m.keep(&row(&r)).unwrap();
    let mut x = Exchange::take(&relay);
    x.command(2,false);
    write!(x.0,"HTTP/1.1 409 Conflict\r\nContent-Length: 3\r\n\r\ngap").unwrap();
    drop(x);
    assert_eq!(r.rt.block_on(head.answer()),json!({"kept":2}));
    let next = request("POST",POST,&b.1.agent_token,"application/json",r.post());
    assert_eq!(r.rt.block_on(call(&m,next,200)),json!({"kept":3}));
    let get = |who: &Child,n,status| r.rt.block_on(call(&m,
        request("GET",&format!("/api/kept/{n}"),&who.1.agent_token,"",""),status));
    let answered = get(&a,1,200);
    assert_eq!(answered["outcome"],saved);
    assert!(answered.get("blocked").is_none());
    for (who,own,other) in [(&a,2,3),(&b,3,2)] {
        let pending = get(who,own,200);
        assert!(pending["outcome"].is_null());
        assert_eq!(pending["blocked"],"gap");
        get(who,other,404);
    }
    sender.abort();
}

#[test]
fn a_saved_post_uses_the_original_binary_at_the_post_limit() {
    if crate::alone::in_parent() { return }
    let (r,m) = pair();
    let a = start(&r,&m,1);
    let file = r.w.n.data.join("source.bin");
    let bytes = vec![0xa5; (32<<20)-attachment(&r,&[]).len()];
    std::fs::write(&file,&bytes).unwrap();
    let send = |body| request("POST",POST,&a.1.agent_token,MULTIPART,body);
    let mut large = attachment(&r,&bytes);
    large.push(0);
    r.rt.block_on(call(&m,send(large),413));
    let body = attachment(&r,&std::fs::read(&file).unwrap());
    assert_eq!(r.rt.block_on(call(&m,send(body),200)),json!({"kept":1}));
    std::fs::write(file,b"changed").unwrap();
    drop(a);
    m.sidecars.release_record();
    drop(m);
    let m = open(&r);
    let log = events(&m);
    let _up = m.connected();
    let sender = walk(&r,&m);
    let saved = log.recv().unwrap();
    assert_eq!(saved,"saved 1");
    let receipt = m.sidecars.record().unwrap().kept(&r.w.manager.id,1).unwrap().unwrap();
    let (id,hash): (String,String) = r.w.n.raw().query_row("SELECT owner_id,sha256 FROM attachment",[],
        |row| Ok((row.get(0)?,row.get(1)?))).unwrap();
    assert_eq!(receipt["outcome"]["recorded"],id);
    assert!(std::fs::read(crate::files::dir(&r.w.n.data).join(hash)).unwrap()==bytes);
    assert_eq!(r.state(),(1,1,1));
    sender.abort();
}

#[test]
fn timeout_closes_the_socket_but_the_first_copy_commits_before_replay() {
    let (r,mut m) = pair();
    let listener = intercept(&mut m);
    let log = events(&m);
    let a = start(&r,&m,1);
    let (tx,rx) = mpsc::channel();
    let (resume,hold) = mpsc::channel();
    let hold = Mutex::new(hold);
    r.server.gates.command_test.set(Box::new(move |n,stage,_| {
        if n == 1 && matches!(stage,"ready"|"committed"|"released") {
            let _ = tx.send(stage.to_owned());
            if stage == "ready" { let _ = hold.lock().unwrap().recv(); }
        }
    })).ok().unwrap();
    let _up = m.connected();
    let sender = walk(&r,&m);
    let req = request("POST",POST,&a.1.agent_token,MULTIPART,attachment(&r,&vec![0xa5;2<<20]));
    let caller = post(&r,&a,req);
    let mut first = Exchange::take(&listener);
    let mark = first.command(1,false);
    let mut service = first.forward(&r);
    assert_eq!(rx.recv().unwrap(),"ready");
    let next = m.keep(&row(&r)).unwrap();
    assert_eq!(r.rt.block_on(next.answer()),json!({"kept":2}));
    let why = log.recv().unwrap();
    assert!(why.contains("deadline has elapsed"),"{why}");
    assert_eq!(r.rt.block_on(caller).unwrap(),json!({"kept":1}));
    assert_eq!(first.0.read(&mut [0]).unwrap(),0);
    service.shutdown(std::net::Shutdown::Write).unwrap();
    assert_eq!(service.read(&mut [0]).unwrap(),0);
    let again = Exchange::take(&listener);
    assert_eq!(again.command(1,true),mark);
    assert_eq!(r.state(),(0,0,0));
    resume.send(()).unwrap();
    assert_eq!(rx.recv().unwrap(),"committed");
    assert_eq!(r.state(),(1,1,1));
    let id: String = r.w.n.raw().query_row("SELECT owner_id FROM attachment",[],|row| row.get(0)).unwrap();
    again.reply(&r);
    assert_eq!(log.recv().unwrap(),"saved 1");
    let one = m.sidecars.record().unwrap().kept(&a.1.agent,1).unwrap().unwrap();
    assert_eq!(one["outcome"]["recorded"],id);
    let last = Exchange::take(&listener);
    last.command(2,true);
    last.reply(&r);
    assert_eq!(log.recv().unwrap(),"saved 2");
    assert_eq!(r.state(),(2,2,2));
    sender.abort();
}

// The two sockets can reach accept in either order. Hold the command
// while taking output and vice versa, without relying on the retry delay.
fn both(listener: &UnixListener) -> (Exchange,Exchange) {
    let (a,b) = (Exchange::take(listener),Exchange::take(listener));
    let (command,output) = if a.1.starts_with("POST /api/v1/output ") { (b,a) } else { (a,b) };
    assert!(output.1.starts_with("POST /api/v1/output "));
    (command,output)
}

#[test]
fn an_order_error_leaves_output_running_but_waits_for_a_new_link() {
    let (r,mut m) = pair();
    let relay = intercept(&mut m);
    let a = start(&r,&m,1);
    let path = m.sidecars.dir(&a.1.agent).join("output.sqlite");
    let (_,loaded) = workriver_sidecar::file::Writer::open(&path,1).unwrap();
    rusqlite::Connection::open(path).unwrap().execute(
        "INSERT INTO event(generation,turn,kind,at,body) VALUES(1,2,'delta','then','{}')",[]).unwrap();
    let (tx,mut log) = tokio::sync::mpsc::unbounded_channel();
    m.sidecars.gate(crate::agents::sidecars::Gates {
        output: Some(Arc::new(move |s| {
            if s == "left" || ["command ","unsaved ","saved ","round ","retry ","failed "].iter().any(|p| s.starts_with(p)) {
                let _ = tx.send(s.to_owned());
            }
        })), ..Default::default()
    });
    let _receipt = m.keep(&row(&r)).unwrap();
    let _up = m.connected();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let sender = rt.spawn(m.clone().output(r.table.clone(),m.link.subscribe()));
    let mut next = || rt.block_on(log.recv()).unwrap();
    let take = || {
        let socket = relay.try_clone().unwrap();
        rt.block_on(rt.spawn_blocking(move || Exchange::take(&socket))).unwrap()
    };
    let socket = relay.try_clone().unwrap();
    let (mut cmd,output) = rt.block_on(rt.spawn_blocking(move || both(&socket))).unwrap();
    let mark = cmd.command(1,true);
    assert_eq!(next(),"command 1");
    write!(cmd.0,"HTTP/1.1 409 Conflict\r\nContent-Length: 3\r\n\r\ngap").unwrap();
    drop(cmd);
    assert_eq!(next(),"unsaved gap");
    // Reach the first ordinary retry while the output comparison is still held.
    rt.block_on(async {
        tokio::time::pause();
        tokio::time::advance(crate::link::RETRY_FIRST).await;
        tokio::time::resume();
    });
    output.reply(&r);
    let page = take();
    if !page.1.starts_with("POST /api/v1/output ") {
        assert_eq!(page.command(1,true),mark);
        panic!("resent the same head on the blocked link");
    }
    page.reply(&r);
    let turn = next();
    assert!(turn.starts_with("round "),"{turn}");
    assert_eq!(r._open.parts().output.position(&a.1.agent,&loaded.file,1).unwrap().seq,1);
    assert_eq!(m.blocked().as_deref(),Some("gap"));
    m.disconnected();
    assert_eq!(next(),"left");
    let _again = m.connected();
    assert_eq!(next(),"command 1");
    let mut retry = take();
    if retry.1.starts_with("POST /api/v1/output ") { retry.reply(&r); retry = take(); }
    assert_eq!(retry.command(1,true),mark);
    retry.reply(&r);
    assert_eq!(next(),"saved 1");
    sender.abort();
}

/// Whichever entry says 410, the machine is told once and for all of it. A cut and a 401 say
/// nothing of a removal, and a report then waits on.
#[test]
fn any_410_tells_the_machine_and_ends_every_report() {
    use crate::{link::wire::Outcome, agents::Killed, machine::command::Unkept};
    for entry in ["outcome","command","output"] {
        let (r,mut m) = pair();
        let relay = intercept(&mut m);
        let a = start(&r,&m,1);
        let agent = a.1.agent.clone();
        let report = |generation| {
            let (m,table,agent) = (m.clone(),r.table.clone(),agent.clone());
            r.rt.spawn(async move { m.report(&table,Outcome::End { agent,generation,result:Killed::NoChild,not_started:false }).await })
        };
        let waits = report(7);
        let mut first = Exchange::take(&relay);
        write!(first.0,"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n").unwrap();
        drop(first);
        drop(Exchange::take(&relay));
        assert!(!m.is_removed() && !waits.is_finished(),"{entry}");

        let (_up,sender) = if entry == "outcome" { (None,report(8)) } else {
            if entry == "command" { m.keep(&row(&r)).unwrap(); } else {
                let path = m.sidecars.dir(&agent).join("output.sqlite");
                workriver_sidecar::file::Writer::open(&path,1).unwrap();
                rusqlite::Connection::open(path).unwrap().execute(
                    "INSERT INTO event(generation,turn,kind,at,body) VALUES(1,2,'delta','then','{}')",[]).unwrap();
            }
            (Some(m.connected()),walk(&r,&m))
        };
        loop {
            let mut x = Exchange::take(&relay);
            // The first report keeps trying: it is cut each time.
            if String::from_utf8_lossy(&x.2).contains(r#""generation":7"#) { continue }
            assert!(x.1.starts_with(&format!("POST /api/v1/{entry} ")),"{}",x.1);
            write!(x.0,"HTTP/1.1 410 Gone\r\nContent-Length: 4\r\n\r\ngone").unwrap();
            break
        }
        r.rt.block_on(async {
            tokio::time::timeout(crate::link::SILENCE,m.gone()).await.unwrap_or_else(|_| panic!("{entry}: not told"));
            tokio::time::timeout(crate::link::SILENCE,waits).await.unwrap_or_else(|_| panic!("{entry}: a report waits on")).unwrap();
        });
        assert!(matches!(m.keep(&row(&r)),Err(Unkept::Removed)),"{entry}");
        assert_eq!(m.sidecars.record().unwrap().pending().unwrap().is_some(),entry == "command");
        assert!(m.blocked().is_none(),"{entry}");
        sender.abort();
    }
}

type SidecarSocket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

fn connect_sidecar(r: &Rig, relay: &UnixListener, child: &Child) -> (SidecarSocket,crate::agents::Conn,tokio::sync::oneshot::Sender<()>) {
    let Child(m,l) = child;
    let tcp = r.rt.block_on(tokio::net::TcpListener::bind(("127.0.0.1",0))).unwrap();
    let mut req = format!("ws://{}/api/sidecar",tcp.local_addr().unwrap()).into_client_request().unwrap();
    req.headers_mut().insert("authorization",format!("Bearer {}",l.sidecar_token.expose()).parse().unwrap());
    let (stop,rx) = tokio::sync::oneshot::channel();
    r.rt.spawn(http::serve_within(tcp,http::sidecar::machine(m.clone()),rx,1));
    let ws = r.rt.spawn(connect_async(req));
    let mut check = Exchange::take(relay);
    assert!(check.1.starts_with("POST /api/v1/sidecar "));
    check.0.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap();
    drop(check);
    let mut ws = r.rt.block_on(ws).unwrap().unwrap().0;
    let hello = json!({"method":"hello","jsonrpc":"2.0","params":{"protocol":workriver_sidecar::protocol::PROTOCOL,
        "agent":l.agent,"generation":l.generation,"harness":"codex","turn":0,"head":0}});
    r.rt.block_on(ws.send(Message::Text(hello.to_string().into()))).unwrap();
    let Event::Frame {conn,frame:ToDaemon::Hello(_)} = m.queue.next_report() else { panic!("expected hello") };
    (ws,conn,stop)
}

#[test]
fn a_forwarded_stopped_ends_the_agents_local_write_right() {
    let (r,mut m) = pair();
    let relay = intercept(&mut m);
    let a = start(&r,&m,1);
    let _up = m.connected();
    let (mut ws,conn,_stop) = connect_sidecar(&r,&relay,&a);
    let sender = || m.sidecars.sender(&a.1.agent_token,|id,g| (id.clone(),g));
    assert_eq!(sender(),Some((a.1.agent.clone(),1)));
    let stopped = ToDaemon::Stopped { seq:1,reason:None,no_session:false };
    r.rt.block_on(ws.send(Message::Text(stopped.encode().into()))).unwrap();
    assert!(matches!(m.queue.next_report(),Event::Frame{conn:c,frame} if c==conn && frame==stopped));
    assert_eq!(sender(),None);
}

#[test]
fn output_passes_old_and_unready_commands_and_a_held_page_yields_to_close() {
    use crate::agents::Runtime;
    use workriver_sidecar::protocol::{FromDaemon,Given};
    let (r,mut m) = pair();
    let relay = intercept(&mut m);
    let a = start(&r,&m,1);
    let other = start_as(&r,&m,1,&r.w.team("closing").lead);
    let log = events(&m);
    let dir = m.sidecars.dir(&a.1.agent);
    let path = dir.join("output.sqlite");
    let (_,loaded) = workriver_sidecar::file::Writer::open(&path,1).unwrap();
    let mut c = rusqlite::Connection::open(path).unwrap();
    let tx = c.transaction().unwrap();
    for _ in 0..1001 {
        tx.execute("INSERT INTO event(generation,turn,kind,at,body) VALUES(1,2,'delta','then','{}')",[]).unwrap();
    }
    tx.commit().unwrap();
    let position = || r._open.parts().output.position(&a.1.agent,&loaded.file,1).unwrap().seq;
    assert_eq!(r.rt.block_on(m.keep(&row(&r)).unwrap().answer()),json!({"kept":1}));
    let _up = m.connected();
    let (mut ws,conn,_stop) = connect_sidecar(&r,&relay,&other);
    let sender = walk(&r,&m);
    let (mut cmd,mut output) = both(&relay);
    let mark = cmd.command(1,true);
    for (status,through) in [(404,0),(503,500)] {
        write!(cmd.0,"HTTP/1.1 {status} Error\r\nContent-Length: 0\r\n\r\n").unwrap();
        drop(cmd);
        assert_eq!(log.recv().unwrap(),format!("unsaved command returned {status}"));
        output.reply(&r);
        if through>0 { assert!(log.recv().unwrap().starts_with("round ")); }
        (cmd,output) = both(&relay);
        assert_eq!(cmd.command(1,true),mark);
        assert_eq!(position(),through);
        assert_eq!(m.sidecars.record().unwrap().pending().unwrap().unwrap().0,1);
    }
    let second = post(&r,&a,request("POST",POST,&a.1.agent_token,"application/json",r.post()));
    assert_eq!(r.rt.block_on(second).unwrap(),json!({"kept":2}));
    let close = Given { id:"close:test".into(),kind:"close".into(),what:json!({"close":{"generation":1}}),
        order_no:1,no:1,void:false,begun:false };
    assert!(m.sidecars.publish(conn,FromDaemon::Give{deliveries:vec![close]}));
    assert!(log.recv().unwrap().starts_with("close close:test "));
    let frame = r.rt.block_on(async {
        loop {
            if let Message::Text(text) = ws.next().await.unwrap().unwrap() { break FromDaemon::decode(&text).unwrap() }
        }
    });
    assert!(matches!(frame,FromDaemon::Give{deliveries} if deliveries[0].kind=="close"));
    assert!(m.sidecars.sender(&other.1.agent_token,|_,_|()).is_some());
    r.rt.block_on(ws.send(Message::Text(ToDaemon::Closed {seq:1,outcome:Default::default()}.encode().into()))).unwrap();
    assert!(matches!(m.queue.next_report(),Event::Frame{frame:ToDaemon::Closed{..},..}));
    assert!(m.sidecars.sender(&other.1.agent_token,|_,_|()).is_none());
    cmd.reply(&r);
    assert_eq!(log.recv().unwrap(),"saved 1");
    let next = Exchange::take(&relay);
    next.command(2,true);
    next.reply(&r);
    assert_eq!(log.recv().unwrap(),"saved 2");
    assert_eq!(r.state(),(2,2,2));
    assert_eq!(position(),500);
    output.reply(&r);
    assert!(log.recv().unwrap().starts_with("round "));
    Exchange::take(&relay).reply(&r);
    assert!(log.recv().unwrap().starts_with("round "));
    assert_eq!(position(),1001);
    sender.abort();
}

#[test]
fn only_a_saved_whole_finding_list_releases_the_next_number() {
    let (r,mut m) = pair();
    let relay = intercept(&mut m);
    let log = events(&m);
    let w = &r.w;
    let team = w.team("review");
    let task = w.task(&team,work::Kind::Review,None);
    w.work().start_task(&team.tl,&task).unwrap();
    let findings = vec![json!({"level":"p1","text":"x","impact":"i","places":["a"]});2000];
    let cmd = crate::store::machine::Command {
        agent:team.lead.id.clone(),path:format!("/api/tasks/{task}/deliver"),operation:"deliver".into(),
        body:json!({"note":"seen","reviewed_sha":node::world::sha("abc"),"findings":findings}).to_string().into_bytes(),
        ..row(&r)
    };
    let _up = m.connected();
    let receipt = m.keep(&cmd).unwrap();
    let sender = walk(&r,&m);
    let first = Exchange::take(&relay);
    let mark = first.command(1,false);
    let db = rusqlite::Connection::open(w.n.data.join("agents/machine.sqlite")).unwrap();
    db.execute_batch("CREATE TRIGGER full BEFORE UPDATE OF outcome ON command BEGIN SELECT RAISE(ABORT,'full'); END").unwrap();
    first.reply(&r);
    assert!(log.recv().unwrap().contains("full"));
    assert_eq!(r.rt.block_on(receipt.answer()),json!({"kept":1}));
    db.execute_batch("DROP TRIGGER full").unwrap();
    assert_eq!(r.rt.block_on(m.keep(&row(&r)).unwrap().answer()),json!({"kept":2}));
    let mut again = Exchange::take(&relay);
    assert_eq!(again.command(1,true),mark);
    let mut answer = again.forward(&r);
    assert_eq!(std::io::copy(&mut Read::by_ref(&mut answer).take(32768),&mut again.0).unwrap(),32768);
    drop(again);
    assert!(log.recv().unwrap().starts_with("unsaved "));
    let record = m.sidecars.record().unwrap();
    assert_eq!(record.pending().unwrap().unwrap().2,cmd);
    let whole = Exchange::take(&relay);
    assert_eq!(whole.command(1,true),mark);
    whole.reply(&r);
    assert_eq!(log.recv().unwrap(),"saved 1");
    let next = Exchange::take(&relay);
    next.command(2,true);
    let ids: Vec<String> = w.n.raw().prepare("SELECT id FROM finding ORDER BY no").unwrap()
        .query_map([],|r| r.get(0)).unwrap().collect::<Result<_,_>>().unwrap();
    assert_eq!(ids.len(),2000);
    assert_eq!(record.kept(&cmd.agent,1).unwrap().unwrap()["outcome"]["recorded"],json!(ids));
    next.reply(&r);
    assert_eq!(log.recv().unwrap(),"saved 2");
    sender.abort();
}
