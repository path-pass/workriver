//! The data service owns neither machine's originals. Even the machine
//! sharing the computer with it has an independent directory.
use super::*;
use workriver::store::rusqlite::Connection;
use workriver_unit::new_id;
use serde_json::Value;

pub(super) fn machine(c: &Case, id: &str) -> (tempfile::TempDir, Service) {
    let root = workriver_sidecar::testing::output_dir();
    let dir = root.path().join("machine");
    node::configure(&dir, &json!({
        "machine_id":id, "machine_name":"test", "socket":c.data.join("api.sock"), "page_port":0,
    }));
    let service = Service::start(root.path(), "--link-machine-service", free_port(), "read");
    (root, service)
}

pub fn read_the_right_machine() {
    let (c, server) = api();
    let user = c.user_token();
    let get = |path: &str| c.http("GET", path, &user, None);
    let (here, _a) = machine(&c, node::A);
    let (there, mut b) = machine(&c, node::B);
    let users = c.users.as_ref().unwrap();
    let worker = c.n.put_agent(Role::Worker, &users.project, Some(&c.names.intent), &node::mid(node::B), &node::world::model("codex", None));
    for (id, root, agent, value) in [(node::B, &there, &worker.id, "22"), (node::A, &here, &users.manager, "11")] {
        c.until("machine registered", End::Input, || server.bound(&node::mid(id)));
        let path = workriver::dev::instance(&root.path().join("machine"), agent).unwrap().join("output.sqlite");
        let file = output::source(&path, &[("delta",value), ("frame","3")]);
        assert!(!c.data.join("agents").join(agent.as_str()).join("output.sqlite").exists());
        let load = format!("/api/machines/{id}/load");
        let (status, sample) = get(&load);
        assert_eq!(status, 200, "load on {id}: {sample}");
        assert_eq!(sample["step_seconds"], 5);
        let url = format!("/api/agents/{agent}/output");
        let row = get(&format!("{url}?file={file}&row=1&generation=1")).1;
        assert_eq!(row["item"]["body"], value.parse::<i64>().unwrap(), "{row}");
        assert_eq!(row["item"]["raw"], "raw-only");
        assert_eq!(get(&format!("{url}?file={file}&row=1&generation=2")).1["refused"]["code"], "output.unavailable");
        let page = get(&format!("{url}?raw=1&limit=1")).1;
        assert_eq!(page["items"][0]["seq"], 2);
        let older = get(&format!("{url}?raw=1&file={file}&before={}",page["older"].as_str().unwrap())).1;
        assert_eq!(older["items"][0],row["item"]);
        // A frame that is not what its row says is that row's error, on a page and alone.
        let db = Connection::open(&path).unwrap();
        db.execute("UPDATE event SET raw=x'28B52FFD' WHERE seq=2", []).unwrap();
        let whole = get(&format!("{url}?raw=1")).1;
        assert_eq!(whole["items"][0],row["item"]);
        assert_eq!(whole["items"][1], json!({"file":file,"generation":1,"seq":2,"unreadable":true}));
        assert_eq!(get(&format!("{url}?file={file}&row=2&generation=1")), (200, json!({"item":whole["items"][1]})));
        drop(db);
        let card = get(&format!("/api/machines/{id}/processes")).1;
        assert_eq!(card["items"], json!([]), "{card}");
        assert_eq!(card["files"], json!([{"agent":agent,"size":fs::metadata(&path).unwrap().len()
            + fs::metadata(path.with_file_name("output.sqlite-wal")).map_or(0,|m| m.len())}]));
        assert_eq!(card["files"][0]["size"],card["total"]);
        assert_eq!(card["git"]["state"],"found","{card}");
        assert_eq!(card.get("copies").is_some(),id==node::A,"the copies are on the data service's machine: {card}");
        assert_eq!(get(&format!("/api/agents/{agent}/processes")).1["items"],json!([]));
    }
    fs::write(there.path().join("unreadable"), "").unwrap();
    let failed = get(&format!("/api/machines/{}/processes", node::B));
    assert_eq!(failed.1["refused"]["code"], "machine.read_failed", "{failed:?}");
    assert_eq!(get(&format!("/api/machines/{}/processes", node::A)).0, 200);
    b.kill();
    c.until("second machine cut off", End::Event, || server.bound(&node::mid(node::B)).is_none().then_some(()));
    for url in [format!("/api/machines/{}/load",node::B),format!("/api/machines/{}/processes",node::B),
        format!("/api/agents/{}/output?raw=1",worker.id),format!("/api/agents/{}/output?row=1",worker.id)] {
        assert_eq!(get(&url).1["refused"]["code"], "machine.cut_off", "{url}");
    }
}

fn entry(c: &Case, machine: &str, start: u64) -> Value {
    json!({"machine":machine,"pid":700,"start":start,"boot":"boot","agent":c.names.lead,
        "found":{"marker":format!("WORKRIVER_AGENT={}/1/test",c.names.lead)},"sidecar":false,"fence":1,"command":"test","listed":"leftover"})
}

pub fn process_target() {
    let (c, server) = api();
    let user = c.user_token();
    let (a,b) = (node::A,node::B);
    let table = new_id();
    let start = new_id();
    let mut here = bind(&c,&server,a,&new_id(),&new_id(),json!([]));
    let mut there = bind(&c,&server,b,&table,&start,json!([]));
    let end = |id:&str, p:Value| c.http("POST",&format!("/api/machines/{id}/sweep"),&user,Some(json!({"processes":[p]})));
    let mut ambiguous = entry(&c,b,2);
    ambiguous.as_object_mut().unwrap().remove("machine");
    assert_ne!(end(a,ambiguous).0,200, "an entry with no machine could be sent to either machine");
    let mut invalid = entry(&c,b,2);
    invalid["found"]["marker"] = json!("not a process marker");
    assert_ne!(end(b,invalid).0,200, "a marker the machine cannot decode must not become a pending order");
    for (id,born,ws) in [(b,2,&mut there),(a,1,&mut here)] {
        let (code,got) = end(id,entry(&c,id,born));
        assert_eq!(code,200,"{got}");
        let order = down(&c,"the machine's order",End::Input,ws);
        let sent = &order["Selected"]["order"]["Sweep"][1]["Processes"][0];
        assert_eq!(sent["pid"],700,"{order}");
        assert_eq!(sent["start"],born);
    }
    assert_ne!(end(a,entry(&c,b,2)).0,200);
}

fn read(c: &Case, ws: &mut MachineSocket) -> Value {
    down(c,"a machine read",End::Input,ws)["Processes"].clone()
}

fn answer(c: &Case, machine: &str, table: &str, request: &Value, result: Value) {
    let r = post(c, "processes", machine, table, json!({"request":request,"result":result}));
    assert!(r.starts_with("HTTP/1.1 200"), "{r}");
}

fn sample(number: u64) -> Value {
    json!({"Ok":{"Load":{"samples":[{"at":number,"cpu":null,"mem_used":1,"mem_total":number,
        "swap_used":0,"swap_total":0,"disks":[]}],"error":null}}})
}

pub fn read_the_right_machine_bounds_unanswered_reads() {
    let (c, server) = api();
    let user = c.user_token();
    let table = new_id();
    let mut ws = bind(&c, &server, node::B, &table, &new_id(), json!([]));
    let load = || Case::request(c.port, "GET", &format!("/api/machines/{}/load", node::B), &user, None);

    // Wait for each question to reach the machine before abandoning its caller.
    let mut first = None;
    for _ in 0..16 {
        let caller = load();
        let question = read(&c, &mut ws);
        assert_eq!(question["ask"], "Load");
        first.get_or_insert(question["request"].clone());
        drop(caller);
    }
    let (status, body) = Case::response(load());
    assert_eq!(status, 503, "{body}");
    assert_eq!(body["refused"]["code"], "machine.read_failed");
    assert_eq!(c.http("GET", "/api/machines", &user, None).0, 200);

    // An answer frees one place even when its caller has gone.
    answer(&c, node::B, &table, &first.unwrap(), json!({"Err":"read failed"}));
    let next = load();
    let question = read(&c, &mut ws);
    answer(&c, node::B, &table, &question["request"], sample(22));
    assert_eq!(Case::response(next).1["samples"][0]["mem_total"], 22);
}

pub fn read_the_right_machine_binding() {
    let (c,server) = api();
    let (a,b) = (node::A,node::B);
    let (ta,tb,start) = (new_id(),new_id(),new_id());
    let mut here = bind(&c,&server,a,&ta,&new_id(),json!([]));
    let connect = || bind(&c,&server,b,&tb,&start,json!([]));
    let mut there = connect();
    // Install the running worker after both first-opening observations.
    let queue = c.node.as_ref().unwrap().handle();
    let conn = Conn(u64::MAX);
    queue.put(Event::Disconnected { conn });
    c.until("openings handled", End::Event, || (queue.ends_waiting(conn) == 0).then_some(()));
    let user = c.user_token();
    let ask = |m:&str,part:&str| Case::request(c.port,"GET",&format!("/api/machines/{m}/{part}"), &user,None);
    let load = |m:&str| ask(m,"load");
    let expect = |s,number:i32| {
        let (status,value) = Case::response(s);
        assert_eq!(status,200,"{value}");
        assert_eq!(value["samples"][0]["mem_total"],number);
    };
    let worker = c.n.put_agent(Role::Worker, &c.users.as_ref().unwrap().project, Some(&c.names.intent),
        &node::mid(b), &node::world::model("codex",None));
    let token = c.n.agent_token(&worker);
    for path in [format!("/api/machines/{b}/load"),format!("/api/machines/{b}/processes"),
        format!("/api/agents/{}/processes",worker.id),format!("/api/agents/{}/output?raw=1",worker.id)] {
        assert_eq!(c.http("GET",&path,&token,None).0,403,"{path}");
    }
    let (one,two) = (load(a),load(b));
    let left = read(&c,&mut here);
    let right = read(&c,&mut there);
    assert_eq!(right["ask"],"Load","a refused read must not reach the link");
    assert_ne!(right["request"],left["request"]);
    answer(&c,a,&ta,&right["request"],sample(99));
    answer(&c,b,&tb,&left["request"],sample(99));
    there = connect();
    let observe = down(&c,"look at the existing worker",End::Input,&mut there);
    assert_eq!(observe["Order"]["Observe"]["agent"],json!(worker.id));
    assert_eq!(observe["Order"]["Observe"]["generation"],worker.generation);
    assert_eq!(Case::response(two).1["refused"]["code"],"machine.cut_off");
    let next = load(b);
    let current = read(&c,&mut there);
    assert_ne!(current["request"],right["request"]);
    answer(&c,b,&tb,&right["request"],sample(99));
    answer(&c,b,&tb,&current["request"],sample(22));
    answer(&c,a,&ta,&left["request"],sample(11));
    expect(next,22);
    expect(one,11);
    let large = ask(b,"processes");
    let id = read(&c,&mut there);
    answer(&c,b,&tb,&id["request"],json!({"Err":"too large to send"}));
    assert_eq!(Case::response(large).1["refused"]["code"],"machine.read_too_large");
    let failed = load(b);
    let id = read(&c,&mut there);
    answer(&c,b,&tb,&id["request"],json!({"Err":"private reason"}));
    let (status,why) = Case::response(failed);
    assert_eq!(status,503);
    assert_eq!(why["refused"]["code"],"machine.read_failed");
    assert!(!why.to_string().contains("private reason"));
    let empty = load(b);
    let id = read(&c,&mut there);
    answer(&c,b,&tb,&id["request"],json!({"Ok":{"Load":{"samples":[],"error":null}}}));
    assert_eq!(Case::response(empty).1["samples"],json!([]));

    // Each machine has pid 700. Each also has an orphan.
    let unknown = new_id();
    for (m,t,ws,born) in [(a,&ta,&mut here,1),(b,&tb,&mut there,2)] {
        let s = ask(m,"processes");
        let id = read(&c,ws);
        assert_eq!(id["ask"],"Card");
        let process = |pid:i32,start:i32,agent:&str| json!([{"boot":"boot","pid":pid,"start":start},
            {"agent":agent,"generation":1,"value":format!("{agent}/1/test")},"work"]);
        let seen = json!({"boot":"boot","procs":[process(700,born,worker.id.as_str()),process(701,3,&unknown)],"dirs":[],"incomplete":[]});
        answer(&c,m,t,&id["request"],json!({"Ok":{"Card":{"seen":seen,"files":[[worker.id,100*born],[unknown,5]]}}}));
        let (code,list) = Case::response(s);
        assert_eq!(code,200,"{list}");
        let entries = &list["items"];
        assert_eq!(entries[0]["machine"],m);
        assert_eq!(entries[0]["pid"],700);
        assert_eq!(entries[0]["start"],born);
        assert_eq!(entries[0]["listed"], if m==b {"generation"} else {"leftover"});
        assert_eq!(entries[1]["listed"],"leftover");
        assert_eq!(list["total"],100*born+5);
    }

    // R13 must run before adding the machine's sizes. Only the user
    // can see the orphan. Its size alone exhausts the integer range.
    let lead = c.n.put_agent(Role::Teamlead, &c.users.as_ref().unwrap().project, Some(&c.names.intent),
        &node::mid(b), &node::world::model("codex",None));
    let team = c.n.agent_token(&lead);
    for token in [&team, &user] {
        let s = Case::request(c.port,"GET",&format!("/api/machines/{b}/processes"),token,None);
        let id = read(&c,&mut there);
        let seen = json!({"boot":"boot","procs":[],"dirs":[],"incomplete":[]});
        answer(&c,b,&tb,&id["request"],json!({"Ok":{"Card":{"seen":seen,"files":[[worker.id,100],[unknown,u64::MAX]]}}}));
        let (code,list) = Case::response(s);
        if token == &team {
            assert_eq!(code,200,"{list}");
            assert_eq!(list["total"],100);
            assert_eq!(list["files"],json!([{"agent":worker.id,"size":100}]));
        } else {
            assert_eq!(list["refused"]["code"],"machine.read_failed","{list}");
        }
    }
}

pub fn process_target_reconnect() {
    let (c,server) = api();
    let user = c.user_token();
    let (a,b) = (node::A,node::B);
    let (ta,tb,start) = (new_id(),new_id(),new_id());
    let mut here = bind(&c,&server,a,&ta,&new_id(),json!([]));
    let mut there = bind(&c,&server,b,&tb,&start,json!([]));
    // M1 confirms publication. The consumer must also have handled both
    // initial openings before a resend can be attributed to the cut below.
    let queue = c.node.as_ref().unwrap().handle();
    let conn = Conn(u64::MAX);
    queue.put(Event::Disconnected { conn });
    c.until("initial openings handled", End::Event, || (queue.ends_waiting(conn) == 0).then_some(()));
    let order = |id:&str, born:u64, ws:&mut MachineSocket| {
        let (status, body) = c.http("POST",&format!("/api/machines/{id}/sweep"),&user,
            Some(json!({"processes":[entry(&c,id,born)]})));
        assert_eq!(status,200,"{body}");
        let action = format!("order:{}",body["sweep"]["id"].as_str().unwrap());
        let down = down(&c,"choice",End::Input,ws);
        assert_eq!(down["Selected"]["order"]["Sweep"][0],action,"machine {id}, start {born}");
        assert_eq!(down["Selected"]["order"]["Sweep"][2],id);
        down["Selected"].clone()
    };
    let first = order(a,1,&mut here);
    let second = order(b,2,&mut there);
    let result = |selection:&Value, note:&str| {
        let action = &selection["order"]["Sweep"][0];
        json!({"Selected":{"request":selection["request"],"swept":{
            "action":action,"of":null,"outcome":[],"incomplete":[note],"superseded":false,"failed":null}}})
    };
    let receipt = |selection:&Value| {
        let id = selection["order"]["Sweep"][0].as_str().unwrap().strip_prefix("order:").unwrap();
        c.http("GET",&format!("/api/inputs/{id}"),&user,None).1["input"]["sweep"].clone()
    };
    let submit = |m:&str,t:&str,value:Value| {
        let response = post(&c,"outcome",m,t,value);
        assert!(response.starts_with("HTTP/1.1 200"),"{response}");
    };
    submit(a,&ta,result(&second,"other machine"));
    assert_eq!(receipt(&second)["progress"],"accepted");
    there = bind(&c,&server,b,&tb,&start,json!([]));
    let next = down(&c,"same action on a fresh binding",End::Input,&mut there)["Selected"].clone();
    assert_eq!(next["order"],second["order"]);
    assert_ne!(next["request"],second["request"]);
    submit(b,&tb,result(&second,"late"));
    assert_eq!(receipt(&second)["progress"],"accepted");
    // A new order is a FIFO barrier. Reopening B must not resend A's.
    let _third = order(a,3,&mut here);
    submit(a,&ta,result(&first,"a"));
    submit(b,&tb,result(&next,"b"));
    submit(b,&tb,result(&next,"duplicate"));
    for (id,name,order) in [(a,"a",first),(b,"b",second)] {
        let saved = receipt(&order);
        assert_eq!(saved["machine"],id);
        assert_eq!(saved["report"]["incomplete"],json!([name]),"{saved}");
    }
}
