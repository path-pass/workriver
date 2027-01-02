use super::*;
use workriver::store::rusqlite::Connection;
use workriver_sidecar::file::PAGE_BYTES;

const FILE: &str = "0123456789abcdef0123456789abcdef";

pub fn output_boundary() {
    let (c, server) = api();
    let table = workriver_unit::new_id();
    let manager = &c.users.as_ref().unwrap().manager;
    let query = json!({"agent":manager,"generation":1,"file":FILE});
    let send = |v| post(&c, "output", node::A, &table, v);
    let db = Connection::open(c.data.join("output.sqlite")).unwrap();
    assert_eq!(db.query_row("SELECT group_concat(name, ',' ORDER BY seqno) FROM pragma_index_info('output_item')", [], |r| r.get::<_, Option<String>>(0)).unwrap().as_deref(), Some("agent_id,file,generation,item,seq"));
    db.execute("INSERT INTO output_file(agent_id,file,generation,seq) VALUES (?1,?2,1,5)", [manager.as_str(), FILE]).unwrap();
    let early = send(query.clone());
    assert!(early.starts_with("HTTP/1.1 503") && early.contains("registered"), "{early}");
    let _ws = bind(&c, &server, node::A, &table, &workriver_unit::new_id(), json!([]));
    let ready = send(query.clone());
    assert!(ready.starts_with("HTTP/1.1 200") && ready.ends_with(r#"{"seq":5,"bytes":0,"parts":0}"#), "{ready}");
    let row = |seq, part, body: &str| json!({"Event":{"seq":seq,"part":part,"generation":1,"turn":2,"kind":"delta","at":"then","body":body}});
    let rows = |through, rows| json!({"agent":manager,"generation":1,"file":FILE,"page":{"Rows":{"after":5,"through":through,"rows":rows}}});
    let page = rows(6, json!([row(6,0,"{}")]));
    assert_eq!(c.http("POST", "/api/v1/output", &c.user_token(), Some(page.clone())).0, 404);
    let refused = |answer: String, why: &str| {
        assert!(answer.starts_with("HTTP/1.1 4") && answer.contains(why), "{answer}");
        assert_eq!(db.query_row("SELECT seq FROM output_file", [], |r| r.get::<_, u64>(0)).unwrap(), 5);
        assert_eq!(db.query_row("SELECT count(*) FROM output", [], |r| r.get::<_, usize>(0)).unwrap(), 0);
    };
    refused(post(&c, "output", node::B, &table, page.clone()), "machine");
    refused(post(&c, "output", node::A, &workriver_unit::new_id(), page.clone()), "table");
    let other = c.n.put_agent(Role::Worker, &c.users.as_ref().unwrap().project, Some(&c.names.intent),
        &node::mid(node::B), &node::world::model("codex", None));
    let compare = |items: serde_json::Value| send(json!({"compare":items}));
    let second = "00000000000000000000000000000000";
    let mixed = compare(json!([[manager,FILE,1,4],[manager,FILE,1,5],[other.id,FILE,1,5],
        [manager,second,1,1],[workriver_unit::new_id(),FILE,1,1],[manager,FILE,1,6]]));
    assert!(mixed.starts_with("HTTP/1.1 200") && mixed.ends_with("[[2,401],[3,0,0,0],[4,401],[5,5,0,0]]"), "{mixed}");
    let full = compare(json!(vec![json!([manager,FILE,1,u64::MAX]);500]));
    let expected: Vec<_> = (0..500).map(|i|json!([i,5,0,0])).collect();
    assert!(full.ends_with(&json!(expected).to_string()), "{full}");
    for bad in [json!(vec![json!([manager,FILE,1,6]);501]), json!([[manager,FILE,1,1],[manager,"?",1,1]]),
        json!([[manager,FILE,1,-1]]),json!([[manager,FILE]])] {
        let answer = compare(bad);
        assert!(answer.starts_with("HTTP/1.1 400"), "{answer}");
        assert_eq!(c.parts().output.stopped(manager),None);
    }
    let mut wrong = page.clone();
    wrong["agent"] = json!(other.id);
    refused(send(wrong), "agent");
    let report = json!({"agent":manager,"generation":1,"stopped":"source"});
    refused(post(&c, "output", node::A, &workriver_unit::new_id(), report), "table");
    refused(send(json!({"agent":manager,"generation":1,"file":FILE,"stopped":"source","page":page["page"]})), "file");
    refused(send(json!({"agent":manager,"generation":1,"stopped":"arbitrary text"})), "source");
    let path = format!("/api/agents/{manager}/output");
    let user = c.user_token();
    let read = || c.ok("GET", &path, &user, None);
    assert!(read().get("stopped").is_none());
    let (tx, rx) = std::sync::mpsc::channel();
    assert!(c.node.as_ref().unwrap().output_notice.set(Box::new(move || tx.send(()).unwrap())).is_ok());
    let mut backwards = rows(4, json!([]));
    backwards["agent"] = json!(other.id);
    for request in [json!({"agent":other.id,"generation":1,"stopped":"source"}), backwards] {
        let answer = send(request);
        assert!(answer.starts_with("HTTP/1.1 401") && answer.contains("not this machine's agent"), "{answer}");
        assert_eq!(c.parts().output.stopped(&other.id), None);
        assert!(rx.try_recv().is_err(), "a different machine set a stop");
    }
    let mut mixed = rows(7,json!([row(6,0,"{}"),row(7,0,"{}")]));
    mixed["page"]["Rows"]["rows"][1]["Event"]["generation"] = json!(2);
    refused(send(mixed),"start");
    rx.try_recv().expect("mixed page rejected as a whole");
    refused(send(rows(4,json!([]))), "through");
    let reason = "output page goes backwards (after 5, through 4)";
    assert_eq!(read()["stopped"], reason);
    rx.try_recv().expect("notice before the refusal's answer");
    let worker = c.n.put_agent(Role::Worker, &c.users.as_ref().unwrap().project, Some(&c.names.intent),
        &c.n.me, &node::world::model("codex", None));
    let (status, denied) = c.http("GET", &path, &c.n.agent_token(&worker), None);
    assert_eq!(status, 403, "{denied}");
    assert_eq!(denied["refused"]["params"]["row"], "R13");
    assert!(!denied.to_string().contains(reason));
    assert!(c.ok("GET", &format!("/api/agents/{}/output",worker.id), &user, None).get("stopped").is_none());
    for same in [query, rows(5,json!([])), json!({"agent":manager,"generation":1,"file":FILE,"page":{"Rows":{"after":4,"through":5,"rows":[]}}})] {
        assert!(send(same).starts_with("HTTP/1.1 200"));
        assert_eq!(read()["stopped"], reason);
    }
    assert!(rx.try_recv().is_err());
    refused(send(rows(6,json!([row(7,0,"{}")]))), "7");
    refused(send(rows(506,json!((6..=506).map(|n| row(n,0,"{}")).collect::<Vec<_>>()))), "500");
    refused(send(rows(7,json!([row(6,0,&"a".repeat(PAGE_BYTES)), row(7,0,"b")]))), "4 MiB");
    refused(send(json!({"agent":manager,"generation":1,"file":FILE,"page":{"Piece":{"after":5,"offset":0,"row":row(6,0,"a")}}})), "piece");
    refused(send(json!({"agent":manager,"generation":1,"file":FILE,"path":"elsewhere"})), "path");
    let mut frame = page.clone();
    frame["page"]["Rows"]["rows"][0]["Event"]["kind"] = json!("frame");
    refused(send(frame), "frame");
    for field in ["kind", "at", "item"] {
        let mut oversized = page.clone();
        oversized["page"]["Rows"]["rows"][0]["Event"][field] = json!("字".repeat(342));
        let answer = send(oversized);
        assert!(answer.contains("1024 bytes"), "{answer}");
        refused(answer, field);
    }
    refused(send(json!({"agent":manager,"generation":1,"file":FILE,"page":{"Rows":{"after":5,"through":6,
        "offset":1,"rows":[row(6,0,"{}")]}}})), "offset");
    rx.try_iter().for_each(drop);
    let mut wrong_file = page.clone();
    wrong_file["file"] = json!("../other");
    refused(send(wrong_file), "file");
    assert_eq!(read()["stopped"], "invalid output file identity");
    rx.try_recv().expect("notice on a new reason");
    let mut exact = page;
    exact["page"]["Rows"]["rows"][0]["Event"]["item"] = json!("x".repeat(1024));
    let answer = send(exact);
    assert!(answer.starts_with("HTTP/1.1 200") && answer.ends_with(r#"{"seq":6,"bytes":0,"parts":0}"#), "{answer}");
    rx.try_recv().expect("notice on advance");
    assert!(read().get("stopped").is_none());

    let answer = send(rows(4, json!([])));
    assert!(answer.starts_with("HTTP/1.1 400") && answer.contains(reason), "{answer}");
    rx.try_recv().expect("new stop");
    let first = send(json!({"agent":manager,"generation":1,"file":FILE,"page":{"Piece":{"after":6,"offset":0,"row":row(7,1,"{")}}}));
    assert!(first.starts_with("HTTP/1.1 200") && first.ends_with(r#"{"seq":6,"bytes":1,"parts":1}"#), "{first}");
    let half = compare(json!([[manager,FILE,1,6],[manager,FILE,1,7]]));
    assert!(half.ends_with("[[0,6,1,1],[1,6,1,1]]"), "{half}");
    assert_eq!(read()["stopped"], reason, "an unfinished piece cleared the stop");
    assert!(rx.try_recv().is_err());
    let last = send(json!({"agent":manager,"generation":1,"file":FILE,"page":{"Rows":{"after":6,"through":7,"offset":1,"rows":[row(7,2,"}")]}}}));
    assert!(last.starts_with("HTTP/1.1 200") && last.ends_with(r#"{"seq":7,"bytes":0,"parts":0}"#), "{last}");
    rx.try_recv().expect("notice on the last piece");
    assert!(read().get("stopped").is_none());

    let source = json!({"agent":manager,"generation":1,"stopped":"source"});
    assert!(send(source.clone()).starts_with("HTTP/1.1 200"));
    rx.try_recv().expect("first source report");
    assert!(send(source).starts_with("HTTP/1.1 200"));
    assert_eq!(read()["stopped"], "source");
    assert!(rx.try_recv().is_err(), "the same reason was published twice");

    // A comparison can retire a stop without storing another page.
    let known = json!({"agent":manager,"generation":1,"file":FILE,"stopped":"source"});
    assert!(send(known).starts_with("HTTP/1.1 200"));
    rx.try_recv().expect("source report with a file");
    started_again(&c, manager);
    let behind = compare(json!([[manager,FILE,2,0],[manager,FILE,1,8]]));
    assert!(behind.ends_with("[[1,7,0,0]]"), "{behind}");
    assert!(rx.try_recv().is_err(), "another start or a lagging copy cleared a stop");
    // Only the stop without a known file matches this comparison.
    assert!(compare(json!([[manager,second,1,0]])).ends_with("[]"));
    rx.try_recv().expect("notice when the stop without a file clears");
    assert_eq!(read()["stopped"], "source", "a different file cleared the known stop");
    let level = json!([[manager,FILE,1,6]]);
    assert!(compare(level.clone()).ends_with("[]"));
    rx.try_recv().expect("notice when comparison clears the stops");
    assert!(read().get("stopped").is_none());
    assert!(compare(level).ends_with("[]"));
    assert!(rx.try_recv().is_err(), "a repeated comparison published a notice");
}

/// What an agent asks without waiting is in the conversation before its row is in the copy
/// (services.md 4): the machine sends again what did not get through, and one row makes one
/// card. Red: a question lost when its card cannot be written, or two cards when the service
/// ends between the card and the copy.
pub fn output_question() {
    let (c, server) = api();
    let table = workriver_unit::new_id();
    let agent = &c.users.as_ref().unwrap().manager;
    let _ws = bind(&c, &server, node::A, &table, &workriver_unit::new_id(), json!([]));
    let body = json!({"item":"q","text":"Which one?","questions":[{"title":"Which one?","options":["a","b"]}]}).to_string();
    let row = |seq, part, kind: &str, body: &str| json!({"Event":{"seq":seq,"part":part,"generation":1,"turn":1,"kind":kind,"at":"2026-12-28T14:02:00.000Z","body":body}});
    let send = |page| post(&c, "output", node::A, &table, json!({"agent":agent,"generation":1,"file":FILE,"page":page}));
    let page = json!({"Rows":{"after":0,"through":2,"rows":[row(1,0,"tool","{}"),row(2,0,"message",&body)]}});
    let main = c.n.raw();
    let copy = Connection::open(c.data.join("output.sqlite")).unwrap();
    let cards = || main.query_row("SELECT count(*) FROM message WHERE record_kind='question'", [], |r| r.get::<_, i64>(0)).unwrap();
    let position = || copy.query_row("SELECT coalesce(max(seq),0) FROM output_file", [], |r| r.get::<_, i64>(0)).unwrap();
    let fails = |db: &Connection, table: &str| db.execute_batch(&format!("CREATE TRIGGER cut BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT,'cut'); END")).unwrap();
    let again = |db: &Connection| db.execute_batch("DROP TRIGGER cut").unwrap();

    fails(&main, "message");
    let answer = send(page.clone());
    assert!(answer.starts_with("HTTP/1.1 500"), "{answer}");
    assert_eq!((cards(), position()), (0, 0), "the copy went past a question with no card");
    again(&main);

    fails(&copy, "output");
    let answer = send(page.clone());
    assert!(answer.starts_with("HTTP/1.1 500"), "{answer}");
    assert_eq!((cards(), position()), (1, 0), "the card is first");
    again(&copy);

    for _ in 0..2 {
        let answer = send(page.clone());
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert_eq!((cards(), position()), (1, 2));
    }
    // Only a whole message asks: another kind with the same words and a row in pieces are output.
    let answer = send(json!({"Rows":{"after":2,"through":3,"rows":[row(3,0,"other",&body)]}}));
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    let answer = send(json!({"Rows":{"after":3,"through":4,"offset":0,"rows":[row(4,1,"message",&body)]}}));
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert_eq!((cards(), position()), (1, 4));
}

pub(super) fn copy(data: &Path) -> Connection {
    Connection::open_with_flags(data.join("output.sqlite"), workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

pub(super) fn source(path: &Path, bodies: &[(&str, &str)]) -> String {
    let (_, loaded) = workriver_sidecar::file::Writer::open(path, 1).unwrap();
    let mut db = Connection::open(path).unwrap();
    let tx = db.transaction().unwrap();
    for (kind, body) in bodies {
        tx.execute("INSERT INTO event(generation,turn,kind,at,body,raw,raw_size) VALUES(1,2,?1,'then',?2,'raw-only',8)", [kind, body]).unwrap();
    }
    tx.execute("INSERT INTO entry(id,kind,what,order_no,no,void,state,result,generation,turn,at) VALUES('entry-only','prompt','{}',1,1,0,'todo',NULL,1,2,'then')", []).unwrap();
    tx.commit().unwrap();
    loaded.file
}

// Capture one real request. The peer may change just the answer after commit.
async fn capture<T>(socket: &Path, proxy: &tokio::net::UnixListener, call: impl Future<Output=T>, tail: &str) -> (T, serde_json::Value) {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::UnixStream;
    let peer = async {
        let mut client = BufReader::new(proxy.accept().await.unwrap().0);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") { assert_ne!(client.read_line(&mut head).await.unwrap(), 0); }
        assert!(head.starts_with("POST /api/v1/output HTTP/1.1\r\n"));
        let size = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
        let mut bytes = vec![0; size];
        client.read_exact(&mut bytes).await.unwrap();
        let mut server = UnixStream::connect(socket).await.unwrap();
        server.write_all(head.as_bytes()).await.unwrap();
        server.write_all(&bytes).await.unwrap();
        let mut answer = Vec::new();
        server.read_to_end(&mut answer).await.unwrap();
        if tail == "lost" { answer.clear(); } else if tail == "short" { answer.pop(); } else { answer.extend(tail.as_bytes()); }
        client.write_all(&answer).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    };
    tokio::pin!(call);
    tokio::select! {
        biased;
        request = peer => (call.await, request),
        _ = &mut call => panic!("sender finished before the peer answered"),
    }
}

pub fn approval_output() {
    use workriver::inputs::{self, Choice, Offer};
    use workriver::link::client::OutputSender;
    let (c, server) = api();
    let (root, _machine) = super::reads::machine(&c, node::A);
    let table = c.until("machine registered", End::Input, || server.bound(&c.n.me)).command_table.clone();
    let agent = &c.users.as_ref().unwrap().manager;
    let request = inputs::Request { request: 1, turn: 2, kind: "file".into(), source: None, summary: "a change".into(),
        cwd: None, why: None, why_kind: None, offer: Offer::Options(vec![Choice { id: "decline".into(), label: None }]) };
    c.b().write(|u| inputs::raise(c.b(),u,agent,1,request.clone(),|u,id,text| agents::card(c.b(),c.n.chat,u,agent,id,text))).unwrap();
    let url = format!("/api/approvals/{}/request", c.n.approval_id(agent,1,1));
    let user = c.user_token();
    let get = || c.http("GET",&url,&user,None);
    let text = "字".repeat(PAGE_BYTES / 3 + 1);
    let ask = json!({"kind":"file","item":"x","text":text}).to_string();
    let change = json!({"item":"x","diff":text}).to_string();
    let machine = workriver::dev::instance(&root.path().join("machine"), agent).unwrap();
    let path = machine.join("output.sqlite");
    source(&path, &[("request",&ask), ("tool",r#"{"item":"x","diff":"old"}"#), ("tool",&change),
        ("tool",r#"{"item":"x","diff":"another start"}"#)]);
    Connection::open(&path).unwrap().execute("UPDATE event SET generation=2 WHERE seq=4", []).unwrap();
    assert_eq!(c.ok("GET",&format!("/api/agents/{agent}/output?row=1"),&user,None)["item"]["large"]["body"],ask.len());
    assert_eq!(get().0,404,"no fallback to the request on this machine");
    let socket = c.data.join("api.sock");
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let mut sender = OutputSender::open(&machine.join("output.sqlite"),agent,1,&socket,&c.n.me,&table).await.unwrap().expect("the writer made the file");
        for (position, expected) in [(0,None),(1,None),(2,Some("old")),(2,Some("old")),(3,Some(text.as_str())),(4,Some(text.as_str()))] {
            if position == 4 {
                assert!(!sender.send().await.unwrap());
                started_again(&c, agent);
                sender = OutputSender::open(&machine.join("output.sqlite"),agent,2,&socket,&c.n.me,&table).await.unwrap().unwrap();
            }
            assert!(sender.send().await.unwrap());
            assert_eq!(sender.position(),position);
            let (status, got) = get();
            if position == 0 {
                assert_eq!(status,404);
                continue
            }
            assert_eq!(status,200);
            assert!(got["request"]["body"].to_string()==ask);
            assert!(got.get("item").is_some());
            assert!(got["item"]["body"]["diff"].as_str()==expected,"position {position}");
        }
        assert!(!sender.send().await.unwrap());
    });
    for (generation,seq) in [(1,2),(2,1)] {
        c.n.ask_at(agent,generation,seq);
        let id = c.n.approval_id(agent,generation,seq);
        let (status, got) = c.http("GET",&format!("/api/approvals/{id}/request"),&user,None);
        assert_eq!(status,404);
        assert_eq!(got["refused"]["code"], "inputs.request_not_here");
    }
}

pub fn output_pages() {
    use workriver::link::client::{OutputSender, OutputError};
    let (c, server) = api();
    let table = workriver_unit::new_id();
    let manager = &c.users.as_ref().unwrap().manager;
    let socket = c.data.join("api.sock");
    let proxy = c.data.join("capture");
    let log = Arc::new(Mutex::new(Vec::new()));
    let events = log.clone();
    assert!(c.parts().output.at_commit.set(Box::new(move |committed,_,seq| {
        if committed { guard(&events).push(("commit",seq)); }
    })).is_ok());
    let path = c.data.join("source");
    let bodies: Vec<_> = (1..=501).map(|n| format!(r#"{{"text":"delta-{n}"}}"#)).collect();
    let exact = format!(r#"{{"item":"early","x":"{}"}}"#, "x".repeat(PAGE_BYTES-23));
    assert_eq!(exact.len(), PAGE_BYTES);
    let large = format!("\"{}字\"", "x".repeat(PAGE_BYTES-4));
    assert_eq!(large.len(), PAGE_BYTES+1);
    let tool = format!(r#"{{"data":"{}字","item":"late"}}"#, "z".repeat(PAGE_BYTES-10));
    let mut input: Vec<_> = bodies.iter().map(|s| ("delta", s.as_str())).collect();
    input.extend([("frame","{}"),("tool",exact.as_str()),("delta","{}"),("delta",large.as_str()),
        ("delta","{}"),("tool",tool.as_str()),("frame","{}")]);
    let file = source(&path, &input);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let before = rt.block_on(OutputSender::open(&path, manager, 1, &socket, &c.n.me, &table));
    assert!(matches!(before, Err(OutputError::Unavailable(e)) if e.to_string().contains("registered")));
    let (root, _machine) = super::reads::machine(&c, node::A);
    let table = c.until("machine registered", End::Input, || server.bound(&c.n.me)).command_table.clone();
    let original = workriver::dev::instance(&root.path().join("machine"), manager).unwrap().join("output.sqlite");
    fs::rename(path, &original).unwrap();
    let path = original;
    let events = log.clone();
    let data = c.data.clone();
    let owner = manager.clone();
    let first_file = file.clone();
    assert!(c.node.as_ref().unwrap().output_notice.set(Box::new(move || {
        let seq: u64 = copy(&data).query_row(
            "SELECT seq FROM output_file WHERE agent_id=?1 AND file=?2 AND generation=1",
            [owner.as_str(), &first_file], |r| r.get(0)).unwrap();
        guard(&events).push(("notice",seq));
    })).is_ok());
    let user = c.user_token();
    let read = |query: &str| c.ok("GET", &format!("/api/agents/{manager}/output?{query}"), &user, None);
    // The sender has not been called. Even here, where the raw read
    // reaches the source, ordinary reads must stop at the copy.
    assert_eq!(read("row=1")["item"]["body"]["text"], "delta-1");
    let empty = read("");
    assert_eq!(empty["items"].as_array().unwrap().len(), 0, "source leaked before send");
    // The sender reads no frame: one it read of these would be its row's error.
    Connection::open(&path).unwrap().execute("UPDATE event SET raw_size=NULL", []).unwrap();
    let db = copy(&c.data);
    rt.block_on(async {
        let listener = tokio::net::UnixListener::bind(&proxy).unwrap();
        let open = || OutputSender::open(&path, manager, 1, &proxy, &c.n.me, &table);
        let start = async || {
            let (sender, query) = capture(&socket, &listener, open(), "").await;
            assert_eq!(query, json!({"agent":manager,"generation":1,"file":file}));
            sender
        };
        let items = vec![(manager.clone(),file.clone(),1,1);500];
        for tail in ["short","lost"] {
            let (answer, request) = capture(&socket,&listener,OutputSender::compare(&proxy,&c.n.me,&table,items.clone()),tail).await;
            assert_eq!(request,json!({"compare":items}));
            assert!(matches!(answer,Err(OutputError::Unavailable(_))));
        }
        assert!(matches!(OutputSender::compare(&socket,&c.n.me,"unknown",items.clone()).await,Err(OutputError::Refused(_))));
        assert_eq!(OutputSender::compare(&socket,&c.n.me,&table,items).await.unwrap().len(),500);
        let refused = OutputSender::open(&path, manager, 1, &socket, &c.n.me, "unknown").await;
        assert!(matches!(refused, Err(OutputError::Refused(why)) if why.contains("table")));
        let missing = OutputSender::open(&c.data.join("missing"), manager, 1, &socket, &c.n.me, &table).await;
        assert!(matches!(missing, Err(OutputError::Source(..))));
        let mut sender = start().await.unwrap().expect("the writer made the file");
        let writer = Connection::open(c.data.join("output.sqlite")).unwrap();
        writer.execute_batch("CREATE TRIGGER fail_append BEFORE INSERT ON output
            BEGIN SELECT RAISE(ABORT, 'append interrupted'); END").unwrap();
        let (failed, _) = capture(&socket, &listener, sender.send(), "").await;
        assert!(matches!(&failed, Err(OutputError::Unavailable(e)) if e.to_string().contains("append interrupted")), "{failed:?}");
        assert!(guard(&log).is_empty(), "rolled back");
        assert!(read("").get("stopped").is_none(), "a 500 will be retried");
        writer.execute_batch("DROP TRIGGER fail_append").unwrap();
        sender = start().await.unwrap().expect("the writer made the file");
        assert_eq!(sender.position(), 0);
        let mut sent: Vec<(u64, String)> = Vec::new();
        for (after, through, count, part, tail) in [
            (0,500,500,0,"short"), (500,501,1,0,"!"), (501,503,1,0,""), (503,504,1,0,""),
            (504,504,1,1,"short"), (504,505,1,2,""), (505,506,1,0,""), (506,506,1,1,""),
            (506,507,1,2,""), (507,508,0,0,""),
        ] {
            assert_eq!(sender.position(), after);
            let (result, request) = capture(&socket, &listener, sender.send(), tail).await;
            if !tail.is_empty() {
                assert!(matches!(result, Err(OutputError::Unavailable(_))), "{result:?}");
                sender = start().await.unwrap().expect("the writer made the file");
            } else {
                assert!(result.unwrap());
            }
            assert_eq!(sender.position(), through);
            // The answer ended, including the publication step.
            let events = std::mem::take(&mut *guard(&log));
            if after == through {
                assert_eq!(events, [("commit",through)], "unfinished row");
            } else {
                assert_eq!(events, [("commit",through),("notice",through)], "through {through}");
            }
            if after == 0 {
                let replay = post(&c, "output", node::A, &table, request.clone());
                assert!(replay.starts_with("HTTP/1.1 200"));
                assert_eq!(std::mem::take(&mut *guard(&log)), [("commit",through)], "replay");
            }
            if part == 1 {
                assert_eq!(read("limit=1")["items"][0]["seq"], after, "unfinished row");
            }
            let page = &request["page"];
            if part == 2 {
                assert_eq!(page["Rows"]["offset"], sent.last().unwrap().1.len());
            }
            let rows = if after == through {
                assert_eq!(page["Piece"]["after"], after);
                assert_eq!(page["Piece"]["offset"], 0);
                vec![page["Piece"]["row"].clone()]
            } else {
                assert_eq!(page["Rows"]["after"], after);
                assert_eq!(page["Rows"]["through"], through);
                page["Rows"]["rows"].as_array().unwrap().clone()
            };
            assert_eq!(rows.len(), count);
            for row in rows {
                let event = &row["Event"];
                assert_eq!(event["part"], part);
                let seq = event["seq"].as_u64().unwrap();
                let (kind, body) = input[seq as usize-1];
                let text = event["body"].as_str().unwrap();
                let item = match (seq, part) {
                    (503, 0) => Some("early"), (507, 1) => Some("late"), _ => None,
                };
                assert!(row == json!({"Event":{"seq":seq,"part":part,"generation":1,"turn":2,"at":"then","kind":kind,"body":text,"item":item}}), "row {seq}/{part}");
                if part <= 1 { sent.push((seq,String::new())); }
                sent.last_mut().unwrap().1.push_str(text);
                if part != 1 { assert!(sent.last().unwrap().1 == body, "row {seq}"); }
                let stored = db.query_row("SELECT body,item FROM output WHERE seq=?1 AND part=?2",
                    (seq, part), |r| Ok((r.get::<_,String>(0)?, r.get::<_,Option<String>>(1)?))).unwrap();
                assert!(stored.0 == text && stored.1.as_deref() == item, "stored {seq}/{part}");
            }
            assert!(!request.to_string().contains("-only"));
        }
        assert!(!sender.send().await.unwrap());
        assert_eq!(sent.iter().map(|s| s.0).collect::<Vec<_>>(), (1..=507).filter(|n| *n != 502).collect::<Vec<_>>());
        let expected = (1..=507).filter(|n| *n != 502).collect::<Vec<u64>>();
        for (direction, start, next) in [("after", Some(&empty["upto"]), "newer"), ("before", None, "older")] {
            let mut cursor = start.cloned();
            let mut seen = Vec::new();
            loop {
                let mut query = "limit=120".to_owned();
                if let Some(at) = cursor { query.push_str(&format!("&{direction}={}", at.as_str().unwrap())); }
                let page = read(&query);
                assert!(page.get("file_changed").is_none());
                let items = page["items"].as_array().unwrap();
                assert!(!items.is_empty());
                for r in items {
                    let seq = r["seq"].as_u64().unwrap();
                    let (kind, body) = input[seq as usize-1];
                    assert_eq!(r["kind"], kind);
                    assert!(r.get("raw").is_none());
                    if body.len() > PAGE_BYTES {
                        assert_eq!(r["large"], json!({"body":body.len(),"raw":0}));
                        assert!(r.get("body").is_none());
                    } else {
                        assert!(r["body"].to_string() == body, "body {seq}");
                    }
                }
                let seqs = items.iter().map(|r| r["seq"].as_u64().unwrap());
                if direction == "after" { seen.extend(seqs); } else { seen.splice(0..0, seqs); }
                assert!(seen.len() <= expected.len());
                cursor = page.get(next).cloned();
                if cursor.is_none() { break }
            }
            assert_eq!(seen, expected);
        }
        let earlier = read("");
        // The new sender would fit this entire row in one page. Resume
        // the old sender's shorter first piece at its byte boundary.
        let path = c.data.join("split");
        let file = source(&path, &[("delta", r#""字bc""#)]);
        Connection::open(&path).unwrap().execute("UPDATE event SET generation=2",[]).unwrap();
        started_again(&c, manager);
        let prefix = json!({"agent":manager,"generation":2,"file":file,"page":{"Piece":{"after":0,"offset":0,
            "row":{"Event":{"seq":1,"part":1,"generation":2,"turn":2,"kind":"delta","at":"then","body":r#""字"#}}}}});
        let answer = post(&c,"output",node::A,&table,prefix);
        assert!(answer.ends_with(r#"{"seq":0,"bytes":4,"parts":1}"#), "{answer}");
        let open = OutputSender::open(&path, manager, 2, &proxy, &c.n.me, &table);
        let (sender, _) = capture(&socket, &listener, open, "").await;
        let mut sender = sender.unwrap().expect("the writer made the file");
        let (result, request) = capture(&socket,&listener,sender.send(),"").await;
        assert!(result.unwrap());
        let page = &request["page"]["Rows"];
        assert_eq!(page["offset"], 4);
        assert_eq!(page["rows"][0]["Event"]["part"], 2);
        assert_eq!(page["rows"][0]["Event"]["body"], r#"bc""#);
        assert_eq!(sender.position(), 1);
        let changed = read(&format!("after={}", earlier["upto"].as_str().unwrap()));
        assert_eq!(changed["items"][0]["body"], "字bc");
        assert!(changed.get("file_changed").is_none());

        let large = format!(r#"{{"data":"{}","item":42}}"#, "x".repeat(PAGE_BYTES));
        let item = format!("{}ab", "字".repeat(341)); // 1025 bytes
        let over = format!(r#"{{"item":"{item}"}}"#);
        let large_over = format!(r#"{{"data":"{}","item":"{item}"}}"#, "x".repeat(PAGE_BYTES));
        for (name, body, parts) in [
            ("whole", r#"{"item":42}"#, 1), ("large", large.as_str(), 2),
            ("over", over.as_str(), 1), ("large-over", large_over.as_str(), 2),
        ] {
            let path = c.data.join(name);
            let file = source(&path, &[("tool", body)]);
            let mut sender = OutputSender::open(&path, manager, 1, &socket, &c.n.me, &table).await.unwrap().expect("the writer made the file");
            for _ in 0..parts {
                assert!(sender.send().await.unwrap_or_else(|e| panic!("{name}: {e}")));
            }
            assert_eq!(sender.position(), 1);
            let stored = db.query_row("SELECT count(*), count(item), group_concat(body, '' ORDER BY part) FROM output WHERE file=?1",
                [&file], |r| Ok((r.get::<_, usize>(0)?, r.get::<_, usize>(1)?, r.get::<_, String>(2)?))).unwrap();
            assert_eq!((stored.0, stored.1), (parts, 0), "{name}");
            assert!(stored.2 == body, "{name}");
        }
    });
}

// Every tap writes one complete line, in the order the machine took it.
// A gate is armed for one point only. The release may come from a later process.
pub(super) fn observe(root: PathBuf) -> sidecars::OutputTap {
    let log = Mutex::new(fs::OpenOptions::new().create(true).append(true).open(root.join("trace")).unwrap());
    Arc::new(move |event| {
        if event == "opening" { return }
        let point = event.split_whitespace().next().unwrap();
        guard(&log).write_all(format!("{event}\n").as_bytes()).unwrap();
        // Queue transitions are recorded under the queue lock. Never hold them.
        if matches!(point, "hello" | "head" | "end" | "exit" | "empty") { return }
        if let Some(a) = event.strip_prefix("scanned ") { hold(&root,&format!("scanned-{a}")); }
        hold(&root, point);
    })
}

pub(super) fn trace(root: &Path) -> String {
    let text = fs::read_to_string(root.join("trace")).unwrap_or_default();
    text[..text.rfind('\n').map_or(0, |i| i+1)].to_owned()
}

pub(super) fn reached(wait: &impl Wait, root: &Path, marker: &str) -> String {
    wait.until(marker, End::Event, || {
        let log = trace(root);
        assert!(!log.contains("failed "), "{log}");
        log.contains(marker).then_some(log)
    })
}

fn held(wait: &impl Wait, gate: &UnixListener) -> std::os::unix::net::UnixStream {
    gate.set_nonblocking(true).unwrap();
    wait.until("output gate", End::TestAction, || incoming(gate))
}

fn arm(root: &Path, point: &str) {
    fs::write(root.join(point), "").unwrap();
}

fn release(mut s: std::os::unix::net::UnixStream) {
    s.write_all(&[1]).unwrap();
}

// Read both ways across real page boundaries. Compare every physical key,
// including the cut between pieces, and reassemble only committed rows.
fn compare(data: &Path, path: &Path, agent: &str) {
    let db = copy(data);
    let mut conn = Connection::open_with_flags(path, workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    // The file identity, head and original bodies must describe the same instant.
    let source = conn.transaction().unwrap();
    let file: String = source.query_row("SELECT value FROM meta WHERE key='file'", [], |r| r.get(0)).unwrap();
    let last: u64 = source.query_row("SELECT max(seq) FROM event", [], |r| r.get(0)).unwrap();
    let mut heads = source.prepare("SELECT generation,max(seq) FROM event GROUP BY generation").unwrap();
    for pair in heads.query_map([],|r| Ok((r.get::<_,u32>(0)?,r.get::<_,u64>(1)?))).unwrap() {
        let (g,n) = pair.unwrap();
        let stored: u64 = db.query_row("SELECT seq FROM output_file WHERE agent_id=?1 AND file=?2 AND generation=?3",
            (agent,&file,g),|r| r.get(0)).unwrap();
        assert_eq!(stored,n,"start {g}");
    }
    let mut q = source.prepare("SELECT seq,generation,turn,kind,at,body FROM event WHERE kind!='frame' ORDER BY seq").unwrap();
    let mut expected = Vec::new();
    let mut rows = q.query([]).unwrap();
    while let Some(r) = rows.next().unwrap() {
        let body: String = r.get(5).unwrap();
        let head = (r.get::<_,u64>(0).unwrap(),r.get::<_,u32>(1).unwrap(),r.get::<_,u32>(2).unwrap(),r.get::<_,String>(3).unwrap(),r.get::<_,String>(4).unwrap());
        let mut rest = body.as_str();
        let mut part = u32::from(rest.len() > PAGE_BYTES);
        while !rest.is_empty() {
            let (piece, tail) = rest.split_at(rest.floor_char_boundary(PAGE_BYTES));
            expected.push((head.clone(),part,piece.to_owned()));
            rest = tail;
            part += 1;
        }
    }
    let bodies: String = source.query_row("SELECT group_concat(body,'' ORDER BY seq) FROM event WHERE kind!='frame'", [], |r| r.get(0)).unwrap();
    for (cmp, order, mut key) in [(">", "ASC", (0,0)), ("<", "DESC", (last+1,0))] {
        let mut q = db.prepare(&format!("SELECT seq,generation,turn,kind,at,part,body FROM output
            WHERE agent_id=?1 AND file=?2 AND seq<=?3 AND (seq,part) {cmp} (?4,?5)
            ORDER BY seq {order},part {order} LIMIT 137")).unwrap();
        let mut got: Vec<((u64,u32,u32,String,String),u32,String)> = Vec::new();
        loop {
            let page = q.query_map((agent,&file,last,key.0,key.1), |r| Ok(((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?),r.get(5)?,r.get(6)?))).unwrap();
            let start = got.len();
            for row in page {
                let row = row.unwrap();
                key = (row.0.0,row.1);
                got.push(row);
            }
            if got.len() == start { break }
        }
        if order == "DESC" { got.reverse(); }
        assert_eq!(got.len(), expected.len());
        for (n, (a,b)) in got.iter().zip(&expected).enumerate() { assert!(a == b, "{order} key or bytes at {n}"); }
        let whole = got.iter().map(|r| r.2.as_str()).collect::<String>();
        assert!(whole == bodies);
    }
}

/// Only a start the agent has had sends output.
fn started_again(c: &Case, agent: &AgentId) {
    assert_eq!(c.n.raw().execute("UPDATE agent SET generation=2 WHERE id=?1", [agent.as_str()]).unwrap(), 1);
}

pub(super) fn interrupt(run: &mut Run, root: &Path, port: u16, gate: UnixListener, point: &str, cut: Option<&str>) {
    use std::os::unix::net::UnixStream;
    let data = root.join("data");
    let (id, table): (String, String) = ro(&data).query_row(
        "SELECT agent.id,machine.command_table FROM agent JOIN machine ON agent.machine_id=machine.id WHERE agent.role='manager' AND agent.state='closed'",
        [], |r| Ok((r.get(0)?,r.get(1)?))).unwrap();
    let dir = workriver::dev::instance(&root.join("machine"), &AgentId::parse(&id).unwrap()).unwrap();
    let path = dir.join("output.sqlite");
    workriver::store::machine::sample_launches(&root.join("machine"),&[(AgentId::parse(&id).unwrap(),1)]).unwrap();
    let first = held(run, &gate);
    let piece = point == "O4";
    let text = if piece { format!("\"{}字\"", "b".repeat(PAGE_BYTES)) } else { "\"two\"".to_owned() };
    let values: Vec<_> = (1..=500).map(|n| format!("\"row-{n}\"")).collect();
    let mut rows: Vec<_> = values.iter().map(|s| ("delta",s.as_str())).collect();
    rows.push(("delta", &text));
    let file = source(&path, &rows);
    if point=="O5" {
        arm(root,"answering");
        release(first);
        let answer = held(run,&gate);
        let log = trace(root);
        assert!(log.contains("compare\n") && !log.contains("position "),"{log}");
        if cut.is_some() {
            run.data.take().unwrap().kill();
            reached(run,root,"left\n");
            assert_eq!(marks(&root.join("machine")),0);
            run.data = Some(Service::start(root, "--link-data-service", port, point));
        } else { release(answer); }
        reached(run,root,&format!("idle {id} 501"));
        compare(&data,&path,&id);
        return
    }
    arm(root, "round");
    release(first);
    let prev = held(run, &gate);
    assert!(trace(root).contains(&format!("round {id} 500 ")));
    arm(root, match point { "O1" => "send", "O1M" => "half", "O4" => "round", _ => point });
    release(prev);
    let at = held(run, &gate);
    // Only the test client splits the request for the data-side interruption.
    let mut half = None;
    if point == "O1" {
        let body = json!({"agent":id,"generation":1,"file":file,"page":{"Rows":{"after":500,"through":501,"rows":[
            {"Event":{"seq":501,"part":0,"generation":1,"turn":2,"kind":"delta","at":"then","body":text}}]}}}).to_string();
        let mut s = UnixStream::connect(data.join("api.sock")).unwrap();
        write!(s, "POST /api/v1/output HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\nx-workriver-machine: {}\r\nx-workriver-command-table: {table}\r\n\r\n", body.len(), node::A).unwrap();
        s.write_all(&body.as_bytes()[..body.len()/2]).unwrap();
        half = Some((s, body[body.len()/2..].to_owned()));
    }
    println!("{point} reached after 500");
    let machine = cut.is_some_and(|s| s.starts_with('M'));
    if cut.is_some() {
        let service = if machine { &mut run.machine } else { run.data.as_mut().unwrap() };
        service.kill();
        println!("{point} {} exited", service.child.id());
        if !machine { run.data.take(); }
    }
    if let Some((mut s, rest)) = half {
        if cut.is_none() { s.write_all(rest.as_bytes()).unwrap(); }
        s.set_nonblocking(true).unwrap();
        let mut answer = Vec::new();
        run.until("end of output answer", End::Event, || match s.read_to_end(&mut answer) {
            Ok(_) => Some(()),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => None,
            Err(e) if cut.is_some() && e.kind() == std::io::ErrorKind::ConnectionReset => Some(()),
            Err(e) => panic!("{e}"),
        });
        if cut.is_some() { assert!(answer.is_empty()); }
        else { assert!(String::from_utf8(answer).unwrap().ends_with(r#"{"seq":501,"bytes":0,"parts":0}"#)); }
    }
    if cut.is_some() {
        arm(root, "position");
        if machine {
            if point == "O3" { release(at); }
            run.machine = Service::start(root, "--link-machine-service", port, point);
        } else {
            if matches!(point, "O1" | "O4") { release(at); }
            reached(run,root,"left\n");
            run.data = Some(Service::start(root, "--link-data-service", port, point));
        }
        let resumed = run.until("new position query", End::Event, || {
            let log = trace(root);
            assert!(!log.contains("failed "),"{log}");
            if let Some((_,walk)) = log.split_once("walked\n") {
                assert!(!walk.contains("walked\nschedule\nempty\n"),"no files on reconnect: {log}");
            }
            incoming(&gate)
        });
        let pos = if point == "O3" { 501 } else { 500 };
        let log = trace(root);
        assert_eq!(log.lines().filter(|s| s.starts_with("position ")).collect::<Vec<_>>(),
            [format!("position {id} 0"),format!("position {id} {pos}")], "{log}");
        let db = copy(&data);
        let (count,visible): (u64,u64) = db.query_row("SELECT count(*),sum(o.seq<=f.seq) FROM output o JOIN output_file f USING(agent_id,file,generation)", [], |r| Ok((r.get(0)?,r.get(1)?))).unwrap();
        assert_eq!((count,visible), (pos+u64::from(piece),pos));
        if piece {
            let prefix: String = db.query_row("SELECT body FROM output WHERE seq=501 AND part=1", [], |r| r.get(0)).unwrap();
            assert!(prefix == text[..PAGE_BYTES]);
        }
        println!("{point} queried {pos}, physical {count}, visible {visible}");
        release(resumed);
    } else { release(at); }
    let log = reached(run, root, &format!("idle {id} 501"));
    if cut.is_some() {
        assert!(!log.contains("single\n"),"a reconnect asked for the same file twice: {log}");
        let tail = log.rsplit_once("position ").unwrap().1;
        let sends: Vec<_> = tail.lines().filter(|s| s.starts_with("send ")).collect();
        let parts: &[u32] = match point { "O3" => &[], "O4" => &[2], _ => &[0] };
        assert_eq!(sends, parts.iter().map(|part| format!("send {id} 500 {part} {file}")).collect::<Vec<_>>());
    }
    compare(&data, &path, &id);
    println!("{point} committed 501, both directions match");
}

// One real machine process and the real data service in this process.
fn live(f: impl FnOnce(&mut Case, &mut Run, &Path, &workriver::link::server::Server, &UnixListener)) {
    let mut owner = Owner::new();
    let data = owner.data.clone();
    let root = data.parent().unwrap();
    owner.data = root.join("machine");
    node::here(&data, &data, 0);
    node::here(&owner.data, &data, 0);
    let port = free_port();
    #[cfg(target_os = "macos")]
    assert_eq!(Command::new("lsof").args(["-nP",&format!("-iTCP:{port}"),"-sTCP:LISTEN"]).status().unwrap().code(), Some(1));
    let gate = UnixListener::bind(root.join("gate")).unwrap();
    let opened = data_up(&data);
    let server = opened.opened.link().clone();
    let path = root.to_owned();
    assert!(opened.opened.parts().output.at_commit.set(Box::new(move |committed,agent,_| {
        if committed { hold(&path, &format!("commit-{agent}")); }
    })).is_ok());
    let mut run = Run { by: *CASE_END, machine: Service::start(root, "--link-machine-service", port, "Output"), data: None };
    run.until("machine listening",End::TestAction,||root.join("ready").exists().then_some(()));
    let mut c = Case::build(opened, data.clone(), port, None, false, true);
    f(&mut c, &mut run, root, &server, &gate);
}

fn head(path: &Path) -> u64 {
    workriver_sidecar::file::Reader::open(path).unwrap().head().unwrap()
}

fn caught_up(run: &Run, root: &Path, agent: &AgentId, path: &Path) -> u64 {
    run.until("read through the source head", End::Event, || {
        let log = trace(root);
        assert!(!log.contains("failed "),"{log}");
        let last = head(path);
        log.contains(&format!("idle {agent} {last}\n")).then_some(last)
    })
}

pub fn live_rows() {
    live(|c,run,root,server,gate| {
        let opening = server.bound(&c.n.me).expect("the machine is bound");
        let x = c.start_x_unwaited();
        up(c, &x, 1);
        let dir = root.join("machine/agents").join(x.as_str());
        let path = dir.join("output.sqlite");
        caught_up(run,root,&x,&path);
        // Hold the answer for the final page. Let the next head reach the queue twice.
        arm(root, &format!("commit-{x}"));
        c.post(&x, "reply");
        let answer = held(run, gate);
        c.until("first reply ended",End::Input,|| (c.agent(&x).ended_turn == Some(1)).then_some(()));
        let before = head(&path);
        c.post(&x, "reply");
        let after = run.until("second marked reply ended", End::Input, || {
            if c.agent(&x).ended_turn != Some(2) { return None }
            let n = head(&path);
            (n > before).then_some(n)
        });
        reached(run, root, &format!("head {x} {after}\n"));
        let checkpoint = trace(root).len();
        release(answer);
        run.until("new head still waiting after answer", End::Event, || {
            let log = trace(root);
            let round = log[checkpoint..].lines().find(|l| l.starts_with(&format!("round {x} ")))?;
            assert_eq!(round.split_whitespace().skip(3).filter(|a| *a==x.as_str()).count(),1,"{log}");
            Some(())
        });
        reached(run, root, &format!("idle {x} {after}\n"));
        compare(&c.data,&path,x.as_str());
        // A real sidecar killed just after it commits, before it can send head.
        arm(root, "fail-begun");
        crash(&dir, 1);
        wait_after_crash(c, &x, 1, "first exit");
        let resume = trace(root).len();
        assert_eq!(c.resume(&x),2);
        up(c,&x,2);
        // The first prompt is the restart notice (sidecar.md 9). Cut the reply after its turn.
        let [notice]: [_; 1] = c.n.restarts(&x).try_into().expect("one restart notice");
        c.restart_turn(&x, 2, &thing(&notice.id));
        let prior = caught_up(run,root,&x,&path);
        assert!(prior > after);
        let log = trace(root);
        let first = log[resume..].lines().find(|l| l.starts_with(&format!("send {x} "))).unwrap();
        // The file continues, but the second start has no confirmed row yet.
        assert!(first.starts_with(&format!("send {x} 0 0 ")), "{first}");
        compare(&c.data,&path,x.as_str());
        let reply = thing(&c.post(&x, "reply"));
        wait_after_crash(c, &x, 2, "exit before head");
        assert!(entry(&dir, "prompt", "begun"));
        let last = head(&path);
        assert!(last > prior);
        run.until("exit and disconnect drained",End::Event,||{
            let log = trace(root);
            assert!(!log.contains("failed "), "{log}");
            let finish = log.rfind(&format!("end {x} 2\n"))?.max(log.rfind(&format!("exit {x} 2\n"))?);
            if !log[finish..].contains("empty\n") { return None }
            // A read queued by hello alone cannot satisfy the check after the last notice.
            assert!(log[finish..].contains(&format!("idle {x} {last}\n")), "{log}");
            assert!(!log.contains(&format!("head {x} {last}\n")), "{log}");
            Some(())
        });
        compare(&c.data,&path,x.as_str());
        // A new opening's walk could have copied the tail instead of the exit notices.
        assert!(server.bound(&c.n.me).is_some_and(|b| Arc::ptr_eq(&opening, &b)), "the machine link changed");
        // The reply began without evidence. Only the new notice runs at the third start.
        assert_eq!(c.resume(&x), 3);
        up(c, &x, 3);
        let [old, new]: [_; 2] = c.n.restarts(&x).try_into().expect("two restart notices");
        assert_eq!(old, notice);
        let new = thing(&new.id);
        c.restart_turn(&x, 3, &new);
        assert_eq!(c.dstate(&reply), (State::Unknown, None));
        let prompts: Vec<_> = file_rows(&dir).into_iter().filter(|r| r.kind == "prompt" && r.generation > 1)
            .map(|r| (r.generation, r.body["id"].clone())).collect();
        assert_eq!(prompts, [(2, thing(&old.id)), (2, reply), (3, new)].map(|(g, id)| (g, json!(c.delivery(&id).action()))));
    });
}

pub fn stopped_machine() {
    live(|c,run,root,_,gate| {
        let x = c.start_x_unwaited();
        up(c,&x,1);
        let dir = root.join("machine/agents").join(x.as_str());
        let path = dir.join("output.sqlite");
        c.post(&x,"backlog");
        wait_for_agent(c,&x,1,"turn in progress",End::Input,|s| s==AgentState::Working);
        let from = caught_up(run,root,&x,&path);
        run.machine.kill();
        arm(&dir,"release");
        let last = c.until("marked last row and turn end",End::Event,|| {
            let db = copy(&dir);
            let n = head(&path);
            (n > from+1000 && db.query_row("SELECT kind='state' AND json_extract(body,'$.state')='idle' FROM event WHERE seq=?1",[n],|r| r.get::<_,bool>(0)).unwrap()).then_some(n)
        });
        // Reopening takes the old writer's instance lock before accepting
        // orders. Keep its replacement out of the file until the opening
        // walk alone has copied the first start's entire backlog.
        let restart = trace(root).len();
        arm(root, &format!("start-{x}"));
        run.machine = Service::start_with(root,"--link-machine-service",c.port,"Output",&[x.as_str()]);
        let by = End::By(c.launch_deadline(&root.join("machine"), &x, 2));
        gate.set_nonblocking(true).unwrap();
        let writer = run.until("replacement before opening its file", by, || {
            c.start_row(&x, 2)?;
            incoming(gate)
        });
        run.until("the opening walk drained before releasing the start", by, || {
            c.start_row(&x, 2)?;
            let log = trace(root);
            let first = log[restart..].split_once("empty\n");
            let events = first.map_or(&log[restart..], |(events, _)| events);
            assert!(!events.contains("failed ") && !events.contains("left\n"), "{log}");
            first?;
            let (scan, walk) = events.split_once("walked\n").expect("drained before the walk ended");
            assert!(scan.contains(&format!("scanned {x}\n")), "{log}");
            assert!(walk.contains(&format!("position {x} {from}\n")) && walk.contains(&format!("idle {x} {last}\n")), "{log}");
            Some(())
        });
        compare(&c.data,&path,x.as_str());
        release(writer);
        up(c,&x,2);
        assert!(caught_up(run,root,&x,&path) > last);
        compare(&c.data,&path,x.as_str());
    });
}

pub fn unreadable_output() {
    run("OSource", None);
}

pub(super) fn unreadable(run: &mut Run, root: &Path, gate: &UnixListener) {
    use std::os::unix::fs::PermissionsExt;
    use workriver_sidecar::file::{Row, Tx, Writer};

    let data = root.join("data");
    let id: String = ro(&data).query_row("SELECT id FROM agent WHERE role='manager'", [], |r| r.get(0)).unwrap();
    let agent = AgentId::parse(&id).unwrap();
    let path = workriver::dev::instance(&root.join("machine"), &agent).unwrap().join("output.sqlite");
    workriver::store::machine::sample_launches(&root.join("machine"),&[(agent.clone(),1)]).unwrap();
    let (mut writer, _) = Writer::open(&path, 1).unwrap();
    writer.commit(&Tx { rows: vec![Row { seq: 1, generation: 1, turn: 1, kind: "delta".into(),
        at: "then".into(), body: json!({"text":"here"}), raw: None }], entries: vec![] }).unwrap();
    drop(writer);
    let permissions = fs::metadata(&path).unwrap().permissions();
    fs::set_permissions(&path, fs::Permissions::from_mode(0)).unwrap();

    release(held(run, gate));
    run.until("read the source error on the first service", End::Event, || root.join("reported").exists().then_some(()));

    // The machine stays up. Before it walks, the new service knows nothing.
    arm(root, "walk");
    run.data.take().unwrap().kill();
    let opened = data_up(&data);
    let link = opened.opened.link().clone();
    let mut c = Case::from_up(opened, &data, 0);
    c.port = c.node.as_ref().unwrap().addr().port();
    let url = format!("/api/agents/{agent}/output");
    let user = c.user_token();
    let read = || c.ok("GET", &url, &user, None);
    let walk = held(run, gate);
    assert!(read().get("stopped").is_none());
    arm(root, "failed");
    release(walk);
    release(held(run, gate));
    assert_eq!(read()["stopped"], "source");

    link.gates.cut.send_replace(true);
    run.until("link down", End::Event, || link.bound(&c.n.me).is_none().then_some(()));
    fs::set_permissions(&path, permissions).unwrap();
    arm(root, "idle");
    link.gates.cut.send_replace(false);
    release(held(run, gate));
    let page = read();
    assert_eq!(page["items"][0]["body"]["text"], "here");
    assert!(page.get("stopped").is_none());
}

pub fn empty_output() { making_output(false); }
pub fn output_without_identity() { making_output(true); }

fn making_output(schema: bool) {
    use futures_util::SinkExt;
    use tokio_tungstenite::tungstenite::Message;
    use workriver_sidecar::file::{FORMAT, Row, Tx, Writer};

    let output = std::sync::OnceLock::new();
    with_pair("Output", |opened, w| {
        output.set(opened.parts().output).ok().unwrap();
        let machine = opened.parts().data.parent().unwrap().join("machine");
        let file = workriver::dev::instance(&machine, &w.manager.id).unwrap().join("output.sqlite");
        workriver::store::machine::sample_launches(&machine,&[(w.manager.id.clone(),1)]).unwrap();
        // The writer has opened the file, or has just committed the format.
        let conn = Connection::open(file).unwrap();
        if schema {
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
            let tx = conn.unchecked_transaction().unwrap();
            tx.execute_batch(workriver_sidecar::testing::OUTPUT_SCHEMA).unwrap();
            tx.execute("INSERT INTO meta VALUES ('format', ?1)", [FORMAT]).unwrap();
            tx.commit().unwrap();
        }
    }, |server,w,port,token,_,root,run| {
        let agent = &w.manager.id;
        let log = run.until("the walk drained", End::Event, || {
            let log = trace(root);
            log.contains("empty\n").then_some(log)
        });
        assert!(log.contains(&format!("scanned {agent}\n")), "{log}");
        assert_eq!(output.get().unwrap().stopped(agent), None, "{log}");
        assert!(server.gates.output_requested.get().is_none(), "{log}");

        let file = root.join("machine/agents").join(agent.as_str()).join("output.sqlite");
        let (mut writer, _) = Writer::open(&file, 1).unwrap();
        writer.commit(&Tx { rows: vec![Row { seq: 1, generation: 1, turn: 1, kind: "delta".into(),
            at: "then".into(), body: json!({"text":"here"}), raw: None }], entries: vec![] }).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let mut ws = rt.block_on(upgrade(port, token)).unwrap();
        rt.block_on(ws.send(Message::text(hello(agent, 1)))).unwrap();
        reached(run, root, &format!("idle {agent} 1\n"));
        compare(&root.join("data"), &file, agent.as_str());
    });
}

fn marks(machine: &Path) -> usize {
    let db = Connection::open(machine.join("agents/machine.sqlite")).unwrap();
    db.query_row("SELECT count(*) FROM stored",[],|r|r.get(0)).unwrap()
}

pub fn interrupted_start(point: &str) {
    with_link(|_|{}, |server,w,port,_,_,root,run| {
        let machine = root.join("machine");
        let gate = UnixListener::bind(root.join("gate")).unwrap();
        let listener = UnixListener::bind(root.join("writer")).unwrap();
        listener.set_nonblocking(true).unwrap();
        arm(root,"directories");
        let intent = w.intent("cut");
        w.work().delegate(&w.mc,&intent,&w.n.me,None,None).unwrap();
        let a = w.n.put_agent(Role::Worker,&w.project,Some(&intent),&w.n.me,&node::world::model("codex",None)).id;
        w.n.raw().execute("UPDATE agent SET state='starting' WHERE id=?1",[a.as_str()]).unwrap();
        let dir = machine.join("agents").join(a.as_str());
        let early = matches!(point,"keep"|"launch_written"|"marked");
        if early { arm(root,point); }
        cost::start(server,w,&a,intent,&machine);
        let has_row = matches!(point,"row"|"round"|"stored");
        if early {
            let _before = held(run,&gate);
            assert_eq!(dir.join("launch.json").exists(),point!="keep");
            run.machine.kill();
        } else {
            let mut child = run.until("child created",End::TestAction,||incoming(&listener));
            let (pid,born) = sidecar_of(&dir).unwrap();
            if has_row {
                let rows = if point=="row" { 501u32 } else { 1 };
                child.write_all(&rows.to_le_bytes()).unwrap();
                child.read_exact(&mut [0]).unwrap();
            }
            if matches!(point,"round"|"stored") {
                arm(root,point);
                let before = trace(root).len();
                drop(child);
                gate.set_nonblocking(true).unwrap();
                let _after = run.until("last confirmation or mark",End::Event,|| {
                    let log = trace(root);
                    if let Some((_,tail)) = log[before..].split_once("exit ") {
                        assert!(!tail.contains("empty\n"),"drained without {point}: {tail}");
                    }
                    incoming(&gate)
                });
                assert_eq!(marks(&machine),usize::from(point=="stored"));
                run.machine.kill();
            } else {
                run.machine.kill();
                drop(child);
            }
            Fixture.until("writer exited",End::Event,||(!workriver_sidecar::process::runs(
                &workriver_sidecar::process::System,pid,born).unwrap()).then_some(()));
        }
        if point=="row" {
            // The first page of the walk is confirmed, the second still owed.
            arm(root,"round");
            run.machine = Service::start(root,"--link-machine-service",port,"check");
            let _first = held(run,&gate);
            assert!(trace(root).contains(&format!("round {a} 500 ")));
            run.machine.kill();
            assert_eq!(marks(&machine),0,"marked before the last page");
        }
        let before = trace(root).len();
        run.machine = Service::start(root,"--link-machine-service",port,"check");
        let events = run.until("opening walk drained",End::Event,|| {
            let t = trace(root);
            if let Some(r) = server.refused(&w.n.me) { panic!("opening refused: {}",r.reason); }
            let events = &t[before..];
            assert!(!events.contains("failed "),"{events}");
            events.contains("empty\n").then(||events.to_owned())
        });
        let possible = !matches!(point,"keep"|"launch_written");
        assert_eq!(events.contains("scanned "),possible && point!="stored","{events}");
        assert_eq!(events.contains("send "),point=="row","{events}");
        if point=="row" {
            let (_,after) = events.split_once(&format!("round {a} 501 ")).unwrap();
            assert!(after.split_once("stored\n").unwrap().0.contains("read\n"),"{events}");
        }
        if has_row { compare(&root.join("data"),&dir.join("output.sqlite"),a.as_str()); }
        assert_eq!(marks(&machine),usize::from(possible));
    });
}

pub fn batch_failure(status: u16) {
    with_link(|server| {
        let request = AtomicU64::new(0);
        assert!(server.gates.answering_output.set(Box::new(move || {
            // Child comparison and page, old comparison, child page.
            // On 503 also lose the first old page after the batch retries.
            match request.fetch_add(1,Ordering::SeqCst) {
                2 => Some(status),
                5 if status==503 => Some(status),
                _ => None,
            }
        })).is_ok());
    },|server,w,_,_,_,root,run| {
        let machine = root.join("machine");
        let intent = w.intent("batch");
        w.work().delegate(&w.mc,&intent,&w.n.me,None,None).unwrap();
        let live = w.n.put_agent(Role::Worker,&w.project,Some(&intent),&w.n.me,&node::world::model("codex",None)).id;
        w.n.raw().execute("UPDATE agent SET state='starting' WHERE id=?1",[live.as_str()]).unwrap();
        let listener = UnixListener::bind(root.join("writer")).unwrap();
        listener.set_nonblocking(true).unwrap();
        arm(root,"directories");
        cost::start(server,w,&live,intent.clone(),&machine);
        let mut child = run.until("tracked writer",End::TestAction,||incoming(&listener));
        server.gates.cut.send_replace(true);
        run.until("offline",End::Event,||server.bound(&w.n.me).is_none().then_some(()));
        child.write_all(&501u32.to_le_bytes()).unwrap();
        child.read_exact(&mut [0]).unwrap();
        let worker = w.n.put_agent(Role::Worker,&w.project,Some(&intent),&w.n.me,&node::world::model("codex",None));
        let starts = [(w.manager.id.clone(),1),(worker.id.clone(),1)];
        for (a,_) in &starts {
            source(&workriver::dev::instance(&machine,a).unwrap().join("output.sqlite"),&vec![("delta","{}");501]);
        }
        workriver::store::machine::sample_launches(&machine,&starts).unwrap();
        let gate = UnixListener::bind(root.join("gate")).unwrap();
        if status==503 { arm(root,"retry"); }
        let before = trace(root).len();
        server.gates.cut.send_replace(false);
        if status==503 {
            // Hold the first retry of the batch, then the retry of its lost page.
            // Arm the second hold only once the whole batch is being asked again.
            gate.set_nonblocking(true).unwrap();
            let at_gate = |what: &str, end| run.until(what,end,|| {
                let log = trace(root);
                let tail = log[before..].split_once("connected\n")?.1;
                assert!(!tail.contains("failed ") && !tail.contains("left\n") && !tail.contains("empty\n"),"{tail}");
                incoming(&gate)
            });
            let pause = workriver::link::RETRY_FIRST;
            for question in ["compare","single"] {
                let failed = at_gate("retry",End::TestAction);
                arm(root,question);
                let from = Instant::now();
                release(failed);
                let asked = at_gate(question,End::By(from + pause + READ_BACK));
                let elapsed = from.elapsed();
                if question=="compare" { arm(root,"retry"); }
                release(asked);
                assert!(elapsed >= pause,"{question} retried after {elapsed:?}, minimum {pause:?}");
            }
        }
        let events = run.until("batch handled",End::Event,|| {
            let log = trace(root);
            let events = log[before..].split_once("connected\n")?.1;
            events.contains("empty\n").then(||events.to_owned())
        });
        let count = |event: &str| events.lines().filter(|s| s.starts_with(event)).count();
        let (before,after) = events.split_once(&format!("round {live} 501 ")).expect("child's last page confirmed");
        // Even during backoff an old retry must not take a place in the live queue.
        assert!(after.starts_with('\n'),"{events}");
        assert_eq!(count("failed ")+count("retry "),if status==400 {2} else {3},"{events}");
        if status==400 {
            assert_eq!((count("compare"),count("failed "),count("single"),count("send ")),(2,2,0,2),"{events}");
            assert_eq!(marks(&machine),0);
        } else {
            assert_eq!(before.matches("retry ").count(),2,"{events}");
            assert_eq!((count("compare"),count("single"),count("idle ")),(3,1,3),"{events}");
            let lost = after.split_once("retry ").unwrap().1.split_whitespace().next().unwrap();
            assert!(after.contains(&format!("single\nposition {lost} 0\n")),"{events}");
            assert_eq!(marks(&machine),2);
            for (a,_) in &starts {
                assert!(after.contains(&format!("round {a} 500 \n")),"{events}");
                compare(&root.join("data"),&machine.join("agents").join(a.as_str()).join("output.sqlite"),a.as_str());
            }
        }
    });
}

pub fn ended() {
    with_link(|_|{}, |server,w,_,_,_,root,run| {
        let machine = root.join("machine");
        let intent = w.intent("offline");
        let worker = || w.n.put_agent(Role::Worker,&w.project,Some(&intent),&w.n.me,&node::world::model("codex",None)).id;
        let a = worker();
        let b = worker();
        let c = worker();
        let d = worker();
        let dir = |a| workriver::dev::instance(&machine,a).unwrap();
        let file = dir(&a).join("output.sqlite");
        let down = || {
            server.gates.cut.send_replace(true);
            run.until("machine offline", End::Event, || server.bound(&w.n.me).is_none().then_some(()));
        };
        let walk = || {
            let before = trace(root).len();
            server.gates.cut.send_replace(false);
            run.until("walk drained", End::Event, || {
                let log = trace(root);
                let events = log[before..].split_once("connected\n")?.1;
                assert!(!events.contains("failed ") && !events.contains("retry "),"{log}");
                events.contains("empty\n").then(||events.to_owned())
            })
        };
        down();
        let held = workriver_sidecar::host::lock::try_once(file.parent().unwrap()).unwrap();
        // The lost writer is level at the first comparison, but can still write.
        let id = source(&file,&[("delta","{}")]);
        {
            let db = Connection::open(root.join("data/output.sqlite")).unwrap();
            db.execute("INSERT INTO output_file(agent_id,file,generation,seq) VALUES(?1,?2,1,1)",[a.as_str(),&id]).unwrap();
            db.execute("INSERT INTO output(agent_id,file,seq,part,generation,turn,kind,at,body)
                VALUES(?1,?2,1,0,1,2,'delta','then','{}')",[a.as_str(),&id]).unwrap();
        }
        dir(&b);
        fs::write(dir(&c).join("output.sqlite"),"").unwrap();
        let ended = dir(&d).join("output.sqlite");
        source(&ended,&vec![("delta","{}");1001]);
        let starts = [a.clone(),b,c,d.clone()].map(|a|(a,1));
        workriver::store::machine::sample_launches(&machine,&starts).unwrap();
        let first = walk();
        compare(&root.join("data"),&file,a.as_str());
        compare(&root.join("data"),&ended,d.as_str());
        assert_eq!(first.lines().filter(|s|*s=="compare").count(),1,"{first}");
        assert!(first.contains(&format!("idle {a} 1")) && !first.contains(&format!("send {a} ")),"{first}");
        assert_eq!(marks(&machine),3,"lost writer still holds the lock");
        assert!(!Connection::open(machine.join("agents/machine.sqlite")).unwrap().query_row(
            "SELECT EXISTS(SELECT 1 FROM stored JOIN beside USING(id) WHERE agent=?1)",[a.as_str()],
            |r| r.get::<_,bool>(0)).unwrap());
        down();
        let add = |n| {
            Connection::open(&file).unwrap().execute("INSERT INTO event(generation,turn,kind,at,body) VALUES(?1,1,'delta','then','{}')",[n]).unwrap();
        };
        add(1);
        drop(held);
        let second = walk();
        assert_eq!(marks(&machine),4);
        assert!(!second.contains(d.as_str()),"{second}");
        compare(&root.join("data"),&file,a.as_str());
        down();
        let third = walk();
        for event in ["scanned ","compare","single","send "] { assert!(!third.contains(event),"{third}"); }
        down();
        w.n.raw().execute("UPDATE agent SET generation=2 WHERE id=?1",[a.as_str()]).unwrap();
        workriver::store::machine::sample_launches(&machine,&[(a.clone(),2)]).unwrap();
        add(2);
        let last = walk();
        assert!(last.contains(&format!("position {a} 0")),"{last}");
        compare(&root.join("data"),&file,a.as_str());
        assert_eq!(marks(&machine),5);
    });
}

pub fn turns() {
    use futures_util::SinkExt;
    use tokio_tungstenite::tungstenite::Message;
    use workriver_sidecar::protocol::Given;
    let (tx,rx) = std::sync::mpsc::channel();
    with_link(|server| {
        assert!(server.gates.notice.set(Arc::new(move |e| {
            if let Event::Connected {conn,..} = e { tx.send(*conn).unwrap(); }
        })).is_ok());
    }, |server,w,port,token,_,root,run| {
        let gate = UnixListener::bind(root.join("gate")).unwrap();
        let intent = w.intent("backlog");
        let worker = || w.n.put_agent(Role::Worker,&w.project,Some(&intent),&w.n.me,&node::world::model("codex",None)).id;
        let mut agents = [worker(),worker()];
        agents.sort();
        let file = |a: &AgentId| root.join("machine/agents").join(a.as_str()).join("output.sqlite");
        let manager = &w.manager.id;
        server.gates.cut.send_replace(true);
        run.until("link down",End::Event,||server.bound(&w.n.me).is_none().then_some(()));
        for a in [&agents[0],&agents[1],manager] {
            let path = file(a);
            workriver::dev::instance(&root.join("machine"),a).unwrap();
            source(&path,&vec![("delta","{}");if a==manager {1} else {1001}]);
        }
        workriver::store::machine::sample_launches(&root.join("machine"),
            &[(manager.clone(),1),(agents[0].clone(),1),(agents[1].clone(),1)]).unwrap();
        arm(root,&format!("scanned-{manager}"));
        server.gates.cut.send_replace(false);
        let scan = held(run,&gate);
        run.until("new machine bound",End::Input,||server.bound(&w.n.me));
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let mut ws = rt.block_on(upgrade(port,token)).unwrap();
        let mut send = |v: String| rt.block_on(ws.send(Message::text(v))).unwrap();
        send(hello(manager,1));
        let conn = run.receive("sidecar bound",End::Input,&rx);
        let add = |n| {
            Connection::open(file(manager)).unwrap().execute("INSERT INTO event(generation,turn,kind,at,body) VALUES(1,2,'delta','then',?1)",[format!("\"mark-{n}\"")]).unwrap();
            json!({"jsonrpc":"2.0","method":"head","params":{"head":n}}).to_string()
        };
        send(add(2));
        run.until("head handled during walk",End::Input,||{
            let log = trace(root);
            if !log.contains("take 2\n") { return None }
            assert!(log.contains(&format!("head {manager} 2\n")),"{log}");
            Some(())
        });
        arm(root,"round");
        release(scan);
        let round = held(run,&gate);
        arm(root,"schedule");
        release(round);
        let schedule = held(run,&gate);
        arm(root,"take");
        send(add(3));
        let take = held(run,&gate);
        send(add(4));
        reached(run,root,"queued 4\n");
        let before = trace(root).len();
        release(schedule);
        run.until("scheduler chose to yield",End::TestAction,||{
            let t = trace(root);
            let next = &t[before..];
            assert!(!next.contains("send "),"{next}");
            next.contains("yield\n").then_some(())
        });
        let close = Given {id:"close:test".into(),kind:"close".into(),what:json!({"close":{"generation":1}}),order_no:1,no:1,void:false,begun:false};
        assert!(server.publish(conn,FromDaemon::Give{deliveries:vec![close]}));
        let log = reached(run,root,"close close:test ");
        assert!(!log[before..].contains("send "));
        release(take);
        for a in &agents { reached(run,root,&format!("idle {a} 1001")); }
        let log = reached(run,root,&format!("idle {manager} 4"));
        let tail = &log[before..];
        let (waiting, _) = tail.split_once("send ").unwrap();
        assert!(waiting.contains("close close:test "));
        assert_eq!(waiting.lines().filter(|s| *s == "yield").count(), 1, "{waiting}");
        let order: Vec<_> = log.lines().filter_map(|s| s.strip_prefix("send ")).map(|s| s.split_whitespace().next().unwrap()).filter(|a| *a!=manager.as_str()).collect();
        assert_eq!(order,agents.iter().map(AgentId::as_str).cycle().take(6).collect::<Vec<_>>());
        for a in [&agents[0],&agents[1],manager] { compare(&root.join("data"),&file(a),a.as_str()); }
    });
}

pub fn opening_output() {
    use std::sync::OnceLock;
    // The opening reporter is a function pointer. Each case has its own process.
    static ROOT: OnceLock<&Path> = OnceLock::new();
    let gate = OnceLock::new();
    with_pair("Opening", |opened, w| {
        let root = opened.parts().data.parent().unwrap();
        ROOT.set(root).unwrap();
        gate.set(UnixListener::bind(root.join("gate")).unwrap()).unwrap();
        arm(root, "opening");
        let dir = workriver::dev::instance(&root.join("machine"), &w.manager.id).unwrap();
        source(&dir.join("output.sqlite"), &[("delta", "{}")]);
        workriver::store::machine::sample_launches(&root.join("machine"),&[(w.manager.id.clone(),1)]).unwrap();
        opened.on_opening(|_, result| {
            result.unwrap();
            hold(ROOT.get().unwrap(), "opening");
        });
    }, |server, w, _, _, _, root, run| {
        let opening = held(run, gate.get().unwrap());
        let log = trace(root);
        let requested = server.gates.output_requested.get().is_some();
        release(opening);
        assert!(!log.contains("walk\n") && !requested, "output before confirmation: {log}, request={requested}");
        // The output thread may be scheduled late. Check the synchronous
        // publication that wakes it against receipt of the confirmation too.
        let log = reached(run, root, "walked\n");
        assert!(log.starts_with("opening-sent\nconfirmed\nconnected\nwalk\n"), "{log}");
        let log = reached(run, root, &format!("idle {} 1\n", w.manager.id));
        assert!(log.contains("chose-compare ") && log.contains(&format!("chose-page {}\n", w.manager.id)), "{log}");
        assert!(server.gates.output_requested.get().is_some());
    });
}

pub fn retry_output() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let (tx, rx) = std::sync::mpsc::channel();
    with_link(|server| {
        assert!(server.gates.notice.set(Arc::new(move |e| {
            if let Event::Connected { conn, .. } = e { tx.send(*conn).unwrap(); }
        })).is_ok());
    }, |server, w, port, token, _, root, run| {
        let gate = UnixListener::bind(root.join("gate")).unwrap();
        let binding = server.bound(&w.n.me).unwrap();
        let agent = &w.manager.id;
        let path = workriver::dev::instance(&root.join("machine"), agent).unwrap().join("output.sqlite");
        source(&path, &[("tool", r#"{"item":"approval"}"#)]);
        let writer = Connection::open(root.join("data/output.sqlite")).unwrap();
        writer.execute_batch("CREATE TRIGGER fail_append BEFORE INSERT ON output
            BEGIN SELECT RAISE(ABORT, 'append interrupted'); END").unwrap();

        // Only the hello announces the row. Hold its first send until bound.
        arm(root, "send");
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let mut ws = rt.block_on(upgrade(port, token)).unwrap();
        rt.block_on(ws.send(Message::text(hello(agent, 1)))).unwrap();
        let conn = run.receive("sidecar bound", End::Input, &rx);
        let send = held(run, &gate);
        arm(root, "retry");
        release(send);
        let failed = run.until("append refused by the trigger", End::Event, || {
            let log = trace(root);
            assert!(!log.contains("left\n") && !log.contains("failed "), "{log}");
            incoming(&gate)
        });
        let log = trace(root);
        assert!(log.contains("500:") && log.contains("append interrupted"), "{log}");
        writer.execute_batch("DROP TRIGGER fail_append").unwrap();
        let pause = workriver::link::RETRY_FIRST;
        let from = Instant::now();
        let until = from + pause + READ_BACK;
        release(failed);
        run.until("the same row arrived without another head", End::By(until), || {
            assert!(Arc::ptr_eq(&binding, &server.bound(&w.n.me).expect("machine disconnected")));
            let next = trace(root);
            let tail = &next[log.len()..];
            assert!(!tail.contains("failed ") && !tail.contains("retry "), "{next}");
            tail.contains(&format!("idle {agent} 1\n")).then_some(())
        });
        assert!(from.elapsed() >= pause);
        let give = FromDaemon::Give { deliveries: vec![] };
        assert!(server.publish(conn, give.clone()));
        rt.block_on(async {
            tokio::time::timeout_at(until.into(), async {
                loop {
                    match ws.next().await.unwrap().unwrap() {
                        Message::Ping(_) => ws.flush().await.unwrap(),
                        reply => break assert_eq!(reply, Message::text(give.encode())),
                    }
                }
            }).await.expect("give on the original sidecar connection");
        });
        compare(&root.join("data"), &path, agent.as_str());
    });
}

pub fn raw_source() {
    use workriver::store::output::{Page,Row};
    let (c, server) = api();
    let (_root, _machine) = super::reads::machine(&c, node::A);
    c.until("machine registered", End::Input, || server.bound(&c.n.me));
    let agent = &c.users.as_ref().unwrap().manager;
    let user = c.user_token();
    let get = |q: &str| c.http("GET",&format!("/api/agents/{agent}/output?{q}"),&user,None);
    let dir = _root.path().join("machine/agents").join(agent.as_str());
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).unwrap();
    let path = dir.join("output.sqlite");
    let file = source(&path,&[("delta","2"),("frame","3"),("frame","4")]);
    Connection::open(&path).unwrap().execute("UPDATE event SET generation=2",[]).unwrap();
    // Both whole rows survived in the copy. Only the second still has an original.
    for generation in 1..=2 {
        let first = Row::Event { generation,seq:1,turn:2,at:"then".into(),kind:"delta".into(),
            body:generation.to_string(),part:0,item:None };
        c.parts().output.append(agent,&file,generation,&Page::rows(0,1,0,vec![first]).unwrap()).unwrap();
    }
    let old = get(&format!("row=1&file={file}&generation=1"));
    assert_eq!(old.0,404,"old start opened the new frame: {old:?}");
    assert_eq!(old.1["refused"]["code"],"output.unavailable");
    // A frame in the file alone cannot establish that the agent had this start.
    let claim = |generation| {
        let mut row = c.n.row_of(agent);
        row.generation = generation;
        c.n.put_row(&row);
    };
    assert_eq!(get(&format!("row=1&file={file}&generation=2")).0,404);
    claim(2);
    let current = get(&format!("row=1&file={file}&generation=2"));
    assert_eq!(current.0,200);
    assert_eq!(current.1["item"]["file"],file);
    assert_eq!(current.1["item"]["body"],2);
    assert_eq!(current.1["item"]["raw"],"raw-only");
    for q in ["row=1","row=1&generation=2",&format!("row=1&file={file}")] {
        let (status,why) = get(q);
        assert_ne!(status,200);
        assert_eq!(why["refused"]["code"],"output.specify_source");
    }
    for q in [format!("row=1&generation=2&file={FILE}"),format!("raw=1&file={FILE}")] {
        assert_eq!(get(&q).0,404);
    }
    let first = get(&format!("raw=1&file={file}&limit=1")).1;
    assert_eq!(first["items"][0]["seq"],3);
    let second = get(&format!("raw=1&file={file}&limit=1&before={}",first["older"].as_str().unwrap())).1;
    assert_eq!(second["items"][0]["seq"],2);
    assert_eq!(second["items"][0]["file"],file);
    assert_eq!(get("row=2").1["item"]["kind"],"frame");
    let worker = c.n.put_agent(Role::Worker,&c.users.as_ref().unwrap().project,Some(&c.names.intent),
        &c.n.me,&node::world::model("codex",None));
    let token = c.n.agent_token(&worker);
    for query in ["row=1","row=1&generation=1","raw=1",&format!("row=1&file={file}&generation=2")] {
        let (status,denied) = c.http("GET",&format!("/api/agents/{agent}/output?{query}"),&token,None);
        assert_eq!(status,403);
        assert_eq!(denied["refused"]["params"]["row"],"R13");
        assert!(!denied.to_string().contains(&file));
    }

    // Both files have a row 1. Present each local original in turn. A
    // request for the other file must never read the one just opened.
    let saved = c.data.join("second");
    fs::rename(&path,&saved).unwrap();
    claim(3);
    let third = source(&path,&[("delta","33")]);
    Connection::open(&path).unwrap().execute("UPDATE event SET generation=3",[]).unwrap();
    let next = Row::Event { generation:3,seq:1,turn:2,at:"then".into(),kind:"delta".into(),
        body:"33".into(),part:0,item:None };
    c.parts().output.append(agent,&third,3,&Page::rows(0,1,0,vec![next]).unwrap()).unwrap();
    let page = get("").1;
    assert_eq!(page["items"].as_array().unwrap().iter().map(|r| (
        r["file"].as_str().unwrap(),r["generation"].as_u64().unwrap(),r["seq"].as_u64().unwrap()
    )).collect::<Vec<_>>(),[(&*file,1,1),(&*file,2,1),(&*third,3,1)]);
    let two = format!("row=1&file={file}&generation=2");
    let three = format!("row=1&file={third}&generation=3");
    assert_eq!(get(&two).0,404);
    assert_eq!(get(&three).1["item"]["body"],33);
    assert_eq!(get("raw=1").1["items"][0]["file"],third);
    fs::rename(&path,c.data.join("third")).unwrap();
    fs::rename(&saved,&path).unwrap();
    assert_eq!(get(&two).1["item"]["body"],2);
    assert_eq!(get(&three).0,404);
    assert_eq!(get("raw=1").0,404,"latest file has no local original");
    assert_eq!(get(&format!("raw=1&file={file}")).1["items"][0]["body"],2);
    assert_eq!(get("row=1").1["refused"]["code"],"output.specify_source");
    assert_eq!(get("row=2").1["item"]["generation"],2);
    assert_eq!(get("").1,page,"changing the original changed the copy");

    // A late frame is a new start's row 101, never the previous start's
    // unfinished body. Only the real header proves its source.
    claim(4);
    let tx = Connection::open(&path).unwrap();
    tx.execute("INSERT INTO event(seq,generation,turn,kind,at,body,raw,raw_size) VALUES(101,4,1,'frame','then','{}','new frame',9)",[]).unwrap();
    let partial = Row::Event { generation:2,seq:101,turn:2,at:"then".into(),kind:"request".into(),
        body:"lost prefix".into(),part:1,item:None };
    let copy = c.parts().output;
    copy.append(agent,&file,2,&Page::rows(1,100,0,vec![]).unwrap()).unwrap();
    copy.append(agent,&file,2,&Page::piece(100,0,partial).unwrap()).unwrap();
    copy.append(agent,&file,4,&Page::rows(0,101,0,vec![]).unwrap()).unwrap();
    assert_eq!(get(&format!("row=101&file={file}&generation=2")).0,404);
    assert_eq!(get(&format!("row=101&file={file}&generation=4")).1["item"]["raw"],"new frame");
    assert_eq!(get("").1["items"],page["items"]);
    assert_eq!(copy.position(agent,&file,2).unwrap().parts,1);
    assert_eq!(copy.position(agent,&file,4).unwrap().seq,101);

    // A bad body leaves its source intact. A bad start leaves only a
    // position in the file, enough to page past but not to verify a row.
    tx.execute("UPDATE event SET body=x'00' WHERE seq=2",[]).unwrap();
    let page = get(&format!("raw=1&file={file}"));
    assert_eq!(page.0,200,"unreadable body broke the page: {page:?}");
    let items = &page.1["items"];
    assert_eq!(items[0]["body"],2);
    assert_eq!(items[1],json!({"file":file,"generation":2,"seq":2,"unreadable":true}));
    assert_eq!(items[2]["body"],4);
    let single = get(&format!("row=2&file={file}&generation=2"));
    assert_eq!(single.0,200);
    assert_eq!(single.1["item"],items[1]);
    assert_eq!(get(&format!("row=2&file={file}&generation=1")).0,404);
    tx.execute("UPDATE event SET generation='bad' WHERE seq=2",[]).unwrap();
    let page = get(&format!("raw=1&file={file}&limit=3")).1;
    assert_eq!(page["items"][0],json!({"file":file,"seq":2,"unreadable":true}));
    assert_eq!(page["items"][1]["body"],4);
    let prev = get(&format!("raw=1&file={file}&before={}",page["older"].as_str().unwrap())).1;
    assert_eq!(prev["items"][0]["body"],2);
    assert_eq!(get(&format!("row=2&file={file}&generation=2")).0,404);
    assert_eq!(get("row=2").0,404);
    // Zero means never started. It cannot identify an original either.
    tx.execute("UPDATE event SET generation=0 WHERE seq=2",[]).unwrap();
    assert_eq!(get("row=2").0,404);
    assert_eq!(get(&format!("raw=1&file={file}")).1["items"][1],page["items"][0]);
}

pub fn approval_from_earlier_start() {
    use workriver::inputs::{self, Choice, Offer};
    use workriver::store::output::{Page,Row};
    let (c, _server) = api();
    let agent = &c.users.as_ref().unwrap().manager;
    c.n.raw().execute("UPDATE agent SET machine_id=?1 WHERE id=?2",[node::B,agent.as_str()]).unwrap();
    let request = inputs::Request { request: 1, turn: 2, kind: "file".into(), source: None, summary: "a change".into(),
        cwd: None, why: None, why_kind: None, offer: Offer::Options(vec![Choice { id: "decline".into(), label: None }]) };
    c.b().write(|u| inputs::raise(c.b(),u,agent,1,request.clone(),|u,id,text| agents::card(c.b(),c.n.chat,u,agent,id,text))).unwrap();
    let url = format!("/api/approvals/{}/request", c.n.approval_id(agent,1,1));
    let user = c.user_token();
    for (generation,file) in [(1,FILE),(2,"00000000000000000000000000000000")] {
        let rows = [(1,"request"),(2,"tool")].map(|(seq,kind)| Row::Event {
            generation,seq,turn:2,at:"then".into(),kind:kind.into(),part:0,item:Some("x".into()),
            body:json!({"item":"x","source":generation,"kind":kind}).to_string(),
        });
        c.parts().output.append(agent,file,generation,&Page::rows(0,2,0,rows.into()).unwrap()).unwrap();
    }
    let (status,got) = c.http("GET",&url,&user,None);
    assert_eq!(status,200,"file approval while disconnected: {got}");
    assert_eq!(got["request"]["body"],json!({"item":"x","source":1,"kind":"request"}));
    assert_eq!(got["item"]["body"],json!({"item":"x","source":1,"kind":"tool"}));
    let page = c.ok("GET",&format!("/api/agents/{agent}/output"),&user,None);
    assert_eq!(page["items"].as_array().unwrap().len(),4);
    assert_eq!(page["items"][0]["file"],FILE);
}
