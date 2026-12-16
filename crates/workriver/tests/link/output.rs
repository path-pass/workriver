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
    let mut wrong_file = page.clone();
    wrong_file["file"] = json!("../other");
    refused(send(wrong_file), "file");
    let answer = send(page);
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
        assert!(matches!(start().await, Err(OutputError::Unavailable(_))));
        let _ws = bind(&c, &server, node::A, &table, &workriver_unit::new_id(), json!([]));
        let refused = OutputSender::open(&path, manager, &socket, &c.n.me, "unknown").await;
        assert!(matches!(refused, Err(OutputError::Refused(why)) if why.contains("table")));
        let missing = OutputSender::open(&c.data.join("missing"), manager, &socket, &c.n.me, &table).await;
        assert!(matches!(missing, Err(OutputError::Source(_))));
        let mut sender = start().await.unwrap();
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
    });
}
