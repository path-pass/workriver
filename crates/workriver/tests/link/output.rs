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
