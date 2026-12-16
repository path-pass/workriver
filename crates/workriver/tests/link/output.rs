use super::*;
use workriver::store::rusqlite::Connection;
use workriver_sidecar::file::PAGE_BYTES;

const FILE: &str = "0123456789abcdef0123456789abcdef";

pub fn output_boundary() {
    let (c, server) = api();
    let table = workriver_unit::new_id();
    let manager = &c.users.as_ref().unwrap().manager;
    let query = json!({"agent":manager,"file":FILE});
    let send = |v| post(&c, "output", node::A, &table, v);
    let db = Connection::open(c.data.join("output.sqlite")).unwrap();
    assert_eq!(db.query_row("SELECT group_concat(name, ',' ORDER BY seqno) FROM pragma_index_info('output_item')", [], |r| r.get::<_, Option<String>>(0)).unwrap().as_deref(), Some("agent_id,file,generation,item,seq"));
    db.execute("INSERT INTO output_file VALUES (?1,?2,1,5)", [manager.as_str(), FILE]).unwrap();
    let early = send(query.clone());
    assert!(early.starts_with("HTTP/1.1 503") && early.contains("registered"), "{early}");
    let _ws = bind(&c, &server, node::A, &table, &workriver_unit::new_id(), json!([]));
    let ready = send(query.clone());
    assert!(ready.starts_with("HTTP/1.1 200") && ready.ends_with("\r\n\r\n5"), "{ready}");
    let row = |seq, part, body: &str| json!({"Event":{"seq":seq,"part":part,"generation":1,"turn":2,"kind":"delta","at":"then","body":body}});
    let rows = |through, rows| json!({"agent":manager,"file":FILE,"page":{"Rows":{"after":5,"through":through,"rows":rows}}});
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
    let mut wrong = page.clone();
    wrong["agent"] = json!(other.id);
    refused(send(wrong), "agent");
    refused(send(rows(4,json!([]))), "through");
    refused(send(rows(6,json!([row(7,0,"{}")]))), "7");
    refused(send(rows(506,json!((6..=506).map(|n| row(n,0,"{}")).collect::<Vec<_>>()))), "500");
    refused(send(rows(7,json!([row(6,0,&"a".repeat(PAGE_BYTES)), row(7,0,"b")]))), "4 MiB");
    refused(send(json!({"agent":manager,"file":FILE,"page":{"Piece":{"after":5,"row":row(6,0,"a")}}})), "piece");
    refused(send(json!({"agent":manager,"file":FILE,"path":"elsewhere"})), "path");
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
    let mut wrong_file = page.clone();
    wrong_file["file"] = json!("../other");
    refused(send(wrong_file), "file");
    let mut exact = page;
    exact["page"]["Rows"]["rows"][0]["Event"]["item"] = json!("x".repeat(1024));
    let answer = send(exact);
    assert!(answer.starts_with("HTTP/1.1 200") && answer.ends_with("\r\n\r\n6"), "{answer}");
}

fn copy(data: &Path) -> Connection {
    Connection::open_with_flags(data.join("output.sqlite"), workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn source(path: &Path, bodies: &[(&str, &str)]) -> String {
    let (_, loaded) = workriver_sidecar::file::Writer::open(path, 1).unwrap();
    let mut db = Connection::open(path).unwrap();
    let tx = db.transaction().unwrap();
    for (kind, body) in bodies {
        tx.execute("INSERT INTO event(generation,turn,kind,at,body,raw) VALUES(1,2,?1,'then',?2,'raw-only')", [kind, body]).unwrap();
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
        if tail == "short" { answer.pop(); } else { answer.extend(tail.as_bytes()); }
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

pub fn output_pages() {
    use workriver::link::client::{OutputSender, OutputError};
    let (c, server) = api();
    let table = workriver_unit::new_id();
    let manager = &c.users.as_ref().unwrap().manager;
    let socket = c.data.join("api.sock");
    let proxy = c.data.join("capture");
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
    let db = copy(&c.data);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let listener = tokio::net::UnixListener::bind(&proxy).unwrap();
        let open = || OutputSender::open(&path, manager, &proxy, &c.n.me, &table);
        let start = async || {
            let (sender, query) = capture(&socket, &listener, open(), "").await;
            assert_eq!(query, json!({"agent":manager,"file":file}));
            sender
        };
        assert!(matches!(start().await, Err(OutputError::Unavailable(e)) if e.to_string().contains("registered")));
        let _ws = bind(&c, &server, node::A, &table, &workriver_unit::new_id(), json!([]));
        let refused = OutputSender::open(&path, manager, &socket, &c.n.me, "unknown").await;
        assert!(matches!(refused, Err(OutputError::Refused(why)) if why.contains("table")));
        let missing = OutputSender::open(&c.data.join("missing"), manager, &socket, &c.n.me, &table).await;
        assert!(matches!(missing, Err(OutputError::Source(_))));
        let mut sender = start().await.unwrap();
        let writer = Connection::open(c.data.join("output.sqlite")).unwrap();
        writer.execute_batch("CREATE TRIGGER fail_append BEFORE INSERT ON output
            BEGIN SELECT RAISE(ABORT, 'append interrupted'); END").unwrap();
        let (failed, _) = capture(&socket, &listener, sender.send(), "").await;
        assert!(matches!(&failed, Err(OutputError::Unavailable(e)) if e.to_string().contains("append interrupted")), "{failed:?}");
        writer.execute_batch("DROP TRIGGER fail_append").unwrap();
        sender = start().await.unwrap();
        assert_eq!(sender.position(), 0);
        let mut sent = Vec::new();
        for (after, through, count, part, tail) in [
            (0,500,500,0,"short"), (500,501,1,0,"!"), (501,503,1,0,""), (503,504,1,0,""),
            (504,504,1,1,""), (504,505,1,2,""), (505,506,1,0,""), (506,506,1,1,""),
            (506,507,1,2,""), (507,508,0,0,""),
        ] {
            assert_eq!(sender.position(), after);
            let (result, request) = capture(&socket, &listener, sender.send(), tail).await;
            if !tail.is_empty() {
                assert!(matches!(result, Err(OutputError::Unavailable(_))), "{result:?}");
                sender = start().await.unwrap();
            } else {
                assert!(result.unwrap());
            }
            assert_eq!(sender.position(), through);
            let page = &request["page"];
            let rows = if after == through {
                assert_eq!(page["Piece"]["after"], after);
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
        let large = format!(r#"{{"data":"{}","item":42}}"#, "x".repeat(PAGE_BYTES));
        for (name, body, parts) in [("whole", r#"{"item":42}"#, 1), ("large", large.as_str(), 2)] {
            let path = c.data.join(name);
            let file = source(&path, &[("tool", body)]);
            let mut sender = OutputSender::open(&path, manager, &socket, &c.n.me, &table).await.unwrap();
            for _ in 0..parts {
                assert!(sender.send().await.unwrap());
            }
            assert_eq!(sender.position(), 1);
            assert_eq!(db.query_row("SELECT count(*), count(item) FROM output WHERE file=?1",
                [&file], |r| Ok((r.get::<_, usize>(0)?, r.get::<_, usize>(1)?))).unwrap(), (parts, 0));
        }
    });
}

/// Drive M7 one page at a time. The live machine registers and stays up
/// throughout. There is no scheduled sender yet.
pub(super) fn interrupt(run: &mut Run, root: &Path, port: u16, gate: UnixListener, point: &str, cut: bool) {
    use workriver::link::client::OutputSender;
    use std::os::unix::net::UnixStream;
    let data = root.join("data");
    let socket = data.join("api.sock");
    let machine = node::mid(node::A);
    let (id, table): (String, String) = ro(&data).query_row(
        "SELECT agent.id,machine.command_table FROM agent JOIN machine ON agent.machine_id=machine.id WHERE agent.role='manager' AND agent.state='closed'",
        [], |r| Ok((r.get(0)?,r.get(1)?))).unwrap();
    let agent = AgentId::parse(&id).unwrap();
    let path = root.join("machine/source");
    let file = source(&path, &[("delta","\"one\"")]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let open = || rt.block_on(OutputSender::open(&path, &agent, &socket, &machine, &table)).unwrap();
    let mut sender = open();
    assert!(rt.block_on(sender.send()).unwrap());
    assert_eq!(sender.position(), 1);
    let piece = point == "O4";
    let text = if piece { format!("\"{}字\"", "b".repeat(PAGE_BYTES)) } else { "\"two\"".to_string() };
    Connection::open(&path).unwrap().execute("INSERT INTO event(generation,turn,kind,at,body) VALUES(1,2,'delta','then',?1)", [&text]).unwrap();
    let mut pending = None;
    let mut held = None;
    if piece {
        assert!(rt.block_on(sender.send()).unwrap());
        assert_eq!(sender.position(), 1);
    } else {
        let body = json!({"agent":id,"file":file,"page":{"Rows":{"after":1,"through":2,"rows":[
            {"Event":{"seq":2,"part":0,"generation":1,"turn":2,"kind":"delta","at":"then","body":text}}]}}}).to_string();
        let mut s = UnixStream::connect(&socket).unwrap();
        write!(s, "POST /api/v1/output HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\nx-workriver-machine: {machine}\r\nx-workriver-command-table: {table}\r\n\r\n", body.len()).unwrap();
        let at = if point == "O1" { body.len()/2 } else { body.len() };
        if point != "O1" { fs::write(root.join(point), "").unwrap(); }
        s.write_all(&body.as_bytes()[..at]).unwrap();
        if point != "O1" {
            gate.set_nonblocking(true).unwrap();
            s.set_nonblocking(true).unwrap();
            held = Some(run.until(point, End::TestAction, || {
                let mut buf = [0;4096];
                match s.read(&mut buf) {
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => incoming(&gate),
                    Ok(n) => panic!("answer before {point}: {}", String::from_utf8_lossy(&buf[..n])),
                    Err(e) => panic!("{e}"),
                }
            }));
        }
        pending = Some((s, body[at..].to_owned()));
    }
    println!("{point} reached");
    if cut {
        let mut service = run.data.take().unwrap();
        service.kill();
        println!("{point} data {} exited", service.child.id());
    } else if let Some(mut held) = held {
        held.write_all(&[1]).unwrap();
    }
    if let Some((mut s, rest)) = pending {
        if !cut { s.write_all(rest.as_bytes()).unwrap(); }
        s.set_nonblocking(true).unwrap();
        let mut answer = Vec::new();
        run.until("end of output answer", End::Event, || {
            match s.read_to_end(&mut answer) {
                Ok(_) => Some(()),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => None,
                Err(e) if cut && e.kind() == std::io::ErrorKind::ConnectionReset => Some(()),
                Err(e) => panic!("{e}"),
            }
        });
        let answer = String::from_utf8(answer).unwrap();
        if cut { assert!(answer.is_empty()); }
        else { assert!(answer.starts_with("HTTP/1.1 200") && answer.ends_with("\r\n\r\n2"), "{answer}"); }
    }
    if cut {
        run.data = Some(Service::start(root, "--link-data-service", port, point));
        run.until("data service reopened", End::TestAction, || root.join("reopened").exists().then_some(()));
    }
    let mut resumed = open();
    let at = if piece || cut && point != "O3" { 1 } else { 2 };
    assert_eq!(resumed.position(), at);
    let db = copy(&data);
    let rows = || db.query_row("SELECT count(*), group_concat(body, '' ORDER BY seq,part) FROM output",
        [], |r| Ok((r.get::<_,u64>(0)?, r.get::<_,String>(1)?))).unwrap();
    let (count, prefix) = rows();
    assert_eq!(count, at + u64::from(piece));
    assert_eq!(db.query_row("SELECT count(*) FROM output o JOIN output_file f USING(agent_id,file) WHERE o.seq<=f.seq",
        [], |r| r.get::<_,u64>(0)).unwrap(), at);
    let complete = format!("\"one\"{text}");
    let visible = if at == 1 { "\"one\"" } else { &complete };
    let len = visible.len() + if piece { PAGE_BYTES } else { 0 };
    assert!(prefix == complete[..len]);
    println!("{point} queried {at}, stored {count}");
    if !cut && piece { resumed = sender; }
    if cut && piece { assert!(rt.block_on(resumed.send()).unwrap()); assert_eq!(resumed.position(), 1); }
    if at == 1 { assert!(rt.block_on(resumed.send()).unwrap()); }
    assert_eq!(resumed.position(), 2);
    assert!(!rt.block_on(resumed.send()).unwrap());
    let (count, actual) = rows();
    assert_eq!(count, 2 + u64::from(piece));
    assert!(actual == complete);
    assert_eq!(open().position(), 2);
    println!("{point} committed 2, stored {count}");
    run.check();
}
